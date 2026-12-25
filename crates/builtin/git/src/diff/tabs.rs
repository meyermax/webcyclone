//! Which file each open tab of a difference shows (UI-28, docs/decisions/0154). A tab opened from a list — the
//! window Commit, the files of a commit of the log, the files that differ from a branch — goes to the previous and the
//! next file of the list in place, so the key the core knows the tab by (`native-views.open`) and the file it shows
//! part. Every opening of a difference asks here which tab to bring to the front: the one that shows the file, else the
//! one that was opened with it, told to go back to it. No GPUI: the plugin asks on its thread, the views tell what they
//! show on the main thread.

use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    task::{Context, Poll, Waker},
};

use super::DiffKey;

/// The tab of the preview of the window Commit: no key of a file is written so.
pub const PREVIEW: &str = "preview";

/// The open tabs of differences, by the keys the core knows them by. One for the plugin.
#[derive(Default)]
pub struct DiffTabs {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    tabs: HashMap<String, Tab>,
    /// Grows when a tab is told to show another file.
    generation: u64,
    wakers: Vec<Waker>,
}

struct Tab {
    shown: DiffKey,
    /// The file the tab is to show, once it looks.
    wanted: Option<DiffKey>,
}

impl DiffTabs {
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A view of the tab `tab` is made: the file it shows. A tab the core opens again by its key after it was closed
    /// shows what it showed last, or what it was told to show; a new one the file of its key.
    pub fn start(&self, tab: &str, key: DiffKey) -> DiffKey {
        let mut inner = self.lock();
        let entry = inner.tabs.entry(tab.to_owned()).or_insert(Tab {
            shown: key,
            wanted: None,
        });
        if let Some(wanted) = entry.wanted.take() {
            entry.shown = wanted;
        }
        entry.shown.clone()
    }

    /// The tab went to another file.
    pub fn showing(&self, tab: &str, key: &DiffKey) {
        let mut inner = self.lock();
        let entry = inner.tabs.entry(tab.to_owned()).or_insert(Tab {
            shown: key.clone(),
            wanted: None,
        });
        entry.shown = key.clone();
    }

    /// The view of the tab is gone.
    pub fn closed(&self, tab: &str) {
        self.lock().tabs.remove(tab);
    }

    /// The key of the tab to open for `key`: the tab that shows it; else the tab opened with it, which went to
    /// another file and is told to come back; else a new tab with `key`.
    pub fn tab_for(&self, key: &DiffKey) -> String {
        let mut inner = self.lock();
        let showing = inner.tabs.iter().find(|(_, tab)| tab.shown == *key);
        // The one of its own key first, so that the same tab comes to the front each time.
        let own = key.encode();
        let showing = match inner.tabs.get(&own) {
            Some(tab) if tab.shown == *key => Some(own.clone()),
            _ => showing.map(|(tab, _)| tab.clone()),
        };
        if let Some(tab) = showing {
            return tab;
        }
        if let Some(tab) = inner.tabs.get_mut(&own) {
            tab.wanted = Some(key.clone());
            inner.generation += 1;
            wake(inner);
        }
        own
    }

    /// The key of the tab to open for the preview of `key` (G38): a tab of its own that shows it already, else the one of
    /// the preview, which goes from file to file.
    pub fn preview_for(&self, key: &DiffKey) -> String {
        let mut inner = self.lock();
        let own = key.encode();
        if inner.tabs.get(&own).is_some_and(|tab| tab.shown == *key) {
            return own;
        }
        let tab = inner.tabs.entry(PREVIEW.to_owned()).or_insert(Tab {
            shown: key.clone(),
            wanted: None,
        });
        if tab.shown != *key || tab.wanted.is_some() {
            tab.wanted = Some(key.clone());
            inner.generation += 1;
            wake(inner);
        }
        PREVIEW.to_owned()
    }

    /// Whether a tab shows `key`, or is about to.
    pub fn shows(&self, key: &DiffKey) -> bool {
        let inner = self.lock();
        let mut tabs = inner.tabs.values();
        tabs.any(|tab| tab.shown == *key || tab.wanted.as_ref() == Some(key))
    }

    /// What the tab was told to show, once.
    pub fn take_wanted(&self, tab: &str) -> Option<DiffKey> {
        let mut inner = self.lock();
        let wanted = inner.tabs.get_mut(tab)?.wanted.take()?;
        if let Some(entry) = inner.tabs.get_mut(tab) {
            entry.shown = wanted.clone();
        }
        Some(wanted)
    }

    /// The number of the last time a tab was told to show another file.
    pub fn seen(&self) -> u64 {
        self.lock().generation
    }

    /// Ends when a tab is told to show another file after `seen`, with the new number.
    pub fn after(self: &Arc<Self>, seen: u64) -> After {
        After {
            tabs: self.clone(),
            seen,
        }
    }
}

fn wake(mut inner: MutexGuard<'_, Inner>) {
    let wakers = std::mem::take(&mut inner.wakers);
    drop(inner);
    for waker in wakers {
        waker.wake();
    }
}

/// See [`DiffTabs::after`].
pub struct After {
    tabs: Arc<DiffTabs>,
    seen: u64,
}

impl Future for After {
    type Output = u64;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<u64> {
        let mut inner = self.tabs.lock();
        if inner.generation > self.seen {
            return Poll::Ready(inner.generation);
        }
        inner.wakers.push(cx.waker().clone());
        Poll::Pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UI-28: a tab that went to another file of its list is the one that comes to the front for that file; the tab
    /// opened with a file that it left is told to come back to it; a file no tab has opens a tab of its own.
    #[test]
    fn ui28_the_tab_for_a_file_is_the_one_that_shows_it() {
        let tabs = DiffTabs::new();
        let (a, b, c) = (
            DiffKey::for_commit("a.ts"),
            DiffKey::for_commit("b.ts"),
            DiffKey::for_commit("c.ts"),
        );
        assert_eq!(tabs.start(&a.encode(), a.clone()), a);
        assert_eq!(tabs.tab_for(&a), a.encode(), "the tab of a");
        tabs.showing(&a.encode(), &b);
        assert_eq!(tabs.tab_for(&b), a.encode(), "the tab of a shows b");
        assert_eq!(tabs.take_wanted(&a.encode()), None);

        let seen = tabs.seen();
        assert_eq!(tabs.tab_for(&a), a.encode(), "back to a");
        assert!(tabs.seen() > seen, "the views are told");
        assert_eq!(tabs.take_wanted(&a.encode()), Some(a.clone()));
        assert_eq!(tabs.take_wanted(&a.encode()), None, "once");
        assert_eq!(tabs.tab_for(&a), a.encode());

        assert_eq!(tabs.tab_for(&c), c.encode(), "a tab of its own");
        assert_eq!(tabs.take_wanted(&c.encode()), None);
    }

    /// UI-28: the core makes a view again for a tab whose view is gone while the plugin still knows it: the view shows
    /// what the tab showed last, or what it was told to show; a closed tab is forgotten.
    #[test]
    fn ui28_a_tab_made_again_shows_what_it_showed() {
        let tabs = DiffTabs::new();
        let (a, b) = (
            DiffKey::in_commit("ab12", "a.ts", None),
            DiffKey::in_commit("ab12", "b.ts", None),
        );
        tabs.start(&a.encode(), a.clone());
        tabs.showing(&a.encode(), &b);
        assert_eq!(tabs.start(&a.encode(), a.clone()), b, "what it showed last");
        assert_eq!(tabs.tab_for(&a), a.encode());
        assert_eq!(
            tabs.start(&a.encode(), a.clone()),
            a,
            "what it was told to show"
        );
        tabs.closed(&a.encode());
        tabs.closed(&a.encode());
        assert_eq!(tabs.tab_for(&b), b.encode(), "forgotten");
    }
}

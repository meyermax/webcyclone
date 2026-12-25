//! The texts that came with a command to be compared (U48, U19, docs/decisions/0193): what the disk has while the editor
//! has something else, the clipboard, an earlier version of a file. They are no files and no revisions, so the plugin
//! keeps them while a tab shows them, and the last ones a while longer. No GPUI.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::{DiffKey, DiffTabs};

/// The texts of one comparison; a side without one is a file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Given {
    pub old: Option<Arc<str>>,
    pub new: Option<Arc<str>>,
    /// The language of two texts; a file has its own.
    pub language: String,
}

impl Given {
    /// Two texts that nobody pasted yet.
    pub fn blank() -> Self {
        Self {
            old: Some("".into()),
            new: Some("".into()),
            language: "plaintext".into(),
        }
    }
}

/// So many of the last texts stay without a tab: theirs may be on its way, or open again after it was closed.
const RECENT: usize = 8;

/// The texts by the keys of their comparisons, the last ones first. One for the plugin.
#[derive(Default)]
pub struct Texts(Mutex<Vec<(DiffKey, Given)>>);

impl Texts {
    fn lock(&self) -> MutexGuard<'_, Vec<(DiffKey, Given)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps the texts of a comparison that is about to open, or to be shown anew.
    pub fn keep(&self, key: DiffKey, given: Given, tabs: &DiffTabs) {
        let mut all = self.lock();
        all.retain(|(known, _)| *known != key);
        all.insert(0, (key, given));
        let mut at = 0;
        all.retain(|(key, _)| {
            at += 1;
            at <= RECENT || tabs.shows(key)
        });
    }

    /// The texts of a comparison; a tab that nothing was pasted into has two empty ones.
    pub fn of(&self, key: &DiffKey) -> Option<Given> {
        let all = self.lock();
        let found = all.iter().find(|(known, _)| known == key);
        let found = found.map(|(_, given)| given.clone());
        found.or_else(|| key.is_blank().then(Given::blank))
    }

    /// The texts of `key` for the same comparison with its sides swapped.
    pub fn swap(&self, key: &DiffKey, swapped: DiffKey, tabs: &DiffTabs) {
        if let Some(given) = self.of(key) {
            let given = Given {
                old: given.new,
                new: given.old,
                language: given.language,
            };
            self.keep(swapped, given, tabs);
        }
    }

    /// Puts a text into a side of a tab that takes pasted ones.
    pub fn paste(&self, key: &DiffKey, old: bool, text: Arc<str>, tabs: &DiffTabs) {
        if let Some(mut given) = self.of(key) {
            let side = if old { &mut given.old } else { &mut given.new };
            *side = Some(text);
            self.keep(key.clone(), given, tabs);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// U48: the texts of a comparison stay while a tab shows it, and the last ones without a tab; the same comparison has
    /// the text that came last.
    #[test]
    fn u48_a_text_is_kept_while_its_tab_is_open() {
        let (texts, tabs) = (Texts::default(), DiffTabs::new());
        let key = |at: usize| DiffKey::text("On Disk", format!("{at}.ts"));
        let keep = |at: usize, text: &str| {
            let given = Given {
                old: Some(text.into()),
                ..Given::default()
            };
            texts.keep(key(at), given, &tabs);
        };
        let of = |at: usize| texts.of(&key(at))?.old.map(|text| text.to_string());
        keep(0, "first");
        tabs.start(&key(0).encode(), key(0));
        keep(1, "without a tab");
        for at in 2..=RECENT {
            keep(at, "");
        }
        assert!(of(0).is_some() && of(1).is_some());
        keep(RECENT + 1, "");
        assert_eq!(of(0).as_deref(), Some("first"), "its tab is open");
        assert_eq!(of(1), None);
        keep(0, "second");
        assert_eq!(of(0).as_deref(), Some("second"));
        tabs.closed(&key(0).encode());
        for at in 1..=RECENT {
            assert!(of(0).is_some(), "{at}");
            keep(at, "");
        }
        assert_eq!(of(0), None);
    }

    /// U19: a tab for pasted texts begins empty; each side takes its own, and they change their places.
    #[test]
    fn u19_a_blank_comparison_takes_a_text_for_each_side() {
        let (texts, tabs) = (Texts::default(), DiffTabs::new());
        let key = DiffKey::blank(1);
        let sides = || {
            let given = texts.of(&key).expect("a blank one has its texts");
            [given.old, given.new].map(|text| text.expect("a text").to_string())
        };
        assert_eq!(sides(), ["", ""]);
        texts.paste(&key, false, "after".into(), &tabs);
        assert_eq!(sides(), ["", "after"]);
        texts.paste(&key, true, "before".into(), &tabs);
        assert_eq!(sides(), ["before", "after"]);
        let swapped = key.swapped().expect("two sides");
        texts.swap(&key, swapped, &tabs);
        assert_eq!(sides(), ["after", "before"]);
        let other = DiffKey::texts("a", "b");
        texts.paste(&other, true, "nothing".into(), &tabs);
        assert_eq!(texts.of(&other), None, "it is not kept");
    }
}

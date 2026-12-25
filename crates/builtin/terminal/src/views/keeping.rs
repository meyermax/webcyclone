//! The tabs come back with the project (U27, UI-147, docs/decisions/0190), as [`crate::kept`] has them: where they were,
//! with their names, the directories of their shells and the end of their output. The shell of a tab starts when the tab
//! is in front for the first time, so many tabs cost nothing at the start; in a project that is not trusted it waits for a
//! person as every shell does.
//!
//! What changed is kept [`KEEP_INTERVAL`] later, for a program that does not end well, and everything when the project
//! closes ([`webcyclone_view_api::NativeView::closes`]).

use std::{collections::BTreeSet, sync::Arc, time::Duration};

use webcyclone_plugin_api::{commands::Argument, errors::ApiError, storage::Store, values::Value};
use webcyclone_view_api::not_open;

use super::{
    Background, Event, Home, Tab, Terminal,
    panes::{Group, Place},
    tasks::{Passed, block_on, spawn},
};
use crate::{
    NAME, NAME_PROMPT, RENAME_TAB_TO, TAB,
    kept::{self, Kept, KeptTab, KeptTerminal},
    session::Session,
    settings::Restore,
};

/// How long after a change it is kept, with the ones that came meanwhile: the store is written whole each time.
pub(super) const KEEP_INTERVAL: Duration = Duration::from_secs(30);

/// The longest name of a tab, in characters.
const NAME_LIMIT: usize = 200;

/// The thread that says when to keep what changed.
pub(super) fn keep_later(background: &Arc<Background>, interval: Duration) {
    let background = background.clone();
    spawn("keeping", move || {
        while background.unkept.wait(None) == Passed::Opened {
            if background.quiet.wait(Some(interval)) == Passed::Closed {
                return;
            }
            background.inbox.tell(Event::Keep);
        }
    });
}

impl Terminal {
    /// Something that comes back is another one now.
    pub(super) fn unkept(&self) {
        self.common.unkept();
    }

    /// The first tabs: the ones that were kept. The store of the plugin is read by then as a rule; else they come with
    /// [`Event::Kept`], and the window is empty until then.
    pub(super) fn begin(&mut self) {
        let storage = self.host.storage.clone();
        match Kept::read(&*storage) {
            Ok(kept) => self.first_tabs(kept),
            Err(_) => {
                self.reading = true;
                let background = self.background.clone();
                spawn("kept tabs", move || {
                    let _ = block_on(storage.flush(Store::Project));
                    let kept = Kept::read(&*storage).ok().flatten();
                    background.inbox.tell(Event::Kept(kept));
                });
            }
        }
    }

    /// What was kept, then what other plugins asked for before the window was shown, else a shell. The user shows the
    /// window (its command, its button: `Request::Shown`); a window that came back by itself at the start of a project that
    /// is not trusted waits for the user before it runs anything (finding 14 of the review B).
    pub(super) fn first_tabs(&mut self, kept: Option<Kept>) {
        self.reading = false;
        if let Some(kept) = kept {
            self.come_back(kept);
        }
        let asked = self.take_requests();
        if self.tabs.is_empty() {
            match asked || self.host.project.is_trusted() {
                true => self.new_tab(),
                false => self.waiting_tab(),
            }
        }
        self.changed = true;
    }

    fn come_back(&mut self, kept: Kept) {
        let restore = self.shared.settings().restore;
        if restore == Restore::Nothing {
            return kept::forget(&*self.host.storage, restore);
        }
        for tab in kept.tabs {
            let Some(place) = Place::read(&tab.place) else {
                continue;
            };
            // Each terminal is in one place.
            let panes = place.panes();
            let ids: BTreeSet<usize> = panes.iter().copied().collect();
            let of_the_tab = kept.terminals.iter().filter(|it| ids.contains(&it.id));
            let is_new = |id: &usize| self.index_of(*id).is_none();
            if ids.len() != panes.len()
                || of_the_tab.clone().count() != panes.len()
                || !ids.iter().all(is_new)
            {
                continue;
            }
            for terminal in of_the_tab {
                self.comes_back(terminal, restore == Restore::TabsAndOutput);
            }
            self.groups.push(Group {
                id: tab.id,
                name: tab.name,
                last: match panes.contains(&tab.last) {
                    true => tab.last,
                    false => panes[0],
                },
                place,
                is_pinned: false,
            });
        }
        let ids = self.tabs.iter().map(|tab| tab.id);
        let last = ids.chain(self.groups.iter().map(|group| group.id)).max();
        let next = last.map_or(0, |last| last.saturating_add(1));
        self.common.ids_from(next);
        self.common.shells.set(kept.shells);
        let front = self.groups.first().map(|group| group.last);
        let active = self.index_of(kept.active);
        let active = active.or_else(|| self.index_of(front?));
        self.active = active.unwrap_or(0);
        if let Some(front) = self.front() {
            self.groups[front].last = self.tabs[self.active].id;
        }
    }

    /// A terminal with its output, whose shell did not start yet.
    fn comes_back(&mut self, kept: &KeptTerminal, with_output: bool) {
        let session = Session::new(self.host.processes.clone(), self.size);
        let output = kept::output(&*self.host.storage, kept.id).filter(|_| with_output);
        if let Some(output) = output {
            session.feed(output.as_bytes());
        }
        let (session, name) = (session.into(), kept.name.clone());
        let mut tab = Tab::new(kept.id, session, name, self.size, &self.background);
        tab.waiting = true;
        tab.came_back = true;
        tab.directory = kept.directory.clone();
        tab.runs = kept.runs.clone();
        self.tabs.push(tab);
    }

    /// The shells of the tabs that came back start once they are in front. A connection to a server waits for a person: it
    /// may ask for a password, and nobody asked for it.
    pub(super) fn start_the_shown(&mut self) {
        let waits = |tab: &&Tab| tab.waiting && tab.came_back && !tab.is_to_a_server();
        if !self.tabs.iter().any(|tab| waits(&tab)) {
            return;
        }
        let shown = self.shown();
        let waiting = self.tabs.iter().filter(waits).map(|tab| tab.id);
        let waiting: Vec<usize> = waiting.filter(|id| shown.contains(id)).collect();
        if waiting.is_empty() || !self.host.project.is_trusted() {
            return;
        }
        for id in waiting {
            if let Some(index) = self.index_of(id) {
                self.start_waiting(index);
            }
        }
    }

    /// The shell of a terminal that came back did not start: its directory may be gone. Once more in the one of a new tab,
    /// with the output it had.
    pub(super) fn start_elsewhere(&mut self, index: usize) -> bool {
        let tab = &mut self.tabs[index];
        if tab.directory.take().is_none() {
            return false;
        }
        let session = Session::new(self.host.processes.clone(), tab.size);
        if let Some(output) = tab.session.last_output() {
            session.feed(output.as_bytes());
        }
        let failed = std::mem::replace(&mut tab.session, session.into());
        failed.close();
        failed.shared().signal.close();
        tab.waiting = true;
        self.start_waiting(index);
        true
    }

    /// Puts what comes back into the store of the plugin: the window does it for the tabs of the editors too, which come
    /// back as tabs of the window (U28). `is_last`: the project closes, and the output is taken now from every model that
    /// is free; else the threads of the terminals give it ([`crate::session::Told::Output`]).
    pub(super) fn keep(&mut self, is_last: bool) {
        // Nothing of the window Run comes back in the next run.
        if self.reading || self.home != Home::Window {
            return;
        }
        let restore = self.shared.settings().restore;
        let storage = self.host.storage.clone();
        if restore == Restore::Nothing {
            return kept::forget(&*storage, restore);
        }
        let editors = self.common.editor_tabs();
        let editors = editors.iter().filter_map(|view| view.try_borrow_mut().ok());
        let mut editors: Vec<_> = editors.collect();
        // The programs of other plugins do not come back.
        let of_the_editors = editors.iter().flat_map(|view| &view.tabs);
        let shells = self.tabs.iter().chain(of_the_editors);
        let shells = shells.filter(|tab| tab.is_kept());
        let terminals = shells.map(|tab| KeptTerminal {
            id: tab.id,
            name: tab.name.clone(),
            directory: tab.directory_now(),
            runs: tab.runs.clone(),
        });
        let terminals: Vec<_> = terminals.collect();
        let is_kept = |id: &usize| terminals.iter().any(|terminal| terminal.id == *id);
        let of_the_editors = editors.iter().flat_map(|view| &view.groups);
        let groups = self.groups.iter().chain(of_the_editors);
        let tabs = groups.filter_map(|group| {
            let mut others = group.place.panes().into_iter().filter(|id| !is_kept(id));
            let place = others.try_fold(group.place.clone(), |place, id| place.without(id))?;
            let panes = place.panes();
            Some(KeptTab {
                id: group.id,
                name: group.name.clone(),
                last: match panes.contains(&group.last) {
                    true => group.last,
                    false => panes[0],
                },
                place: place.written(),
            })
        });
        let kept = Kept {
            active: self.active_tab().map_or(0, |tab| tab.id),
            shells: self.common.shells.get(),
            tabs: tabs.collect(),
            terminals,
        };
        kept.write(&*storage);
        kept::forget(&*storage, restore);
        if restore != Restore::TabsAndOutput {
            return;
        }
        let of_the_editors = editors.iter_mut().flat_map(|view| &mut view.tabs);
        let tabs = self.tabs.iter_mut().chain(of_the_editors);
        for tab in tabs.filter(|tab| tab.is_kept()) {
            // Nobody typed in it since it came back: the output is the same, and one more prompt.
            let is_the_same = tab.came_back && !tab.session.is_used();
            let has_new = std::mem::take(&mut tab.unkept);
            if is_the_same {
                continue;
            }
            match is_last {
                true => {
                    if let Some(output) = tab.session.last_output() {
                        kept::keep_output(&*storage, tab.id, Some(output));
                    }
                }
                false if has_new => tab.session.keep_output(),
                false => {}
            }
        }
    }

    /// The end of the output of a terminal, from its thread.
    pub(super) fn keep_output(&self, id: usize, output: String) {
        if self.shared.settings().restore == Restore::TabsAndOutput {
            kept::keep_output(&*self.host.storage, id, Some(output));
        }
    }

    /// Asks for the name of the tab in front.
    pub(super) fn ask_name(&self) -> Result<(), ApiError> {
        let Some(group) = self.front().map(|front| &self.groups[front]) else {
            return Ok(());
        };
        let arguments = vec![Argument::new(TAB, group.id as i64)];
        let dialogs = &self.host.dialogs;
        dialogs.ask_text(NAME_PROMPT.into(), self.title_of(group), None, arguments)
    }

    /// A person gave a tab its name, the one in front when `args` do not say which; an empty one takes it back. A tab that
    /// is not in this view may be in another one.
    pub(super) fn rename(&mut self, args: &[Argument]) -> Result<(), ApiError> {
        let mut name = "";
        let mut id = self.front().map(|front| self.groups[front].id);
        for argument in args {
            match &argument.value {
                Value::Text(text) if argument.name == NAME => name = text,
                Value::Integer(tab) if argument.name == TAB => id = usize::try_from(*tab).ok(),
                _ => {}
            }
        }
        let name: String = name.chars().filter(|c| !c.is_control()).collect();
        let name: String = name.trim().chars().take(NAME_LIMIT).collect();
        let mut groups = self.groups.iter_mut();
        let group = groups.find(|group| Some(group.id) == id);
        let group = group.ok_or_else(|| not_open(RENAME_TAB_TO))?;
        group.name = (!name.is_empty()).then_some(name);
        self.changed = true;
        self.unkept();
        Ok(())
    }

    /// The title of a tab: its name, else the one of the terminal that has the keys in it.
    pub(super) fn title_of(&self, group: &Group) -> String {
        let of_the_terminal = || Some(self.tabs[self.index_of(group.last)?].title());
        let name = group.name.clone().or_else(of_the_terminal);
        name.unwrap_or_default()
    }
}

impl Tab {
    /// Where its shell is; one that did not start or has ended is where it was to start.
    fn directory_now(&self) -> Option<String> {
        let now = self.session.directory();
        let now = now.and_then(|directory| directory.into_os_string().into_string().ok());
        now.or_else(|| self.directory.clone())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    /// U27: what changed is kept a while later, once for the changes that came meanwhile, and nothing is kept while
    /// nothing changes.
    #[test]
    fn u27_the_changes_are_kept_together() {
        let background = Arc::new(Background::new());
        let interval = Duration::from_millis(200);
        keep_later(&background, interval);
        let started = Instant::now();
        let mut keeps = 0;
        let mut first = None;
        while started.elapsed() < interval * 5 {
            // All of them come before the first interval is over.
            if started.elapsed() < interval / 2 {
                background.unkept.open();
            }
            let told = background.inbox.take();
            keeps += told.iter().filter(|it| matches!(it, Event::Keep)).count();
            if keeps > 0 {
                first.get_or_insert(started.elapsed());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        background.close();
        // The change that woke the thread, and the ones after it.
        assert!((1..=2).contains(&keeps), "{keeps}");
        assert!(first.unwrap() >= interval, "{first:?}");
    }
}

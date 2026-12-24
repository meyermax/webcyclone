//! What is read of the text of the tab in front for all that is drawn beside it (docs/decisions/0180): its structure, what
//! folds, the usages of the name at the caret. A key waits for none of it: a text is read a while after the last edit, on
//! a thread of the core, and what was read of another version is of no use. Only a file that opens is read at once, so
//! that its imports are not seen unfolded first.

use std::sync::Arc;

use rune::Tx;

use super::{
    breadcrumbs,
    folding::{self, AtFirst, READ_AT_ONCE, regions, regions::Region, view::at_first},
    lines, marks, sticky,
    todo::{Todo, todos_of},
    usages::{self, Found, Of},
    zoom,
};
use crate::{
    bell::Bell,
    editor::{Editor, Tab, language::ask::Questions, sight, structure::Structure},
};

/// How long after an edit the text is read again, in seconds.
const PAUSE: f64 = 0.06;

/// What a thread read of a tab.
pub enum Read {
    Text {
        tab: u64,
        version: u32,
        found: OfTheText,
    },
    Usages {
        tab: u64,
        of: Of,
        found: Found,
    },
    /// What a provider says is above and below.
    Marks {
        tab: u64,
        of: marks::Covered,
        found: Vec<marks::Mark>,
    },
}

/// What is read of a version of a text.
pub struct OfTheText {
    regions: Vec<Region>,
    todos: Vec<Todo>,
    structure: Structure,
}

impl OfTheText {
    fn of(language: &str, text: &str) -> Self {
        let structure = Structure::of(language, text);
        Self {
            regions: regions::regions_of(&structure, language, text),
            todos: todos_of(&structure, language, text),
            structure,
        }
    }
}

pub type Reading = Questions<Read>;

impl Tab {
    /// The structure of the text as it is now; `None` until it is read after an edit.
    pub(in crate::editor) fn structure(&self) -> Option<&Arc<Structure>> {
        let (version, structure) = self.parts.code_view.structure.as_ref()?;
        (*version == self.version && *self.edit.text == *self.snapshot).then_some(structure)
    }
}

/// Reads the version of the text that a tab has, if it was not read yet, in the frame or the keystroke that needs it.
pub(super) fn read_now(tab: &mut Tab, at_first: AtFirst) {
    if tab.structure().is_some() || *tab.edit.text != *tab.snapshot {
        return;
    }
    let found = OfTheText::of(&tab.language, &tab.snapshot);
    heard(tab, tab.version, found, at_first);
}

fn heard(tab: &mut Tab, version: u32, found: OfTheText, at_first: AtFirst) -> bool {
    let OfTheText {
        regions,
        todos,
        structure,
    } = found;
    let (folding, field, now) = folding::of(tab);
    let is_of_now = folding.heard(version, regions, now, at_first, field);
    if is_of_now {
        tab.parts.code_view.structure = Some((version, Arc::new(structure)));
        tab.parts.code_view.todos = todos;
    }
    is_of_now
}

/// The start of a frame: what the threads read is heard, and what is behind the text of the tab in front is read. The
/// other tabs are when they come to the front. Whether the tab in front looks another way.
pub fn poll(editor: &mut Editor, bell: &Bell, now: f64, tx: &mut Tx) -> bool {
    let is_resized = zoom::follow(editor);
    let Editor {
        tabs,
        parts,
        link: Some(link),
        front: Some(front),
        dirty,
        height,
        seen,
        ..
    } = editor
    else {
        return false;
    };
    let settings = &link.settings;
    let reading = parts
        .code_view
        .reading
        .get_or_insert_with(|| Questions::new(link.runtime.clone(), bell));
    let mut changed = is_resized;
    for (_, read) in reading.drain() {
        let (Read::Text { tab: id, .. }
        | Read::Usages { tab: id, .. }
        | Read::Marks { tab: id, .. }) = &read;
        let Some(tab) = tabs.iter_mut().find(|tab| tab.id == *id) else {
            continue;
        };
        match read {
            // The field may be newer than the version that was read: once more, after the edit is a version.
            Read::Text { tab: id, .. } if *dirty && id == *front => {
                tab.parts.code_view.folding.not_heard();
            }
            Read::Text { version, found, .. } => {
                let top = height.top_of(tab);
                changed |= heard(tab, version, found, at_first(settings));
                if sight::keep(tab, height, top) && tab.id == *front {
                    *seen = None;
                }
            }
            Read::Usages { of, found, .. } => changed |= usages::heard(tab, of, found),
            Read::Marks { of, found, .. } => changed |= marks::heard(tab, of, found),
        }
    }
    let others = tabs.iter().filter(|tab| tab.id != *front);
    let others = others.map(|tab| u64::from(tab.version)).sum();
    let Some(tab) = tabs.iter_mut().find(|tab| tab.id == *front) else {
        return changed;
    };
    if !*dirty {
        changed |= sticky::follow(tab, settings, height);
        changed |= breadcrumbs::follow(tab, settings);
        changed |= lines::follow(tab, settings, height);
        let services = marks::Services {
            calls: &link.calls,
            runtime: &link.runtime,
            settings,
        };
        changed |= marks::ask(tab, &services, others, height, reading);
    }
    let is_new = tab.parts.code_view.folding.is_new();
    if is_new && tab.lines < READ_AT_ONCE && *tab.edit.text == *tab.snapshot {
        read_now(tab, at_first(settings));
        changed = true;
    }
    if tab.parts.code_view.folding.is_behind(tab.version) {
        let pause = if is_new { 0. } else { PAUSE };
        let at = *tab.parts.code_view.read_at.get_or_insert(now + pause);
        if now < at || *dirty {
            tx.wake_at(at.max(now));
            return changed;
        }
        let (id, version) = (tab.id, tab.version);
        let (language, text) = (tab.language.clone(), tab.snapshot.clone());
        let question = reading.ask(move |_| async move {
            Read::Text {
                tab: id,
                version,
                found: OfTheText::of(&language, &text),
            }
        });
        tab.parts.code_view.question = Some(question);
        tab.parts.code_view.folding.asked(version);
        return changed;
    }
    if !*dirty {
        changed |= usages::ask(tab, settings, reading);
    }
    changed
}

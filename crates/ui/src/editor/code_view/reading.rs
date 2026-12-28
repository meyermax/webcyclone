//! What is read of the texts in sight for all that is drawn beside it (docs/decisions/0180): its structure, what
//! folds, the usages of the name at the caret. A key waits for none of it: a text is read a while after the last edit, on
//! a thread of the core, and what was read of another version is of no use. Only a file that opens is read at once, so
//! that its imports are not seen unfolded first.

use std::sync::Arc;

use rune::Tx;

use super::{
    breadcrumbs,
    folding::{self, AtFirst, READ_AT_ONCE, regions, regions::Region, view::at_first},
    hints, lines, marks, sticky,
    todo::{Todo, todos_of},
    usages::{self, Found, Of},
    vision, zoom,
};
use crate::{
    bell::Bell,
    editor::{
        Editor, Tab,
        language::ask::Questions,
        sight::{self, Height},
        splits::tabs::Splits,
        structure::{Structure, rules::Known},
        todo::patterns::Patterns,
    },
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
    /// The usages of the name at the caret as the provider of the language knows them.
    Highlights {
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
    /// The names of parameters and the types; `None`: the provider said nothing.
    Hints {
        tab: u64,
        of: hints::Of,
        found: Option<Vec<hints::Hint>>,
    },
    /// How often the declarations are used.
    Vision {
        tab: u64,
        of: vision::Of,
        found: Vec<vision::Counted>,
    },
}

/// What is read of a version of a text.
pub struct OfTheText {
    regions: Vec<Region>,
    todos: Vec<Todo>,
    /// The patterns that found the notes.
    patterns: Arc<Patterns>,
    structure: Structure,
}

impl OfTheText {
    /// `known`: the strings and the comments, when the grammar of the language has read the text (PL-11).
    fn of(language: &str, text: &str, patterns: &Arc<Patterns>, known: Option<Vec<Known>>) -> Self {
        let structure = match known {
            Some(known) => Structure::by_a_grammar(language, text, &known),
            None => Structure::of(language, text),
        };
        Self {
            regions: regions::regions_of(&structure, language, text),
            todos: todos_of(&structure, language, text, patterns),
            patterns: patterns.clone(),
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
    let patterns = tab.parts.code_view.patterns.clone();
    let known = tab.parts.grammars.known();
    let found = OfTheText::of(&tab.language, &tab.snapshot, &patterns, known);
    heard(tab, tab.version, found, at_first);
}

fn heard(tab: &mut Tab, version: u32, found: OfTheText, at_first: AtFirst) -> bool {
    let OfTheText {
        regions,
        todos,
        patterns,
        structure,
    } = found;
    // The grammar of a language of a plugin knows better what folds (PL-11).
    let regions = tab.parts.grammars.regions().unwrap_or(regions);
    let (folding, field, now) = folding::of(tab);
    let is_of_now = folding.heard(version, regions, now, at_first, field);
    if is_of_now {
        tab.parts.code_view.structure = Some((version, Arc::new(structure)));
        tab.parts.code_view.todos = todos;
        if !Arc::ptr_eq(&patterns, &tab.parts.code_view.patterns) {
            find_todos(tab);
        }
    }
    is_of_now
}

/// The notes of the text with the patterns of the tab: they are other ones than the text was read with.
fn find_todos(tab: &mut Tab) {
    let Some(structure) = tab.structure().cloned() else {
        return;
    };
    let patterns = &tab.parts.code_view.patterns;
    tab.parts.code_view.todos = todos_of(&structure, &tab.language, &tab.snapshot, patterns);
}

/// The start of a frame: what the threads read is heard, and what is behind the texts in sight is read. The other tabs are
/// when they come to the front of their group. Whether a text in sight looks another way.
pub fn poll(editor: &mut Editor, bell: &Bell, now: f64, tx: &mut Tx) -> bool {
    let is_resized = zoom::follow(editor, tx);
    let texts = editor.texts_in_sight();
    let Editor {
        tabs,
        parts,
        link: Some(link),
        front,
        dirty,
        height,
        ..
    } = editor
    else {
        return is_resized;
    };
    let is_typed = |id: u64| *dirty && Some(id) == *front;
    let reading = parts
        .code_view
        .reading
        .get_or_insert_with(|| Questions::new(link.runtime.clone(), bell));
    let mut changed = is_resized;
    let mut scrolled = Vec::new();
    parts.todo.follow(&link.settings);
    let patterns = parts.todo.patterns.clone();
    for (_, read) in reading.drain() {
        let (Read::Text { tab: id, .. }
        | Read::Usages { tab: id, .. }
        | Read::Highlights { tab: id, .. }
        | Read::Marks { tab: id, .. }
        | Read::Hints { tab: id, .. }
        | Read::Vision { tab: id, .. }) = &read;
        let Some(tab) = tab_of(tabs, &mut parts.splits, *id) else {
            continue;
        };
        match read {
            // The field may be newer than the version that was read: once more, after the edit is a version.
            Read::Text { tab: id, .. } if is_typed(id) => {
                tab.parts.code_view.folding.not_heard();
            }
            Read::Text { version, found, .. } => {
                let top = height.top_of(tab);
                changed |= heard(tab, version, found, at_first(&link.settings));
                if sight::keep(tab, height, top) && texts.contains(&tab.id) {
                    scrolled.push(tab.id);
                }
            }
            Read::Usages { of, found, .. } => changed |= usages::heard(tab, of, found),
            Read::Highlights { of, found, .. } => {
                changed |= usages::heard_the_provider(tab, of, found);
            }
            Read::Marks { of, found, .. } => changed |= marks::heard(tab, of, found),
            // Which of them are seen is chosen after this (`hints::follow`).
            Read::Hints { of, found, .. } => hints::heard(tab, of, found),
            Read::Vision { of, found, .. } => changed |= vision::heard(tab, of, found),
        }
    }
    for id in texts {
        let document = parts.splits.document_of(id);
        let others = tabs.iter().filter(|tab| tab.id != document);
        let others = others.map(|tab| u64::from(tab.version)).sum();
        let around = Around {
            services: marks::Services {
                calls: &link.calls,
                runtime: &link.runtime,
                settings: &link.settings,
            },
            others,
            height,
            is_typed: is_typed(id),
            now,
            patterns: &patterns,
        };
        if let Some(tab) = tab_of(tabs, &mut parts.splits, id) {
            changed |= follow(tab, &around, reading, tx);
        }
    }
    for id in scrolled {
        sight::show(editor, id, tx);
    }
    changed
}

/// A tab by its number, as [`Editor::tab_mut`] finds it.
fn tab_of<'a>(tabs: &'a mut [Tab], splits: &'a mut Splits, id: u64) -> Option<&'a mut Tab> {
    let document = tabs.iter_mut().find(|tab| tab.id == id);
    document.or_else(|| splits.twin_mut(id))
}

/// What a text in sight is read with.
#[derive(Clone, Copy)]
struct Around<'a> {
    services: marks::Services<'a>,
    /// Another number when a text of another document changed.
    others: u64,
    height: &'a Height,
    /// The field is newer than the version of the text.
    is_typed: bool,
    now: f64,
    /// What a note is.
    patterns: &'a Arc<Patterns>,
}

/// Finds and asks for what is behind a text. Whether the tab looks another way.
fn follow(tab: &mut Tab, around: &Around, reading: &mut Reading, tx: &mut Tx) -> bool {
    let Around {
        services,
        others,
        height,
        is_typed,
        now,
        patterns,
    } = *around;
    let settings = services.settings;
    let mut changed = false;
    if !Arc::ptr_eq(patterns, &tab.parts.code_view.patterns) {
        tab.parts.code_view.patterns = patterns.clone();
        find_todos(tab);
        changed = true;
    }
    if !is_typed {
        changed |= folding::show_in_the_field(tab);
        changed |= sticky::follow(tab, settings, height);
        changed |= breadcrumbs::follow(tab, settings);
        changed |= lines::follow(tab, settings, height);
        changed |= marks::ask(tab, &services, others, height, reading);
        changed |= vision::ask(tab, &services, others, height, reading);
        hints::ask(tab, &services, others, height, reading);
    }
    let is_new = tab.parts.code_view.folding.is_new();
    if is_new && tab.lines < READ_AT_ONCE && *tab.edit.text == *tab.snapshot {
        read_now(tab, at_first(settings));
        changed = true;
    }
    if tab.parts.code_view.folding.is_behind(tab.version) {
        let pause = if is_new { 0. } else { PAUSE };
        let at = *tab.parts.code_view.read_at.get_or_insert(now + pause);
        if now < at || is_typed {
            tx.wake_at(at.max(now));
            return changed;
        }
        let (id, version) = (tab.id, tab.version);
        let (language, text) = (tab.language.clone(), tab.snapshot.clone());
        let (patterns, known) = (patterns.clone(), tab.parts.grammars.known());
        let question = reading.ask(move |_| async move {
            Read::Text {
                tab: id,
                version,
                found: OfTheText::of(&language, &text, &patterns, known),
            }
        });
        tab.parts.code_view.question = Some(question);
        tab.parts.code_view.folding.asked(version);
        return changed;
    }
    if !is_typed {
        changed |= usages::ask(tab, settings, reading);
        usages::ask_the_provider(tab, &services, reading);
    }
    changed
}

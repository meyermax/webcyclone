//! The imports of the names nobody knows (N24, docs/decisions/0183). The editor asks the provider for the fixes of each
//! such name: one that can be imported gets the hint «Import … ⌥↩» over it at once ([`view`]), Alt+Enter imports it or
//! lists its sources, and with the setting a name with one source is imported by itself once the caret has left it.
//!
//! Code that is pasted into another file brings its imports with it ([`carried`]).
//!
//! The providers say nothing about a fix but its title, so the imports are known by the ones of the server of TypeScript.

pub mod carried;
pub mod view;

use std::{collections::BTreeSet, ops::Range as Offsets};

use rune::{Key, KeyEvent, Mods};
use rust_i18n::t;
use webcyclone_core::{
    Answer,
    api::{
        documents::Document as Record,
        languages::{CodeAction, CodeActionKind},
        text::{Range, TextEdit},
    },
};

use super::{Said, ask};
use crate::editor::{
    Editor,
    code_view::settings::is_on,
    follow_the_front,
    kinds::protection::is_protected,
    language::{
        ask::Question,
        completion::is_part_of_a_name,
        tools::{self, Services},
    },
};

/// The setting: whether the hint comes over an unknown name.
pub const HINTS: &str = "editor.import-hints";
/// The setting: whether a name with one source is imported by itself.
pub const ON_THE_FLY: &str = "editor.unambiguous-imports-on-the-fly";
/// Turns the hints on and off.
pub const TOGGLE_HINTS: &str = "editor.toggle-import-hints";
/// The imports of the file without the ones nothing uses, in the order they have (N25).
pub const REMOVE_UNUSED: &str = "editor.remove-unused-imports";
/// The imports and their names in order, none of them taken away (N25).
pub const SORT: &str = "editor.sort-imports";

/// What the server of TypeScript says of a name it does not know, by the number of the message.
const UNKNOWN: [&str; 16] = [
    "2304", "2311", "2503", "2552", "2580", "2581", "2582", "2583", "2584", "2591", "2592", "2593",
    "2662", "2663", "2833", "18004",
];
/// How many names are asked about at once, the nearest to the caret first: a file whose packages are not installed has
/// hundreds.
const MOST: usize = 20;

/// What the window keeps.
#[derive(Default)]
pub struct Imports {
    hint: Option<Hint>,
    asking: Option<Question>,
    /// What was looked at last.
    seen: Option<Seen>,
}

impl Imports {
    /// Whether the providers are asked now: a test waits for the end.
    #[cfg(test)]
    pub(in crate::editor) fn is_asking(&self) -> bool {
        self.asking.is_some()
    }
}

/// What the tab of a document keeps.
#[derive(Default)]
pub struct OfTab {
    /// The names that were imported by themselves: one that the person took back is not imported again.
    added: BTreeSet<String>,
    /// The names whose hint the person closed.
    closed: BTreeSet<String>,
    /// The person typed in the text: a file that is only read gets no imports.
    is_typed: bool,
}

/// What the names to ask about follow from: while it is the same there is nothing to do in a frame.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Seen {
    tab: u64,
    version: u32,
    marks: u64,
    lines: Option<(usize, usize)>,
    /// Something else is shown at the caret.
    is_busy: bool,
    has_hints: bool,
    is_on_the_fly: bool,
}

/// A name nobody knows, and where it can come from.
pub struct Hint {
    tab: u64,
    version: u32,
    pub name: String,
    pub range: Offsets<usize>,
    line: usize,
    pub sources: Vec<Source>,
    record: Record,
}

/// An import that a provider offers.
pub struct Source {
    /// As it is written after `from`.
    pub module: String,
    action: Answer<CodeAction>,
}

/// What the task found.
pub(in crate::editor) struct Found {
    tab: u64,
    version: u32,
    /// The names to import now and the edits that do it, as one step of undo.
    added: Vec<String>,
    edits: Vec<TextEdit>,
    /// Without such names, the first one with sources.
    hint: Option<Hint>,
}

/// A name to ask about.
struct Unknown {
    name: String,
    range: Offsets<usize>,
    place: Range,
    /// The hint may be over it.
    is_hinted: bool,
    /// It is imported by itself if it has one source.
    is_added: bool,
}

// What is asked.

/// The start of a frame: asks about the unknown names when they are others. Whether what is shown changed.
pub(super) fn poll(editor: &mut Editor) -> bool {
    // The text is ahead of its version: the next frame has it.
    if editor.dirty {
        return false;
    }
    let seen = look(editor);
    if editor.parts.source.imports.seen == seen {
        return false;
    }
    let imports = &mut editor.parts.source.imports;
    imports.seen = seen;
    imports.asking = None;
    let had = imports.hint.take().is_some();
    let Some(seen) = seen.filter(|seen| !seen.is_busy) else {
        return had;
    };
    let names = unknown(editor, seen);
    let services = tools::services(editor);
    if let (Some(tab), Some(services)) = (editor.front(), services)
        && !names.is_empty()
    {
        let (id, record) = (tab.id, tab.record());
        let task = async move { Said::Imports(find(id, record, names, &services).await) };
        editor.parts.source.imports.asking = ask(editor, task);
    }
    had
}

fn look(editor: &Editor) -> Option<Seen> {
    let (tab, link) = (editor.front()?, editor.link.as_ref()?);
    let is_ours = !tab.is_composing() && !is_protected(editor, &tab.name);
    let is_on = |setting| is_ours && is_on(&link.settings, setting);
    let language = &editor.language;
    Some(Seen {
        tab: tab.id,
        version: tab.version,
        marks: language.marks,
        lines: editor.height.lines_around(tab, 0),
        is_busy: language.is_shown() && language.hover().is_none(),
        has_hints: is_on(HINTS),
        is_on_the_fly: is_on(ON_THE_FLY)
            && tab.parts.source.imports.is_typed
            // An edit of the program would leave one of them.
            && !tab.edit.has_extra_carets(),
    })
}

/// The names of the text in front that nobody knows and that are to be asked about, the nearest to the caret first.
fn unknown(editor: &Editor, seen: Seen) -> Vec<Unknown> {
    let problems = &editor.language.problems;
    let Some(tab) = editor
        .front()
        .filter(|tab| tab.version == problems.version())
    else {
        return Vec::new(); // the problems are the ones of the text before
    };
    let of_the_tab = &tab.parts.source.imports;
    let caret = tab.edit.focus;
    let is_in_sight = |line: usize| {
        let lines = seen.lines;
        lines.is_some_and(|(first, last)| (first..=last).contains(&line))
    };
    let found = problems.found().iter();
    let mut names: Vec<Unknown> = found
        .filter(|(found, _)| {
            let code = found.code.as_deref();
            code.is_some_and(|code| UNKNOWN.contains(&code))
        })
        .filter_map(|(found, range)| {
            let name = tab.snapshot.get(range.clone())?;
            if name.is_empty() || !name.chars().all(is_part_of_a_name) {
                return None;
            }
            let is_at_the_caret = range.start <= caret && caret <= range.end;
            let unknown = Unknown {
                name: name.to_owned(),
                range: range.clone(),
                place: found.range,
                is_hinted: seen.has_hints
                    && is_in_sight(found.range.start.line as usize)
                    && !of_the_tab.closed.contains(name),
                is_added: seen.is_on_the_fly
                    && !is_at_the_caret
                    && !of_the_tab.added.contains(name),
            };
            (unknown.is_hinted || unknown.is_added).then_some(unknown)
        })
        .collect();
    names.sort_by_key(|unknown| {
        let after = unknown.range.start.saturating_sub(caret);
        after.max(caret.saturating_sub(unknown.range.end))
    });
    let mut known = BTreeSet::new();
    names.retain(|unknown| known.insert(unknown.name.clone()));
    names.truncate(MOST);
    names
}

// The task.

/// Asks for the sources of the names one after another.
async fn find(tab: u64, record: Record, names: Vec<Unknown>, services: &Services) -> Found {
    let mut found = Found {
        tab,
        version: record.version,
        added: Vec::new(),
        edits: Vec::new(),
        hint: None,
    };
    let mut modules = BTreeSet::new();
    for unknown in names {
        if !unknown.is_added && found.hint.is_some() {
            continue;
        }
        let kind = Some(CodeActionKind::QuickFix);
        let Ok(request) = services.calls.code_actions(&record, unknown.place, kind) else {
            break; // nobody gives fixes for the language
        };
        let sources = request.await.map_or_else(|_| Vec::new(), sources_of);
        match sources.as_slice() {
            [] => {}
            [only] if unknown.is_added => {
                // Two names of one module are one line: the second one comes with the next version of the text.
                if modules.insert(only.module.clone())
                    && let Some(edits) = edits_of(only, &record, services).await
                    && merge(&mut found.edits, edits)
                {
                    found.added.push(unknown.name);
                }
            }
            _ if unknown.is_hinted && found.hint.is_none() => {
                found.hint = Some(Hint {
                    tab,
                    version: record.version,
                    name: unknown.name,
                    range: unknown.range,
                    line: unknown.place.start.line as usize,
                    sources,
                    record: record.clone(),
                });
            }
            _ => {}
        }
    }
    found
}

/// The fixes that import a name, one for each module, in the order of the provider: the best one first.
fn sources_of(actions: Vec<Answer<CodeAction>>) -> Vec<Source> {
    let mut known = BTreeSet::new();
    let sources = actions.into_iter().filter_map(|action| {
        let module = module_of(&action.value.title)?.to_owned();
        known
            .insert(module.clone())
            .then_some(Source { module, action })
    });
    sources.collect()
}

/// The module of the fix of a server: `Add import from "./b"`, `Update import from "./b"`.
fn module_of(title: &str) -> Option<&str> {
    let rest = ["Add import from \"", "Update import from \""]
        .iter()
        .find_map(|start| title.strip_prefix(start))?;
    rest.strip_suffix('"')
}

/// The edits of an import, if they are of its document only.
async fn edits_of(source: &Source, record: &Record, services: &Services) -> Option<Vec<TextEdit>> {
    let Answer { provider, value } = &source.action;
    let calls = &services.calls;
    let request = calls.resolve_code_action(provider, record, &value.data);
    let files = request.ok()?.await.ok()?;
    let is_of_the_document = files.iter().all(|file| file.path == record.path);
    let edits: Vec<TextEdit> = files.into_iter().flat_map(|file| file.edits).collect();
    (is_of_the_document && !edits.is_empty()).then_some(edits)
}

/// Adds the edits of an import to the ones of the others. `false`: they are at the same place, and nothing was added.
fn merge(all: &mut Vec<TextEdit>, new: Vec<TextEdit>) -> bool {
    let overlaps = |one: &TextEdit, other: &TextEdit| {
        let (one, other) = (one.range, other.range);
        one.start < other.end && other.start < one.end
    };
    if new
        .iter()
        .any(|new| all.iter().any(|known| overlaps(known, new)))
    {
        return false;
    }
    for edit in &new {
        // The first import of a file comes with an empty line below: the ones over it do not.
        for before in all.iter_mut().filter(|before| before.range == edit.range) {
            if before.new_text.ends_with("\n\n") && edit.new_text.ends_with('\n') {
                before.new_text.pop();
            }
        }
    }
    all.extend(new);
    true
}

/// What the task `id` found, if it is still the one that waits. Whether what is shown changed.
pub(super) fn heard(editor: &mut Editor, id: u64, found: Found) -> bool {
    let asking = editor.parts.source.imports.asking.as_ref();
    if !asking.is_some_and(|question| question.is(id)) {
        return false;
    }
    editor.parts.source.imports.asking = None;
    if found.edits.is_empty() {
        editor.parts.source.imports.hint = found.hint;
        return editor.parts.source.imports.hint.is_some();
    }
    // What was typed since the last frame is another text: its names are asked about again.
    if editor.dirty {
        follow_the_front(editor);
    }
    if !tools::make_edits(editor, found.tab, found.version, &found.edits) {
        return false;
    }
    if let Some(tab) = editor.tab_mut(found.tab) {
        tab.parts.source.imports.added.extend(found.added);
    }
    true
}

// What the person does.

/// The text of the tab is a new version: the hint was about the one before.
pub(in crate::editor) fn text_changed(editor: &mut Editor, id: u64, typed: Option<&str>) {
    let imports = &mut editor.parts.source.imports;
    imports.hint = None;
    imports.asking = None;
    if typed.is_some()
        && let Some(tab) = editor.tab_mut(id)
    {
        tab.parts.source.imports.is_typed = true;
    }
}

/// The caret left the name it was at: the name may be imported by itself now.
pub(in crate::editor) fn caret_moved(editor: &mut Editor, _: u64) {
    let imports = &mut editor.parts.source.imports;
    if imports.seen.is_some_and(|seen| seen.is_on_the_fly) {
        imports.seen = None;
    }
}

/// The hint while it is shown: its name is in sight in the text in front, which has the focus.
pub(in crate::editor) fn shown(editor: &Editor) -> Option<&Hint> {
    let hint = editor.parts.source.imports.hint.as_ref()?;
    let tab = editor.front().filter(|tab| tab.id == hint.tab)?;
    let (first, last) = editor.height.lines_around(tab, 0)?;
    let is_shown = tab.version == hint.version
        && tab.edit.focused
        && (first..=last).contains(&hint.line)
        && (!editor.language.is_shown() || editor.language.hover().is_some());
    is_shown.then_some(hint)
}

/// Alt+Enter while the hint is shown, and a press on it: the name is imported, or its sources are listed. `false` without
/// a hint.
pub(in crate::editor) fn take(editor: &mut Editor) -> bool {
    if editor.dirty {
        follow_the_front(editor);
    }
    if shown(editor).is_none() {
        return false;
    }
    let Some(hint) = editor.parts.source.imports.hint.take() else {
        return false;
    };
    let mut sources = hint.sources;
    if sources.len() == 1 {
        tools::make_action(editor, hint.record, sources.remove(0).action);
        return true;
    }
    let title = t!("editor.source.imports.sources", name = hint.name).into_owned();
    let (rows, actions) = sources
        .into_iter()
        .map(|source| (source.module, source.action))
        .unzip();
    tools::list_actions(editor, title, hint.record, rows, actions);
    true
}

/// Escape closes the hint: it does not come again over this name.
pub(in crate::editor) fn key(editor: &mut Editor, event: &KeyEvent) -> bool {
    if event.key != Key::Escape || event.mods != Mods::NONE || shown(editor).is_none() {
        return false;
    }
    let Some(hint) = editor.parts.source.imports.hint.take() else {
        return false;
    };
    // The next name may have one.
    editor.parts.source.imports.seen = None;
    if let Some(tab) = editor.tab_mut(hint.tab) {
        tab.parts.source.imports.closed.insert(hint.name);
    }
    true
}

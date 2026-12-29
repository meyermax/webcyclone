//! The parts of the editors (docs/decisions/0175): a theme of the editors — the tabs, the splits, the search in the file,
//! the folding — is a [`Part`] with a file of its own here: its state in the window and in a tab, its commands and
//! settings, and the places where the editors call it. The files of the editors call the functions below, so a new
//! command or a new bar over the text is a change of its part only.
//!
//! The parts are asked in the order of [`PARTS`]; what one of them takes the next ones do not hear of. A part leaves out
//! what it does not need: [`Part::NONE`] has it.

pub mod autosave;
pub mod beside;
pub mod blame;
pub mod bookmarks;
pub mod carets;
pub mod code_view;
pub mod completion;
pub mod data;
pub mod debugger;
pub mod docker;
pub mod endpoints;
pub mod find;
pub mod grammars;
pub mod grey;
pub mod http;
pub mod injected;
pub mod kinds;
pub mod markdown;
pub mod meaning;
pub mod menu;
pub mod packages;
pub mod plugin_marks;
pub mod problems;
pub mod refactor;
pub mod regexp;
pub mod runs;
pub mod scopes;
pub mod services;
pub mod source;
pub mod spelling;
pub mod splits;
pub mod status;
pub mod tabs;
pub mod test_runs;
pub mod todo;
pub mod typing;

#[cfg(test)]
mod tests;

use std::{collections::BTreeSet, sync::OnceLock};

use rune::{Cx, El, InputPress, KeyEvent, TextDecoration, TextHighlight, Tx};
use rune_kit::CodeEditor;
use webcyclone_core::api::{commands::Argument, errors::ApiError, manifest::Contribution};

use super::{Editor, Tab, text::Change};
use crate::window::{Scene, State};

/// What a theme of the editors adds to them.
#[derive(Clone, Copy)]
pub struct Part {
    /// The name of its file here, of its strings (`locales/editor/<name>.en.toml`) and of its lists in the tests.
    pub name: &'static str,
    /// Its texts: a part of the resource of the plugin `editor`.
    pub strings: &'static str,
    /// Its commands and settings, for the manifest of the plugin `editor`. The window does the commands on its main
    /// thread, in the keystroke that runs them ([`Self::run`]).
    pub contributions: fn() -> Vec<Contribution>,
    /// Runs a command of the plugin `editor`, or one of the plugin `ui` that the editors do, before the editors
    /// themselves. `None`: not one of the part.
    pub run: Run,
    /// A key in the text, before the field takes it and after what is shown at the caret (`language::key`). Whether it was
    /// taken.
    pub key: fn(&mut State, &KeyEvent, &mut Tx) -> bool,
    /// A press of the pointer in the text, before the field takes it. Whether it was taken.
    pub press: fn(&mut State, &InputPress, &mut Tx) -> bool,
    /// The start of a frame, before what changed in the text is a version of the document. Whether the window has to be
    /// built again.
    pub poll: fn(&mut State, f64, &mut Tx) -> bool,
    /// The tab of a document was made; it is not in front yet.
    pub opened: fn(&mut Editor, u64),
    /// The tab of a document is in front because somebody opened its file (`editor.open-file`), also when it was there
    /// before.
    pub asked_for: fn(&mut Editor, u64),
    /// The tab of a document is gone, and another one is in front if it was there.
    pub closed: fn(&mut Editor, u64),
    /// Another tab came to the front; with the one that was there before, if it is still open.
    pub came_to_the_front: fn(&mut Editor, Option<u64>),
    /// The text of a tab, in front or not, is a new version, and its field, its lines and its caret are the ones of it:
    /// what the part keeps by the places of the text moves with them.
    pub edited: fn(&mut Tab, &Change),
    /// The text of the tab in front is a new version; with what was typed at the caret, if it was typed.
    pub text_changed: fn(&mut Editor, u64, Option<&str>),
    /// The caret or the selection of the tab in front may have moved without a change of the text.
    pub caret_moved: fn(&mut Editor, u64),
    /// A bar over the text of the tab in front.
    pub bar: fn(&State, &Tab) -> Option<El>,
    /// A bar under the text of the tab in front.
    pub footer: fn(&State, &Tab) -> Option<El>,
    /// Words of the text in other colors or on another ground. Rune looks through all of them for each letter it paints:
    /// only the ones of the lines in sight.
    pub highlights: fn(&State, &Tab) -> Vec<TextHighlight>,
    /// Lines under words of the text, with the same limit.
    pub decorations: fn(&State, &Tab) -> Vec<TextDecoration>,
    /// Changes the field of the text before it is built. The handlers of its keys, its changes and its presses, its
    /// highlights and its decorations are the editors': another one would take their place.
    pub field: fn(&State, &Tab, CodeEditor) -> CodeEditor,
    /// What lies on the text and stays there, such as buttons beside what is chosen: under everything that is opened.
    pub on_the_text: fn(&State, &mut Cx<State>) -> Vec<El>,
    /// What lies over the window: a menu, a list.
    pub overlay: fn(&State, &mut Cx<State>) -> Vec<El>,
    /// The scenes for `--scene`.
    pub scenes: &'static [Scene],
}

/// Runs a command with its arguments; `None`: not a command of the part.
pub type Run = fn(&mut State, &str, &[Argument], &mut Tx) -> Option<Result<(), ApiError>>;

impl Part {
    /// A part that adds nothing.
    pub const NONE: Self = Self {
        name: "",
        strings: "",
        contributions: Vec::new,
        run: |_, _, _, _| None,
        key: |_, _, _| false,
        press: |_, _, _| false,
        poll: |_, _, _| false,
        opened: |_, _| {},
        asked_for: |_, _| {},
        closed: |_, _| {},
        came_to_the_front: |_, _| {},
        edited: |_, _| {},
        text_changed: |_, _, _| {},
        caret_moved: |_, _| {},
        bar: |_, _| None,
        footer: |_, _| None,
        highlights: |_, _| Vec::new(),
        decorations: |_, _| Vec::new(),
        field: |_, _, field| field,
        on_the_text: |_, _| Vec::new(),
        overlay: |_, _| Vec::new(),
        scenes: &[],
    };
}

/// Every part, in the order they are asked.
pub const PARTS: &[Part] = &[
    // Before the places of the templates, whose keys the new name of a refactoring has too.
    refactor::PART,
    completion::PART,
    grey::PART,
    find::PART,
    carets::PART,
    typing::PART,
    code_view::PART,
    // The other parts paint over them.
    grammars::PART,
    meaning::PART,
    plugin_marks::PART,
    kinds::PART,
    menu::PART,
    splits::PART,
    tabs::PART,
    problems::PART,
    source::PART,
    status::PART,
    bookmarks::PART,
    debugger::PART,
    todo::PART,
    http::PART,
    endpoints::PART,
    docker::PART,
    data::PART,
    packages::PART,
    spelling::PART,
    regexp::PART,
    injected::PART,
    test_runs::PART,
    runs::PART,
    services::PART,
    autosave::PART,
    blame::PART,
    beside::PART,
    markdown::PART,
    scopes::PART,
];

/// What the parts keep for the window: `editor.parts`.
#[derive(Default)]
pub struct OfWindow {
    pub autosave: autosave::InWindow,
    pub beside: beside::InWindow,
    pub blame: blame::InWindow,
    pub bookmarks: bookmarks::InWindow,
    pub carets: carets::InWindow,
    pub code_view: code_view::InWindow,
    pub completion: completion::InWindow,
    pub data: data::InWindow,
    pub debugger: debugger::InWindow,
    pub find: find::InWindow,
    pub docker: docker::InWindow,
    pub http: http::InWindow,
    pub grammars: grammars::InWindow,
    pub grey: grey::InWindow,
    pub injected: injected::InWindow,
    pub kinds: kinds::InWindow,
    pub markdown: markdown::InWindow,
    pub meaning: meaning::InWindow,
    pub menu: menu::InWindow,
    pub packages: packages::InWindow,
    pub plugin_marks: plugin_marks::InWindow,
    pub problems: problems::InWindow,
    pub refactor: refactor::InWindow,
    pub regexp: regexp::InWindow,
    pub runs: runs::InWindow,
    pub services: services::InWindow,
    pub scopes: scopes::InWindow,
    pub source: source::InWindow,
    pub spelling: spelling::InWindow,
    pub splits: splits::InWindow,
    pub status: status::InWindow,
    pub tabs: tabs::InWindow,
    pub test_runs: test_runs::InWindow,
    pub todo: todo::InWindow,
    pub typing: typing::InWindow,
}

/// What the parts keep for the tab of a document: `tab.parts`.
#[derive(Default)]
pub struct OfTab {
    pub autosave: autosave::InTab,
    pub beside: beside::InTab,
    pub blame: blame::InTab,
    pub bookmarks: bookmarks::InTab,
    pub carets: carets::InTab,
    pub code_view: code_view::InTab,
    pub completion: completion::InTab,
    pub debugger: debugger::InTab,
    pub find: find::InTab,
    pub grammars: grammars::InTab,
    pub docker: docker::InTab,
    pub http: http::InTab,
    pub kinds: kinds::InTab,
    pub markdown: markdown::InTab,
    pub meaning: meaning::InTab,
    pub menu: menu::InTab,
    pub plugin_marks: plugin_marks::InTab,
    pub problems: problems::InTab,
    pub refactor: refactor::InTab,
    pub regexp: regexp::InTab,
    pub runs: runs::InTab,
    pub injected: injected::InTab,
    pub source: source::InTab,
    pub spelling: spelling::InTab,
    pub splits: splits::InTab,
    pub status: status::InTab,
    pub tabs: tabs::InTab,
    pub test_runs: test_runs::InTab,
    pub todo: todo::InTab,
    pub typing: typing::InTab,
    /// Who waits until the tab closes (U49).
    pub visits: Vec<super::visits::Visit>,
}

/// The commands and the settings of every part, for the manifest.
pub(super) fn contributions() -> Vec<Contribution> {
    let parts = PARTS.iter();
    parts.flat_map(|part| (part.contributions)()).collect()
}

/// The texts of the plugin: the ones of the crate and of every part, whose tables are its own.
pub(super) fn with_strings(of_the_crate: &str) -> String {
    let parts = PARTS.iter().map(|part| part.strings);
    let all: Vec<&str> = std::iter::once(of_the_crate).chain(parts).collect();
    all.join("\n")
}

/// Whether a part contributes the command: the window does it in the keystroke that runs it.
pub fn is_command(command: &str) -> bool {
    static COMMANDS: OnceLock<BTreeSet<String>> = OnceLock::new();
    let commands = COMMANDS.get_or_init(|| {
        let ids = contributions().into_iter();
        ids.filter_map(|contribution| match contribution {
            Contribution::Command(command) => Some(command.id),
            _ => None,
        })
        .collect()
    });
    commands.contains(command)
}

/// Runs a command in the part that has it; `None`: no part does.
pub(super) fn run(
    s: &mut State,
    command: &str,
    args: &[Argument],
    tx: &mut Tx,
) -> Option<Result<(), ApiError>> {
    PARTS
        .iter()
        .find_map(|part| (part.run)(s, command, args, tx))
}

pub(super) fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    PARTS.iter().any(|part| (part.key)(s, event, tx))
}

pub(super) fn press(s: &mut State, press: &InputPress, tx: &mut Tx) -> bool {
    PARTS.iter().any(|part| (part.press)(s, press, tx))
}

pub(super) fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    for part in PARTS {
        changed |= (part.poll)(s, now, tx);
    }
    changed
}

pub(super) fn opened(editor: &mut Editor, id: u64) {
    for part in PARTS {
        (part.opened)(editor, id);
    }
}

pub(super) fn asked_for(editor: &mut Editor, id: u64) {
    for part in PARTS {
        (part.asked_for)(editor, id);
    }
}

pub(super) fn closed(editor: &mut Editor, id: u64) {
    for part in PARTS {
        (part.closed)(editor, id);
    }
}

pub(super) fn came_to_the_front(editor: &mut Editor, before: Option<u64>) {
    for part in PARTS {
        (part.came_to_the_front)(editor, before);
    }
}

pub(super) fn edited(tab: &mut Tab, change: &Change) {
    for part in PARTS {
        (part.edited)(tab, change);
    }
}

pub(super) fn text_changed(editor: &mut Editor, id: u64, typed: Option<&str>) {
    for part in PARTS {
        (part.text_changed)(editor, id, typed);
    }
}

pub(super) fn caret_moved(editor: &mut Editor, id: u64) {
    for part in PARTS {
        (part.caret_moved)(editor, id);
    }
}

pub(super) fn bars(s: &State, tab: &Tab) -> Vec<El> {
    let parts = PARTS.iter();
    parts.filter_map(|part| (part.bar)(s, tab)).collect()
}

pub(super) fn footers(s: &State, tab: &Tab) -> Vec<El> {
    let parts = PARTS.iter();
    parts.filter_map(|part| (part.footer)(s, tab)).collect()
}

pub(super) fn highlights(s: &State, tab: &Tab) -> Vec<TextHighlight> {
    let parts = PARTS.iter();
    parts.flat_map(|part| (part.highlights)(s, tab)).collect()
}

pub(super) fn decorations(s: &State, tab: &Tab) -> Vec<TextDecoration> {
    let parts = PARTS.iter();
    parts.flat_map(|part| (part.decorations)(s, tab)).collect()
}

pub(super) fn field(s: &State, tab: &Tab, field: CodeEditor) -> CodeEditor {
    let parts = PARTS.iter();
    parts.fold(field, |field, part| (part.field)(s, tab, field))
}

/// What the parts show on the text.
pub fn on_the_text(s: &State, cx: &mut Cx<State>) -> Vec<El> {
    let parts = PARTS.iter();
    parts.flat_map(|part| (part.on_the_text)(s, cx)).collect()
}

/// What the parts show over the window.
pub fn overlay(s: &State, cx: &mut Cx<State>) -> Vec<El> {
    let parts = PARTS.iter();
    parts.flat_map(|part| (part.overlay)(s, cx)).collect()
}

/// The scenes of every part.
pub fn scenes() -> Vec<Scene> {
    let parts = PARTS.iter();
    parts.flat_map(|part| part.scenes).copied().collect()
}

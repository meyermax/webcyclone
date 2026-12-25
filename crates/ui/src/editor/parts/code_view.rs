//! The folding of the code, the marks and the menu of the numbers of the lines, the stripes of the errors and of the
//! scroll, the lines that stay at the top, the wrapping (E15–E18, E35–E40, E50, E51, docs/decisions/0180). What they do is
//! in `code_view`; here is where the editors call it.

use std::{ops::Range, sync::Arc};

use rune::{Cx, El, Key, KeyEvent, TextHighlight, Tx, col};
use webcyclone_core::api::{commands::Argument, errors::ApiError};

use super::Part;
use crate::{
    editor::{
        Editor, Tab,
        code_view::{
            breadcrumbs::{self, Crumbs},
            centered::{self, Centered},
            contributions,
            definition::{self, Definition},
            encoding,
            folding::{self, COMMANDS, view as folds},
            found::FoundLines,
            hints::{self, Hints},
            lines::{self, Lines},
            margin,
            marks::{self, Marks},
            menu::{self, Menu},
            reading::{self, Reading},
            sticky::{self, Sticky},
            stripe::{self, Over},
            todo::{self, Todo},
            usages::{self, Usages},
            vision::{self, Vision},
            whitespaces,
            wraps::{self, Wraps},
            zoom,
        },
        follow_the_front,
        language::{
            ask::Question,
            documentation, hierarchy,
            tools::{related, source, super_method},
        },
        no_editor, sight,
        structure::Structure,
        text,
        todo::patterns::Patterns,
        words,
    },
    projects::trust,
    window::State,
};

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    /// What the threads read of the texts.
    pub(in crate::editor) reading: Option<Reading>,
    /// The placeholder under the pointer: its tab and what it hides.
    pub(in crate::editor) peek: Option<(u64, Range<usize>)>,
    /// How far the wheel with Cmd was turned since the last step of the size of the font.
    pub(in crate::editor) wheel: f32,
    /// The marks of the stripe under the pointer.
    pub(in crate::editor) over_the_stripe: Option<Over>,
    /// The menu of the corner or of the numbers of the lines, while it is open.
    pub(in crate::editor) menu: Option<Menu>,
    /// The popup of Quick Definition, while it is open.
    pub(in crate::editor) definition: Option<Definition>,
    /// The keys that show the inlay hints are held down.
    pub(in crate::editor) hints_held: bool,
    pub(in crate::editor) hierarchy: hierarchy::Kept,
}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {
    pub(in crate::editor) folding: folding::Folding,
    /// What is inside of what in a version of the text (`Tab::structure`).
    pub(in crate::editor) structure: Option<(u32, Arc<Structure>)>,
    pub(in crate::editor) usages: Usages,
    /// The marks of inheritance.
    pub(in crate::editor) marks: Marks,
    /// How often the declarations are used.
    pub(in crate::editor) vision: Vision,
    /// The names of parameters and the types between the words.
    pub(in crate::editor) hints: Hints,
    /// What the caret is in.
    pub(in crate::editor) crumbs: Crumbs,
    /// The lines between the methods and the block of the caret.
    pub(in crate::editor) lines: Lines,
    /// The lines that stay at the top.
    pub(in crate::editor) sticky: Sticky,
    /// The text stands in the middle of its place (U58).
    pub(in crate::editor) centered: Option<Centered>,
    /// The lines that take more rows than one.
    pub(in crate::editor) wraps: Wraps,
    /// The lines of what is found in the file.
    pub(in crate::editor) found: FoundLines,
    /// The notes TODO in the comments.
    pub(in crate::editor) todos: Vec<Todo>,
    /// What a note is (N40).
    pub(in crate::editor) patterns: Arc<Patterns>,
    /// The thread that reads the text, while it does.
    pub(in crate::editor) question: Option<Question>,
    /// When the text is read again: a while after the last edit.
    pub(in crate::editor) read_at: Option<f64>,
}

pub(super) const PART: Part = Part {
    name: "code_view",
    strings: include_str!("../../../locales/editor/code_view.en.toml"),
    contributions: contributions::contributions,
    run,
    key,
    poll,
    edited,
    text_changed: |editor, id, _| sticky::uncover(editor, id),
    caret_moved: sticky::uncover,
    bar,
    footer: |s, tab| crumbs(s, tab, breadcrumbs::BOTTOM),
    highlights,
    overlay,
    ..Part::NONE
};

fn run(
    s: &mut State,
    command: &str,
    args: &[Argument],
    tx: &mut Tx,
) -> Option<Result<(), ApiError>> {
    if command == definition::QUICK_DEFINITION_OF_FILE {
        definition::show_file(s, args, tx);
        return Some(Ok(()));
    }
    if let Some(is_done) = encoding::run(s, command) {
        return Some(is_done.then_some(()).ok_or_else(|| no_editor(command)));
    }
    if let Some(done) = hierarchy::run(s, command, args, tx) {
        return Some(done);
    }
    // The keys typed into the bar of Go to Line are not about the text behind it (ED-3).
    let bar = s.editor.go_to_line.as_ref();
    let is_in_the_bar = bar.is_some_and(|bar| bar.field.focused);
    let is_about_the_text = usages::COMMANDS.iter().any(|(id, _)| *id == command)
        || command == marks::GO_TO_SUPER_METHOD
        || command == related::GO_TO_RELATED
        || command == source::GO_TO_SOURCE
        || command == definition::QUICK_DEFINITION
        || command == definition::QUICK_TYPE_DEFINITION
        || COMMANDS.iter().any(|(id, ..)| *id == command);
    if is_in_the_bar && is_about_the_text {
        return Some(Ok(()));
    }
    if usages::COMMANDS.iter().any(|(id, _)| *id == command) {
        if s.editor.front().is_none() {
            return Some(Err(no_editor(command)));
        }
        match command {
            usages::HIGHLIGHT => usages::keep(&mut s.editor),
            _ => usages::go(&mut s.editor, command == usages::NEXT),
        }
        return Some(Ok(()));
    }
    let is_done = margin::run(s, command, tx)
        || sticky::run(s, command, tx)
        || breadcrumbs::run(s, command, tx)
        || whitespaces::run(s, command)
        || vision::run(s, command)
        || hints::run(s, command, tx)
        || wraps::run(s, command, tx)
        || zoom::run(s, command);
    if is_done {
        return Some(Ok(()));
    }
    if [
        definition::QUICK_DEFINITION,
        definition::QUICK_TYPE_DEFINITION,
    ]
    .contains(&command)
    {
        if s.editor.front().is_none() {
            return Some(Err(no_editor(command)));
        }
        definition::run(s, command);
        return Some(Ok(()));
    }
    if command == related::GO_TO_RELATED {
        if s.editor.front().is_none() {
            return Some(Err(no_editor(command)));
        }
        related::go(&mut s.editor, s.project.as_ref());
        return Some(Ok(()));
    }
    if command == marks::GO_TO_SUPER_METHOD || command == source::GO_TO_SOURCE {
        if s.editor.front().is_none() {
            return Some(Err(no_editor(command)));
        }
        if s.editor.dirty {
            follow_the_front(&mut s.editor);
        }
        match command == source::GO_TO_SOURCE {
            true => source::go(&mut s.editor),
            false => super_method::go(&mut s.editor),
        }
        return Some(Ok(()));
    }
    let (.., what) = COMMANDS.iter().find(|(id, ..)| *id == command)?;
    // The caret and the regions are the ones of the text as it is typed.
    if s.editor.dirty {
        follow_the_front(&mut s.editor);
    }
    let front = s.editor.front().map(|tab| (tab.id, tab.caret_line));
    let Some((id, line)) = front else {
        return Some(Err(no_editor(command)));
    };
    if folding::run(&mut s.editor, id, *what, line) {
        sight::want(&mut s.editor, id);
    }
    Some(Ok(()))
}

/// The keys of the open menu. Backspace and Delete beside a placeholder unfold it first: the field would take all of the
/// hidden text. Escape gives up the usages that Highlight Usages in File keeps.
fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if menu::key(s, event, tx) || definition::key(s, event) {
        return true;
    }
    if event.key == Key::Escape {
        let front = s.editor.front_mut();
        let front = front.filter(|tab| !tab.edit.has_extra_carets());
        return front.is_some_and(|tab| tab.parts.code_view.usages.forget());
    }
    if !matches!(event.key, Key::Backspace | Key::Delete) {
        return false;
    }
    let front = s.editor.front();
    if front.is_none_or(|tab| !tab.edit.has_replacements()) {
        return false;
    }
    if s.editor.dirty {
        follow_the_front(&mut s.editor);
    }
    if let Some(tab) = s.editor.front_mut() {
        let folding = &mut tab.parts.code_view.folding;
        folding.unfold_beside(&mut tab.edit, event.key == Key::Delete);
    }
    false
}

fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let bell = s.bell.clone();
    let is_read = reading::poll(&mut s.editor, &bell, now, tx);
    // The numbers of the lines may get wider with the edit, and the field narrower: the next frame sees it.
    let front = s.editor.front();
    if s.editor.dirty && front.is_some_and(|tab| tab.parts.code_view.wraps.is_on()) {
        s.bell.ring();
    }
    let is_shown = definition::poll(s, tx) | documentation::window::poll(s) | hierarchy::poll(s);
    let is_marked = trust::poll(s);
    // Before the wrapping, which is as wide as the text in the middle.
    let is_moved = centered::follow(s);
    let is_hinted = hints::follow(s);
    wraps::follow(s, tx) || is_read || is_shown || is_marked || is_moved || is_hinted
}

/// The strip about a project that is not trusted, and the breadcrumbs.
fn bar(s: &State, tab: &Tab) -> Option<El> {
    let crumbs = crumbs(s, tab, breadcrumbs::TOP);
    match trust::strip(s, tab.id) {
        Some(strip) => Some(col().w_full().child(strip).children(crumbs)),
        None => crumbs,
    }
}

/// The breadcrumbs, unless only the text is wanted (U58).
fn crumbs(s: &State, tab: &Tab, place: &str) -> Option<El> {
    let has_crumbs = !s.view_modes.is_quiet();
    has_crumbs
        .then(|| breadcrumbs::view(s, tab, place))
        .flatten()
}

fn edited(tab: &mut Tab, change: &text::Change) {
    let of_the_tab = &mut tab.parts.code_view;
    of_the_tab.folding.edited(change, &tab.snapshot, &tab.edit);
    of_the_tab.usages.edited(&change.into());
    of_the_tab.marks.edited(&change.into());
    of_the_tab.vision.edited(&change.into());
    of_the_tab.hints.edited(&change.into());
    of_the_tab.folding.keep_rooms(of_the_tab.hints.rooms());
    of_the_tab.sticky.edited(&change.into());
    of_the_tab.crumbs.edited(&change.into());
    of_the_tab.lines.edited(&change.into(), tab.caret_line);
    todo::edited(&mut of_the_tab.todos, &change.into());
    of_the_tab.read_at = None;
    wraps::edited(tab, change);
}

fn highlights(s: &State, tab: &Tab) -> Vec<TextHighlight> {
    let line = s.code_font.style().line_px();
    let height = s.editor.height.points_of(tab.id);
    let in_sight = words::in_sight(tab, &tab.rows(), line, height);
    let mut words = usages::highlights(tab, &s.look, &in_sight);
    words.extend(lines::scope(tab, &s.look, &in_sight));
    words
}

fn overlay(s: &State, cx: &mut Cx<State>) -> Vec<El> {
    let definition = definition::overlay(s, cx);
    let over = [
        folds::peek(s),
        stripe::overlay(s),
        definition,
        menu::overlay(s),
    ];
    over.into_iter().flatten().collect()
}

impl Editor {
    /// The tabs whose texts the window shows, the one in front first: each group of the splits has one.
    pub(in crate::editor) fn texts_in_sight(&self) -> Vec<u64> {
        let groups = self.parts.splits.layout().groups();
        let others = groups.into_iter().filter_map(|group| group.front());
        let others = others.filter(|id| Some(*id) != self.front);
        let all = self.front.into_iter().chain(others);
        all.filter(|id| self.tab(*id).is_some()).collect()
    }

    /// What the part keeps for the tab in front, for the tests.
    #[cfg(test)]
    pub(in crate::editor) fn front_folding(&self) -> &folding::Folding {
        &self.front().expect("a tab").parts.code_view.folding
    }

    #[cfg(test)]
    pub(in crate::editor) fn front_usages(&self) -> &Usages {
        &self.front().expect("a tab").parts.code_view.usages
    }
}

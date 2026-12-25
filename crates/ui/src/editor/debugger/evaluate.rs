//! The field over the variables in the window Debug (R10, RN-57, docs/decisions/0203): Enter has the program work out what is
//! typed, in one line or in several, and the value is the first row of the tree. The arrows bring back what was typed
//! before.

use rune::{El, Key, KeyEvent, Mods, ScrollSpec, TextEdit, TextStyle, Tx, row, text_input};
use rust_i18n::t;
use webcyclone_core::{api::themes::ColorRole, debugger::inspect::Manner};
use webcyclone_view_api::{Look, UI_TEXT_SIZE};

use super::{
    complete, console,
    expression::{self, without_types},
    plugin::WINDOW,
    variables::{self, RESULT},
};
use crate::{
    editor::follow_the_front,
    shell::{self, places::Focus},
    surface::CONTROL_RADIUS,
    window::State,
};

/// The key of the field.
pub const FIELD: &str = "debugger-expression";

const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 400.);
const HEIGHT: f32 = 26.;
const LINE: f32 = 18.;
/// So many lines are in sight, more scroll.
const LINES: usize = 8;
/// So many expressions are remembered.
const REMEMBERED: usize = 100;

/// What the window keeps for the field.
#[derive(Default)]
pub struct Evaluating {
    pub field: TextEdit,
    /// What was worked out, the last one at the end.
    history: Vec<String>,
    /// Which of them is in the field, and what was typed there before.
    recalled: Option<(usize, String)>,
    /// The field gets the focus as soon as it is there.
    takes_focus: bool,
}

impl Evaluating {
    fn remember(&mut self, code: &str) {
        self.recalled = None;
        self.history.retain(|there| there != code);
        self.history.push(code.to_owned());
        let too_many = self.history.len().saturating_sub(REMEMBERED);
        self.history.drain(..too_many);
    }

    /// The one before in the field, or the one after; whether there is one.
    fn recall(&mut self, is_back: bool) -> bool {
        let (next, typed) = match (self.recalled.take(), is_back) {
            (None, true) => (self.history.len().checked_sub(1), self.field.text.clone()),
            (None, false) => return false,
            (Some((0, typed)), true) => (Some(0), typed),
            (Some((at, typed)), true) => (Some(at - 1), typed),
            (Some((at, typed)), false) => {
                (Some(at + 1).filter(|at| *at < self.history.len()), typed)
            }
        };
        match next {
            Some(at) => {
                self.put(&self.history[at].clone());
                self.recalled = Some((at, typed));
            }
            // After the last one is what the person was typing.
            None if is_back => return false,
            None => self.put(&typed),
        }
        true
    }

    fn put(&mut self, code: &str) {
        self.field.replace_text(code);
        let end = self.field.text.len();
        self.field.set_selection(end, end);
    }
}

/// What the person points at: the row of the tree, what is selected in the code or the name at the caret.
pub(super) fn pointed_at(s: &mut State) -> Option<String> {
    let is_in_the_tree = *s.shell.places.focus() == Focus::ToolWindow(WINDOW.to_owned());
    match is_in_the_tree {
        true => of_the_row(s),
        false => of_the_text(s),
    }
}

/// Evaluate Expression: the field has the focus, with what the person points at selected in it.
pub(super) fn open(s: &mut State) {
    let code = pointed_at(s);
    let own = &mut s.editor.parts.debugger.evaluating;
    if let Some(code) = code.filter(|code| !code.is_empty()) {
        own.recalled = None;
        own.field.replace_text(code);
        own.field.set_selection(0, own.field.text.len());
    }
    show(s);
}

/// The window Debug comes with the focus in the field.
pub(super) fn show(s: &mut State) {
    let own = &mut s.editor.parts.debugger;
    // Without a program there is no field.
    own.evaluating.takes_focus = own.is_debugged;
    let Some(project) = &s.project else {
        return;
    };
    // The focus goes to the field, not to the tree: `poll` gives it.
    let shown = project
        .debugger
        .host
        .tool_windows
        .show(WINDOW.into(), false);
    if let Err(error) = shown {
        project.messages.command_failed(error);
    }
}

fn of_the_row(s: &State) -> Option<String> {
    let node = s.tool_windows.selected_node(WINDOW)?;
    let value = s.project.as_ref()?.debugger.looking.known(&node)?;
    Some(value.path)
}

fn of_the_text(s: &mut State) -> Option<String> {
    follow_the_front(&mut s.editor);
    let tab = s.editor.front()?;
    let (one, other) = (tab.edit.anchor, tab.edit.focus);
    let place = one.min(other)..one.max(other);
    Some(expression::at(&tab.language, &tab.snapshot, place)?.code)
}

/// Gives the field the focus that it was asked for.
pub(super) fn poll(s: &mut State, tx: &mut Tx) {
    let own = &s.editor.parts.debugger;
    let is_there = own.is_debugged && s.shell.places.is_shown(WINDOW);
    if !own.evaluating.takes_focus || !is_there {
        return;
    }
    s.editor.parts.debugger.evaluating.takes_focus = false;
    s.shell
        .places
        .focus_moved(Focus::ToolWindow(WINDOW.to_owned()));
    shell::away::focus(s, WINDOW, FIELD.to_owned(), tx);
}

/// The program works out what is in the field; its value is the first row of the tree.
fn evaluate(s: &mut State) {
    let own = &mut s.editor.parts.debugger;
    let code = own.evaluating.field.text.trim().to_owned();
    if code.is_empty() {
        return;
    }
    own.complete.close();
    if own.console.is_shown {
        own.evaluating.remember(&code);
        own.evaluating.field.replace_text("");
        return console::run_the_code(s, &code);
    }
    if !own.stands() {
        return;
    }
    own.evaluating.remember(&code);
    let length = own.evaluating.field.text.len();
    own.evaluating.field.set_selection(0, length);
    let Some(project) = &s.project else {
        return;
    };
    let (parts, messages) = (project.debugger.clone(), project.messages.clone());
    project.runtime.spawn(Box::pin(async move {
        let code = without_types(&code);
        let looking = &parts.looking;
        let evaluated = variables::evaluate(looking, RESULT, &code, Manner::default()).await;
        if evaluated.is_none() {
            return;
        }
        // It may have changed anything.
        looking.forget();
        let windows = &parts.host.tool_windows;
        let shown = windows
            .refresh(WINDOW.into(), None)
            .and_then(|()| windows.select(WINDOW.into(), RESULT.into()));
        if let Err(error) = shown {
            messages.command_failed(error);
        }
    }));
}

/// The keys of the names under the field, while they are there.
fn key_of_the_names(s: &mut State, event: &KeyEvent) -> bool {
    let own = &mut s.editor.parts.debugger;
    if event.mods != Mods::NONE || own.complete.chosen().is_none() {
        return false;
    }
    match event.key {
        Key::Up => own.complete.go(false),
        Key::Down => own.complete.go(true),
        Key::Enter | Key::Tab => complete::accept(s),
        Key::Escape => own.complete.close(),
        _ => false,
    }
}

fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if key_of_the_names(s, event) {
        return true;
    }
    let own = &mut s.editor.parts.debugger.evaluating;
    let caret = own.field.focus.min(own.field.text.len());
    let (before, after) = own.field.text.split_at(caret);
    match event.key {
        Key::Enter if event.mods == Mods::NONE => evaluate(s),
        Key::Enter if event.mods == Mods::SHIFT => own.field.insert("\n"),
        Key::Enter if event.mods.shift && (event.mods.cmd || event.mods.ctrl) => {
            let code = own.field.text.clone();
            if let Some(project) = &s.project {
                let mut breakpoints = project.debugger.breakpoints.lock();
                breakpoints.watches.add(&code, None);
            }
        }
        Key::Up if event.mods == Mods::NONE && !before.contains('\n') => return own.recall(true),
        Key::Down if event.mods == Mods::NONE && !after.contains('\n') => {
            return own.recall(false);
        }
        Key::Escape if event.mods == Mods::NONE => shell::focus_editors(s, tx),
        _ => return false,
    }
    true
}

/// The field, while a program is debugged.
pub(super) fn field(s: &State) -> Option<El> {
    let own = &s.editor.parts.debugger;
    let look: &Look = &s.look;
    let field = &own.evaluating.field;
    if !own.is_debugged {
        return None;
    }
    let title = t!("editor.debugger.evaluate").into_owned();
    let hint = match (own.console.is_shown, cfg!(target_os = "macos")) {
        (true, _) => t!("editor.debugger.console_hint"),
        (false, true) => t!("editor.debugger.evaluate_hint"),
        (false, false) => t!("editor.debugger.evaluate_hint_others"),
    };
    let input = text_input(field, TEXT.lh(LINE))
        .key(FIELD)
        .label(title)
        .placeholder(hint.into_owned(), look.muted())
        .return_inserts_newline(true)
        .grow(1.)
        .caret_color(look.color(ColorRole::Caret))
        .color(look.text())
        .on_edit_opt(|s: &mut State| Some(&mut s.editor.parts.debugger.evaluating.field))
        .on_input_change(|s: &mut State, _: &mut Tx| complete::ask(s))
        .on_input_key(key);
    let lines = field.text.matches('\n').count() + 1;
    let seen = lines.min(LINES) as f32;
    let place = row()
        .w_full()
        .h(HEIGHT + (seen - 1.) * LINE)
        .px(8.)
        .radius(CONTROL_RADIUS)
        .fill(look.field())
        .border(1., look.field_border())
        .focus_within_ring(2., 0., look.color(ColorRole::FocusBorder).alpha(0.5));
    let place = match lines {
        1 => place.center_y(),
        _ => place.items_start().py(3.).scroll(ScrollSpec::default()),
    };
    Some(
        row()
            .w_full()
            .shrink_by(0.)
            .px(6.)
            .py(4.)
            .child(place.child(input)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// R10: the arrows go through what was worked out and come back to what the person was typing; the same one is there
    /// once.
    #[test]
    fn r10_the_history_of_the_field() {
        let mut own = Evaluating::default();
        assert!(!own.recall(true) && !own.recall(false));
        for code in ["a", "b", "a", "c"] {
            own.remember(code);
        }
        own.field.replace_text("typed");
        let mut go = |is_back: bool| {
            let is_there = own.recall(is_back);
            (is_there, own.field.text.clone())
        };
        let to = |code: &str| (true, code.to_owned());
        assert_eq!(go(true), to("c"));
        assert_eq!(go(true), to("a"));
        assert_eq!(go(true), to("b"));
        assert_eq!(go(true), to("b"), "the first one stays");
        assert_eq!(go(false), to("a"));
        assert_eq!(go(false), to("c"));
        assert_eq!(go(false), to("typed"));
        assert_eq!(go(false), (false, "typed".to_owned()));
    }
}

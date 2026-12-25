//! The window of all the breakpoints (R22, RN-44, docs/decisions/0203): a list by files with what each of them does beside it
//! and its code, and which errors stop the program. Everything works at once, there is nothing to confirm.

use rune::{
    El, Key, KeyEvent, Mods, ScrollSpec, TextEdit, TextStyle, Transition, Tx, col, el, row, text,
    text_input,
};
use rust_i18n::t;
use webcyclone_core::api::{
    languages::Location,
    settings::Settings as _,
    text::{Position, Range},
    themes::ColorRole,
    values::Value,
};
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE};

use super::{
    model::{Breakpoint, Turned},
    plugin::{ALL, ERROR_CONDITION, ERROR_NAMES, ERRORS, NONE, UNCAUGHT},
};
use crate::{
    code_preview::{self, Preview},
    editor::{
        self,
        code_view::settings::{self, choice},
        history::{self, places::Place as Spotted},
    },
    scroll_bars, surface,
    tool_windows::check_box,
    window::State,
};

pub const CARD: &str = "breakpoints-window";
const LAYER: &str = "breakpoints-layer";
/// The list, which has the keys.
pub const LIST: &str = "breakpoints-list";
/// The fields.
pub const CONDITION: &str = "breakpoints-condition";
pub const EXPRESSION: &str = "breakpoints-expression";
pub const NAMES: &str = "breakpoints-error-names";
const PREVIEW: &str = "breakpoints-code";

const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 420.);
const WIDTH: f32 = 860.;
const HEIGHT: f32 = 560.;
const LIST_WIDTH: f32 = 300.;
const ROW: f32 = 26.;

/// The row of a breakpoint, and the one of the errors.
pub fn row_key(id: Option<u64>) -> String {
    match id {
        Some(id) => format!("breakpoints-row-{id}"),
        None => "breakpoints-row-errors".to_owned(),
    }
}

/// The check box of the details.
pub fn turn_key(what: Turned) -> String {
    format!("breakpoints-turn-{what:?}")
}

/// The window while it is open.
pub struct Dialog {
    /// The breakpoint; `None`: the errors.
    pub(super) selected: Option<u64>,
    condition: TextEdit,
    expression: TextEdit,
    names: TextEdit,
    pub(super) preview: Preview,
}

fn preview_of(s: &mut State) -> Option<&mut Preview> {
    let dialog = s.editor.parts.debugger.dialog.as_mut()?;
    Some(&mut dialog.preview)
}

fn dialog(s: &mut State) -> Option<&mut Dialog> {
    s.editor.parts.debugger.dialog.as_deref_mut()
}

/// The breakpoints in the order of the list: by files and lines.
fn listed(s: &State) -> Vec<Breakpoint> {
    let Some(project) = &s.project else {
        return Vec::new();
    };
    let mut all = project.debugger.breakpoints.lock().all().to_vec();
    all.sort_by(|one, other| {
        let place = |it: &Breakpoint| (it.line, it.column);
        (&one.path, place(one)).cmp(&(&other.path, place(other)))
    });
    all
}

/// Opens the window with the breakpoint of the line of the caret, or with the first one.
pub(super) fn open(s: &mut State, tx: &mut Tx) {
    let here = super::here(&mut s.editor);
    let all = listed(s);
    let there = here.and_then(|(path, line)| {
        let mut all = all.iter();
        all.find(|it| it.path == path && it.line == line)
    });
    let selected = there.or(all.first()).map(|breakpoint| breakpoint.id);
    if let Some(tab) = s.editor.front_mut() {
        tab.edit.focused = false;
    }
    s.editor.parts.debugger.dialog = Some(Box::new(Dialog {
        selected,
        condition: TextEdit::new(""),
        expression: TextEdit::new(""),
        names: TextEdit::new(""),
        preview: Preview::new(PREVIEW, preview_of),
    }));
    select(s, selected);
    tx.focus(LIST, false);
}

fn close(s: &mut State) {
    write_the_errors(s);
    if s.editor.parts.debugger.dialog.take().is_some() {
        editor::take_focus(&mut s.editor);
    }
}

/// The details are the ones of another row.
fn select(s: &mut State, id: Option<u64>) {
    write_the_errors(s);
    let Some(project) = s.project.clone() else {
        return;
    };
    let breakpoint = id.and_then(|id| project.debugger.breakpoints.lock().get(id).cloned());
    let bell = s.bell.clone();
    let Some(dialog) = dialog(s) else {
        return;
    };
    dialog.selected = breakpoint.as_ref().map(|breakpoint| breakpoint.id);
    match &breakpoint {
        Some(breakpoint) => {
            dialog.condition = TextEdit::new(&breakpoint.condition);
            dialog.expression = TextEdit::new(&breakpoint.expression);
        }
        None => {
            let names = match project.settings.get(ERROR_NAMES.into()) {
                Ok(Value::Texts(names)) => names.join(", "),
                _ => String::new(),
            };
            dialog.names = TextEdit::new(names);
            dialog.condition = TextEdit::new(choice(&project.settings, ERROR_CONDITION));
        }
    }
    let place = breakpoint.map(|breakpoint| {
        let at = Position::new(breakpoint.line, breakpoint.column.unwrap_or_default());
        Location {
            path: breakpoint.path,
            range: Range::new(at, at),
        }
    });
    dialog.preview.show(place.as_ref(), &project, &bell);
}

/// What was typed about the errors goes to the settings, when it is something else than there is.
fn write_the_errors(s: &mut State) {
    let Some(project) = s.project.clone() else {
        return;
    };
    let Some(dialog) = dialog(s).filter(|dialog| dialog.selected.is_none()) else {
        return;
    };
    let names = dialog.names.text.split(',').map(str::trim);
    let names = names.filter(|name| !name.is_empty()).map(str::to_owned);
    let names = Value::Texts(names.collect());
    let condition = Value::Text(dialog.condition.text.trim().to_owned());
    for (key, value) in [(ERROR_NAMES, names), (ERROR_CONDITION, condition)] {
        let is_other = project
            .settings
            .get(key.into())
            .is_ok_and(|now| now != value);
        if is_other {
            settings::set(s, key, value);
        }
    }
}

/// The breakpoint that the details are of.
fn selected(s: &State) -> Option<Breakpoint> {
    let id = s.editor.parts.debugger.dialog.as_ref()?.selected?;
    let breakpoints = s.project.as_ref()?.debugger.breakpoints.lock();
    breakpoints.get(id).cloned()
}

fn turn(s: &mut State, id: u64, what: Turned) {
    if let Some(project) = &s.project {
        project.debugger.breakpoints.lock().turn(id, what);
    }
}

/// The errors stop the program, or do not.
fn turn_the_errors(s: &mut State) {
    let is_on = s
        .project
        .as_ref()
        .is_some_and(|project| choice(&project.settings, ERRORS) != NONE);
    let to = if is_on { NONE } else { UNCAUGHT };
    settings::set(s, ERRORS, Value::Text(to.to_owned()));
}

/// The rows from top to bottom.
fn rows(s: &State) -> Vec<Option<u64>> {
    let all = listed(s).into_iter().map(|breakpoint| Some(breakpoint.id));
    all.chain([None]).collect()
}

fn remove(s: &mut State) {
    let Some(id) = selected(s).map(|breakpoint| breakpoint.id) else {
        return;
    };
    let rows = rows(s);
    let at = rows.iter().position(|row| *row == Some(id)).unwrap_or(0);
    if let Some(project) = &s.project {
        project.debugger.breakpoints.lock().remove(id);
    }
    // The one after it, as in a list of files.
    let next = rows.get(at + 1).copied().flatten();
    let next = next.or_else(|| at.checked_sub(1).and_then(|at| rows[at]));
    select(s, next);
}

/// To the code of the breakpoint.
fn go(s: &mut State) {
    let Some(breakpoint) = selected(s) else {
        return;
    };
    close(s);
    let at = Position::new(breakpoint.line, breakpoint.column.unwrap_or_default());
    let place = Spotted::new(breakpoint.path, at);
    if let Err(error) = history::go_to(&mut s.editor, &place) {
        crate::shell::said(s, error);
    }
}

fn key(s: &mut State, event: &KeyEvent, _tx: &mut Tx) -> bool {
    if event.mods != Mods::NONE {
        return false;
    }
    let now = s.editor.parts.debugger.dialog.as_ref();
    let Some(now) = now.map(|dialog| dialog.selected) else {
        return false;
    };
    let rows = rows(s);
    let at = rows.iter().position(|row| *row == now).unwrap_or(0);
    match &event.key {
        Key::Up => select(s, rows[at.saturating_sub(1)]),
        Key::Down => select(s, rows[(at + 1).min(rows.len() - 1)]),
        Key::Text(text) if text == " " => match now {
            Some(id) => turn(s, id, Turned::On),
            None => turn_the_errors(s),
        },
        Key::Backspace | Key::Delete => remove(s),
        Key::Enter | Key::Function(4) => go(s),
        _ => return false,
    }
    true
}

/// The start of a frame: the code comes.
pub(super) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    preview_of(s).is_some_and(|preview| code_preview::poll(preview, tx))
}

pub(in crate::editor) fn view(s: &State) -> Option<El> {
    let dialog = s.editor.parts.debugger.dialog.as_ref()?;
    let look = &s.look;
    let title = t!("editor.debugger.list.title").into_owned();
    let heading = text(title.clone())
        .role("heading")
        .font(TextStyle::new(14., 600.))
        .color(look.popup_text());
    let list = list(s, dialog, look);
    let details = match selected(s) {
        Some(breakpoint) => details(s, dialog, &breakpoint, look),
        None => errors(s, dialog, look),
    };
    let edge = el().w(1.).h_full().fill(look.border()).a11y_hidden();
    let card = surface::card(look.popup(), look);
    let card = surface::springs_in(card, Transition::scale(0.94))
        .key(CARD)
        .role("dialog")
        .label(title)
        .w(WIDTH)
        .h(HEIGHT)
        .modal_tx(true, |s: &mut State, _: &mut Tx| close(s))
        .child(
            row()
                .w_full()
                .h(40.)
                .px(16.)
                .center_y()
                .border_sides([0., 0., 1., 0.], look.border())
                .child(heading),
        )
        .child(
            row()
                .w_full()
                .grow(1.)
                .min_h(0.)
                .items_stretch()
                .child(list)
                .child(edge)
                .child(details),
        );
    Some(surface::over(LAYER, look, card))
}

fn words(words: String, color: rune::Color) -> El {
    text(words).font(TEXT).color(color)
}

fn group(title: String, look: &Look) -> El {
    words(title, look.muted())
        .role("heading")
        .px(10.)
        .pt(8.)
        .pb(4.)
        .truncate()
}

fn list(s: &State, dialog: &Dialog, look: &Look) -> El {
    let mut rows: Vec<El> = Vec::new();
    let mut file: Option<String> = None;
    for breakpoint in listed(s) {
        if file.as_ref() != Some(&breakpoint.path) {
            rows.push(group(breakpoint.path.clone(), look));
            file = Some(breakpoint.path.clone());
        }
        let name = breakpoint.path.rsplit('/').next().unwrap_or_default();
        let column = breakpoint.column.map(|column| format!(":{}", column + 1));
        let line = breakpoint.line + 1;
        let title = format!("{name}:{line}{}", column.unwrap_or_default());
        let detail = match (
            breakpoint.condition.as_str(),
            breakpoint.expression.as_str(),
        ) {
            ("", "") => String::new(),
            ("", expression) => t!("editor.debugger.writes", expression = expression).into_owned(),
            (condition, _) => condition.to_owned(),
        };
        let id = breakpoint.id;
        let is_on = breakpoint.is_on;
        let is_selected = dialog.selected == Some(id);
        rows.push(row_of(Some(id), title, detail, is_on, is_selected, look));
    }
    rows.push(group(t!("editor.debugger.list.errors").into_owned(), look));
    let settings = s.project.as_ref().map(|project| &project.settings);
    let now = settings.map(|settings| choice(settings, ERRORS));
    let title = match now.as_deref() {
        Some(ALL) => t!("editor.debugger.errors.all"),
        _ => t!("editor.debugger.errors.uncaught"),
    };
    let is_on = now.is_some_and(|now| now != NONE);
    let is_selected = dialog.selected.is_none();
    let title = title.into_owned();
    rows.push(row_of(None, title, String::new(), is_on, is_selected, look));
    let list = col()
        .key(LIST)
        .role("listbox")
        .label(t!("editor.debugger.list.title").into_owned())
        .w_full()
        .h_full()
        .min_h(0.)
        .py(4.)
        .focusable(true)
        .on_key(key)
        .scroll(ScrollSpec::default())
        .children(rows);
    col()
        .w(LIST_WIDTH)
        .h_full()
        .shrink_by(0.)
        .child(scroll_bars::down(list, look))
}

fn row_of(
    id: Option<u64>,
    title: String,
    detail: String,
    is_on: bool,
    is_selected: bool,
    look: &Look,
) -> El {
    let whole = match detail.as_str() {
        "" => title.clone(),
        detail => format!("{title}, {detail}"),
    };
    let check = check_box(is_on, look)
        .key(format!("{}-on", row_key(id)))
        .role("checkbox")
        .label(t!("editor.debugger.menu.enabled").into_owned())
        .says_checked(is_on)
        .preserve_focus_on_press(true)
        .on_press(move |s: &mut State, _: &mut Tx| match id {
            Some(id) => turn(s, id, Turned::On),
            None => turn_the_errors(s),
        });
    row()
        .key(row_key(id))
        .role("option")
        .label(whole)
        .says_selected(is_selected)
        .w_full()
        .h(ROW)
        .shrink_by(0.)
        .px(10.)
        .gap(8.)
        .center_y()
        .fill(surface::row_ground(is_selected, look))
        .preserve_focus_on_press(true)
        .on_press(move |s: &mut State, _: &mut Tx| select(s, id))
        .child(check)
        .child(words(title, look.popup_text()).nowrap())
        .child(words(detail, look.muted()).truncate())
}

/// A check box of the details.
fn tick(id: u64, what: Turned, title: String, is_on: bool, look: &Look) -> El {
    row()
        .key(turn_key(what))
        .role("checkbox")
        .label(title.clone())
        .says_checked(is_on)
        .h(24.)
        .gap(8.)
        .center_y()
        .focusable(true)
        .press_on_return()
        .on_press(move |s: &mut State, _: &mut Tx| turn(s, id, what))
        .child(check_box(is_on, look).a11y_hidden())
        .child(words(title, look.popup_text()).a11y_hidden())
}

/// A field of the details with its name over it.
fn field(
    key: &'static str,
    edit: &TextEdit,
    title: String,
    hint: String,
    own: fn(&mut Dialog) -> &mut TextEdit,
    changed: fn(&mut State),
    look: &Look,
) -> El {
    let input = text_input(edit, TEXT)
        .key(key)
        .label(title.clone())
        .single_line()
        .grow(1.)
        .placeholder(hint, look.muted())
        .caret_color(look.color(ColorRole::Caret))
        .color(look.popup_text())
        .on_edit_opt(move |s: &mut State| dialog(s).map(own))
        .on_input_change(move |s: &mut State, _: &mut Tx| changed(s))
        .on_input_key(|s: &mut State, event: &KeyEvent, tx: &mut Tx| {
            let ends = matches!(event.key, Key::Enter) && event.mods == Mods::NONE;
            if ends {
                write_the_errors(s);
                tx.focus(LIST, false);
            }
            ends
        });
    col()
        .w_full()
        .gap(4.)
        .child(words(title, look.muted()).a11y_hidden())
        .child(surface::field_box(false, look).w_full().h(28.).child(input))
}

fn place_of_the_details() -> El {
    col().grow(1.).min_w(0.).h_full()
}

fn details(s: &State, dialog: &Dialog, breakpoint: &Breakpoint, look: &Look) -> El {
    let id = breakpoint.id;
    let ticks = [
        (
            Turned::On,
            t!("editor.debugger.menu.enabled"),
            breakpoint.is_on,
        ),
        (
            Turned::Suspends,
            t!("editor.debugger.menu.suspends"),
            breakpoint.suspends,
        ),
        (
            Turned::Once,
            t!("editor.debugger.menu.once"),
            breakpoint.is_once,
        ),
        (
            Turned::SaysHit,
            t!("editor.debugger.menu.says_hit"),
            breakpoint.says_hit,
        ),
        (
            Turned::SaysStack,
            t!("editor.debugger.menu.says_stack"),
            breakpoint.says_stack,
        ),
    ];
    let ticks = ticks.map(|(what, title, is_on)| tick(id, what, title.into_owned(), is_on, look));
    let condition = field(
        CONDITION,
        &dialog.condition,
        t!("editor.debugger.condition").into_owned(),
        t!("editor.debugger.condition_hint").into_owned(),
        |dialog| &mut dialog.condition,
        |s| typed(s, true),
        look,
    );
    let expression = field(
        EXPRESSION,
        &dialog.expression,
        t!("editor.debugger.expression").into_owned(),
        t!("editor.debugger.expression_hint").into_owned(),
        |dialog| &mut dialog.expression,
        |s| typed(s, false),
        look,
    );
    let own = col()
        .w_full()
        .shrink_by(0.)
        .padding(14.)
        .gap(8.)
        .child(row().w_full().flex_wrap().gap(16.).children(ticks))
        .child(condition)
        .child(expression);
    let code = col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .border_sides([1., 0., 0., 0.], look.border())
        .child(code_preview::view(s, &dialog.preview));
    place_of_the_details().child(own).child(code)
}

/// What the person types is of the breakpoint at once.
fn typed(s: &mut State, is_a_condition: bool) {
    let Some(project) = s.project.clone() else {
        return;
    };
    let Some(dialog) = dialog(s) else {
        return;
    };
    let Some(id) = dialog.selected else {
        return;
    };
    let mut breakpoints = project.debugger.breakpoints.lock();
    match is_a_condition {
        true => breakpoints.set_condition(id, &dialog.condition.text),
        false => breakpoints.set_expression(id, &dialog.expression.text),
    }
}

/// Which errors stop the program.
fn errors(s: &State, dialog: &Dialog, look: &Look) -> El {
    let settings = s.project.as_ref().map(|project| &project.settings);
    let now = settings.map(|settings| choice(settings, ERRORS));
    let choices = [
        (NONE, t!("editor.debugger.errors.none")),
        (UNCAUGHT, t!("editor.debugger.errors.uncaught")),
        (ALL, t!("editor.debugger.errors.all")),
    ];
    let choices = choices.map(|(value, title)| {
        let is_on = now.as_deref() == Some(value);
        row()
            .key(format!("breakpoints-errors-{value}"))
            .role("radio")
            .label(title.clone().into_owned())
            .says_checked(is_on)
            .h(24.)
            .gap(8.)
            .center_y()
            .focusable(true)
            .press_on_return()
            .on_press(move |s: &mut State, _: &mut Tx| {
                settings::set(s, ERRORS, Value::Text(value.to_owned()));
            })
            .child(check_box(is_on, look).a11y_hidden())
            .child(words(title.into_owned(), look.popup_text()).a11y_hidden())
    });
    let names = field(
        NAMES,
        &dialog.names,
        t!("editor.debugger.list.names").into_owned(),
        t!("editor.debugger.list.names_hint").into_owned(),
        |dialog| &mut dialog.names,
        |_| {},
        look,
    );
    let condition = field(
        CONDITION,
        &dialog.condition,
        t!("editor.debugger.condition").into_owned(),
        t!("editor.debugger.condition_hint").into_owned(),
        |dialog| &mut dialog.condition,
        |_| {},
        look,
    );
    let own = col()
        .w_full()
        .padding(14.)
        .gap(8.)
        .children(choices)
        .child(names)
        .child(condition);
    place_of_the_details().child(own)
}

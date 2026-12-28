//! How a dialog of [`super::form`] looks: as the ones of Rename and Move of a file.

use rune::{
    El, Key, KeyEvent, ScrollSpec, TextStyle, Transition, Tx, TxHandler, col, row, text, text_input,
};
use rust_i18n::t;
use webcyclone_core::api::{
    icons::{ActionIcon, Icon},
    themes::ColorRole,
};
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE};

use super::form::{self, Choice, Field, Form, Line, Table, Tick};
use crate::{
    dialog, icons, scroll_bars,
    surface::{self, CONTROL_RADIUS},
    window::State,
};

pub const FORM: &str = "refactor-form";
pub const TITLE_ID: &str = "refactor-form-title";
pub const ERROR_ID: &str = "refactor-form-error";
pub const LINES_ID: &str = "refactor-form-lines";
pub const TICKS_ID: &str = "refactor-form-ticks";
pub const CANCEL_ID: &str = "refactor-form-cancel";
pub const PREVIEW_ID: &str = "refactor-form-preview";
pub const CONFIRM_ID: &str = "refactor-form-confirm";
pub const ADD_ID: &str = "refactor-form-add";

/// The key of a field.
pub fn field_key(at: usize) -> String {
    format!("refactor-form-field-{at}")
}

/// The key of something that may stand in a field.
pub fn offer_key(field: usize, at: usize) -> String {
    format!("refactor-form-offer-{field}-{at}")
}

/// The keys of a radio button, of a field in the table, and of the buttons behind a row.
pub fn option_key(choice: usize, at: usize) -> String {
    format!("refactor-form-option-{choice}-{at}")
}

pub fn cell_key(row: usize, column: usize) -> String {
    format!("refactor-form-cell-{row}-{column}")
}

pub fn row_key(what: &str, row: usize) -> String {
    format!("refactor-form-row-{what}-{row}")
}

const WIDTH: f32 = 480.;
/// A field of the table, and the dialog that has one.
const CELL: f32 = 150.;
const WIDTH_WITH_A_TABLE: f32 = 760.;
/// The buttons behind a row.
const BUTTON: f32 = 24.;
const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 420.);
/// The list of what was found, or of the check boxes, is as high as this at most; more scrolls.
const LINES_HEIGHT: f32 = 200.;

pub(in crate::editor) fn overlay(s: &State) -> Option<El> {
    let form = s.editor.parts.refactor.form.as_ref()?;
    let look = &s.look;
    Some(dialog::layer("refactor-form-layer", look, card(form, look)))
}

fn close(s: &mut State) {
    form::close(&mut s.editor);
}

/// A button of the dialog. One that stays has the focus in its first field again: the person types on.
fn answer(s: &mut State, tx: &mut Tx, previews: bool) {
    form::answer(&mut s.editor, previews);
    let form = s.editor.parts.refactor.form.as_ref();
    let first = form.filter(|form| form.stays() && !form.fields.is_empty());
    if first.is_some() {
        tx.focus(field_key(0), false);
    }
}

fn card(form: &Form, look: &Look) -> El {
    let mut body = col().gap(10.);
    for (at, field) in form.fields.iter().enumerate() {
        body = body.child(field_view(field, at, form.error.is_some(), look));
    }
    for (at, choice) in form.choices.iter().enumerate() {
        body = body.child(choice_view(choice, at, look));
    }
    if let Some(table) = &form.table {
        body = body.child(table_view(table, form.fields.is_empty(), look));
    }
    if let Some(error) = &form.error {
        let error = text(error.as_str())
            .key(ERROR_ID)
            .role("alert")
            .wrap_anywhere()
            .font(TEXT)
            .color(look.color(ColorRole::Error));
        body = body.child(error);
    }
    if !form.lines.is_empty() {
        let lines = col()
            .key(LINES_ID)
            .role("list")
            .label(form.title.clone())
            .max_h(LINES_HEIGHT)
            .gap(4.)
            .scroll(ScrollSpec::default())
            .children(form.lines.iter().map(|line| {
                text(line.as_str())
                    .role("listitem")
                    .wrap_anywhere()
                    .font(TEXT)
                    .color(look.text())
            }));
        body = body.child(scroll_bars::down(lines, look));
    }
    if !form.ticks.is_empty() {
        let ticks = form.ticks.iter().enumerate();
        let ticks = col()
            .key(TICKS_ID)
            .max_h(LINES_HEIGHT)
            .gap(6.)
            .scroll(ScrollSpec::default())
            .children(ticks.map(|(at, tick)| tick_view(tick, at, look)));
        body = body.child(scroll_bars::down(ticks, look));
    }
    let cancel = t!("editor.refactor.dialog.cancel").into_owned();
    let mut buttons = row().justify_end().gap(8.).child(dialog::button(
        look,
        CANCEL_ID,
        cancel,
        false,
        |s, _| close(s),
    ));
    if let Some(preview) = &form.preview {
        let preview = preview.clone();
        buttons = buttons.child(dialog::button(look, PREVIEW_ID, preview, false, |s, tx| {
            answer(s, tx, true);
        }));
    }
    let has_rows = form
        .table
        .as_ref()
        .is_some_and(|table| !table.rows.is_empty());
    let confirm = form.confirm.clone();
    let confirm = dialog::button(look, CONFIRM_ID, confirm, true, |s, tx| {
        answer(s, tx, false);
    });
    let cross = surface::cross(
        &dialog::cross_key(FORM),
        t!("dialog.close").into_owned(),
        look,
        TxHandler::new(|s: &mut State, _tx: &mut Tx| close(s)),
    );
    surface::springs_in(
        surface::card(look.editor_card(), look),
        Transition::scale(0.94),
    )
    .key(FORM)
    .role("dialog")
    .label(form.title.clone())
    .w(match form.table {
        Some(_) => WIDTH_WITH_A_TABLE,
        None => WIDTH,
    })
    .padding(16.)
    .gap(12.)
    .modal(true, close)
    .child(
        text(form.title.as_str())
            .key(TITLE_ID)
            .role("heading")
            // Space and Return of somebody who typed on press no button of a question.
            .focusable(form.fields.is_empty() && !has_rows)
            .font(TextStyle::new(16., 600.))
            .color(look.text()),
    )
    .child(
        text(form.text.as_str())
            .wrap_anywhere()
            .font(TEXT)
            .color(look.text()),
    )
    .child(body)
    .child(buttons.child(confirm))
    .child(cross)
}

fn field_view(field: &Field, at: usize, has_an_error: bool, look: &Look) -> El {
    let input = text_input(&field.edit, TEXT)
        .key(field_key(at))
        .label(field.label.clone())
        .single_line()
        .grow(1.)
        .caret_color(look.color(ColorRole::Caret))
        .color(look.popup_text())
        .on_edit_opt(move |s: &mut State| {
            let form = s.editor.parts.refactor.form.as_mut()?;
            Some(&mut form.fields.get_mut(at)?.edit)
        })
        .on_input_key(move |s: &mut State, event: &KeyEvent, _tx: &mut Tx| {
            form::key(&mut s.editor, at, event)
        });
    let input = if at == 0 { input.autofocus() } else { input };
    let label = text(field.label.as_str())
        .font(TEXT)
        .color(look.muted())
        .a11y_hidden();
    let offers = field.offers.iter().enumerate();
    col()
        .gap(4.)
        .child(label)
        .child(surface::field_box(has_an_error, look).w_full().child(input))
        .children(offers.map(|(offer, words)| {
            row()
                .key(offer_key(at, offer))
                .role("option")
                .label(words.clone())
                .says_selected(field.chosen == Some(offer))
                .h(24.)
                .px(10.)
                .center_y()
                .radius(CONTROL_RADIUS)
                .fill(surface::row_ground(field.chosen == Some(offer), look))
                .child(text(words.as_str()).font(TEXT).color(look.text()))
                .on_press(move |s: &mut State, _tx: &mut Tx| {
                    form::take_the_offer(&mut s.editor, at, offer);
                })
        }))
}

/// A check box with its words; Space and Return change it as a press does.
fn tick_view(tick: &Tick, at: usize, look: &Look) -> El {
    row()
        .key(tick.key.clone())
        .role("checkbox")
        .label(tick.label.clone())
        .says_checked(tick.is_on)
        .gap(8.)
        .center_y()
        .focusable(true)
        .press_on_return()
        .child(crate::tool_windows::check_box(tick.is_on, look).a11y_hidden())
        .child(
            text(tick.label.as_str())
                .font(TEXT)
                .color(look.text())
                .a11y_hidden(),
        )
        .on_press(move |s: &mut State, _tx: &mut Tx| form::turn(&mut s.editor, at))
}

/// One of several, side by side behind their label.
fn choice_view(choice: &Choice, at: usize, look: &Look) -> El {
    let label = text(choice.label.as_str())
        .font(TEXT)
        .color(look.muted())
        .a11y_hidden();
    let options = choice.options.iter().enumerate();
    let options = options.map(|(option, words)| {
        let is_on = choice.chosen == option;
        row()
            .key(option_key(at, option))
            .role("radio")
            .label(words.clone())
            .says_checked(is_on)
            .h(24.)
            .px(10.)
            .center()
            .radius(CONTROL_RADIUS)
            .fill(surface::row_ground(is_on, look))
            .focusable(true)
            .press_on_return()
            .on_press(move |s: &mut State, _tx: &mut Tx| form::choose(&mut s.editor, at, option))
            .child(
                text(words.as_str())
                    .font(TEXT)
                    .color(look.text())
                    .a11y_hidden(),
            )
    });
    row().gap(8.).center_y().child(label).child(
        row()
            .role("radiogroup")
            .label(choice.label.clone())
            .gap(4.)
            .children(options),
    )
}

/// The rows of fields under their heads, and the button that adds one.
fn table_view(table: &Table, takes_the_focus: bool, look: &Look) -> El {
    let heads = table.columns.iter().map(|head| {
        text(head.as_str())
            .font(TEXT)
            .color(look.muted())
            .w(CELL)
            .a11y_hidden()
    });
    let rows = table.rows.iter().enumerate();
    let rows = rows.map(|(at, line)| line_view(table, line, at, takes_the_focus && at == 0, look));
    let rows = col()
        .role("list")
        .label(table.label.clone())
        .max_h(LINES_HEIGHT)
        .gap(6.)
        .scroll(ScrollSpec::default())
        .children(rows);
    let add = dialog::button(look, ADD_ID, table.add.clone(), false, |s, tx| {
        if let Some(at) = form::add_a_row(&mut s.editor) {
            tx.focus(cell_key(at, 0), false);
        }
    });
    let mut view = col().gap(6.);
    if !table.rows.is_empty() {
        view = view
            .child(row().gap(8.).children(heads))
            .child(scroll_bars::down(rows, look));
    }
    view.child(row().child(add))
}

fn line_view(table: &Table, line: &Line, at: usize, takes_the_focus: bool, look: &Look) -> El {
    let cells = line.cells.iter().enumerate().map(|(column, cell)| {
        let input = text_input(cell, TEXT)
            .key(cell_key(at, column))
            .label(table.columns[column].clone())
            .single_line()
            .grow(1.)
            .caret_color(look.color(ColorRole::Caret))
            .color(look.popup_text())
            .on_edit_opt(move |s: &mut State| {
                let form = s.editor.parts.refactor.form.as_mut()?;
                form.table.as_mut()?.rows.get_mut(at)?.cells.get_mut(column)
            })
            .on_input_key(move |s: &mut State, event: &KeyEvent, tx: &mut Tx| {
                match event.key {
                    Key::Enter => answer(s, tx, false),
                    Key::Up | Key::Down if event.mods.alt => {
                        let is_down = event.key == Key::Down;
                        if let Some(to) = form::move_the_row(&mut s.editor, at, is_down) {
                            tx.focus(cell_key(to, column), false);
                        }
                    }
                    _ => return false,
                }
                true
            });
        let input = match takes_the_focus && column == 0 {
            true => input.autofocus(),
            false => input,
        };
        surface::field_box(false, look).w(CELL).child(input)
    });
    let button = |what: &str, label: String, icon, pressed: TxHandler| {
        row()
            .key(row_key(what, at))
            .role("button")
            .label(label)
            .size(BUTTON, BUTTON)
            .center()
            .radius(CONTROL_RADIUS)
            .hover(look.button_hover())
            .focusable(true)
            .press_on_return()
            .on_press(pressed)
            .child(icons::element(&Icon::Action(icon), look.dark, 16.).a11y_hidden())
    };
    let moves = |down: bool| {
        TxHandler::new(move |s: &mut State, _: &mut Tx| {
            form::move_the_row(&mut s.editor, at, down);
        })
    };
    let removes = TxHandler::new(move |s: &mut State, tx: &mut Tx| {
        match form::remove_the_row(&mut s.editor, at) {
            Some(next) => tx.focus(cell_key(next, 0), false),
            None => tx.focus(ADD_ID, false),
        }
    });
    let label = t!("editor.refactor.form.up").into_owned();
    let up = button("up", label, ActionIcon::Previous, moves(false));
    let label = t!("editor.refactor.form.down").into_owned();
    let down = button("down", label, ActionIcon::Next, moves(true));
    let label = t!("editor.refactor.form.remove").into_owned();
    let remove = button("remove", label, ActionIcon::Close, removes);
    row()
        .role("listitem")
        .gap(8.)
        .center_y()
        .children(cells)
        .child(row().children([up, down, remove]))
}

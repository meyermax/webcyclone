//! How a dialog of [`super::form`] looks: as the ones of Rename and Move of a file.

use rune::{
    El, KeyEvent, ScrollSpec, TextStyle, Transition, Tx, TxHandler, col, row, text, text_input,
};
use rust_i18n::t;
use webcyclone_core::api::themes::ColorRole;
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE};

use super::form::{self, Field, Form, Tick};
use crate::{
    dialog, scroll_bars,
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

/// The key of a field.
pub fn field_key(at: usize) -> String {
    format!("refactor-form-field-{at}")
}

/// The key of something that may stand in a field.
pub fn offer_key(field: usize, at: usize) -> String {
    format!("refactor-form-offer-{field}-{at}")
}

const WIDTH: f32 = 480.;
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

/// A button of the dialog. One that says what is wrong has the focus in its first field again: the person types on.
fn answer(s: &mut State, tx: &mut Tx, previews: bool) {
    form::answer(&mut s.editor, previews);
    let form = s.editor.parts.refactor.form.as_ref();
    if form.is_some_and(|form| form.error.is_some() && !form.fields.is_empty()) {
        tx.focus(field_key(0), false);
    }
}

fn card(form: &Form, look: &Look) -> El {
    let mut body = col().gap(10.);
    for (at, field) in form.fields.iter().enumerate() {
        body = body.child(field_view(field, at, form.error.is_some(), look));
    }
    if let Some(error) = &form.error {
        let error = text(error.as_str())
            .key(ERROR_ID)
            .role("alert")
            .wrap()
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
                    .wrap()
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
    .w(WIDTH)
    .padding(16.)
    .gap(12.)
    .modal(true, close)
    .child(
        text(form.title.as_str())
            .key(TITLE_ID)
            .role("heading")
            // Space and Return of somebody who typed on press no button of a question.
            .focusable(form.fields.is_empty())
            .font(TextStyle::new(16., 600.))
            .color(look.text()),
    )
    .child(
        text(form.text.as_str())
            .wrap()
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

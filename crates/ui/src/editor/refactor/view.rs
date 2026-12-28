//! The dialogs of the refactorings (N17, docs/decisions/0187): Rename and Move of a file or a directory, and the question
//! about the names of a file that was pasted elsewhere. A card over the window; Escape and a press outside of it change
//! nothing.

use rune::{El, KeyEvent, TextStyle, Transition, Tx, TxHandler, col, row, text, text_input};
use rust_i18n::t;
use webcyclone_core::api::themes::ColorRole;
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE};

use super::asked::{self, Dialog, Kind, WhereTo};
use crate::{
    dialog::{self, Words},
    surface::{self, CONTROL_RADIUS},
    window::State,
};

/// The keys of the dialogs Rename and Move.
pub const DIALOG: &str = "refactor-dialog";
pub const TITLE_ID: &str = "refactor-title";
pub const FIELD_ID: &str = "refactor-field";
pub const ERROR_ID: &str = "refactor-error";
pub const REFERENCES_ID: &str = "refactor-references";
pub const MENTIONS_ID: &str = "refactor-mentions";
pub const REFACTOR_ID: &str = "refactor-confirm";
pub const CANCEL_ID: &str = "refactor-cancel";
/// The button Preview of the dialogs and of the question.
pub const PREVIEW_ID: &str = "refactor-preview";
/// The question about the names.
pub const NAMES_ID: &str = "refactor-names-question";
pub const NAMES_DETAIL_ID: &str = "refactor-names-detail";
pub const UPDATE_ID: &str = "refactor-names-update";
pub const MOVE_ONLY_ID: &str = "refactor-names-leave";

/// The key of a directory of the list under the field.
pub fn directory_key(index: usize) -> String {
    format!("refactor-directory-{index}")
}

const WIDTH: f32 = 480.;
const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 420.);

fn close(s: &mut State) {
    asked::close(&mut s.editor);
}

/// Whether a dialog of the refactorings is open.
pub fn is_asked(s: &State) -> bool {
    s.editor.parts.refactor.dialog.is_some()
}

pub(in crate::editor) fn overlay(s: &State) -> Option<El> {
    let look = &s.look;
    let card = match s.editor.parts.refactor.dialog.as_ref()? {
        Dialog::WhereTo(dialog) => where_to(dialog, look),
        Dialog::Names { change, plan } => {
            let (places, files) = plan.count();
            let detail = t!(
                "editor.refactor.names.detail",
                from = change.from,
                to = change.to,
                places = places,
                files = files
            );
            names(&detail, true, look)
        }
        Dialog::NamesOfSeveral {
            paths,
            directory,
            places,
        } => {
            let to = match directory.as_str() {
                "" => t!("editor.refactor.names.root"),
                directory => directory.into(),
            };
            let detail = t!(
                "editor.refactor.names.several",
                count = paths.len(),
                to = to,
                places = places
            );
            names(&detail, false, look)
        }
    };
    Some(dialog::layer("refactor-layer", look, card))
}

/// The question about the names; `previews`: with the button that shows the places first, which one move at a time has.
fn names(detail: &str, previews: bool, look: &Look) -> El {
    let title = t!("editor.refactor.names.title").into_owned();
    let words = Words {
        key: "refactor-names",
        title_key: NAMES_ID,
        title: &title,
        detail_key: NAMES_DETAIL_ID,
        detail,
        is_private: false,
    };
    let answer = |id: &str, label: String, is_main: bool, references: bool, previews: bool| {
        dialog::button(look, id, label, is_main, move |s, _| {
            asked::answer_the_names(&mut s.editor, references, previews);
        })
    };
    let cancel = t!("editor.refactor.dialog.cancel").into_owned();
    let leave = t!("editor.refactor.names.leave").into_owned();
    let preview = t!("editor.refactor.dialog.preview").into_owned();
    let update = t!("editor.refactor.names.update").into_owned();
    let buttons = [
        Some(dialog::button(look, CANCEL_ID, cancel, false, |s, _| {
            close(s)
        })),
        Some(answer(MOVE_ONLY_ID, leave, false, false, false)),
        previews.then(|| answer(PREVIEW_ID, preview, false, true, true)),
        Some(answer(UPDATE_ID, update, true, true, false)),
    ];
    dialog::card(look, words, close, buttons.into_iter().flatten())
}

/// Rename and Move.
fn where_to(dialog: &WhereTo, look: &Look) -> El {
    let title = match (dialog.kind, dialog.is_directory) {
        (Kind::Rename, _) => t!("editor.refactor.dialog.rename"),
        (Kind::Move, _) => t!("editor.refactor.dialog.move"),
    };
    let name = &dialog.name;
    let label = match (dialog.kind, dialog.is_directory) {
        (Kind::Move, _) if !dialog.others.is_empty() => t!(
            "editor.refactor.dialog.move_several",
            count = dialog.others.len() + 1
        ),
        (Kind::Rename, false) => t!("editor.refactor.dialog.rename_file", name = name),
        (Kind::Rename, true) => t!("editor.refactor.dialog.rename_directory", name = name),
        (Kind::Move, false) => t!("editor.refactor.dialog.move_file", name = name),
        (Kind::Move, true) => t!("editor.refactor.dialog.move_directory", name = name),
    };
    let input = text_input(&dialog.field, TEXT)
        .key(FIELD_ID)
        .label(label.clone().into_owned())
        .single_line()
        .grow(1.)
        .caret_color(look.color(ColorRole::Caret))
        .color(look.popup_text())
        .autofocus()
        .on_edit_opt(|s: &mut State| asked::where_to(&mut s.editor).map(|dialog| &mut dialog.field))
        .on_input_key(|s: &mut State, event: &KeyEvent, _tx: &mut Tx| {
            asked::key(&mut s.editor, event)
        });
    let mut field = col().gap(4.).child(
        surface::field_box(dialog.error.is_some(), look)
            .w_full()
            .child(input),
    );
    if let Some(error) = &dialog.error {
        let error = text(error.as_str())
            .key(ERROR_ID)
            .role("alert")
            .wrap_anywhere()
            .font(TEXT)
            .color(look.color(ColorRole::Error));
        field = field.child(error);
    }
    for (index, directory) in dialog.directories.iter().enumerate() {
        field = field.child(offered(
            index,
            directory,
            dialog.chosen == Some(index),
            look,
        ));
    }
    let references = t!("editor.refactor.dialog.references").into_owned();
    let mentions = t!("editor.refactor.dialog.mentions").into_owned();
    let ticks = col()
        .gap(6.)
        .child(tick(
            REFERENCES_ID,
            references,
            dialog.references,
            look,
            |dialog| &mut dialog.references,
        ))
        .child(tick(
            MENTIONS_ID,
            mentions,
            dialog.mentions,
            look,
            |dialog| &mut dialog.mentions,
        ));
    let cancel = t!("editor.refactor.dialog.cancel").into_owned();
    let preview = t!("editor.refactor.dialog.preview").into_owned();
    let confirm = t!("editor.refactor.dialog.refactor").into_owned();
    let buttons = row()
        .justify_end()
        .gap(8.)
        .child(dialog::button(look, CANCEL_ID, cancel, false, |s, _| {
            close(s)
        }))
        // What several moves change is not shown together.
        .children(dialog.others.is_empty().then(|| {
            dialog::button(look, PREVIEW_ID, preview, false, |s, _| {
                asked::refactor(&mut s.editor, true);
            })
        }))
        .child(dialog::button(look, REFACTOR_ID, confirm, true, |s, _| {
            asked::refactor(&mut s.editor, false);
        }));
    let cross = surface::cross(
        &dialog::cross_key(DIALOG),
        t!("dialog.close").into_owned(),
        look,
        TxHandler::new(|s: &mut State, _tx: &mut Tx| close(s)),
    );
    surface::springs_in(
        surface::card(look.editor_card(), look),
        Transition::scale(0.94),
    )
    .key(DIALOG)
    .role("dialog")
    .label(title.clone().into_owned())
    .w(WIDTH)
    .padding(16.)
    .gap(12.)
    .modal(true, close)
    .child(
        text(title)
            .key(TITLE_ID)
            .role("heading")
            .font(TextStyle::new(16., 600.))
            .color(look.text()),
    )
    .child(
        text(label)
            .wrap_anywhere()
            .font(TEXT)
            .color(look.text())
            .a11y_hidden(),
    )
    .child(field)
    .child(ticks)
    .child(buttons)
    .child(cross)
}

/// A directory of the list under the field.
fn offered(index: usize, directory: &str, is_on: bool, look: &Look) -> El {
    let chosen = directory.to_owned();
    row()
        .key(directory_key(index))
        .role("option")
        .label(directory.to_owned())
        .says_selected(is_on)
        .h(24.)
        .px(10.)
        .center_y()
        .radius(CONTROL_RADIUS)
        .fill(surface::row_ground(is_on, look))
        .child(text(directory).font(TEXT).color(look.text()))
        .on_press(move |s: &mut State, _tx: &mut Tx| {
            if let Some(dialog) = asked::where_to(&mut s.editor) {
                asked::choose(dialog, &chosen);
            }
        })
}

/// A check box with its words; Space and Return change it as a press does.
fn tick(
    id: &'static str,
    label: String,
    is_on: bool,
    look: &Look,
    value: fn(&mut WhereTo) -> &mut bool,
) -> El {
    row()
        .key(id)
        .role("checkbox")
        .label(label.clone())
        .says_checked(is_on)
        .gap(8.)
        .center_y()
        .focusable(true)
        .press_on_return()
        .child(crate::tool_windows::check_box(is_on, look).a11y_hidden())
        .child(text(label).font(TEXT).color(look.text()).a11y_hidden())
        .on_press(move |s: &mut State, _tx: &mut Tx| {
            if let Some(dialog) = asked::where_to(&mut s.editor) {
                let value = value(dialog);
                *value = !*value;
            }
        })
}

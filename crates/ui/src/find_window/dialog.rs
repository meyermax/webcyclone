//! Find Usages Settings (N32, NV-42): what Find Usages looks for, where, and what becomes of the answer. Find keeps the
//! choice for the next times and looks for the name; Escape leaves everything as it was.

use rune::{El, Key, KeyEvent, Mods, TextStyle, Tx, TxHandler, el, row, text};
use rust_i18n::t;
use webcyclone_core::api::languages::Location;
use webcyclone_view_api::{Look, UI_TEXT_SIZE};

use super::{
    ask_usages,
    options::{Files, Options},
    usages,
};
use crate::{
    editor::find::history::{Step, list, step},
    find_in_files::check,
    icons,
    surface::{self, CONTROL_RADIUS, Face},
    window::State,
};

/// The keys of the dialog and of its parts.
pub const DIALOG: &str = "find-usages-settings";
pub const USAGES: &str = "find-usages-settings-usages";
pub const TEXTS: &str = "find-usages-settings-texts";
pub const SCOPE: &str = "find-usages-settings-scope";
pub const SKIPS_ONE: &str = "find-usages-settings-skip-one";
pub const NEW_TAB: &str = "find-usages-settings-new-tab";
pub const FIND: &str = "find-usages-settings-find";
pub const CANCEL: &str = "find-usages-settings-cancel";

const WIDTH: f32 = 440.;
const PADDING: f32 = 16.;
const ROW: f32 = 26.;
const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 400.);

/// The open dialog.
pub struct Dialog {
    name: String,
    at: Location,
    options: Options,
    /// The row of the open list of the scopes.
    choosing: Option<usize>,
    return_to: Option<String>,
}

impl Dialog {
    pub fn options(&self) -> Options {
        self.options
    }
}

/// Opens it for the name at the caret, if there is one.
pub(super) fn open(s: &mut State, tx: &mut Tx) {
    if let Some((name, at)) = usages::name_at_the_caret(s) {
        let return_to = tx.focused().map(str::to_owned);
        open_for(s, name, at, None, return_to);
    }
}

/// Opens it for a name at a place; `options`: of a search before, else the ones that are kept; `return_to`: what gets
/// the focus back, else the text.
pub fn open_for(
    s: &mut State,
    name: String,
    at: Location,
    options: Option<Options>,
    return_to: Option<String>,
) {
    let Some(project) = &s.project else {
        return;
    };
    let options = options.unwrap_or_else(|| Options::read(&project.settings));
    s.find_window.dialog = Some(Dialog {
        name,
        at,
        options,
        choosing: None,
        return_to,
    });
}

fn close(s: &mut State, tx: &mut Tx) {
    let Some(dialog) = s.find_window.dialog.take() else {
        return;
    };
    match dialog.return_to {
        Some(key) => tx.return_focus(key, false),
        None => crate::shell::focus_editors(s, tx),
    }
}

/// Keeps the choice and looks for the name.
fn find(s: &mut State, tx: &mut Tx) {
    let Some(dialog) = &s.find_window.dialog else {
        return;
    };
    let options = dialog.options;
    if !can_find(options) {
        return;
    }
    let (name, at) = (dialog.name.clone(), dialog.at.clone());
    close(s, tx);
    options.keep(s);
    ask_usages(s, name, at, options, None);
}

/// Something has to be looked for.
fn can_find(options: Options) -> bool {
    options.usages || options.texts
}

/// Turns a check box.
fn turn(s: &mut State, of: fn(&mut Options) -> &mut bool) {
    if let Some(dialog) = &mut s.find_window.dialog {
        let is_on = of(&mut dialog.options);
        *is_on = !*is_on;
    }
}

fn choose_the_scope(s: &mut State) {
    if let Some(dialog) = &mut s.find_window.dialog {
        let files = dialog.options.files;
        let at = Files::ALL.iter().position(|it| *it == files);
        dialog.choosing = match dialog.choosing {
            None => at,
            Some(_) => None,
        };
    }
}

fn look_in(s: &mut State, at: usize) {
    if let Some(dialog) = &mut s.find_window.dialog {
        dialog.choosing = None;
        dialog.options.files = Files::ALL.get(at).copied().unwrap_or(Files::Project);
    }
}

fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(dialog) = &mut s.find_window.dialog else {
        return false;
    };
    if let Some(at) = dialog.choosing.take() {
        match step(event, at, Files::ALL.len()) {
            Step::To(at) => dialog.choosing = Some(at),
            Step::Take => look_in(s, at),
            Step::Close | Step::Other => {}
        }
        return true;
    }
    if event.key == Key::Enter && event.mods == Mods::NONE {
        find(s, tx);
        return true;
    }
    false
}

/// The dialog over the window.
pub fn overlay(s: &State) -> Option<El> {
    let dialog = s.find_window.dialog.as_ref()?;
    let look = &s.look;
    let options = dialog.options;
    let title = t!("find_usages.title", name = dialog.name).into_owned();
    let find_title = t!("find_usages.find").into_owned();
    let cancel = t!("find_usages.cancel").into_owned();
    let buttons = row()
        .w_full()
        .gap(8.)
        .mt(8.)
        .child(el().grow(1.))
        .child(surface::button(
            CANCEL,
            cancel,
            Face::Plain,
            look,
            TxHandler::new(close),
        ))
        .child(surface::button_while(
            can_find(options),
            FIND,
            find_title,
            Face::Main,
            look,
            TxHandler::new(find),
        ));
    let line = |key: &str, says: String, is_on: bool, pressed: fn(&mut State)| {
        row()
            .h(ROW)
            .center_y()
            .child(check(key, &says, is_on, look, pressed))
    };
    let card = surface::card(look.popup(), look)
        .key(DIALOG)
        .role("dialog")
        .label(title.clone())
        .w(WIDTH)
        .padding(PADDING)
        .focusable(true)
        .autofocus()
        .no_focus_ring()
        .modal_tx(true, close)
        .on_key(key)
        .child(
            text(title)
                .role("heading")
                .font(TextStyle::new(UI_TEXT_SIZE, 600.))
                .color(look.popup_text())
                .truncate(),
        )
        .child(el().h(8.))
        .child(line(
            USAGES,
            t!("find_usages.usages").into_owned(),
            options.usages,
            |s| turn(s, |options| &mut options.usages),
        ))
        .child(line(
            TEXTS,
            t!("find_usages.texts").into_owned(),
            options.texts,
            |s| turn(s, |options| &mut options.texts),
        ))
        .child(scope(options.files, look))
        .child(line(
            SKIPS_ONE,
            t!("find_usages.skip_one").into_owned(),
            options.skips_one,
            |s| turn(s, |options| &mut options.skips_one),
        ))
        .child(line(
            NEW_TAB,
            t!("find_usages.new_tab").into_owned(),
            options.new_tab,
            |s| turn(s, |options| &mut options.new_tab),
        ))
        .child(buttons);
    let placed = surface::over("find-usages-settings-layer", look, card);
    let Some(at) = dialog.choosing else {
        return Some(placed);
    };
    let scopes = Files::ALL.map(Files::title);
    let scopes = list(look, &scopes, at, SCOPE.into(), look_in);
    Some(placed.child(scopes))
}

/// The row with the button that opens the list of the scopes.
fn scope(files: Files, look: &Look) -> El {
    let title = files.title();
    let chooser = row()
        .key(SCOPE)
        .role("button")
        .label(title.clone())
        .h(24.)
        .px(8.)
        .gap(4.)
        .center_y()
        .radius(CONTROL_RADIUS)
        .border(1., look.field_border())
        .hover(look.button_hover())
        .keyboard_focus_only()
        .on_press(|s: &mut State, _: &mut Tx| choose_the_scope(s))
        .child(text(title).font(TEXT).color(look.text()).a11y_hidden())
        .child(
            icons::chevron(true)
                .element(look.dark, 12., Some(look.muted()))
                .a11y_hidden(),
        );
    row()
        .h(ROW + 8.)
        .gap(8.)
        .center_y()
        .child(
            text(t!("find_usages.scope").into_owned())
                .font(TEXT)
                .color(look.text()),
        )
        .child(chooser)
}

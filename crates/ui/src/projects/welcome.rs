//! The window without a project (UI-8, docs/decisions/0038): what the program shows when it starts without a directory and
//! when the last project closes. At its left there are Open Project…, New Project… (U53)
//! and Clone Repository… (G50) with their keys; at its
//! right the recent projects with their paths, one click away, and a field that looks for one (U21, docs/decisions/0191):
//! the list of the button of a project (`crate::switcher`), as a part of this window. The messages of the start and of an
//! opening that did not work are its cards.

use rune::{El, TextStyle, Tx, TxHandler, col, el, row, text};
use rust_i18n::t;
use webcyclone_core::ContextKeys;

use super::{here, plugin};
use crate::{
    dialog::button,
    palettes::keys,
    surface::{self, Face},
    switcher,
    window::State,
};

/// The content of the window: its label says that no project is open.
pub const WELCOME_ID: &str = "welcome";
/// The buttons of its actions.
pub const WELCOME_OPEN_ID: &str = "welcome-open-project";
pub const WELCOME_NEW_ID: &str = "welcome-new-project";
pub const WELCOME_CLONE_ID: &str = "welcome-clone-repository";

/// The size of the window.
pub const SIZE: (f32, f32) = (860., 540.);

/// Where the actions begin and how wide their part is: at the left, so that the cards of the messages at the right do not
/// cover them (docs/decisions/0044).
const LEFT: f32 = 40.;
const WIDTH: f32 = 320.;

pub(super) fn view(s: &State) -> El {
    let look = &s.look;
    let title = t!("welcome.title").into_owned();
    let list = switcher::of_the_window(s).map(|list| list.grow(1.).min_w(0.).h_full());
    let line = el().w(1.).h_full().fill(look.border());
    row()
        .key(WELCOME_ID)
        .role("group")
        .label(title.clone())
        .grow(1.)
        .min_h(0.)
        .w_full()
        .fill(look.editor_card())
        .child(actions(s, title))
        .children(list.into_iter().flat_map(|list| [line.clone(), list]))
}

fn actions(s: &State, title: String) -> El {
    let look = &s.look;
    col()
        .w(WIDTH)
        .h_full()
        .justify_center()
        .pl(LEFT)
        .gap(24.)
        .child(
            col()
                .gap(8.)
                .child(
                    text(crate::t_app_name())
                        .role("heading")
                        .font(TextStyle::new(24., 400.))
                        .color(look.text()),
                )
                .child(
                    text(title)
                        .font(TextStyle::new(14., 400.))
                        .color(look.muted())
                        .a11y_hidden(),
                ),
        )
        .child(
            col()
                .gap(12.)
                .child(action(
                    s,
                    WELCOME_OPEN_ID,
                    plugin::OPEN_PROJECT,
                    t!("commands.open_project").into_owned(),
                    true,
                ))
                .child(action(
                    s,
                    WELCOME_NEW_ID,
                    plugin::NEW_PROJECT,
                    t!("commands.new_project").into_owned(),
                    false,
                ))
                .child(action(
                    s,
                    WELCOME_CLONE_ID,
                    plugin::CLONE,
                    t!("commands.clone_repository").into_owned(),
                    false,
                )),
        )
}

/// A button of a command with its keys beside it.
fn action(s: &State, key: &str, command: &'static str, label: String, is_main: bool) -> El {
    let keymap = s.projects.process().map(|process| process.keymap.keymap());
    let shortcut = keymap.and_then(|keymap| keymap.shortcuts(command).first().map(keys::label));
    let mut line = row().center_y().gap(12.).child(button(
        &s.look,
        key,
        label,
        is_main,
        move |s: &mut State, tx: &mut Tx| {
            here::run_bound(s, command, &ContextKeys::default(), tx);
        },
    ));
    if let Some(shortcut) = shortcut {
        line = line.child(surface::key_plates(&shortcut, &s.look));
    }
    line
}

/// A lower button of the settings window: with a border, or without a ground.
pub(crate) fn small_button(
    s: &State,
    key: &str,
    label: String,
    face: Face,
    pressed: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    surface::small(surface::button(
        key,
        label,
        face,
        &s.look,
        TxHandler::new(pressed),
    ))
}

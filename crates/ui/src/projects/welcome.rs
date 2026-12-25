//! The window without a project (UI-8, docs/decisions/0038): what the program shows when it starts without a directory and
//! when the last project closes. Its actions, Open Project…, Clone Repository… (G50) and Recent Projects, with their keys beside them, on the
//! ground of the editors, as in `main`. The messages of the start and of an opening that did not work are its cards.

use rune::{El, TextStyle, Tx, TxHandler, col, row, text};
use rust_i18n::t;
use webcyclone_core::ContextKeys;

use super::{here, plugin};
use crate::{
    dialog::button,
    palettes::keys,
    surface::{self, Face},
    window::State,
};

/// The content of the window: its label says that no project is open.
pub const WELCOME_ID: &str = "welcome";
/// The buttons of its actions.
pub const WELCOME_OPEN_ID: &str = "welcome-open-project";
pub const WELCOME_CLONE_ID: &str = "welcome-clone-repository";
pub const WELCOME_RECENT_ID: &str = "welcome-recent-projects";

/// The size of the window.
pub const SIZE: (f32, f32) = (760., 480.);

/// Where the content begins: at the left, so that the cards of the messages at the right do not cover the buttons
/// (docs/decisions/0044).
const LEFT: f32 = 64.;

pub(super) fn view(s: &State) -> El {
    let look = &s.look;
    let title = t!("welcome.title").into_owned();
    col()
        .key(WELCOME_ID)
        .role("group")
        .label(title.clone())
        .grow(1.)
        .min_h(0.)
        .w_full()
        .fill(look.editor_card())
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
                    WELCOME_CLONE_ID,
                    plugin::CLONE,
                    t!("commands.clone_repository").into_owned(),
                    false,
                ))
                .child(action(
                    s,
                    WELCOME_RECENT_ID,
                    plugin::RECENT_PROJECTS,
                    t!("commands.recent_projects").into_owned(),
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

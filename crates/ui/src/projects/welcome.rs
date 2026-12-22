//! The window without a project (UI-8, docs/decisions/0038): what the program shows when it starts without a directory and
//! when the last project closes. Two actions, Open Project… and Recent Projects, with their keys beside them, on the
//! system material of the underlay (`docs/plans/stage-s.md`). The messages of the start and of an opening that did not
//! work are its cards.

use rune::{Color, El, TextStyle, Tx, col, row, text};
use rust_i18n::t;
use webcyclone_core::ContextKeys;

use super::{here, plugin};
use crate::{palettes::keys, window::State};

/// The content of the window: its label says that no project is open.
pub const WELCOME_ID: &str = "welcome";
/// The buttons of its two actions.
pub const WELCOME_OPEN_ID: &str = "welcome-open-project";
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
        .justify_center()
        .pl(LEFT)
        .gap(24.)
        .child(
            col()
                .gap(6.)
                .child(
                    text(crate::t_app_name())
                        .role("heading")
                        .font(TextStyle::new(26., 600.))
                        .color(look.text()),
                )
                .child(
                    text(title)
                        .font(TextStyle::new(13., 420.))
                        .color(look.muted())
                        .a11y_hidden(),
                ),
        )
        .child(
            col()
                .gap(10.)
                .child(action(
                    s,
                    WELCOME_OPEN_ID,
                    plugin::OPEN_PROJECT,
                    t!("commands.open_project").into_owned(),
                    true,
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
        s,
        key,
        label,
        is_main,
        move |s: &mut State, tx: &mut Tx| {
            here::run_bound(s, command, &ContextKeys::default(), tx);
        },
    ));
    if let Some(shortcut) = shortcut {
        line = line.child(
            text(shortcut)
                .font(TextStyle::new(12., 450.))
                .color(s.look.muted()),
        );
    }
    line
}

/// A lower button without the accent, for the settings window.
pub(crate) fn small_button(
    s: &State,
    key: &str,
    label: String,
    pressed: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    button(s, key, label, false, pressed).h(24.).px(10.)
}

/// A button of the windows of the program: the main one with the accent, the others with a border.
pub(super) fn button(
    s: &State,
    key: &str,
    label: String,
    is_main: bool,
    pressed: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let look = &s.look;
    let accent = look.accent();
    let (fill, border, color) = match is_main {
        true => (
            accent,
            accent,
            look.color(webcyclone_core::api::themes::ColorRole::AccentForeground),
        ),
        false => (Color::TRANSPARENT, look.border(), look.text()),
    };
    let hovered = match is_main {
        true => accent.alpha(0.85),
        false => look.hover(),
    };
    row()
        .key(key.to_owned())
        .h(28.)
        .px(14.)
        .center()
        .radius(6.)
        .fill(fill)
        .border(1., border)
        .hover(hovered)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .press_on_return()
        .on_press(pressed)
        .child(
            text(label)
                .font(TextStyle::new(13., 500.))
                .color(color)
                .a11y_hidden(),
        )
}

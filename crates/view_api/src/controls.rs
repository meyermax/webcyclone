//! The buttons with a text, of the windows of the core and of the views of plugins alike (RS-12, docs/decisions/0173).
//! The numbers and the colors are the ones of gpui-kit in `main`: `third_party/gpui-component/src/button/button.rs`.

use rune::{Color, El, TextStyle, TxHandler, row, text};
use webcyclone_plugin_api::themes::ColorRole;

use crate::theme::Look;

/// The radius of a button and of a field.
pub const RADIUS: f32 = 6.;
/// The text of a button and of a field.
pub const TEXT: TextStyle = TextStyle::new(14., 400.);

/// How a button is filled: the one the person is expected to press, one with a border, one that does what cannot be
/// undone, one without a ground at rest.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Face {
    Main,
    Plain,
    Danger,
    Ghost,
}

/// A button with a text, 32 high; [`small`] makes it 24 high.
pub fn button(key: &str, label: String, face: Face, look: &Look, pressed: TxHandler) -> El {
    let outline = look.field_border();
    let (accent, error) = (look.accent(), look.color(ColorRole::Error));
    let (ground, hovered, color) = match face {
        Face::Main => (accent, accent.alpha(0.9), look.on_accent()),
        Face::Plain => (look.field(), outline.alpha(0.5), look.text()),
        Face::Danger => (error.alpha(0.2), error.alpha(0.3), error),
        Face::Ghost => (Color::TRANSPARENT, look.button_hover(), look.text()),
    };
    let border = match face {
        Face::Plain => outline,
        _ => Color::TRANSPARENT,
    };
    shape(key, label, (ground, border, color))
        .hover_fill(hovered)
        .focusable(true)
        .press_on_return()
        .on_press(pressed)
}

/// The same button while it cannot be pressed: pale.
pub fn idle_button(key: &str, label: String, face: Face, look: &Look) -> El {
    let none = Color::TRANSPARENT;
    let (ground, border) = match face {
        Face::Main => (look.accent().alpha(0.15), none),
        Face::Plain => (halved(look.field()), look.field_border().alpha(0.5)),
        Face::Danger => (look.color(ColorRole::Error).alpha(0.03), none),
        Face::Ghost => (none, none),
    };
    shape(key, label, (ground, border, look.muted().alpha(0.5))).disabled(true)
}

/// [`button`] while `is_ready`, [`idle_button`] otherwise.
pub fn button_while(
    is_ready: bool,
    key: &str,
    label: String,
    face: Face,
    look: &Look,
    pressed: TxHandler,
) -> El {
    match is_ready {
        true => button(key, label, face, look, pressed),
        false => idle_button(key, label, face, look),
    }
}

/// A button of a row, of a toolbar or of a tool window.
pub fn small(button: El) -> El {
    button.h(24.).px(8.)
}

fn halved(color: Color) -> Color {
    color.alpha(color.a / 2.)
}

fn shape(key: &str, label: String, (ground, border, color): (Color, Color, Color)) -> El {
    row()
        .key(key.to_owned())
        .h(32.)
        .px(10.)
        .center()
        .radius(RADIUS)
        .fill(ground)
        .border(1., border)
        .role("button")
        .label(label.clone())
        .child(text(label).font(TEXT).color(color).nowrap().a11y_hidden())
}

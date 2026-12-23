//! What lies over the window (RS-12, docs/decisions/0173): the palettes, the dialogs, the settings, the list of projects
//! and the popups of the language server are opaque and dim the window as the ones of `main`. The numbers are the ones of
//! gpui-kit there: `third_party/gpui-component/src/{dialog/dialog,command/state,kbd,button/button}.rs`.

use rune::{Anim, Color, El, Shadow, TextStyle, Transition, TxHandler, col, el, row, text};
use rune_kit::{Kit, PaletteSeed};
use webcyclone_core::api::themes::ColorRole;
use webcyclone_view_api::Look;

use crate::icons;

/// The radius of a card over the window, of a field or a button, of a row of a list in a card.
pub const RADIUS: f32 = 8.;
pub const CONTROL_RADIUS: f32 = 6.;
pub const ROW_RADIUS: f32 = 4.;
/// Between a dialog and the edges of the window, at least.
const MARGIN: f32 = 16.;
/// Between the edge of a list in a card and its rows.
pub const LIST_PADDING: f32 = 4.;
/// The row of a query, with the line under it; a row of one line in the list below it; a heading there.
pub const QUERY_HEIGHT: f32 = 37.;
pub const ROW_HEIGHT: f32 = 33.;
pub const HEADING_HEIGHT: f32 = 31.;
/// Between an edge of a row and what it shows.
pub const ROW_PADDING: f32 = 8.;

/// How much black lies over the window under a dialog or a palette.
pub fn dimming(look: &Look) -> Color {
    Color::BLACK.alpha(if look.dark { 0.2 } else { 0.05 })
}

/// An opaque card over the window with this ground: nothing under it is seen through it.
pub fn card(ground: Color, look: &Look) -> El {
    let shadow = |y, blur, spread| Shadow {
        x: 0.,
        y,
        blur,
        spread,
        color: Color::BLACK.alpha(0.1),
        inset: false,
    };
    col()
        .radius(RADIUS)
        .clip_rounded(RADIUS)
        .fill(ground.alpha(1.))
        .border(1., look.border())
        .box_shadow(shadow(20., 25., -5.))
        .box_shadow(shadow(8., 10., -6.))
}

/// How a card comes over the window: with the spring of its size or of its place, opaque from its first frame, and it is
/// gone in one frame, so the text of the card and the one of the window are never seen through each other. Rune would
/// fade it in and out otherwise, as it does every element that says nothing.
pub fn springs_in(card: El, transition: Transition) -> El {
    card.transition(transition)
        .transition_opacity_motion(Anim::INSTANT, Anim::INSTANT)
        .instant_changes()
}

/// The layer over the whole window that dims what is under a dialog or a palette.
pub fn dimmed(key: &str, look: &Look) -> El {
    col()
        .key(key.to_owned())
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .transition(Transition::none())
        .fill(dimming(look))
}

/// The layer over the whole window, which it dims, with a dialog in it as in `main`: in the middle from side to side, a
/// tenth of the window from the top; one that is too high for that goes up, as near to the edge as [`MARGIN`].
pub fn over(key: &str, look: &Look, card: El) -> El {
    let above = el().h_frac(0.1).min_h(MARGIN).shrink_by(1000.);
    dimmed(key, look)
        .items_center()
        .child(above)
        .child(card)
        .child(el().h(MARGIN))
}

/// The ground of a field and of a button with a border.
pub fn field_ground(look: &Look) -> Color {
    match look.dark {
        true => look.color(ColorRole::InputBorder).alpha(0.3),
        false => look.editor_card(),
    }
}

/// The row of a query at the top of a list: a lens, the field without a box, a line under them.
pub fn query_row(input: El, look: &Look) -> El {
    let lens = icons::search().element(look.dark, 16., Some(look.muted()));
    row()
        .h(QUERY_HEIGHT)
        .w_full()
        .px(12.)
        .gap(8.)
        .center_y()
        .border_sides([0., 0., 1., 0.], look.border())
        .child(lens.a11y_hidden())
        .child(input)
}

/// How a row of a list in a card is filled: the highlighted one has the muted color of a selected row, so its text has
/// the colors it has in the other rows.
pub fn row_ground(is_on: bool, look: &Look) -> Color {
    match is_on {
        true => look.selected_row(),
        false => Color::TRANSPARENT,
    }
}

/// The blue of what matches the query in a label, as Search Everywhere and the completion list of `main` have it.
pub fn match_color(look: &Look) -> Color {
    Color::srgb(if look.dark { 0x60_a5_fa } else { 0x25_63_eb })
}

/// The heading of a group of rows.
pub fn heading(title: &str, look: &Look) -> El {
    text(title)
        .role("heading")
        .px(ROW_PADDING)
        .py(8.)
        .h(HEADING_HEIGHT)
        .font(TextStyle::new(12., 500.))
        .color(look.muted())
}

/// The keys of a shortcut as a person reads them: a plate for each keystroke of the chord.
pub fn key_plates(keys: &str, look: &Look) -> El {
    let strokes = keys.split(' ').filter(|stroke| !stroke.is_empty());
    let plates = strokes.map(|stroke| {
        row()
            .h(16.)
            .min_w(20.)
            .px(4.)
            .center()
            .radius(CONTROL_RADIUS / 2.)
            .fill(look.color(ColorRole::MutedBackground))
            .child(
                text(stroke)
                    .font(TextStyle::new(12., 400.))
                    .color(look.muted()),
            )
    });
    row().gap(4.).center_y().children(plates)
}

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
    let outline = look.color(ColorRole::InputBorder);
    let (accent, error) = (look.accent(), look.color(ColorRole::Error));
    let (ground, hovered, color) = match face {
        Face::Main => (accent, accent.alpha(0.9), look.on_accent()),
        Face::Plain => (field_ground(look), outline.alpha(0.5), look.text()),
        Face::Danger => (error.alpha(0.2), error.alpha(0.3), error),
        Face::Ghost => (Color::TRANSPARENT, look.hover(), look.text()),
    };
    let border = match face {
        Face::Plain => outline,
        _ => Color::TRANSPARENT,
    };
    row()
        .key(key.to_owned())
        .h(32.)
        .px(10.)
        .center()
        .radius(CONTROL_RADIUS)
        .fill(ground)
        .border(1., border)
        .hover_fill(hovered)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .press_on_return()
        .on_press(pressed)
        .child(
            text(label)
                .font(TextStyle::new(14., 400.))
                .color(color)
                .a11y_hidden(),
        )
}

/// A button of a row or of a toolbar.
pub fn small(button: El) -> El {
    button.h(24.).px(8.)
}

/// The box of a field, 32 high, 24 for a small one: its ring shows the focus.
pub fn field_box(is_wrong: bool, look: &Look) -> El {
    let border = match is_wrong {
        true => look.color(ColorRole::Error),
        false => look.color(ColorRole::InputBorder),
    };
    row()
        .h(32.)
        .px(10.)
        .center_y()
        .radius(CONTROL_RADIUS)
        .fill(field_ground(look))
        .border(1., border)
        .focus_within_ring(2., 0., look.color(ColorRole::FocusBorder).alpha(0.5))
}

/// The controls of rune-kit in the colors of the theme, for what lies on a card.
pub fn kit(look: &Look) -> Kit {
    Kit::from_palette(PaletteSeed {
        bg: look.popup(),
        fg: look.popup_text(),
        accent: look.accent(),
    })
}

/// The cross in the corner of a dialog.
pub fn cross(key: &str, label: String, look: &Look, pressed: TxHandler) -> El {
    el().key(key.to_owned())
        .pin(None, Some(8.), Some(8.), None)
        .size(24., 24.)
        .center()
        .radius(CONTROL_RADIUS)
        .hover(look.hover())
        .role("button")
        .label(label)
        .focusable(true)
        .press_on_return()
        .on_press(pressed)
        .child(
            icons::close()
                .element(look.dark, 16., Some(look.text()))
                .a11y_hidden(),
        )
}

#[cfg(test)]
mod tests {
    use webcyclone_view_api::Look;

    use super::*;

    /// RS-12: what lies over the window is opaque, whatever the theme gives, and the window under it is dimmed as in
    /// `main`: by a twentieth of black in a light theme, by a fifth in a dark one.
    #[test]
    fn rs12_a_card_over_the_window_is_opaque_and_the_window_under_it_is_dimmed() {
        for dark in [false, true] {
            let look = Look::standard(dark);
            let share = dimming(&look).a;
            assert_eq!(share, if dark { 0.2 } else { 0.05 });
            let mut rt = rune::Runtime::new(
                dark,
                |dark: &bool, _| {
                    let look = Look::standard(*dark);
                    card(look.popup().alpha(0.4), &look)
                        .key("card")
                        .size(40., 40.)
                },
                (100., 100.),
                rune::Env::new(true, 1.0),
            );
            rt.frame(0.);
            let elements = rt.elements();
            let card = elements.iter().find(|it| it.key.as_deref() == Some("card"));
            let card = card.expect("the card");
            assert_eq!(card.fill, look.popup());
            assert_eq!(card.backdrop_blur, 0.);
        }
    }

    /// RS-12, UI-5: the text of the main button has the color the theme gives for what stands on the accent, and can be
    /// read: 4.5 by WCAG 2.2.
    #[test]
    fn rs12_ui5_the_text_on_the_accent_can_be_read() {
        for dark in [false, true] {
            let look = Look::standard(dark);
            let mut rt = rune::Runtime::new(
                dark,
                |dark: &bool, _| {
                    let pressed = TxHandler::new(|_: &mut bool, _: &mut rune::Tx| {});
                    let look = Look::standard(*dark);
                    button("main", "Text".into(), Face::Main, &look, pressed)
                },
                (200., 100.),
                rune::Env::new(dark, 1.0),
            );
            rt.frame(0.);
            let elements = rt.elements();
            let main = elements.iter().find(|it| it.key.as_deref() == Some("main"));
            assert_eq!(main.expect("the button").fill, look.accent());
            let text = elements.iter().find(|it| it.text.is_some());
            let color = text.and_then(|text| text.text_color);
            assert_eq!(color, Some(look.on_accent()), "dark: {dark}");
            let luminance = |of: Color| 0.2126 * of.r + 0.7152 * of.g + 0.0722 * of.b + 0.05;
            let (a, b) = (luminance(look.accent()), luminance(look.on_accent()));
            assert!(a.max(b) / a.min(b) >= 4.5, "dark: {dark}");
        }
    }
}

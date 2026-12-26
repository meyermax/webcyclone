//! The rows of the windows of this part: a check box or a radio button with its words.

use rune::{El, TextStyle, Tx, el, row, text};
use webcyclone_view_api::{Look, Says as _};

use crate::window::State;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    Radio,
    Check,
}

/// What a row says of itself.
pub struct Line<'a> {
    pub key: String,
    pub title: &'a str,
    /// Muted, behind the title.
    pub detail: Option<&'a str>,
    pub sign: Sign,
    pub is_on: bool,
}

/// A row with the sign of a choice before its words.
pub fn line(look: &Look, line: &Line<'_>) -> El {
    let (role, radius) = match line.sign {
        Sign::Radio => ("radio", 7.),
        Sign::Check => ("checkbox", 3.),
    };
    // The border of a dark theme is the color of the windows these rows are in: an empty mark would not be seen.
    let border = match line.is_on {
        true => look.accent(),
        false => look.field_border(),
    };
    let mut mark = row()
        .size(14., 14.)
        .radius(radius)
        .center()
        .border(1., border);
    if line.is_on {
        let inside = match line.sign {
            Sign::Radio => el().size(6., 6.).radius(3.).fill(look.on_accent()),
            Sign::Check => text("✓")
                .font(TextStyle::new(10., 700.))
                .color(look.on_accent()),
        };
        mark = mark.fill(look.accent()).child(inside);
    }
    let words = |words: &str, color| {
        text(words)
            .font(TextStyle::new(14., 400.))
            .color(color)
            .a11y_hidden()
    };
    let label = match line.detail {
        Some(detail) => format!("{}, {detail}", line.title),
        None => line.title.to_owned(),
    };
    row()
        .key(line.key.clone())
        .role(role)
        .label(label)
        .says_checked(line.is_on)
        .h(28.)
        .gap(8.)
        .center_y()
        .child(mark.a11y_hidden())
        .child(words(line.title, look.text()).truncate().shrink())
        .children(
            line.detail
                .map(|detail| words(detail, look.muted()).truncate().shrink()),
        )
}

/// The same that is chosen with a press; one that cannot be chosen is muted.
pub fn option(
    look: &Look,
    of: &Line<'_>,
    is_possible: bool,
    choose: impl Fn(&mut State) + 'static,
) -> El {
    let line = line(look, of);
    match is_possible {
        true => line
            .focusable(true)
            .on_press(move |s: &mut State, _tx: &mut Tx| choose(s)),
        false => line.disabled(true).opacity(0.5),
    }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, Env, Runtime};
    use webcyclone_core::api::themes::{Appearance, Color, ColorRole, Theme, ThemeColor};

    use super::*;

    /// RS-12: an empty circle and an empty box have the border of a field in both appearances, as the boxes of the other
    /// windows.
    #[test]
    fn n58_rs12_an_empty_mark_can_be_seen() {
        fn view((look, sign): &(Look, Sign), _: &mut Cx<(Look, Sign)>) -> El {
            let row = |is_on: bool| {
                let of = Line {
                    key: format!("row-{is_on}"),
                    title: "Whole Project",
                    detail: None,
                    sign: *sign,
                    is_on,
                };
                line(look, &of)
            };
            rune::col().child(row(false)).child(row(true))
        }
        let color = Color {
            red: 10,
            green: 120,
            blue: 200,
            alpha: 255,
        };
        for (appearance, sign) in [
            (Appearance::Dark, Sign::Radio),
            (Appearance::Dark, Sign::Check),
            (Appearance::Light, Sign::Radio),
            (Appearance::Light, Sign::Check),
        ] {
            let dark = appearance == Appearance::Dark;
            let look = Look::of(&Theme {
                id: "themes.of-the-test".into(),
                name_key: String::new(),
                appearance,
                colors: vec![ThemeColor {
                    role: ColorRole::InputBorder,
                    color,
                }],
            });
            let (expected, on) = (look.field_border(), look.accent());
            assert_ne!(expected, look.border(), "dark: {dark}");
            let mut rt = Runtime::new((look, sign), view, (300., 100.), Env::new(dark, 1.0));
            rt.frame(0.);
            let borders: Vec<_> = rt
                .elements()
                .iter()
                .filter_map(|it| it.border_color)
                .collect();
            assert_eq!(borders, [expected, on], "dark: {dark}");
        }
    }
}

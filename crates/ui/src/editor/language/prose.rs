//! The documentation of a provider in a popup (NAV-2): the Markdown that language servers write, drawn by the view of
//! rune-kit in the colors of the editor (docs/decisions/0171).
//!
//! The text is not the person's: a language server took it from a package. It opens nothing and loads nothing by itself
//! (SEC-1): the view gets no handler for boxes and pictures, and without one rune-kit gives a box no press and has nothing
//! to load a picture with: its words are shown. Links have a press in Quick Documentation only ([`with_links`]). HTML is shown as it is written.

use std::borrow::Cow;

use rune::{El, TextStyle, Tx};
use rune_kit::{Markdown, MarkdownStyle, MissingImage};
use webcyclone_core::api::themes::ColorRole;
use webcyclone_view_api::{Look, UI_TEXT_SIZE};

use super::{
    super::{code, markdown::diagrams},
    documentation,
};
use crate::window::State;

/// Between two paragraphs, as between the other parts of a popup.
const GAP: f32 = 6.;
/// How much of a documentation is shown, in bytes: some six hundred lines. The view reads it in the frame, and what is
/// written to be slow — two hundred thousand open brackets — would hold the window for half a second.
const SHOWN_AT_MOST: usize = 32 * 1024;

/// The documentation as a column of its blocks; what does not fit in a line goes on the next one.
pub fn view(markdown: &str, look: &Look) -> El {
    of(markdown).render(&style(look, UI_TEXT_SIZE))
}

/// The same with links a person can press (N29, NV-24, docs/decisions/0186), in a size of the text. It opens nothing by
/// itself either: the address of a link is shown while the pointer is over it, and a link has no menu.
pub fn with_links(markdown: &str, size: f32, look: &Look) -> El {
    of(markdown)
        .link_menu(false)
        .on_link_tx(|s: &mut State, address, tx| documentation::follow(s, address, tx))
        .on_link_hover(|s: &mut State, address, place, _: &mut Tx| {
            documentation::over_a_link(s, address, place);
        })
        .render(&style(look, size))
}

fn of(markdown: &str) -> Markdown {
    Markdown::new(shown_part(markdown))
        .html_as_text(true)
        .missing_image(MissingImage::AltText)
        .renderers(diagrams::none())
        .wrap_anywhere(true)
}

/// The beginning that is shown, up to the end of a line where there is one; "…" says that there is more.
fn shown_part(markdown: &str) -> Cow<'_, str> {
    if markdown.len() <= SHOWN_AT_MOST {
        return markdown.into();
    }
    let part = &markdown[..markdown.floor_char_boundary(SHOWN_AT_MOST)];
    let part = part.rfind('\n').map_or(part, |end| &part[..end]);
    format!("{part}\n\n…").into()
}

pub(in crate::editor) fn style(look: &Look, size: f32) -> MarkdownStyle {
    let body = TextStyle::new(size, 420.);
    let code_size = look.code_size.min(UI_TEXT_SIZE) + size - UI_TEXT_SIZE;
    let mono = TextStyle::new(code_size, 400.).mono();
    let ground = look.color(ColorRole::MutedBackground);
    let border = look.color(ColorRole::Border);
    let mut style = MarkdownStyle::neutral(look.dark)
        .text(look.text())
        .muted(look.muted())
        .link(look.color(ColorRole::Link))
        .body_font(body)
        .inline_code_bg(ground)
        .code_block_font(mono)
        .code_block(ground, ground)
        .code_block_padding(8., 6.)
        .code_block_radius(4.)
        .code_block_text(look.text())
        .syntax_theme(code::syntax_theme(look, ""))
        .heading_color(look.text())
        .quote(border, 2., 8., look.muted())
        .rule(border)
        .table_rules(border)
        .list(18., 2.)
        .paragraph_margin(GAP, GAP)
        .image_margin(GAP, GAP)
        .code_margin(GAP, GAP)
        .table_margin(GAP, GAP)
        .list_margin(GAP, GAP)
        .quote_margin(GAP, GAP)
        .rule_margin(GAP, GAP);
    for level in 1..=6 {
        style = style
            .heading_font(level, TextStyle::new(size, 650.))
            .heading_margin(level, GAP, GAP);
    }
    style
}

#[cfg(test)]
mod tests {
    use rune::{Env, PointerButton, Runtime, col};

    use super::*;

    /// The documentation alone in a window.
    fn shown(markdown: &str) -> Runtime<String> {
        let mut rt = Runtime::new(
            markdown.to_owned(),
            |markdown: &String, _| {
                col()
                    .px(10.)
                    .py(10.)
                    .child(view(markdown, &Look::default()))
            },
            (500., 400.),
            Env::default(),
        );
        rt.frame(1. / 60.);
        rt
    }

    /// The texts of the view from the top.
    fn texts(rt: &Runtime<String>) -> Vec<String> {
        let elements = rt.elements().into_iter();
        let texts = elements.filter_map(|element| element.text);
        texts.map(|text| crate::seen::said(&text)).collect()
    }

    /// NAV-2: what a server writes about a name — its declaration as code, a paragraph, its parameters, a table — is
    /// shown without the marks.
    #[test]
    fn sa_nav2_the_documentation_is_shown_as_its_blocks() {
        let rt = shown(
            "```typescript\nfunction greet(name: string): void\n```\n\nSays **hello** to\nsomeone.\n\n*@param* `name` — who  \n*@returns* nothing\n\n---\n## See\n- [the guide](https://example.com/a)\n  - deeper\n\n2. two\n\n| a | b |\n|---|---|\n| one | `two` |\n\nsnake_case_name, a * b * c",
        );
        let texts = texts(&rt);
        for text in [
            "function greet(name: string): void",
            "Says hello to someone.",
            "@param name — who\n@returns nothing",
            "See",
            "the guide",
            "deeper",
            "two",
            "one",
            "snake_case_name, a * b * c",
        ] {
            assert!(texts.iter().any(|it| it == text), "{text:?}: {texts:#?}");
        }
    }

    /// SEC-1, NAV-2 (docs/decisions/0171): the documentation is the words of a package, not of the person: nothing in it
    /// opens an address or loads a picture. A link has no handler and no menu, a picture is its words, HTML is text, and
    /// a press of any button changes nothing.
    #[test]
    fn sa_sec1_nav2_the_documentation_opens_and_loads_nothing() {
        let mut rt = shown(
            "[the guide](https://example.com/a) and https://example.com/b\n\n![a picture](https://example.com/c.png)\n\n<img src=\"https://example.com/d.png\" alt=\"d\">\n\n<https://example.com/e>\n\n- [ ] a box",
        );
        let before = texts(&rt);
        assert!(before.iter().any(|text| text == "a picture"), "{before:#?}");
        assert!(
            before.iter().any(|text| text.contains("<img src=")),
            "{before:#?}"
        );
        let elements = rt.elements();
        for element in &elements {
            assert!(!element.focusable, "nothing to press: {element:?}");
            assert_ne!(element.role, "link", "{element:?}");
        }
        for element in elements {
            let [x, y, width, height] = element.rect;
            let (x, y) = (x + (width / 2.).min(20.), y + height / 2.);
            for button in [
                PointerButton::Primary,
                PointerButton::Middle,
                PointerButton::Secondary,
            ] {
                rt.button_down(x, y, button);
                rt.button_up(x, y, button);
                rt.frame(1. / 60.);
            }
        }
        assert!(rt.take_url_requests().is_empty());
        assert_eq!(texts(&rt), before, "no menu came");
    }

    /// NFR-1, NAV-2: a documentation without an end is shown to a limit, at the end of a line, and says so.
    #[test]
    fn sa_nfr1_nav2_a_long_documentation_is_cut() {
        assert_eq!(shown_part("short"), "short");
        let lines = "слово за словом\n".repeat(5000);
        let part = shown_part(&lines);
        assert!(part.len() <= SHOWN_AT_MOST + 8, "{}", part.len());
        assert!(part.ends_with("слово за словом\n\n…"), "{part:?}");
        // One line without an end, with letters of two bytes at the place of the cut.
        let line = format!("a{}", "я".repeat(SHOWN_AT_MOST));
        let part = shown_part(&line);
        assert!(part.ends_with("я\n\n…"));
        assert!(texts(&shown(&lines)).iter().any(|text| text == "…"));
    }
}

//! The tab Console of the window Git (UI-25, docs/decisions/0150, 0157): the lines of the commands of `git` the plugin
//! ran, with the secrets closed — a command line with its time and folder muted, what the run wrote, an error of `git`
//! and how a run ended in the color of errors. Only the lines in sight are built.

use std::borrow::Cow;

use rune::{El, GrowthSpec, ScrollSpec, Span, TextStyle, col, el, text};
use webcyclone_plugin_api::themes::ColorRole;
use webcyclone_view_api::{Look, UI_TEXT_SIZE};

use super::{GitWindow, with};
use crate::console::LineKind;

/// The key of the list of the lines of the console.
pub const LINES: &str = "git-console-lines";

/// The key of a line of the console by its place.
pub fn line_key(index: usize) -> String {
    format!("git-console-line-{index}")
}

const LINE: f32 = 18.;

pub(super) fn view(window: &GitWindow, look: &Look) -> El {
    let count = window.shared.data().console.len();
    let version = window.inner.borrow().version;
    let (shared, inner) = (window.shared.clone(), window.inner.clone());
    let (text_color, muted, error) = (look.text(), look.muted(), look.color(ColorRole::Error));
    let mono = TextStyle::new(UI_TEXT_SIZE, 400.).mono();
    col()
        .key("git-console")
        .role("log")
        .label(window.inner.borrow().text("console.tab-console"))
        .w_full()
        .h_full()
        .min_h(0.)
        .py(4.)
        .scroll(ScrollSpec::stick_bottom())
        .child(
            col()
                .key(LINES)
                .w_full()
                .growth(GrowthSpec::default())
                .virtual_rows_erased(
                    count,
                    LINE,
                    |_, index| Cow::Owned(line_key(index)),
                    move |_, index| {
                        let data = shared.data();
                        let Some(line) = data.console.get(index) else {
                            return el().h(LINE);
                        };
                        // How a run ended, in the words of the interface.
                        let words = match &line.ending {
                            Some(message) => {
                                let arguments: Vec<(&str, String)> = message
                                    .arguments
                                    .iter()
                                    .map(|argument| {
                                        (argument.name.as_str(), argument.value.clone())
                                    })
                                    .collect();
                                with(inner.borrow().text(&message.key), &arguments)
                            }
                            None => line.text.clone(),
                        };
                        let color = match line.kind {
                            LineKind::Error => error,
                            LineKind::Command | LineKind::Output => text_color,
                        };
                        let mut shown = text(words.clone())
                            .key(line_key(index))
                            .role("paragraph")
                            .label(words.clone())
                            .font(mono)
                            .color(color)
                            .px(8.)
                            .h(LINE);
                        if line.muted > 0 && line.muted <= words.len() && line.ending.is_none() {
                            shown = shown.spans(vec![Span::new(0, line.muted).color(muted)]);
                        }
                        if let Some(whole) = &line.whole {
                            shown = shown.help(whole.clone());
                        }
                        shown
                    },
                )
                // Built again with every news of the console (`GitWindow::poll`).
                .virtual_rows_version((version, count)),
        )
}

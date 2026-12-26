//! The words after the end of the line of the caret (G17, GT-127, UI-22): who last changed it, when and why. They are not
//! in the text: nothing selects, copies or finds them, and the text does not move for them.
//!
//! They are there in the frame the caret comes to a line of the base, in the editor with the focus; a line that the person
//! changes loses them with the first letter ([`crate::editor::changes`]). What else stands after the end of a line — the
//! types and the counts of Code Vision — stands before them.

use rune::{Color, Cursor, El, TextStyle, Tx, row, text};
use rune_kit::syntax::Syntax;
use rust_i18n::t;
use webcyclone_core::api::themes::ColorRole;
use webcyclone_view_api::Look;

use super::{INLINE, lines::Commit, show_the_commit};
use crate::{
    editor::{
        Tab, code,
        code_view::{
            hints,
            rows::Rows,
            settings::is_on,
            vision::{self, end_of_the_row},
        },
        debugger, grey,
        view::{PAD_X, PAD_Y},
    },
    window::State,
};

/// The room between what is there and the words, in cells.
const GAP: f32 = 3.;

/// The words of a tab, for the tests.
pub fn inline_key(id: u64) -> String {
    format!("editor-inline-blame-{id}")
}

/// The commit of the line of the caret, when the words are shown.
pub(super) fn commit<'a>(s: &State, tab: &'a Tab, rows: &Rows) -> Option<&'a Commit> {
    let settings = &s.editor.link.as_ref()?.settings;
    let has_the_focus = s.editor.front == Some(tab.id) && tab.edit.focused;
    if !has_the_focus || !is_on(settings, INLINE) || rows.is_hidden(tab.caret_line) {
        return None;
    }
    let line = tab.changes.base_line(tab.caret_line)?;
    tab.parts.blame.blamed()?.at(line)
}

/// The words, `left` from where the field of the text begins.
pub(in crate::editor) fn view(
    s: &State,
    tab: &Tab,
    rows: &Rows,
    look: &Look,
    style: TextStyle,
    left: f32,
) -> Option<El> {
    // Grey text behind the caret has the place first, and so have the values of a program that stands.
    let commit = commit(s, tab, rows).filter(|_| !grey::is_in(s, tab))?;
    let at = tab.caret_line;
    if debugger::inline::is_at(s, tab, at) {
        return None;
    }
    let end = end_of_the_row(tab, at);
    // The end of a line that begins a fold is in the fold.
    if tab.snapshot[tab.start_of(at)..end].contains('\n') {
        return None;
    }
    let digit = rune::text::advance("0", style);
    let (part, from_left) = tab.in_its_row(at, end, style);
    let after = hints::after_the_end(tab, end, digit) + vision::after_the_end(tab, at, style);
    let x = left + PAD_X + from_left + after + GAP * digit;
    let y = PAD_Y + (rows.of(at) + part) as f32 * style.line_px();
    let (id, revision) = (tab.id, commit.revision.clone());
    let slanted = TextStyle {
        italic: true,
        ..style
    };
    let colors = Colors::of(look, &tab.language);
    let parts = commit.inline_parts().into_iter();
    let parts = parts.map(|(part, words)| {
        let words = text(words).font(slanted).color(colors.color(part));
        words.nowrap().a11y_hidden()
    });
    let words = row()
        .key(inline_key(id))
        .pin(Some(x), Some(y), None, None)
        .h(style.line_px())
        .center_y()
        .role("button")
        .label(t!("editor.blame.line", line = at + 1, by = commit.inline()).into_owned())
        .help(commit.tooltip())
        .cursor(Cursor::Pointer)
        .focusable(false)
        .preserve_focus_on_press(true)
        .on_press(move |s: &mut State, _: &mut Tx| show_the_commit(s, id, &revision))
        .children(parts);
    Some(words)
}

/// What the parts of the words are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Author,
    /// The day and the time.
    When,
    /// What stands between the others.
    Between,
    Summary,
}

/// The colors of the parts: the ones the theme and the code have (`main`: `0146`).
struct Colors {
    author: Color,
    when: Color,
    between: Color,
    summary: Color,
}

impl Colors {
    fn of(look: &Look, language: &str) -> Self {
        let code = code::syntax_theme(look, language);
        Self {
            author: look.color(ColorRole::Graph4),
            when: code.color(Syntax::Property),
            between: look.muted(),
            summary: code.color(Syntax::String),
        }
    }

    fn color(&self, part: Part) -> Color {
        match part {
            Part::Author => self.author,
            Part::When => self.when,
            Part::Between => self.between,
            Part::Summary => self.summary,
        }
    }
}

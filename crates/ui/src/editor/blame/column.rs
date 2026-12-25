//! The column before the numbers of the lines (G16, GT-126, GT-128): the date and the author of the commit that last
//! changed each line, on a ground the stronger the newer the commit is among the ones of the file.

use std::rc::Rc;

use rune::{Cursor, El, GrowthSpec, PointerPress, TextStyle, Tx, el, row, text};
use rust_i18n::t;
use webcyclone_view_api::Look;

use super::{ANNOTATE, Blame, show_the_commit};
use crate::editor::{
    Tab,
    code_view::{
        menu::{Act, Item, Line, Menu, Place},
        rows::Rows,
    },
    splits::view::enter_tab,
    view::PAD_Y,
};
use crate::window::State;

/// Before and after the words of the column.
const PAD: f32 = 8.;
/// The ground of the oldest commit and of the newest one.
const OLDEST: f32 = 0.04;
const NEWEST: f32 = 0.30;

/// The column of a tab, for the tests.
pub fn column_key(id: u64) -> String {
    format!("editor-blame-{id}")
}

/// The words before a line of the document, from zero.
pub fn line_key(line: usize) -> String {
    format!("editor-blame-line-{line}")
}

/// How wide the column is; nothing while the answer is not there.
pub(in crate::editor) fn width(blame: &Blame, style: TextStyle) -> f32 {
    match blame.blamed() {
        Some(blamed) if blame.is_open => {
            let letters = blamed.widest() as f32 * rune::text::advance("0", style);
            letters.ceil() + 2. * PAD
        }
        _ => 0.,
    }
}

/// The column, `left` from the edge of the margin.
pub(in crate::editor) fn view(
    tab: &Tab,
    rows: &Rc<Rows>,
    look: &Look,
    style: TextStyle,
    left: f32,
) -> Option<El> {
    let blame = &tab.parts.blame;
    let blamed = blame.blamed().filter(|_| blame.is_open)?.clone();
    let (id, line, width) = (tab.id, style.line_px(), width(blame, style));
    let base_lines = tab.changes.base_lines();
    let (shown, count) = (rows.clone(), rows.count());
    let (ground, color) = (look.accent(), look.muted());
    // The rows are made again when the lines of the base are others.
    let version = (count, tab.version, base_lines.version());
    let words = move |_: &State, at: usize| {
        let (at, part) = shown.line_at(at);
        let of = base_lines.at(at).filter(|_| part == 0);
        let Some(commit) = of.and_then(|line| blamed.at(line)) else {
            return el().w(width).h(line).a11y_hidden();
        };
        let revision = commit.revision.clone();
        let of_the_menu = revision.clone();
        let style = TextStyle {
            weight: if commit.newness >= 1. {
                700.
            } else {
                style.weight
            },
            ..style
        };
        row()
            .key(line_key(at))
            .w(width)
            .h(line)
            .px(PAD)
            .center_y()
            .fill(ground.alpha(OLDEST + (NEWEST - OLDEST) * commit.newness))
            .role("button")
            .label(t!("editor.blame.line", line = at + 1, by = commit.inline()).into_owned())
            .help(commit.tooltip())
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .on_press(move |s: &mut State, _: &mut Tx| show_the_commit(s, id, &revision))
            .on_secondary_press(move |s: &mut State, at: PointerPress, _: &mut Tx| {
                enter_tab(&mut s.editor, id);
                let lines = lines(id, &of_the_menu);
                s.editor.parts.code_view.menu = Some(Menu::new(Place::At(at.x, at.y), lines));
            })
            .child(text(commit.short()).font(style).color(color).nowrap())
    };
    let lines = rune::col()
        .key(format!("editor-blame-lines-{id}"))
        .w(width)
        .pt(PAD_Y)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            line,
            |_: &State, at| format!("blame-{at}").into(),
            words,
        )
        .virtual_rows_version(&version);
    let column = el()
        .key(column_key(id))
        .pin(Some(left), Some(0.), None, None)
        .w(width)
        .h(2. * PAD_Y + count as f32 * line)
        .child(lines);
    Some(column)
}

/// What an item of the menu of a line does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Button {
    /// Shows the commit of a tab, as a press on the line does.
    Show(u64, String),
    Copy(String),
}

/// The menu of a line of the column (GT-128).
fn lines(id: u64, revision: &str) -> Vec<Line> {
    let item = |title: String, act: Act| {
        Line::Item(Item {
            title,
            is_checked: false,
            act,
        })
    };
    vec![
        item(
            t!("editor.blame.show_commit").into_owned(),
            Act::Blame(Button::Show(id, revision.to_owned())),
        ),
        item(
            t!("editor.blame.copy_revision").into_owned(),
            Act::Blame(Button::Copy(revision.to_owned())),
        ),
        Line::Separator,
        item(
            t!("editor.blame.close").into_owned(),
            Act::Command(ANNOTATE),
        ),
    ]
}

pub(in crate::editor) fn press(s: &mut State, button: Button, tx: &mut Tx) {
    match button {
        Button::Show(id, revision) => show_the_commit(s, id, &revision),
        Button::Copy(revision) => tx.copy(revision),
    }
}

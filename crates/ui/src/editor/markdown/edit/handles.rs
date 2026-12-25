//! The handles of a table (L27, LG-079, ED-146, docs/decisions/0208): one over the column of the caret, one at the left of
//! its row. A press opens the menu of what can be done, a drag carries the column or the row to another place.

use rune::{Align, Cursor, Cx, Drag, El, Phase, Side as Beside, Tx, el};
use rust_i18n::t;

use super::{
    commands::{self, TABLES},
    tables::{self, Side},
};
use crate::{
    editor::{
        code_view::{
            menu::{Act, Item, Line, Menu, Place},
            settings::is_on,
        },
        language::view::place_of,
        markdown::hides_the_text,
        typing::commands::make,
        view as editor_view,
    },
    window::State,
};

pub const COLUMN: &str = "markdown-table-column";
pub const ROW: &str = "markdown-table-row";
/// Where what is dragged would come.
pub const MARK: &str = "markdown-table-mark";

const THICK: f32 = 6.;
/// Between a handle and the table.
const GAP: f32 = 1.;
/// A pointer that went less is a press.
const PRESS: f32 = 4.;

/// A column or a row that is dragged, and the number of its place if it is let go now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Carried {
    is_a_row: bool,
    to: usize,
}

/// Where the parts of a table are in the window, along the way they are carried.
#[derive(Clone, Debug)]
struct Way {
    is_a_row: bool,
    from: usize,
    /// The beginning and the end of each part that something can take the place of.
    parts: Vec<(usize, f32, f32)>,
}

impl Way {
    /// The place for a part that was carried so far.
    fn to(&self, travel: f32) -> usize {
        let own = self.parts.iter().find(|(at, ..)| *at == self.from);
        let Some((_, start, end)) = own else {
            return self.from;
        };
        let now = (start + end) / 2. + travel;
        let under = self.parts.iter().find(|(_, _, end)| now < *end);
        under
            .or(self.parts.last())
            .map_or(self.from, |(at, ..)| *at)
    }
}

pub fn overlay(s: &State, cx: &mut Cx<State>) -> Vec<El> {
    let front = s.editor.front().filter(|tab| tab.language == "markdown");
    let front = front.filter(|tab| tab.edit.focused && !tab.edit.has_extra_carets());
    let settings = s.editor.link.as_ref().map(|link| &link.settings);
    let (Some(tab), Some(settings)) = (front, settings) else {
        return Vec::new();
    };
    if !is_on(settings, TABLES) || hides_the_text(&s.editor) {
        return Vec::new();
    }
    let text = &tab.edit.text;
    let at = tab.edit.selection_range().1;
    let Some(table) = tables::at(text, at) else {
        return Vec::new();
    };
    let (row, column) = table.cell(text, at);
    let place = |row: usize, column: usize| {
        let cell = table.rows.get(row)?.get(column)?;
        place_of(s, cx, cell.whole.clone())
    };
    let columns = (0..table.rows[0].len()).filter_map(|at| {
        let [x, _, width, _] = place(0, at)?;
        Some((at, x, x + width))
    });
    let columns: Vec<(usize, f32, f32)> = columns.collect();
    let (Some(head), Some(own)) = (
        place(0, column.min(columns.len().max(1) - 1)),
        place(row, 0),
    ) else {
        return Vec::new();
    };
    let Some([_, top, _, height]) = cx.window_layout(&editor_view::scroll_key(tab.id)) else {
        return Vec::new();
    };
    let is_in_sight = |[_, y, _, line]: [f32; 4]| y >= top && y + line <= top + height;
    let line = own[3];
    let rows = (1..table.rows.len()).map(|at| {
        let y = own[1] + (at as f32 - row as f32) * line;
        (at, y, y + line)
    });

    let mut over = Vec::new();
    if is_in_sight(head) {
        let way = Way {
            is_a_row: false,
            from: column,
            parts: columns.clone(),
        };
        let name = t!("editor.markdown.table.column").into_owned();
        let handle = handle(s, COLUMN, name, way).size(head[2], THICK);
        let [x, y, width, _] = head;
        over.push(handle.anchored_rect([x, y, width, 0.], Beside::Top, Align::Start, GAP));
    }
    if is_in_sight(own) {
        let way = Way {
            is_a_row: true,
            from: row,
            // Nothing takes the place of the head.
            parts: if row > 0 { rows.collect() } else { Vec::new() },
        };
        let name = t!("editor.markdown.table.row").into_owned();
        let handle = handle(s, ROW, name, way).size(THICK, line);
        let [x, y, ..] = own;
        over.push(handle.anchored_rect([x, y, 0., line], Beside::Left, Align::Start, GAP));
    }
    let carried = s.editor.parts.markdown.carried;
    if let Some(Carried { is_a_row, to }) = carried {
        let (first, last) = (columns.first(), columns.last());
        let (Some((_, left, _)), Some((_, _, right))) = (first, last) else {
            return over;
        };
        let mark = el().key(MARK).a11y_hidden().fill(s.look.accent());
        let [_, y, ..] = own;
        let mark = match is_a_row {
            true => {
                let below = usize::from(to > row) as f32;
                let y = y + (to as f32 - row as f32 + below) * line;
                mark.size(right - left, 2.).anchored_rect(
                    [*left, y, 0., 0.],
                    Beside::Bottom,
                    Align::Start,
                    0.,
                )
            }
            false => {
                let part = columns.iter().find(|(at, ..)| *at == to);
                let x = part.map(|(_, start, end)| if to > column { *end } else { *start });
                let lines = table.rows.len() as f32 + 1.;
                let bottom = (head[1] + lines * line).min(top + height);
                mark.size(2., (bottom - head[1]).max(line)).anchored_rect(
                    [x.unwrap_or(head[0]), head[1], 0., 0.],
                    Beside::Bottom,
                    Align::Start,
                    0.,
                )
            }
        };
        over.push(mark);
    }
    over
}

fn handle(s: &State, key: &'static str, name: String, way: Way) -> El {
    let look = &s.look;
    el().key(key)
        .role("button")
        .label(name.clone())
        .help(name)
        .radius(THICK / 2.)
        .fill(look.border())
        .hover(look.accent())
        .cursor(Cursor::Grab)
        .preserve_focus_on_press(true)
        .on_drag(move |s: &mut State, drag: &mut Drag, _: &mut Tx| {
            let travel = if way.is_a_row { drag.dy } else { drag.dx };
            let carried = &mut s.editor.parts.markdown.carried;
            match drag.phase {
                Phase::Move if carried.is_some() || travel.abs() >= PRESS => {
                    *carried = Some(Carried {
                        is_a_row: way.is_a_row,
                        to: way.to(travel),
                    });
                }
                Phase::Up => match carried.take() {
                    Some(carried) if !drag.escaped => put(s, carried),
                    None if !drag.escaped => open(s, key, way.is_a_row),
                    _ => {}
                },
                _ => {}
            }
        })
}

/// The part comes to the place it was let go at.
fn put(s: &mut State, Carried { is_a_row, to }: Carried) {
    let Some(tab) = s.editor.front() else {
        return;
    };
    let (id, text) = (tab.id, &tab.edit.text);
    let carets = tab.edit.carets();
    let caret = carets.first();
    let change = caret.and_then(|caret| tables::carry(text, caret, is_a_row, to));
    if let Some(change) = change {
        make(&mut s.editor, id, &change);
    }
}

/// The menu of a handle.
fn open(s: &mut State, key: &str, is_a_row: bool) {
    let Some(tab) = s.editor.front() else {
        return;
    };
    let carets = tab.edit.carets();
    let side = carets
        .first()
        .and_then(|caret| tables::side(&tab.edit.text, caret));
    let line = |command: &'static str, title: std::borrow::Cow<'_, str>, of: Option<Side>| {
        Line::Item(Item {
            title: title.into_owned(),
            is_checked: of.is_some() && of == side,
            act: Act::Command(command),
        })
    };
    let lines = match is_a_row {
        true => vec![
            line(
                commands::ROW_ABOVE,
                t!("editor.markdown.table.row_above"),
                None,
            ),
            line(
                commands::ROW_BELOW,
                t!("editor.markdown.table.row_below"),
                None,
            ),
            Line::Separator,
            line(commands::ROW_UP, t!("editor.markdown.table.row_up"), None),
            line(
                commands::ROW_DOWN,
                t!("editor.markdown.table.row_down"),
                None,
            ),
            Line::Separator,
            line(
                commands::ROW_GOES,
                t!("editor.markdown.table.row_goes"),
                None,
            ),
        ],
        false => vec![
            line(
                commands::COLUMN_BEFORE,
                t!("editor.markdown.table.column_before"),
                None,
            ),
            line(
                commands::COLUMN_AFTER,
                t!("editor.markdown.table.column_after"),
                None,
            ),
            Line::Separator,
            line(
                commands::COLUMN_LEFT,
                t!("editor.markdown.table.column_left"),
                None,
            ),
            line(
                commands::COLUMN_RIGHT,
                t!("editor.markdown.table.column_right"),
                None,
            ),
            Line::Separator,
            line(
                commands::ALIGN_NONE,
                t!("editor.markdown.table.align_none"),
                Some(Side::None),
            ),
            line(
                commands::ALIGN_LEFT,
                t!("editor.markdown.table.align_left"),
                Some(Side::Left),
            ),
            line(
                commands::ALIGN_CENTER,
                t!("editor.markdown.table.align_center"),
                Some(Side::Center),
            ),
            line(
                commands::ALIGN_RIGHT,
                t!("editor.markdown.table.align_right"),
                Some(Side::Right),
            ),
            Line::Separator,
            line(
                commands::COLUMN_GOES,
                t!("editor.markdown.table.column_goes"),
                None,
            ),
        ],
    };
    s.editor.parts.code_view.menu = Some(Menu::new(Place::Under(key.into()), lines));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// L27, ED-146: what is dragged comes to the place of the part its middle is over, and not beyond the last one.
    #[test]
    fn l27_ed146_where_a_part_is_carried() {
        let way = Way {
            is_a_row: false,
            from: 1,
            parts: vec![(0, 0., 20.), (1, 20., 40.), (2, 40., 100.)],
        };
        for (travel, to) in [(0., 1), (9., 1), (11., 2), (500., 2), (-11., 0), (-500., 0)] {
            assert_eq!(way.to(travel), to, "{travel}");
        }
        let head = Way {
            is_a_row: true,
            from: 0,
            parts: Vec::new(),
        };
        assert_eq!(head.to(50.), 0);
    }
}

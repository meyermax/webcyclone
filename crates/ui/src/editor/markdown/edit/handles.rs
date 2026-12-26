//! The handles of a table (L27, LG-079, ED-146, docs/decisions/0208): one over the column of the caret, one at the left of
//! its row. A press opens the menu of what can be done, a drag carries the column or the row to another place.

use std::borrow::Cow;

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
        text,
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
    let at = tab.edit.focus;
    let Some(table) = tables::at(text, at) else {
        return Vec::new();
    };
    let (row, column) = table.cell(text, at);
    let Some([side, top, across, height]) = cx.window_layout(&editor_view::scroll_key(tab.id))
    else {
        return Vec::new();
    };
    let place = |row: usize, column: usize| {
        let cell = table.rows.get(row)?.get(column)?;
        let [x, y, _, line] = place_of(s, cx, cell.whole.clone())?;
        // A cell that goes on in the next line of the window ends here with its words, or with the line.
        let in_this_line = |at: usize| {
            let [end, below, ..] = place_of(s, cx, at..at)?;
            ((below - y).abs() < 1.).then_some(end)
        };
        let end = in_this_line(cell.whole.end).or_else(|| in_this_line(cell.words.end));
        Some([x, y, end.unwrap_or(side + across) - x, line])
    };
    let columns = (0..table.rows[0].len()).filter_map(|at| Some((at, place(0, at)?)));
    let mut columns: Vec<(usize, [f32; 4])> = columns.collect();
    let first = table.rows.get(row).and_then(|cells| cells.first());
    let own = first.and_then(|cell| {
        let bar = usize::from(text[..cell.whole.start].ends_with('|'));
        place_of(s, cx, cell.whole.start - bar..cell.whole.end)
    });
    let head = place(0, column.min(columns.len().max(1) - 1));
    let (Some(head), Some(own)) = (head, own) else {
        return Vec::new();
    };
    let is_in_sight = |[_, y, _, line]: [f32; 4]| y >= top && y + line <= top + height;
    // In a narrow window the head goes on in the next line: only what is beside the column can change places with it.
    columns.retain(|(_, [_, y, ..])| (y - head[1]).abs() < 1.);
    let columns: Vec<(usize, f32, f32)> = columns
        .into_iter()
        .map(|(at, [x, _, width, _])| (at, x, x + width))
        .collect();
    let line = own[3];
    // A row of the table takes as many lines of the window as its words need.
    let seen = tab.rows();
    let first = text::count_line_feeds(&text.as_bytes()[..table.range.start]);
    let lines_of = |row: usize| {
        // The line under the head is no row.
        let at = first + row + usize::from(row > 0);
        seen.of_lines(&(at..at + 1))
    };
    let start = lines_of(row).start as f32;
    let place_of_row = |row: usize| {
        let lines = lines_of(row);
        let [from, to] = [lines.start, lines.end].map(|at| own[1] + (at as f32 - start) * line);
        (row, from, to)
    };
    let (_, _, bottom_of_row) = place_of_row(row);
    let rows = (1..table.rows.len()).map(place_of_row);

    let mut over = Vec::new();
    if is_in_sight(head) {
        let way = Way {
            is_a_row: false,
            from: column,
            parts: columns.clone(),
        };
        let name = t!("editor.markdown.table.column").into_owned();
        let [x, y, width, line] = head;
        let handle = handle(s, COLUMN, name, way, [x, y + line + GAP]).size(width, THICK);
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
        let [x, y, ..] = own;
        // Not under the edge of the text when the last lines of the row are out of sight.
        let bottom = bottom_of_row.min(top + height);
        let handle = handle(s, ROW, name, way, [x, bottom + GAP]).size(THICK, bottom - y);
        over.push(handle.anchored_rect([x, y, 0., bottom - y], Beside::Left, Align::Start, GAP));
    }
    let carried = s.editor.parts.markdown.carried;
    if let Some(Carried { is_a_row, to }) = carried {
        let (first, last) = (columns.first(), columns.last());
        let (Some((_, left, _)), Some((_, _, right))) = (first, last) else {
            return over;
        };
        let mark = el().key(MARK).a11y_hidden().fill(s.look.accent());
        let mark = match is_a_row {
            true => {
                let (_, from, until) = place_of_row(to);
                let y = if to > row { until } else { from };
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
                let (_, _, end) = place_of_row(table.rows.len() - 1);
                let bottom = end.min(top + height);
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

/// `below` is the corner of its menu.
fn handle(s: &State, key: &'static str, name: String, way: Way, below: [f32; 2]) -> El {
    let look = &s.look;
    let handle = el()
        .key(key)
        .role("button")
        .label(name.clone())
        .radius(THICK / 2.)
        // The border of the windows cannot be seen on the text in a dark theme.
        .fill(look.field_border())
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
                    None if !drag.escaped => open(s, way.is_a_row, below),
                    _ => {}
                },
                _ => {}
            }
        });
    // The words would stay over the menu.
    match s.editor.parts.code_view.menu.is_some() {
        true => handle,
        false => handle.help(name),
    }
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

/// The menu of a handle, under the head or the row.
fn open(s: &mut State, is_a_row: bool, [x, y]: [f32; 2]) {
    let Some(tab) = s.editor.front() else {
        return;
    };
    let carets = tab.edit.carets();
    let caret = carets.first();
    let place = caret.and_then(|caret| tables::place(&tab.edit.text, caret));
    let side = caret.and_then(|caret| tables::side(&tab.edit.text, caret));
    let Some([row, column]) = place else {
        return;
    };
    let lines = match is_a_row {
        true => of_a_row(row),
        false => of_a_column(column, side.unwrap_or_default()),
    };
    s.editor.parts.code_view.menu = Some(Menu::new(Place::At(x, y), lines));
}

fn line(command: &'static str, title: Cow<'_, str>) -> Line {
    line_of_a_choice(command, title, false)
}

fn line_of_a_choice(command: &'static str, title: Cow<'_, str>, is_checked: bool) -> Line {
    Line::Item(Item {
        title: title.into_owned(),
        is_checked,
        act: Act::Command(command),
    })
}

/// What can be done to a row of so many: the head stays where it is, and is there always.
fn of_a_row((row, rows): (usize, usize)) -> Vec<Line> {
    let below = line(commands::ROW_BELOW, t!("editor.markdown.table.row_below"));
    if row == 0 {
        return vec![below];
    }
    let mut lines = vec![
        line(commands::ROW_ABOVE, t!("editor.markdown.table.row_above")),
        below,
        Line::Separator,
    ];
    if row > 1 {
        lines.push(line(commands::ROW_UP, t!("editor.markdown.table.row_up")));
    }
    if row + 1 < rows {
        lines.push(line(
            commands::ROW_DOWN,
            t!("editor.markdown.table.row_down"),
        ));
    }
    if rows > 2 {
        lines.push(Line::Separator);
    }
    lines.push(line(
        commands::ROW_GOES,
        t!("editor.markdown.table.row_goes"),
    ));
    lines
}

/// What can be done to a column of so many: the only one stays.
fn of_a_column((column, columns): (usize, usize), side: Side) -> Vec<Line> {
    let mut lines = vec![
        line(
            commands::COLUMN_BEFORE,
            t!("editor.markdown.table.column_before"),
        ),
        line(
            commands::COLUMN_AFTER,
            t!("editor.markdown.table.column_after"),
        ),
        Line::Separator,
    ];
    if column > 0 {
        lines.push(line(
            commands::COLUMN_LEFT,
            t!("editor.markdown.table.column_left"),
        ));
    }
    if column + 1 < columns {
        lines.push(line(
            commands::COLUMN_RIGHT,
            t!("editor.markdown.table.column_right"),
        ));
    }
    if columns > 1 {
        lines.push(Line::Separator);
    }
    let sides = [
        (
            commands::ALIGN_NONE,
            t!("editor.markdown.table.align_none"),
            Side::None,
        ),
        (
            commands::ALIGN_LEFT,
            t!("editor.markdown.table.align_left"),
            Side::Left,
        ),
        (
            commands::ALIGN_CENTER,
            t!("editor.markdown.table.align_center"),
            Side::Center,
        ),
        (
            commands::ALIGN_RIGHT,
            t!("editor.markdown.table.align_right"),
            Side::Right,
        ),
    ];
    let sides = sides.into_iter();
    lines.extend(sides.map(|(command, title, of)| line_of_a_choice(command, title, of == side)));
    if columns > 1 {
        lines.extend([
            Line::Separator,
            line(
                commands::COLUMN_GOES,
                t!("editor.markdown.table.column_goes"),
            ),
        ]);
    }
    lines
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

    fn commands_of(lines: &[Line]) -> Vec<&'static str> {
        let commands = lines.iter().filter_map(|line| match line {
            Line::Item(item) => match item.act {
                Act::Command(command) => Some(command),
                _ => None,
            },
            _ => None,
        });
        commands.collect()
    }

    /// Whether the menu ends with a line between groups, or has two of them together.
    fn has_a_stray_line(lines: &[Line]) -> bool {
        let is_a_line = |line: &Line| matches!(line, Line::Separator);
        let has_two = lines.windows(2).any(|two| two.iter().all(is_a_line));
        has_two || lines.last().is_some_and(is_a_line)
    }

    /// L27, LG-079: the menu has only what does something at the place of the row and of the column.
    #[test]
    fn l27_lg079_the_menu_has_what_can_be_done() {
        use commands::{
            COLUMN_GOES, COLUMN_LEFT, COLUMN_RIGHT, ROW_ABOVE, ROW_BELOW, ROW_DOWN, ROW_GOES,
            ROW_UP,
        };
        for (row, has) in [
            ((0, 4), vec![ROW_BELOW]),
            ((1, 2), vec![ROW_ABOVE, ROW_BELOW, ROW_GOES]),
            ((1, 4), vec![ROW_ABOVE, ROW_BELOW, ROW_DOWN, ROW_GOES]),
            (
                (2, 4),
                vec![ROW_ABOVE, ROW_BELOW, ROW_UP, ROW_DOWN, ROW_GOES],
            ),
            ((3, 4), vec![ROW_ABOVE, ROW_BELOW, ROW_UP, ROW_GOES]),
        ] {
            let lines = of_a_row(row);
            assert_eq!(commands_of(&lines), has, "{row:?}");
            assert!(!has_a_stray_line(&lines), "{row:?}");
        }
        for (column, has) in [
            ((0, 1), [false, false, false]),
            ((0, 3), [false, true, true]),
            ((1, 3), [true, true, true]),
            ((2, 3), [true, false, true]),
        ] {
            let lines = of_a_column(column, Side::Center);
            let commands = commands_of(&lines);
            let there = [COLUMN_LEFT, COLUMN_RIGHT, COLUMN_GOES].map(|one| commands.contains(&one));
            assert_eq!(there, has, "{column:?}");
            assert!(!has_a_stray_line(&lines), "{column:?}");
        }
    }
}

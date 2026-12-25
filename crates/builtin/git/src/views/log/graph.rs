//! The graph of a row of the log (GIT-6, docs/decisions/0059, 0167): the lanes that pass it, the lines into its commit
//! from the row above and out of it to the row below, and the commit. The columns and the colors are of
//! [`crate::log::graph`], the colors themselves of the theme; what is right of [`MAX_COLUMNS`] is not drawn, and a
//! commit there is drawn at the edge.

use rune::{Color, El, LineCap, Shape, el};
use webcyclone_plugin_api::themes::ColorRole;
use webcyclone_view_api::Look;

use crate::log::graph::{EdgeKind, Graph, MAX_COLUMNS};

/// The width of a column.
const COLUMN: f32 = 12.;
/// The room at the left of the first column, and all the room beside the columns.
const START: f32 = 2.;
const ROOM: f32 = 4.;
const LINE: f32 = 1.5;
const RADIUS: f32 = 3.5;

/// The colors of the lines, from the theme.
pub(super) type Colors = [Color; 8];

pub(super) fn colors(look: &Look) -> Colors {
    [
        ColorRole::Graph1,
        ColorRole::Graph2,
        ColorRole::Graph3,
        ColorRole::Graph4,
        ColorRole::Graph5,
        ColorRole::Graph6,
        ColorRole::Graph7,
        ColorRole::Graph8,
    ]
    .map(|role| look.color(role))
}

/// The cell of the graph of a row, as wide as the columns the row has and as high as the row.
pub(super) fn cell(graph: &Graph, row: usize, colors: &Colors, height: f32) -> El {
    el().w(width(graph, row))
        .h(height)
        .shrink_by(0.)
        .a11y_hidden()
        .shape(shape(graph, row, colors, height))
}

fn width(graph: &Graph, row: usize) -> f32 {
    COLUMN * f32::from(graph.width_of(row).min(MAX_COLUMNS)) + ROOM
}

/// The middle of a column.
fn middle_of(column: u16) -> f32 {
    COLUMN * f32::from(column) + COLUMN / 2. + START
}

/// A line of the graph of a row, by its ends.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Line {
    from: [f32; 2],
    to: [f32; 2],
    color: u16,
    dashed: bool,
}

/// The lines of a row, the lanes that pass it first, and where its commit is with its color.
fn lines(graph: &Graph, row: usize, height: f32) -> (Vec<Line>, [f32; 2], u16) {
    let middle = height / 2.;
    let passing = graph.passing(row);
    let passing = passing.filter(|lane| lane.column < MAX_COLUMNS);
    let mut lines: Vec<Line> = passing
        .map(|lane| Line {
            from: [middle_of(lane.column), 0.],
            to: [middle_of(lane.column), height],
            color: lane.color,
            dashed: lane.dashed,
        })
        .collect();
    let edges = graph.edges(row).iter();
    let edges = edges.filter(|edge| edge.from < MAX_COLUMNS && edge.to < MAX_COLUMNS);
    lines.extend(edges.map(|edge| {
        let (top, bottom) = match edge.kind {
            EdgeKind::Into | EdgeKind::Join => (0., middle),
            EdgeKind::Out => (middle, height),
        };
        Line {
            from: [middle_of(edge.from), top],
            to: [middle_of(edge.to), bottom],
            color: edge.color,
            dashed: edge.dashed,
        }
    }));
    let node = graph.rows[row];
    let at = [middle_of(node.column.min(MAX_COLUMNS - 1)), middle];
    (lines, at, node.color)
}

/// The color of a line: the ones of the theme one after the other, and around again.
fn color_of(colors: &Colors, color: u16) -> Color {
    colors[usize::from(color) % colors.len()]
}

fn shape(graph: &Graph, row: usize, colors: &Colors, height: f32) -> Shape {
    let (lines, [x, y], color) = lines(graph, row, height);
    let of = |color: u16| color_of(colors, color);
    let mut shape = Shape::with_capacity(lines.len() + 1);
    for line in &lines {
        if line.dashed {
            for (from, to) in dashes(line) {
                shape = shape.line(from, to, LINE, LineCap::Butt, of(line.color));
            }
            continue;
        }
        let [left, top] = line.from;
        shape = match left == line.to[0] {
            // A lane goes on in the row below: its ends are exact.
            true => {
                let height = line.to[1] - top;
                shape.rect([left - LINE / 2., top, LINE, height], of(line.color))
            }
            false => shape.line(line.from, line.to, LINE, LineCap::Round, of(line.color)),
        };
    }
    let dot = [x - RADIUS, y - RADIUS, RADIUS * 2., RADIUS * 2.];
    shape.rounded_rect(dot, RADIUS, of(color))
}

/// How long a dash is with the gap after it, about, and how much of it the dash has.
const DASH: f32 = 5.5;
const OF_DASH: f32 = 0.55;

/// The dashes of a line: a whole number of them, so that the ones of the row below go on alike.
fn dashes(line: &Line) -> Vec<([f32; 2], [f32; 2])> {
    let ([x, y], [to_x, to_y]) = (line.from, line.to);
    let length = (to_x - x).hypot(to_y - y);
    let count = (length / DASH).round().max(1.);
    let at = |part: f32| {
        let part = part / count;
        [x + (to_x - x) * part, y + (to_y - y) * part]
    };
    let dashes = (0..count as usize).map(|index| index as f32);
    dashes
        .map(|index| (at(index), at(index + OF_DASH)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{log::graph::Layout, views::log::COMMIT_ROW};

    /// G45, GT-78: a dashed line begins at its start, does not leave it, and has gaps.
    #[test]
    fn g45_the_dashes_of_a_line() {
        let line = Line {
            from: [10., 0.],
            to: [10., COMMIT_ROW],
            color: 0,
            dashed: true,
        };
        let dashes = dashes(&line);
        assert_eq!(dashes.len(), 4);
        assert_eq!(dashes[0].0, [10., 0.]);
        assert!(
            dashes
                .iter()
                .all(|(from, to)| from[0] == 10. && to[0] == 10.)
        );
        for pair in dashes.windows(2) {
            assert!(pair[0].1[1] < pair[1].0[1], "a gap: {pair:?}");
        }
        assert!(dashes[3].1[1] < COMMIT_ROW);
    }

    fn graph(commits: &[(u32, &[u32])]) -> Graph {
        let mut layout = Layout::default();
        for (commit, parents) in commits {
            layout.push(*commit, parents);
        }
        let mut graph = Graph::default();
        graph.append(layout.take());
        graph
    }

    fn line(from: (u16, f32), to: (u16, f32), color: u16) -> Line {
        let at = |(column, y): (u16, f32)| [middle_of(column), y];
        Line {
            from: at(from),
            to: at(to),
            color,
            dashed: false,
        }
    }

    /// GIT-6: a merge with the two lines out of it, a lane that passes the other commit, and the fork the lanes join in; the
    /// lines of a row meet the ones of the next at the same place, and a line has one color all the way.
    #[test]
    fn rs5_git6_the_lines_of_a_merge_and_its_fork() {
        let graph = graph(&[(1, &[2, 3]), (2, &[4]), (3, &[4]), (4, &[])]);
        let half = COMMIT_ROW / 2.;
        let (merge, at, _) = lines(&graph, 0, COMMIT_ROW);
        assert_eq!(at, [middle_of(0), half]);
        assert_eq!(
            merge,
            [
                line((0, half), (0, COMMIT_ROW), 0),
                line((0, half), (1, COMMIT_ROW), 1)
            ]
        );
        let (second, at, _) = lines(&graph, 1, COMMIT_ROW);
        assert_eq!(at, [middle_of(0), half]);
        assert!(
            second.contains(&line((1, 0.), (1, COMMIT_ROW), 1)),
            "a lane passes: {second:?}"
        );
        let (third, at, color) = lines(&graph, 2, COMMIT_ROW);
        assert_eq!((at, color), ([middle_of(1), half], 1));
        assert!(third.contains(&line((1, 0.), (1, half), 1)), "{third:?}");
        for row in 0..3 {
            let ends = |row: usize, y: f32| {
                let (lines, ..) = lines(&graph, row, COMMIT_ROW);
                let ends = lines.into_iter().flat_map(|line| [line.from, line.to]);
                let mut ends: Vec<i32> = ends
                    .filter(|end| end[1] == y)
                    .map(|end| end[0] as i32)
                    .collect();
                ends.sort_unstable();
                ends.dedup();
                ends
            };
            assert_eq!(
                ends(row, COMMIT_ROW),
                ends(row + 1, 0.),
                "the rows {row} and {}",
                row + 1
            );
        }
    }

    /// GIT-6: sixteen columns are drawn at most: the cell is not wider, no line goes out of it, and a commit that is further
    /// right is at the edge.
    #[test]
    fn rs5_git6_the_graph_has_sixteen_columns_at_most() {
        // Twenty branches side by side, then their commits.
        let tips: Vec<(u32, Vec<u32>)> = (0..20).map(|tip| (tip, vec![100 + tip])).collect();
        let tips: Vec<(u32, &[u32])> = tips
            .iter()
            .map(|(tip, parents)| (*tip, parents.as_slice()))
            .collect();
        let graph = graph(&tips);
        assert_eq!(graph.width_of(19), 20);
        let edge = COLUMN * f32::from(MAX_COLUMNS) + ROOM;
        assert_eq!(width(&graph, 19), edge);
        assert_eq!(width(&graph, 0), COLUMN + ROOM);
        let (lines, at, _) = lines(&graph, 19, COMMIT_ROW);
        assert_eq!(at[0], middle_of(MAX_COLUMNS - 1));
        assert_eq!(
            lines.len(),
            usize::from(MAX_COLUMNS),
            "the lanes of the first ones pass"
        );
        assert!(
            lines
                .iter()
                .all(|line| line.from[0] < edge && line.to[0] < edge)
        );
    }

    /// GIT-6: the lines have the eight colors of the graph of the theme, one after the other and around again.
    #[test]
    fn rs5_git6_the_colors_are_of_the_theme() {
        for dark in [false, true] {
            let look = Look::standard(dark);
            let colors = colors(&look);
            assert_eq!(colors[0], look.color(ColorRole::Graph1));
            assert_eq!(colors[1], look.color(ColorRole::Graph2));
            assert_eq!(colors[7], look.color(ColorRole::Graph8));
            assert_ne!(colors[0], colors[1]);
            assert_eq!(color_of(&colors, 7), colors[7]);
            assert_eq!(color_of(&colors, 8), colors[0]);
            assert_eq!(color_of(&colors, 17), colors[1]);
        }
    }
}

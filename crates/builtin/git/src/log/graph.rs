//! The lines of the graph of the log, by columns (GIT-6). Adapted from the probe of the views of step 1
//! (`prototype/stage3/views/src/graph/layout.rs`, docs/plans/stage-3/report-step-1-views.md).
//!
//! One pass over the commits in the order of the list, newest first: the order of `git log --topo-order`,
//! every commit before its parents. A lane is a column that waits for a commit: the parent of a commit above
//! it. A commit takes the leftmost lane that waits for it, or a free one when none does (the head of a
//! branch); the other lanes that wait for it end in it. Its first parent goes on in its lane, unless a lane
//! waits for that parent already; each other parent gets the lane that waits for it, else a free one. Lanes
//! keep their columns: a column that frees is taken by the next new lane, nothing shifts sideways, and long
//! edges are not folded (question 11 of docs/decisions/0050: the view cuts the graph at [`MAX_COLUMNS`]).
//!
//! A row depends only on the rows above it and its commit, so the layout goes by parts as the commits come,
//! and a row never changes once it is made ([`Layout::push`]). A lane that passes rows is kept as one
//! segment, not as an edge in each row: the memory goes by the lanes, not by the rows times the columns.
//!
//! A commit is named by a key the reader gives it (`u32`), the same for a commit and for the parents that
//! name it.

/// The widest graph the view draws, in columns: lanes to the right of it are cut. Question 11 of
/// docs/decisions/0050 is open (the reference folds long edges into arrows); as recommended there, this
/// stage does not fold them and limits the width here, in one place.
pub const MAX_COLUMNS: u16 = 16;

/// What one row draws between its top and its bottom, the commit in the middle; the lanes that only pass
/// the row are [`Graph::through`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edge {
    pub kind: EdgeKind,
    /// The column at the top of the row (`Into`) or of the commit (`Out`).
    pub from: u16,
    /// The column of the commit (`Into`) or at the bottom of the row (`Out`).
    pub to: u16,
    pub color: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeKind {
    /// From the top of the row into the commit.
    Into,
    /// From the commit to the bottom of the row.
    Out,
}

/// The commit of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub column: u16,
    pub color: u16,
    /// The first edge of the row in [`Graph::edges`]; the next row starts where this one ends.
    start: u32,
}

/// A lane that passes rows `first..=last` in one column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    pub column: u16,
    pub color: u16,
    pub first: u32,
    /// `u32::MAX` while the lane is open: its commit has not come yet.
    pub last: u32,
}

/// How many rows a bucket of the index of segments covers.
const BUCKET: u32 = 256;

/// The rows of the graph made so far.
#[derive(Default, Debug)]
pub struct Graph {
    pub rows: Vec<Row>,
    pub edges: Vec<Edge>,
    /// The most columns any row has.
    pub width: u16,
    /// The closed lanes, and for each bucket of rows the ones that pass it.
    segments: Vec<Segment>,
    buckets: Vec<Vec<u32>>,
    /// The lanes that are open after the last row.
    open: Vec<Segment>,
}

impl Graph {
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The edges into and out of the commit of a row.
    pub fn edges(&self, row: usize) -> &[Edge] {
        let start = self.rows[row].start as usize;
        let end = self
            .rows
            .get(row + 1)
            .map_or(self.edges.len(), |next| next.start as usize);
        &self.edges[start..end]
    }

    /// The lanes that pass a row: `(column, color)`.
    pub fn through(&self, row: usize) -> impl Iterator<Item = (u16, u16)> + '_ {
        let row = row as u32;
        let bucket = self.buckets.get((row / BUCKET) as usize);
        let closed = bucket
            .into_iter()
            .flatten()
            .map(|&index| self.segments[index as usize]);
        closed
            .chain(self.open.iter().copied())
            .filter(move |segment| segment.first <= row && row <= segment.last)
            .map(|segment| (segment.column, segment.color))
    }

    /// The columns a row needs: its commit, its edges and the lanes that pass it.
    pub fn width_of(&self, row: usize) -> u16 {
        let node = self.rows[row].column;
        let edges = self.edges(row).iter().map(|edge| edge.from.max(edge.to));
        let through = self.through(row).map(|(column, _)| column);
        edges.chain(through).fold(node, u16::max) + 1
    }

    /// How many bytes it takes, for the measures.
    pub fn bytes(&self) -> usize {
        let buckets: usize = self
            .buckets
            .iter()
            .map(|bucket| size_of::<Vec<u32>>() + bucket.capacity() * size_of::<u32>())
            .sum();
        self.rows.capacity() * size_of::<Row>()
            + self.edges.capacity() * size_of::<Edge>()
            + (self.segments.capacity() + self.open.capacity()) * size_of::<Segment>()
            + buckets
    }

    /// Takes a part that [`Layout::take`] gave: its rows go after these.
    pub fn append(&mut self, part: Graph) {
        let offset = self.edges.len() as u32;
        self.rows.extend(part.rows.into_iter().map(|row| Row {
            start: row.start + offset,
            ..row
        }));
        self.edges.extend(part.edges);
        self.width = self.width.max(part.width);
        let from = self.segments.len();
        self.segments.extend(part.segments);
        self.index_segments(from);
        self.open = part.open;
    }

    /// Puts the segments from `from` on into the buckets of the rows they pass.
    fn index_segments(&mut self, from: usize) {
        for index in from..self.segments.len() {
            let segment = self.segments[index];
            let (first, last) = (segment.first / BUCKET, segment.last / BUCKET);
            if self.buckets.len() <= last as usize {
                self.buckets.resize_with(last as usize + 1, Vec::new);
            }
            for bucket in first..=last {
                self.buckets[bucket as usize].push(index as u32);
            }
        }
    }
}

/// What a column waits for, its color, and the row whose commit started it.
#[derive(Clone, Copy, Debug)]
struct Lane {
    waits: u32,
    color: u16,
    since: u32,
}

/// The state between parts: the lanes at the bottom of the last row.
#[derive(Default)]
pub struct Layout {
    lanes: Vec<Option<Lane>>,
    next_color: u16,
    /// Rows made, the taken ones too.
    made: u32,
    graph: Graph,
}

impl Layout {
    /// Adds the row of the next commit: its key and the keys of its parents.
    pub fn push(&mut self, commit: u32, parents: &[u32]) {
        let start = self.graph.edges.len() as u32;
        let row = self.made;
        let edges = &mut self.graph.edges;

        // The leftmost lane that waits for this commit, else a free column: a new line.
        let waiting = self
            .lanes
            .iter()
            .position(|lane| lane.is_some_and(|lane| lane.waits == commit));
        let (column, color) = match waiting {
            Some(index) => (index as u16, self.lanes[index].map_or(0, |lane| lane.color)),
            None => {
                let color = self.next_color;
                self.next_color = self.next_color.wrapping_add(1);
                (free_lane(&mut self.lanes, None), color)
            }
        };
        // Every lane that waits for it ends in it.
        for (index, slot) in self.lanes.iter_mut().enumerate() {
            let Some(lane) = *slot else { continue };
            if lane.waits != commit {
                continue;
            }
            edges.push(Edge {
                kind: EdgeKind::Into,
                from: index as u16,
                to: column,
                color: lane.color,
            });
            if row > lane.since + 1 {
                self.graph.segments.push(Segment {
                    column: index as u16,
                    color: lane.color,
                    first: lane.since + 1,
                    last: row - 1,
                });
            }
            *slot = None;
        }

        // The parents: the first one in the lane of the commit, unless a lane waits for it already.
        for (number, &parent) in parents.iter().enumerate() {
            let waiting = self
                .lanes
                .iter()
                .position(|lane| lane.is_some_and(|lane| lane.waits == parent));
            let (to, lane_color) = match waiting {
                Some(index) => (index as u16, self.lanes[index].map_or(0, |lane| lane.color)),
                None if number == 0 => {
                    self.lanes[column as usize] = Some(Lane {
                        waits: parent,
                        color,
                        since: row,
                    });
                    (column, color)
                }
                None => {
                    let lane_color = self.next_color;
                    self.next_color = self.next_color.wrapping_add(1);
                    let index = free_lane(&mut self.lanes, Some(column));
                    self.lanes[index as usize] = Some(Lane {
                        waits: parent,
                        color: lane_color,
                        since: row,
                    });
                    (index, lane_color)
                }
            };
            edges.push(Edge {
                kind: EdgeKind::Out,
                from: column,
                to,
                color: if number == 0 { color } else { lane_color },
            });
        }
        while matches!(self.lanes.last(), Some(None)) {
            self.lanes.pop();
        }
        let width = self.lanes.len().max(column as usize + 1) as u16;
        self.graph.width = self.graph.width.max(width);
        self.graph.rows.push(Row {
            column,
            color,
            start,
        });
        self.made += 1;
    }

    /// The rows made since the last call, as a graph of their own, with the lanes open after them: what goes
    /// to the view by parts ([`Graph::append`]).
    pub fn take(&mut self) -> Graph {
        let open = self.lanes.iter().enumerate().filter_map(|(index, lane)| {
            let lane = (*lane)?;
            Some(Segment {
                column: index as u16,
                color: lane.color,
                first: lane.since + 1,
                last: u32::MAX,
            })
        });
        self.graph.open = open.collect();
        std::mem::take(&mut self.graph)
    }

    /// How many lanes wait at the bottom of the last row.
    pub fn open_lanes(&self) -> usize {
        self.lanes.iter().filter(|lane| lane.is_some()).count()
    }
}

/// The leftmost free column, not `taken`; a new one at the right if there is none.
fn free_lane(lanes: &mut Vec<Option<Lane>>, taken: Option<u16>) -> u16 {
    let free = lanes
        .iter()
        .enumerate()
        .position(|(index, lane)| lane.is_none() && Some(index as u16) != taken);
    match free {
        Some(index) => index as u16,
        None => {
            lanes.push(None);
            (lanes.len() - 1) as u16
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The graph of commits given by the keys of their parents, the commit of a row being its number; by
    /// parts of `part` rows.
    fn laid_out(commits: &[&[u32]], part: usize) -> Graph {
        let mut layout = Layout::default();
        let mut graph = Graph::default();
        for (commit, parents) in commits.iter().enumerate() {
            layout.push(commit as u32, parents);
            if (commit + 1) % part == 0 {
                graph.append(layout.take());
            }
        }
        graph.append(layout.take());
        graph
    }

    /// A row as text: `column: <edges> | <lanes through>`, edges as `v0>1` (into the commit) and `^0>1` (out of
    /// it), the lanes by their columns.
    fn rows(graph: &Graph) -> Vec<String> {
        (0..graph.len())
            .map(|row| {
                let edges: Vec<String> = graph
                    .edges(row)
                    .iter()
                    .map(|edge| {
                        let kind = match edge.kind {
                            EdgeKind::Into => 'v',
                            EdgeKind::Out => '^',
                        };
                        format!("{kind}{}>{}", edge.from, edge.to)
                    })
                    .collect();
                let mut through: Vec<u16> = graph.through(row).map(|(column, _)| column).collect();
                through.sort_unstable();
                format!(
                    "{}: {} | {through:?}",
                    graph.rows[row].column,
                    edges.join(" ")
                )
            })
            .collect()
    }

    fn expect(commits: &[&[u32]], expected: &[&str], width: u16) {
        for part in [1, 2, 1000] {
            let graph = laid_out(commits, part);
            assert_eq!(rows(&graph), expected, "by parts of {part}");
            assert_eq!(graph.width, width, "the width, by parts of {part}");
        }
    }

    /// GIT-6: a linear history is one column.
    #[test]
    fn git6_a_linear_history_is_one_column() {
        expect(
            &[&[1], &[2], &[]],
            &["0: ^0>0 | []", "0: v0>0 ^0>0 | []", "0: v0>0 | []"],
            1,
        );
    }

    /// GIT-6: two branches from one commit: the second head takes a free column and joins the first lane.
    ///
    /// ```text
    /// *   0
    /// | * 1
    /// |/
    /// *   2
    /// ```
    #[test]
    fn git6_a_branch_takes_a_column_and_joins_its_base() {
        expect(
            &[&[2], &[2], &[]],
            &["0: ^0>0 | []", "1: ^1>0 | [0]", "0: v0>0 | []"],
            2,
        );
    }

    /// GIT-6: a merge opens a lane for its second parent; the fork below closes it.
    ///
    /// ```text
    /// *   0
    /// |\
    /// * | 1
    /// | * 2
    /// |/
    /// *   3
    /// ```
    #[test]
    fn git6_a_merge_opens_a_lane_and_the_fork_closes_it() {
        expect(
            &[&[1, 2], &[3], &[3], &[]],
            &[
                "0: ^0>0 ^0>1 | []",
                "0: v0>0 ^0>0 | [1]",
                "1: v1>1 ^1>0 | [0]",
                "0: v0>0 | []",
            ],
            2,
        );
    }

    /// GIT-6: a merge of two histories without a common commit: two roots, each lane ends in its own.
    #[test]
    fn git6_two_roots_end_their_lanes() {
        expect(
            &[&[1, 2], &[], &[]],
            &["0: ^0>0 ^0>1 | []", "0: v0>0 | [1]", "1: v1>1 | []"],
            2,
        );
    }

    /// GIT-6: an octopus merge of three branches opens a lane for each parent after the first.
    #[test]
    fn git6_an_octopus_merge_opens_a_lane_for_each_branch() {
        expect(
            &[&[1, 2, 3], &[4], &[4], &[4], &[]],
            &[
                "0: ^0>0 ^0>1 ^0>2 | []",
                "0: v0>0 ^0>0 | [1, 2]",
                "1: v1>1 ^1>0 | [0, 2]",
                "2: v2>2 ^2>0 | [0]",
                "0: v0>0 | []",
            ],
            3,
        );
    }

    /// GIT-6: a merge whose first parent waits in another lane: the line of the first parent goes there, and
    /// the other parent gets a new column, not the one of the merge, so a line straight down from a commit is
    /// always its first parent.
    #[test]
    fn git6_a_line_straight_down_is_the_first_parent() {
        expect(
            &[&[2], &[2, 3], &[], &[]],
            &[
                "0: ^0>0 | []",
                "1: ^1>0 ^1>2 | [0]",
                "0: v0>0 | [2]",
                "2: v2>2 | []",
            ],
            3,
        );
    }

    /// GIT-6: a column that frees is taken by the next new lane while the one to its right goes on; nothing
    /// shifts sideways.
    #[test]
    fn git6_a_free_column_is_taken_again_and_nothing_shifts() {
        // 2 ends the lane of column 0; 3 is a new head and takes it while 1 waits for 4 in column 1.
        expect(
            &[&[2], &[4], &[], &[5], &[], &[]],
            &[
                "0: ^0>0 | []",
                "1: ^1>1 | [0]",
                "0: v0>0 | [1]",
                "0: ^0>0 | [1]",
                "1: v1>1 | [0]",
                "0: v0>0 | []",
            ],
            2,
        );
    }

    /// The same rows whether the commits come at once or by parts, on a long history with many branches.
    #[test]
    fn git6_the_layout_by_parts_is_the_layout_at_once() {
        // A history of branches that fork from the line of the first parents and are merged back.
        let mut commits: Vec<Vec<u32>> = Vec::new();
        let count = 3_000u32;
        for commit in 0..count {
            let next = commit + 1;
            let parents = match commit % 7 {
                _ if next >= count => vec![],
                0 if commit + 5 < count => vec![next, commit + 5],
                3 => vec![(commit + 9).min(count - 1)],
                _ => vec![next],
            };
            commits.push(parents);
        }
        let commits: Vec<&[u32]> = commits.iter().map(Vec::as_slice).collect();
        let whole = laid_out(&commits, usize::MAX);
        for part in [1, 7, 256, 1000] {
            let parts = laid_out(&commits, part);
            assert_eq!(rows(&parts), rows(&whole), "by parts of {part}");
        }
        assert!(whole.width > 1, "{}", whole.width);
    }
}

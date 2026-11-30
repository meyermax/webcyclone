//! The lines of the log graph, by columns (GIT-6).
//!
//! One pass over the commits in the order of the list, newest first. A lane is a column that waits for a
//! commit: the parent of a commit above it. A commit takes the leftmost lane that waits for it, or a free
//! one when none does (the head of a branch); the other lanes that wait for it end in it. Its first
//! parent goes on in its lane, unless a lane waits for that parent already; each other parent gets the lane
//! that waits for it, else a free one. Lanes keep their columns: a column that frees is taken by the next
//! new lane, nothing shifts sideways.
//!
//! A row depends only on the rows above it and its commit, so the layout goes by parts as commits come,
//! and a row never changes once it is made ([`Layout::push`]).

/// What one row draws between its top and its bottom, the commit in the middle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edge {
    pub kind: EdgeKind,
    /// The column at the top of the row (`Through`, `Into`) or of the commit (`Out`).
    pub from: u16,
    /// The column at the bottom of the row (`Through`, `Out`) or of the commit (`Into`).
    pub to: u16,
    pub color: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeKind {
    /// A lane that passes the row from top to bottom: `from == to`.
    Through,
    /// From the top of the row into the commit.
    Into,
    /// From the commit to the bottom of the row.
    Out,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub column: u16,
    pub color: u16,
    /// The first edge of the row in [`Graph::edges`]; the next row starts where this one ends.
    start: u32,
}

/// A lane that passes rows `first..=last` in one column: what a compact graph keeps instead of an edge
/// `Through` in each of these rows.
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
#[derive(Default)]
pub struct Graph {
    pub rows: Vec<Row>,
    pub edges: Vec<Edge>,
    /// The most columns any row has.
    pub width: u16,
    /// Compact graphs only: the closed lanes, and for each bucket of rows the ones that pass it.
    pub segments: Vec<Segment>,
    buckets: Vec<Vec<u32>>,
    /// The lanes that are open after the last row.
    pub open: Vec<Segment>,
}

impl Row {
    /// The same row in a graph whose edges start `offset` later.
    pub fn shifted(self, offset: u32) -> Self {
        Self {
            start: self.start + offset,
            ..self
        }
    }
}

impl Graph {
    pub fn edges(&self, row: usize) -> &[Edge] {
        let start = self.rows[row].start as usize;
        let end = self
            .rows
            .get(row + 1)
            .map_or(self.edges.len(), |next| next.start as usize);
        &self.edges[start..end]
    }

    /// The lanes that pass a row of a compact graph: from the bucket of the row and the open ones.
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

    pub fn bytes(&self) -> usize {
        let buckets: usize = self
            .buckets
            .iter()
            .map(|bucket| size_of::<Vec<u32>>() + bucket.capacity() * size_of::<u32>())
            .sum();
        self.rows.capacity() * size_of::<Row>()
            + self.edges.capacity() * size_of::<Edge>()
            + self.segments.capacity() * size_of::<Segment>()
            + buckets
    }

    /// Takes a part that [`Layout::take`] gave: its rows go after these.
    pub fn append(&mut self, part: Graph) {
        let offset = self.edges.len() as u32;
        self.rows
            .extend(part.rows.into_iter().map(|row| row.shifted(offset)));
        self.edges.extend(part.edges);
        self.width = self.width.max(part.width);
        let from = self.segments.len();
        self.segments.extend(part.segments);
        self.index_segments(from);
        self.open = part.open;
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
    /// Lanes are kept as segments, not as an edge in each row they pass.
    compact: bool,
    /// Rows made, the taken ones too.
    made: u32,
    pub graph: Graph,
}

impl Layout {
    /// A layout that keeps lanes as segments: memory by lanes, not by rows times columns.
    pub fn compact() -> Self {
        Self {
            compact: true,
            ..Self::default()
        }
    }

    /// Adds the row of the next commit. `commit` is its place in the list, `parents` theirs: later in it.
    pub fn push(&mut self, commit: u32, parents: &[u32]) {
        let start = self.graph.edges.len() as u32;
        let row = self.made;
        let edges = &mut self.graph.edges;

        // The lanes that wait for this commit end in it.
        let mut column = None;
        let mut color = 0;
        for (index, lane) in self.lanes.iter().enumerate() {
            if let Some(lane) = lane
                && lane.waits == commit
                && column.is_none()
            {
                column = Some(index as u16);
                color = lane.color;
            }
        }
        let column = match column {
            Some(column) => column,
            None => {
                color = self.next_color;
                self.next_color = self.next_color.wrapping_add(1);
                free_lane(&mut self.lanes, None)
            }
        };
        for (index, slot) in self.lanes.iter_mut().enumerate() {
            let Some(lane) = *slot else { continue };
            if lane.waits == commit {
                edges.push(Edge {
                    kind: EdgeKind::Into,
                    from: index as u16,
                    to: column,
                    color: lane.color,
                });
                if self.compact && row > lane.since + 1 {
                    self.graph.segments.push(Segment {
                        column: index as u16,
                        color: lane.color,
                        first: lane.since + 1,
                        last: row - 1,
                    });
                }
                *slot = None;
            } else if !self.compact {
                edges.push(Edge {
                    kind: EdgeKind::Through,
                    from: index as u16,
                    to: index as u16,
                    color: lane.color,
                });
            }
        }

        // The parents: the first one in the lane of the commit, if no lane waits for it already.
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

    /// Ends the layout of what came: the open lanes become the open segments of the graph, so that the rows
    /// so far are whole.
    pub fn finish(&mut self) {
        if !self.compact {
            return;
        }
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
        self.graph.index_segments(0);
    }

    /// The rows made since the last call, as a graph of their own: what goes to the view by parts.
    pub fn take(&mut self) -> Graph {
        self.finish();
        let mut part = std::mem::take(&mut self.graph);
        // The view indexes the segments itself when it appends the part.
        part.buckets.clear();
        part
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

    /// 0 merges 2 into 1; 1 and 2 have the parent 3.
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
        let mut layout = Layout::default();
        let commits: [&[u32]; 4] = [&[1, 2], &[3], &[3], &[]];
        for (commit, parents) in commits.iter().enumerate() {
            layout.push(commit as u32, parents);
        }
        let graph = &layout.graph;
        let columns: Vec<u16> = graph.rows.iter().map(|row| row.column).collect();
        assert_eq!(columns, [0, 0, 1, 0]);
        assert_eq!(graph.width, 2);
        let kinds = |row| -> Vec<(EdgeKind, u16, u16)> {
            graph
                .edges(row)
                .iter()
                .map(|edge| (edge.kind, edge.from, edge.to))
                .collect()
        };
        use EdgeKind::*;
        assert_eq!(kinds(0), [(Out, 0, 0), (Out, 0, 1)]);
        assert_eq!(kinds(1), [(Into, 0, 0), (Through, 1, 1), (Out, 0, 0)]);
        // The first parent of 2 waits in column 0 already: the line goes over to it.
        assert_eq!(kinds(2), [(Through, 0, 0), (Into, 1, 1), (Out, 1, 0)]);
        assert_eq!(kinds(3), [(Into, 0, 0)]);
        assert_eq!(layout.open_lanes(), 0);
    }

    /// A compact graph has the same lanes in each row as the full one, by parts too.
    #[test]
    fn git6_a_compact_graph_has_the_lanes_of_the_full_one() {
        use crate::graph::history::{Shape, generate};
        let history = generate(Shape {
            commits: 3_000,
            open_branches: 30,
            seed: 13,
        });
        let mut full = Layout::default();
        let mut compact = Layout::compact();
        let mut graph = Graph::default();
        for commit in 0..history.len() {
            full.push(commit as u32, history.parents(commit));
            compact.push(commit as u32, history.parents(commit));
            if commit % 97 == 0 {
                graph.append(compact.take());
            }
        }
        graph.append(compact.take());
        for row in 0..history.len() {
            let mut expected: Vec<(u16, u16)> = full
                .graph
                .edges(row)
                .iter()
                .filter(|edge| edge.kind == EdgeKind::Through)
                .map(|edge| (edge.from, edge.color))
                .collect();
            let mut found: Vec<(u16, u16)> = graph.through(row).collect();
            expected.sort();
            found.sort();
            assert_eq!(found, expected, "row {row}");
            let others = |graph: &Graph| -> Vec<Edge> {
                let edges = graph.edges(row).iter();
                edges
                    .filter(|edge| edge.kind != EdgeKind::Through)
                    .copied()
                    .collect()
            };
            assert_eq!(others(&graph), others(&full.graph), "row {row}");
        }
        assert!(
            graph.bytes() < full.graph.bytes(),
            "{} {}",
            graph.bytes(),
            full.graph.bytes()
        );
    }

    /// Two branch heads without children in the list each take a column.
    #[test]
    fn git6_heads_without_children_take_free_columns() {
        let mut layout = Layout::default();
        let commits: [&[u32]; 3] = [&[2], &[2], &[]];
        for (commit, parents) in commits.iter().enumerate() {
            layout.push(commit as u32, parents);
        }
        let columns: Vec<u16> = layout.graph.rows.iter().map(|row| row.column).collect();
        assert_eq!(columns, [0, 1, 0]);
    }
}

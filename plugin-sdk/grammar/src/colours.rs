//! The colours of a text as data: runs of bytes that do not overlap, each with the captures of the query that
//! cover it, the one that wins last (PL-11).
//!
//! The order is the one of the highlighter of the editor (gpui-kit, `SyntaxHighlighter::styles`), so a
//! grammar colours a text the same in the host as natively: the matches of the query in the order the cursor
//! finds them, and a capture of the same node as the capture before it takes the name of that one; then, where
//! captures overlap, the one that starts later wins, and of two that start together the one found later.

use std::{collections::BTreeMap, ops::Range};

use tree_sitter::{Query, QueryCursor, StreamingIterator as _, Tree};

/// What a region of the text is coloured with.
#[derive(Default)]
pub struct Colours {
    /// Where the runs replace the ones the host has: byte ranges of the text, in order, apart.
    pub regions: Vec<Range<usize>>,
    /// The lists of captures the runs name, each in the order the captures win.
    pub lists: Vec<Vec<u32>>,
    /// Runs in order, apart, inside the regions: start, end, the index of its list.
    pub runs: Vec<(usize, usize, u32)>,
}

impl Colours {
    /// The runs of `regions`: each one grows to the nodes it captures, so a node is coloured whole.
    pub fn of(query: &Query, tree: &Tree, text: &[u8], regions: Vec<Range<usize>>) -> Self {
        let mut colours = Self::default();
        let mut lists = BTreeMap::new();
        let mut grown = Vec::new();
        for region in regions {
            let (region, items) = captured(query, tree, text, region);
            grown.push((region, items));
        }
        // Growing may have joined regions.
        grown.sort_by_key(|(region, _)| region.start);
        let mut merged: Vec<(Range<usize>, Vec<Item>)> = Vec::new();
        for (region, items) in grown {
            match merged.last_mut() {
                Some((last, _)) if region.start <= last.end => {
                    let joined = last.start..last.end.max(region.end);
                    let (joined, items) = captured(query, tree, text, joined);
                    if let Some(last) = merged.last_mut() {
                        *last = (joined, items);
                    }
                }
                _ => merged.push((region, items)),
            }
        }
        for (region, items) in merged {
            colours.flatten(&region, &items, &mut lists);
            colours.regions.push(region);
        }
        colours
    }

    /// The runs of the captures of one region, clipped to it.
    fn flatten(
        &mut self,
        region: &Range<usize>,
        items: &[Item],
        lists: &mut BTreeMap<Vec<u32>, u32>,
    ) {
        // As the editor clips them.
        let clipped: Vec<(Range<usize>, u32)> = items
            .iter()
            .map(|item| {
                let start = item.range.start.max(region.start);
                let end = item.range.end.min(region.end).max(start);
                (start..end, item.capture)
            })
            .filter(|(range, _)| !range.is_empty())
            .collect();
        // Ends before starts at the same place; starts in the order they win.
        let mut events: Vec<(usize, bool, usize)> = Vec::with_capacity(clipped.len() * 2);
        for (index, (range, _)) in clipped.iter().enumerate() {
            events.push((range.start, true, index));
            events.push((range.end, false, index));
        }
        events.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        let mut active: Vec<usize> = Vec::new();
        let mut last = region.start;
        for (at, is_start, index) in events {
            if at > last && !active.is_empty() {
                let list: Vec<u32> = active.iter().map(|&index| clipped[index].1).collect();
                self.run(last, at, list, lists);
            }
            if is_start {
                active.push(index);
            } else {
                active.retain(|&other| other != index);
            }
            last = at;
        }
    }

    /// A run, joined with the one before it when it goes on with the same captures.
    fn run(
        &mut self,
        start: usize,
        end: usize,
        list: Vec<u32>,
        lists: &mut BTreeMap<Vec<u32>, u32>,
    ) {
        let next = u32::try_from(self.lists.len()).unwrap_or(u32::MAX);
        let index = *lists.entry(list).or_insert_with_key(|list| {
            self.lists.push(list.clone());
            next
        });
        if let Some(previous) = self.runs.last_mut()
            && previous.1 == start
            && previous.2 == index
        {
            previous.1 = end;
            return;
        }
        self.runs.push((start, end, index));
    }
}

/// A capture of a node.
struct Item {
    range: Range<usize>,
    capture: u32,
}

/// The captures in `region` and the region grown to the nodes they capture; again while it grows.
fn captured(
    query: &Query,
    tree: &Tree,
    text: &[u8],
    region: Range<usize>,
) -> (Range<usize>, Vec<Item>) {
    let mut region = region;
    loop {
        let items = items(query, tree, text, region.clone());
        let start = items
            .iter()
            .map(|item| item.range.start)
            .min()
            .unwrap_or(region.start);
        let end = items
            .iter()
            .map(|item| item.range.end)
            .max()
            .unwrap_or(region.end);
        let grown = start.min(region.start)..end.max(region.end).min(text.len());
        if grown == region {
            return (region, items);
        }
        region = grown;
    }
}

/// The captures of the matches in `range`, in the order of the cursor; a capture of the node of the capture
/// before it takes its name, as in the editor.
fn items(query: &Query, tree: &Tree, text: &[u8], range: Range<usize>) -> Vec<Item> {
    let mut cursor = QueryCursor::new();
    cursor.set_byte_range(range);
    let mut matches = cursor.matches(query, tree.root_node(), text);
    let mut items: Vec<Item> = Vec::new();
    while let Some(found) = matches.next() {
        for capture in found.captures {
            let range = capture.node.byte_range();
            let capture = match items.last() {
                Some(last) if last.range == range => last.capture,
                _ => capture.index,
            };
            items.push(Item { range, capture });
        }
    }
    items
}

/// The lines that fold: the nodes the query of folds captures over three lines or more, one a first line, by
/// the rule of the folds of the editor for its own grammars. Only the nodes that meet `regions`: after an edit,
/// the regions that are coloured again; the host keeps the folds of the rest.
pub fn folds(
    query: &Query,
    tree: &Tree,
    text: &[u8],
    regions: &[Range<usize>],
) -> Vec<(usize, usize)> {
    let mut folds: BTreeMap<usize, usize> = BTreeMap::new();
    for region in regions {
        let mut cursor = QueryCursor::new();
        cursor.set_byte_range(region.clone());
        let mut matches = cursor.matches(query, tree.root_node(), text);
        while let Some(found) = matches.next() {
            for capture in found.captures {
                let start = capture.node.start_position().row;
                let end = capture.node.end_position();
                // A node with its line feed ends at the start of the next line, which is not its own.
                let end = end.row - usize::from(end.column == 0 && end.row > start);
                if end.saturating_sub(start) >= 2 {
                    folds.entry(start).or_insert(end);
                }
            }
        }
    }
    folds.into_iter().collect()
}

//! The elements of a tree or a list: what is loaded, expanded and selected, and the rows that follow
//! from it. A list is a tree of one level. Nothing here draws or calls a plugin.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, hash_map::Entry},
    ops::Range,
};

use super::text::SharedString;
use webcyclone_core::api::{
    icons::Icon,
    positions,
    text::{Position as TextPosition, Span},
    texts::Label,
    tool_windows::{CheckChange, ListItem, ToolWindowEvent, TreeNode},
};

use super::load::Load;

/// A label longer than this, in UTF-16 units, is shown in part (`tool-windows.wit`).
pub(super) const LABEL_LIMIT: u32 = 500;
/// How much of a long label is shown before its first match.
const BEFORE_MATCH: u32 = 100;
/// What stands for the part of a label that is cut off.
const CUT: &str = "…";
/// How many elements below a node Expand Selected shows at most (UI-13): a folder of a project of 100 thousand files
/// such as `node_modules` is not asked for to its end. Past it the folders stay collapsed.
pub(crate) const UNFOLD_LIMIT: usize = 2000;

/// A tree node or a list item.
#[derive(Debug, Default)]
pub(super) struct Element {
    pub(super) id: SharedString,
    pub(super) label: SharedString,
    /// The parts of the label that stand out, as byte ranges of `label`.
    pub(super) matches: Vec<Range<usize>>,
    /// Shown after the label, in gray.
    pub(super) detail: Option<SharedString>,
    pub(super) icon: Option<Icon>,
    pub(super) expandable: bool,
    /// The plugin wants it expanded until the user collapses it.
    pub(super) starts_expanded: bool,
    /// The file or the directory of a tree node: its status in version control colors it (GIT-1).
    pub(super) path: Option<SharedString>,
    /// Something goes on, such as a script that runs: the core shows it instead of the icon.
    pub(super) busy: bool,
    /// A check box before the label, checked or not (`tree-node.check`).
    pub(super) check: Option<bool>,
}

impl Element {
    /// Whether the node with a path is a directory. A file may have others under it: its icon tells it (U31).
    pub(super) fn is_directory(&self) -> bool {
        is_directory(self.expandable, self.icon.as_ref())
    }
}

pub(super) fn is_directory(expandable: bool, icon: Option<&Icon>) -> bool {
    expandable && !matches!(icon, Some(Icon::File(_)))
}

/// What a plugin answered for one level. Preparing and freeing a big one takes a while, so it is done
/// off the main thread.
#[derive(Debug, Default)]
pub(super) struct Level {
    elements: Vec<Element>,
    index: HashMap<SharedString, usize>,
}

impl FromIterator<Element> for Level {
    /// Ids are unique in a window; an element that repeats one is left out.
    fn from_iter<I: IntoIterator<Item = Element>>(elements: I) -> Self {
        let elements = elements.into_iter();
        let (count, _) = elements.size_hint();
        let mut level = Self {
            elements: Vec::with_capacity(count),
            index: HashMap::with_capacity(count),
        };
        for element in elements {
            if let Entry::Vacant(entry) = level.index.entry(element.id.clone()) {
                entry.insert(level.elements.len());
                level.elements.push(element);
            }
        }
        level
    }
}

/// What a label says: data as it is, a text of the resources of the plugin in the language of the interface
/// (QA-4, `texts.label`).
pub(super) type Texts = dyn Fn(Label) -> String + Send + Sync;

impl Level {
    pub(super) fn of_nodes(nodes: Vec<TreeNode>, texts: &Texts) -> Self {
        let elements = nodes.into_iter().map(|node| {
            let label = single_line(texts(node.label));
            let (label, matches) = shown_part(&label, &node.matches);
            Element {
                id: node.id.into(),
                label,
                matches,
                detail: node.detail.map(single_line),
                icon: node.icon,
                expandable: node.expandable,
                starts_expanded: node.expanded,
                path: node.path.map(SharedString::from),
                busy: node.busy,
                check: node.check,
            }
        });
        elements.collect()
    }

    /// Its elements, in their order.
    pub(super) fn elements(&self) -> &[Element] {
        &self.elements
    }

    /// The same as a node without children (UI-2, docs/decisions/0051).
    pub(super) fn of_items(items: Vec<ListItem>, texts: &Texts) -> Self {
        let elements = items.into_iter().map(|item| {
            let label = single_line(texts(item.label));
            let (label, matches) = shown_part(&label, &item.matches);
            Element {
                id: item.id.into(),
                label,
                matches,
                detail: item.detail.map(single_line),
                icon: item.icon,
                check: item.check,
                ..Element::default()
            }
        });
        elements.collect()
    }
}

/// What is shown of a label and where its matches are in it, as byte ranges. A label of more than
/// [`LABEL_LIMIT`] UTF-16 units is cut around its first match, the cut parts are `…`. Matches that are
/// empty, out of the label or not in order are left out.
pub(super) fn shown_part(label: &str, matches: &[Span]) -> (SharedString, Vec<Range<usize>>) {
    let length = positions::utf16_len(label);
    let mut previous = 0;
    let matches: Vec<Span> = matches
        .iter()
        .filter(|span| {
            let fits = span.start < span.end && span.end <= length && span.start >= previous;
            if fits {
                previous = span.end;
            }
            fits
        })
        .copied()
        .collect();
    let (from, to) = match length > LABEL_LIMIT {
        false => (0, length),
        true => {
            let first = matches.first().map_or(0, |span| span.start);
            let from = first.saturating_sub(BEFORE_MATCH).min(length - LABEL_LIMIT);
            (from, from + LABEL_LIMIT)
        }
    };
    let byte = |unit: u32| positions::offset(label, TextPosition::new(0, unit));
    let (start, end) = (byte(from), byte(to));
    let before = if start > 0 { CUT } else { "" };
    let after = if end < label.len() { CUT } else { "" };
    let shown = format!("{before}{}{after}", &label[start..end]);
    let shift = before.len();
    let ranges = matches.iter().filter_map(|span| {
        let (span_start, span_end) = (span.start.max(from), span.end.min(to));
        (span_start < span_end)
            .then(|| byte(span_start) - start + shift..byte(span_end) - start + shift)
    });
    (shown.into(), ranges.collect())
}

/// A row has one line, a name of a file may have several.
pub(super) fn single_line(label: String) -> SharedString {
    let is_break = |byte: &u8| matches!(byte, b'\n' | b'\r');
    if label.as_bytes().iter().any(is_break) {
        return label.replace(['\n', '\r'], " ").into();
    }
    label.into()
}

/// The nodes the window shows expanded and the ones it keeps collapsed, by their ids.
#[derive(Clone, Debug, Default)]
pub(super) struct Expanded {
    expanded: HashSet<SharedString>,
    collapsed: HashSet<SharedString>,
}

impl Expanded {
    /// Whether the node is shown expanded: the person expanded it, or the plugin asked for it and the person did not
    /// collapse it.
    pub(super) fn is_expanded(&self, id: &SharedString, asked: bool) -> bool {
        self.expanded.contains(id) || (asked && !self.collapsed.contains(id))
    }
}

/// The node a level belongs to; the top level has none.
type Parent = Option<SharedString>;

/// A level to ask a plugin for.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Request {
    pub(super) parent: Parent,
    level: usize,
}

#[derive(Debug)]
struct LevelState {
    parent: Parent,
    load: Load<Level>,
    /// Which elements are expanded, from `Elements::expanded`.
    expanded: BTreeSet<usize>,
}

impl LevelState {
    /// Finds the expanded elements by their ids. Costs as much as the smaller of the two sets.
    fn find_expanded(&mut self, ids: &HashSet<SharedString>) {
        self.expanded = match self.load.ready() {
            None => BTreeSet::new(),
            Some(level) if level.elements.len() <= ids.len() => {
                let elements = level.elements.iter().enumerate();
                let expanded = elements.filter(|(_, element)| ids.contains(&element.id));
                expanded.map(|(index, _)| index).collect()
            }
            Some(level) => {
                let indices = ids.iter().filter_map(|id| level.index.get(id).copied());
                indices.collect()
            }
        };
        if let Some(level) = self.load.ready() {
            self.expanded
                .retain(|&index| level.elements[index].expandable);
        }
    }
}

/// Where an element is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Position {
    level: usize,
    index: usize,
}

#[derive(Clone, Copy, Debug)]
enum Row {
    Element { position: Position, depth: usize },
    Loading { depth: usize },
    Failed { level: usize, depth: usize },
    Empty,
}

/// What to draw in a row.
#[derive(Debug)]
pub(super) enum RowView<'a> {
    Element {
        element: &'a Element,
        depth: usize,
        expanded: bool,
        selected: bool,
    },
    /// The place of a level that is being loaded.
    Loading { depth: usize },
    /// The place of a level that cannot be loaded, and why.
    Failed {
        depth: usize,
        reason: &'a SharedString,
    },
    /// The whole window has no elements.
    Empty,
}

#[derive(Debug)]
pub(super) struct Elements {
    /// By a number that is not reused.
    levels: HashMap<usize, LevelState>,
    by_parent: HashMap<Parent, usize>,
    last_level: usize,
    /// Also the ids of elements that are out of sight or gone: they are expanded again when they are
    /// back.
    expanded: HashSet<SharedString>,
    /// The elements that the plugin wants expanded and the user collapsed: they stay so.
    collapsed: HashSet<SharedString>,
    selected: Option<SharedString>,
    /// The other elements that are selected with it, by their rows (U10): a person chose several.
    others: BTreeMap<usize, SharedString>,
    /// Where a selection with Shift begins: the element that was chosen without it last.
    anchor: Option<SharedString>,
    /// The plugin selected an element that is to be shown, the ones above it expanded, once it comes.
    revealing: bool,
    /// The parents of the elements of levels that were dropped while out of sight: what is above an
    /// element that the plugin selects, which the core does not have now.
    parents: HashMap<SharedString, SharedString>,
    rows: Vec<Row>,
    selected_row: Option<usize>,
    /// The levels to ask for, in the order they are shown.
    wanted: Vec<usize>,
    /// Levels that are not needed any more.
    garbage: Vec<Level>,
    /// Grows whenever the rows are built again: the ids of the rows in their places may have changed, and the list of
    /// the rows in sight keys them again then, and only then (`El::virtual_rows_version`).
    rows_version: u64,
    /// Expand Selected that goes on as the levels below the node come (UI-13).
    unfolding: Option<Unfolding>,
    /// The last Expand Selected left folders collapsed at its limit, and the person has not been told yet.
    unfold_stopped: bool,
    /// How many levels and rows the plugin may fill by the nodes it gives expanded ([`Self::of_a_third_party`]).
    opens_by_itself: Option<(usize, usize)>,
}

/// The levels of a tree of a third-party plugin that open without the person, and the rows (PL-16, AR-4,
/// docs/decisions/0216): a tree each node of which is expanded would be asked for without end. What stays collapsed the
/// person opens.
const LEVELS_BY_THEMSELVES: usize = 500;
const ROWS_BY_THEMSELVES: usize = 50_000;

/// How a tree was left (REL-3, docs/decisions/0140): what is expanded, the elements the plugin wants expanded that
/// the person collapsed, and the selected element, by their ids.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeptTree {
    /// The ones in sight first, in their order, then the ones out of sight: an element above comes before the ones
    /// below it, so a cut list keeps what is near the top.
    pub expanded: Vec<String>,
    pub collapsed: Vec<String>,
    pub selected: Option<String>,
}

impl KeptTree {
    pub fn is_empty(&self) -> bool {
        self.expanded.is_empty() && self.collapsed.is_empty() && self.selected.is_none()
    }
}

/// What Expand Selected expanded so far and how many more elements it may show (UI-13): the folders of a project
/// of 100 thousand files are not all asked for at once.
#[derive(Debug)]
struct Unfolding {
    /// The node and the elements below it that it expanded, with where each is: a level of one of them is unfolded
    /// when it comes. The node itself has no place here: the person asked for it.
    expanded: HashMap<SharedString, Option<Position>>,
    /// The levels it counted already.
    counted: HashSet<usize>,
    /// How many more elements of the levels below the node it may show.
    left: usize,
    /// A level did not fit: folders stay collapsed.
    stopped: bool,
}

impl Elements {
    /// Of a window of a third-party plugin: it does not open its tree without end.
    pub(super) fn of_a_third_party() -> Self {
        Self {
            opens_by_itself: Some((LEVELS_BY_THEMSELVES, ROWS_BY_THEMSELVES)),
            ..Self::new()
        }
    }

    pub(super) fn new() -> Self {
        let mut this = Self {
            levels: HashMap::new(),
            by_parent: HashMap::new(),
            last_level: 0,
            expanded: HashSet::new(),
            collapsed: HashSet::new(),
            selected: None,
            others: BTreeMap::new(),
            anchor: None,
            revealing: false,
            parents: HashMap::new(),
            rows: Vec::new(),
            selected_row: None,
            wanted: Vec::new(),
            garbage: Vec::new(),
            rows_version: 0,
            unfolding: None,
            unfold_stopped: false,
            opens_by_itself: None,
        };
        this.build_rows();
        this
    }

    /// Changes whenever the rows are built again (`El::virtual_rows_version`).
    pub(super) fn rows_version(&self) -> u64 {
        self.rows_version
    }

    pub(super) fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// Which nodes the person expanded or collapsed: what a read of a level says of them (docs/decisions/0107).
    pub(super) fn expansion(&self) -> Expanded {
        Expanded {
            expanded: self.expanded.clone(),
            collapsed: self.collapsed.clone(),
        }
    }

    /// The plugin answered what the top level is; it may be empty.
    #[cfg(any(test, feature = "testing"))]
    pub(super) fn has_content(&self) -> bool {
        match self.row(0) {
            // Below the top level they come after an element.
            None | Some(RowView::Loading { .. } | RowView::Failed { .. }) => false,
            Some(RowView::Element { .. } | RowView::Empty) => true,
        }
    }

    /// Why there is not even the top level.
    pub(super) fn failure(&self) -> Option<&SharedString> {
        match (self.row_count(), self.row(0)?) {
            (1, RowView::Failed { reason, .. }) => Some(reason),
            _ => None,
        }
    }

    pub(super) fn row(&self, row: usize) -> Option<RowView<'_>> {
        Some(match *self.rows.get(row)? {
            Row::Loading { depth } => RowView::Loading { depth },
            Row::Failed { level, depth } => RowView::Failed {
                depth,
                reason: self.levels.get(&level)?.load.content()?.err()?,
            },
            Row::Empty => RowView::Empty,
            Row::Element { position, depth } => {
                let element = self.element(position)?;
                RowView::Element {
                    element,
                    depth,
                    expanded: self.levels[&position.level]
                        .expanded
                        .contains(&position.index),
                    selected: self.is_selected(row),
                }
            }
        })
    }

    pub(super) fn selected_row(&self) -> Option<usize> {
        self.selected_row
    }

    /// The id of the selected element that is shown: what a command with the parameter `element` gets.
    pub(super) fn selected_element(&self) -> Option<&SharedString> {
        let element = self.element_at(self.selected_row?)?;
        Some(&element.id)
    }

    /// Whether the element of the row is selected, alone or with others.
    pub(super) fn is_selected(&self, row: usize) -> bool {
        self.selected_row == Some(row) || self.others.contains_key(&row)
    }

    /// The ids of the selected elements from the top down when there are several, else nothing: what a command with the
    /// parameter `elements` gets (U10).
    pub(super) fn several_selected(&self) -> Vec<String> {
        let Some((row, selected)) = self.selected_row.zip(self.selected.as_ref()) else {
            return Vec::new();
        };
        if self.others.is_empty() {
            return Vec::new();
        }
        let above = self.others.range(..row).map(|(_, id)| id);
        let below = self.others.range(row..).map(|(_, id)| id);
        let all = above.chain([selected]).chain(below);
        all.map(ToString::to_string).collect()
    }

    /// How many elements go where the one of the row goes: the selected ones when it is one of them (U11).
    pub(super) fn count_with(&self, row: usize) -> usize {
        match self.is_selected(row) {
            true => self.others.len() + 1,
            false => 1,
        }
    }

    /// The paths of these elements from the top down, and whether each is a directory (U11).
    pub(super) fn paths_with(&self, row: usize) -> Vec<(String, bool)> {
        let mut rows = vec![row];
        if self.is_selected(row) {
            rows = self.others.keys().copied().collect();
            rows.extend(self.selected_row);
            rows.sort_unstable();
        }
        let paths = rows.into_iter().filter_map(|row| {
            let element = self.element_at(row)?;
            Some((element.path.as_ref()?.to_string(), element.is_directory()))
        });
        paths.collect()
    }

    /// The paths of the selected elements, and whether each is a directory (G4).
    pub(super) fn selected_paths(&self) -> Vec<(String, bool)> {
        let row = self.selected_row;
        row.map(|row| self.paths_with(row)).unwrap_or_default()
    }

    /// What the selected elements that have a path are in the project (UI-23, U10).
    pub(super) fn selected_kinds(&self) -> Vec<crate::key_contexts::ProjectElement> {
        let rows = self.selected_row.into_iter();
        let rows = rows.chain(self.others.keys().copied());
        let kinds = rows.filter_map(|row| {
            let element = self.element_at(row)?;
            let path = element.path.as_deref()?;
            Some(crate::key_contexts::ProjectElement::of(
                path,
                element.is_directory(),
            ))
        });
        kinds.collect()
    }

    /// The path of the selected directory, empty for the root of the project (UI-68).
    pub(super) fn selected_directory(&self) -> Option<String> {
        let element = self.element_at(self.selected_row?)?;
        let path = element.path.as_ref().filter(|_| element.is_directory())?;
        Some(path.to_string())
    }

    /// The row of the root of the project (UI-13): the node with the empty path, if the tree has it.
    pub(super) fn root_row(&self) -> Option<usize> {
        (0..self.row_count()).find(|row| {
            self.element_at(*row)
                .is_some_and(|element| element.path.as_deref() == Some(""))
        })
    }

    /// The levels to ask the plugin for now.
    pub(super) fn take_requests(&mut self) -> Vec<Request> {
        let wanted = std::mem::take(&mut self.wanted);
        let requests = wanted.into_iter().filter_map(|level| {
            let state = self.levels.get_mut(&level)?;
            state.load.ask();
            let parent = state.parent.clone();
            Some(Request { parent, level })
        });
        requests.collect()
    }

    /// Levels that are not needed any more. Freeing a big one takes a while.
    pub(super) fn take_garbage(&mut self) -> Vec<Level> {
        std::mem::take(&mut self.garbage)
    }

    /// The answer to a request. It may come when the level is not needed any more.
    pub(super) fn loaded(&mut self, request: Request, answer: Result<Level, SharedString>) {
        // The plugin says which elements are above the one it selected before that one is there: they are expanded also
        // when the person collapsed them.
        let is_missing = |id: &SharedString| self.locate(id).is_none();
        let is_on_the_way = self.revealing && self.selected.as_ref().is_some_and(is_missing);
        let Some(state) = self.levels.get_mut(&request.level) else {
            self.garbage.extend(answer);
            return;
        };
        let before = state.load.answer(answer);
        if let Some(level) = state.load.ready() {
            for element in &level.elements {
                self.parents.remove(&element.id);
            }
            let wanted = level
                .elements
                .iter()
                .filter(|element| element.starts_expanded && element.expandable);
            // How many more levels may open without the person.
            let left = self.opens_by_itself.map_or(usize::MAX, |(levels, rows)| {
                match self.rows.len() < rows {
                    true => levels.saturating_sub(self.by_parent.len()),
                    false => 0,
                }
            });
            for element in wanted.take(left) {
                if is_on_the_way {
                    self.collapsed.remove(&element.id);
                }
                if !self.collapsed.contains(&element.id) {
                    self.expanded.insert(element.id.clone());
                }
            }
        }
        state.find_expanded(&self.expanded);
        if let Some(before) = before {
            self.remove_levels_below(before);
        }
        self.unfold();
        self.reveal();
        self.build_rows();
    }

    /// Expand Selected (UI-13): the selected node and the nodes below it, as their levels come, as long as no more
    /// than `limit` elements below the node are shown; past that the folders stay collapsed. The plugin is told of the
    /// node it expands, not of the ones below.
    pub(super) fn unfold_selected(&mut self, limit: usize) -> Option<ToolWindowEvent> {
        let row = self.selected_row?;
        let element = self.element_at(row)?;
        if !element.expandable {
            return None;
        }
        let id = element.id.clone();
        self.unfolding = Some(Unfolding {
            expanded: HashMap::from([(id.clone(), None)]),
            counted: HashSet::new(),
            left: limit,
            stopped: false,
        });
        let event = match self.is_expanded(row) {
            true => None,
            false => self.expand(row),
        };
        self.unfold();
        self.build_rows();
        event
    }

    /// Expands the expandable elements of the levels below the node of Expand Selected that have come, while the
    /// limit lets it: a level is counted once, with all of its elements. A level that does not fit in what is left
    /// collapses its element again before it is drawn, and so does every one that comes after it: no more than the
    /// limit is shown below the node, and no more directories than that are read.
    fn unfold(&mut self) {
        let Some(mut unfolding) = self.unfolding.take() else {
            return;
        };
        let mut too_many = Vec::new();
        loop {
            let levels = self.levels.iter().filter(|(level, state)| {
                let below = state
                    .parent
                    .as_ref()
                    .is_some_and(|parent| unfolding.expanded.contains_key(parent));
                below && !unfolding.counted.contains(*level)
            });
            let mut levels: Vec<usize> = levels.map(|(level, _)| *level).collect();
            // In the order they were made, which is the order they were asked for — not the order their answers come
            // in: a level is counted once every level asked before it has come, so the first ones fit the limit.
            levels.sort_unstable();
            let came = |level: &usize| self.levels[level].load.content().is_some();
            let levels: Vec<usize> = levels.into_iter().take_while(came).collect();
            if levels.is_empty() {
                break;
            }
            for level in levels {
                unfolding.counted.insert(level);
                let state = self.levels.get_mut(&level).expect("found above");
                let Some(content) = state.load.ready() else {
                    continue;
                };
                let count = content.elements.len();
                if count > unfolding.left {
                    // Said once for an Expand Selected, when it stops.
                    self.unfold_stopped |= !unfolding.stopped;
                    unfolding.stopped = true;
                    unfolding.left = 0;
                    let parent = state.parent.as_ref();
                    let place = parent.and_then(|parent| unfolding.expanded.get(parent));
                    if let (Some(parent), Some(Some(place))) = (parent, place) {
                        too_many.push((parent.clone(), *place));
                    }
                    continue;
                }
                unfolding.left -= count;
                let expandable = content.elements.iter().enumerate();
                let expandable = expandable.filter(|(_, element)| element.expandable);
                let expandable: Vec<_> = expandable
                    .map(|(index, element)| (index, element.id.clone()))
                    .collect();
                for (index, id) in expandable {
                    state.expanded.insert(index);
                    self.expanded.insert(id.clone());
                    self.collapsed.remove(&id);
                    unfolding
                        .expanded
                        .insert(id, Some(Position { level, index }));
                }
            }
        }
        for (id, place) in too_many {
            self.expanded.remove(&id);
            self.collapsed.insert(id);
            if let Some(level) = self.levels.get_mut(&place.level) {
                level.expanded.remove(&place.index);
            }
        }
        // Until the levels of what it expanded have come, also past the limit: the last of them ends it.
        let waiting = unfolding.expanded.keys().any(|id| {
            let level = self.by_parent.get(&Some(id.clone()));
            let state = level.and_then(|level| self.levels.get(level));
            state.is_none_or(|state| state.load.content().is_none())
        });
        if waiting {
            self.unfolding = Some(unfolding);
        }
    }

    /// Whether the last Expand Selected stopped at its limit since this was asked last: the person is told once.
    pub(super) fn take_unfold_stopped(&mut self) -> bool {
        std::mem::take(&mut self.unfold_stopped)
    }

    /// How the tree is now, to be put back in the next run (REL-3): no more than `limit` expanded elements and
    /// collapsed ones each.
    pub(super) fn kept(&self, limit: usize) -> KeptTree {
        let in_sight = self.rows.iter().filter_map(|row| match row {
            Row::Element { position, .. } => self.element(*position),
            _ => None,
        });
        let in_sight: Vec<SharedString> = in_sight
            .filter(|element| self.expanded.contains(&element.id))
            .map(|element| element.id.clone())
            .collect();
        let mut out_of_sight: Vec<&SharedString> = self
            .expanded
            .iter()
            .filter(|id| !in_sight.contains(id))
            .collect();
        out_of_sight.sort();
        let expanded = in_sight.iter().chain(out_of_sight).take(limit);
        let mut collapsed: Vec<&SharedString> = self.collapsed.iter().collect();
        collapsed.sort();
        KeptTree {
            expanded: expanded.map(ToString::to_string).collect(),
            collapsed: collapsed
                .into_iter()
                .take(limit)
                .map(ToString::to_string)
                .collect(),
            selected: self.selected.as_ref().map(ToString::to_string),
        }
    }

    /// Puts back how the tree was left (REL-3): the elements are expanded and selected as their levels come; an id
    /// that is not there any more is never found, and nothing is said. A selection made since stays.
    pub(super) fn restore(&mut self, kept: &KeptTree) {
        for id in &kept.collapsed {
            let id = SharedString::new(id.as_str());
            self.expanded.remove(&id);
            self.collapsed.insert(id);
        }
        let expanded = kept
            .expanded
            .iter()
            .map(|id| SharedString::new(id.as_str()));
        let expanded: Vec<_> = expanded.filter(|id| !self.collapsed.contains(id)).collect();
        self.expanded.extend(expanded);
        if self.selected.is_none() {
            self.selected = kept.selected.as_deref().map(SharedString::new);
        }
        for state in self.levels.values_mut() {
            state.find_expanded(&self.expanded);
        }
        self.build_rows();
    }

    /// The nodes that the plugin wants expanded are expanded again, whatever the person collapsed (NV-84).
    pub(super) fn expand_all(&mut self) -> Option<ToolWindowEvent> {
        self.collapsed.clear();
        for state in self.levels.values_mut() {
            let Some(content) = state.load.ready() else {
                continue;
            };
            let elements = content.elements.iter().enumerate();
            let wanted = elements.filter(|(_, element)| element.starts_expanded);
            state.expanded.extend(wanted.map(|(index, _)| index));
        }
        self.build_rows();
        None
    }

    /// Collapse All (UI-13): every node is collapsed, also the ones the plugin wants expanded, and the selection goes
    /// to the node above it that stays in sight.
    pub(super) fn collapse_all(&mut self) -> Option<ToolWindowEvent> {
        self.unfolding = None;
        self.revealing = false;
        let selected = self.selected_row.and_then(|row| self.position(row));
        let mut collapsed = Vec::new();
        for state in self.levels.values_mut() {
            if let Some(content) = state.load.ready() {
                let wanted = content
                    .elements
                    .iter()
                    .filter(|element| element.starts_expanded);
                collapsed.extend(wanted.map(|element| element.id.clone()));
            }
            state.expanded.clear();
        }
        self.collapsed.extend(collapsed);
        self.expanded.clear();
        let was_visible = selected.is_some();
        self.build_rows();
        if was_visible && self.selected_row.is_none() {
            // The top element whose subtree had the selection.
            let top = self.selected.clone().and_then(|id| self.top_above(&id));
            if let Some(row) = top.and_then(|id| self.row_of(&id)) {
                return self.select(row);
            }
        }
        None
    }

    /// The element of the top level above an element, or the element itself.
    fn top_above(&self, id: &str) -> Option<SharedString> {
        let mut id = SharedString::new(id);
        for _ in 0..=self.levels.len() + self.parents.len() {
            let parent = match self.locate(&id) {
                Some(at) => self.levels[&at.level].parent.clone(),
                None => self.parents.get(&id).cloned(),
            };
            match parent {
                Some(parent) => id = parent,
                None => return Some(id),
            }
        }
        None
    }

    /// All of the content changed.
    pub(super) fn refresh(&mut self) {
        for state in self.levels.values_mut() {
            state.load.refresh();
        }
        self.build_rows();
    }

    /// The children of these nodes changed.
    pub(super) fn refresh_nodes(&mut self, ids: &BTreeSet<String>) {
        for id in ids {
            let level = self.by_parent.get(&Some(SharedString::new(id)));
            if let Some(state) = level.and_then(|level| self.levels.get_mut(level)) {
                state.load.refresh();
            }
        }
        self.build_rows();
    }

    /// Asks again for what could not be loaded.
    pub(super) fn retry(&mut self) {
        for state in self.levels.values_mut() {
            state.load.retry();
        }
        self.build_rows();
    }

    pub(super) fn row_of(&self, id: &str) -> Option<usize> {
        let target = self.locate(id)?;
        self.rows
            .iter()
            .position(|row| matches!(row, Row::Element { position, .. } if *position == target))
    }

    pub(super) fn select(&mut self, row: usize) -> Option<ToolWindowEvent> {
        let id = self.element_at(row)?.id.clone();
        self.others.clear();
        self.anchor = Some(id.clone());
        self.go_to(row, id)
    }

    /// The element of the row is the one that the commands of one element are about.
    fn go_to(&mut self, row: usize, id: SharedString) -> Option<ToolWindowEvent> {
        self.revealing = false;
        self.selected_row = Some(row);
        if self.selected.as_ref() == Some(&id) {
            return None;
        }
        self.selected = Some(id.clone());
        Some(ToolWindowEvent::Selected(id.into()))
    }

    /// The menu opens on a row: the ones that are selected with it stay so, a row that is not selected is selected alone.
    pub(super) fn select_for_menu(&mut self, row: usize) -> Option<ToolWindowEvent> {
        if self.others.remove(&row).is_none() {
            return match self.is_selected(row) {
                true => None,
                false => self.select(row),
            };
        }
        let id = self.element_at(row)?.id.clone();
        self.keep_with_others();
        self.go_to(row, id)
    }

    /// The element that is selected goes to the others: another one takes its place.
    fn keep_with_others(&mut self) {
        if let Some((row, id)) = self.selected_row.zip(self.selected.clone()) {
            self.others.insert(row, id);
        }
    }

    /// A press with ⌘ (U10): the element joins the selected ones or leaves them. The only one stays selected.
    pub(super) fn select_also(&mut self, row: usize) -> Option<ToolWindowEvent> {
        let id = self.element_at(row)?.id.clone();
        if self.others.remove(&row).is_some() {
            return None;
        }
        if self.selected_row != Some(row) {
            self.keep_with_others();
            self.anchor = Some(id.clone());
            return self.go_to(row, id);
        }
        // The nearest of the others takes its place, the one below first.
        let below = self.others.range(row..).next();
        let next = below.or_else(|| self.others.range(..row).next_back());
        let next = *next?.0;
        let id = self.others.remove(&next)?;
        self.anchor = Some(id.clone());
        self.go_to(next, id)
    }

    /// A press with ⇧ (U10): everything from the row that was chosen without it to this one.
    pub(super) fn select_up_to(&mut self, row: usize) -> Option<ToolWindowEvent> {
        let id = self.element_at(row)?.id.clone();
        let anchor = self.anchor.clone().or_else(|| self.selected.clone());
        let from = anchor.and_then(|id| self.row_of(&id)).unwrap_or(row);
        if from == row {
            return self.select(row);
        }
        let rows = (from.min(row)..=from.max(row)).filter(|other| *other != row);
        let others = rows.filter_map(|row| Some((row, self.element_at(row)?.id.clone())));
        self.others = others.collect();
        self.go_to(row, id)
    }

    /// ⇧↑ and ⇧↓ (U10): the selection grows or shrinks by a row; without one selects the first element.
    pub(super) fn select_up_to_next(&mut self, is_down: bool) -> Option<ToolWindowEvent> {
        let Some(now) = self.selected_row else {
            return self.select_first();
        };
        let next = match is_down {
            true => (now + 1..self.rows.len()).find(|&row| self.is_element(row)),
            false => (0..now).rev().find(|&row| self.is_element(row)),
        };
        self.select_up_to(next?)
    }

    /// The rows were built again: the others are where their elements are now, and the ones that are not shown are not
    /// selected any more. When the element that a command of one gets is among those, the first of the others takes its
    /// place; the plugin is not told, since nobody chose it.
    fn find_the_others(&mut self) {
        if self.others.is_empty() {
            return;
        }
        let others: HashSet<SharedString> =
            std::mem::take(&mut self.others).into_values().collect();
        let rows = (0..self.rows.len()).filter(|row| self.selected_row != Some(*row));
        let found = rows.filter_map(|row| {
            let id = &self.element_at(row)?.id;
            others.contains(id).then(|| (row, id.clone()))
        });
        self.others = found.collect();
        if self.selected_row.is_none()
            && let Some((row, id)) = self.others.pop_first()
        {
            self.selected_row = Some(row);
            self.anchor = Some(id.clone());
            self.selected = Some(id);
        }
    }

    /// The plugin selects an element by its id: the elements above it are expanded, now or when it comes.
    pub(super) fn select_id(&mut self, id: &str) {
        self.others.clear();
        self.anchor = None;
        self.selected = Some(SharedString::new(id));
        self.revealing = true;
        self.reveal();
        self.build_rows();
    }

    /// Expands the elements above the one the plugin selected. The ones the core does not have are expanded
    /// when they come, and their children asked for, until the element is there in what the plugin said
    /// last.
    fn reveal(&mut self) {
        let Some(mut id) = self.selected.clone().filter(|_| self.revealing) else {
            return;
        };
        if let Some(at) = self.locate(&id) {
            self.revealing = !self.levels[&at.level].load.is_fresh();
        }
        // A plugin that repeats an id in its own subtree does not make this endless.
        for _ in 0..=self.levels.len() + self.parents.len() {
            let parent = match self.locate(&id) {
                Some(at) => self.levels[&at.level].parent.clone(),
                None => self.parents.get(&id).cloned(),
            };
            let Some(parent) = parent else {
                return;
            };
            self.collapsed.remove(&parent);
            self.expanded.insert(parent.clone());
            if let Some(above) = self.locate(&parent)
                && let Some(level) = self.levels.get_mut(&above.level)
            {
                level.expanded.insert(above.index);
            }
            id = parent;
        }
    }

    /// The selected element is there and it is what the plugin said last.
    pub(super) fn is_selection_fresh(&self) -> bool {
        let at = self.selected.as_ref().and_then(|id| self.locate(id));
        at.is_some_and(|at| self.levels[&at.level].load.is_fresh())
    }

    /// Moves the selection down; without one selects the first element.
    pub(super) fn select_next(&mut self) -> Option<ToolWindowEvent> {
        let start = self.selected_row.map_or(0, |row| row + 1);
        let row = (start..self.rows.len()).find(|&row| self.is_element(row))?;
        self.select(row)
    }

    /// Moves the selection up; without one selects the first element.
    pub(super) fn select_previous(&mut self) -> Option<ToolWindowEvent> {
        let Some(selected) = self.selected_row else {
            return self.select_next();
        };
        let row = (0..selected).rev().find(|&row| self.is_element(row))?;
        self.select(row)
    }

    /// Moves the selection by some rows, as far as there are elements; without one selects the first
    /// element. A row that is not an element, such as one that is loading, is passed by.
    pub(super) fn select_by(&mut self, rows: isize) -> Option<ToolWindowEvent> {
        let Some(selected) = self.selected_row else {
            return self.select_first();
        };
        let last = self.rows.len().checked_sub(1)?;
        let target = selected.saturating_add_signed(rows).min(last);
        let found = match rows >= 0 {
            true => (selected..=target).rev().find(|&row| self.is_element(row)),
            false => (target..=selected).find(|&row| self.is_element(row)),
        };
        self.select(found?)
    }

    pub(super) fn select_first(&mut self) -> Option<ToolWindowEvent> {
        let row = (0..self.rows.len()).find(|&row| self.is_element(row))?;
        self.select(row)
    }

    pub(super) fn select_last(&mut self) -> Option<ToolWindowEvent> {
        let row = (0..self.rows.len())
            .rev()
            .find(|&row| self.is_element(row))?;
        self.select(row)
    }

    /// Expands the selected element; if it is expanded, selects its first child.
    pub(super) fn expand_selected(&mut self) -> Option<ToolWindowEvent> {
        let row = self.selected_row?;
        if !self.element_at(row)?.expandable {
            return None;
        }
        if !self.is_expanded(row) {
            return self.expand(row);
        }
        let child = row + 1;
        (self.depth(child)? > self.depth(row)?)
            .then(|| self.select(child))
            .flatten()
    }

    /// Collapses the selected element; if it is not expanded, selects its parent.
    pub(super) fn collapse_selected(&mut self) -> Option<ToolWindowEvent> {
        let row = self.selected_row?;
        if self.is_expanded(row) {
            return self.collapse(row);
        }
        let depth = self.depth(row)?;
        let parent = (0..row)
            .rev()
            .find(|&row| self.depth(row).is_some_and(|above| above < depth))?;
        self.select(parent)
    }

    /// Expands or collapses an element.
    pub(super) fn toggle(&mut self, row: usize) -> Option<ToolWindowEvent> {
        if self.is_expanded(row) {
            self.collapse(row)
        } else {
            self.expand(row)
        }
    }

    pub(super) fn expand(&mut self, row: usize) -> Option<ToolWindowEvent> {
        let position = self.position(row)?;
        let element = self.element(position)?;
        if !element.expandable {
            return None;
        }
        let id = element.id.clone();
        self.expanded.insert(id.clone());
        self.collapsed.remove(&id);
        let level = self.levels.get_mut(&position.level)?;
        level.expanded.insert(position.index);
        if let Some(children) = self.by_parent.get(&Some(id.clone()))
            && let Some(children) = self.levels.get_mut(children)
        {
            children.load.retry();
        }
        self.build_rows();
        Some(ToolWindowEvent::Expanded(id.into()))
    }

    /// The selection does not stay out of sight: it moves to the element that was collapsed.
    fn collapse(&mut self, row: usize) -> Option<ToolWindowEvent> {
        let position = self.position(row)?;
        let id = self.element(position)?.id.clone();
        self.revealing = false;
        self.expanded.remove(&id);
        self.collapsed.insert(id.clone());
        let level = self.levels.get_mut(&position.level)?;
        level.expanded.remove(&position.index);
        let was_visible = self.selected_row.is_some();
        self.build_rows();
        if was_visible && self.selected_row.is_none() {
            return self.select(row);
        }
        None
    }

    fn element(&self, position: Position) -> Option<&Element> {
        let level = self.levels.get(&position.level)?.load.ready()?;
        level.elements.get(position.index)
    }

    /// The user checked or cleared the check box of an element: it shows at once, and the plugin is told.
    pub(super) fn toggle_check(&mut self, row: usize) -> Option<ToolWindowEvent> {
        let position = self.position(row)?;
        let level = self.levels.get_mut(&position.level)?.load.ready_mut()?;
        let element = level.elements.get_mut(position.index)?;
        let checked = !element.check?;
        element.check = Some(checked);
        Some(ToolWindowEvent::Checked(CheckChange {
            element: element.id.to_string(),
            cell: None,
            checked,
        }))
    }

    /// Space: the check box of the selected element.
    pub(super) fn toggle_selected_check(&mut self) -> Option<ToolWindowEvent> {
        self.toggle_check(self.selected_row?)
    }

    fn position(&self, row: usize) -> Option<Position> {
        match self.rows.get(row)? {
            Row::Element { position, .. } => Some(*position),
            Row::Loading { .. } | Row::Failed { .. } | Row::Empty => None,
        }
    }

    pub(super) fn element_at(&self, row: usize) -> Option<&Element> {
        self.element(self.position(row)?)
    }

    fn is_element(&self, row: usize) -> bool {
        self.position(row).is_some()
    }

    fn is_expanded(&self, row: usize) -> bool {
        self.position(row).is_some_and(|position| {
            let level = self.levels.get(&position.level);
            level.is_some_and(|level| level.expanded.contains(&position.index))
        })
    }

    fn depth(&self, row: usize) -> Option<usize> {
        match self.rows.get(row)? {
            Row::Element { depth, .. } => Some(*depth),
            Row::Loading { .. } | Row::Failed { .. } | Row::Empty => None,
        }
    }

    fn locate(&self, id: &str) -> Option<Position> {
        self.levels.iter().find_map(|(&level, state)| {
            let index = *state.load.ready()?.index.get(id)?;
            Some(Position { level, index })
        })
    }

    fn level_of(&mut self, parent: Parent) -> usize {
        if let Some(&level) = self.by_parent.get(&parent) {
            return level;
        }
        self.last_level += 1;
        let state = LevelState {
            parent: parent.clone(),
            load: Load::default(),
            expanded: BTreeSet::new(),
        };
        self.levels.insert(self.last_level, state);
        self.by_parent.insert(parent, self.last_level);
        self.last_level
    }

    /// Removes the levels of the elements that were in `before` and are nowhere now.
    fn remove_levels_below(&mut self, before: Level) {
        let mut gone = vec![before];
        while let Some(before) = gone.pop() {
            let parents = self.by_parent.keys().flatten();
            let orphans: Vec<_> = parents
                .filter(|id| before.index.contains_key(*id) && self.locate(id).is_none())
                .cloned()
                .collect();
            for id in orphans {
                let level = self.by_parent.remove(&Some(id));
                let state = level.and_then(|level| self.levels.remove(&level));
                gone.extend(state.and_then(|mut state| state.load.take()));
            }
            self.garbage.push(before);
        }
    }

    /// The rows, the levels to ask for and the row of the selection, from everything else.
    fn build_rows(&mut self) {
        self.rows_version = self.rows_version.wrapping_add(1);
        struct Visit {
            level: usize,
            depth: usize,
            next: usize,
            /// All levels above are what the plugin said last.
            is_fresh: bool,
        }

        let mut rows = std::mem::take(&mut self.rows);
        rows.clear();
        self.wanted.clear();
        self.selected_row = None;
        let selected = self.selected.clone();
        let selected = selected.and_then(|id| self.locate(&id));

        let mut shown = HashSet::new();
        let mut stack = Vec::new();
        let top = self.level_of(None);
        let mut enter = Some(Visit {
            level: top,
            depth: 0,
            next: 0,
            is_fresh: true,
        });
        loop {
            if let Some(visit) = enter.take() {
                let Visit { level, depth, .. } = visit;
                shown.insert(level);
                let load = &self.levels[&level].load;
                if load.is_missing() || (visit.is_fresh && load.is_outdated()) {
                    self.wanted.push(level);
                }
                match load.content() {
                    None => rows.push(Row::Loading { depth }),
                    Some(Err(_)) => rows.push(Row::Failed { level, depth }),
                    Some(Ok(content)) if content.elements.is_empty() => {
                        if depth == 0 {
                            rows.push(Row::Empty);
                        }
                    }
                    Some(Ok(_)) => stack.push(Visit {
                        is_fresh: visit.is_fresh && load.is_fresh(),
                        ..visit
                    }),
                }
            }
            let Some(visit) = stack.last_mut() else {
                break;
            };
            let (level, depth) = (visit.level, visit.depth);
            let state = &self.levels[&level];
            let Some(content) = state.load.ready() else {
                stack.pop();
                continue;
            };
            // The elements up to the next expanded one, then its children.
            let expanded = state.expanded.range(visit.next..).next().copied();
            let end = expanded.map_or(content.elements.len(), |index| index + 1);
            let range = visit.next..end;
            if let Some(selected) = selected
                && selected.level == level
                && range.contains(&selected.index)
            {
                self.selected_row = Some(rows.len() + selected.index - range.start);
            }
            rows.extend(range.map(|index| Row::Element {
                position: Position { level, index },
                depth,
            }));
            visit.next = end;
            let is_fresh = visit.is_fresh;
            let Some(expanded) = expanded else {
                stack.pop();
                continue;
            };
            let parent = Some(content.elements[expanded].id.clone());
            let children = self.level_of(parent);
            // A plugin that repeats an id in its own subtree does not make the rows endless.
            if !shown.contains(&children) {
                enter = Some(Visit {
                    level: children,
                    depth: depth + 1,
                    next: 0,
                    is_fresh,
                });
            }
        }
        self.rows = rows;
        self.find_the_others();

        // What is out of sight and out of date is asked for when it is expanded again.
        self.by_parent.retain(|_, level| {
            let Entry::Occupied(mut state) = self.levels.entry(*level) else {
                return false;
            };
            let keep = shown.contains(level) || !state.get().load.is_stale();
            if !keep {
                if let (Some(parent), Some(content)) =
                    (&state.get().parent, state.get().load.ready())
                {
                    let children = content.elements.iter();
                    let remembered = children.map(|child| (child.id.clone(), parent.clone()));
                    self.parents.extend(remembered);
                }
                self.garbage.extend(state.get_mut().load.take());
                state.remove();
            }
            keep
        });
    }
}

#[cfg(test)]
mod tests;

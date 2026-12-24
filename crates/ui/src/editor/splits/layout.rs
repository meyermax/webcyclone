//! The splits of the editors as plain data (UI-3, E26, docs/decisions/0177): a tree whose leaves are groups of tabs and
//! whose inner nodes divide their room in two, as in WebStorm. A tab is a number — of a document, of its twin
//! ([`super::twin`]) or of a native view — and is in one group only.
//!
//! No group is empty but the only one there is, and the current group — the one the person works in — is always there.
//!
//! The order of a group is a [`Strip`] of its own (docs/decisions/0176): where a new tab goes and which one comes to the
//! front after another closed.

use crate::editor::tabs::strip::{Next, Opening, Rules, Strip};

/// The number of a group, unique in the window while it runs. The first group of a window is [`FIRST`].
pub type GroupId = u32;

pub const FIRST: GroupId = 0;

/// How a division lays its two halves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// Side by side.
    Row,
    /// One above the other.
    Column,
}

impl Axis {
    fn turned(self) -> Self {
        match self {
            Self::Row => Self::Column,
            Self::Column => Self::Row,
        }
    }
}

/// On which side of a group a new one comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Up,
    Down,
}

impl Side {
    fn axis(self) -> Axis {
        match self {
            Self::Left | Self::Right => Axis::Row,
            Self::Up | Self::Down => Axis::Column,
        }
    }

    /// Whether the new group is the first half.
    fn is_before(self) -> bool {
        matches!(self, Self::Left | Self::Up)
    }
}

/// A group of tabs, one of them in front.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub id: GroupId,
    /// The tabs in the order of the bar. Only the methods of the group touch it.
    strip: Strip,
    front: Option<u64>,
}

impl Group {
    fn empty(id: GroupId) -> Self {
        Self {
            id,
            strip: Strip::default(),
            front: None,
        }
    }

    /// In the order of the bar.
    pub fn tabs(&self) -> &[u64] {
        self.strip.order()
    }

    /// The order with what the bar knows of its tabs.
    pub fn strip(&self) -> &Strip {
        &self.strip
    }

    pub fn front(&self) -> Option<u64> {
        self.front
    }

    pub fn has(&self, tab: u64) -> bool {
        self.strip.has(tab)
    }

    fn is_empty(&self) -> bool {
        self.tabs().is_empty()
    }

    /// The tab goes; when it was in front, the one that the person chose comes there (ED-10).
    fn take(&mut self, tab: u64, next: Next) {
        let after = self.strip.after(tab, next);
        self.strip.close(tab);
        if self.front == Some(tab) {
            self.front = after;
            if let Some(after) = after {
                self.strip.use_tab(after);
            }
        }
    }

    /// The tab comes to the end, not in front.
    fn add(&mut self, tab: u64) {
        if !self.has(tab) {
            self.strip.open(tab, Opening::default());
        }
    }

    /// The tab is in the group and in front of it; a new one comes beside the one that was, or to the end (ED-12).
    fn put(&mut self, tab: u64, rules: Rules) {
        if !self.has(tab) {
            let beside = self.front.filter(|_| !rules.at_the_end);
            let how = Opening {
                beside,
                preview: false,
            };
            self.strip.open(tab, how);
        }
        self.strip.use_tab(tab);
        self.front = Some(tab);
    }

    /// The tabs of a group that goes come after the ones that are here; the tab in front stays.
    fn join(&mut self, other: &Self) {
        self.strip.join(&other.strip);
    }
}

/// A node of the tree.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Group(Group),
    Division(Box<Division>),
}

impl<T> Kept<T> {
    /// Does something with each tab.
    pub fn each(&mut self, does: &mut dyn FnMut(&mut T)) {
        match self {
            Self::Group { tabs, .. } => tabs.iter_mut().for_each(does),
            Self::Division { first, second, .. } => {
                first.each(does);
                second.each(does);
            }
        }
    }
}

/// A room divided in two.
#[derive(Clone, Debug, PartialEq)]
pub struct Division {
    /// Unique in the window while it runs, from the count of the groups: its edge is dragged by it.
    pub id: GroupId,
    pub axis: Axis,
    /// How much of the room the first half has, from [`LEAST`] to `1 - LEAST`.
    pub share: f32,
    pub first: Node,
    pub second: Node,
}

/// The least share of a room a half has.
pub const LEAST: f32 = 0.1;

/// How much of the room of a division a group gets when it is stretched once (ED-21).
const STEP: f32 = 0.05;

impl Division {
    /// The share with which the parts that lie the way of the division are even.
    fn even_share(&self) -> f32 {
        let first = self.first.parts(self.axis);
        let all = first + self.second.parts(self.axis);
        (first as f32 / all as f32).clamp(LEAST, 1. - LEAST)
    }

    /// Makes the parts even, the ones of the divisions in it that lie the same way too.
    fn make_even(&mut self) {
        self.share = self.even_share();
        let axis = self.axis;
        for half in [&mut self.first, &mut self.second] {
            if let Node::Division(division) = half
                && division.axis == axis
            {
                division.make_even();
            }
        }
    }
}

impl Node {
    fn group(&self, id: GroupId) -> Option<&Group> {
        match self {
            Self::Group(group) => (group.id == id).then_some(group),
            Self::Division(division) => {
                let first = division.first.group(id);
                first.or_else(|| division.second.group(id))
            }
        }
    }

    fn group_mut(&mut self, id: GroupId) -> Option<&mut Group> {
        match self {
            Self::Group(group) => (group.id == id).then_some(group),
            Self::Division(division) => match division.first.group(id) {
                Some(_) => division.first.group_mut(id),
                None => division.second.group_mut(id),
            },
        }
    }

    fn collect<'a>(&'a self, groups: &mut Vec<&'a Group>) {
        match self {
            Self::Group(group) => groups.push(group),
            Self::Division(division) => {
                division.first.collect(groups);
                division.second.collect(groups);
            }
        }
    }

    fn groups(&self) -> Vec<&Group> {
        let mut groups = Vec::new();
        self.collect(&mut groups);
        groups
    }

    /// How many parts lie along an axis: a division in a division that lies the same way adds its own.
    fn parts(&self, axis: Axis) -> usize {
        match self {
            Self::Division(division) if division.axis == axis => {
                division.first.parts(axis) + division.second.parts(axis)
            }
            _ => 1,
        }
    }

    /// Does something with each division that a group is in, the outer ones first, and whether it is in the first half.
    fn each_around(&mut self, id: GroupId, does: &mut dyn FnMut(&mut Division, bool)) {
        let mut node = self;
        while let Self::Division(division) = node {
            let is_in_first = division.first.group(id).is_some();
            does(division, is_in_first);
            node = match is_in_first {
                true => &mut division.first,
                false => &mut division.second,
            };
        }
    }

    fn each_division(&mut self, does: &mut dyn FnMut(&mut Division)) {
        if let Self::Division(division) = self {
            does(division);
            division.first.each_division(does);
            division.second.each_division(does);
        }
    }

    fn is_group(&self, id: GroupId) -> bool {
        matches!(self, Self::Group(group) if group.id == id)
    }

    fn division_mut(&mut self, id: GroupId) -> Option<&mut Division> {
        let Self::Division(division) = self else {
            return None;
        };
        if division.id == id {
            return Some(division);
        }
        let Division { first, second, .. } = &mut **division;
        first.division_mut(id).or_else(|| second.division_mut(id))
    }

    /// The division that has the group as one of its halves.
    fn parent_of(&self, id: GroupId) -> Option<&Division> {
        let Self::Division(division) = self else {
            return None;
        };
        if division.first.is_group(id) || division.second.is_group(id) {
            return Some(division);
        }
        let first = division.first.parent_of(id);
        first.or_else(|| division.second.parent_of(id))
    }

    /// The tree with what `change` makes of each node, the halves of a division before the division.
    fn map(self, change: &mut dyn FnMut(Self) -> Self) -> Self {
        let node = match self {
            Self::Group(_) => self,
            Self::Division(mut division) => {
                division.first = division.first.map(change);
                division.second = division.second.map(change);
                Self::Division(division)
            }
        };
        change(node)
    }

    /// The tree without its empty groups: the other half takes the room. `None` when nothing is left.
    fn without_empty(self) -> Option<Self> {
        match self {
            Self::Group(group) => (!group.is_empty()).then_some(Self::Group(group)),
            Self::Division(division) => {
                let Division {
                    id,
                    axis,
                    share,
                    first,
                    second,
                } = *division;
                match (first.without_empty(), second.without_empty()) {
                    (Some(first), Some(second)) => Some(Self::Division(Box::new(Division {
                        id,
                        axis,
                        share,
                        first,
                        second,
                    }))),
                    (one, other) => one.or(other),
                }
            }
        }
    }
}

/// The splits as they are kept between the runs (REL-3): the tabs are what `T` says of them, since their numbers are only
/// of one run.
#[derive(Clone, Debug, PartialEq)]
pub enum Kept<T> {
    Group {
        tabs: Vec<T>,
        /// The place of the tab in front among them.
        front: usize,
        is_current: bool,
    },
    Division {
        axis: Axis,
        share: f32,
        first: Box<Self>,
        second: Box<Self>,
    },
}

/// The splits of the editors of a window.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    root: Node,
    current: GroupId,
    /// The number of the next group or division.
    next: GroupId,
    /// What the person chose for every bar.
    pub rules: Rules,
    /// The parts of divisions in divisions are even after one is made or goes (ED-22).
    pub is_even: bool,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            root: Node::Group(Group::empty(FIRST)),
            current: FIRST,
            next: FIRST + 1,
            rules: Rules::default(),
            is_even: false,
        }
    }
}

impl Layout {
    pub fn root(&self) -> &Node {
        &self.root
    }

    /// The groups in the order of the tree: from the left to the right, from the top to the bottom.
    pub fn groups(&self) -> Vec<&Group> {
        self.root.groups()
    }

    pub fn group(&self, id: GroupId) -> Option<&Group> {
        self.root.group(id)
    }

    /// The group the person works in: files open in it, the commands are about it.
    pub fn current(&self) -> &Group {
        let current = self.root.group(self.current);
        current.expect("the current group is in the tree")
    }

    fn current_mut(&mut self) -> &mut Group {
        let current = self.root.group_mut(self.current);
        current.expect("the current group is in the tree")
    }

    pub fn is_split(&self) -> bool {
        matches!(self.root, Node::Division(_))
    }

    /// The group that has the tab.
    pub fn group_of(&self, tab: u64) -> Option<GroupId> {
        let mut groups = self.groups().into_iter();
        groups.find(|group| group.has(tab)).map(|group| group.id)
    }

    /// The person works in this group from now on; whether it is there.
    pub fn enter(&mut self, id: GroupId) -> bool {
        let is_there = self.group(id).is_some();
        if is_there {
            self.current = id;
        }
        is_there
    }

    /// A new tab at the end of the current group, not in front of it yet.
    pub fn add(&mut self, tab: u64) {
        if self.group_of(tab).is_none() {
            self.current_mut().add(tab);
        }
    }

    /// The tab is in front of its group, where the person works from now on; one that no group has comes into the current
    /// one, where the person wants the new ones.
    pub fn show(&mut self, tab: u64) {
        if let Some(group) = self.group_of(tab) {
            self.current = group;
        }
        let rules = self.rules;
        self.current_mut().put(tab, rules);
    }

    /// The tab, which was added a moment ago, goes where the person wants the new ones and to the front.
    pub fn show_new(&mut self, tab: u64) {
        let next = self.rules.next;
        self.current_mut().take(tab, next);
        self.show(tab);
    }

    /// The tab, which was added a moment ago, is the preview of the current group and in front: beside the one that was, or
    /// in the place of the preview before it, which is returned for the caller to close.
    pub fn show_preview(&mut self, tab: u64) -> Option<u64> {
        let rules = self.rules;
        let group = self.current_mut();
        group.take(tab, rules.next);
        let how = Opening {
            beside: group.front.filter(|_| !rules.at_the_end),
            preview: true,
        };
        let replaced = group.strip.open(tab, how);
        group.put(tab, rules);
        replaced
    }

    /// The tab is not a preview any more. Whether it was.
    pub fn keep_tab(&mut self, tab: u64) -> bool {
        let group = self.group_of(tab).and_then(|id| self.root.group_mut(id));
        group.is_some_and(|group| group.strip.keep(tab))
    }

    /// Pins the tab in its group, or takes its pin out.
    pub fn pin(&mut self, tab: u64, is_pinned: bool) {
        let group = self.group_of(tab).and_then(|id| self.root.group_mut(id));
        if let Some(group) = group {
            group.strip.pin(tab, is_pinned);
        }
    }

    /// The tabs of every group in the order of their names ([`Strip::sort`]). Whether an order changed.
    pub fn sort(&mut self, name: impl Fn(u64) -> String) -> bool {
        let ids: Vec<GroupId> = self.groups().iter().map(|group| group.id).collect();
        let mut changed = false;
        for id in ids {
            if let Some(group) = self.root.group_mut(id) {
                changed |= group.strip.sort(&name);
            }
        }
        changed
    }

    /// A new group with the tab on a side of the current one, where the person works from now on. The tab is a new one, a
    /// twin of a tab of the current group, or one of its tabs, which leaves it; without other tabs there nothing
    /// happens, since the group it would leave goes and the new one takes its place. Whether there is a new group.
    pub fn split(&mut self, tab: u64, side: Side) -> bool {
        match self.group_of(tab) {
            None if self.current().is_empty() => return false,
            None => {}
            Some(group) if group == self.current && self.current().tabs().len() > 1 => {
                let next = self.rules.next;
                self.current_mut().take(tab, next);
            }
            Some(_) => return false,
        }
        let (current, id, division) = (self.current, self.next, self.next + 1);
        let rules = self.rules;
        self.next += 2;
        self.edit(|root| {
            root.map(&mut |node| {
                if !node.is_group(current) {
                    return node;
                }
                let mut new = Group::empty(id);
                new.put(tab, rules);
                let new = Node::Group(new);
                let (first, second) = match side.is_before() {
                    true => (new, node),
                    false => (node, new),
                };
                Node::Division(Box::new(Division {
                    id: division,
                    axis: side.axis(),
                    share: 0.5,
                    first,
                    second,
                }))
            })
        });
        self.current = id;
        self.even_around(id, side.axis());
        true
    }

    /// The tab, a new one or one of another group, which leaves it, comes to the front of the group `to`, where the
    /// person works from now on. Whether that group is there and did not have the tab.
    pub fn send(&mut self, tab: u64, to: GroupId) -> bool {
        let rules = self.rules;
        let from = self.group_of(tab);
        if from == Some(to) || self.group(to).is_none() {
            return false;
        }
        let row = from.and_then(|from| self.row_of(from));
        if let Some(from) = from.and_then(|from| self.root.group_mut(from)) {
            from.take(tab, rules.next);
        }
        self.current = to;
        self.current_mut().put(tab, rules);
        self.tidy();
        let is_gone = from.is_some_and(|from| self.group(from).is_none());
        if let Some((beside, axis)) = row.filter(|_| is_gone) {
            self.even_around(beside, axis);
        }
        true
    }

    /// The tab is dropped into the group `to`: into the gap `gap` between its tabs as they are now, 0 before the first
    /// one, or without a gap where the new ones go; it may be a tab of that group. Whether it came from another group.
    pub fn drop_into(&mut self, tab: u64, to: GroupId, gap: Option<usize>) -> bool {
        let came = self.send(tab, to);
        let group = self.root.group_mut(to).filter(|group| group.has(tab));
        if let Some((group, gap)) = group.zip(gap) {
            let at = group.tabs().iter().position(|other| *other == tab);
            // The tab that came moved the gaps after it.
            let is_after = came && at.is_some_and(|at| at < gap);
            group.strip.go(tab, gap + usize::from(is_after));
        }
        came
    }

    /// The tab goes from its group; an empty group goes too, and the person works in the one beside it.
    pub fn close(&mut self, tab: u64) {
        let Some(id) = self.group_of(tab) else {
            return;
        };
        let row = self.row_of(id);
        let next = self.rules.next;
        let group = self.root.group_mut(id).expect("the group of the tab");
        group.take(tab, next);
        let gone = row.filter(|_| group.is_empty());
        if id == self.current
            && let Some((beside, _)) = gone
        {
            self.current = beside;
        }
        self.tidy();
        if let Some((beside, axis)) = gone {
            self.even_around(beside, axis);
        }
    }

    /// The group `step` groups after the current one in the order of the tree, around the end; `None` when there is no
    /// other.
    pub fn neighbor(&self, step: isize) -> Option<GroupId> {
        let groups = self.groups();
        if groups.len() < 2 {
            return None;
        }
        let at = groups.iter().position(|group| group.id == self.current)?;
        let next = (at as isize + step).rem_euclid(groups.len() as isize) as usize;
        Some(groups[next].id)
    }

    /// The group on the other half of the division of the current one: the first of them when that half is divided too.
    pub fn opposite(&self) -> Option<GroupId> {
        self.beside(self.current)
    }

    /// The group that takes the room of this one when it goes, and how the two lie.
    fn row_of(&self, id: GroupId) -> Option<(GroupId, Axis)> {
        let axis = self.root.parent_of(id)?.axis;
        Some((self.beside(id)?, axis))
    }

    fn beside(&self, id: GroupId) -> Option<GroupId> {
        let division = self.root.parent_of(id)?;
        let other = match division.first.is_group(id) {
            true => &division.second,
            false => &division.first,
        };
        other.groups().first().map(|group| group.id)
    }

    /// The group at the right of the current one: the first of the other half of the nearest division side by side
    /// whose first half has the current one.
    pub fn right_of_current(&self) -> Option<GroupId> {
        let mut node = &self.root;
        let mut right = None;
        while let Node::Division(division) = node {
            let is_in_first = division.first.group(self.current).is_some();
            if is_in_first && division.axis == Axis::Row {
                right = division.second.groups().first().map(|group| group.id);
            }
            node = match is_in_first {
                true => &division.first,
                false => &division.second,
            };
        }
        right
    }

    /// The tabs of the other half of the division of the current group come into it, after its own, and the division
    /// goes. Whether there was one.
    pub fn unsplit(&mut self) -> bool {
        let Some(division) = self.root.parent_of(self.current) else {
            return false;
        };
        let (id, axis) = (division.id, division.axis);
        let mut joined = self.current().clone();
        let halves = [&division.first, &division.second].into_iter();
        let others = halves.flat_map(Node::groups);
        for other in others.filter(|group| group.id != self.current) {
            joined.join(other);
        }
        self.edit(|root| {
            root.map(&mut |node| match &node {
                Node::Division(division) if division.id == id => Node::Group(joined.clone()),
                _ => node,
            })
        });
        self.even_around(self.current, axis);
        true
    }

    /// Every tab comes into the current group. Whether there was a division.
    pub fn unsplit_all(&mut self) -> bool {
        let was_split = self.is_split();
        while self.unsplit() {}
        was_split
    }

    /// The division of the current group lies the other way. Whether there is one.
    pub fn turn(&mut self) -> bool {
        let id = self.root.parent_of(self.current).map(|parent| parent.id);
        let division = id.and_then(|id| self.root.division_mut(id));
        match division {
            Some(division) => {
                division.axis = division.axis.turned();
                true
            }
            None => false,
        }
    }

    /// The edge of the current group at a side goes that way, so that the group has more of the room (ED-21). Whether it has
    /// an edge there that could go.
    pub fn stretch(&mut self, side: Side) -> bool {
        let mut nearest = None;
        self.root
            .each_around(self.current, &mut |division, is_in_first| {
                // The edge is after the first half and before the second one.
                if division.axis == side.axis() && is_in_first != side.is_before() {
                    nearest = Some(division.id);
                }
            });
        let Some(division) = nearest.and_then(|id| self.root.division_mut(id)) else {
            return false;
        };
        let by = match side.is_before() {
            true => -STEP,
            false => STEP,
        };
        let share = (division.share + by).clamp(LEAST, 1. - LEAST);
        std::mem::replace(&mut division.share, share) != share
    }

    /// The current group has all the room that the others can leave it (ED-21). Whether it had less.
    pub fn maximize(&mut self) -> bool {
        let mut had_less = false;
        self.root
            .each_around(self.current, &mut |division, is_in_first| {
                let most = match is_in_first {
                    true => 1. - LEAST,
                    false => LEAST,
                };
                had_less |= std::mem::replace(&mut division.share, most) != most;
            });
        had_less
    }

    /// The halves of every division are even, or the parts of the ones in each other when the person wants that.
    pub fn normalize(&mut self) {
        let is_even = self.is_even;
        self.root.each_division(&mut |division| {
            division.share = match is_even {
                true => division.even_share(),
                false => 0.5,
            };
        });
    }

    /// A part of the row along `axis` that the group is in came or went: the others are even, when the person wants that
    /// (ED-22). The divisions that lie the other way stay as they are.
    fn even_around(&mut self, group: GroupId, axis: Axis) {
        if !self.is_even {
            return;
        }
        // The outermost division of the innermost row that lies so.
        let mut row = None;
        let mut goes_on = false;
        self.root.each_around(group, &mut |division, _| {
            let is_along = division.axis == axis;
            if is_along && !goes_on {
                row = Some(division.id);
            }
            goes_on = is_along;
        });
        if let Some(division) = row.and_then(|id| self.root.division_mut(id)) {
            division.make_even();
        }
    }

    /// The share of the first half of a division, as its edge is dragged.
    pub fn set_share(&mut self, division: GroupId, share: f32) {
        if let Some(division) = self.root.division_mut(division) {
            division.share = share.clamp(LEAST, 1. - LEAST);
        }
    }

    fn edit(&mut self, change: impl FnOnce(Node) -> Node) {
        let nothing = Node::Group(Group::empty(self.current));
        let root = std::mem::replace(&mut self.root, nothing);
        self.root = change(root);
    }

    /// The empty groups go; the current one stays as the only one when nothing else is left.
    fn tidy(&mut self) {
        let current = self.current;
        self.edit(|root| {
            let left = root.without_empty();
            left.unwrap_or_else(|| Node::Group(Group::empty(current)))
        });
        if self.root.group(current).is_none() {
            self.current = self.root.groups()[0].id;
        }
    }

    /// What is kept of the splits; `None` without tabs that are kept. `of`: what is kept of a tab, `None` for one that is
    /// not there in the next run.
    pub fn keep<T>(&self, of: &dyn Fn(u64) -> Option<T>) -> Option<Kept<T>> {
        self.keep_node(&self.root, of)
    }

    fn keep_node<T>(&self, node: &Node, of: &dyn Fn(u64) -> Option<T>) -> Option<Kept<T>> {
        let division = match node {
            Node::Group(group) => {
                let mut tabs = Vec::new();
                let mut front = 0;
                for tab in group.tabs() {
                    let Some(kept) = of(*tab) else {
                        continue;
                    };
                    if group.front == Some(*tab) {
                        front = tabs.len();
                    }
                    tabs.push(kept);
                }
                return (!tabs.is_empty()).then_some(Kept::Group {
                    tabs,
                    front,
                    is_current: group.id == self.current,
                });
            }
            Node::Division(division) => division,
        };
        let first = self.keep_node(&division.first, of);
        let second = self.keep_node(&division.second, of);
        match (first, second) {
            (Some(first), Some(second)) => Some(Kept::Division {
                axis: division.axis,
                share: division.share,
                first: Box::new(first),
                second: Box::new(second),
            }),
            (one, other) => one.or(other),
        }
    }

    /// The splits that were kept. `open`: the number of the tab for what was kept of it, `None` when it is gone. Groups
    /// without tabs are not there.
    pub fn restore<T>(kept: Kept<T>, open: &mut dyn FnMut(T) -> Option<u64>) -> Self {
        let mut layout = Self::default();
        let mut current = None;
        let root = layout.restore_node(kept, open, &mut current);
        layout.root = root;
        layout.current = current.unwrap_or(FIRST);
        layout.tidy();
        layout
    }

    fn restore_node<T>(
        &mut self,
        kept: Kept<T>,
        open: &mut dyn FnMut(T) -> Option<u64>,
        current: &mut Option<GroupId>,
    ) -> Node {
        let id = self.next;
        self.next += 1;
        match kept {
            Kept::Group {
                tabs,
                front,
                is_current,
            } => {
                let mut group = Group::empty(id);
                let mut in_front = None;
                for (at, tab) in tabs.into_iter().enumerate() {
                    let tab = open(tab);
                    if let Some(tab) = tab.filter(|tab| !group.has(*tab)) {
                        group.add(tab);
                        in_front = in_front.or((at == front).then_some(tab));
                    }
                }
                if let Some(front) = in_front.or(group.tabs().first().copied()) {
                    group.put(front, Rules::default());
                }
                if is_current {
                    *current = Some(id);
                }
                Node::Group(group)
            }
            Kept::Division {
                axis,
                share,
                first,
                second,
            } => {
                let first = self.restore_node(*first, open, current);
                let second = self.restore_node(*second, open, current);
                // A share that is not a number is a file somebody wrote by hand.
                let share = match share.is_finite() {
                    true => share.clamp(LEAST, 1. - LEAST),
                    false => 0.5,
                };
                Node::Division(Box::new(Division {
                    id,
                    axis,
                    share,
                    first,
                    second,
                }))
            }
        }
    }

    /// For people and tests: `[a b*!] | ([c*] / [d*])`. `|` lies side by side, `/` one above the other, `*` marks the
    /// tab in front of its group, `!` the one the person works in. No tabs is an empty text.
    pub fn shape(&self, name: &dyn Fn(u64) -> String) -> String {
        self.shape_of(&self.root, name)
    }

    fn shape_of(&self, node: &Node, name: &dyn Fn(u64) -> String) -> String {
        match node {
            Node::Group(group) if group.is_empty() => String::new(),
            Node::Group(group) => {
                let tabs = group.tabs().iter().map(|tab| {
                    let marks = match (group.front == Some(*tab), group.id == self.current) {
                        (true, true) => "*!",
                        (true, false) => "*",
                        _ => "",
                    };
                    format!("{}{marks}", name(*tab))
                });
                format!("[{}]", tabs.collect::<Vec<_>>().join(" "))
            }
            Node::Division(division) => {
                let half = |node: &Node| match node {
                    Node::Group(_) => self.shape_of(node, name),
                    Node::Division(_) => format!("({})", self.shape_of(node, name)),
                };
                let between = match division.axis {
                    Axis::Row => " | ",
                    Axis::Column => " / ",
                };
                let (first, second) = (half(&division.first), half(&division.second));
                format!("{first}{between}{second}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The number of the twin of a tab.
    const fn twin(tab: u64) -> u64 {
        tab + 100
    }

    /// Tabs 1, 2, 3… are `a`, `b`, `c`…, and their twins `A`, `B`, `C`…
    fn shape(layout: &Layout) -> String {
        layout.shape(&|tab| {
            let (first, tab) = match tab > 100 {
                true => (b'A', tab - 100),
                false => (b'a', tab),
            };
            char::from(first + tab as u8 - 1).to_string()
        })
    }

    fn with(tabs: &[u64]) -> Layout {
        let mut layout = Layout::default();
        for tab in tabs {
            layout.show(*tab);
        }
        layout
    }

    #[test]
    fn e26_tabs_open_in_the_current_group() {
        let mut layout = with(&[]);
        assert_eq!(shape(&layout), "");
        assert_eq!(layout.current().front(), None);
        assert!(!layout.split(1, Side::Right), "nothing to split");
        layout.show(1);
        layout.show(2);
        assert_eq!(shape(&layout), "[a b*!]");
        // One that is there comes to the front, it is not there twice.
        layout.show(1);
        assert_eq!(shape(&layout), "[a*! b]");
        assert!(!layout.is_split());
    }

    /// Split Right and Split Down show the same document twice; the new group is the one the person works in.
    #[test]
    fn e26_split_shows_a_twin_in_a_new_group() {
        let mut layout = with(&[1, 2]);
        assert!(layout.split(twin(2), Side::Right));
        assert_eq!(shape(&layout), "[a b*] | [B*!]");
        assert!(layout.is_split());
        assert!(layout.split(3, Side::Down));
        assert_eq!(shape(&layout), "[a b*] | ([B*] / [c*!])");
        // The only tab of a group is split too, and before the group as well.
        let mut layout = with(&[1]);
        assert!(layout.split(twin(1), Side::Left));
        assert_eq!(shape(&layout), "[A*!] | [a*]");
        assert!(layout.split(3, Side::Up));
        assert_eq!(shape(&layout), "([c*!] / [A*]) | [a*]");
    }

    /// Split and Move takes the tab away from its group; the only tab of a group stays where it is, and so does a tab of
    /// another group.
    #[test]
    fn e26_split_and_move_takes_the_tab_along() {
        let mut layout = with(&[1, 2, 3]);
        assert!(layout.split(3, Side::Right));
        assert_eq!(shape(&layout), "[a b*] | [c*!]");
        assert!(!layout.split(3, Side::Down));
        assert!(!layout.split(1, Side::Down));
        assert_eq!(shape(&layout), "[a b*] | [c*!]");
        // A file opens where the person works; what is in front elsewhere stays there.
        layout.show(4);
        assert_eq!(shape(&layout), "[a b*] | [c d*!]");
        assert!(layout.split(4, Side::Down));
        assert_eq!(shape(&layout), "[a b*] | ([c*] / [d*!])");
    }

    #[test]
    fn e26_a_tab_goes_to_another_group() {
        let mut layout = with(&[1, 2, 3]);
        layout.split(3, Side::Right);
        let (left, right) = (layout.groups()[0].id, layout.groups()[1].id);
        assert_eq!(layout.opposite(), Some(left));
        // Open in Opposite Group: a twin comes there.
        assert!(layout.send(twin(3), left));
        assert_eq!(shape(&layout), "[a b C*!] | [c*]");
        // Move to Opposite Group.
        layout.show(1);
        assert!(layout.send(1, right));
        assert_eq!(shape(&layout), "[b* C] | [c a*!]");
        // The group its last tab leaves goes.
        assert!(layout.send(2, right));
        assert!(layout.send(twin(3), right));
        assert_eq!(shape(&layout), "[c a b C*!]");
        assert!(!layout.send(3, right), "it is there");
        assert!(!layout.send(3, 99));
        assert_eq!(shape(&layout), "[c a b C*!]");
        assert_eq!(layout.opposite(), None);
    }

    /// ED-11: a tab that is dropped is in the gap it was dropped at, in its own group and in another one.
    #[test]
    fn e25_a_tab_is_dropped_into_a_group() {
        let mut layout = with(&[1, 2, 3, 4]);
        layout.split(4, Side::Right);
        let right = layout.current().id;
        layout.show(5);
        layout.show(6);
        layout.show(4);
        assert_eq!(shape(&layout), "[a b c*] | [d*! e f]");
        assert!(!layout.drop_into(6, right, Some(0)), "it was there");
        assert_eq!(shape(&layout), "[a b c*] | [f d*! e]");
        // Before the place where a new one goes, at it, and after it.
        for (gap, after) in [
            (0, "[b c*] | [a*! f d e]"),
            (1, "[b c*] | [f a*! d e]"),
            (2, "[b c*] | [f d a*! e]"),
            (3, "[b c*] | [f d e a*!]"),
        ] {
            let mut layout = layout.clone();
            assert!(layout.drop_into(1, right, Some(gap)));
            assert_eq!(shape(&layout), after, "{gap}");
        }
        assert!(layout.drop_into(1, right, None));
        assert_eq!(shape(&layout), "[b c*] | [f d a*! e]");
        assert!(!layout.drop_into(1, 99, Some(0)), "there is no such group");
        assert_eq!(shape(&layout), "[b c*] | [f d a*! e]");
    }

    /// The last tab of a group takes the group with it, and the person goes on beside it.
    #[test]
    fn e26_an_empty_group_goes() {
        let mut layout = with(&[1, 2]);
        layout.split(twin(2), Side::Right);
        layout.close(twin(2));
        assert_eq!(shape(&layout), "[a b*!]");
        layout.close(2);
        layout.close(1);
        assert_eq!(shape(&layout), "");
        assert_eq!(layout.current().id, FIRST);
        layout.close(1);
        assert_eq!(shape(&layout), "");

        // The group below is beside the one that goes, not the left one.
        let mut layout = with(&[1, 2]);
        layout.split(2, Side::Right);
        layout.split(3, Side::Up);
        assert_eq!(shape(&layout), "[a*] | ([c*!] / [b*])");
        layout.close(3);
        assert_eq!(shape(&layout), "[a*] | [b*!]");
        // Closing in another group leaves the person where they are.
        layout.close(1);
        assert_eq!(shape(&layout), "[b*!]");
    }

    #[test]
    fn e26_a_tab_that_closes_is_followed_by_the_next_one() {
        let mut layout = with(&[1, 2, 3]);
        layout.show(2);
        layout.close(2);
        assert_eq!(shape(&layout), "[a*! c]", "the one at its left");
        layout.close(1);
        assert_eq!(shape(&layout), "[c*!]");
        // As the person chose it (ED-10).
        for (next, after) in [(Next::Right, "[a c*! d]"), (Next::Recent, "[a c d*!]")] {
            let mut layout = with(&[1, 2, 3, 4]);
            layout.rules.next = next;
            layout.show(2);
            layout.close(2);
            assert_eq!(shape(&layout), after);
        }
        // One that is not in front leaves the front alone.
        let mut layout = with(&[1, 2, 3]);
        layout.close(1);
        assert_eq!(shape(&layout), "[b c*!]");
    }

    /// ED-10: the tab that comes to the front by itself was in front too, for the next one that closes.
    #[test]
    fn e25_the_tab_after_a_closed_one_was_in_front_too() {
        let mut layout = with(&[1, 2, 3, 4]);
        layout.show(3);
        layout.close(3);
        assert_eq!(shape(&layout), "[a b*! d]");
        layout.rules.next = Next::Recent;
        layout.show(1);
        layout.close(1);
        assert_eq!(shape(&layout), "[b*! d]");
    }

    /// ED-07: the preview is beside the tab in front; the next one is in its place, wherever the person is, until it is
    /// kept.
    #[test]
    fn e23_the_preview_of_a_group() {
        let mut layout = with(&[1, 2, 3]);
        layout.show(1);
        let preview = |layout: &mut Layout, tab| {
            layout.add(tab);
            layout.show_preview(tab)
        };
        assert_eq!(preview(&mut layout, 4), None);
        assert_eq!(shape(&layout), "[a d*! b c]");
        layout.show(3);
        assert_eq!(preview(&mut layout, 5), Some(4));
        assert_eq!(shape(&layout), "[a d e*! b c]");
        layout.close(4);
        assert_eq!(layout.current().strip().preview(), Some(5));
        assert!(layout.keep_tab(5));
        assert!(!layout.keep_tab(5) && !layout.keep_tab(99));
        assert_eq!(preview(&mut layout, 6), None);
        assert_eq!(shape(&layout), "[a e f*! b c]");
        layout.keep_tab(6);
        layout.rules.at_the_end = true;
        assert_eq!(preview(&mut layout, 7), None);
        assert_eq!(shape(&layout), "[a e f b c g*!]");
    }

    /// ED-12: a new tab is beside the one in front, or at the end when the person wants it so. The ones that are only
    /// added keep their order, whatever is in front: a project comes back with them.
    #[test]
    fn e53_a_new_tab_is_beside_the_one_in_front() {
        let mut layout = with(&[1, 2]);
        layout.show(1);
        layout.add(3);
        layout.add(4);
        assert_eq!(shape(&layout), "[a*! b c d]");
        layout.show_new(4);
        assert_eq!(shape(&layout), "[a d*! b c]");
        layout.show(5);
        assert_eq!(shape(&layout), "[a d e*! b c]");
        layout.rules.at_the_end = true;
        layout.show(1);
        layout.show(6);
        assert_eq!(shape(&layout), "[a d e b c f*!]");
        // A tab that goes to another group is a new one there.
        layout.split(6, Side::Right);
        let right = layout.current().id;
        layout.show(7);
        layout.show(6);
        layout.send(1, right);
        assert_eq!(shape(&layout), "[d e b c*] | [f g a*!]");
        layout.rules.at_the_end = false;
        layout.show(6);
        layout.send(2, right);
        assert_eq!(shape(&layout), "[d e c*] | [f b*! g a]");
    }

    /// Unsplit takes in the whole other half, Unsplit All every group; the tab in front stays in front.
    #[test]
    fn e26_unsplit_joins_the_other_half() {
        let mut layout = with(&[1, 2, 3, 4]);
        layout.split(4, Side::Right);
        layout.split(twin(3), Side::Down);
        assert_eq!(shape(&layout), "[a b c*] | ([d*] / [C*!])");
        let all = layout.clone();
        assert!(layout.unsplit());
        assert_eq!(shape(&layout), "[a b c*] | [C*! d]");
        assert!(layout.unsplit());
        assert_eq!(shape(&layout), "[C*! d a b c]");
        assert!(!layout.unsplit());
        assert!(!layout.unsplit_all());

        let mut layout = all.clone();
        assert!(layout.unsplit_all());
        assert_eq!(shape(&layout), "[C*! d a b c]");
        // From the left group the other half is both groups at the right.
        let mut layout = all;
        layout.enter(FIRST);
        assert!(layout.unsplit());
        assert_eq!(shape(&layout), "[a b c*! d C]");
    }

    #[test]
    fn e26_the_orientation_is_the_one_of_the_nearest_division() {
        let mut layout = with(&[1, 2, 3]);
        assert!(!layout.turn());
        layout.split(3, Side::Right);
        layout.split(twin(3), Side::Down);
        assert_eq!(shape(&layout), "[a b*] | ([c*] / [C*!])");
        assert!(layout.turn());
        assert_eq!(shape(&layout), "[a b*] | ([c*] | [C*!])");
        layout.enter(FIRST);
        assert!(layout.turn());
        assert_eq!(shape(&layout), "[a b*!] / ([c*] | [C*])");
    }

    #[test]
    fn e26_the_next_group_is_the_one_in_the_order_of_the_tree() {
        let mut layout = with(&[1, 2, 3]);
        assert_eq!(layout.neighbor(1), None);
        layout.split(3, Side::Right);
        layout.split(twin(3), Side::Up);
        let order: Vec<_> = layout.groups().iter().map(|group| group.id).collect();
        assert_eq!(layout.current().id, order[1]);
        assert_eq!(layout.neighbor(1), Some(order[2]));
        assert_eq!(layout.neighbor(-1), Some(order[0]));
        layout.enter(order[2]);
        assert_eq!(layout.neighbor(1), Some(order[0]));
        layout.enter(order[0]);
        assert_eq!(layout.neighbor(-1), Some(order[2]));
    }

    /// Open in Right Split takes the group at the right when there is one.
    #[test]
    fn e26_the_group_at_the_right() {
        let mut layout = with(&[1, 2]);
        assert_eq!(layout.right_of_current(), None);
        layout.split(2, Side::Right);
        let right = layout.current().id;
        assert_eq!(layout.right_of_current(), None);
        layout.enter(FIRST);
        assert_eq!(layout.right_of_current(), Some(right));
        // The group above another one has the right one at its right too.
        layout.split(twin(1), Side::Down);
        assert_eq!(layout.right_of_current(), Some(right));
        // What is below is not at the right.
        let mut layout = with(&[1]);
        layout.split(twin(1), Side::Down);
        layout.enter(FIRST);
        assert_eq!(layout.right_of_current(), None);
    }

    #[test]
    fn e26_a_tab_of_another_group_is_gone_to() {
        let mut layout = with(&[1, 2, 3]);
        layout.split(3, Side::Right);
        layout.show(1);
        assert_eq!(shape(&layout), "[a*! b] | [c*]");
        assert_eq!(layout.group_of(3), Some(layout.groups()[1].id));
        assert_eq!(layout.group_of(9), None);
        assert!(!layout.enter(99));
        assert_eq!(shape(&layout), "[a*! b] | [c*]");
    }

    #[test]
    fn e26_an_edge_is_dragged_within_its_room() {
        let mut layout = with(&[1]);
        layout.split(twin(1), Side::Right);
        let share = |layout: &Layout| match layout.root() {
            Node::Division(division) => (division.id, division.share),
            Node::Group(_) => panic!("a division"),
        };
        let (id, half) = share(&layout);
        assert_eq!(half, 0.5);
        layout.set_share(id, 0.3);
        assert_eq!(share(&layout), (id, 0.3));
        layout.set_share(id, 0.);
        assert_eq!(share(&layout), (id, LEAST));
        layout.set_share(id, 7.);
        assert_eq!(share(&layout), (id, 1. - LEAST));
        layout.set_share(id + 50, 0.4);
        assert_eq!(share(&layout), (id, 1. - LEAST));
    }

    /// The shares of the divisions in hundredths, the outer ones first.
    fn shares(layout: &mut Layout) -> Vec<u32> {
        let mut shares = Vec::new();
        let mut take =
            |division: &mut Division| shares.push((division.share * 100.).round() as u32);
        layout.root.each_division(&mut take);
        shares
    }

    #[test]
    fn e53_ed21_the_edge_at_a_side_of_the_group_goes_that_way() {
        // `[a] | ([A] / [A!])`
        let mut layout = with(&[1]);
        layout.split(twin(1), Side::Right);
        layout.split(twin(2), Side::Down);
        assert!(layout.stretch(Side::Left));
        assert_eq!(shares(&mut layout), [45, 50]);
        assert!(layout.stretch(Side::Up));
        assert_eq!(shares(&mut layout), [45, 45]);
        for without_an_edge in [Side::Right, Side::Down] {
            assert!(!layout.stretch(without_an_edge));
        }
        assert_eq!(shares(&mut layout), [45, 45]);
        for _ in 0..20 {
            layout.stretch(Side::Left);
        }
        assert_eq!(shares(&mut layout), [10, 45], "the other one stays");
        assert!(!layout.stretch(Side::Left));
        // In the middle of a row each side has the edge that is nearest.
        let mut layout = with(&[1]);
        layout.split(twin(1), Side::Right);
        let middle = layout.current().id;
        layout.split(twin(2), Side::Right);
        let last = layout.current().id;
        layout.enter(middle);
        layout.stretch(Side::Left);
        assert_eq!(shares(&mut layout), [45, 50]);
        layout.stretch(Side::Right);
        assert_eq!(shares(&mut layout), [45, 55]);
        // The last one has both edges at its left.
        layout.enter(last);
        layout.stretch(Side::Left);
        assert_eq!(shares(&mut layout), [45, 50]);
        assert!(!with(&[1]).stretch(Side::Right), "without splits");
    }

    #[test]
    fn e53_ed21_the_group_gets_the_room_and_gives_it_back() {
        let mut layout = with(&[1]);
        assert!(!layout.maximize(), "without splits");
        layout.split(twin(1), Side::Right);
        layout.split(twin(2), Side::Up);
        assert!(layout.maximize());
        assert_eq!(shares(&mut layout), [10, 90]);
        assert!(!layout.maximize(), "it has all of it");
        layout.normalize();
        assert_eq!(shares(&mut layout), [50, 50]);
    }

    #[test]
    fn e53_ed22_the_parts_of_nested_splits_are_even() {
        let mut layout = with(&[1]);
        layout.split(twin(1), Side::Right);
        layout.split(twin(2), Side::Right);
        assert_eq!(shares(&mut layout), [50, 50], "not without the setting");
        layout.is_even = true;
        layout.normalize();
        assert_eq!(shares(&mut layout), [33, 50]);
        layout.split(twin(3), Side::Right);
        assert_eq!(shares(&mut layout), [25, 33, 50]);
        // One that lies the other way is one part, and what a person dragged there stays.
        layout.split(twin(4), Side::Down);
        assert_eq!(shares(&mut layout), [25, 33, 50, 50]);
        layout.stretch(Side::Up);
        layout.close(twin(1));
        assert_eq!(shares(&mut layout), [33, 50, 45], "one of the row closed");
        let first = layout.groups()[0].id;
        layout.send(twin(2), first);
        assert_eq!(shares(&mut layout), [50, 45], "one of the row went over");
        let mut layout = with(&[1]);
        layout.is_even = true;
        for tab in 1..4 {
            layout.split(twin(tab), Side::Right);
        }
        layout.unsplit();
        assert_eq!(shares(&mut layout), [33, 50], "two of the row are one");
    }

    /// REL-3: the splits of the last run come back, without what is gone.
    #[test]
    fn e26_the_splits_are_kept_between_the_runs() {
        let mut layout = with(&[1, 2, 3, 4]);
        layout.show(2);
        layout.split(4, Side::Right);
        layout.split(twin(2), Side::Down);
        let Node::Division(division) = layout.root() else {
            panic!("a division");
        };
        let id = division.id;
        layout.set_share(id, 0.7);
        assert_eq!(shape(&layout), "[a b* c] | ([d*] / [B*!])");

        let restored = |layout: &Layout, gone: &'static [u64]| {
            let kept = layout.keep(&|tab| Some(tab)).unwrap();
            Layout::restore(kept, &mut |tab| (!gone.contains(&tab)).then_some(tab))
        };
        let again = restored(&layout, &[]);
        assert_eq!(shape(&again), shape(&layout));
        let Node::Division(division) = again.root() else {
            panic!("a division");
        };
        assert_eq!(division.share, 0.7);
        // The numbers go on: a new group is not one of these.
        let mut again = again;
        let groups: Vec<_> = again.groups().iter().map(|group| group.id).collect();
        assert!(again.split(9, Side::Up));
        assert!(!groups.contains(&again.current().id));

        // The files that are gone, with the group the person was in.
        assert_eq!(shape(&restored(&layout, &[2, 102])), "[a*! c] | [d*]");
        assert_eq!(shape(&restored(&layout, &[1, 2, 3, 4, 102])), "");
        // The tabs that are not kept: the ones of files outside of the project.
        let kept = layout.keep(&|tab| (tab != 4).then_some(tab)).unwrap();
        let again = Layout::restore(kept, &mut |tab| Some(tab));
        assert_eq!(shape(&again), "[a b* c] | [B*!]");
        assert_eq!(layout.keep::<u64>(&|_| None), None);
    }

    #[test]
    fn e26_a_kept_share_that_is_no_number_is_a_half() {
        let group = |tab| {
            Box::new(Kept::Group {
                tabs: vec![tab],
                front: 7,
                is_current: false,
            })
        };
        let share = |share| {
            let kept = Kept::Division {
                axis: Axis::Row,
                share,
                first: group(1),
                second: group(2),
            };
            let layout = Layout::restore(kept, &mut |tab| Some(tab));
            assert_eq!(shape(&layout), "[a*!] | [b*]");
            match layout.root() {
                Node::Division(division) => division.share,
                Node::Group(_) => panic!("a division"),
            }
        };
        assert_eq!(share(f32::NAN), 0.5);
        assert_eq!(share(3.), 1. - LEAST);
        assert_eq!(share(0.25), 0.25);
    }
}

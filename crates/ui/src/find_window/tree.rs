//! The places of a search as the rows of the tool window Find: groups in groups, the places in the last of them. The
//! window asks for the children of one row at a time, by its id; a step from place to place goes in the order of the
//! rows, whatever is collapsed.

use std::collections::{BTreeMap, HashMap};

use webcyclone_core::api::{icons::Icon, tool_windows::TreeNode};

/// The ids of the rows of places.
const USAGE: &str = "usage:";
/// Between the ids of a group and of the group it is in.
const BETWEEN: char = '\u{1f}';

/// A group that places are in.
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    /// Unique in the group above it, which has its groups in the order of the ids.
    pub id: String,
    pub label: String,
    pub icon: Option<Icon>,
}

#[derive(Debug, Default)]
struct Group {
    id: String,
    label: String,
    icon: Option<Icon>,
    groups: BTreeMap<String, usize>,
    /// The places right in it.
    places: Vec<usize>,
    /// All of its places.
    count: usize,
}

/// The rows of a search. A place is its number.
#[derive(Debug)]
pub struct Tree {
    /// The first one is the whole search.
    groups: Vec<Group>,
    by_id: HashMap<String, usize>,
    /// The places in the order of the rows, and where in it each of them is.
    order: Vec<usize>,
    at: HashMap<usize, usize>,
}

impl Tree {
    /// The places with the groups each of them is in, from the first level on.
    pub fn new(places: impl Iterator<Item = (usize, Vec<Key>)>) -> Self {
        let mut tree = Self {
            groups: vec![Group::default()],
            by_id: HashMap::new(),
            order: Vec::new(),
            at: HashMap::new(),
        };
        for (place, keys) in places {
            let mut group = 0;
            tree.groups[0].count += 1;
            for key in keys {
                group = tree.group_in(group, key);
                tree.groups[group].count += 1;
            }
            tree.groups[group].places.push(place);
        }
        let mut order = Vec::with_capacity(tree.groups[0].count);
        tree.walk(0, &mut order);
        tree.at = order.iter().enumerate().map(|(at, it)| (*it, at)).collect();
        tree.order = order;
        tree
    }

    fn group_in(&mut self, above: usize, key: Key) -> usize {
        if let Some(group) = self.groups[above].groups.get(&key.id) {
            return *group;
        }
        let id = match above {
            0 => key.id.clone(),
            _ => format!("{}{BETWEEN}{}", self.groups[above].id, key.id),
        };
        let group = self.groups.len();
        self.by_id.insert(id.clone(), group);
        self.groups[above].groups.insert(key.id, group);
        self.groups.push(Group {
            id,
            label: key.label,
            icon: key.icon,
            ..Group::default()
        });
        group
    }

    fn walk(&self, group: usize, order: &mut Vec<usize>) {
        let group = &self.groups[group];
        for below in group.groups.values() {
            self.walk(*below, order);
        }
        order.extend(&group.places);
    }

    fn group(&self, row: Option<&str>) -> Option<&Group> {
        let number = match row {
            None => 0,
            Some(id) => *self.by_id.get(id)?,
        };
        self.groups.get(number)
    }

    /// Whether the row is one of a group.
    pub fn is_group(&self, row: &str) -> bool {
        self.by_id.contains_key(row)
    }

    /// The rows of the groups in the row of a group, or of the first level.
    pub fn groups_in(&self, row: Option<&str>) -> Vec<TreeNode> {
        let Some(group) = self.group(row) else {
            return Vec::new();
        };
        let groups = group.groups.values().map(|below| &self.groups[*below]);
        let rows = groups.map(|group| TreeNode {
            detail: Some(group.count.to_string()),
            icon: group.icon.clone(),
            expandable: true,
            expanded: true,
            ..TreeNode::new(group.id.as_str(), group.label.as_str())
        });
        rows.collect()
    }

    /// The places right in the row of a group, or in none.
    pub fn places_in(&self, row: Option<&str>) -> &[usize] {
        self.group(row).map_or(&[], |group| &group.places)
    }

    /// All the places, in the order of the rows.
    pub fn places(&self) -> &[usize] {
        &self.order
    }

    /// The places that a row stands for: the one of a place, all the ones of a group.
    pub fn places_of(&self, row: &str) -> &[usize] {
        let first = match self.by_id.get(row) {
            // They are one after another.
            Some(group) => self.first_in(*group).and_then(|first| {
                let start = *self.at.get(&first)?;
                Some(start..start + self.groups[*group].count)
            }),
            None => place_of(row)
                .and_then(|place| self.at.get(&place))
                .map(|at| *at..*at + 1),
        };
        first.map_or(&[], |range| &self.order[range])
    }

    fn first_in(&self, group: usize) -> Option<usize> {
        let group = &self.groups[group];
        let first = group.groups.values().next();
        match first {
            Some(below) => self.first_in(*below),
            None => group.places.first().copied(),
        }
    }

    /// The place after a row, or before it; without a row the first one, or the last one. A group stands before its places.
    pub fn next(&self, row: Option<&str>, forward: bool) -> Option<usize> {
        let of = row.map(|row| (self.is_group(row), self.places_of(row).first()));
        let Some((is_group, Some(place))) = of else {
            return match forward {
                true => self.order.first().copied(),
                false => self.order.last().copied(),
            };
        };
        let at = *self.at.get(place)?;
        let next = match (forward, is_group) {
            (true, true) => Some(at),
            (true, false) => Some(at + 1),
            (false, _) => at.checked_sub(1),
        };
        self.order.get(next?).copied()
    }
}

/// The id of the row of a place.
pub fn id_of(place: usize) -> String {
    format!("{USAGE}{place}")
}

/// The place of the row of a place.
fn place_of(row: &str) -> Option<usize> {
    row.strip_prefix(USAGE)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(places: &[&[&str]]) -> Tree {
        let places = places.iter().enumerate().map(|(place, keys)| {
            let keys = keys.iter().map(|id| Key {
                id: (*id).into(),
                label: id.to_uppercase(),
                icon: None,
            });
            (place, keys.collect())
        });
        Tree::new(places)
    }

    /// N33: a row stands for all the places below it, in the order of the rows; the ids of two groups of one name in
    /// two groups are different ones.
    #[test]
    fn n33_a_row_stands_for_its_places() {
        let tree = tree(&[&["b", "x"], &["a", "x"], &["b", "w"], &["b", "x"], &["a"]]);
        assert_eq!(tree.places(), [1, 4, 2, 0, 3]);
        let rows = tree.groups_in(None);
        let ids: Vec<_> = rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
        assert_eq!(rows[1].detail.as_deref(), Some("3"));
        assert_eq!(tree.places_of("b"), [2, 0, 3]);
        let below = tree.groups_in(Some("b"));
        assert_eq!(below.len(), 2);
        assert_eq!(tree.places_of(&below[1].id), [0, 3]);
        assert_eq!(tree.places_in(Some(&below[1].id)), [0, 3]);
        assert_ne!(below[1].id, tree.groups_in(Some("a"))[0].id);
        assert_eq!(tree.places_of(&id_of(2)), [2]);
        assert!(tree.places_of(&id_of(9)).is_empty() && tree.places_of("c").is_empty());
    }

    /// N33: the next place of a group is its first one, of a place the one in the row below; the ends are the ends.
    #[test]
    fn n33_the_places_come_in_the_order_of_the_rows() {
        let tree = tree(&[&["b"], &["a"], &["b"]]);
        assert_eq!(tree.next(None, true), Some(1));
        assert_eq!(tree.next(None, false), Some(2));
        assert_eq!(tree.next(Some("b"), true), Some(0));
        assert_eq!(tree.next(Some("b"), false), Some(1));
        assert_eq!(tree.next(Some(&id_of(1)), true), Some(0));
        assert_eq!(tree.next(Some(&id_of(2)), true), None);
        assert_eq!(tree.next(Some(&id_of(1)), false), None);
        assert_eq!(super::tests::tree(&[]).next(None, true), None);
    }
}

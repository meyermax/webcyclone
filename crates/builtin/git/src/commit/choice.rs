//! What the user chose for the next commit (GIT-2): files, and in a file the groups of changed lines of its
//! difference against HEAD. No GPUI.
//!
//! The changes of the repository are chosen unless the user left them out; untracked files are not chosen
//! unless the user put them in (the task of step 6). A group is known by its lines — the ones that go and the
//! ones that come, and how many such groups are before it in the file — so a choice lives through a new
//! reading of the difference as long as the group is there (`docs/decisions/0058`).

use std::{
    collections::{BTreeMap, BTreeSet},
    hash::{DefaultHasher, Hash, Hasher},
};

use super::{Change, Kind};
use crate::diff::Difference;

/// A group of a difference, by its lines. Two groups with the same lines in a file are told apart by how many
/// such are before them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroupKey {
    lines: u64,
    nth: u32,
}

/// The keys of the groups of a difference, in their order.
pub fn group_keys(difference: &Difference) -> Vec<GroupKey> {
    let mut seen: BTreeMap<u64, u32> = BTreeMap::new();
    let groups = difference.groups().iter().map(|group| {
        let mut hasher = DefaultHasher::new();
        difference.lines(true, group.old.clone()).hash(&mut hasher);
        // Between the two sides: `a` + `bc` is not `ab` + `c`.
        0xff_u8.hash(&mut hasher);
        difference.lines(false, group.new.clone()).hash(&mut hasher);
        let lines = hasher.finish();
        let nth = seen.entry(lines).or_default();
        let key = GroupKey { lines, nth: *nth };
        *nth += 1;
        key
    });
    groups.collect()
}

/// Whether a file, a directory or a group of the tree is in the commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Checked,
    Unchecked,
    /// Some of it: some groups of a file, some files of a directory.
    Partial,
}

/// The choice. Files by their paths of the project (`Change::in_project`), as the documents and the tabs of
/// the differences name them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    /// Changes of the repository the user left out.
    excluded: BTreeSet<String>,
    /// Untracked files the user put in.
    included: BTreeSet<String>,
    /// The groups the user left out of a file that is chosen.
    excluded_groups: BTreeMap<String, BTreeSet<GroupKey>>,
    /// The groups of a file as its difference was read last.
    known_groups: BTreeMap<String, Vec<GroupKey>>,
}

impl Choice {
    /// Whether a change is in the commit, all of it or some of its groups. `locked`: an operation such as a
    /// merge waits, and git commits every change of the repository then.
    pub fn check(&self, change: &Change, locked: bool) -> Check {
        let path = &change.in_project;
        if change.kind == Kind::Untracked {
            return match self.included.contains(path) {
                true => Check::Checked,
                false => Check::Unchecked,
            };
        }
        if locked {
            return Check::Checked;
        }
        if self.excluded.contains(path) {
            return Check::Unchecked;
        }
        let Some(excluded) = self.excluded_groups.get(path) else {
            return Check::Checked;
        };
        match self.known_groups.get(path) {
            Some(known) if !known.is_empty() && known.iter().all(|key| excluded.contains(key)) => {
                Check::Unchecked
            }
            Some(known) if known.iter().any(|key| excluded.contains(key)) => Check::Partial,
            Some(_) => Check::Checked,
            None if excluded.is_empty() => Check::Checked,
            None => Check::Partial,
        }
    }

    /// Puts the change in, all of it, or leaves it out.
    pub fn set(&mut self, change: &Change, chosen: bool) {
        let path = &change.in_project;
        self.excluded_groups.remove(path);
        match (change.kind == Kind::Untracked, chosen) {
            (true, true) => {
                self.included.insert(path.clone());
            }
            (true, false) => {
                self.included.remove(path);
            }
            (false, true) => {
                self.excluded.remove(path);
            }
            (false, false) => {
                self.excluded.insert(path.clone());
            }
        }
    }

    /// The groups the difference of a file has now: a group that is not there any more is not left out any
    /// more either.
    pub fn seen_groups(&mut self, path: &str, keys: &[GroupKey]) {
        if let Some(excluded) = self.excluded_groups.get_mut(path) {
            excluded.retain(|key| keys.contains(key));
            if excluded.is_empty() {
                self.excluded_groups.remove(path);
            }
        }
        self.known_groups.insert(path.to_owned(), keys.to_vec());
    }

    /// Whether a group of a file is in the commit.
    pub fn group_chosen(&self, change: &Change, key: GroupKey, locked: bool) -> bool {
        match self.check(change, locked) {
            Check::Unchecked => false,
            Check::Checked => true,
            Check::Partial => self
                .excluded_groups
                .get(&change.in_project)
                .is_none_or(|excluded| !excluded.contains(&key)),
        }
    }

    /// Puts a group of a file in or leaves it out; `keys` are all the groups of the file now. A file whose
    /// groups are all left out is left out; one of an untracked file, which has one group, is the file.
    pub fn set_group(&mut self, change: &Change, keys: &[GroupKey], key: GroupKey, chosen: bool) {
        let path = change.in_project.clone();
        self.known_groups.insert(path.clone(), keys.to_vec());
        if change.kind == Kind::Untracked || keys.len() <= 1 {
            return self.set(change, chosen);
        }
        let mut excluded = match self.check(change, false) {
            Check::Unchecked => keys.iter().copied().collect(),
            Check::Checked => BTreeSet::new(),
            Check::Partial => self.excluded_groups.get(&path).cloned().unwrap_or_default(),
        };
        excluded.retain(|known| keys.contains(known));
        match chosen {
            true => excluded.remove(&key),
            false => excluded.insert(key),
        };
        self.excluded.remove(&path);
        if keys.iter().all(|known| excluded.contains(known)) {
            self.excluded_groups.remove(&path);
            self.excluded.insert(path);
        } else if excluded.is_empty() {
            self.excluded_groups.remove(&path);
        } else {
            self.excluded_groups.insert(path, excluded);
        }
    }

    /// The groups left out of a chosen file; empty when the whole file is chosen or it is not chosen.
    pub fn excluded_groups(&self, path: &str) -> BTreeSet<GroupKey> {
        self.excluded_groups.get(path).cloned().unwrap_or_default()
    }

    /// A commit took these files: what was chosen of them is forgotten, and the groups that were left out of
    /// a file stay left out, as the rest of its changes.
    pub fn committed(&mut self, paths: &[String]) {
        for path in paths {
            self.included.remove(path);
            match self.excluded_groups.get(path) {
                // What is left of the file is what was left out.
                Some(excluded) => {
                    let left: Vec<GroupKey> = excluded.iter().copied().collect();
                    self.known_groups.insert(path.clone(), left);
                }
                None => {
                    self.excluded.remove(path);
                    self.known_groups.remove(path);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::Side;
    use webcyclone_plugin_api::texts::Message;

    fn change(path: &str, kind: Kind) -> Change {
        Change {
            path: path.into(),
            in_project: path.into(),
            kind,
        }
    }

    fn difference(old: &str, new: &str) -> Difference {
        let side = |text: &str| Side::bytes("a.txt", Message::new("x"), text.as_bytes());
        Difference::new(side(old), side(new))
    }

    /// GIT-2: changes are chosen and untracked files are not, until the user says otherwise.
    #[test]
    fn git2_changes_are_chosen_and_untracked_files_are_not() {
        let mut choice = Choice::default();
        let modified = change("a.txt", Kind::Modified);
        let new = change("b.txt", Kind::Untracked);
        assert_eq!(choice.check(&modified, false), Check::Checked);
        assert_eq!(choice.check(&new, false), Check::Unchecked);
        choice.set(&modified, false);
        choice.set(&new, true);
        assert_eq!(choice.check(&modified, false), Check::Unchecked);
        assert_eq!(choice.check(&new, false), Check::Checked);
        // A merge waits: git commits every change of the repository.
        assert_eq!(choice.check(&modified, true), Check::Checked);
        assert_eq!(choice.check(&new, true), Check::Checked);
    }

    /// GIT-2: a group is known by its lines, so the choice lives through another reading of the difference
    /// while the group is there; two groups with the same lines are two groups.
    #[test]
    fn git2_a_group_keeps_its_choice_while_it_is_there() {
        let before = difference("a\nb\nc\nd\ne\nf\ng\nh\n", "A\nb\nc\nd\nE\nf\ng\nH\n");
        let keys = group_keys(&before);
        assert_eq!(keys.len(), 3);
        let mut choice = Choice::default();
        let file = change("a.txt", Kind::Modified);
        choice.set_group(&file, &keys, keys[1], false);
        assert_eq!(choice.check(&file, false), Check::Partial);
        assert!(choice.group_chosen(&file, keys[0], false));
        assert!(!choice.group_chosen(&file, keys[1], false));
        // A new group above: the left-out one is still left out.
        let after = difference("a\nb\nc\nd\ne\nf\ng\nh\n", "A\nB\nc\nd\nE\nf\ng\nH\n");
        let now = group_keys(&after);
        choice.seen_groups("a.txt", &now);
        let e = now.iter().position(|key| *key == keys[1]).unwrap();
        assert!(!choice.group_chosen(&file, now[e], false));
        assert_eq!(choice.check(&file, false), Check::Partial);
        // Gone: forgotten, so it is chosen when it comes again.
        let gone = difference("a\nb\nc\nd\ne\nf\ng\nh\n", "A\nb\nc\nd\ne\nf\ng\nH\n");
        choice.seen_groups("a.txt", &group_keys(&gone));
        assert_eq!(choice.check(&file, false), Check::Checked);
        assert!(choice.excluded_groups("a.txt").is_empty(), "forgotten");
        choice.seen_groups("a.txt", &keys);
        assert!(choice.group_chosen(&file, keys[1], false), "chosen again");
        let twice = group_keys(&difference("x\ny\nx\n", "z\ny\nz\n"));
        assert_eq!(twice.len(), 2);
        assert_ne!(twice[0], twice[1]);
    }

    /// GIT-2: the file follows its groups: all left out — the file is; one put in — the file is partly.
    #[test]
    fn git2_a_file_is_checked_partly_by_its_groups() {
        let keys = group_keys(&difference("a\nb\nc\nd\n", "A\nb\nc\nD\n"));
        let mut choice = Choice::default();
        let file = change("a.txt", Kind::Modified);
        choice.set_group(&file, &keys, keys[0], false);
        choice.set_group(&file, &keys, keys[1], false);
        assert_eq!(choice.check(&file, false), Check::Unchecked);
        // The file is out: a group that comes later is out too.
        let more = group_keys(&difference("a\nb\nc\nd\n", "A\nB\nc\nD\n"));
        choice.seen_groups("a.txt", &more);
        assert_eq!(choice.check(&file, false), Check::Unchecked, "a new group");
        choice.seen_groups("a.txt", &keys);
        choice.set_group(&file, &keys, keys[1], true);
        assert_eq!(choice.check(&file, false), Check::Partial);
        assert_eq!(choice.excluded_groups("a.txt"), BTreeSet::from([keys[0]]));
        choice.set(&file, true);
        assert_eq!(choice.check(&file, false), Check::Checked);
        // An untracked file has one group: it is the file.
        let new = change("n.txt", Kind::Untracked);
        let one = group_keys(&difference("", "n\n"));
        choice.set_group(&new, &one, one[0], true);
        assert_eq!(choice.check(&new, false), Check::Checked);
    }
}

//! What the user chose for the next commit (GIT-2): files, and in a file the groups of changed lines of its
//! difference against HEAD. No GPUI.
//!
//! The changes of the repository are chosen unless the user left them out; untracked files are not chosen
//! unless the user put them in (the task of step 6). A group is known by its lines — the ones that go and the
//! ones that come, and how many such groups are before it in the file — and by its place in HEAD, so a choice
//! lives through a new reading of the difference as long as the group is there (`docs/decisions/0058`), through
//! an edit of the group (review A, finding 7), and through a commit of the other groups of its file, which moves
//! its place in HEAD (review C, finding 2). Where the choice cannot be told — an edit made one group of a group
//! the user left out and of one he chose — the group is undecided, and the commit waits for the user (review C,
//! finding 9; `docs/decisions/0064`).

use std::{
    collections::{BTreeMap, BTreeSet},
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
};

use super::{Change, Kind};
use crate::diff::Difference;

/// A group of a difference, by its lines. Two groups with the same lines in a file are told apart by how many
/// such are before them. Where the group is in HEAD (its old lines, which do not move while the user edits)
/// says which group took the place of one that is gone, as when the user edits a group he left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroupKey {
    lines: u64,
    nth: u32,
    /// The lines of the old side, the end not included.
    old_start: u32,
    old_end: u32,
}

impl GroupKey {
    /// Whether two groups are at the same place of the old side: their old lines overlap or touch. Two groups
    /// of one difference never do, an unchanged line is between them.
    fn meets(&self, other: &Self) -> bool {
        self.old_start <= other.old_end && other.old_start <= self.old_end
    }
}

/// Whether a group of the difference now is in the commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolved {
    In,
    Out,
    /// It took the place of a group the user left out and of one he chose, or of a group that was undecided: the
    /// user chooses it again, and the commit waits until he has.
    Undecided,
}

/// What the groups of a file, `now` in their order, are in the commit, by what the groups known before were:
///
/// 1. the same group (lines, number, place) — what it was;
/// 2. a group with the same lines at another place — the group moved, as when HEAD changed above it: what it was;
/// 3. a group at the place of groups that are gone (their old lines meet) — the user edited them, joined or split
///    them: what they were, if they agree; undecided, if one was in and one out (or one undecided);
/// 4. a new group elsewhere — in, as any new change; undecided while a group that was left out is gone without a
///    trace, which it may have become.
pub fn resolve(before: &[(GroupKey, Resolved)], now: &[GroupKey]) -> Vec<Resolved> {
    let state_of = |key: &GroupKey| {
        before
            .iter()
            .find(|(known, _)| known == key)
            .map(|(_, state)| *state)
    };
    let mut resolved: Vec<Option<Resolved>> = now.iter().map(state_of).collect();
    // The groups that are gone, and whether something took their place.
    let mut gone: Vec<(GroupKey, Resolved, bool)> = before
        .iter()
        .filter(|(key, _)| !now.contains(key))
        .map(|(key, state)| (*key, *state, false))
        .collect();
    for (at, key) in now.iter().enumerate() {
        if resolved[at].is_some() {
            continue;
        }
        let moved = gone
            .iter_mut()
            .find(|(old, _, taken)| !*taken && old.lines == key.lines);
        if let Some((_, state, taken)) = moved {
            *taken = true;
            resolved[at] = Some(*state);
        }
    }
    for (at, key) in now.iter().enumerate() {
        if resolved[at].is_some() {
            continue;
        }
        let mut met: Vec<Resolved> = Vec::new();
        for (old, state, taken) in gone.iter_mut() {
            if old.meets(key) {
                *taken = true;
                met.push(*state);
            }
        }
        resolved[at] = match (
            met.contains(&Resolved::Out),
            met.contains(&Resolved::In),
            met.contains(&Resolved::Undecided),
        ) {
            (false, false, false) => None,
            (true, false, false) => Some(Resolved::Out),
            (false, true, false) => Some(Resolved::In),
            _ => Some(Resolved::Undecided),
        };
    }
    let lost = gone
        .iter()
        .any(|(_, state, taken)| !*taken && *state != Resolved::In);
    resolved
        .into_iter()
        .map(|state| {
            state.unwrap_or(match lost {
                true => Resolved::Undecided,
                false => Resolved::In,
            })
        })
        .collect()
}

/// The keys of the groups of a difference, in their order.
pub fn group_keys(difference: &Difference) -> Vec<GroupKey> {
    let groups: Vec<(u64, Range<usize>)> = difference
        .groups()
        .iter()
        .map(|group| {
            let mut hasher = DefaultHasher::new();
            difference.lines(true, group.old.clone()).hash(&mut hasher);
            // Between the two sides: `a` + `bc` is not `ab` + `c`.
            0xff_u8.hash(&mut hasher);
            difference.lines(false, group.new.clone()).hash(&mut hasher);
            (hasher.finish(), group.old.clone())
        })
        .collect();
    keys_of(&groups)
}

/// The keys of groups given by the hash of their lines and their old lines, in their order.
fn keys_of(groups: &[(u64, Range<usize>)]) -> Vec<GroupKey> {
    let mut seen: BTreeMap<u64, u32> = BTreeMap::new();
    let line = |line: usize| u32::try_from(line).unwrap_or(u32::MAX);
    groups
        .iter()
        .map(|(lines, old)| {
            let nth = seen.entry(*lines).or_default();
            let key = GroupKey {
                lines: *lines,
                nth: *nth,
                old_start: line(old.start),
                old_end: line(old.end),
            };
            *nth += 1;
            key
        })
        .collect()
}

/// The keys the groups that were not committed have in the difference against the new HEAD: the commit took
/// the chosen groups of the file, so the old lines of a group below one of them moved by what it added or took
/// away (review C, finding 2). `groups` are the old and the new lines of every group, `chosen` which went.
pub fn after_commit(
    keys: &[GroupKey],
    groups: &[(Range<usize>, Range<usize>)],
    chosen: &[bool],
) -> Vec<GroupKey> {
    let mut shift: isize = 0;
    let mut left = Vec::new();
    for ((key, (old, new)), chosen) in keys.iter().zip(groups).zip(chosen) {
        if *chosen {
            shift += new.len().cast_signed() - old.len().cast_signed();
            continue;
        }
        let start = old.start.saturating_add_signed(shift);
        left.push((key.lines, start..start + old.len()));
    }
    keys_of(&left)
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
    /// The groups of a chosen file that the user is to choose again ([`Resolved::Undecided`]).
    undecided: BTreeMap<String, BTreeSet<GroupKey>>,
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
        if self.undecided.contains_key(path) {
            return Check::Partial;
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
        self.undecided.remove(path);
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

    /// What the groups known of a file were: for [`resolve`].
    pub fn before(&self, path: &str) -> Vec<(GroupKey, Resolved)> {
        let excluded = self.excluded_groups.get(path);
        let undecided = self.undecided.get(path);
        let mut before: Vec<(GroupKey, Resolved)> = Vec::new();
        let known = self.known_groups.get(path).into_iter().flatten();
        let all = known
            .chain(excluded.into_iter().flatten())
            .chain(undecided.into_iter().flatten());
        for key in all {
            if before.iter().any(|(known, _)| known == key) {
                continue;
            }
            let state = match (
                undecided.is_some_and(|undecided| undecided.contains(key)),
                excluded.is_some_and(|excluded| excluded.contains(key)),
            ) {
                (true, _) => Resolved::Undecided,
                (false, true) => Resolved::Out,
                (false, false) => Resolved::In,
            };
            before.push((*key, state));
        }
        before
    }

    /// The groups the difference of a file has now: each keeps what the user chose for the group it is, or whose
    /// place it took ([`resolve`]); a group of a left-out one and a chosen one is undecided.
    pub fn seen_groups(&mut self, path: &str, keys: &[GroupKey]) {
        let has_choice =
            self.excluded_groups.contains_key(path) || self.undecided.contains_key(path);
        if has_choice {
            let resolved = resolve(&self.before(path), keys);
            let with = |wanted: Resolved| -> BTreeSet<GroupKey> {
                let pairs = keys.iter().zip(&resolved);
                pairs
                    .filter_map(|(key, state)| (*state == wanted).then_some(*key))
                    .collect()
            };
            let (excluded, undecided) = (with(Resolved::Out), with(Resolved::Undecided));
            match excluded.is_empty() {
                true => self.excluded_groups.remove(path),
                false => self.excluded_groups.insert(path.to_owned(), excluded),
            };
            match undecided.is_empty() {
                true => self.undecided.remove(path),
                false => self.undecided.insert(path.to_owned(), undecided),
            };
        }
        self.known_groups.insert(path.to_owned(), keys.to_vec());
    }

    /// Whether a group of a file is in the commit; an undecided one is not, until the user chooses it.
    pub fn group_chosen(&self, change: &Change, key: GroupKey, locked: bool) -> bool {
        match self.check(change, locked) {
            Check::Unchecked => false,
            Check::Checked => true,
            Check::Partial => {
                let path = &change.in_project;
                let out = self.excluded_groups.get(path);
                let undecided = self.undecided.get(path);
                !out.is_some_and(|out| out.contains(&key))
                    && !undecided.is_some_and(|undecided| undecided.contains(&key))
            }
        }
    }

    /// Puts a group of a file in or leaves it out; `keys` are all the groups of the file now. A file whose
    /// groups are all left out is left out; one of an untracked file, which has one group, is the file. The user
    /// decided the group: it is not undecided any more.
    pub fn set_group(&mut self, change: &Change, keys: &[GroupKey], key: GroupKey, chosen: bool) {
        let path = change.in_project.clone();
        self.known_groups.insert(path.clone(), keys.to_vec());
        if change.kind == Kind::Untracked || keys.len() <= 1 {
            return self.set(change, chosen);
        }
        let undecided = self.undecided.remove(&path).unwrap_or_default();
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
        let undecided: BTreeSet<GroupKey> = undecided
            .into_iter()
            .filter(|other| *other != key && keys.contains(other))
            .collect();
        if !undecided.is_empty() {
            self.undecided.insert(path.clone(), undecided);
        }
        self.excluded.remove(&path);
        if keys.iter().all(|known| excluded.contains(known)) {
            self.excluded_groups.remove(&path);
            self.undecided.remove(&path);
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

    /// The groups of a file the user is to choose again.
    pub fn undecided_groups(&self, path: &str) -> BTreeSet<GroupKey> {
        self.undecided.get(path).cloned().unwrap_or_default()
    }

    /// A commit took these files: what was chosen of them is forgotten, and the groups that were left out of
    /// a file stay left out, as the rest of its changes. `left` has, for a file committed in part, the keys of
    /// its groups that were not, in the difference against the new HEAD ([`after_commit`]).
    pub fn committed(&mut self, paths: &[String], left: &BTreeMap<String, Vec<GroupKey>>) {
        for path in paths {
            self.included.remove(path);
            self.undecided.remove(path);
            match (self.excluded_groups.get(path), left.get(path)) {
                // What is left of the file is what was left out, at its place in the new HEAD.
                (Some(_), Some(left)) => {
                    self.excluded_groups
                        .insert(path.clone(), left.iter().copied().collect());
                    self.known_groups.insert(path.clone(), left.clone());
                }
                (Some(excluded), None) => {
                    let left: Vec<GroupKey> = excluded.iter().copied().collect();
                    self.known_groups.insert(path.clone(), left);
                }
                (None, _) => {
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
    use std::collections::BTreeMap;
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

    /// GIT-2 (review A, finding 7): a group the user left out and then edited — another insertion, a changed
    /// line — is still left out, in the window and in the commit; a group elsewhere is not.
    #[test]
    fn git2_a_group_left_out_stays_out_when_it_is_edited() {
        let base = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n";
        let before = difference(base, "1\ndebug\n2\n3\n4\n5\n6\n7\nFIX\n9\n10\n");
        let keys = group_keys(&before);
        assert_eq!(keys.len(), 2);
        let mut choice = Choice::default();
        let file = change("a.txt", Kind::Modified);
        choice.set_group(&file, &keys, keys[0], false);
        let edited = difference(
            base,
            "1\ndebug(value)\nmore\n2\n3\n4\n5\n6\n7\nFIX\n9\n10\n",
        );
        let now = group_keys(&edited);
        assert_ne!(now[0], keys[0], "the edited group has new lines");
        assert_eq!(
            resolve(&choice.before("a.txt"), &now),
            [Resolved::Out, Resolved::In],
            "the edited debug lines are still out of the commit, the fix is in"
        );
        choice.seen_groups("a.txt", &now);
        assert!(
            !choice.group_chosen(&file, now[0], false),
            "out in the window"
        );
        assert!(choice.group_chosen(&file, now[1], false));
        assert_eq!(choice.check(&file, false), Check::Partial);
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

    /// The groups of a difference with their old and new lines, as the commit has them.
    fn ranges(difference: &Difference) -> Vec<(Range<usize>, Range<usize>)> {
        let groups = difference.groups().iter();
        groups
            .map(|group| (group.old.clone(), group.new.clone()))
            .collect()
    }

    /// The text of HEAD after a commit of the chosen groups of `head` → `work`.
    fn committed_text(head: &str, work: &str, chosen: &[bool]) -> String {
        let difference = difference(head, work);
        let (old, new): (Vec<&str>, Vec<&str>) = (head.lines().collect(), work.lines().collect());
        let mut text: Vec<&str> = Vec::new();
        let mut at = 0;
        for ((old_lines, new_lines), chosen) in ranges(&difference).into_iter().zip(chosen) {
            text.extend(&old[at..old_lines.start]);
            match chosen {
                true => text.extend(&new[new_lines]),
                false => text.extend(&old[old_lines.clone()]),
            }
            at = old_lines.end;
        }
        text.extend(&old[at..]);
        text.iter().map(|line| format!("{line}\n")).collect()
    }

    /// GIT-2 (review C, finding 2, docs/decisions/0064): a group left out — an insertion, a replacement, a deletion —
    /// stays out after the commit of a group above it that adds lines and moves its place in HEAD, whether the
    /// window knows where it went (`after_commit`) or finds it by its lines; and the edited group stays out too
    /// (review A, finding 7).
    #[test]
    fn git2_a_left_out_group_stays_out_after_a_commit_of_a_group_above_it() {
        let base = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n";
        let above = "A1\nA2\nA3\n";
        for (kind, work) in [
            (
                "an insertion",
                format!("{above}1\n2\n3\n4\n5\n6\n7\n8\ndebug\n9\n10\n"),
            ),
            (
                "a replacement",
                format!("{above}1\n2\n3\n4\n5\n6\n7\nEIGHT\n9\n10\n"),
            ),
            ("a deletion", format!("{above}1\n2\n3\n4\n5\n6\n7\n9\n10\n")),
        ] {
            let file = change("a.txt", Kind::Modified);
            let before = difference(base, &work);
            let keys = group_keys(&before);
            assert_eq!(keys.len(), 2, "{kind}");
            for knows_the_place in [true, false] {
                let mut choice = Choice::default();
                choice.set_group(&file, &keys, keys[1], false);
                let left = match knows_the_place {
                    true => BTreeMap::from([(
                        "a.txt".to_owned(),
                        after_commit(&keys, &ranges(&before), &[true, false]),
                    )]),
                    false => BTreeMap::new(),
                };
                choice.committed(&["a.txt".to_owned()], &left);
                let head = committed_text(base, &work, &[true, false]);
                let now = group_keys(&difference(&head, &work));
                assert_eq!(now.len(), 1, "{kind}");
                choice.seen_groups("a.txt", &now);
                assert!(
                    !choice.group_chosen(&file, now[0], false),
                    "{kind}, the window knows its place: {knows_the_place}: the group left out goes into the next commit"
                );
                assert_eq!(choice.check(&file, false), Check::Unchecked, "{kind}");
            }
        }
    }

    /// GIT-2 (review C, finding 9): where an edit makes one group of a group left out and a chosen one — an insertion
    /// and a replacement, a replacement and a deletion — the group is undecided: not in the commit, and not quietly
    /// out either; the user's choice decides it. Joined groups of one choice keep it, and a split group gives it to
    /// both halves, in and out alike.
    #[test]
    fn git2_a_group_of_a_left_out_and_a_chosen_one_is_undecided_until_the_user_chooses() {
        let base = "1\n2\n3\n4\n5\n6\n7\n";
        let file = change("a.txt", Kind::Modified);
        for (kind, work, joined) in [
            (
                "an insertion and a replacement",
                "1\n2\n3\ndebug\n4\nFIVE\n6\n7\n",
                "1\n2\n3\ndebug\nFOUR\nFIVE\n6\n7\n",
            ),
            (
                "a replacement and a deletion",
                "1\n2\nTHREE\n4\n6\n7\n",
                "1\n2\nTHREE\nFOUR\n6\n7\n",
            ),
        ] {
            let keys = group_keys(&difference(base, work));
            assert_eq!(keys.len(), 2, "{kind}");
            for out in [0, 1] {
                let mut choice = Choice::default();
                choice.set_group(&file, &keys, keys[out], false);
                let now = group_keys(&difference(base, joined));
                assert_eq!(
                    resolve(&choice.before("a.txt"), &now),
                    [Resolved::Undecided],
                    "{kind}, group {out} left out"
                );
                choice.seen_groups("a.txt", &now);
                assert!(!choice.group_chosen(&file, now[0], false), "{kind}: not in");
                assert_eq!(
                    choice.undecided_groups("a.txt"),
                    BTreeSet::from([now[0]]),
                    "{kind}: neither quietly in nor quietly out"
                );
                assert_eq!(choice.check(&file, false), Check::Partial);
                choice.set_group(&file, &now, now[0], true);
                assert!(
                    choice.undecided_groups("a.txt").is_empty(),
                    "the user decided"
                );
                assert!(choice.group_chosen(&file, now[0], false));
            }
        }
        // One choice: joined or split, the choice stays.
        let work = "1\nTWO\n3\nFOUR\n5\nSIX\n7\n";
        let keys = group_keys(&difference(base, work));
        assert_eq!(keys.len(), 3);
        let mut choice = Choice::default();
        choice.set_group(&file, &keys, keys[0], false);
        choice.set_group(&file, &keys, keys[1], false);
        let joined = group_keys(&difference(base, "1\nTWO\nTHREE\nFOUR\n5\nSIX\n7\n"));
        assert_eq!(
            resolve(&choice.before("a.txt"), &joined),
            [Resolved::Out, Resolved::In],
            "two groups left out joined: out; the chosen one: in"
        );
        let mut choice = Choice::default();
        let two = group_keys(&difference(base, "1\nTWO\nTHREE\nFOUR\n5\nSIX\n7\n"));
        choice.set_group(&file, &two, two[0], false);
        let split = group_keys(&difference(base, "1\nTWO\n3\nFOUR\n5\nSIX\n7\n"));
        assert_eq!(
            resolve(&choice.before("a.txt"), &split),
            [Resolved::Out, Resolved::Out, Resolved::In],
            "a group left out, split by an edit: both halves out"
        );
        let mut chosen = Choice::default();
        let two = group_keys(&difference(base, "1\nTWO\nTHREE\nFOUR\n5\nSIX\n7\n"));
        chosen.set_group(&file, &two, two[1], false);
        let split = group_keys(&difference(base, "1\nTWO\n3\nFOUR\n5\nSIX\n7\n"));
        assert_eq!(
            resolve(&chosen.before("a.txt"), &split),
            [Resolved::In, Resolved::In, Resolved::Out],
            "a chosen group, split by an edit: both halves in"
        );
    }
}

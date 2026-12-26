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
//!
//! Of a group some lines may be left out (G5, docs/decisions/0196). They are known by their places in it, so they live as
//! long as the group has the same lines; an edit of it makes the group undecided.

use std::{
    collections::{BTreeMap, BTreeSet},
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
};

use super::{Change, Kind};
use crate::diff::{Difference, Group, Lines};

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
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Resolved {
    In,
    Out,
    /// It is in the commit without these lines (G5).
    Part(Lines),
    /// It took the place of a group the user left out and of one he chose, or of a group that was undecided: the
    /// user chooses it again, and the commit waits until he has.
    Undecided,
}

/// What the groups of a file, `now` in their order, are in the commit, by what the groups known before were:
///
/// 1. the same group (lines, number, place) — what it was;
/// 2. a group with the same lines at another place — the group moved, as when HEAD changed above it: what it was;
/// 3. a group at the place of groups that are gone (their old lines meet) — the user edited them, joined or split
///    them: what they were, if they agree; undecided, if one was in and one out (or one undecided, or in in part);
/// 4. a new group elsewhere — in, as any new change; undecided while a group that was left out is gone without a
///    trace, which it may have become.
pub fn resolve(before: &[(GroupKey, Resolved)], now: &[GroupKey]) -> Vec<Resolved> {
    let state_of = |key: &GroupKey| {
        before
            .iter()
            .find(|(known, _)| known == key)
            .map(|(_, state)| state.clone())
    };
    let mut resolved: Vec<Option<Resolved>> = now.iter().map(state_of).collect();
    // The groups that are gone, and whether something took their place.
    let mut gone: Vec<(GroupKey, Resolved, bool)> = before
        .iter()
        .filter(|(key, _)| !now.contains(key))
        .map(|(key, state)| (*key, state.clone(), false))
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
            resolved[at] = Some(state.clone());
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
                met.push(state.clone());
            }
        }
        let is_mixed = |state: &Resolved| matches!(state, Resolved::Part(_) | Resolved::Undecided);
        resolved[at] = match (
            met.contains(&Resolved::Out),
            met.contains(&Resolved::In),
            met.iter().any(is_mixed),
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
        .exact()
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
    /// Untracked files the user put in, and files of another repository.
    included: BTreeSet<String>,
    /// The groups of a chosen file that are not in the commit as they are: left out, in it in part, or to be chosen again.
    groups: BTreeMap<String, BTreeMap<GroupKey, Resolved>>,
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
        let Some(states) = self.groups.get(path) else {
            return Check::Checked;
        };
        if states.values().any(|state| *state == Resolved::Undecided) {
            return Check::Partial;
        }
        let is_out = |key: &GroupKey| states.get(key) == Some(&Resolved::Out);
        match self.known_groups.get(path) {
            Some(known) if !known.is_empty() && known.iter().all(is_out) => Check::Unchecked,
            Some(known) if known.iter().any(|key| states.contains_key(key)) => Check::Partial,
            Some(_) => Check::Checked,
            None => Check::Partial,
        }
    }

    /// Whether a change of another repository than the one of the window is in the commit: only when the person put it in,
    /// whatever git knows of the file (G51).
    pub fn check_elsewhere(&self, change: &Change) -> Check {
        match self.included.contains(&change.in_project) {
            true => Check::Checked,
            false => Check::Unchecked,
        }
    }

    pub fn set_elsewhere(&mut self, change: &Change, chosen: bool) {
        match chosen {
            true => self.included.insert(change.in_project.clone()),
            false => self.included.remove(&change.in_project),
        };
    }

    /// Puts the change in, all of it, or leaves it out.
    pub fn set(&mut self, change: &Change, chosen: bool) {
        let path = &change.in_project;
        self.groups.remove(path);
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
        let states = self.groups.get(path);
        let known = self.known_groups.get(path).into_iter().flatten();
        let others = states.into_iter().flat_map(BTreeMap::keys);
        let mut before: Vec<(GroupKey, Resolved)> = Vec::new();
        for key in known.chain(others) {
            if before.iter().any(|(known, _)| known == key) {
                continue;
            }
            let state = states.and_then(|states| states.get(key));
            before.push((*key, state.cloned().unwrap_or(Resolved::In)));
        }
        before
    }

    /// The groups the difference of a file has now: each keeps what the user chose for the group it is, or whose
    /// place it took ([`resolve`]); a group of a left-out one and a chosen one is undecided.
    pub fn seen_groups(&mut self, path: &str, keys: &[GroupKey]) {
        if self.groups.contains_key(path) {
            let resolved = resolve(&self.before(path), keys);
            let states = keys.iter().copied().zip(resolved);
            self.put_states(path, states.collect());
        }
        self.known_groups.insert(path.to_owned(), keys.to_vec());
    }

    /// Keeps what the groups of a chosen file are; the ones that are in it need no word.
    fn put_states(&mut self, path: &str, mut states: BTreeMap<GroupKey, Resolved>) {
        states.retain(|_, state| *state != Resolved::In);
        match states.is_empty() {
            true => self.groups.remove(path),
            false => self.groups.insert(path.to_owned(), states),
        };
    }

    /// What a group of a file is in the commit; one that is undecided is not in it, until the user chooses it.
    pub fn group(&self, change: &Change, key: GroupKey, locked: bool) -> Resolved {
        match self.check(change, locked) {
            Check::Unchecked => Resolved::Out,
            Check::Checked => Resolved::In,
            Check::Partial => {
                let states = self.groups.get(&change.in_project);
                let state = states.and_then(|states| states.get(&key));
                state.cloned().unwrap_or(Resolved::In)
            }
        }
    }

    /// Puts a group of a file in or leaves it out; `keys` are all the groups of the file now. A file whose
    /// groups are all left out is left out; one of an untracked file, which has one group, is the file. The user
    /// decided the group: it is not undecided any more.
    pub fn set_group(&mut self, change: &Change, keys: &[GroupKey], key: GroupKey, chosen: bool) {
        let state = match chosen {
            true => Resolved::In,
            false => Resolved::Out,
        };
        self.decide(change, keys, key, state);
    }

    /// Puts lines of a group in or leaves them out (G5). Of a group that is undecided only what is put in is in: the
    /// others wait for the person as they are shown, not chosen.
    pub fn set_lines(
        &mut self,
        change: &Change,
        keys: &[GroupKey],
        (key, group): (GroupKey, &Group),
        lines: &Lines,
        chosen: bool,
    ) {
        let all = Lines::of(group);
        let mut left_out = match self.group(change, key, false) {
            Resolved::In => Lines::default(),
            Resolved::Out | Resolved::Undecided => all.clone(),
            Resolved::Part(left_out) => left_out,
        };
        match chosen {
            true => left_out.leave(lines),
            false => left_out.join(lines),
        }
        let state = match (left_out.is_empty(), left_out.has(&all)) {
            (true, _) => Resolved::In,
            (false, true) => Resolved::Out,
            (false, false) => Resolved::Part(left_out),
        };
        self.decide(change, keys, key, state);
    }

    fn decide(&mut self, change: &Change, keys: &[GroupKey], key: GroupKey, state: Resolved) {
        let path = change.in_project.clone();
        self.known_groups.insert(path.clone(), keys.to_vec());
        let is_whole = !matches!(state, Resolved::Part(_));
        if change.kind == Kind::Untracked || is_whole && keys.len() <= 1 {
            return self.set(change, state == Resolved::In);
        }
        let mut states: BTreeMap<GroupKey, Resolved> = match self.check(change, false) {
            Check::Unchecked => keys.iter().map(|key| (*key, Resolved::Out)).collect(),
            Check::Checked => BTreeMap::new(),
            Check::Partial => self.groups.get(&path).cloned().unwrap_or_default(),
        };
        states.retain(|known, _| keys.contains(known));
        states.insert(key, state);
        self.excluded.remove(&path);
        let is_out = |key: &GroupKey| states.get(key) == Some(&Resolved::Out);
        if keys.iter().all(is_out) {
            self.groups.remove(&path);
            self.excluded.insert(path);
        } else {
            self.put_states(&path, states);
        }
    }

    /// The groups of a chosen file that are in this state.
    fn groups_that_are(&self, path: &str, state: &Resolved) -> BTreeSet<GroupKey> {
        let states = self.groups.get(path).into_iter().flatten();
        let found = states.filter(|(_, found)| *found == state);
        found.map(|(key, _)| *key).collect()
    }

    /// The groups left out of a chosen file; empty when the whole file is chosen or it is not chosen.
    pub fn excluded_groups(&self, path: &str) -> BTreeSet<GroupKey> {
        self.groups_that_are(path, &Resolved::Out)
    }

    /// The groups of a file the user is to choose again.
    pub fn undecided_groups(&self, path: &str) -> BTreeSet<GroupKey> {
        self.groups_that_are(path, &Resolved::Undecided)
    }

    /// A commit took all of these files, whatever was left out of them, as the one that ends a merge does.
    pub fn committed_whole(&mut self, paths: &[String]) {
        for path in paths {
            self.included.remove(path);
            self.excluded.remove(path);
            self.groups.remove(path);
            self.known_groups.remove(path);
        }
    }

    /// A commit took these files: what was chosen of them is forgotten, and what was left out of a file stays left out, as
    /// the rest of its changes. `left` has, for a file committed in part, the keys of the groups of its difference against
    /// the new HEAD: all of them are what was left out.
    pub fn committed(&mut self, paths: &[String], left: &BTreeMap<String, Vec<GroupKey>>) {
        for path in paths {
            self.included.remove(path);
            let mut states = self.groups.remove(path).unwrap_or_default();
            states.retain(|_, state| *state != Resolved::Undecided);
            if let Some(left) = left.get(path).filter(|_| !states.is_empty()) {
                states = left.iter().map(|key| (*key, Resolved::Out)).collect();
            }
            if states.is_empty() {
                self.excluded.remove(path);
                self.known_groups.remove(path);
                continue;
            }
            self.known_groups
                .insert(path.clone(), states.keys().copied().collect());
            self.groups.insert(path.clone(), states);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::{Side, Takes};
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

    fn is_in(choice: &Choice, file: &Change, key: GroupKey) -> bool {
        choice.group(file, key, false) == Resolved::In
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
        assert!(is_in(&choice, &file, keys[0]));
        assert!(!is_in(&choice, &file, keys[1]));
        // A new group above: the left-out one is still left out.
        let after = difference("a\nb\nc\nd\ne\nf\ng\nh\n", "A\nB\nc\nd\nE\nf\ng\nH\n");
        let now = group_keys(&after);
        choice.seen_groups("a.txt", &now);
        let e = now.iter().position(|key| *key == keys[1]).unwrap();
        assert!(!is_in(&choice, &file, now[e]));
        assert_eq!(choice.check(&file, false), Check::Partial);
        // Gone: forgotten, so it is chosen when it comes again.
        let gone = difference("a\nb\nc\nd\ne\nf\ng\nh\n", "A\nb\nc\nd\ne\nf\ng\nH\n");
        choice.seen_groups("a.txt", &group_keys(&gone));
        assert_eq!(choice.check(&file, false), Check::Checked);
        assert!(choice.excluded_groups("a.txt").is_empty(), "forgotten");
        choice.seen_groups("a.txt", &keys);
        assert!(is_in(&choice, &file, keys[1]), "chosen again");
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
        assert!(!is_in(&choice, &file, now[0]), "out in the window");
        assert!(is_in(&choice, &file, now[1]));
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
        // The file is out: a group that comes later is out too, also one with nothing to do with the others, which is the
        // first here: after the other one there would be a group beside it that was out.
        for more in ["A\nb\nnew\nc\nD\n", "A\nB\nc\nD\n"] {
            let more = group_keys(&difference("a\nb\nc\nd\n", more));
            choice.seen_groups("a.txt", &more);
            assert_eq!(choice.check(&file, false), Check::Unchecked, "a new group");
        }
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

    /// The keys of the groups against HEAD after a commit of what is taken of `head` → `work`, as the commit counts them.
    fn after_commit(head: &str, work: &str, takes: &[Takes]) -> Vec<GroupKey> {
        let text = difference(head, work).partial(takes);
        let text = String::from_utf8(text).unwrap();
        group_keys(&difference(&text, work))
    }

    /// GIT-2 (review C, finding 2, docs/decisions/0064): a group left out — an insertion, a replacement, a deletion —
    /// stays out after the commit of a group above it that adds lines and moves its place in HEAD, whether the
    /// window knows where it went or finds it by its lines; and the edited group stays out too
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
                        after_commit(base, &work, &[Takes::All, Takes::Nothing]),
                    )]),
                    false => BTreeMap::new(),
                };
                choice.committed(&["a.txt".to_owned()], &left);
                let now = after_commit(base, &work, &[Takes::All, Takes::Nothing]);
                assert_eq!(now.len(), 1, "{kind}");
                choice.seen_groups("a.txt", &now);
                assert!(
                    !is_in(&choice, &file, now[0]),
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
                assert!(!is_in(&choice, &file, now[0]), "{kind}: not in");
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
                assert!(is_in(&choice, &file, now[0]));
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

    /// GIT-2 (review C, finding 9): a new group elsewhere may be what a group that is gone became. When that one was not
    /// wholly in the commit, the person says what the new one is; and what is chosen in a file knows only its groups.
    #[test]
    fn git2_a_new_group_is_undecided_while_a_left_out_one_is_lost() {
        let base = "1\n2\n3\n4\n5\n6\n7\n8\n9\n";
        let of = |work: &str| group_keys(&difference(base, work));
        let lost = of("1\ndebug\n2\n3\n4\n5\n6\n7\n8\n9\n");
        let now = of("1\n2\n3\n4\n5\n6\n7\n8\nother\n9\n");
        for (was, is) in [
            (Resolved::Out, Resolved::Undecided),
            (Resolved::Part(lines(&[], &[0])), Resolved::Undecided),
            (Resolved::Undecided, Resolved::Undecided),
            (Resolved::In, Resolved::In),
        ] {
            assert_eq!(resolve(&[(lost[0], was.clone())], &now), [is], "{was:?}");
        }

        let keys = of("ONE\n2\n3\nFOUR\n5\n6\nSEVEN\n8\n9\n");
        let file = change("a.txt", Kind::Modified);
        let mut choice = Choice::default();
        choice.set_group(&file, &keys, keys[0], false);
        choice.set_group(&file, &keys, keys[1], false);
        // The first one is gone, and the flag of a new one is pressed at once.
        let now = of("1\n2\n3\nFOUR\n5\n6\nSEVEN\n8\nNINE\n");
        assert_eq!(now.len(), 3);
        choice.set_group(&file, &now, now[2], false);
        assert_eq!(
            choice.excluded_groups("a.txt"),
            BTreeSet::from([now[0], now[2]])
        );
    }

    /// GIT-2: what the person had still to decide is forgotten with the commit that took the file.
    #[test]
    fn git2_an_undecided_group_is_forgotten_after_the_commit() {
        let base = "1\n2\n3\n4\n5\n";
        let keys = group_keys(&difference(base, "1\nTWO\n3\nFOUR\n5\n"));
        let file = change("a.txt", Kind::Modified);
        let mut choice = Choice::default();
        choice.set_group(&file, &keys, keys[0], false);
        let joined = group_keys(&difference(base, "1\nTWO\nTHREE\nFOUR\n5\n"));
        choice.seen_groups("a.txt", &joined);
        assert_eq!(choice.undecided_groups("a.txt").len(), 1);
        choice.committed(&["a.txt".to_owned()], &BTreeMap::new());
        assert!(choice.undecided_groups("a.txt").is_empty());
        assert_eq!(choice.check(&file, false), Check::Checked);
    }

    fn lines(old: &[usize], new: &[usize]) -> Lines {
        Lines {
            old: old.iter().copied().collect(),
            new: new.iter().copied().collect(),
        }
    }

    /// G5, GT-26: lines of a group are left out and put in; the group is partly in the commit, and so is its file. With all
    /// its lines it is in, with none it is out, and a file of such groups only is out too.
    #[test]
    fn g5_gt26_lines_of_a_group_are_chosen() {
        let difference = difference("a\nb\nc\nd\ne\n", "A\nB\nc\nd\nE\n");
        let keys = group_keys(&difference);
        let group = &difference.groups()[0];
        let file = change("a.txt", Kind::Modified);
        let mut choice = Choice::default();
        let first = lines(&[0], &[0]);
        choice.set_lines(&file, &keys, (keys[0], group), &first, false);
        let state = choice.group(&file, keys[0], false);
        assert_eq!(state, Resolved::Part(first.clone()));
        assert_eq!(choice.check(&file, false), Check::Partial);
        assert!(is_in(&choice, &file, keys[1]));
        assert!(choice.excluded_groups("a.txt").is_empty());

        choice.set_lines(&file, &keys, (keys[0], group), &first, true);
        assert_eq!(choice, {
            let mut whole = Choice::default();
            whole.seen_groups("a.txt", &keys);
            whole
        });
        choice.set_lines(&file, &keys, (keys[0], group), &first, false);
        choice.set_lines(&file, &keys, (keys[0], group), &lines(&[1], &[1]), false);
        assert_eq!(choice.group(&file, keys[0], false), Resolved::Out);
        choice.set_group(&file, &keys, keys[1], false);
        assert_eq!(choice.check(&file, false), Check::Unchecked);

        choice.set_lines(&file, &keys, (keys[0], group), &lines(&[], &[1]), true);
        let left = lines(&[0, 1], &[0]);
        assert_eq!(choice.group(&file, keys[0], false), Resolved::Part(left));
        assert_eq!(
            choice.group(&file, keys[1], false),
            Resolved::Out,
            "the others of a file that was out stay out"
        );
        assert_eq!(choice.group(&file, keys[0], true), Resolved::In, "a merge");
    }

    /// G5: the only group of a file is chosen by lines too.
    #[test]
    fn g5_gt26_lines_of_the_only_group_of_a_file() {
        let difference = difference("a\nb\n", "A\nB\n");
        let keys = group_keys(&difference);
        let of = (keys[0], &difference.groups()[0]);
        let file = change("a.txt", Kind::Modified);
        let mut choice = Choice::default();
        choice.set(&file, false);
        choice.set_lines(&file, &keys, of, &lines(&[0], &[0]), true);
        assert_eq!(choice.check(&file, false), Check::Partial);
        choice.set_lines(&file, &keys, of, &lines(&[0], &[0]), false);
        assert_eq!(choice.check(&file, false), Check::Unchecked);
        choice.set_lines(&file, &keys, of, &Lines::of(of.1), true);
        assert_eq!(choice.check(&file, false), Check::Checked);
    }

    /// G5: the lines that are left out stay so while the group is there, wherever it moves; an edit of the group asks the
    /// person again, and a line put in then is the only one.
    #[test]
    fn g5_gt26_a_group_taken_in_part_and_edited_is_undecided() {
        let base = "1\n2\n3\n4\n5\n6\n";
        let file = change("a.txt", Kind::Modified);
        let before = difference(base, "1\n2\n3\nfour\nfive\n6\n");
        let keys = group_keys(&before);
        let mut choice = Choice::default();
        let left_out = lines(&[1], &[1]);
        let of = (keys[0], &before.groups()[0]);
        choice.set_lines(&file, &keys, of, &left_out, false);

        let above = group_keys(&difference(base, "ONE\n2\n3\nfour\nfive\n6\n"));
        choice.seen_groups("a.txt", &above);
        assert_eq!(
            choice.group(&file, above[1], false),
            Resolved::Part(left_out.clone())
        );
        let moved = group_keys(&difference(
            &format!("0\n{base}"),
            "0\n1\n2\n3\nfour\nfive\n6\n",
        ));
        assert_ne!(moved[0], keys[0]);
        choice.seen_groups("a.txt", &moved);
        assert_eq!(
            choice.group(&file, moved[0], false),
            Resolved::Part(left_out)
        );

        let edited = difference(&format!("0\n{base}"), "0\n1\n2\n3\nFOUR\nfive\n6\n");
        let now = group_keys(&edited);
        choice.seen_groups("a.txt", &now);
        assert_eq!(choice.group(&file, now[0], false), Resolved::Undecided);
        assert_eq!(choice.undecided_groups("a.txt"), BTreeSet::from([now[0]]));
        let of = (now[0], &edited.groups()[0]);
        choice.set_lines(&file, &now, of, &lines(&[0], &[0]), true);
        assert_eq!(
            choice.group(&file, now[0], false),
            Resolved::Part(lines(&[1], &[1]))
        );
    }

    /// G5: after the commit of a part of a group the rest of it is left out of the next one.
    #[test]
    fn g5_gt26_the_rest_of_a_group_stays_out_after_the_commit() {
        let (head, work) = ("a\nb\nc\nd\n", "A\nB\nc\nD\n");
        let before = difference(head, work);
        let keys = group_keys(&before);
        let file = change("a.txt", Kind::Modified);
        let mut choice = Choice::default();
        let left_out = lines(&[0], &[0]);
        let of = (keys[0], &before.groups()[0]);
        choice.set_lines(&file, &keys, of, &left_out, false);
        let left = after_commit(head, work, &[Takes::Without(left_out), Takes::All]);
        assert_eq!(left.len(), 1);
        let left = BTreeMap::from([("a.txt".to_owned(), left)]);
        choice.committed(&["a.txt".to_owned()], &left);
        assert_eq!(choice.check(&file, false), Check::Unchecked);
        let more = group_keys(&difference("a\nB\nc\nD\n", "A\nB\nc\nDD\n"));
        choice.seen_groups("a.txt", &more);
        assert_eq!(choice.group(&file, more[0], false), Resolved::Out);
        assert!(is_in(&choice, &file, more[1]), "a new change");
        choice.committed(
            &["a.txt".to_owned()],
            &BTreeMap::from([("a.txt".to_owned(), Vec::new())]),
        );
        assert_eq!(
            choice.check(&file, false),
            Check::Checked,
            "nothing is left"
        );
    }
}

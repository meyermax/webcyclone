//! The conversations of a review at the lines of its files (G29, GT-185, docs/decisions/0200): the page of the review gives
//! what the server said last ([`super::ReviewState::keep_talk`]), and a tab of a difference between the commits of the
//! review shows the ones of its file.

use super::{
    Project,
    detail::{Conversation, Entry, Line, LineKind, Lines, Revisions, Spot},
};
use crate::diff::{DiffKey, Group, Revision};

/// What was said at the lines of a review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Talk {
    pub project: Project,
    pub number: u64,
    /// The commits that the differences of it are between.
    pub revisions: Revisions,
    /// In the order of the timeline.
    pub conversations: Vec<Conversation>,
}

/// Lines of one side of a file, from zero, the last one too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chosen {
    pub old: bool,
    pub first: usize,
    pub last: usize,
}

impl Talk {
    /// The conversations of a timeline that are at lines of these commits. The line of one that was written on commits that
    /// changed since is another line now: only the page has it.
    pub fn of(project: &Project, number: u64, revisions: &Revisions, timeline: &[Entry]) -> Self {
        let conversations = timeline.iter().filter_map(|entry| match entry {
            Entry::Conversation(one) => Some(one),
            _ => None,
        });
        let is_here = |one: &&Conversation| {
            let spot = one.spot.as_ref();
            spot.is_some_and(|spot| {
                spot.revisions.head == revisions.head && line_of(spot).is_some()
            })
        };
        Self {
            project: project.clone(),
            number,
            revisions: revisions.clone(),
            conversations: conversations.filter(is_here).cloned().collect(),
        }
    }

    /// Whether the difference is one of a file of the whole review. The one of a single commit has other lines.
    pub fn is_about(&self, key: &DiffKey) -> bool {
        let is =
            |revision: &Revision, id: &str| matches!(revision, Revision::Commit(own) if own == id);
        is(&key.old, &self.revisions.base) && is(&key.new, &self.revisions.head)
    }

    /// The conversations of a file, each with the side and the line it stands under.
    pub fn of_the_file<'a>(
        &'a self,
        key: &'a DiffKey,
    ) -> impl Iterator<Item = (&'a Conversation, bool, usize)> {
        self.conversations.iter().filter_map(|one| {
            let spot = one.spot.as_ref()?;
            let (old, line) = line_of(spot)?;
            let is_here = match old {
                true => spot.old_path == key.old_path() || spot.path == key.path,
                false => spot.path == key.path,
            };
            is_here.then_some((one, old, line))
        })
    }

    /// The place of a new conversation, as a server wants it: each line as both sides count it. `groups`: what git has
    /// between the two texts.
    pub fn lines(&self, key: &DiffKey, chosen: Chosen, groups: &[Group]) -> Lines {
        let at = |line| line_at(groups, chosen.old, line);
        Lines {
            path: key.path.clone(),
            old_path: key.old_path().to_owned(),
            first: at(chosen.first),
            last: at(chosen.last),
            revisions: self.revisions.clone(),
        }
    }
}

/// The side and the line of a spot: a line that both sides have is the one of the new side.
fn line_of(spot: &Spot) -> Option<(bool, usize)> {
    match (spot.new_line, spot.old_line) {
        (Some(line), _) => Some((false, line)),
        (None, Some(line)) => Some((true, line)),
        (None, None) => None,
    }
}

/// A line of a side as both sides count it: one that goes is before the lines that come in its group, one that comes is
/// after the ones that go.
fn line_at(groups: &[Group], old: bool, line: usize) -> Line {
    // How many lines more the new side has before it.
    let (mut in_old, mut in_new) = (0, 0);
    for group in groups {
        let lines = if old { &group.old } else { &group.new };
        if lines.contains(&line) {
            return match old {
                true => Line {
                    old: line,
                    new: group.new.start,
                    kind: LineKind::Removed,
                },
                false => Line {
                    old: group.old.end,
                    new: line,
                    kind: LineKind::Added,
                },
            };
        }
        if lines.start > line {
            break;
        }
        (in_old, in_new) = (group.old.end, group.new.end);
    }
    let (old, new) = match old {
        true => (line, in_new + (line - in_old)),
        false => (in_old + (line - in_new), line),
    };
    Line {
        old,
        new,
        kind: LineKind::Same,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::{accounts::Account, detail::Note, model::Person};
    use webcyclone_plugin_api::hosting::Kind;

    fn project() -> Project {
        Project {
            account: Account {
                kind: Kind::GitLab,
                address: "http://localhost".into(),
                person: Person::default(),
            },
            path: "team/shop".into(),
        }
    }

    fn revisions(head: &str) -> Revisions {
        Revisions {
            base: "b".into(),
            start: "s".into(),
            head: head.into(),
        }
    }

    fn conversation(id: &str, spot: Option<Spot>) -> Entry {
        let note = Note {
            id: 1,
            author: Person::default(),
            body: "Why?".into(),
            created: 0,
            is_edited: false,
            is_draft: false,
            reactions: Vec::new(),
        };
        Entry::Conversation(Conversation {
            id: id.into(),
            notes: vec![note],
            spot,
            is_resolved: Some(false),
        })
    }

    fn spot(path: &str, old_line: Option<usize>, new_line: Option<usize>, head: &str) -> Spot {
        Spot {
            path: path.into(),
            old_path: "old.ts".into(),
            old_line,
            new_line,
            revisions: revisions(head),
        }
    }

    /// GT-185: at the lines are the conversations of these commits; the ones of the whole review and of older commits are on
    /// the page only.
    #[test]
    fn g29_gt185_the_conversations_at_the_lines() {
        let timeline = [
            conversation("new", Some(spot("a.ts", None, Some(4), "h"))),
            conversation("both", Some(spot("a.ts", Some(1), Some(2), "h"))),
            conversation("old", Some(spot("a.ts", Some(7), None, "h"))),
            conversation("other", Some(spot("b.ts", None, Some(1), "h"))),
            conversation("outdated", Some(spot("a.ts", None, Some(1), "before"))),
            conversation("file", Some(spot("a.ts", None, None, "h"))),
            conversation("review", None),
        ];
        let talk = Talk::of(&project(), 12, &revisions("h"), &timeline);
        let key = DiffKey::between("b", "h", "a.ts", Some("old.ts".into()));
        assert!(talk.is_about(&key));
        assert!(!talk.is_about(&DiffKey::between("b", "x", "a.ts", None)));
        let of_the_file = talk.of_the_file(&key);
        let of_the_file = of_the_file.map(|(one, old, line)| (one.id.as_str(), old, line));
        assert_eq!(
            of_the_file.collect::<Vec<_>>(),
            [("new", false, 4), ("both", false, 2), ("old", true, 7)]
        );
        assert_eq!(talk.conversations.len(), 4);
    }

    /// GT-185: a server finds a line by both of its numbers.
    #[test]
    fn g29_gt185_a_line_as_both_sides_count_it() {
        // Two lines go and three come after the second one; then one goes.
        let groups = [
            Group {
                old: 2..4,
                new: 2..5,
            },
            Group {
                old: 6..7,
                new: 7..7,
            },
        ];
        let at = |old, line| {
            let line = line_at(&groups, old, line);
            (line.old, line.new, line.kind)
        };
        assert_eq!(at(false, 1), (1, 1, LineKind::Same));
        assert_eq!(at(true, 3), (3, 2, LineKind::Removed));
        assert_eq!(at(false, 4), (4, 4, LineKind::Added));
        assert_eq!(at(true, 5), (5, 6, LineKind::Same));
        assert_eq!(at(false, 6), (5, 6, LineKind::Same));
        assert_eq!(at(true, 6), (6, 7, LineKind::Removed));
        assert_eq!(at(false, 7), (7, 7, LineKind::Same));

        let talk = Talk::of(&project(), 12, &revisions("h"), &[]);
        let key = DiffKey::between("b", "h", "a.ts", None);
        let chosen = Chosen {
            old: false,
            first: 1,
            last: 4,
        };
        let lines = talk.lines(&key, chosen, &groups);
        assert_eq!(
            (lines.first.kind, lines.last.kind),
            (LineKind::Same, LineKind::Added)
        );
        assert_eq!(
            (lines.path.as_str(), lines.old_path.as_str()),
            ("a.ts", "a.ts")
        );
        assert_eq!(lines.revisions, revisions("h"));
    }
}

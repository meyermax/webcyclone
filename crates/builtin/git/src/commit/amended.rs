//! What Amend takes of the commits there are (G38, GT-47, docs/decisions/0196).
//!
//! The last commit: while Amend is on its files are a section of the window with a flag each. One without a flag is in the
//! new commit as it was before the last one; on the disk nothing changes, so its change is there to commit again.
//!
//! An earlier commit is not rewritten: a commit is made that git joins with it at the next `git rebase --autosquash`, a
//! `fixup!` with what is chosen, or an `amend!` when the message is another one too.

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    errors::ApiError,
    manifest::Contribution,
    pick_lists::{PickAnchor, PickItem, PickList},
    search::CommandTarget,
    texts::Label,
    values::ValueKind,
};

use super::{
    Change, Check, Commit, Kind, Row, RowKind, Section, State,
    commands::{IN_THE_COMMIT_TAB, text},
};
use crate::{
    Git,
    log::{ChangeKind, details::changed_files},
    repository::{Read, ReadError},
    run::{Access, GitRun},
};

/// Amend an Earlier Commit…, and the answer of its list.
pub const CHOOSE: &str = "git.amend-earlier";
pub const AMEND_THIS: &str = "git.amend-this";
const LIST: &str = "git.commits-to-amend";
const COMMIT: &str = "commit";

/// The files of a bigger commit are not shown: nobody goes through so many flags.
const MOST_FILES: usize = 2_000;
/// How many commits the list has.
const COMMITS: &str = "30";

/// An earlier commit that the next one joins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Earlier {
    /// The full id and the short one.
    pub id: String,
    pub short: String,
    pub subject: String,
    pub message: String,
}

impl Earlier {
    /// The message of the commit that git joins with this one, for what the field has.
    fn joining(&self, message: &str) -> String {
        match message.trim() == self.message.trim() {
            true => format!("fixup! {}", self.subject),
            false => format!("amend! {}\n\n{message}", self.subject),
        }
    }
}

/// The files of a commit against its first parent: none for a merge, whose files are of both sides.
pub(crate) fn files_of(repository: &gix::Repository, id: &str) -> Read<Vec<Change>> {
    let object = gix::ObjectId::from_hex(id.as_bytes()).map_err(ReadError::of)?;
    let commit = repository.find_commit(object).map_err(ReadError::of)?;
    let parents: Vec<gix::ObjectId> = commit.parent_ids().map(gix::Id::detach).collect();
    if parents.len() > 1 {
        return Ok(Vec::new());
    }
    let files = changed_files(repository, &commit, parents.first().copied())?;
    if files.len() > MOST_FILES {
        return Ok(Vec::new());
    }
    let changes = files.into_iter().map(|file| Change {
        in_project: file.path.clone(),
        path: file.path,
        kind: match (file.kind, file.old_path) {
            // What a file was copied from stays as it was.
            (ChangeKind::Added | ChangeKind::Copied, _) => Kind::Added,
            (ChangeKind::Deleted, _) => Kind::Deleted,
            (_, Some(from)) => Kind::Renamed { from },
            (_, None) => Kind::Modified,
        },
    });
    Ok(changes.collect())
}

pub(crate) fn contributions() -> Vec<Contribution> {
    vec![
        Command {
            id: CHOOSE.into(),
            title_key: "commands.amend-earlier".into(),
            condition: Some(IN_THE_COMMIT_TAB.into()),
            parameters: Vec::new(),
        }
        .into(),
        Command {
            id: AMEND_THIS.into(),
            title_key: "commands.amend-this".into(),
            condition: None,
            parameters: vec![Parameter {
                name: COMMIT.into(),
                kind: ValueKind::Text,
                required: true,
            }],
        }
        .into(),
        PickList {
            id: LIST.into(),
            title_key: "commit.amend-list.title".into(),
            placeholder_key: Some("commit.amend-list.placeholder".into()),
        }
        .into(),
    ]
}

impl State {
    /// The section with the files of the last commit is there.
    fn shows_the_last_commit(&self) -> bool {
        self.amend && !self.only_message && !self.last_files.is_empty()
    }

    /// Its rows, each with its flag.
    pub(super) fn rows_of_the_last_commit(&self) -> Vec<Row> {
        if !self.shows_the_last_commit() {
            return Vec::new();
        }
        let id = Section::Amended.id();
        let left_out = self.last_files.iter();
        let left_out = left_out.filter(|file| self.amend_without.contains(&file.path));
        let chosen = self.last_files.len() - left_out.count();
        let expanded = !self.collapsed.contains(id);
        let section = Row {
            id: id.to_owned(),
            depth: 0,
            what: RowKind::Section(Section::Amended),
            check: match chosen {
                0 => Check::Unchecked,
                chosen if chosen == self.last_files.len() => Check::Checked,
                _ => Check::Partial,
            },
            expanded,
            files: self.last_files.len(),
            chosen,
        };
        let files = self.last_files.iter().filter(|_| expanded).map(|file| {
            let is_in = !self.amend_without.contains(&file.path);
            Row {
                id: format!("amended:{}", file.path),
                depth: 1,
                what: RowKind::Amended {
                    change: file.clone(),
                },
                check: if is_in {
                    Check::Checked
                } else {
                    Check::Unchecked
                },
                expanded: false,
                files: 1,
                chosen: usize::from(is_in),
            }
        });
        std::iter::once(section).chain(files).collect()
    }

    /// The paths of the repository that the new commit has as they were before the last one.
    pub(super) fn left_out_of_the_amend(&self) -> Vec<String> {
        if !self.shows_the_last_commit() {
            return Vec::new();
        }
        let left_out = self.last_files.iter();
        let left_out = left_out.filter(|file| self.amend_without.contains(&file.path));
        left_out.flat_map(Change::paths).collect()
    }

    /// The message that a commit has: the one of the field, or the one that joins an earlier commit.
    pub(super) fn message_to_commit(&self) -> String {
        let message = self.start.without_hints(&self.message);
        match &self.amend_of {
            Some(earlier) => earlier.joining(&message),
            None => message,
        }
    }
}

impl Commit {
    /// The files of the commit that Amend replaces.
    pub fn set_last_files(&self, files: Vec<Change>) {
        let mut state = self.lock();
        if state.last_files != files {
            state.last_files = files;
            state.amend_without.clear();
            self.changed(state);
        }
    }

    /// Presses the flag of a row of the last commit; `false`: the row is another one.
    pub(super) fn toggle_amended(&self, id: &str) -> bool {
        let mut state = self.lock();
        if let Some(path) = id.strip_prefix("amended:") {
            if !state.amend_without.remove(path) {
                state.amend_without.insert(path.to_owned());
            }
        } else if id == Section::Amended.id() {
            state.amend_without = match state.amend_without.is_empty() {
                true => state.last_files.iter().map(|it| it.path.clone()).collect(),
                false => std::collections::BTreeSet::new(),
            };
        } else {
            return false;
        }
        self.changed(state);
        true
    }

    /// The next commit joins an earlier one; the field gets its message, as with Amend. `None` ends it.
    pub fn amend_earlier(&self, earlier: Option<Earlier>) {
        let mut state = self.lock();
        Self::amend_off(&mut state);
        if let Some(earlier) = &earlier {
            let message = earlier.message.clone();
            if state.is_blank() {
                state.before_amend = Some(state.message.clone());
                state.put_by_amend = Some(message.clone());
                state.message = message;
                state.message_caret = None;
                state.message_version += 1;
            }
        }
        state.amend_of = earlier;
        self.changed(state);
    }
}

impl Git {
    pub(super) async fn amend_command(
        &self,
        command: &str,
        args: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        match command {
            CHOOSE => Some(
                self.host
                    .pick_lists
                    .show(LIST.into(), None, PickAnchor::Center),
            ),
            AMEND_THIS => {
                let commit = text(args, COMMIT).unwrap_or_default();
                Some(self.amend_this(&commit).await)
            }
            _ => None,
        }
    }

    async fn amend_this(&self, commit: &str) -> Result<(), ApiError> {
        let last = self.commit.lock().last_commit.clone();
        if last.is_some_and(|last| last.id == commit) {
            if self.keeps_the_last_commit().await {
                return Ok(());
            }
            self.commit.amend_earlier(None);
            self.commit.set_amend(true);
        } else {
            let found = self.commits(&["-1", "--end-of-options", commit]).await;
            let Some(earlier) = found.into_iter().next() else {
                return self.say("git.amend-no-commit");
            };
            self.commit.amend_earlier(Some(earlier));
        }
        self.commit.ask_for_the_message();
        self.host.tool_windows.show(super::WINDOW.into(), true)
    }

    /// Commits as `git log` tells them; none when it cannot.
    async fn commits(&self, which: &[&str]) -> Vec<Earlier> {
        let Some(target) = self.target() else {
            return Vec::new();
        };
        let format = "--format=%H%x00%h%x00%s%x00%B%x1e";
        let arguments = ["log", "--no-show-signature", format].into_iter();
        let run = GitRun::new(Access::Read, arguments.chain(which.iter().copied()));
        let Ok(output) = self.queue.run(&target, run).await else {
            return Vec::new();
        };
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        let commits = text.split('\u{1e}').filter_map(|record| {
            let mut fields = record.trim_start().splitn(4, '\0');
            Some(Earlier {
                id: fields.next().filter(|id| !id.is_empty())?.to_owned(),
                short: fields.next()?.to_owned(),
                subject: fields.next()?.to_owned(),
                message: fields.next()?.trim_end().to_owned(),
            })
        });
        commits.collect()
    }

    /// The items of the list; `None` for another one.
    pub(crate) async fn amend_items(&self, list: &str) -> Option<Vec<PickItem>> {
        if list != LIST {
            return None;
        }
        let commits = self.commits(&["-n", COMMITS, "--no-merges"]).await;
        let items = commits.into_iter().map(|commit| PickItem {
            label: Label::Data(commit.subject),
            detail: Some(commit.short),
            icon: None,
            group_key: None,
            pinned: false,
            command: CommandTarget {
                command: AMEND_THIS.into(),
                arguments: vec![Argument::new(COMMIT, commit.id)],
            },
        });
        Some(items.collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commit::{LastCommit, tests::change};

    fn amending() -> std::sync::Arc<Commit> {
        let commit = Commit::new();
        commit.set_changes(vec![change("a.ts", Kind::Modified)]);
        commit.set_last_commit(Some(LastCommit {
            id: "abc".into(),
            message: "Fix".into(),
            has_parent: true,
        }));
        let renamed = Kind::Renamed {
            from: "old.ts".into(),
        };
        commit.set_last_files(vec![
            change("b.ts", Kind::Modified),
            change("c.ts", renamed),
        ]);
        commit
    }

    fn ids(commit: &Commit) -> Vec<String> {
        let rows = commit.lock().rows();
        rows.rows.iter().map(|row| row.id.clone()).collect()
    }

    /// G38, GT-47: the files of the last commit are there while it is amended, all chosen; what is left out takes both names
    /// of a renamed file, and is forgotten with another last commit.
    #[test]
    fn g38_gt47_the_files_of_the_last_commit() {
        let commit = amending();
        assert_eq!(ids(&commit), ["section:changes", "file:a.ts"]);
        commit.set_amend(true);
        let amended = ["section:amended", "amended:b.ts", "amended:c.ts"];
        assert_eq!(ids(&commit)[2..], amended);
        assert_eq!(commit.lock().rows().total, 1, "the count is of the changes");
        assert!(commit.plan(false).unwrap().without.is_empty());
        commit.toggle("amended:c.ts");
        let mut without = commit.plan(false).unwrap().without;
        without.sort();
        assert_eq!(without, ["c.ts", "old.ts"]);
        let check = commit.lock().rows().rows[2].check;
        assert_eq!(check, Check::Partial);
        commit.toggle("section:amended");
        assert!(commit.plan(false).unwrap().without.is_empty(), "all again");
        commit.toggle("section:amended");
        assert_eq!(commit.plan(false).unwrap().without.len(), 3);
        commit.set_amend(false);
        commit.set_message("Another".into());
        assert!(commit.plan(false).unwrap().without.is_empty(), "no amend");
        commit.set_last_files(vec![change("d.ts", Kind::Modified)]);
        commit.set_amend(true);
        assert!(commit.plan(false).unwrap().without.is_empty());
        commit.toggle("amended:d.ts");
        assert_eq!(commit.plan(false).unwrap().without, ["d.ts"]);
        // The commit is another one while Amend is on, and has the same file.
        commit.set_last_files(vec![
            change("d.ts", Kind::Modified),
            change("e.ts", Kind::Added),
        ]);
        assert!(commit.plan(false).unwrap().without.is_empty());
    }

    /// GT-57: while only the message of the last commit changes its files are not shown, and all of them stay in it.
    #[test]
    fn g38_gt57_only_the_message_of_the_last_commit() {
        let commit = amending();
        commit.set_amend(true);
        commit.toggle("amended:b.ts");
        assert_eq!(commit.plan(false).unwrap().without, ["b.ts"]);
        assert!(commit.edit_the_last_message());
        assert_eq!(ids(&commit), ["section:changes", "file:a.ts"]);
        assert!(commit.plan(false).unwrap().without.is_empty());
    }

    /// G38, GT-47: a commit that joins an earlier one is a `fixup!` with its message, an `amend!` with another one, and no
    /// amend of the last commit; after it the next one is a commit again.
    #[test]
    fn g38_gt47_a_commit_joins_an_earlier_one() {
        let earlier = Earlier {
            id: "def0".into(),
            short: "def".into(),
            subject: "Parse".into(),
            message: "Parse\n\nWhy".into(),
        };
        let commit = amending();
        commit.set_amend(true);
        commit.amend_earlier(Some(earlier));
        let plan = commit.plan(false).unwrap();
        assert_eq!(
            (plan.message.as_str(), plan.amend.is_none()),
            ("fixup! Parse", true)
        );
        commit.set_message("Parse it\n\nWhy".into());
        let plan = commit.plan(false).unwrap();
        assert_eq!(plan.message, "amend! Parse\n\nParse it\n\nWhy");
        commit.committed(&plan, "123".into(), "amend!".into(), &Default::default());
        assert!(commit.lock().amend_of.is_none());
        assert_eq!(commit.lock().message, "");
    }
}

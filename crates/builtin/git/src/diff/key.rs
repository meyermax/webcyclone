//! What a tab of a difference compares: the key of `native-views.open` (docs/decisions/0052, 0056). One
//! tab for a key: "Show Diff" of the same file again brings its tab to the front.
//!
//! The three cases of stage 3, each a constructor:
//!
//! | Case | Step | Key |
//! | --- | --- | --- |
//! | The working file against HEAD, reverts | 5 | [`DiffKey::working`] |
//! | The index against HEAD | 6 | [`DiffKey::staged`] |
//! | The working file against HEAD, the groups chosen for a commit | 6 | [`DiffKey::for_commit`] |
//! | A file of a commit against the first parent | 8 | [`DiffKey::in_commit`] |
//! | A file of a merge request, between two commits that may be on its server only (G28, docs/decisions/0200) | — | [`DiffKey::between`] |
//! | A file of several selected commits, and of two versions (G10, docs/decisions/0197) | — | [`DiffKey::of_several`], [`DiffKey::of_versions`] |
//! | The working file against the one before a commit (G14, docs/decisions/0197) | — | [`DiffKey::before_against_working`] |
//! | A file as a commit has it, against nothing (G14) | — | [`DiffKey::at`] |
//! | A file of several commits, before they are pushed (G24, docs/decisions/0199) | — | [`DiffKey::of_commits`] |
//! | Two files, in any repository or in none (U49, docs/decisions/0190) | — | [`DiffKey::files`] |
//! | A text somebody gave, against a file or another text (U48, docs/decisions/0193) | — | [`DiffKey::text`] |
//! | The clipboard against a file or what is selected in it (U19) | — | [`DiffKey::clipboard`], [`DiffKey::selection`] |
//! | Two texts that are pasted into the tab (U19) | — | [`DiffKey::blank`] |

use std::fmt::Write as _;

/// A version of a file, one side of a difference.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Revision {
    Head,
    Index,
    /// The text of the open document with the changes that are not saved, else the file on the disk.
    WorkingTree,
    /// A commit by its full id.
    Commit(String),
    /// The first parent of a commit by its full id; a commit without parents has none: the file is new.
    ParentOf(String),
    /// No version of the file but another file, as the documents name it: the old side of [`DiffKey::files`].
    File,
    /// No file at all: a text that came with the command (`git.compare-text`). The path of its side is what the person
    /// reads about it, such as `On Disk`.
    Text,
    /// What the clipboard had when the command was run (U19). The path of its side says nothing.
    Clipboard,
    /// What was selected in the file when the command was run (U19).
    Selection,
    /// What the person pasted into the tab (U19); the path is the number of the tab.
    Pasted,
}

impl Revision {
    fn commit(&self) -> Option<&str> {
        match self {
            Self::Commit(id) | Self::ParentOf(id) => Some(id),
            _ => None,
        }
    }

    /// The plugin keeps the text of the side ([`super::texts`]): it is in no file and no repository.
    pub fn is_given(&self) -> bool {
        matches!(
            self,
            Self::Text | Self::Clipboard | Self::Selection | Self::Pasted
        )
    }
}

impl DiffKey {
    /// The full id of a commit that the key names: its repository has the files.
    pub(crate) fn commit(&self) -> Option<&str> {
        self.new.commit().or_else(|| self.old.commit())
    }
}

/// The path of a side that is the clipboard.
const CLIPBOARD: &str = "clipboard";

/// What a tab of a difference compares.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DiffKey {
    pub old: Revision,
    pub new: Revision,
    /// The file of the new side: of the project, as the documents name it, when the new side is the working
    /// tree; else of the repository.
    pub path: String,
    /// The file of the old side, when it had another name in it; for the working tree the plugin finds a
    /// rename in the index itself.
    pub old_path: Option<String>,
    /// The tab chooses the groups for a commit (step 6) instead of reverting them.
    pub for_commit: bool,
}

impl DiffKey {
    /// The working file against HEAD (GIT-3).
    pub fn working(path: impl Into<String>) -> Self {
        Self::new(Revision::Head, Revision::WorkingTree, path)
    }

    /// The index against HEAD: what is staged (step 6).
    pub fn staged(path: impl Into<String>) -> Self {
        Self::new(Revision::Head, Revision::Index, path)
    }

    /// The working file against HEAD with a flag for each group, for a commit of the chosen ones (step 6).
    pub fn for_commit(path: impl Into<String>) -> Self {
        Self {
            for_commit: true,
            ..Self::working(path)
        }
    }

    /// A file of a commit against the first parent (step 8); `old_path` when the commit renamed it.
    pub fn in_commit(commit: &str, path: impl Into<String>, old_path: Option<String>) -> Self {
        Self::of_several(commit, commit, path, old_path)
    }

    /// A file from before the commit `oldest` to after `newest`: what the selected commits did to it (G10).
    pub fn of_several(
        oldest: &str,
        newest: &str,
        path: impl Into<String>,
        old_path: Option<String>,
    ) -> Self {
        let (old, new) = (
            Revision::ParentOf(oldest.into()),
            Revision::Commit(newest.into()),
        );
        Self {
            old_path,
            ..Self::new(old, new, path)
        }
    }

    /// A file in two commits: Compare Versions of the log (G10).
    pub fn of_versions(
        old: &str,
        new: &str,
        path: impl Into<String>,
        old_path: Option<String>,
    ) -> Self {
        let (old, new) = (Revision::Commit(old.into()), Revision::Commit(new.into()));
        Self {
            old_path,
            ..Self::new(old, new, path)
        }
    }

    /// A file of a line of commits, against the first parent of the oldest of them: what a push sends (G24,
    /// docs/decisions/0199). Of one commit it is [`Self::in_commit`].
    pub fn of_commits(
        oldest: &str,
        newest: &str,
        path: impl Into<String>,
        old_path: Option<String>,
    ) -> Self {
        Self {
            old_path,
            ..Self::new(
                Revision::ParentOf(oldest.into()),
                Revision::Commit(newest.into()),
                path,
            )
        }
    }

    /// A file between two commits of a merge request (G28, docs/decisions/0200): the only key with a commit on both sides, so
    /// one that the repository does not have is asked of the server.
    pub fn between(
        old: &str,
        new: &str,
        path: impl Into<String>,
        old_path: Option<String>,
    ) -> Self {
        Self {
            old_path,
            ..Self::new(
                Revision::Commit(old.into()),
                Revision::Commit(new.into()),
                path,
            )
        }
    }

    /// The working file against a commit, such as the one of a branch: Show Diff with Working Tree of the tree of the
    /// branches (UI-24, docs/decisions/0149).
    pub fn against_working(commit: &str, path: impl Into<String>) -> Self {
        Self::new(Revision::Commit(commit.into()), Revision::WorkingTree, path)
    }

    /// The working file against what it was before a commit; `old_path` when the commit renamed it (G14).
    pub fn before_against_working(
        commit: &str,
        path: impl Into<String>,
        old_path: Option<String>,
    ) -> Self {
        Self {
            old_path,
            ..Self::new(
                Revision::ParentOf(commit.into()),
                Revision::WorkingTree,
                path,
            )
        }
    }

    /// A file as a commit has it, alone (G14): both sides are the same version, and the tab shows it whole.
    pub fn at(commit: &str, path: impl Into<String>) -> Self {
        let commit = Revision::Commit(commit.into());
        Self::new(commit.clone(), commit, path)
    }

    /// The tab shows one version of a file and compares nothing.
    pub fn is_one(&self) -> bool {
        matches!(self.old, Revision::Commit(_)) && self.old == self.new && self.old_path.is_none()
    }

    /// Two files as the documents name them; `/dev/null` is a file that is not there.
    pub fn files(old: impl Into<String>, new: impl Into<String>) -> Self {
        Self {
            old_path: Some(old.into()),
            ..Self::new(Revision::File, Revision::WorkingTree, new)
        }
    }

    /// The text called `title` against the file `path`, as the documents name it.
    pub fn text(title: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            old_path: Some(title.into()),
            ..Self::new(Revision::Text, Revision::WorkingTree, path)
        }
    }

    /// Two texts, by what the person reads about them.
    pub fn texts(old: impl Into<String>, new: impl Into<String>) -> Self {
        Self {
            new: Revision::Text,
            ..Self::text(old, new)
        }
    }

    /// The clipboard against the file `path`, as the documents name it.
    pub fn clipboard(path: impl Into<String>) -> Self {
        Self {
            old: Revision::Clipboard,
            ..Self::text(CLIPBOARD, path)
        }
    }

    /// The clipboard against what is selected in the file `path`.
    pub fn selection(path: impl Into<String>) -> Self {
        Self {
            new: Revision::Selection,
            ..Self::clipboard(path)
        }
    }

    /// Two texts that the person pastes, in the tab of this number.
    pub fn blank(number: usize) -> Self {
        let number = number.to_string();
        Self {
            old_path: Some(number.clone()),
            ..Self::new(Revision::Pasted, Revision::Pasted, number)
        }
    }

    pub fn is_blank(&self) -> bool {
        self.old == Revision::Pasted
    }

    /// Each side has a name of its own: they are no versions of one file.
    pub fn is_of_two(&self) -> bool {
        self.old == Revision::File || self.old.is_given()
    }

    /// The sides of two in the places of each other (Swap Sides); `None` for the versions of one file, whose order is the
    /// one of time.
    pub fn swapped(&self) -> Option<Self> {
        if !self.is_of_two() {
            return None;
        }
        let old = match &self.new {
            Revision::WorkingTree => Revision::File,
            given => given.clone(),
        };
        let new = match &self.old {
            Revision::File => Revision::WorkingTree,
            given => given.clone(),
        };
        Some(Self {
            old_path: Some(self.path.clone()),
            ..Self::new(old, new, self.old_path())
        })
    }

    /// The new side of this key against the working file `path` of the project: where Jump to Source finds the line of
    /// a side that is a revision now (UI-28).
    pub fn to_the_working_tree(&self, path: impl Into<String>) -> Self {
        Self::new(self.new.clone(), Revision::WorkingTree, path)
    }

    fn new(old: Revision, new: Revision, path: impl Into<String>) -> Self {
        Self {
            old,
            new,
            path: path.into(),
            old_path: None,
            for_commit: false,
        }
    }

    /// Whether the new side is the file the user edits: its groups can be reverted.
    pub fn is_working(&self) -> bool {
        self.new == Revision::WorkingTree
    }

    /// The file of the old side.
    pub fn old_path(&self) -> &str {
        self.old_path.as_deref().unwrap_or(&self.path)
    }

    /// The text of the key: `<old> <new> <path>`, then ` <old path>` when there is one, and `commit ` in front
    /// for [`Self::for_commit`]. A revision is `HEAD`, `INDEX`, `WORKING`, `FILE`, `TEXT`,
    /// `CLIPBOARD`, `SELECTION`, `PASTED`, a commit id or an id with `^`; in a path `%` is `%25` and a space `%20`, so that the spaces between the parts are the only ones.
    pub fn encode(&self) -> String {
        let mut key = String::new();
        if self.for_commit {
            key.push_str("commit ");
        }
        let _ = write!(
            key,
            "{} {} {}",
            revision(&self.old),
            revision(&self.new),
            escaped(&self.path)
        );
        if let Some(old_path) = &self.old_path {
            let _ = write!(key, " {}", escaped(old_path));
        }
        key
    }

    /// The key of [`Self::encode`]; `None` for a text that is not one.
    pub fn decode(key: &str) -> Option<Self> {
        let (for_commit, key) = match key.strip_prefix("commit ") {
            Some(rest) => (true, rest),
            None => (false, key),
        };
        let mut parts = key.split(' ');
        let old = parse_revision(parts.next()?)?;
        let new = parse_revision(parts.next()?)?;
        let path = unescaped(parts.next()?)?;
        let old_path = match parts.next() {
            Some(text) => Some(unescaped(text)?),
            None => None,
        };
        if parts.next().is_some() || path.is_empty() {
            return None;
        }
        Some(Self {
            old,
            new,
            path,
            old_path,
            for_commit,
        })
    }
}

fn revision(revision: &Revision) -> String {
    match revision {
        Revision::Head => "HEAD".into(),
        Revision::Index => "INDEX".into(),
        Revision::WorkingTree => "WORKING".into(),
        Revision::File => "FILE".into(),
        Revision::Text => "TEXT".into(),
        Revision::Clipboard => "CLIPBOARD".into(),
        Revision::Selection => "SELECTION".into(),
        Revision::Pasted => "PASTED".into(),
        Revision::Commit(id) => id.clone(),
        Revision::ParentOf(id) => format!("{id}^"),
    }
}

fn parse_revision(text: &str) -> Option<Revision> {
    let is_id = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_hexdigit());
    Some(match text {
        "HEAD" => Revision::Head,
        "INDEX" => Revision::Index,
        "WORKING" => Revision::WorkingTree,
        "FILE" => Revision::File,
        "TEXT" => Revision::Text,
        "CLIPBOARD" => Revision::Clipboard,
        "SELECTION" => Revision::Selection,
        "PASTED" => Revision::Pasted,
        id if is_id(id) => Revision::Commit(id.into()),
        parent => match parent.strip_suffix('^') {
            Some(id) if is_id(id) => Revision::ParentOf(id.into()),
            _ => return None,
        },
    })
}

pub(super) fn escaped(path: &str) -> String {
    path.replace('%', "%25").replace(' ', "%20")
}

pub(super) fn unescaped(text: &str) -> Option<String> {
    let mut path = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('%') {
        path.push_str(&rest[..at]);
        match rest.get(at..at + 3)? {
            "%25" => path.push('%'),
            "%20" => path.push(' '),
            _ => return None,
        }
        rest = &rest[at + 3..];
    }
    path.push_str(rest);
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GIT-3: the key of each case of the stage comes back as it was, with any path.
    #[test]
    fn git3_a_key_comes_back_from_its_text() {
        let id = "0123456789abcdef0123456789abcdef01234567";
        let keys = [
            DiffKey::working("src/main.ts"),
            DiffKey::working("src/с пробелом и 100%.ts"),
            DiffKey::staged("README.md"),
            DiffKey::for_commit("src/a b.ts"),
            DiffKey::in_commit(id, "src/new.ts", Some("src/old name.ts".into())),
            DiffKey::in_commit(id, "src/x:y.ts", None),
            DiffKey::of_several(id, "abc", "src/a.ts", None),
            DiffKey::of_versions("abc", id, "src/new.ts", Some("src/old.ts".into())),
            DiffKey::at(id, "src/a.ts"),
            DiffKey::before_against_working(id, "src/new.ts", Some("src/old.ts".into())),
            DiffKey::of_commits("abc", id, "src/new.ts", Some("src/old name.ts".into())),
            DiffKey::files("/tmp/old name.ts", "src/new.ts"),
            DiffKey::text("On Disk", "src/new.ts"),
            DiffKey::texts("The first text", "100% the second"),
            DiffKey::clipboard("src/new.ts"),
            DiffKey::selection("src/new.ts"),
            DiffKey::blank(2),
        ];
        for key in keys {
            let text = key.encode();
            assert_eq!(DiffKey::decode(&text).as_ref(), Some(&key), "{text}");
            assert_eq!(key.is_one(), key == DiffKey::at(id, "src/a.ts"), "{text}");
        }
        assert_eq!(
            DiffKey::working("src/main.ts").encode(),
            "HEAD WORKING src/main.ts"
        );
        assert_eq!(
            DiffKey::in_commit("abc", "a.ts", None).encode(),
            "abc^ abc a.ts"
        );
        assert_eq!(
            DiffKey::for_commit("a.ts").encode(),
            "commit HEAD WORKING a.ts"
        );
    }

    /// U19: the sides of two change their places and come back; the versions of one file have theirs.
    #[test]
    fn u19_the_sides_of_two_change_their_places() {
        let keys = [
            DiffKey::files("a.ts", "b.ts"),
            DiffKey::text("On Disk", "b.ts"),
            DiffKey::texts("Before", "After"),
            DiffKey::clipboard("b.ts"),
            DiffKey::selection("b.ts"),
            DiffKey::blank(1),
        ];
        for key in keys {
            let swapped = key.swapped().expect("two sides");
            assert!(swapped.is_of_two());
            assert_eq!(
                (swapped.path.as_str(), swapped.old_path()),
                (key.old_path(), key.path.as_str())
            );
            assert_eq!(swapped.swapped().as_ref(), Some(&key));
            assert_eq!(DiffKey::decode(&swapped.encode()), Some(swapped));
        }
        assert_eq!(
            DiffKey::files("a.ts", "b.ts").swapped(),
            Some(DiffKey::files("b.ts", "a.ts")),
            "the file that was at the left can be edited now"
        );
        for key in [DiffKey::working("a.ts"), DiffKey::staged("a.ts")] {
            assert_eq!(key.swapped(), None);
        }
    }

    /// A text that is not a key is none.
    #[test]
    fn git3_a_text_that_is_not_a_key() {
        for text in [
            "",
            "HEAD",
            "HEAD WORKING",
            "HEAD WORKING ",
            "HEAD nothex a.ts",
            "HEAD WORKING a.ts b.ts c.ts",
            "HEAD WORKING 100%.ts",
            "^ WORKING a.ts",
        ] {
            assert_eq!(DiffKey::decode(text), None, "{text}");
        }
    }
}

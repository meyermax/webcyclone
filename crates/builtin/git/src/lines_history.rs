//! The history of some lines of a file (G47, GT-123, docs/decisions/0198): the commits that changed the selected lines and
//! what each did to them, as `git log -L` follows them. The lines of the document are found in the last commit first: git
//! knows nothing of what is not committed.

use std::{ops::Range, sync::Arc};

use webcyclone_plugin_api::{
    BoxFuture,
    commands::Command,
    diagnostics::Severity,
    errors::ApiError,
    manifest::Contribution,
    menus::{Menu, MenuItem},
    native_views::EditorView,
    notifications::Notification,
};

use crate::{
    Git,
    diff::{Changes, DiffKey, Difference, Problem},
    run::{Access, GitRun},
};

/// The tab with the commits, and the command that opens it for the selection of the editor.
pub const VIEW: &str = "git.lines-history";
pub const SHOW: &str = "git.show-history-for-selection";
const NOTHING: &str = "git.no-history-of-lines";

/// The most commits that are read: `git log -L` goes through the whole history of the file for them.
const MOST: usize = 200;

/// The lines of a file of the repository in the last commit, from zero.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Lines {
    pub path: String,
    pub lines: Range<usize>,
}

impl Lines {
    /// The key of the tab.
    pub fn encode(&self) -> String {
        format!("{}-{}:{}", self.lines.start, self.lines.end, self.path)
    }

    pub fn decode(key: &str) -> Option<Self> {
        let (lines, path) = key.split_once(':')?;
        let (start, end) = lines.split_once('-')?;
        Some(Self {
            path: path.to_owned(),
            lines: start.parse().ok()?..end.parse().ok()?,
        })
    }
}

/// A commit that changed the lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub revision: String,
    pub author: String,
    /// Seconds since 1970-01-01 UTC.
    pub time: i64,
    pub summary: String,
    /// What it did to them: the lines of a patch without its headers.
    pub patch: Vec<String>,
}

/// What the view reads through: the plugin asks git, a test gives what it wants.
pub trait LinesSource: Send + Sync + 'static {
    fn read(&self, of: &Lines) -> BoxFuture<'static, Result<Vec<Entry>, Problem>>;

    fn changes(&self) -> &Arc<Changes>;

    /// Opens the difference that a commit made to the whole file.
    fn open(&self, of: &Lines, revision: &str) -> BoxFuture<'static, Result<(), ApiError>>;
}

pub(crate) struct GitLines(pub(crate) Arc<Git>);

pub fn source(git: &Arc<Git>) -> Arc<dyn LinesSource> {
    Arc::new(GitLines(git.clone()))
}

impl LinesSource for GitLines {
    fn read(&self, of: &Lines) -> BoxFuture<'static, Result<Vec<Entry>, Problem>> {
        let (git, of) = (self.0.clone(), of.clone());
        Box::pin(async move { git.history_of_lines(&of).await })
    }

    fn changes(&self) -> &Arc<Changes> {
        &self.0.changes
    }

    fn open(&self, of: &Lines, revision: &str) -> BoxFuture<'static, Result<(), ApiError>> {
        let (git, of, revision) = (self.0.clone(), of.clone(), revision.to_owned());
        Box::pin(async move {
            let (path, before) = git.path_in(&revision, &of.path).await;
            git.open_diff(&DiffKey::in_commit(&revision, path, before), true)
        })
    }
}

pub(crate) fn contributions() -> Vec<Contribution> {
    vec![
        EditorView { id: VIEW.into() }.into(),
        Command {
            id: SHOW.into(),
            title_key: "commands.show-history-for-selection".into(),
            condition: Some("editor".into()),
            parameters: Vec::new(),
        }
        .into(),
        MenuItem {
            command: SHOW.into(),
            menu: Menu::Editor,
            // In Git ▸, after the differences and before Rollback.
            group: 71,
            order: 60,
        }
        .into(),
        Notification {
            id: NOTHING.into(),
            severity: Severity::Information,
            text_key: "outcomes.no-history-of-lines".into(),
            actions: Vec::new(),
        }
        .into(),
    ]
}

impl Git {
    /// Runs the command of the history of lines; `None` when it is not it.
    pub(crate) async fn lines_command(&self, command: &str) -> Option<Result<(), ApiError>> {
        if command != SHOW {
            return None;
        }
        // The lines of a file are asked of the repository it is in (G51).
        let active = self.host.documents.active();
        match self.work_with_the_one_of(&active.map(|active| active.path).unwrap_or_default()) {
            Ok(true) => {}
            Ok(false) => return Some(Ok(())),
            Err(error) => return Some(Err(error)),
        }
        Some(match self.selected_lines().await {
            Some(lines) => {
                let views = &self.host.native_views;
                views.open(VIEW.into(), lines.encode(), true)
            }
            None => self.say(NOTHING),
        })
    }

    /// The selected lines of the active editor in the last commit; `None` when they are not in it.
    async fn selected_lines(&self) -> Option<Lines> {
        let active = self.host.documents.active()?;
        let (start, end) = (active.selection.start, active.selection.end);
        let first = start.line as usize;
        // A selection that ends before the first letter of a line does not have the line.
        let is_whole = end.character == 0 && end.line > start.line;
        let last = end.line as usize + usize::from(!is_whole);
        let sides = self.sides(&DiffKey::working(active.path)).await.ok()?;
        let path = sides.old.path.clone();
        let difference = Difference::new(sides.old, sides.new);
        let lines = difference.lines_on_old(first..last)?;
        Some(Lines { path, lines })
    }

    async fn history_of_lines(&self, of: &Lines) -> Result<Vec<Entry>, Problem> {
        let target = self.target().ok_or(Problem::NoRepository)?;
        let range = format!(
            "-L{},{}:{}",
            of.lines.start + 1,
            of.lines.end.max(of.lines.start + 1),
            of.path
        );
        let arguments = vec![
            "log".to_owned(),
            range,
            format!("--max-count={MOST}"),
            "--no-color".into(),
            "--no-ext-diff".into(),
            "--format=%x01%H%x00%an%x00%at%x00%s%x00".into(),
        ];
        let run = self
            .queue
            .run(&target, GitRun::new(Access::Read, arguments));
        let limit = self.host.background.sleep(crate::blame::LIMIT_MILLISECONDS);
        match crate::blame::first(run, limit).await {
            Some(Ok(output)) => Ok(entries(&output.stdout)),
            Some(Err(failure)) => Err(Problem::Unreadable(failure.text.trim().to_owned())),
            None => Err(Problem::Unreadable(
                "git log took more than its limit and was stopped".into(),
            )),
        }
    }
}

/// The commits of `git log -L` with the format of [`Git::history_of_lines`].
fn entries(output: &[u8]) -> Vec<Entry> {
    let output = String::from_utf8_lossy(output);
    let commits = output.split('\u{1}').skip(1);
    let entry = |commit: &str| {
        let mut fields = commit.splitn(5, '\0');
        let mut next = || fields.next().unwrap_or_default();
        let (revision, author, time, summary, patch) = (next(), next(), next(), next(), next());
        let lines = patch.lines().skip_while(|line| !line.starts_with("@@"));
        Entry {
            revision: revision.to_owned(),
            author: author.to_owned(),
            time: time.parse().unwrap_or(0),
            summary: summary.to_owned(),
            patch: lines.map(str::to_owned).collect(),
        }
    };
    commits.map(entry).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GT-123: the commits with what they did to the lines, without the headers of the patches.
    #[test]
    fn g47_gt123_the_commits_of_some_lines() {
        let output = "\u{1}aaaa\0Анна\x001700000000\0Second\0\n\ndiff --git a/a.ts b/a.ts\n--- a/a.ts\n+++ b/a.ts\n\
                      @@ -2,1 +2,1 @@\n-two\n+TWO\n\n\u{1}bbbb\0Boris\x001600000000\0First\0\n\n\
                      diff --git a/a.ts b/a.ts\n--- /dev/null\n+++ b/a.ts\n@@ -0,0 +2,1 @@\n+two\n";
        let entries = entries(output.as_bytes());
        assert_eq!(entries.len(), 2);
        assert_eq!(
            (entries[0].author.as_str(), entries[0].time),
            ("Анна", 1_700_000_000)
        );
        assert_eq!(entries[0].patch[..3], ["@@ -2,1 +2,1 @@", "-two", "+TWO"]);
        assert_eq!(entries[1].patch, ["@@ -0,0 +2,1 @@", "+two"]);
        assert!(super::entries(b"").is_empty());
        let lines = Lines {
            path: "src/a:b.ts".into(),
            lines: 3..7,
        };
        assert_eq!(Lines::decode(&lines.encode()), Some(lines));
        assert_eq!(Lines::decode("a.ts"), None);
    }
}

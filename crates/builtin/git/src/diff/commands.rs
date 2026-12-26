//! The commands of the differences (GIT-3) and what the plugin hears for its open differences: the files of
//! the project, the open documents. No GPUI: a command of a view that comes from another thread goes to the
//! window of the view (`MainThreadCommands`, docs/decisions/0052).
//!
//! - `git.show-diff`: the tab of the working file against HEAD, of the file `path` or else of the one in the
//!   active editor; with `line`, at the group there. It is the `diff-command` of the provider too: "Show
//!   Diff" of the panel of a change on the margin.
//! - `git.compare-files`: the tab of two files, `old` and `new`; no repository is needed.
//! - `git.compare-text`: the tab of a text, `text`, that the person reads about as `title`, against the file `path` or
//!   against another text, `new-text` with `new-title`.
//! - `git.next-difference`, `git.previous-difference`, `git.toggle-diff-layout`, `git.revert-difference`:
//!   where the focus is in a tab of a difference (`view == git.diff`);
//! - `git.diff-jump-to-source`, `git.diff-collapse-unchanged` there too, `git.diff-previous-file` and
//!   `git.diff-next-file` in a tab opened from a list that has a file before or after the shown one (UI-28,
//!   docs/decisions/0154);
//! - `git.diff-by-lines` in a tab of a commit: a flag for each line of the groups (G5, docs/decisions/0196).

use std::sync::atomic::Ordering;

use webcyclone_plugin_api::{
    BoxFuture,
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    document_handler::DocumentHandler,
    documents::{Document, DocumentChange, DocumentEvent},
    errors::ApiError,
    listeners::DocumentListener,
    manifest::Contribution,
    native_views::EditorView,
    notifications::Notification,
    storage::Store,
    values::{Value, ValueKind},
};

use super::{DiffKey, compare, texts::Given, three};
use crate::Git;

/// The key of the layout of the differences in the global store of the plugin, and its values.
pub const DIFF_LAYOUT: &str = "diff.layout";
const SPLIT: &str = "split";
const UNIFIED: &str = "unified";
/// The key of the folding of the unchanged lines in the same store, and its values (UI-28).
pub const DIFF_UNCHANGED: &str = "diff.unchanged";
const COLLAPSED: &str = "collapsed";
const EXPANDED: &str = "expanded";
/// The key of the flags of the lines in the same store, and its values (G5).
pub const DIFF_INCLUDES: &str = "diff.includes";
const LINES: &str = "lines";
const CHUNKS: &str = "chunks";

/// The tab of a difference: the `editor-view` and its factory.
pub const DIFF: &str = "git.diff";
pub const SHOW_DIFF: &str = "git.show-diff";
/// Show Diff of the file of a row of the window Project, an item of its menu (UI-23, docs/decisions/0147;
/// `crate::files`): the same as Show Diff with the path of the row.
pub const SHOW_FILE_DIFF: &str = "git.show-file-diff";
/// The window Project, and its key of the core for what its selected row is (docs/decisions/0147).
const ON_A_FILE_OF_THE_PROJECT: &str =
    "tool-window == project-tree.project && project-element == file";
/// How two files of the disk differ, in a repository or not (U49, docs/decisions/0190): what `webcyclone diff` of a
/// terminal opens.
pub const COMPARE_FILES: &str = "git.compare-files";
const OLD: &str = "old";
const NEW: &str = "new";
/// How a text that is in no file differs from a file or from another text (U48, docs/decisions/0193): what the disk has
/// while the editor has something else, the clipboard, an earlier version.
pub const COMPARE_TEXT: &str = "git.compare-text";
const TEXT: &str = "text";
const TITLE: &str = "title";
const NEW_TEXT: &str = "new-text";
const NEW_TITLE: &str = "new-title";
/// The language of two texts, as `documents.wit` names it.
const LANGUAGE: &str = "language";
pub const NEXT_DIFFERENCE: &str = "git.next-difference";
pub const PREVIOUS_DIFFERENCE: &str = "git.previous-difference";
pub const TOGGLE_DIFF_LAYOUT: &str = "git.toggle-diff-layout";
pub const REVERT_DIFFERENCE: &str = "git.revert-difference";
/// The bar of a tab of a difference (UI-28, docs/decisions/0154).
pub const JUMP_TO_SOURCE: &str = "git.diff-jump-to-source";
pub const PREVIOUS_FILE: &str = "git.diff-previous-file";
pub const NEXT_FILE: &str = "git.diff-next-file";
pub const COLLAPSE_UNCHANGED: &str = "git.diff-collapse-unchanged";
/// Edit of the bar (G18, docs/decisions/0198): the file in the editor with its old version beside it.
pub const EDIT: &str = "git.diff-edit";
/// All the files of a list in one tab (G49, GT-144): its `editor-view`, the command of a tab of one file that opens it, and
/// the commands of its own.
pub const ALL_DIFFS: &str = "git.all-diffs";
pub const SHOW_ALL: &str = "git.diff-show-all-files";
pub const SHOW_ONE: &str = "git.diff-show-one-file";
pub const FOLD_FILES: &str = "git.diff-fold-files";
/// Who last changed the lines of both sides (G47, GT-133), and what the menu of such a line does.
pub const ANNOTATE: &str = "git.diff-annotate";
pub const ANNOTATE_PREVIOUS: &str = "git.diff-annotate-previous";
pub const SHOW_ANNOTATED: &str = "git.diff-show-commit";
/// The lists of the bar (G19, G48, docs/decisions/0198).
pub const IGNORE_DIFFERENCES: &str = "git.diff-ignore-differences";
pub const SHOW_OPTIONS: &str = "git.diff-options";
/// Split Chunks into Smaller Parts (G5).
pub const BY_LINES: &str = "git.diff-by-lines";
/// Begins a conversation of a merge request under the current difference (G29, docs/decisions/0200).
pub const COMMENT_LINE: &str = "git.review-comment-line";
/// The key a tab of a commit puts into its key context.
pub const OF_A_COMMIT: &str = "git-diff-of-commit";
/// The keys a tab of a difference opened from a list puts into its key context while there is a file before, or
/// after, the one it shows.
pub const HAS_PREVIOUS_FILE: &str = "git-diff-previous-file";
pub const HAS_NEXT_FILE: &str = "git-diff-next-file";
/// `git.show-diff` without a file and without an editor: told once.
const NO_FILE: &str = "git.no-file-to-diff";
/// `git.show-diff` in a project without a repository: told, and no tab opens (question 28 of
/// docs/decisions/0050, docs/decisions/0061).
const NO_REPOSITORY: &str = "git.no-repository-diff";

/// The condition of the commands of a tab of a difference, and of the one beside the history of a file (G15).
const IN_A_DIFF: &str = "view == git.diff || tool-window == git.log && tool-window-tab == history";
/// There, or in the tab with all the files.
const IN_DIFFS: &str = "view == git.diff || tool-window == git.log && tool-window-tab == history || view == git.all-diffs";
const IN_ALL: &str = "view == git.all-diffs";
/// The same, or of three sides (`three.rs`).
const IN_ANY_DIFF: &str = "view == git.diff || tool-window == git.log && tool-window-tab == history || view == git.all-diffs || view == git.three-sides";
/// With a file before the one shown, or after it.
const WITH_A_PREVIOUS_FILE: &str =
    "view == git.all-diffs || view == git.diff && git-diff-previous-file";
const WITH_A_NEXT_FILE: &str = "view == git.all-diffs || view == git.diff && git-diff-next-file";
const IN_A_TAB_OF_A_COMMIT: &str =
    "(view == git.diff || view == git.all-diffs) && git-diff-of-commit";

/// The parameters of `git.show-diff`, which `vcs.wit` names for `diff-command`.
const PATH: &str = "path";
const LINE: &str = "line";

/// The contributions of the differences, after the ones of step 3 in the manifest.
pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title_key: &str, condition: Option<&str>| Command {
        id: id.into(),
        title_key: title_key.into(),
        condition: condition.map(str::to_owned),
        parameters: Vec::new(),
    };
    let optional = |name: &str, kind| Parameter {
        name: name.into(),
        kind,
        required: false,
    };
    vec![
        EditorView { id: DIFF.into() }.into(),
        EditorView {
            id: ALL_DIFFS.into(),
        }
        .into(),
        command(SHOW_ALL, "commands.diff-show-all-files", Some(IN_A_DIFF)).into(),
        command(SHOW_ONE, "commands.diff-show-one-file", Some(IN_ALL)).into(),
        command(FOLD_FILES, "commands.diff-fold-files", Some(IN_ALL)).into(),
        Command {
            parameters: vec![
                optional(PATH, ValueKind::Text),
                optional(LINE, ValueKind::Integer),
            ],
            ..command(SHOW_DIFF, "commands.show-diff", None)
        }
        .into(),
        Command {
            parameters: vec![optional("element", ValueKind::Text)],
            ..command(
                SHOW_FILE_DIFF,
                "commands.show-file-diff",
                Some(ON_A_FILE_OF_THE_PROJECT),
            )
        }
        .into(),
        Command {
            parameters: [OLD, NEW]
                .map(|name| Parameter {
                    required: true,
                    ..optional(name, ValueKind::Text)
                })
                .into(),
            ..command(COMPARE_FILES, "commands.compare-files", None)
        }
        .into(),
        Command {
            parameters: [TEXT, TITLE]
                .map(|name| Parameter {
                    required: true,
                    ..optional(name, ValueKind::Text)
                })
                .into_iter()
                .chain(
                    [PATH, NEW_TEXT, NEW_TITLE, LANGUAGE].map(|it| optional(it, ValueKind::Text)),
                )
                .collect(),
            ..command(COMPARE_TEXT, "commands.compare-text", None)
        }
        .into(),
        command(
            NEXT_DIFFERENCE,
            "commands.next-difference",
            Some(IN_ANY_DIFF),
        )
        .into(),
        command(
            PREVIOUS_DIFFERENCE,
            "commands.previous-difference",
            Some(IN_ANY_DIFF),
        )
        .into(),
        command(
            TOGGLE_DIFF_LAYOUT,
            "commands.toggle-diff-layout",
            Some(IN_DIFFS),
        )
        .into(),
        command(
            REVERT_DIFFERENCE,
            "commands.revert-difference",
            Some(IN_DIFFS),
        )
        .into(),
        // The bar of the tab (UI-28).
        command(
            JUMP_TO_SOURCE,
            "commands.diff-jump-to-source",
            Some(IN_DIFFS),
        )
        .into(),
        command(
            PREVIOUS_FILE,
            "commands.diff-previous-file",
            Some(WITH_A_PREVIOUS_FILE),
        )
        .into(),
        command(NEXT_FILE, "commands.diff-next-file", Some(WITH_A_NEXT_FILE)).into(),
        command(
            COLLAPSE_UNCHANGED,
            "commands.diff-collapse-unchanged",
            Some(IN_DIFFS),
        )
        .into(),
        command(EDIT, "commands.diff-edit", Some(IN_A_DIFF)).into(),
        command(ANNOTATE, "commands.diff-annotate", Some(IN_A_DIFF)).into(),
        command(
            ANNOTATE_PREVIOUS,
            "commands.diff-annotate-previous",
            Some(IN_A_DIFF),
        )
        .into(),
        command(SHOW_ANNOTATED, "commands.diff-show-commit", Some(IN_A_DIFF)).into(),
        command(
            IGNORE_DIFFERENCES,
            "commands.diff-ignore-differences",
            Some(IN_A_DIFF),
        )
        .into(),
        command(SHOW_OPTIONS, "commands.diff-options", Some(IN_A_DIFF)).into(),
        command(
            COMMENT_LINE,
            "commands.review-comment-line",
            Some(IN_A_DIFF),
        )
        .into(),
        command(
            BY_LINES,
            "commands.diff-by-lines",
            Some(IN_A_TAB_OF_A_COMMIT),
        )
        .into(),
        // An open difference reads its document again when it changes: every language.
        DocumentListener {
            languages: Vec::new(),
            selections: false,
        }
        .into(),
        Notification {
            id: NO_FILE.into(),
            severity: Severity::Information,
            text_key: "notifications.no-file-to-diff".into(),
            actions: Vec::new(),
        }
        .into(),
        // As the other actions of git say it without a repository.
        Notification {
            id: NO_REPOSITORY.into(),
            severity: Severity::Warning,
            text_key: "outcomes.no-repository-diff".into(),
            actions: Vec::new(),
        }
        .into(),
    ]
}

impl Git {
    /// Opens the tab of a difference, or brings the one there is to the front: for the next steps too (the
    /// window Commit, the log). Returns at once. A tab that went to another file of its list keeps the key it was
    /// opened with: the tab that shows the file comes to the front (UI-28, `DiffTabs`).
    pub fn open_diff(&self, key: &DiffKey, focus: bool) -> Result<(), ApiError> {
        let tab = self.diff_tabs.tab_for(key);
        self.host.native_views.open(DIFF.into(), tab, focus)
    }

    /// The line that `git.show-diff` asked the tab of `key` to show, once.
    pub(crate) fn take_diff_line(&self, key: &DiffKey) -> Option<usize> {
        let mut lines = self
            .diff_lines
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        lines.remove(&key.encode())
    }

    /// Whether the differences are side by side: what the last switch chose, for the tabs that open next, also
    /// in an earlier run (question 25 of docs/decisions/0050): the store of the plugin keeps it. While the
    /// store is still read, what this run chose.
    pub fn diffs_are_split(&self) -> bool {
        match self.host.storage.get(Store::Global, DIFF_LAYOUT.into()) {
            Ok(Some(layout)) => layout != UNIFIED,
            Ok(None) => true,
            Err(_) => self.split.load(Ordering::SeqCst),
        }
    }

    /// Whether the unchanged lines of the differences are folded, as the layout is kept (UI-28): folded when nothing
    /// was chosen.
    pub fn diffs_are_collapsed(&self) -> bool {
        match self.host.storage.get(Store::Global, DIFF_UNCHANGED.into()) {
            Ok(Some(unchanged)) => unchanged != EXPANDED,
            Ok(None) => true,
            Err(_) => self.collapsed.load(Ordering::SeqCst),
        }
    }

    /// The switch of the folding chose: for this run and the next ones.
    pub fn set_diffs_collapsed(&self, collapsed: bool) {
        self.collapsed.store(collapsed, Ordering::SeqCst);
        let unchanged = match collapsed {
            true => COLLAPSED,
            false => EXPANDED,
        };
        let _ = self
            .host
            .storage
            .set(Store::Global, DIFF_UNCHANGED.into(), Some(unchanged.into()));
    }

    /// Whether the differences have who changed their lines: what the last switch of this run chose.
    pub(crate) fn diffs_are_annotated(&self) -> bool {
        self.annotated.load(Ordering::SeqCst)
    }

    pub(crate) fn set_diffs_annotated(&self, annotated: bool) {
        self.annotated.store(annotated, Ordering::SeqCst);
    }

    /// Whether the lines of a tab of a commit have a flag each, as the layout is kept (G5): not when nothing was chosen.
    pub fn diffs_are_by_lines(&self) -> bool {
        match self.host.storage.get(Store::Global, DIFF_INCLUDES.into()) {
            Ok(Some(includes)) => includes == LINES,
            Ok(None) => false,
            Err(_) => self.by_lines.load(Ordering::SeqCst),
        }
    }

    /// Split Chunks into Smaller Parts was turned on or off: for this run and the next ones.
    pub fn set_diffs_by_lines(&self, by_lines: bool) {
        self.by_lines.store(by_lines, Ordering::SeqCst);
        let includes = match by_lines {
            true => LINES,
            false => CHUNKS,
        };
        let storage = &self.host.storage;
        let _ = storage.set(Store::Global, DIFF_INCLUDES.into(), Some(includes.into()));
    }

    /// The switch chose: for this run and the next ones.
    pub fn set_diffs_split(&self, split: bool) {
        self.split.store(split, Ordering::SeqCst);
        let layout = match split {
            true => SPLIT,
            false => UNIFIED,
        };
        // A store that cannot keep it leaves the choice of this run.
        let _ = self
            .host
            .storage
            .set(Store::Global, DIFF_LAYOUT.into(), Some(layout.into()));
    }

    async fn show_diff(&self, args: Vec<Argument>) -> Result<(), ApiError> {
        if !self.repository_now().await {
            return self.say(NO_REPOSITORY);
        }
        let path = match argument(&args, PATH) {
            Some(Value::Text(path)) => Some(self.in_project(path).await),
            _ => self.host.documents.active().map(|active| active.path),
        };
        let Some(path) = path else {
            // Nothing to compare: said, not an error of the command.
            let _ = self.host.notifications.show(NO_FILE.into(), Vec::new());
            return Ok(());
        };
        let line = argument(&args, LINE);
        // With a line it is about a mark at the margin, which may be of a merge request (G52).
        let of_the_mark = line.and_then(|_| self.of_the_marks(&path));
        let key = of_the_mark.unwrap_or_else(|| DiffKey::working(path.clone()));
        if let Some(Value::Integer(line)) = line {
            let mut lines = self
                .diff_lines
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            lines.insert(key.encode(), usize::try_from(*line).unwrap_or(0));
            drop(lines);
            // A tab that is open goes to the line.
            self.changes.file(&path);
        }
        self.open_diff(&key, true)
    }

    async fn compare_files(&self, args: Vec<Argument>) -> Result<(), ApiError> {
        let file = |name| match argument(&args, name) {
            Some(Value::Text(path)) => path.as_str(),
            // The core checks the arguments of a command.
            _ => "",
        };
        let old = self.in_project(file(OLD)).await;
        let new = self.in_project(file(NEW)).await;
        self.open_diff(&DiffKey::files(old, new), true)
    }

    async fn compare_text(&self, args: Vec<Argument>) -> Result<(), ApiError> {
        let given = |name| match argument(&args, name) {
            Some(Value::Text(text)) => Some(text.as_str()),
            _ => None,
        };
        let title = given(TITLE).unwrap_or_default();
        let (key, new) = match (given(PATH), given(NEW_TEXT)) {
            (Some(path), _) => (DiffKey::text(title, self.in_project(path).await), None),
            (None, Some(new)) => {
                let new_title = given(NEW_TITLE).unwrap_or_default();
                (DiffKey::texts(title, new_title), Some(new.into()))
            }
            (None, None) => return Err(nothing_to_compare()),
        };
        let texts = Given {
            old: Some(given(TEXT).unwrap_or_default().into()),
            new,
            language: given(LANGUAGE).unwrap_or("plaintext").into(),
        };
        self.show_given(key, texts)
    }

    /// The path of the project of an absolute path in it, as the documents name it: one tab for a file,
    /// however it is named.
    pub(crate) async fn in_project(&self, path: &str) -> String {
        if !path.starts_with('/') {
            return path.to_owned();
        }
        let root = self.host.project.root().await;
        let relative = path
            .strip_prefix(root.as_str())
            .and_then(|rest| rest.strip_prefix('/'));
        relative.map_or_else(|| path.to_owned(), str::to_owned)
    }
}

pub(super) fn argument<'a>(args: &'a [Argument], name: &str) -> Option<&'a Value> {
    let mut args = args.iter();
    args.find(|argument| argument.name == name)
        .map(|argument| &argument.value)
}

impl Git {
    /// Does a command of the differences; `None` for another command. The plugin has one handler of
    /// commands (`actions.rs`, step 7), which asks this first.
    pub(crate) async fn diff_command(
        &self,
        command: &str,
        args: Vec<Argument>,
    ) -> Option<Result<(), ApiError>> {
        Some(match command {
            SHOW_DIFF => self.show_diff(args).await,
            COMPARE_FILES => self.compare_files(args).await,
            COMPARE_TEXT => self.compare_text(args).await,
            SHOW_FILE_DIFF => {
                // Without a row there is no file of the tree.
                let Some(Value::Text(path)) = argument(&args, "element").cloned() else {
                    return Some(Ok(()));
                };
                self.show_diff(vec![Argument::new(PATH, path)]).await
            }
            // What a tab does, when another plugin runs it: the window of the tab does it.
            NEXT_DIFFERENCE
            | PREVIOUS_DIFFERENCE
            | TOGGLE_DIFF_LAYOUT
            | REVERT_DIFFERENCE
            | JUMP_TO_SOURCE
            | EDIT
            | PREVIOUS_FILE
            | NEXT_FILE
            | COLLAPSE_UNCHANGED
            | IGNORE_DIFFERENCES
            | SHOW_OPTIONS
            | ANNOTATE
            | ANNOTATE_PREVIOUS
            | SHOW_ANNOTATED
            | SHOW_ALL
            | SHOW_ONE
            | FOLD_FILES
            | BY_LINES
            | COMMENT_LINE
            | compare::SWAP_SIDES
            | three::THREE_SIDES
            | compare::PASTE => match &self.main_thread {
                Some(main_thread) => main_thread.run(command.to_owned(), args).await,
                None => Err(no_views(command)),
            },
            _ => return self.compare_command(command, &args).await,
        })
    }
}

fn nothing_to_compare() -> ApiError {
    ApiError {
        code: "commands.invalid-arguments".into(),
        place: format!("command {COMPARE_TEXT}"),
        message: "nothing is given to compare the text with".into(),
        expected: format!("`{PATH}`, a file, or `{NEW_TEXT}`, another text"),
        fix: format!("give `{PATH}` or `{NEW_TEXT}`"),
        source: None,
    }
}

/// A build of the plugin without its views, as the tests of step 3 have it.
pub(crate) fn no_views(command: &str) -> ApiError {
    ApiError {
        code: "git.no-views".into(),
        place: format!("command {command}"),
        message: "the plugin was made without its views".into(),
        expected: "the plugin with its views (`webcyclone_builtin_git::plugin`)".into(),
        fix: "register the plugin with its views".into(),
        source: None,
    }
}

impl DocumentHandler for Git {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        if let DocumentEvent::Opened(Document { path, .. })
        | DocumentEvent::Closed(path)
        | DocumentEvent::Changed(DocumentChange { path, .. }) = &event
        {
            // Its issues go with its lines (L30).
            self.files_of_sonar(std::iter::once(path.as_str()));
        }
        match event {
            // The new side is the text of the document from now on, or the file on the disk again.
            DocumentEvent::Opened(document) => self.changes.file(&document.path),
            DocumentEvent::Closed(path) => self.changes.file(&path),
            DocumentEvent::Changed(change) => self.changes.file(&change.path),
            DocumentEvent::Lost => self.changes.everything(),
            // The text is the same; the disk tells the project.
            DocumentEvent::Saved(_)
            | DocumentEvent::IndentationChanged(_)
            | DocumentEvent::SelectionChanged(_) => {}
        }
        Box::pin(std::future::ready(Ok(())))
    }
}

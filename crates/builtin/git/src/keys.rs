//! The shortcuts of the actions of the plugin (UI-1), step 11 of stage 3, docs/decisions/0061.
//!
//! Every one is taken from the keymap data of OpenIDEA (commit 5006e1934da26a991b6369120aef39681755a997,
//! `src/platform/keymaps`, Apache-2.0, see NOTICE), which follows
//! the keymaps of the reference: the action of the data is named with each entry. What the data has no keys
//! for stays without a shortcut, and the test of the keymap of the application lists it with the reason
//! (`WITHOUT_SHORTCUT` of `crates/app/tests/application/keymap.rs`).

use webcyclone_plugin_api::{
    keymap::{KeyBinding, Platform},
    manifest::Contribution,
};

use crate::{
    actions, branch_actions as tree, branch_list, branch_options,
    commit::{checks, choosing, commands as commit, form, lists, message, selected},
    confirm, conflicts, delete,
    diff::{commands as diff, compare},
    files, history,
    log::commands as log,
    merge::commands as merge,
    patch,
    push::commands as push,
    review::commands as review,
    shelf::commands as shelf,
    smart, stash, tags,
    tasks::commands as tasks,
    ways, worktrees,
};

/// Show Diff where no editor, tab of a view or window of git is in focus: in the editor Cmd+D duplicates the
/// line, and in the window Commit the same keys show the difference of the selected change, as the data
/// says (`keyWhen` of `vcs.showDiff`: not in a text editor, a difference or the changes of the log). In the window Tests
/// they show what a test wanted and what it got (R14, docs/decisions/0204).
const SHOW_DIFF_WHERE: &str = "!editor && !view && tool-window != git.commit-window && tool-window != git.log && tool-window != tests.window && (tool-window != project-tree.project || project-element != file)";

/// The tab Commit of the window Commit, where Cmd+D shows the difference of its selected change.
const IN_THE_COMMIT_WINDOW: &str =
    "tool-window == git.commit-window && tool-window-tab == commit && !editor";

/// The list of the changes of the tab Commit (UI-27): the keys of its rows, not in the field of the message.
const IN_THE_CHANGES: &str = "tool-window == git.commit-window && tool-window-tab == commit && git-changes && !editor && !view && !terminal";
/// The rows of the window Project.
const IN_THE_PROJECT: &str = "tool-window == project-tree.project && !editor && !view";
/// The text of an editor and the rows of the window Project.
const ON_FILES: &str = "!view && (editor || tool-window == project-tree.project)";
/// The tab Commit, the field of the message too.
const IN_THE_COMMIT_TAB: &str =
    "tool-window == git.commit-window && tool-window-tab == commit && !editor && !view";
/// Everywhere else.
const NOT_IN_THE_COMMIT_TAB: &str =
    "tool-window != git.commit-window || tool-window-tab != commit || editor || view";
/// The list of the tab Shelf.
const IN_THE_SHELF: &str =
    "tool-window == git.commit-window && tool-window-tab == shelf && git-shelf && !editor && !view";

/// Never while the focus is in the terminal (review C of stage 3, finding 3, docs/decisions/0064): there the keys
/// with Cmd mean what they mean in the terminals of the system — Cmd+K clears the screen, Cmd+T opens a tab,
/// Cmd+D splits — and a keystroke meant for the terminal must not commit, push or switch a branch. Every
/// binding of the plugin gets it; the test of the keymap of the application checks the actions of [`WRITES`]
/// against the context of the terminal for the bindings of every plugin and of the user's defaults.
pub const NOT_IN_THE_TERMINAL: &str = "!terminal";

/// The actions of the plugin that write to the repository, to the files of the project or to the network: one
/// list, which the test of the keymap reads (`ui1_run1_no_binding_writes_from_the_terminal`).
pub const WRITES: &[&str] = &[
    commit::COMMIT,
    commit::COMMIT_AND_PUSH,
    actions::PUSH,
    push::PUSH_NOW,
    push::PUSH_COMMITS,
    actions::PULL,
    actions::FETCH,
    actions::NEW_BRANCH,
    actions::CREATE_BRANCH,
    actions::NEW_BRANCH_ONLY,
    actions::CHECKOUT,
    actions::DELETE_BRANCH,
    actions::MERGE,
    actions::REBASE,
    stash::STASH,
    stash::UNSTASH,
    stash::CREATE,
    stash::APPLY,
    stash::POP,
    stash::DROP_CONFIRMED,
    conflicts::CONTINUE,
    conflicts::ABORT,
    confirm::ABORT_CONFIRMED,
    confirm::STOP_CONFIRMED,
    conflicts::SKIP,
    confirm::SKIP_CONFIRMED,
    // The conflicts (docs/decisions/0198).
    merge::ACCEPT_YOURS,
    merge::ACCEPT_THEIRS,
    merge::WHOLE_YOURS,
    merge::WHOLE_THEIRS,
    merge::APPLY,
    diff::REVERT_DIFFERENCE,
    // The tree of the branches (UI-24, docs/decisions/0149).
    tree::CHECKOUT,
    tree::NEW,
    tree::CHECKOUT_REBASE,
    tree::CHECKOUT_UPDATE,
    tree::REBASE,
    tree::MERGE,
    tree::UPDATE,
    tree::PUSH,
    tree::RENAME,
    tree::DELETE,
    tree::PUSH_TAG,
    tree::DELETE_TAG_THERE,
    tree::NEW_TREE,
    worktrees::NEW,
    worktrees::MAKE,
    worktrees::LOCK,
    worktrees::UNLOCK,
    worktrees::PRUNE,
    worktrees::DELETE_CONFIRMED,
    worktrees::CHECKOUT_ANYWAY,
    tags::NEW,
    tags::MAKE,
    tags::PUSH,
    tags::RESTORE,
    tags::MOVE_CONFIRMED,
    tags::DELETE_THERE_CONFIRMED,
    tree::RENAME_TO,
    // The window Commit and its shelf (UI-27, docs/decisions/0153).
    commit::ROLLBACK,
    commit::ROLLBACK_CONFIRMED,
    commit::SHELVE,
    commit::SHELVE_WITH_MESSAGE,
    commit::UNSHELVE,
    commit::UNSHELVE_AND_DROP,
    commit::DROP_SHELVED,
    // A commit of the log (G8, docs/decisions/0197).
    history::CHECKOUT,
    history::NEW_BRANCH,
    history::NEW_TAG,
    history::CREATE_TAG,
    history::PUSH_UP_TO,
    history::REBASE_ONTO,
    history::REBASE_ONTO_CONFIRMED,
    history::GO_BACK,
    history::pick::CHERRY_PICK,
    history::pick::REVERT,
    history::reset::RESET_TO_HERE,
    history::reset::UNDO_COMMIT,
    history::reset::RESET_HEAD,
    history::reset::CHOOSE_RESET,
    history::reset::RESET_TO,
    history::reset::RESET_HARD,
    history::reset::RESET_HARD_CONFIRMED,
    history::file::GET,
    history::file::GET_CONFIRMED,
    history::part::TAKE_FILES,
    history::part::REVERT_FILES,
    history::rewrite::EDIT_MESSAGE,
    history::rewrite::SQUASH,
    history::rewrite::DROP,
    history::rewrite::DROP_CONFIRMED,
    history::rewrite::INTERACTIVE,
    history::rewrite::FIXUP,
    history::rewrite::SQUASH_INTO,
    history::rewrite::START,
    // Git ▸ of a file (G4, docs/decisions/0196).
    files::ADD,
    files::ROLLBACK,
    // The new files (G6).
    files::ADD_SELECTED,
    files::ADD_IGNORED,
    files::IGNORE,
    files::IGNORE_SELECTED,
    files::EXCLUDE,
    files::EXCLUDE_SELECTED,
    // The files of the window Commit (G38).
    choosing::ROLL_BACK_CHOSEN,
    selected::DELETE,
    // What the checks before a commit refused (G40).
    checks::ANYWAY,
    // The shelf and the options of Stash Changes… (G41).
    shelf::RESTORE,
    shelf::WITH_INDEX,
    shelf::BRANCH,
    shelf::SAVE,
    shelf::STASH_UNTRACKED,
    shelf::STASH_KEEP_INDEX,
    shelf::STASH_SILENTLY,
    shelf::RENAME_TO,
    shelf::BRANCH_TO,
    shelf::SAVE_AS,
    shelf::DROP_ALL,
    // The patches (G42).
    patch::CREATE_AS,
    patch::APPLY_CHOSEN,
    // The page of a merge request (G28, docs/decisions/0200).
    review::CHECKOUT,
    review::SHOW_IN_LOG,
    review::RESOLVE,
    review::APPROVE,
    review::TAKE_APPROVAL_BACK,
    review::MERGE,
    review::REBASE,
    review::CLOSE,
    review::REOPEN,
    review::POST,
    review::REVIEW_MYSELF,
    review::TOGGLE_REVIEWER,
    review::ASK_AGAIN,
    review::SEND_DRAFTS,
    review::ATTACH_FILE,
    review::CREATE_NOW,
    // A task gets a branch, and its issue another state (R33, docs/decisions/0206).
    tasks::OPEN_NOW,
    tasks::TAKE_STEP,
    // The list Branches (G1, docs/decisions/0195).
    branch_list::CHECKOUT_REVISION,
    branch_list::CHECKOUT_REVISION_NAMED,
    // The changes in the way of a checkout or a merge (G2, docs/decisions/0195).
    smart::SMART,
    smart::FORCE,
    smart::KEEP,
    // A merge, a rebase and a pull with options (G33).
    ways::JOIN,
    ways::CHECKOUT_REBASED,
    ways::TAKE_THEIRS,
    tree::PULL_REBASE,
    tree::PULL_MERGE,
    tree::RESET_TO_TRACKED,
    // What a branch tracks (G32).
    branch_options::TRACK,
    branch_options::UNTRACK_RENAMED,
    // Deleting a branch and the way back (G3).
    delete::RESTORE,
    delete::RESTORE_ON_SERVER,
    delete::DELETE_TRACKED,
    delete::DELETE_FOLLOWERS,
];

/// Push everywhere but in the tree of the branches, where its keys push the selected branch (UI-24).
const NOT_IN_THE_TREE: &str = "!git-branches";
const NOT_IN_AN_EDITOR: &str = "!editor";

/// A difference, where the keys of Next Change go to its next group; in the editor they are the ones of the core,
/// in a tool window on Windows and Linux they change its size.
const IN_A_DIFFERENCE: &str =
    "(view == git.diff || view == git.all-diffs) && !editor && !tool-window && !terminal";
/// A difference opened from a list, with a file before the one it shows, or after it (UI-28); the tab with all the files.
const WITH_A_PREVIOUS_FILE: &str = "(view == git.all-diffs || view == git.diff && git-diff-previous-file) && !editor && !tool-window";
const WITH_A_NEXT_FILE: &str =
    "(view == git.all-diffs || view == git.diff && git-diff-next-file) && !editor && !tool-window";

/// The merge of a file, and the same while no text is typed there: the field has an undo of its own.
const IN_A_MERGE: &str = "view == git.merge-of-file && !editor && !tool-window";
const IN_THE_CHUNKS: &str =
    "view == git.merge-of-file && git-merge-chunks && !editor && !tool-window";
/// Of two sides or of three (U19), and the tab with all the files.
const IN_ANY_DIFFERENCE: &str = "(view == git.diff || view == git.all-diffs || view == git.three-sides) && !editor && !tool-window";

const IN_A_BLANK_DIFFERENCE: &str =
    "(view == git.diff || view == git.three-sides) && git-diff-blank && !editor && !tool-window";
/// A row of the window Project that is a file, not while its name is typed.
const ON_A_FILE_OF_THE_PROJECT: &str =
    "tool-window == project-tree.project && project-element == file && !editor && !view";

/// The log of the window Git with the focus in it (UI-26), never in the tree of the branches, whose keys are others.
const IN_THE_LOG: &str =
    "tool-window == git.log && tool-window-tab == log && !git-branches && !editor && !view";
/// The window Merge Requests (G27).
const IN_THE_REVIEWS: &str = "tool-window == git.merge-requests && !editor && !view";
/// The page of a merge request, and its files (G28).
const ON_THE_PAGE_OF_A_REVIEW: &str = "view == git.review && !editor && !tool-window";
const IN_THE_FILES_OF_A_REVIEW: &str =
    "view == git.review && git-review-files && !editor && !tool-window";
/// The history of a file (G15), and the commits of it and of the log.
const IN_THE_HISTORY: &str =
    "tool-window == git.log && tool-window-tab == history && !editor && !view";
const ON_COMMITS: &str = "tool-window == git.log && (tool-window-tab == log || tool-window-tab == history) && !git-branches && !editor && !view";
/// One commit selected in the log, and the plan of commits made anew (G11, G12).
const ON_A_COMMIT_OF_THE_LOG: &str = "tool-window == git.log && tool-window-tab == log && !several-elements && !git-log-file && !git-branches && !editor && !view";
const IN_THE_PLAN: &str =
    "tool-window == git.log && tool-window-tab == rewrite && !editor && !view";
/// A file selected in the files of the commit of the log.
const ON_A_FILE_OF_THE_LOG: &str =
    "tool-window == git.log && git-log-file && !git-branches && !editor && !view";
/// Several commits selected in the log (G10); a file of theirs has Show Diff under the same keys.
const ON_COMMITS_OF_THE_LOG: &str = "tool-window == git.log && tool-window-tab == log && several-elements && !git-log-file && !git-branches && !editor && !view";

/// The shortcuts of a command.
pub(crate) struct Keys {
    pub(crate) command: &'static str,
    /// The highest priority first. macOS writes Shift with a key that is not a letter as the character it types
    /// (`cmd-}`), as the system reports it.
    pub(crate) macos: &'static [&'static str],
    pub(crate) windows_linux: &'static [&'static str],
    pub(crate) condition: Option<&'static str>,
}

/// `source` is the action of the data they are taken from: a part of the table for people, as the comments.
const fn keys(
    command: &'static str,
    _source: &'static str,
    macos: &'static [&'static str],
    windows_linux: &'static [&'static str],
    condition: Option<&'static str>,
) -> Keys {
    Keys {
        command,
        macos,
        windows_linux,
        condition,
    }
}

/// The window Push Commits (G24), and the same without the field of the name of the target, whose Escape and Enter are its
/// own.
const IN_THE_PUSH: &str = "view == git.push-window && !editor && !tool-window";
const NOT_IN_THE_NAME: &str =
    "view == git.push-window && !git-push-naming && !editor && !tool-window";

pub(crate) const KEYS: &[Keys] = &[
    keys(
        commit::TOGGLE_WINDOW,
        "toolwindow.commit",
        &["cmd-0"],
        &["alt-0"],
        None,
    ),
    keys(log::TOGGLE, "toolwindow.git", &["cmd-9"], &["alt-9"], None),
    // Commit… brings the person into the message, and the same keys commit from there (G7, docs/decisions/0196), as the
    // keys of a dialog that say it is ready.
    keys(
        message::SHOW,
        "vcs.commit",
        &["cmd-k"],
        &["ctrl-k"],
        Some(NOT_IN_THE_COMMIT_TAB),
    ),
    keys(
        commit::COMMIT,
        "vcs.commit",
        &["cmd-k", "cmd-enter"],
        &["ctrl-k", "ctrl-enter"],
        Some(IN_THE_COMMIT_TAB),
    ),
    keys(
        message::HISTORY,
        "vcs.showMessageHistory",
        &["ctrl-m"],
        &["ctrl-m"],
        Some(IN_THE_COMMIT_TAB),
    ),
    // The reference has it at the wheel beside the message (G40); the data has no action for it.
    keys(
        checks::SHOW,
        "Show Commit Options",
        &["ctrl-o"],
        &["alt-o"],
        Some(IN_THE_COMMIT_TAB),
    ),
    // The reference offers it among its quick fixes, with their keys (G39).
    keys(
        form::REFORMAT,
        "editor.showIntentionActions",
        &["alt-enter"],
        &["alt-enter"],
        Some(IN_THE_COMMIT_TAB),
    ),
    keys(
        commit::COMMIT_AND_PUSH,
        "vcs.commitAndPush",
        &["alt-cmd-k"],
        &["ctrl-alt-k"],
        // In an editor they write a reference to the code into the prompt of an agent (L10, docs/decisions/0212).
        Some(NOT_IN_AN_EDITOR),
    ),
    keys(
        actions::PUSH,
        "vcs.push",
        &["cmd-shift-k"],
        &["ctrl-shift-k"],
        Some(NOT_IN_THE_TREE),
    ),
    // The tree of the branches (UI-24, docs/decisions/0149): the reference gives its Push of a branch the keys of
    // Push (`use-shortcut-of="Vcs.Push"`) and its Compare with Current the ones of Show Diff (`Diff.ShowDiff`).
    keys(
        tree::PUSH,
        "vcs.push",
        &["cmd-shift-k"],
        &["ctrl-shift-k"],
        Some(tree::KEYS_IN_THE_TREE),
    ),
    keys(
        tree::COMPARE,
        "vcs.showDiff",
        &["cmd-d"],
        &["ctrl-d"],
        Some(tree::KEYS_IN_THE_TREE),
    ),
    // The name of a branch is renamed and copied as the one of a file is (G32).
    keys(
        tree::RENAME,
        "refactor.rename",
        &["f2", "shift-f6"],
        &["f2", "shift-f6"],
        Some(tree::KEYS_IN_THE_TREE),
    ),
    keys(
        tree::COPY_NAME,
        "edit.copy",
        &["cmd-c"],
        &["ctrl-c"],
        Some(tree::KEYS_IN_THE_LOG),
    ),
    // The window Push Commits (G24, docs/decisions/0199): the default button of a dialog of the reference, its Edit Target
    // and Show Diff, and Escape.
    keys(
        push::PUSH_COMMITS,
        "dialog.default",
        &["cmd-enter"],
        &["ctrl-enter"],
        Some(IN_THE_PUSH),
    ),
    keys(
        push::EDIT_TARGET,
        "tree.edit",
        &["f2"],
        &["f2"],
        Some(NOT_IN_THE_NAME),
    ),
    keys(
        push::SHOW_DIFF,
        "vcs.showDiff",
        &["cmd-d"],
        &["ctrl-d"],
        Some(NOT_IN_THE_NAME),
    ),
    keys(
        push::CANCEL,
        "dialog.cancel",
        &["escape"],
        &["escape"],
        Some(NOT_IN_THE_NAME),
    ),
    // Update Project; in the terminal the same keys open a tab (`terminal.new` of the data).
    keys(actions::PULL, "vcs.update", &["cmd-t"], &["ctrl-t"], None),
    // The data has none on macOS, where the system takes the same keys with Cmd for the windows of a program: the ones of
    // the other systems (G1, docs/decisions/0195).
    keys(
        actions::SHOW_BRANCHES,
        "vcs.branches",
        &["ctrl-shift-`"],
        &["ctrl-shift-`"],
        None,
    ),
    // The data gives the same keys to Inline, whose they are in an editor (`editor.inline`, docs/decisions/0187).
    keys(
        actions::NEW_BRANCH,
        "vcs.newBranch",
        &["alt-cmd-n"],
        &["ctrl-alt-n"],
        Some(NOT_IN_AN_EDITOR),
    ),
    keys(
        diff::SHOW_DIFF,
        "vcs.showDiff",
        &["cmd-d"],
        &["ctrl-d"],
        Some(SHOW_DIFF_WHERE),
    ),
    // Compare Two Files of the reference has the keys of Show Diff (`use-shortcut-of="Diff.ShowDiff"`), on the files of the
    // window Project (U19, docs/decisions/0193).
    keys(
        compare::COMPARE_SELECTED,
        "vcs.showDiff",
        &["cmd-d"],
        &["ctrl-d"],
        Some(ON_A_FILE_OF_THE_PROJECT),
    ),
    // The text of the clipboard goes into a tab of pasted texts.
    keys(
        compare::PASTE,
        "edit.paste",
        &["cmd-v"],
        &["ctrl-v"],
        Some(IN_A_BLANK_DIFFERENCE),
    ),
    keys(
        commit::SHOW_COMMIT_DIFF,
        "vcs.showDiff",
        &["cmd-d"],
        &["ctrl-d"],
        Some(IN_THE_COMMIT_WINDOW),
    ),
    // The window Commit and its shelf (UI-27, docs/decisions/0153). The data gives Rollback no condition; in the editor
    // the same keys revert the changed lines (`editor.revert-change` of the core), so here they are the list's.
    keys(
        commit::ROLLBACK,
        "vcs.rollback",
        &["alt-cmd-z"],
        &["ctrl-alt-z"],
        Some(IN_THE_CHANGES),
    ),
    // The same keys on the rows of the window Project (G4, docs/decisions/0196).
    keys(
        files::ROLLBACK,
        "vcs.rollback",
        &["alt-cmd-z"],
        &["ctrl-alt-z"],
        Some(IN_THE_PROJECT),
    ),
    // Add to VCS (G6, GT-29): the text, the rows of the window Project and the ones of the changes.
    keys(
        files::ADD,
        "vcs.add",
        &["alt-cmd-a"],
        &["ctrl-alt-a"],
        Some(ON_FILES),
    ),
    keys(
        files::ADD_SELECTED,
        "vcs.add",
        &["alt-cmd-a"],
        &["ctrl-alt-a"],
        Some(IN_THE_CHANGES),
    ),
    keys(
        commit::REFRESH,
        "vcs.refreshStatuses",
        &["cmd-r"],
        &["ctrl-r"],
        Some(IN_THE_COMMIT_TAB),
    ),
    // `vcs.shelveSilently`: in the window Commit, not in its shelf.
    keys(
        commit::SHELVE,
        "vcs.shelveSilently",
        &["cmd-shift-h"],
        &["ctrl-shift-h"],
        Some(IN_THE_COMMIT_TAB),
    ),
    keys(
        commit::UNSHELVE,
        "vcs.unshelveSilently",
        &["alt-cmd-u"],
        &["ctrl-alt-u"],
        Some(IN_THE_SHELF),
    ),
    keys(
        commit::TOGGLE_AMEND,
        "vcs.toggleAmend",
        &["ctrl-alt-m"],
        &["alt-m"],
        Some(IN_THE_COMMIT_TAB),
    ),
    // Show Diff in the shelf: the keys of `vcs.showDiff`, which the data gives the shelf too.
    keys(
        commit::SHOW_SHELVED_DIFF,
        "vcs.showDiff",
        &["cmd-d"],
        &["ctrl-d"],
        Some(IN_THE_SHELF),
    ),
    // The changelists (G37, GT-27) have the keys of the reference; the data has no actions for them.
    keys(
        lists::SET_ACTIVE,
        "Set Active Changelist",
        &["ctrl-space"],
        &["ctrl-space"],
        Some(IN_THE_CHANGES),
    ),
    keys(
        lists::EDIT,
        "Edit Changelist…",
        &["f2"],
        &["f2"],
        Some(IN_THE_CHANGES),
    ),
    keys(
        lists::MOVE,
        "Move to Another Changelist…",
        &["cmd-shift-m"],
        &["alt-shift-m"],
        Some(IN_THE_CHANGES),
    ),
    // The reference has F2 on an entry of its shelf (G41, GT-62); in the data it is the next problem of an editor.
    keys(
        shelf::RENAME,
        "Rename… of the shelf",
        &["f2"],
        &["f2"],
        Some(IN_THE_SHELF),
    ),
    // The tree of the data takes F4 and Cmd+Down itself for Jump to Source (`src/ui/Tree.tsx`, the handler of the
    // window Commit); the data has Cmd+Down on macOS only.
    keys(
        commit::JUMP_TO_SOURCE,
        "Tree.tsx: F4, Meta+ArrowDown",
        &["f4", "cmd-down"],
        &["f4"],
        Some(IN_THE_CHANGES),
    ),
    // In a difference the data has F7 (diff.nextDifference) and the keys of Next Change (vcs.nextChange),
    // which go to the next difference there. The command is only in the tab of a difference.
    keys(
        diff::NEXT_DIFFERENCE,
        "diff.nextDifference, vcs.nextChange",
        &["f7", "ctrl-alt-shift-down"],
        &["f7", "ctrl-alt-shift-down"],
        Some(IN_ANY_DIFFERENCE),
    ),
    keys(
        diff::PREVIOUS_DIFFERENCE,
        "diff.prevDifference, vcs.prevChange",
        &["shift-f7", "ctrl-alt-shift-up"],
        &["shift-f7", "ctrl-alt-shift-up"],
        Some(IN_ANY_DIFFERENCE),
    ),
    // The bar of a difference (UI-28, docs/decisions/0154). The data has no keys for Collapse Unchanged Fragments and
    // for the layout.
    keys(
        diff::JUMP_TO_SOURCE,
        "diff.jumpToSource",
        &["f4", "cmd-down"],
        &["f4"],
        Some(IN_A_DIFFERENCE),
    ),
    keys(
        diff::PREVIOUS_FILE,
        "diff.prevFile",
        &["ctrl-shift-left"],
        &["alt-shift-left"],
        Some(WITH_A_PREVIOUS_FILE),
    ),
    keys(
        diff::NEXT_FILE,
        "diff.nextFile",
        &["ctrl-shift-right"],
        &["alt-shift-right"],
        Some(WITH_A_NEXT_FILE),
    ),
    // The arrow of a change takes the left side into the right one: Apply Left Side of the data, which reverts the
    // change of the working file (decision 65 of the plan of step 6b).
    keys(
        diff::REVERT_DIFFERENCE,
        "diff.applyLeftSide",
        &["ctrl-cmd-right"],
        &["ctrl-alt-r"],
        Some(IN_A_DIFFERENCE),
    ),
    // The gear of the bar (GT-139, docs/decisions/0198): Show Diff Settings of the reference.
    keys(
        diff::SHOW_OPTIONS,
        "Diff.ShowSettingsPopup",
        &["cmd-shift-d"],
        &["ctrl-shift-d"],
        Some(IN_A_DIFFERENCE),
    ),
    // The merge of a file (G21, docs/decisions/0198) goes through its changes as a difference does; the data has no
    // action for its undo, which has the keys of the system.
    keys(
        merge::NEXT,
        "diff.nextDifference, vcs.nextChange",
        &["f7", "ctrl-alt-shift-down"],
        &["f7", "ctrl-alt-shift-down"],
        Some(IN_A_MERGE),
    ),
    keys(
        merge::PREVIOUS,
        "diff.prevDifference, vcs.prevChange",
        &["shift-f7", "ctrl-alt-shift-up"],
        &["shift-f7", "ctrl-alt-shift-up"],
        Some(IN_A_MERGE),
    ),
    keys(
        merge::UNDO,
        "the convention of the systems",
        &["cmd-z"],
        &["ctrl-z"],
        Some(IN_THE_CHUNKS),
    ),
    keys(
        merge::REDO,
        "the convention of the systems",
        &["cmd-shift-z"],
        &["ctrl-shift-z"],
        Some(IN_THE_CHUNKS),
    ),
    // The log (UI-26, docs/decisions/0151). The data binds Find to Go to Hash/Branch/Tag in the log (G44), and other keys
    // to the field "Text or hash". Show Diff of a file of a commit and Copy Revision Number are the actions
    // of the log of the data; Jump to Source, Copy Path, Expand and Collapse All of the files of a commit have no keys
    // there.
    keys(
        log::GO_TO,
        "vcs.log.goToRef",
        &["cmd-f"],
        &["ctrl-f"],
        Some(IN_THE_LOG),
    ),
    keys(
        log::FOCUS_SEARCH,
        "vcs.log.focusTextFilter",
        &["cmd-l"],
        &["ctrl-l"],
        Some(IN_THE_LOG),
    ),
    keys(
        log::SHOW_DIFF,
        "vcs.log.changes.showDiff",
        &["cmd-d"],
        &["ctrl-d"],
        Some(ON_A_FILE_OF_THE_LOG),
    ),
    // Compare Versions of two selected commits (G10): the keys of Show Diff there.
    keys(
        history::compare::COMPARE_VERSIONS,
        "vcs.log.changes.showDiff",
        &["cmd-d"],
        &["ctrl-d"],
        Some(ON_COMMITS_OF_THE_LOG),
    ),
    keys(
        log::COPY_REVISION,
        "vcs.log.copyRevision",
        &["alt-cmd-shift-c"],
        &["ctrl-alt-shift-c"],
        Some(ON_COMMITS),
    ),
    keys(
        history::rewrite::EDIT_MESSAGE,
        "vcs.log.editCommitMessage",
        &["f2", "shift-f6"],
        &["f2", "shift-f6"],
        Some(ON_A_COMMIT_OF_THE_LOG),
    ),
    keys(
        history::rewrite::START,
        "vcs.rebase.start",
        &["cmd-enter"],
        &["ctrl-enter"],
        Some(IN_THE_PLAN),
    ),
    keys(
        history::rewrite::UP,
        "vcs.rebase.moveUp",
        &["alt-up"],
        &["alt-up"],
        Some(IN_THE_PLAN),
    ),
    keys(
        history::rewrite::DOWN,
        "vcs.rebase.moveDown",
        &["alt-down"],
        &["alt-down"],
        Some(IN_THE_PLAN),
    ),
    keys(
        history::show::ALL_FILES,
        "vcs.fileHistory.showAllAffected",
        &["ctrl-cmd-a"],
        &["ctrl-alt-a"],
        Some(IN_THE_HISTORY),
    ),
    // The files of a commit of the log of the data are the same tree as the changes of the window Commit, which takes
    // F4 and Cmd+Down for Jump to Source itself (`src/ui/Tree.tsx`, `onJumpToSource` of `CommitDetails.tsx`).
    keys(
        log::JUMP_TO_SOURCE,
        "Tree.tsx: F4, Meta+ArrowDown",
        &["f4", "cmd-down"],
        &["f4"],
        Some(ON_A_FILE_OF_THE_LOG),
    ),
    // The window Merge Requests (G27, docs/decisions/0200): the search and Refresh of every list of the reference.
    keys(
        review::FOCUS_SEARCH,
        "Find",
        &["cmd-f"],
        &["ctrl-f"],
        Some(IN_THE_REVIEWS),
    ),
    keys(
        review::REFRESH,
        "Refresh",
        &["cmd-r"],
        &["ctrl-f5"],
        Some(IN_THE_REVIEWS),
    ),
    // The page of a merge request (G28): Space marks a file as the boxes of the window Commit do.
    keys(
        review::TOGGLE_VIEWED,
        "Tree.tsx: Space",
        &["space"],
        &["space"],
        Some(IN_THE_FILES_OF_A_REVIEW),
    ),
    keys(
        review::REFRESH,
        "Refresh",
        &["cmd-r"],
        &["ctrl-f5"],
        Some(ON_THE_PAGE_OF_A_REVIEW),
    ),
    // The tasks (R33, docs/decisions/0206): the keys of the reference, which the data does not have.
    keys(
        tasks::OPEN,
        "tasks.goto.task",
        &["alt-shift-n"],
        &["alt-shift-n"],
        None,
    ),
    keys(
        tasks::SWITCH,
        "tasks.switch",
        &["alt-shift-t"],
        &["alt-shift-t"],
        None,
    ),
];

/// The condition of a binding of the plugin: its own, and never in the terminal ([`NOT_IN_THE_TERMINAL`]).
fn condition(own: Option<&str>) -> String {
    match own {
        Some(own) => format!("({own}) && {NOT_IN_THE_TERMINAL}"),
        None => NOT_IN_THE_TERMINAL.to_owned(),
    }
}

/// The key bindings of [`KEYS`]: the one that comes later has the higher priority.
pub(crate) fn contributions() -> Vec<Contribution> {
    let mut contributions = Vec::new();
    for entry in KEYS {
        let (command, context) = (entry.command, condition(entry.condition));
        let platforms = [
            (entry.macos, vec![Platform::Macos]),
            (
                entry.windows_linux,
                vec![Platform::Windows, Platform::Linux],
            ),
        ];
        for (keys, platforms) in platforms {
            for keys in keys.iter().rev() {
                contributions.push(
                    KeyBinding {
                        command: command.into(),
                        keys: (*keys).into(),
                        platforms: platforms.clone(),
                        context: Some(context.clone()),
                    }
                    .into(),
                );
            }
        }
    }
    contributions
}

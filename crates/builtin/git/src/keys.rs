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

use crate::{actions, commit::commands as commit, diff::commands as diff, log::commands as log};

/// Show Diff where no editor, tab of a view or window of git is in focus: in the editor Cmd+D duplicates the
/// line, and in the window Commit the same keys show the difference of the selected change, as the data
/// says (`keyWhen` of `vcs.showDiff`: not in a text editor, a difference or the changes of the log).
const SHOW_DIFF_WHERE: &str =
    "!editor && !view && tool-window != git.commit-window && tool-window != git.log";

/// The window Commit, where Cmd+D shows the difference of its selected change.
const IN_THE_COMMIT_WINDOW: &str = "tool-window == git.commit-window && !editor";

/// Not in the terminal, where the same keys open a tab (`terminal.new` of the data).
const NOT_IN_THE_TERMINAL: &str = "!terminal";

/// A difference, where the keys of Next Change go to its next group; in the editor they are the ones of the core,
/// in a tool window on Windows and Linux they change its size.
const IN_A_DIFFERENCE: &str = "view == git.diff && !editor && !tool-window";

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

pub(crate) const KEYS: [Keys; 12] = [
    keys(
        commit::TOGGLE_WINDOW,
        "toolwindow.commit",
        &["cmd-0"],
        &["alt-0"],
        None,
    ),
    keys(log::TOGGLE, "toolwindow.git", &["cmd-9"], &["alt-9"], None),
    // The reference opens the window Commit with the focus in the message; the action of the plugin commits
    // what is chosen, and with an empty message shows the window and says why (docs/decisions/0061).
    keys(commit::COMMIT, "vcs.commit", &["cmd-k"], &["ctrl-k"], None),
    keys(
        commit::COMMIT_AND_PUSH,
        "vcs.commitAndPush",
        &["alt-cmd-k"],
        &["ctrl-alt-k"],
        None,
    ),
    keys(
        actions::PUSH,
        "vcs.push",
        &["cmd-shift-k"],
        &["ctrl-shift-k"],
        None,
    ),
    // Update Project.
    keys(
        actions::PULL,
        "vcs.update",
        &["cmd-t"],
        &["ctrl-t"],
        Some(NOT_IN_THE_TERMINAL),
    ),
    // The data has none on macOS.
    keys(
        actions::SHOW_BRANCHES,
        "vcs.branches",
        &[],
        &["ctrl-shift-`"],
        None,
    ),
    // The data gives the same keys to Inline, which WebCyclone does not have.
    keys(
        actions::NEW_BRANCH,
        "vcs.newBranch",
        &["alt-cmd-n"],
        &["ctrl-alt-n"],
        None,
    ),
    keys(
        diff::SHOW_DIFF,
        "vcs.showDiff",
        &["cmd-d"],
        &["ctrl-d"],
        Some(SHOW_DIFF_WHERE),
    ),
    keys(
        commit::SHOW_COMMIT_DIFF,
        "vcs.showDiff",
        &["cmd-d"],
        &["ctrl-d"],
        Some(IN_THE_COMMIT_WINDOW),
    ),
    // In a difference the data has F7 (diff.nextDifference) and the keys of Next Change (vcs.nextChange),
    // which go to the next difference there. The command is only in the tab of a difference.
    keys(
        diff::NEXT_DIFFERENCE,
        "diff.nextDifference, vcs.nextChange",
        &["f7", "ctrl-alt-shift-down"],
        &["f7", "ctrl-alt-shift-down"],
        Some(IN_A_DIFFERENCE),
    ),
    keys(
        diff::PREVIOUS_DIFFERENCE,
        "diff.prevDifference, vcs.prevChange",
        &["shift-f7", "ctrl-alt-shift-up"],
        &["shift-f7", "ctrl-alt-shift-up"],
        Some(IN_A_DIFFERENCE),
    ),
];

/// The key bindings of [`KEYS`]: the one that comes later has the higher priority.
pub(crate) fn contributions() -> Vec<Contribution> {
    let mut contributions = Vec::new();
    for entry in KEYS {
        let (command, context) = (entry.command, entry.condition);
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
                        context: context.map(Into::into),
                    }
                    .into(),
                );
            }
        }
    }
    contributions
}

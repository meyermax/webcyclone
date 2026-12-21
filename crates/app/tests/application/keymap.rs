//! UI-1: the default keymaps of the platforms and the list of the shortcuts of stage 2 that wait for their
//! actions (`docs/plans/stage-2/keymap-pending.toml`). The registry is the one of the application.

use std::{collections::BTreeSet, path::Path, sync::Arc};

use gpui_kit::TestAppContext;
use webcyclone_core::{
    KeymapStore, Keys, Registry,
    api::{commands::Command, keymap::Platform},
    is_action, system_shortcuts,
};
use webcyclone_ui::GpuiRuntime;

use crate::support::{
    HAS_GIT, HAS_TERMINAL, HAS_THEMES, HAS_TREE, Profile, TOGGLE_THEME, TOGGLE_TREE,
};

const PLATFORMS: [Platform; 3] = [Platform::Macos, Platform::Windows, Platform::Linux];

/// Actions without a shortcut by default, and why.
const WITHOUT_SHORTCUT: [(&str, &[Platform], &str); 115] = [
    // Select Opened File of the window Project (UI-13, docs/decisions/0140): the keymap data has no keys for it
    // (navigate.selectInProjectView); New, Expand Selected and Collapse All Nodes have theirs.
    (
        "project-tree.select-opened-file",
        &PLATFORMS,
        "the data has no keys for it; the button of the title of the window Project and Find Action",
    ),
    // The menu of the window Project (UI-23, docs/decisions/0147): the keymap data has no keys for these actions
    // (project.copyRelativePath, project.findInFolder, project.revealInFinder); git's Show Diff of a row is the one of
    // vcs.showDiff, whose keys show the difference of the file in front.
    (
        "project-tree.copy-relative-path",
        &PLATFORMS,
        "the data has no keys for it; the menu of the window Project and Find Action",
    ),
    (
        "project-tree.find-in-directory",
        &PLATFORMS,
        "the data has no keys for it; the menu of the window Project and Find Action",
    ),
    (
        "project-tree.reveal-in-finder",
        &PLATFORMS,
        "the data has no keys for it; the menu of the window Project and Find Action",
    ),
    (
        "project-tree.open-in-terminal",
        &PLATFORMS,
        "the data has no keys for it (project.openInTerminal); the menu of the window Project and Find Action",
    ),
    (
        "git.show-file-diff",
        &PLATFORMS,
        "Cmd+D is Show Diff of the file in front; the menu of the window Project and Find Action",
    ),
    // More Tool Windows (UI-19, docs/decisions/0142): the button "…" of the left column; the keymap data has no keys
    // for the list of the tool windows.
    (
        "ui.more-tool-windows",
        &PLATFORMS,
        "the button \"…\" of the left column and Find Action",
    ),
    // The list of operations (UI-10, docs/decisions/0115): the reference IDE has no default keys for it either; a
    // click on the indicator opens it.
    (
        "ui.show-background-operations",
        &PLATFORMS,
        "a click on the indicator of operations; Find Action",
    ),
    // The changes of agents to the configuration (AG-4, docs/decisions/0094): what WebCyclone has and the data of
    // the keymaps does not; the notification of a change has Undo, Redo and Show Changes as its buttons.
    (
        "app.roll-back-agent-change",
        &PLATFORMS,
        "the data has no agents; Find Action and the button Undo of the notification",
    ),
    (
        "app.undo-agent-changes",
        &PLATFORMS,
        "the button Undo of the notification of a change of an agent",
    ),
    (
        "app.redo-agent-changes",
        &PLATFORMS,
        "the button Redo of the notification of a rollback",
    ),
    (
        "app.show-agent-changes",
        &PLATFORMS,
        "the button Show Changes of the notification of a change of an agent",
    ),
    // The tests of plugins (AG-11, docs/decisions/0098): the data of the keymaps has no tests of plugins.
    (
        "app.run-plugin-tests",
        &PLATFORMS,
        "the data has no tests of plugins; Find Action",
    ),
    // The actions of stage 3 that the keymap data of OpenIDEA (commit 5006e1934da26a991b6369120aef39681755a997,
    // src/platform/keymaps, see NOTICE) has no keys for (step 11 of stage 3, docs/decisions/0061); the others
    // are bound by their plugins (crates/builtin/git/src/keys.rs, the terminal) and the core.
    (
        "npm.toggle",
        &PLATFORMS,
        "the data has no window of npm; the button of the window shows it",
    ),
    (
        "npm.run",
        &PLATFORMS,
        "the data has no action of npm; Enter and a double click run a script",
    ),
    (
        "npm.stop",
        &PLATFORMS,
        "the data has no action of npm; the button of the window",
    ),
    (
        "npm.refresh",
        &PLATFORMS,
        "the data has no action of npm; the button of the window",
    ),
    (
        "git.refresh-log",
        &PLATFORMS,
        "the data has no keys for the refresh of the log; the button in the title of the window Git",
    ),
    (
        "git.stash",
        &PLATFORMS,
        "the data has no action for the stash (vcs.shelveSilently is a shelf, which WebCyclone has not)",
    ),
    ("git.unstash", &PLATFORMS, "the same as Stash Changes"),
    (
        "git.continue",
        &PLATFORMS,
        "the data has no keys to continue an operation; the list of branches has it while one waits",
    ),
    ("git.abort", &PLATFORMS, "the same as Continue"),
    (
        "git.branches",
        &[Platform::Macos],
        "the data has vcs.branches without keys on macOS; the status item of the branch opens the list",
    ),
    (
        "git.fetch",
        &PLATFORMS,
        "the data has vcs.fetch without keys",
    ),
    (
        "git.cancel",
        &PLATFORMS,
        "the data has no such action; the status item of the operation cancels it",
    ),
    // The tree of the branches (UI-24, docs/decisions/0149): the data has its actions (vcs.log.branches.*) without keys;
    // the reference gives Push and Compare the keys of other actions, which they have; Delete the keys of `$Delete`,
    // which the data does not name. The menu and the column run them.
    (
        "git.branch-checkout",
        &PLATFORMS,
        "the data has the actions of the tree of the branches without keys; its menu and its column",
    ),
    ("git.branch-new", &PLATFORMS, "the same"),
    ("git.branch-checkout-rebase", &PLATFORMS, "the same"),
    ("git.branch-checkout-update", &PLATFORMS, "the same"),
    ("git.branch-diff", &PLATFORMS, "the same"),
    ("git.branch-rebase", &PLATFORMS, "the same"),
    ("git.branch-merge", &PLATFORMS, "the same"),
    ("git.branch-update", &PLATFORMS, "the same"),
    ("git.branch-rename", &PLATFORMS, "the same"),
    ("git.branch-delete", &PLATFORMS, "the same"),
    ("git.branches-expand-all", &PLATFORMS, "the same"),
    ("git.branches-collapse-all", &PLATFORMS, "the same"),
    ("git.branches-toggle", &PLATFORMS, "the same"),
    // Review C of stage 3, finding 3 (docs/decisions/0064): Cmd+K on macOS, as its terminals.
    (
        "terminal.clear",
        &[Platform::Windows, Platform::Linux],
        "the terminals of Windows and Linux have no common keys for it; Ctrl+L of the shell clears the screen",
    ),
    // The projects (step 2 of stage 2a, docs/decisions/0040).
    (
        "app.open-project",
        &[Platform::Windows, Platform::Linux],
        "the source has Open… there without a shortcut (file.openProject); the window without a project \
         has a button",
    ),
    (
        "app.recent-projects",
        &PLATFORMS,
        "the source has no shortcut for the recent projects; the window without a project has a button",
    ),
    (
        "app.close-project",
        &PLATFORMS,
        "the source has no shortcut for Close Project; the close button of the window does it",
    ),
    (
        "ui.open-keymap-file",
        &PLATFORMS,
        "the source has no such action; the settings window has a button",
    ),
    (
        "ui.open-settings-file",
        &PLATFORMS,
        "the same as the keymap file",
    ),
    (
        "app.quit",
        &[Platform::Windows, Platform::Linux],
        "the system closes the last window with its own (docs/decisions/0018, question 21)",
    ),
    (
        "editor.save",
        &PLATFORMS,
        "the keys of saving in the source save all documents: they are the ones of editor.save-all",
    ),
    (
        "editor.keep-changes",
        &PLATFORMS,
        "the source has no such action; the bar of a conflict in the tab has a button",
    ),
    // The splits (step 10).
    (
        "ui.split-and-move-right",
        &[Platform::Windows, Platform::Linux],
        "the source has Split Right without a shortcut there; the mouse drags a tab there too",
    ),
    (
        "ui.split-and-move-left",
        &PLATFORMS,
        "the source has the action without a shortcut; the mouse drags a tab there too",
    ),
    (
        "ui.split-and-move-up",
        &PLATFORMS,
        "the same as Split and Move Right",
    ),
    (
        "ui.split-and-move-down",
        &PLATFORMS,
        "the same as Split and Move Right",
    ),
    (
        "ui.move-to-next-split",
        &PLATFORMS,
        "the source has the action without a shortcut; the mouse drags a tab there too",
    ),
    (
        "ui.next-split",
        &PLATFORMS,
        "the keys of the source, Alt+Tab, switch the windows of Windows and Linux, and Option with \
         Tab types on macOS (docs/plans/stage-2/report-step-10.md)",
    ),
    (
        "ui.previous-split",
        &PLATFORMS,
        "the same keys as Go to Next Split with Shift, and the same reason as there",
    ),
    (
        "editor.close-other-tabs",
        &PLATFORMS,
        "the source has the action without a shortcut",
    ),
    (
        "navigation.reopen-closed-tab",
        &PLATFORMS,
        "the source has the action without a shortcut",
    ),
    (
        "app.trust-project",
        &PLATFORMS,
        "the source has no such action; the notification of the language server has a button",
    ),
    (
        "app.plugin-permissions",
        &PLATFORMS,
        "the source has no such action; the notification of the plugins that ask has a button (docs/decisions/0078)",
    ),
    (
        "app.download-rust-compiler",
        &PLATFORMS,
        "the source has no such action; the notification of a port that needs the compiler has a button \
         (docs/decisions/0127)",
    ),
    (
        "lsp.restart",
        &PLATFORMS,
        "the source has no such action; the item of the status bar runs it",
    ),
    (
        "lsp.download",
        &PLATFORMS,
        "the source has no such action; the notification and the status bar run it",
    ),
    // The actions of the editor (step 4, docs/decisions/0029).
    (
        "editor.clone-caret-above",
        &PLATFORMS,
        "the source has a double tap of Alt held down with an arrow, the keymap cannot write it \
         (docs/decisions/0026)",
    ),
    ("editor.clone-caret-below", &PLATFORMS, "the same as above"),
    (
        "editor.start-new-line",
        &PLATFORMS,
        "Shift+Enter of the source types a line break in the editor, and the default keymaps take no \
         keys from typing (docs/decisions/0026)",
    ),
    (
        "editor.replace-match",
        &PLATFORMS,
        "the source has no keys for it; the find panel has a button and Enter in its field",
    ),
    (
        "editor.replace-all",
        &PLATFORMS,
        "the source has no keys for it; the find panel has a button",
    ),
    (
        "editor.indent",
        &PLATFORMS,
        "Tab indents as typing does, and the default keymaps take no keys from typing",
    ),
    (
        "editor.unindent",
        &PLATFORMS,
        "Shift+Tab unindents as typing does, the same as above",
    ),
    // Version control (steps 4–6 of stage 3, docs/decisions/0054, 0056, 0058).
    (
        "editor.toggle-annotations",
        &PLATFORMS,
        "the data has vcs.annotate without keys; Find Action runs it",
    ),
    (
        "git.toggle-diff-layout",
        &PLATFORMS,
        "the data has no keys to switch the layout of a difference; the bar of the tab has a button",
    ),
    (
        "git.diff-collapse-unchanged",
        &PLATFORMS,
        "the data has no keys to fold the unchanged lines of a difference; the bar of the tab has a button (UI-28)",
    ),
    (
        "git.include-all-in-commit",
        &PLATFORMS,
        "the data has no such action; Space checks a row of the window Commit",
    ),
    (
        "git.exclude-all-from-commit",
        &PLATFORMS,
        "the same as Include All Changes in Commit",
    ),
    // The window Commit and its shelf (UI-27, docs/decisions/0153): the data has keys for Rollback, Shelve, Unshelve,
    // Amend, Show Diff and Jump to Source; its buttons Refresh, Group by Directory, Select Opened File, Expand All and
    // Collapse All of the window Commit have no action with keys (`src/features/vcs/CommitView.tsx`), its Refresh
    // and its Delete of the shelf none either (`vcs.shelf.refresh`, `vcs.shelf.delete`).
    (
        "git.show-shelf",
        &PLATFORMS,
        "the data has no action that shows the shelf; the tab is clicked, or reached by Next Tab of Tool Window",
    ),
    (
        "git.refresh-commit-window",
        &PLATFORMS,
        "the button Refresh of the window Commit of the data has no action and no keys (vcs.refresh has none)",
    ),
    (
        "git.group-changes-by-directory",
        &PLATFORMS,
        "a menu item of the data without an action; the button of the strip runs it",
    ),
    (
        "git.select-opened-file-in-changes",
        &PLATFORMS,
        "a button of the data without an action; Select In of the data is another action",
    ),
    (
        "git.expand-all-in-commit-window",
        &PLATFORMS,
        "a button of the data without an action; the keys of Expand All of the data are the project view's",
    ),
    (
        "git.collapse-all-in-commit-window",
        &PLATFORMS,
        "the same as Expand All in Commit Window",
    ),
    (
        "git.unshelve-and-drop",
        &PLATFORMS,
        "the data has keys only for Unshelve; this one is a button and an item of the menu",
    ),
    (
        "git.drop-shelved",
        &PLATFORMS,
        "the data has no keys for the deletion of shelved changes (vcs.shelf.delete); it asks first",
    ),
    // What a person does to a third-party plugin (docs/decisions/0079, 0081): rare, from Find Action and the buttons
    // of the window Plugins; the data of the reference has no window of plugins.
    (
        "plugins.freeze",
        &PLATFORMS,
        "a plugin is frozen once, when its draft is ready; Find Action and the window Plugins run it",
    ),
    ("plugins.unfreeze", &PLATFORMS, "the same as Freeze Plugin"),
    // The port to Rust (docs/decisions/0130): once for a plugin, from Find Action and the window Plugins.
    ("plugins.port", &PLATFORMS, "the same as Freeze Plugin"),
    // The version in Rust turned on by a person, and the plugin that fell back (docs/decisions/0133): Find Action, the
    // window Plugins and the button of the notification run them.
    (
        "plugins.turn-on-rust",
        &PLATFORMS,
        "the same as Freeze Plugin",
    ),
    (
        "plugins.show-fell-back",
        &PLATFORMS,
        "the button Show in Plugins of the notification of a fall-back runs it",
    ),
    (
        "plugins.toggle",
        &PLATFORMS,
        "the data of the reference has no window of plugins; its button and Find Action show it",
    ),
    ("plugins.toggle-details", &PLATFORMS, "the same as Plugins"),
    ("plugins.reload", &PLATFORMS, "the same as Freeze Plugin"),
    ("plugins.disable", &PLATFORMS, "the same as Freeze Plugin"),
    ("plugins.enable", &PLATFORMS, "the same as Freeze Plugin"),
    (
        "plugins.review-permissions",
        &PLATFORMS,
        "the same as Freeze Plugin",
    ),
    (
        "plugins.revoke-permissions",
        &PLATFORMS,
        "the same as Freeze Plugin",
    ),
    (
        "plugins.show-folder",
        &PLATFORMS,
        "the same as Freeze Plugin",
    ),
    ("plugins.show-log", &PLATFORMS, "the same as Freeze Plugin"),
    // The recording of the calls of a plugin (docs/decisions/0095): rare, from Find Action, the window Plugins and
    // the button of its notification.
    ("plugins.record", &PLATFORMS, "the same as Freeze Plugin"),
    (
        "plugins.stop-recording",
        &PLATFORMS,
        "the same as Freeze Plugin",
    ),
    // Claude Code in a tab of the terminal (docs/decisions/0111, decision 4): from Find Action, no keys by default.
    (
        "agent.start-claude-code",
        &PLATFORMS,
        "the plan of step 5a gives it no keys: a person starts an agent from Find Action",
    ),
    // The console of the window Git (UI-25, docs/decisions/0150): the keymap data has no keys for the console of the
    // commands of git nor for the buttons of a console; Copy has the keys of the systems.
    (
        "git.show-console",
        &PLATFORMS,
        "the data has no keys for it; Find Action and the tab Console of the window Git",
    ),
    (
        "git.console-soft-wrap",
        &PLATFORMS,
        "the data has no keys for it; the button of the console and Find Action",
    ),
    (
        "git.console-scroll-to-end",
        &PLATFORMS,
        "the data has no keys for it; the button of the console and Find Action",
    ),
    (
        "git.console-clear",
        &PLATFORMS,
        "the data has no keys for it; the button of the console and Find Action",
    ), // The bar of the filters of the log and the panel of its commit (UI-26, docs/decisions/0151).
    (
        "git.log-toggle-regex",
        &PLATFORMS,
        "the data has no keys for the buttons of the field of the log; the button `.*` and Find Action",
    ),
    ("git.log-toggle-match-case", &PLATFORMS, "the same"),
    (
        "git.log-choose-branch",
        &PLATFORMS,
        "the data has no keys for the filters of the log; their buttons and Find Action",
    ),
    ("git.log-choose-user", &PLATFORMS, "the same"),
    ("git.log-choose-date", &PLATFORMS, "the same"),
    ("git.log-choose-paths", &PLATFORMS, "the same"),
    ("git.log-reset-branch", &PLATFORMS, "the same"),
    ("git.log-reset-user", &PLATFORMS, "the same"),
    ("git.log-reset-date", &PLATFORMS, "the same"),
    ("git.log-reset-paths", &PLATFORMS, "the same"),
    (
        "git.log-expand-all",
        &PLATFORMS,
        "the data has no keys for Expand All, Collapse All and Copy Path of the files of a commit of the log; the bar and the menu of the panel and Find Action",
    ),
    ("git.log-collapse-all", &PLATFORMS, "the same"),
    ("git.log-copy-path", &PLATFORMS, "the same"),
];

/// Keys of the system or of typing that the default keymaps take as the source does, and why
/// (docs/decisions/0031 and 0033: the owner keeps them, the Keymap page of the settings window says so).
const ACCEPTED_CLASHES: [(Platform, &str, &str); 9] = [
    // Step 13: as the reference has them; macOS switches the desktop with them by default.
    (Platform::Macos, "ui.next-tab", "ctrl-right"),
    (Platform::Macos, "ui.previous-tab", "ctrl-left"),
    // The same keys of Select Next Tab and Select Previous Tab in the tabs of a tool window (UI-25,
    // docs/decisions/0150), `db.nextResultTab` of the data.
    (Platform::Macos, "ui.next-tool-window-tab", "ctrl-right"),
    (Platform::Macos, "ui.previous-tool-window-tab", "ctrl-left"),
    (Platform::Macos, "editor.show-intentions", "alt-enter"),
    (Platform::Linux, "navigation.back", "ctrl-alt-left"),
    (Platform::Linux, "navigation.forward", "ctrl-alt-right"),
    (Platform::Linux, "editor.show-usages", "ctrl-alt-f7"),
    (Platform::Linux, "editor.reformat", "ctrl-alt-l"),
];

fn default_keymap(platform: Platform) -> toml::Table {
    let name = match platform {
        Platform::Macos => "default-macos.toml",
        Platform::Windows | Platform::Linux => "default-windows-linux.toml",
    };
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../core/keymaps")
        .join(name);
    let text = std::fs::read_to_string(path).unwrap();
    text.parse().unwrap()
}

/// An entry of the list of shortcuts that wait for their actions.
struct Pending {
    command: String,
    macos: Vec<String>,
    windows_linux: Vec<String>,
}

impl Pending {
    fn keys(&self, platform: Platform) -> &[String] {
        match platform {
            Platform::Macos => &self.macos,
            Platform::Windows | Platform::Linux => &self.windows_linux,
        }
    }
}

fn pending() -> Vec<Pending> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/plans/stage-2/keymap-pending.toml");
    let text = std::fs::read_to_string(path).unwrap();
    let table: toml::Table = text.parse().unwrap();
    let entries = table["actions"].as_array().unwrap().iter();
    let texts = |entry: &toml::Value, name: &str| -> Vec<String> {
        let list = entry[name]
            .as_array()
            .unwrap_or_else(|| panic!("{entry}: {name}"));
        list.iter()
            .map(|keys| keys.as_str().unwrap().to_owned())
            .collect()
    };
    entries
        .map(|entry| {
            for name in ["title", "requirement", "source"] {
                assert!(entry[name].is_str(), "{entry}: {name}");
            }
            assert!(entry["step"].is_integer(), "{entry}: step");
            Pending {
                command: entry["command"].as_str().unwrap().to_owned(),
                macos: texts(entry, "macos"),
                windows_linux: texts(entry, "windows-linux"),
            }
        })
        .collect()
}

fn registry(cx: &TestAppContext) -> Registry {
    Profile::new().start(cx).app.registry.clone()
}

/// The keymap of the application on another platform, without the file of the user.
fn keymap_on(
    platform: Platform,
    registry: &Registry,
    cx: &TestAppContext,
) -> Arc<webcyclone_core::Keymap> {
    let runtime = Arc::new(GpuiRuntime::new(cx.executor()));
    KeymapStore::new(registry.clone(), runtime, platform, None).keymap()
}

/// Every binding of the default keymaps of all platforms runs an action of the registry: a command
/// without required parameters. A binding of a command that is not there would wait silently.
#[gpui_kit::test]
fn ui1_every_binding_of_the_default_keymaps_runs_an_action_of_the_registry(
    cx: &mut TestAppContext,
) {
    let registry = registry(cx);
    for platform in PLATFORMS {
        let default = default_keymap(platform);
        let bindings = default["bindings"].as_array().unwrap();
        assert!(bindings.len() >= 2, "{platform:?}");
        for binding in bindings {
            let command = binding["command"].as_str().unwrap();
            let found = registry.find::<Command>(command);
            let found =
                found.unwrap_or_else(|| panic!("{platform:?}: {command} is not in the registry"));
            assert!(
                is_action(&found.value),
                "{platform:?}: {command} has parameters"
            );
        }
        let keymap = keymap_on(platform, &registry, cx);
        assert_eq!(keymap.problems(), [], "{platform:?}");
        assert_eq!(keymap.conflicts(), [], "{platform:?}");
        let clashes = keymap.clashes().iter();
        let clashes: Vec<_> = clashes
            .map(|clash| {
                (
                    clash.binding.command.as_str(),
                    clash.binding.keys.to_string(),
                )
            })
            .collect();
        let accepted = ACCEPTED_CLASHES.iter();
        let accepted = accepted.filter(|(on, _, _)| *on == platform);
        let accepted: Vec<_> = accepted
            .map(|(_, command, keys)| (*command, (*keys).to_owned()))
            .collect();
        assert_eq!(clashes, accepted, "{platform:?}");
    }
}

/// Every action of the registry has a shortcut on every platform, except the listed ones.
#[gpui_kit::test]
fn ui1_every_action_of_the_registry_has_a_shortcut_on_every_platform(cx: &mut TestAppContext) {
    let registry = registry(cx);
    let actions = registry.all::<Command>().into_iter();
    let actions: Vec<_> = actions.filter(|entry| is_action(&entry.value)).collect();
    let ids: BTreeSet<_> = actions
        .iter()
        .map(|entry| entry.value.id.as_str())
        .collect();
    for platform in PLATFORMS {
        let keymap = keymap_on(platform, &registry, cx);
        for id in &ids {
            let without = WITHOUT_SHORTCUT.iter();
            let mut without = without
                .filter(|(command, platforms, _)| command == id && platforms.contains(&platform));
            let shortcuts = keymap.shortcuts(id);
            match without.next() {
                Some((_, _, why)) => {
                    assert_eq!(shortcuts, [], "{platform:?}: {id} has none: {why}")
                }
                None => assert!(!shortcuts.is_empty(), "{platform:?}: {id} has no shortcut"),
            }
        }
    }
    // The ones of the built-in plugins come with them.
    let macos = keymap_on(Platform::Macos, &registry, cx);
    let shown = |command: &str| {
        macos
            .shortcuts(command)
            .iter()
            .map(Keys::to_string)
            .collect::<Vec<_>>()
    };
    assert_eq!(shown("ui.open-settings"), ["cmd-,"]);
    // The editor is a part of the core: its keys are in the keymaps of the core (step 3).
    assert_eq!(shown("editor.save-all"), ["cmd-s"]);
    assert_eq!(shown("editor.close-tab"), ["cmd-w"]);
    let windows = keymap_on(Platform::Windows, &registry, cx);
    let keys: Vec<_> = [
        "editor.save-all",
        "editor.close-tab",
        "editor.reload-from-disk",
    ]
    .into_iter()
    .map(|command| windows.shortcuts(command)[0].to_string())
    .collect();
    assert_eq!(keys, ["ctrl-s", "ctrl-f4", "ctrl-alt-y"]);
    if HAS_TREE {
        assert_eq!(shown(TOGGLE_TREE), ["cmd-1"]);
    }
    if HAS_THEMES {
        assert_eq!(shown(TOGGLE_THEME), ["ctrl-`"]);
        let linux = keymap_on(Platform::Linux, &registry, cx);
        let keys: Vec<_> = linux
            .shortcuts(TOGGLE_THEME)
            .iter()
            .map(Keys::to_string)
            .collect();
        assert_eq!(keys, ["ctrl-`"]);
    }
    // Stage 3 (docs/decisions/0061): the keys of the data of OpenIDEA.
    let on = |keymap: &webcyclone_core::Keymap, command: &str| -> Vec<String> {
        let shortcuts = keymap.shortcuts(command);
        shortcuts.iter().map(Keys::to_string).collect()
    };
    let linux = keymap_on(Platform::Linux, &registry, cx);
    assert_eq!(on(&macos, "editor.next-change"), ["ctrl-alt-shift-down"]);
    assert_eq!(on(&macos, "editor.revert-change"), ["alt-cmd-z"]);
    assert_eq!(on(&linux, "editor.revert-change"), ["ctrl-alt-z"]);
    if HAS_GIT {
        let table = [
            ("git.toggle-commit-window", "cmd-0", "alt-0"),
            ("git.toggle-log", "cmd-9", "alt-9"),
            ("git.commit", "cmd-k", "ctrl-k"),
            ("git.commit-and-push", "alt-cmd-k", "ctrl-alt-k"),
            ("git.push", "cmd-shift-k", "ctrl-shift-k"),
            ("git.pull", "cmd-t", "ctrl-t"),
            ("git.new-branch", "alt-cmd-n", "ctrl-alt-n"),
            ("git.show-diff", "cmd-d", "ctrl-d"),
            ("git.show-commit-diff", "cmd-d", "ctrl-d"),
        ];
        for (command, on_macos, on_linux) in table {
            assert_eq!(on(&macos, command), [on_macos], "{command}");
            assert_eq!(on(&linux, command), [on_linux], "{command}");
        }
        assert_eq!(on(&linux, "git.branches"), ["ctrl-shift-`"]);
        let next = ["f7", "ctrl-alt-shift-down"];
        assert_eq!(on(&macos, "git.next-difference"), next);
        assert_eq!(on(&linux, "git.next-difference"), next);
        let previous = ["shift-f7", "ctrl-alt-shift-up"];
        assert_eq!(on(&macos, "git.previous-difference"), previous);
    }
    if HAS_TERMINAL {
        assert_eq!(on(&macos, "terminal.toggle"), ["alt-f12"]);
        assert_eq!(on(&macos, "terminal.new-tab"), ["cmd-t"]);
        assert_eq!(on(&linux, "terminal.new-tab"), ["ctrl-shift-t"]);
        assert_eq!(on(&macos, "terminal.next-tab"), ["cmd-}"]);
        assert_eq!(on(&linux, "terminal.close-tab"), ["ctrl-f4"]);
    }
    for (command, _, _) in WITHOUT_SHORTCUT {
        assert!(ids.contains(command), "{command} is not an action any more");
    }
}

/// UI-1, RUN-1 (review C of stage 3, finding 3, docs/decisions/0064; question 10 of docs/decisions/0050): while
/// the focus is in the terminal no binding runs an action that writes to the repository, to the files or to the
/// network (`webcyclone_builtin_git::keys::WRITES`, one list), nor any other action of git: the keys with Cmd
/// mean there what they mean in the terminals of the system. Cmd+K there clears the terminal.
#[cfg(all(feature = "builtin-git", feature = "builtin-terminal"))]
#[gpui_kit::test]
fn ui1_run1_no_binding_writes_from_the_terminal(cx: &mut TestAppContext) {
    let registry = registry(cx);
    let mut terminal = webcyclone_core::ContextKeys::new();
    terminal.add("main-window");
    terminal.add("terminal");
    terminal.set("tool-window", "terminal.window");
    terminal.set("tool-window-content", "native");
    let writes = webcyclone_builtin_git::keys::WRITES;
    for write in writes {
        assert!(
            registry.find::<Command>(write).is_some(),
            "{write} is not a command any more"
        );
    }
    for platform in PLATFORMS {
        let keymap = keymap_on(platform, &registry, cx);
        for binding in keymap.bindings() {
            let runs_there = binding
                .when
                .as_ref()
                .is_none_or(|when| when.holds(&terminal));
            let is_write = writes.contains(&binding.command.as_str());
            assert!(
                !(runs_there && is_write),
                "{platform:?}: {} on {} writes from the terminal",
                binding.command,
                binding.keys
            );
            assert!(
                !(runs_there && binding.command.starts_with("git.")),
                "{platform:?}: {} on {} is an action of git in the terminal",
                binding.command,
                binding.keys
            );
        }
    }
    let macos = keymap_on(Platform::Macos, &registry, cx);
    let cmd_k: Vec<&str> = macos
        .bindings()
        .iter()
        .filter(|binding| binding.keys.to_string() == "cmd-k")
        .filter(|binding| {
            binding
                .when
                .as_ref()
                .is_none_or(|when| when.holds(&terminal))
        })
        .map(|binding| binding.command.as_str())
        .collect();
    assert_eq!(cmd_k, ["terminal.clear"], "Cmd+K in the terminal");
}

/// UI-1: macOS reports Shift with a key that is not a letter as the character it types (`cmd-}` for Cmd+Shift+],
/// `third_party/gpui-pre-macos/src/events.rs`), so a binding of `shift` with such a key never runs there. No
/// default binding of the core and of the built-in plugins is written so on macOS.
#[gpui_kit::test]
fn ui1_no_binding_on_macos_has_shift_with_a_key_that_is_not_a_letter(cx: &mut TestAppContext) {
    let registry = registry(cx);
    let keymap = keymap_on(Platform::Macos, &registry, cx);
    let bindings = keymap.bindings();
    assert!(bindings.len() > 100, "{}", bindings.len());
    for binding in bindings.iter() {
        for keystroke in binding.keys.to_string().split(' ') {
            let parts: Vec<&str> = keystroke.split('-').collect();
            // `cmd--` is Cmd with `-`: the last part is the key, an empty one means `-`.
            let key = match parts.last() {
                Some(&"") => "-",
                Some(key) => key,
                None => continue,
            };
            let has_shift = parts[..parts.len() - 1].contains(&"shift");
            let is_one_character = key.chars().count() == 1;
            let is_letter = key.chars().all(|c| c.is_ascii_lowercase());
            assert!(
                !(has_shift && is_one_character && !is_letter),
                "{} on {keystroke}: macOS reports Shift with `{key}` as the character it types",
                binding.command
            );
        }
    }
}

/// The shortcuts of the actions of stage 2 that are not there yet: they parse on their platforms, and the
/// test knows that their actions are not in the registry. When one comes, its shortcuts move into the
/// keymap.
#[gpui_kit::test]
fn ui1_the_shortcuts_that_wait_for_their_actions_are_known(cx: &mut TestAppContext) {
    let registry = registry(cx);
    let pending = pending();
    // The list shrinks as the actions come (steps 4, 6, 7, 8, 9 and 10 took theirs, step 13 the ones of
    // steps 9 and 10 that the keyboard cannot do without); the owner decides about the rest.
    assert!(pending.len() >= 4, "{}", pending.len());
    let mut commands = BTreeSet::new();
    for entry in &pending {
        let command = &entry.command;
        assert!(
            commands.insert(command.clone()),
            "{command} is twice in the list"
        );
        assert!(
            registry.find::<Command>(command).is_none(),
            "{command} is in the registry now: move its shortcuts from \
             docs/plans/stage-2/keymap-pending.toml into the keymap (part B of step 11)"
        );
        for platform in [Platform::Macos, Platform::Windows] {
            for text in entry.keys(platform) {
                let keys = Keys::parse(text)
                    .unwrap_or_else(|error| panic!("{command}: {text}: {error:?}"));
                assert_eq!(
                    keys.to_string(),
                    *text,
                    "{command}: written as the keymap prints it"
                );
            }
        }
    }
    // Search Everywhere is a double tap of Shift on every platform (step 8).
    for platform in PLATFORMS {
        let keymap = keymap_on(platform, &registry, cx);
        let keys = keymap.shortcuts("ui.search-everywhere");
        let doubled = keys.iter().map(Keys::doubled_modifier);
        assert_eq!(
            doubled.collect::<Vec<_>>(),
            [Some("shift")],
            "NAV-6, {platform:?}"
        );
    }
}

/// Keys print as they parse: the default keymaps, the list that waits and the shortcuts of the systems.
#[test]
fn ui1_keys_are_printed_as_they_are_parsed() {
    let mut texts: Vec<String> = Vec::new();
    for platform in PLATFORMS {
        let default = default_keymap(platform);
        let bindings = default["bindings"].as_array().unwrap().iter();
        texts.extend(bindings.map(|binding| binding["keys"].as_str().unwrap().to_owned()));
        texts.extend(
            system_shortcuts(platform)
                .iter()
                .map(|(keys, _)| keys.to_string()),
        );
    }
    for entry in pending() {
        texts.extend(entry.macos.into_iter().chain(entry.windows_linux));
    }
    assert!(texts.len() > 150, "{}", texts.len());
    for text in texts {
        let keys = Keys::parse(&text).unwrap_or_else(|error| panic!("{text}: {error:?}"));
        let printed = keys.to_string();
        assert_eq!(Keys::parse(&printed).unwrap(), keys, "{text}");
    }
}

/// Decision 0004: the data name neither the products they resemble nor their vendor.
#[test]
fn ui1_the_list_that_waits_has_no_foreign_names() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/plans/stage-2/keymap-pending.toml");
    let text = std::fs::read_to_string(path).unwrap().to_lowercase();
    for name in ["intellij", "jetbrains", "webstorm"] {
        assert!(!text.contains(name), "{name}");
    }
}

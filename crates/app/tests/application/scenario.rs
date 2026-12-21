//! The acceptance criterion of stage 1: any action runs from Find Action and by a shortcut (UI-1, UI-4).
//!
//! The actions are the ones in the registry, so a new one is tested without changing this file. What
//! an action does is compared with what it does when the core runs it directly, in all that a user can
//! see; different actions must be seen to do different things, else the test could not tell them apart.
//! All of it in every place where the action is available: what works in one place may not in another.
//!
//! What it costs (docs/plans/stage-2/report-step-4-scenario-speed.md): every run of an action needs a
//! place of its own as [`Place::start`] makes it, ~10 ms for the window and ~120 ms for a place with
//! tabs; the action itself takes ~10 ms, a [`State`] ~1 ms. So the time is a sum over the places of (the
//! actions available there) × (the runs of each) × (the start of the place). It grows linearly with the
//! actions, and not as their product with what the places prepare, as long as:
//! - a new action needs no test of its own: it is run once a way in every place where its condition
//!   holds, directly (twice: for [`ui4_different_actions_are_seen_to_do_different_things`] and beside the
//!   ways), from the palette, by the shortcut of the user and by each of its default shortcuts;
//! - its condition is as narrow as what it does, so it does not run where it cannot work;
//! - what it needs to change something is prepared in [`Place::start`] once for all the actions, without
//!   frames of its own ([`Running::without_frames`]): a step there is paid by every run, ~500 of them,
//!   so it costs a millisecond and not a frame for every key;
//! - the ways are checked in groups of at most [`PER_GROUP`] pairs of a place and an action, a test each,
//!   that nextest runs side by side: when the groups are full the tests say so, and a name more in
//!   `ways!` adds a group;
//! - what compares all the results of the places, or keeps one application for many checks, is one
//!   test and runs in [`THREADS`] threads.

use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

use gpui_kit::TestAppContext;
use webcyclone_core::{Binding, Condition, ContextKeys, Keys, Source, api::commands::Command};

use crate::support::{
    FILE, HAS_THEMES, HAS_TREE, Place, Profile, Running, State, plugins_with_actions, user_binding,
};

/// An action as its plugin contributes it.
struct Action {
    id: String,
    plugin: String,
    title: String,
    condition: Option<Condition>,
}

/// Asks the registry and not the catalog of the core: the palette is made of the catalog, so what is
/// lost there would be lost for the test too. The rule of what an action is comes from `commands.wit`.
fn actions(running: &Running) -> Vec<Action> {
    let registry = &running.app.registry;
    let commands = registry.all::<Command>().into_iter();
    let actions = commands.filter(|entry| {
        let mut parameters = entry.value.parameters.iter();
        parameters.all(|parameter| !parameter.required)
    });
    let actions: Vec<_> = actions
        .map(|entry| {
            let command = &entry.value;
            let condition = command.condition.as_deref().map(Condition::parse);
            Action {
                id: command.id.clone(),
                plugin: entry.plugin.to_string(),
                title: registry.text(entry.plugin.as_str(), &command.title_key, "en"),
                condition: condition.transpose().expect("the condition is right"),
            }
        })
        .collect();
    let plugins: BTreeSet<_> = actions.iter().map(|action| &action.plugin).collect();
    assert!(plugins.len() >= plugins_with_actions(), "{plugins:?}");
    actions
}

/// The places and what conditions see there.
struct Places(Vec<(Place, ContextKeys)>);

impl Places {
    fn new(cx: &TestAppContext) -> Self {
        let places = Place::all().map(|place| {
            let running = place.start(&Profile::new(), cx);
            (place, running.context())
        });
        Self(places.collect())
    }

    /// Where a condition holds.
    fn of(&self, what: &str, condition: Option<&Condition>) -> Vec<Place> {
        let places = self.0.iter().filter(|(_, context)| {
            let mut condition = condition.iter();
            condition.all(|condition| condition.holds(context))
        });
        let places: Vec<_> = places.map(|(place, _)| *place).collect();
        assert!(!places.is_empty(), "{what} works in none of the places");
        places
    }

    fn holds(&self, place: Place, condition: Option<&Condition>) -> bool {
        let (_, context) = self.0.iter().find(|(there, _)| *there == place).unwrap();
        condition.is_none_or(|condition| condition.holds(context))
    }
}

/// Actions that may leave all as it was, and why.
const MAY_CHANGE_NOTHING: [(&str, &str); 9] = [
    (
        "ui.show-background-operations",
        "no operation runs long enough in the places of the test: there is no indicator, and the list opens only \
     with one (crates/app/tests/shell/operations.rs opens it, UI-10)",
    ),
    (
        "app.plugin-permissions",
        "no third-party plugin asks for permissions in the places of the test: there is no question to show \
     (crates/app/tests/application/permissions.rs shows it)",
    ),
    (
        "app.next-project",
        "the place has one project, which is the next one itself (crates/app/tests/application/tabs.rs \
     goes round two and three)",
    ),
    ("app.previous-project", "the same"),
    (
        "editor.complete",
        "the project of the test has no language server: the question has no answer (crates/app/tests/lsp)",
    ),
    ("editor.parameter-info", "the same"),
    ("editor.quick-documentation", "the same"),
    (
        "editor.previous-error",
        "without problems it says what Next Highlighted Error says: there are none (crates/app/tests/lsp)",
    ),
    (
        "lsp.restart",
        "the project of the test has no language server: with a TypeScript file open it was looked for \
     already, and the restart finds none again (crates/app/tests/lsp)",
    ),
];

fn may_change_nothing(action: &str) -> bool {
    MAY_CHANGE_NOTHING.iter().any(|(id, _)| *id == action)
}

/// Actions that may change nothing in one place, and why: in the others they are checked.
const MAY_CHANGE_NOTHING_IN: [(Place, &str, &str); 1] = [(
    Place::Npm,
    "ui.expand-selected",
    "the selected node is a script, which has nothing below it to expand; in the tree of the project it expands \
     `src` (UI-13, crates/app/tests/application/project_window.rs)",
)];

fn may_change_nothing_in(place: Place, action: &str) -> bool {
    let exempt = MAY_CHANGE_NOTHING_IN.iter();
    exempt
        .into_iter()
        .any(|(there, id, _)| *there == place && *id == action)
}

/// Actions that do in a place what another one does there, by what they are, and why: the test does not
/// tell them apart there. They differ in the other places.
const ALIKE: [(Place, &str, &str, &str); 20] = [
    (
        Place::Window,
        "ui.jump-to-last-tool-window",
        "editor.toggle-problems",
        "Problems had the focus last and is shown: both give it the focus",
    ),
    (
        Place::Editor,
        "ui.jump-to-last-tool-window",
        "editor.toggle-problems",
        "the same as in the window",
    ),
    (
        Place::Diff,
        "ui.jump-to-last-tool-window",
        "editor.toggle-problems",
        "the same as in the window",
    ),
    // The project of the place is a repository and is not trusted: the network is refused alike (SEC-2,
    // docs/decisions/0053, 0057).
    (
        Place::Diff,
        "git.fetch",
        "git.pull",
        "the project is not trusted: both are refused with the same notice",
    ),
    (Place::Diff, "git.fetch", "git.push", "the same"),
    (Place::Diff, "git.pull", "git.push", "the same"),
    // The window Commit (step 6 of stage 3, docs/decisions/0058): the project of the place is not trusted, so
    // both are refused in the window with the same words.
    (
        Place::Diff,
        "git.commit",
        "git.commit-and-push",
        "the project is not trusted: the window Commit says so for both",
    ),
    // The stash is refused there alike too (SEC-2, docs/decisions/0059).
    (
        Place::Diff,
        "git.stash",
        "git.fetch",
        "the project is not trusted: the stash is refused with the same notice",
    ),
    (Place::Diff, "git.stash", "git.pull", "the same"),
    (Place::Diff, "git.stash", "git.push", "the same"),
    (Place::Diff, "git.unstash", "git.fetch", "the same"),
    (Place::Diff, "git.unstash", "git.pull", "the same"),
    (Place::Diff, "git.unstash", "git.push", "the same"),
    (Place::Diff, "git.stash", "git.unstash", "the same"),
    (
        Place::ToolWindow,
        "ui.hide-active-tool-window",
        "project-tree.toggle",
        "the tree has the focus: both hide it",
    ),
    (
        Place::ToolWindow,
        "terminal.toggle",
        "project-tree.open-in-terminal",
        "both show the terminal with a new shell, in the root and in `src`: the state does not have the directory of a \
         shell (project_menu::ui23_open_in_terminal_opens_a_shell_in_the_directory_of_the_row)",
    ),
    (
        Place::ToolWindow,
        "project-tree.copy",
        "project-tree.copy-path",
        "both put the absolute path of `src` on the clipboard; Paste copies what Copy took \
         (project_menu::ui23_copy_and_paste_copies_and_asks_for_a_name_that_is_taken)",
    ),
    (
        Place::Editor,
        "ui.previous-split",
        "ui.next-split",
        "with two splits the one before is the one after",
    ),
    (
        Place::Terminal,
        "ui.hide-active-tool-window",
        "terminal.toggle",
        "the terminal has the focus: both hide it",
    ),
    (
        Place::Npm,
        "ui.hide-active-tool-window",
        "npm.toggle",
        "the window of scripts has the focus: both hide it",
    ),
];

/// Whether a condition names the key context of the terminal (`terminal`, as a key, not as a value).
fn names_terminal(condition: &Condition) -> bool {
    match condition {
        Condition::Key(key) | Condition::Equal { key, .. } => key == "terminal",
        Condition::Not(inner) => names_terminal(inner),
        Condition::All(all) | Condition::Any(all) => all.iter().any(names_terminal),
    }
}

/// Whether keys reach the bindings where the focus is in the terminal (docs/decisions/0052, 0055): its shell
/// takes the others. The IDE keeps the ones with Cmd, a double tap of a modifier, and the keys of a binding
/// whose condition — its own and the one of its command — names `terminal`.
fn reach_the_ide_in_the_terminal(keys: &Keys, bindings: &[Binding]) -> bool {
    let first = &keys.keystrokes()[0];
    let same = bindings.iter().filter(|binding| binding.keys == *keys);
    first.modifiers.cmd
        || keys.doubled_modifier().is_some()
        || same
            .into_iter()
            .any(|binding| binding.when.as_ref().is_some_and(names_terminal))
}

fn alike(place: Place, action: &str, other: &str) -> bool {
    let mut alike = ALIKE.iter();
    alike.any(|(there, one, another, _)| {
        *there == place && [*one, *another] == [action, other]
            || *there == place && [*one, *another] == [other, action]
    })
}

/// What is seen after the core ran an action, and what was seen before.
fn run_directly(
    action: &str,
    place: Place,
    profile: &Rc<Profile>,
    cx: &TestAppContext,
) -> [State; 2] {
    let running = place.start(profile, cx);
    let before = running.state();
    running.app.runner.run(action, &running.context());
    running.settle();
    [before, running.state()]
}

/// The threads of a test that cannot be split into tests: it compares all its results, or keeps an
/// application for many checks.
const THREADS: usize = 6;

/// Does `work` for every item in [`THREADS`] threads, each with an application context of its own as a
/// test of GPUI has it, with a seed from the one of the test; the results are in the order of the items.
fn in_threads<T: Sync, R: Send>(
    cx: &TestAppContext,
    items: &[T],
    work: impl Fn(&T, &TestAppContext) -> R + Sync,
) -> Vec<R> {
    let seeds: Vec<u64> = (0..THREADS)
        .map(|_| cx.executor().rng().random_range(0..u64::MAX))
        .collect();
    let mut results: Vec<(usize, R)> = std::thread::scope(|scope| {
        let threads = seeds.into_iter().enumerate().map(|(thread, seed)| {
            let work = &work;
            scope.spawn(move || {
                let dispatcher = gpui_kit::TestDispatcher::new(seed);
                let cx = TestAppContext::build(dispatcher.clone(), None);
                // Every `THREADS`-th item: the costly places are spread among the threads.
                let mine = items.iter().enumerate().skip(thread).step_by(THREADS);
                let results: Vec<_> = mine.map(|(index, item)| (index, work(item, &cx))).collect();
                cx.run_until_parked();
                cx.update(|cx| {
                    cx.background_executor().forbid_parking();
                    cx.quit();
                });
                cx.run_until_parked();
                drop(cx);
                dispatcher.drain_tasks();
                results
            })
        });
        let threads: Vec<_> = threads.collect();
        let joined = threads.into_iter().map(|thread| thread.join());
        let joined =
            joined.map(|results| results.unwrap_or_else(|panic| std::panic::resume_unwind(panic)));
        joined.flatten().collect()
    });
    results.sort_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

/// Every action changes something the test sees, in every place where it is available, and different
/// actions change different things there: else the test would not notice that one action runs instead
/// of another. All the results of a place are compared, so it is one test.
#[gpui_kit::test]
fn ui4_different_actions_are_seen_to_do_different_things(cx: &mut TestAppContext) {
    let places = Places::new(cx);
    let actions = actions(&Profile::new().start(cx));
    // What may change nothing looks like the others that change nothing.
    let pairs: Vec<(Place, &Action)> = Place::all()
        .flat_map(|place| actions.iter().map(move |action| (place, action)))
        .filter(|(_, action)| !may_change_nothing(&action.id))
        .filter(|(place, action)| !may_change_nothing_in(*place, &action.id))
        .filter(|(place, action)| places.holds(*place, action.condition.as_ref()))
        .collect();
    // Profiles of their own: the actions change the files of the user.
    let results = in_threads(cx, &pairs, |(place, action), cx| {
        run_directly(&action.id, *place, &Profile::new(), cx)
    });
    let mut seen: Vec<(Place, &str, &State)> = Vec::new();
    for ((place, action), [before, result]) in pairs.iter().zip(&results) {
        assert_ne!(
            before, result,
            "{} in {place:?} changes nothing the test sees: add what it changes to `State`",
            action.id
        );
        let same = |(there, other_action, other): &&(Place, &str, &State)| {
            there == place && *other == result && !alike(*place, &action.id, other_action)
        };
        if let Some((_, other, _)) = seen.iter().find(same) {
            panic!("{} and {other} look the same in {place:?}", action.id);
        }
        seen.push((*place, &action.id, result));
    }
}

/// `ctrl-alt-f1`, …, `ctrl-alt-f35`, `ctrl-alt-shift-f1`, …, `ctrl-shift-cmd-f35`: keys of the user for the
/// actions, one each.
fn keys_of_the_user() -> Vec<String> {
    // A fifth set since step 8 of stage 3: the actions of the stage are more than 140.
    let modifiers = [
        "ctrl-alt",
        "ctrl-alt-shift",
        "ctrl-shift",
        "ctrl-alt-cmd",
        "ctrl-shift-cmd",
        // A sixth since step 6a: the trees of the tool windows (UI-13).
        "ctrl-alt-shift-cmd",
        // A seventh since step 6b: the tree of the branches and the console of the window Git (UI-24, UI-25).
        "alt-shift-cmd",
        // An eighth since the bar of the filters of the log and the window Commit with its shelf (UI-26, UI-27).
        "alt-shift",
    ]
    .into_iter();
    let keys = modifiers.flat_map(|modifiers| (1..=35).map(move |n| format!("{modifiers}-f{n}")));
    keys.collect()
}

/// The keymap of the user that gives every action a shortcut of its own.
fn keymap_of_the_user(actions: &[Action]) -> String {
    let keys = keys_of_the_user();
    assert!(actions.len() <= keys.len(), "more keys are needed");
    let bindings = actions.iter().zip(&keys);
    bindings
        .map(|(action, keys)| user_binding(keys, &action.id))
        .collect()
}

/// What all the actions share: a title of their own, a place where they work, a keymap without
/// conflicts, and room for the shortcuts of the user (docs/decisions/0004).
#[gpui_kit::test]
fn ui1_ui4_every_action_has_a_title_of_its_own_and_may_have_a_shortcut(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    let actions = actions(&running);
    let mut titles = BTreeMap::new();
    for action in &actions {
        assert_ne!(action.title.trim(), "", "{} has no title", action.id);
        let other = titles.insert(&action.title, &action.id);
        assert_eq!(other, None, "{} has the same title", action.id);
    }

    let keymap = running.app.keymap.keymap();
    let places = Places::new(cx);
    for action in &actions {
        if AVAILABLE_ELSEWHERE
            .iter()
            .any(|(command, _)| *command == action.id)
        {
            continue;
        }
        places.of(&action.id, action.condition.as_ref());
    }
    // `when` holds where the binding works and its action is available.
    for binding in keymap.bindings() {
        if PRESSED_ELSEWHERE
            .iter()
            .any(|(command, _)| *command == binding.command)
        {
            continue;
        }
        let what = format!("{} of {}", binding.keys, binding.command);
        places.of(&what, binding.when.as_ref());
    }
    // Else a binding would not run its action where a stronger one works.
    assert_eq!(keymap.conflicts(), []);
    let sources: Vec<_> = keymap
        .bindings()
        .iter()
        .map(|binding| &binding.source)
        .collect();
    assert!(sources.contains(&&Source::Default), "{sources:?}");
    let of_plugins = |source: &&Source| matches!(source, Source::Plugin(_));
    assert_eq!(sources.iter().any(of_plugins), HAS_TREE, "{sources:?}");
    let has_shortcut = |action: &&Action| !keymap.shortcuts(&action.id).is_empty();
    let with_shortcuts = actions.iter().filter(has_shortcut).count();
    assert!(
        with_shortcuts < actions.len() || !HAS_THEMES,
        "some action has no shortcut by default"
    );

    let profile = Profile::new();
    std::fs::write(profile.keymap(), keymap_of_the_user(&actions)).unwrap();
    let running = profile.start(cx);
    let keymap = running.app.keymap.keymap();
    assert_eq!(keymap.problems(), []);
    assert_eq!(keymap.conflicts(), []);
}

/// The bindings whose condition holds in none of the places, with the test that presses them instead: a place
/// more would be paid by every action (the header).
const PRESSED_ELSEWHERE: [(&str, &str); 20] = [
    (
        // Shift+Enter on a file of the window Project (docs/decisions/0147), see `AVAILABLE_ELSEWHERE`.
        "project-tree.open-in-right-split",
        "project_menu::ui23_open_in_right_split_opens_the_file_on_the_right",
    ),
    (
        // Cmd+D with the focus in the window Commit (docs/decisions/0061).
        "git.show-commit-diff",
        "commit::git2_ui1_the_keys_of_show_diff_in_the_window_commit_show_its_change",
    ),
    (
        // Alt+F7 with the focus in Find in Files (docs/decisions/0145).
        "ui.open-in-find-window",
        "find_in_files::ui21_open_in_find_window_is_a_command_with_its_keys",
    ),
    // The keys of the tabs of a tool window and of Copy in the console of the window Git (UI-25,
    // docs/decisions/0150), see `AVAILABLE_ELSEWHERE`.
    (
        "ui.next-tool-window-tab",
        "git_console::ui25_the_next_and_the_previous_tab_by_keys_and_from_find_action",
    ),
    (
        "ui.previous-tool-window-tab",
        "git_console::ui25_the_next_and_the_previous_tab_by_keys_and_from_find_action",
    ),
    (
        "git.console-copy",
        "git_console::ui25_the_text_is_selected_and_copied",
    ),
    (
        // Cmd+D and Cmd+Shift+K with the focus in the tree of the branches (UI-24, docs/decisions/0149).
        "git.branch-compare",
        "git_branches::ui24_the_actions_of_the_tree_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.branch-push",
        "git_branches::ui24_the_actions_of_the_tree_from_find_action_the_keys_and_the_buttons",
    ),
    // The keys of the data in the window Commit and its shelf (UI-27, docs/decisions/0153), see `AVAILABLE_ELSEWHERE`.
    (
        "git.rollback",
        "commit_window::ui27_the_commands_of_the_tab_commit_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.shelve",
        "commit_window::ui27_the_commands_of_the_tab_commit_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.toggle-amend",
        "commit_window::ui27_the_commands_of_the_tab_commit_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.jump-to-change-source",
        "commit_window::ui27_the_commands_of_the_tab_commit_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.unshelve",
        "commit_window::ui27_the_actions_of_the_shelf_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.show-shelved-diff",
        "commit_window::ui27_the_actions_of_the_shelf_from_find_action_the_keys_and_the_buttons",
    ),
    (
        // The keys of the previous and the next file in a difference opened from a list (UI-28, docs/decisions/0154),
        // see `AVAILABLE_ELSEWHERE`.
        "git.diff-previous-file",
        "diff::ui28_the_files_of_the_window_commit_from_the_bar_the_keys_and_find_action",
    ),
    (
        "git.diff-next-file",
        "diff::ui28_the_files_of_the_window_commit_from_the_bar_the_keys_and_find_action",
    ),
    // Cmd+F, Cmd+D, F4 and Copy Revision Number in the log of the window Git (UI-26, docs/decisions/0151), see
    // `AVAILABLE_ELSEWHERE`.
    (
        "git.log-jump-to-source",
        "git_log_filters::ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.log-focus-search",
        "git_log_filters::ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.log-show-diff",
        "git_log_filters::ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.log-copy-revision",
        "git_log_filters::ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons",
    ),
];

/// The actions whose condition holds in none of the places, with the test that runs them from the menu, by their keys
/// and from Find Action instead: they work on a file selected in the window Project, where the place `ToolWindow` has
/// a directory selected for Expand Selected; a place more would be paid by every action (the header).
const AVAILABLE_ELSEWHERE: [(&str, &str); 55] = [
    (
        "project-tree.open-in-right-split",
        "project_menu::ui23_open_in_right_split_opens_the_file_on_the_right",
    ),
    (
        "git.show-file-diff",
        "project_menu::ui23_show_diff_of_the_selected_file_opens_its_difference",
    ), // The tree of the branches of the window Git (UI-24, docs/decisions/0149): with the focus in it. Its menu, buttons,
    // keys and Find Action run them there; what each does on a repository: tests/builtin/git/branch_tree.rs.
    (
        "git.branch-checkout",
        "git_branches::ui24_the_actions_of_the_tree_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.branch-new",
        "git_branches::ui24_the_actions_of_the_tree_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.branch-checkout-rebase",
        "git_branches::ui24_the_actions_of_the_tree_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.branch-checkout-update",
        "git_branches::ui24_the_actions_of_the_tree_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.branch-compare",
        "git_branches::ui24_the_actions_of_the_tree_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.branch-diff",
        "git_branches::ui24_the_actions_of_the_tree_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.branch-rebase",
        "git_branches::ui24_the_actions_of_the_tree_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.branch-merge",
        "git_branches::ui24_the_actions_of_the_tree_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.branch-update",
        "git_branches::ui24_the_actions_of_the_tree_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.branch-push",
        "git_branches::ui24_the_actions_of_the_tree_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.branch-rename",
        "git_branches::ui24_the_actions_of_the_tree_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.branch-delete",
        "git_branches::ui24_the_actions_of_the_tree_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.branches-expand-all",
        "git_branches::ui24_the_actions_of_the_tree_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.branches-collapse-all",
        "git_branches::ui24_the_actions_of_the_tree_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.branches-toggle",
        "git_branches::ui24_the_actions_of_the_tree_from_find_action_the_keys_and_the_buttons",
    ),
    // The previous and the next file of a difference opened from a list (UI-28, docs/decisions/0154): the place `Diff`
    // shows one file. Its bar, keys and Find Action run them on the files of the window Commit.
    (
        "git.diff-previous-file",
        "diff::ui28_the_files_of_the_window_commit_from_the_bar_the_keys_and_find_action",
    ),
    (
        "git.diff-next-file",
        "diff::ui28_the_files_of_the_window_commit_from_the_bar_the_keys_and_find_action",
    ),
    // The tabs in the title of a tool window and the console of the window Git (UI-25, docs/decisions/0150): only the
    // window Git has tabs, and no place has its focus; a place more would be paid by every action.
    (
        "ui.next-tool-window-tab",
        "git_console::ui25_the_next_and_the_previous_tab_by_keys_and_from_find_action",
    ),
    (
        "ui.previous-tool-window-tab",
        "git_console::ui25_the_next_and_the_previous_tab_by_keys_and_from_find_action",
    ),
    (
        "git.console-soft-wrap",
        "git_console::ui25_soft_wrap_wraps_a_long_line",
    ),
    (
        "git.console-scroll-to-end",
        "git_console::ui25_the_console_follows_its_end_until_the_person_scrolls",
    ),
    (
        "git.console-clear",
        "git_console::ui25_clear_empties_the_console",
    ),
    (
        "git.console-copy",
        "git_console::ui25_the_text_is_selected_and_copied",
    ),
    // The bar of the filters of the log and the panel of its commit (UI-26, docs/decisions/0151): with the focus in the
    // log of the window Git, which no place has.
    (
        "git.log-focus-search",
        "git_log_filters::ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.log-toggle-regex",
        "git_log_filters::ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.log-toggle-match-case",
        "git_log_filters::ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.log-choose-branch",
        "git_log_filters::ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.log-choose-user",
        "git_log_filters::ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.log-choose-date",
        "git_log_filters::ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.log-choose-paths",
        "git_log_filters::ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.log-reset-branch",
        "git_log_filters::ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.log-reset-user",
        "git_log_filters::ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.log-reset-date",
        "git_log_filters::ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.log-reset-paths",
        "git_log_filters::ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.log-show-diff",
        "git_log_filters::ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.log-expand-all",
        "git_log_filters::ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.log-collapse-all",
        "git_log_filters::ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.log-jump-to-source",
        "git_log_filters::ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.log-copy-path",
        "git_log_filters::ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.log-copy-revision",
        "git_log_filters::ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons",
    ),
    // The window Commit and its shelf (UI-27, docs/decisions/0153): with the focus in the window, its tab Commit or its
    // tab Shelf; no place has it, and a place more would be paid by every action. What each does on a repository:
    // tests/builtin/git/commit.rs and shelve.rs.
    (
        "git.refresh-commit-window",
        "commit_window::ui27_the_commands_of_the_tab_commit_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.rollback",
        "commit_window::ui27_the_commands_of_the_tab_commit_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.shelve",
        "commit_window::ui27_the_commands_of_the_tab_commit_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.group-changes-by-directory",
        "commit_window::ui27_the_commands_of_the_tab_commit_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.select-opened-file-in-changes",
        "commit_window::ui27_the_commands_of_the_tab_commit_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.expand-all-in-commit-window",
        "commit_window::ui27_the_commands_of_the_tab_commit_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.collapse-all-in-commit-window",
        "commit_window::ui27_the_commands_of_the_tab_commit_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.jump-to-change-source",
        "commit_window::ui27_the_commands_of_the_tab_commit_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.toggle-amend",
        "commit_window::ui27_the_commands_of_the_tab_commit_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.unshelve",
        "commit_window::ui27_the_actions_of_the_shelf_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.unshelve-and-drop",
        "commit_window::ui27_the_actions_of_the_shelf_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.drop-shelved",
        "commit_window::ui27_the_actions_of_the_shelf_from_find_action_the_keys_and_the_buttons",
    ),
    (
        "git.show-shelved-diff",
        "commit_window::ui27_the_actions_of_the_shelf_from_find_action_the_keys_and_the_buttons",
    ),
];

/// The pairs of a place and an action that one test checks at most: ~0.5 s a pair, four starts of the place
/// and more with more default shortcuts.
const PER_GROUP: usize = 7;

/// The tests of the ways to run an action: each checks every `GROUPS`-th pair.
macro_rules! ways {
    ($($test:ident),* $(,)?) => {
        const GROUPS: usize = [$(stringify!($test)),*].len();
        ways!(@each 0, $($test),*);
    };
    (@each $group:expr, $test:ident $(, $rest:ident)*) => {
        #[gpui_kit::test]
        fn $test(cx: &mut TestAppContext) {
            every_way($group, cx);
        }
        ways!(@each $group + 1 $(, $rest)*);
    };
    (@each $group:expr) => {};
}

ways!(
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_1,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_2,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_3,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_4,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_5,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_6,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_7,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_8,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_9,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_10,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_11,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_12,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_13,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_14,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_15,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_16,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_17,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_18,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_19,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_20,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_21,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_22,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_23,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_24,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_25,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_26,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_27,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_28,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_29,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_30,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_31,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_32,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_33,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_34,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_35,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_36,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_37,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_38,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_39,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_40,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_41,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_42,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_43,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_44,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_45,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_46,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_47,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_48,
    // The window Commit (step 6 of stage 3) and the window Git, the stash and the conflicts (step 8).
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_49,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_50,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_51,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_52,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_53,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_54,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_55,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_56,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_57,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_58,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_59,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_60,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_61,
    // The window Plugins and what a person does to a plugin (step 11 of stage 4, docs/decisions/0081).
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_62,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_63,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_64,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_65,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_66,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_67,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_68,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_69,
    // The changes of agents to the configuration (step 6 of stage 5, docs/decisions/0094).
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_70,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_71,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_72,
    // The recording of the calls of a plugin (step 7 of stage 5, docs/decisions/0095).
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_73,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_74,
    // The tests of plugins, Run Plugin Tests (step 8 of stage 5, docs/decisions/0098).
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_75,
    // Agent: Start Claude Code (step 5a, docs/decisions/0112).
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_76,
    // Download the Rust Compiler (step 4 of stage 6, docs/decisions/0127).
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_77,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_78,
    // Turn On the Rust Version and Show in Plugins (step 7 of stage 6, docs/decisions/0133).
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_79,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_80,
    // The buttons of the window Project and the trees (step 6a, docs/decisions/0140).
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_81,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_82,
    // More Tool Windows, the button "…" of the left column (step 6a, docs/decisions/0142).
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_83,
    // Open in Find Window of Find in Files (step 6a, docs/decisions/0145).
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_84,
    // The menu of the window Project (step 6a, docs/decisions/0147).
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_85,
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_86,
    // Show Shelf of the window Commit, in every place (UI-27, docs/decisions/0153).
    ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_87,
);

/// In every place where an action is available, it is found by its title and runs from the palette, by
/// the shortcut the user gave it and by each of its default shortcuts, as when the core runs it. With the
/// keymap of the user everywhere: the palette shows its shortcuts.
fn every_way(group: usize, cx: &TestAppContext) {
    let (actions, bindings) = {
        let running = Profile::new().start(cx);
        let bindings: Vec<Binding> = running.app.keymap.keymap().bindings().to_vec();
        (actions(&running), bindings)
    };
    let keys = keys_of_the_user();
    let file = keymap_of_the_user(&actions);
    let with_file = || {
        let profile = Profile::new();
        std::fs::write(profile.keymap(), &file).unwrap();
        profile
    };
    let places = Places::new(cx);
    let pairs: Vec<(Place, usize)> = Place::all()
        .flat_map(|place| (0..actions.len()).map(move |index| (place, index)))
        .filter(|&(place, index)| places.holds(place, actions[index].condition.as_ref()))
        .collect();
    assert!(
        pairs.len() <= GROUPS * PER_GROUP,
        "{} pairs of a place and an action: one more test in `ways!`",
        pairs.len()
    );

    for &(place, index) in pairs.iter().skip(group).step_by(GROUPS) {
        let action = &actions[index];
        let what = format!("{} in {place:?}", action.id);
        let [_, expected] = run_directly(&action.id, place, &with_file(), cx);

        let running = place.start(&with_file(), cx);
        running.open_palette();
        // Key after key in find_action.rs.
        running.input_at_once(&action.title);
        let found = running.found();
        assert!(found.contains(&action.title), "{what}: {found:?}");
        assert_eq!(
            running.highlighted().as_deref(),
            Some(&*action.title),
            "{what}: the title itself is the best match"
        );
        running.press("enter");
        assert_eq!(running.state(), expected, "{what} from the palette");
        assert_eq!(running.messages(), [""; 0], "{what}");

        // In the terminal the keys of the user, without Cmd, are the shell's, unless the action is one of
        // the terminal (the condition of its command names it).
        let of_the_terminal = action.condition.as_ref().is_some_and(names_terminal);
        if place != Place::Terminal || of_the_terminal {
            let running = place.start(&with_file(), cx);
            running.press(&keys[index]);
            assert_eq!(running.state(), expected, "{} of {what}", keys[index]);
        }

        let defaults = bindings
            .iter()
            .filter(|binding| binding.command == action.id);
        let defaults = defaults.filter(|binding| {
            place != Place::Terminal || reach_the_ide_in_the_terminal(&binding.keys, &bindings)
        });
        for binding in defaults.filter(|binding| places.holds(place, binding.when.as_ref())) {
            let running = place.start(&with_file(), cx);
            running.press_keys(&binding.keys);
            assert_eq!(running.state(), expected, "{} of {what}", binding.keys);
        }
    }
}

/// The other way round: what the palette offers is what the registry has. Every place has all of it, what
/// cannot be run there too.
#[gpui_kit::test]
fn ui4_the_palette_shows_the_actions_of_the_registry(cx: &mut TestAppContext) {
    let places: Vec<_> = Place::all().collect();
    in_threads(cx, &places, |&place, cx| {
        let running = place.start(&Profile::new(), cx);
        let actions = actions(&running).into_iter();
        let titles: BTreeSet<_> = actions.map(|action| action.title).collect();
        running.open_palette();
        // The rows in sight, if there are more than fit.
        let shown = running.found();
        assert!(!shown.is_empty());
        for title in &shown {
            assert!(titles.contains(title), "{title} in {place:?}");
        }
        for title in &titles {
            running.without_frames(|| running.replace_the_query(title));
            let found = running.found_from_the_top();
            assert!(found.contains(title), "{title} in {place:?}: {found:?}");
        }
    });
}

impl Running {
    /// What a user does to look for something else in the palette that is open.
    fn replace_the_query(&self, query: &str) {
        self.press("cmd-a");
        self.input_at_once(query);
    }
}

/// AR-1: a plugin leaves with its actions, the rest works.
#[gpui_kit::test]
fn ar1_without_a_plugin_its_actions_are_not_in_the_palette(cx: &mut TestAppContext) {
    let all = actions(&Profile::new().start(cx));
    let plugins: BTreeSet<_> = all.iter().map(|action| &action.plugin).collect();
    // The palette itself belongs to `ui`, the tabs to `editor`: neither is a plugin that may be missing.
    let is_core = |plugin: &&&String| ["ui", "editor"].contains(&plugin.as_str());
    let plugins: Vec<_> = plugins
        .into_iter()
        .filter(|plugin| !is_core(&plugin))
        .collect();
    in_threads(cx, &plugins, |plugin, cx| {
        let running = Profile::new().start(cx);
        let is_found = |action: &Action| running.found_from_the_top().contains(&action.title);
        let (gone, left): (Vec<_>, Vec<_>) =
            all.iter().partition(|action| action.plugin == **plugin);
        // While the palette shows one of them.
        running.open_palette();
        running.input_at_once(&gone[0].title);
        assert!(is_found(gone[0]), "{}", gone[0].id);
        running.app.registry.unregister(plugin).unwrap();
        running.settle();
        assert!(!is_found(gone[0]), "{}", gone[0].id);
        running.press("escape");
        assert!(!running.is_palette_open());

        running.open_palette();
        for (actions, is_there) in [(gone, false), (left, true)] {
            for action in actions {
                running.without_frames(|| running.replace_the_query(&action.title));
                assert_eq!(is_found(action), is_there, "{} without {plugin}", action.id);
            }
        }
        running.press("escape");
        running.open_file(FILE);
        assert!(running.tab(FILE).is_some(), "without {plugin}");
        assert!(running.context().contains("editor"));
        assert_eq!(running.messages(), [""; 0], "without {plugin}");
    });
}

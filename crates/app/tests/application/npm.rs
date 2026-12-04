//! The built-in plugin npm in the application (RUN-2, SEC-2, AR-1, AR-5; docs/decisions/0060): the window of
//! scripts on a temporary project, a run in a tab of the terminal with the manager of its lock file, the node
//! busy while it runs, Stop, a run again, Search Everywhere, a project that is not trusted and a build without
//! the terminal, the window of each of two projects. The shells of the terminal are played
//! (`played_shells.rs`); `npm_real.rs` runs a real script.

use std::rc::Rc;

use gpui_kit::{Role, TestAppContext, test::TestWindowExt as _};
use webcyclone_app::{RegisteredViews, Startup};
use webcyclone_builtin_npm::{NO_TERMINAL, REFRESH, RUN, STOP, TOGGLE, UNTRUSTED, WINDOW};
use webcyclone_builtin_terminal::views::TerminalWindow;
use webcyclone_core::{ContextKeys, api::processes::ProcessCommand};
use webcyclone_ui::{
    ACTIONS_ID, BUSY_ID, DETAIL_ID,
    notification_cards::notification_action_id,
    search::{SEARCH_EVERYWHERE, SEARCH_EVERYWHERE_ID},
    tool_window_action_id, tool_window_element_id,
};

use crate::{
    played_shells::played,
    support::{Profile, Running},
};

/// A project of a workspace: the root with `pnpm-lock.yaml`, its packages, a broken one, one without
/// scripts; what `node_modules` and an ignored `dist` have is not a package of the project.
pub const PROJECT: &[(&str, &str)] = &[
    (
        "package.json",
        r#"{"name": "shop", "private": true, "workspaces": ["packages/*"], "scripts": {"build": "tsc -b", "test": "vitest"}}"#,
    ),
    ("pnpm-lock.yaml", "lockfileVersion: '9.0'\n"),
    ("pnpm-workspace.yaml", "packages:\n  - 'packages/*'\n"),
    (".gitignore", "dist/\n"),
    (
        "packages/web/package.json",
        r#"{"name": "@shop/web", "scripts": {"dev": "vite", "сборка 'x'": "vite build --mode \"prod\""}}"#,
    ),
    (
        "packages/broken/package.json",
        "{\n  \"name\": \"broken\",\n}\n",
    ),
    (
        "packages/bare/package.json",
        r#"{"name": "bare", "version": "1.0.0"}"#,
    ),
    (
        "node_modules/left-pad/package.json",
        r#"{"name": "left-pad", "scripts": {"x": "y"}}"#,
    ),
    (
        "dist/package.json",
        r#"{"name": "built", "scripts": {"x": "y"}}"#,
    ),
];

pub fn write(profile: &Profile, files: &[(&str, &str)]) {
    for (path, text) in files {
        let path = profile.project().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

/// The application on the project, the window of scripts shown with the focus.
fn start(files: &[(&str, &str)], trusted: bool, cx: &TestAppContext) -> (Rc<Profile>, Running) {
    let profile = Profile::new();
    write(&profile, files);
    let running = profile.start(cx);
    running.app.trust.set(trusted);
    show(&running);
    (profile, running)
}

fn show(running: &Running) {
    running.execute(TOGGLE, Vec::new());
    running.focus_tool_window(WINDOW);
}

impl Running {
    /// The rows of the window of scripts: the label, its gray text, and `busy` when it shows the mark.
    fn scripts(&self) -> Vec<String> {
        self.update(|window, _| {
            let panel = window.within(tool_window_element_id(WINDOW));
            let rows = panel.find_all_by_role(Role::TreeItem);
            let rows = rows.into_iter().map(|row| {
                let scope = row.path().to_vec();
                let detail = panel
                    .find_all(DETAIL_ID)
                    .into_iter()
                    .find(|detail| detail.path().starts_with(&scope));
                let busy = panel
                    .find_all(BUSY_ID)
                    .iter()
                    .any(|mark| mark.path().starts_with(&scope));
                let detail = detail.and_then(|detail| detail.label().map(str::to_owned));
                let busy = if busy { " busy" } else { "" };
                format!(
                    "{} [{}]{busy}",
                    row.label().unwrap_or_default(),
                    detail.unwrap_or_default()
                )
            });
            rows.collect()
        })
    }

    fn click_button(&self, command: &str) {
        self.update(|window, cx| window.click(tool_window_action_id(command), cx));
        self.settle();
    }

    /// The titles of the tabs of the terminal, `*` after the one in front.
    fn terminal_tabs(&self) -> Vec<String> {
        let Some(view) = self.terminal_view() else {
            return Vec::new();
        };
        self.cx.borrow().read(|cx| {
            let terminal: &TerminalWindow = view.read(cx);
            let tabs = terminal.tabs.iter().enumerate();
            tabs.map(|(index, tab)| {
                let active = if index == terminal.active { "*" } else { "" };
                format!("{}{active}", tab.title())
            })
            .collect()
        })
    }

    fn notifications(&self) -> Vec<String> {
        let shown = self.app.services.notifications.shown("en").into_iter();
        shown
            .map(|shown| format!("{} {}", shown.id, shown.text))
            .collect()
    }
}

/// The program, its words and its directory, of the last run in the terminal: the shell runs the manager
/// with its words after the script (docs/decisions/0060).
fn last_run() -> (String, Vec<String>, Option<String>) {
    let shells = played().running();
    let (command, _) = shells.last().expect("a run");
    let ProcessCommand {
        arguments,
        directory,
        ..
    } = command.clone();
    assert_eq!(
        arguments[..2],
        ["-i", "-c"],
        "through the shell of the user"
    );
    (arguments[5].clone(), arguments[6..].to_vec(), directory)
}

/// RUN-2, AR-5: the window lists the packages of the root and of the workspace, each with its path, a broken
/// one with what is wrong and where, one without scripts without children; the scripts with what they run.
/// Nothing of `node_modules` and of an ignored directory.
#[gpui_kit::test]
fn run2_the_window_lists_the_packages_and_their_scripts(cx: &mut TestAppContext) {
    let (_profile, running) = start(PROJECT, true, cx);
    assert_eq!(
        running.scripts(),
        [
            "shop [package.json]",
            "build [tsc -b]",
            "test [vitest]",
            "bare [packages/bare/package.json]",
            "broken [packages/broken/package.json — Not JSON: “}” at line 3, column 1]",
            "@shop/web [packages/web/package.json]",
            "dev [vite]",
            "сборка 'x' [vite build --mode \"prod\"]",
        ]
    );
    // The buttons of the title, by their titles: Run and Stop need a selected script.
    let buttons = running.update(|window, _| {
        let buttons = window.within(ACTIONS_ID).find_all_by_role(Role::Button);
        let buttons = buttons.into_iter();
        buttons
            .map(|button| {
                (
                    button.label().unwrap_or_default().to_owned(),
                    button.disabled() == Some(true),
                )
            })
            .collect::<Vec<_>>()
    });
    let buttons: Vec<(&str, bool)> = buttons
        .iter()
        .map(|(label, off)| (label.as_str(), *off))
        .collect();
    assert_eq!(
        buttons,
        [
            ("Run Script", true),
            ("Stop Script", true),
            ("Reload Scripts", false)
        ]
    );
}

/// RUN-2: a project without `package.json` says so in its window.
#[gpui_kit::test]
fn run2_a_project_without_a_package_says_so(cx: &mut TestAppContext) {
    let (_profile, running) = start(&[], true, cx);
    assert_eq!(
        running.scripts(),
        [
            "No package.json in the project [The scripts of the package.json files of the project are shown here]"
        ]
    );
}

/// RUN-2: Enter on a script runs it in a tab named after it, with pnpm of the lock file at the root, in the
/// directory of its package; its node is busy until the end; Stop ends it and the tab stays; the end of a
/// program with its code clears the mark too. A run of a script that runs ends the first one.
#[gpui_kit::test]
fn run2_a_script_runs_in_a_tab_of_its_name_and_is_busy_until_it_ends(cx: &mut TestAppContext) {
    let (_profile, running) = start(PROJECT, true, cx);
    running.click_row(WINDOW, "dev", 1);
    running.press("enter");
    assert_eq!(running.terminal_tabs(), ["dev*"]);
    assert_eq!(
        last_run(),
        (
            "pnpm".into(),
            vec!["run".into(), "dev".into()],
            Some("packages/web".into())
        )
    );
    assert!(
        running.scripts().contains(&"dev [vite] busy".to_owned()),
        "{:?}",
        running.scripts()
    );
    let heard = running.row_descriptions(WINDOW).unwrap();
    assert!(
        heard.contains(&("dev".into(), Some("In progress".into()))),
        "{heard:?}"
    );

    // Stop, by its button: the program ends, the tab stays, the mark goes.
    running.click_button(STOP);
    assert!(!running.scripts().iter().any(|row| row.ends_with("busy")));
    assert_eq!(running.terminal_tabs(), ["dev*"]);

    // The script of the root, by the button Run; it ends with a code.
    running.click_row(WINDOW, "build", 1);
    running.click_button(RUN);
    assert_eq!(running.terminal_tabs(), ["dev", "build*"]);
    assert_eq!(
        last_run(),
        ("pnpm".into(), vec!["run".into(), "build".into()], None)
    );
    assert!(
        running
            .scripts()
            .contains(&"build [tsc -b] busy".to_owned())
    );
    played().exit(Some(3));
    running.settle();
    assert!(running.scripts().contains(&"build [tsc -b]".to_owned()));

    // Again while it runs: the first run ends, the second one has its own tab.
    running.focus_tool_window(WINDOW);
    running.press("enter");
    running.press("enter");
    assert_eq!(running.terminal_tabs(), ["dev", "build", "build", "build*"]);
    assert_eq!(
        played().running().len(),
        1,
        "one run of build, the last one"
    );
    assert!(
        running
            .scripts()
            .contains(&"build [tsc -b] busy".to_owned())
    );
    assert_eq!(running.messages(), [""; 0]);
}

/// SEC-2: in a project that is not trusted the scripts are seen and do not run, from the window and from the
/// search: a notification says why and its button trusts the project; then it runs.
#[gpui_kit::test]
fn sec2_a_script_of_a_project_that_is_not_trusted_does_not_run(cx: &mut TestAppContext) {
    let (_profile, running) = start(PROJECT, false, cx);
    assert!(running.scripts().contains(&"build [tsc -b]".to_owned()));
    running.click_row(WINDOW, "build", 2);
    assert!(running.terminal_view().is_none(), "no tab, no run");
    assert!(played().running().is_empty());
    let shown = running.notifications();
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert!(shown[0].starts_with(UNTRUSTED), "{shown:?}");
    assert!(
        shown[0].contains("build did not run") && shown[0].contains("trusted"),
        "{shown:?}"
    );

    // From Search Everywhere: the same.
    running.execute(SEARCH_EVERYWHERE, Vec::new());
    running.input_at_once("test");
    running.press("enter");
    assert!(running.terminal_view().is_none());

    // The button of the notification trusts the project (it asks the user first).
    let button = notification_action_id(UNTRUSTED, 0);
    running.update(|window, cx| window.click(button, cx));
    running.settle();
    assert!(
        running.trust_question().is_some(),
        "the question of the core"
    );
}

/// AR-1: without the terminal in the build a run says that it has no terminal.
#[gpui_kit::test]
fn ar1_without_the_terminal_a_script_says_that_it_cannot_run(cx: &mut TestAppContext) {
    let profile = Profile::new();
    write(&profile, PROJECT);
    let startup = Startup {
        register_plugins_with_views: |_, _| RegisteredViews::default(),
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    running.app.trust.set(true);
    show(&running);
    running.click_row(WINDOW, "test", 2);
    let shown = running.notifications();
    assert!(
        shown
            .iter()
            .any(|text| text.starts_with(NO_TERMINAL) && text.contains("no terminal")),
        "{shown:?}"
    );
}

/// RUN-2: Search Everywhere finds a script by its name and the name of its package; choosing it runs it.
#[gpui_kit::test]
fn run2_search_everywhere_finds_a_script_and_runs_it(cx: &mut TestAppContext) {
    let (_profile, running) = start(PROJECT, true, cx);
    running.execute(SEARCH_EVERYWHERE, Vec::new());
    running.input_at_once("web сбор");
    let found = running.update(|window, _| {
        let palette = window.within(SEARCH_EVERYWHERE_ID);
        let rows = palette.find_all_by_role(Role::ListBoxOption);
        rows.iter()
            .map(|row| row.label().unwrap_or_default().to_owned())
            .collect::<Vec<_>>()
    });
    assert!(
        found.iter().any(|row| row.contains("сборка 'x'")),
        "{found:?}"
    );
    running.press("enter");
    assert_eq!(running.terminal_tabs(), ["сборка 'x'*"]);
    let (program, words, directory) = last_run();
    assert_eq!(program, "pnpm");
    assert_eq!(words, ["run", "сборка 'x'"]);
    assert_eq!(directory.as_deref(), Some("packages/web"));
}

/// RUN-2: a `package.json` that changes, comes or goes on the disk changes the window, without a reload;
/// Reload Scripts reads what changed without an event.
#[gpui_kit::test]
fn run2_a_change_of_a_package_json_on_the_disk_changes_the_window(cx: &mut TestAppContext) {
    let (profile, running) = start(PROJECT, true, cx);
    running.write(
        "packages/broken/package.json",
        r#"{"name": "fixed", "scripts": {"lint": "eslint ."}}"#,
    );
    let rows = running.scripts();
    assert!(
        rows.contains(&"fixed [packages/broken/package.json]".to_owned()),
        "{rows:?}"
    );
    assert!(rows.contains(&"lint [eslint .]".to_owned()), "{rows:?}");

    std::fs::create_dir_all(profile.project().join("apps/site")).unwrap();
    running.write(
        "apps/site/package.json",
        r#"{"name": "site", "scripts": {"start": "next"}}"#,
    );
    let rows = running.scripts();
    assert!(
        rows.contains(&"site [apps/site/package.json]".to_owned()),
        "{rows:?}"
    );

    let gone = profile.project().join("packages/bare/package.json");
    std::fs::remove_file(&gone).unwrap();
    running.app.watcher.saw(&gone, false);
    running.settle();
    assert!(!running.scripts().iter().any(|row| row.starts_with("bare")));

    // Written without an event: Reload Scripts.
    std::fs::write(
        profile.project().join("apps/site/package.json"),
        r#"{"name": "site", "scripts": {"start": "next", "export": "next export"}}"#,
    )
    .unwrap();
    assert!(
        !running
            .scripts()
            .iter()
            .any(|row| row.starts_with("export"))
    );
    running.focus_tool_window(WINDOW);
    running.click_button(REFRESH);
    assert!(
        running
            .scripts()
            .contains(&"export [next export]".to_owned())
    );
}

/// UI-2, UI-8: the window of each of two projects runs the script selected in it, by its button and from Find
/// Action: the element comes from the window where the command runs.
#[gpui_kit::test]
fn ui2_ui8_each_of_two_windows_runs_the_script_selected_in_it(cx: &mut TestAppContext) {
    let (first_profile, first) = start(
        &[(
            "package.json",
            r#"{"name": "one", "scripts": {"alpha": "a", "omega": "o"}}"#,
        )],
        true,
        cx,
    );
    let second_profile = first_profile.of_the_same_user();
    write(
        &second_profile,
        &[(
            "package.json",
            r#"{"name": "two", "scripts": {"beta": "b", "gamma": "g"}}"#,
        )],
    );
    let second = second_profile.open_in(&first);
    second.app.trust.set(true);
    show(&second);
    first.click_row(WINDOW, "omega", 1);
    second.click_row(WINDOW, "beta", 1);
    first.click_button(RUN);
    second.run_from_palette("Run Script");
    assert_eq!(first.terminal_tabs(), ["omega*"]);
    assert_eq!(second.terminal_tabs(), ["beta*"]);
    let context: ContextKeys = second.context();
    assert_eq!(context.element(), Some("package.json::beta"));
}

/// RUN-2 (finding 6 of the review B): two Enters on a script before the first run started run it once, and
/// Stop ends what runs: no second program runs out of the reach of the window.
#[gpui_kit::test]
fn run2_two_enters_on_a_script_run_it_once(cx: &mut TestAppContext) {
    let (_profile, running) = start(PROJECT, true, cx);
    running.click_row(WINDOW, "dev", 1);
    running.press("enter enter");
    let runs = played().running().len();
    assert_eq!(runs, 1, "{runs} programs run for one script");
    // One tab runs the script. The terminal gives the number of a run before its program starts: when the
    // executor ends the start of the first Enter before it takes the second one, the second Enter runs the
    // script again as on a running script, and the first tab has ended (its name without `*`). Which of the
    // two happens is the order of the tasks, not the product (seeds 1, 3 and 8 of `main` on 2026-12-05).
    let tabs = running.terminal_tabs();
    let running_tabs: Vec<_> = tabs.iter().filter(|tab| tab.ends_with('*')).collect();
    assert_eq!(running_tabs, ["dev*"], "{tabs:?}");
    assert_eq!(tabs.last().map(String::as_str), Some("dev*"), "{tabs:?}");
    running.click_button(STOP);
    assert!(
        played().running().is_empty(),
        "a run goes on after Stop: {:?}",
        played().running().len()
    );
}

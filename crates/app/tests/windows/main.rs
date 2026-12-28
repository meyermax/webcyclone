//! RS-3 (stage S, station S3, docs/decisions/0164): the settings window over a project with the built-in plugins of this
//! build, without a screen: their pages, their settings, their keys. What the window does with a plugin of its own is
//! tested beside it (`crates/ui/src/settings_window/tests.rs`).

mod grammars;
#[cfg(all(
    target_os = "macos",
    feature = "builtin-git",
    feature = "builtin-terminal",
    feature = "builtin-agent",
    feature = "builtin-project-tree"
))]
mod guide;
#[cfg(all(
    feature = "builtin-git",
    feature = "builtin-terminal",
    feature = "builtin-agent",
    feature = "builtin-plugins",
    feature = "builtin-lsp"
))]
mod menu;
#[cfg(all(feature = "builtin-project-tree", feature = "builtin-git"))]
mod restored;
#[cfg(feature = "builtin-terminal")]
mod running;
use crate::support;

use rune::Runtime;
#[cfg(all(feature = "builtin-git", feature = "builtin-terminal"))]
use webcyclone_ui::settings_window::SETTINGS_SEARCH_ID;
use webcyclone_ui::{
    State,
    settings_window::{self, KEYMAP_SEARCH_ID, PROBLEMS_ONLY_ID, SettingsWindow},
    testing::{TestProject, click, headless, press_keys, settle, type_text, wait_until},
};

/// The window of a project of this build with the settings window open.
fn window(project: &TestProject) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the files of the person are read", |s| {
        let project = s.project.as_ref();
        project.is_some_and(|project| project.configuration_read.is_closed())
    });
    settle(&mut rt, 3);
    press_keys(&mut rt, "cmd-,");
    wait_until(&mut rt, "the settings window", |s| {
        s.settings_window.is_open()
    });
    settle(&mut rt, 30);
    rt
}

fn page(rt: &mut Runtime<State>, name: &str) {
    let pages = rt.state.settings_window.pages();
    let found = pages.iter().find(|(_, page)| page == name);
    let (page, _) = found.unwrap_or_else(|| panic!("no page {name}: {pages:?}"));
    let page = page.clone();
    rt.update(move |s, _| settings_window::show_page(s, page));
    settle(rt, 2);
}

fn search(rt: &mut Runtime<State>, field: &str, query: &str) {
    click(rt, field);
    press_keys(rt, "cmd-a");
    press_keys(rt, "backspace");
    type_text(rt, query);
}

fn settings(rt: &Runtime<State>) -> &SettingsWindow {
    &rt.state.settings_window
}

/// UI-6, U45: the settings of the plugins of the build have their pages in the tree.
#[cfg(all(
    feature = "builtin-lsp",
    feature = "builtin-git",
    feature = "builtin-terminal"
))]
#[test]
fn rs3_ui6_the_plugins_of_the_build_have_their_pages() {
    let project = support::project();
    let rt = window(&project);
    let pages = settings(&rt).pages();
    // A setting that came to a plugin and has no place yet is on the page of its plugin among the others.
    let of_the_tree =
        |page: &&(settings_window::Page, String)| matches!(page.0, settings_window::Page::Own(_));
    let pages = pages.iter().filter(of_the_tree);
    let pages: Vec<&str> = pages.map(|(_, name)| name.as_str()).collect();
    assert_eq!(pages[0], "Appearance & Behavior");
    for page in [
        "Keymap",
        "System Settings",
        "Trusted Locations",
        "Backup",
        "Editor",
        "Languages & Frameworks",
        "Git",
        "Terminal",
    ] {
        let times = pages.iter().filter(|found| **found == page).count();
        assert_eq!(times, 1, "{page}: {pages:?}");
    }
}

/// UI-6, RUN-1, GIT-1 (docs/decisions/0061): the settings of the terminal and the path of `git` are on the pages of their
/// plugins and found by the search.
#[cfg(all(feature = "builtin-git", feature = "builtin-terminal"))]
#[test]
fn rs3_ui6_run1_git1_the_settings_of_the_terminal_and_of_git_are_on_their_pages() {
    let project = support::project();
    let mut rt = window(&project);
    page(&mut rt, "Terminal");
    let terminal = [
        "terminal.shell-path",
        "terminal.shell-arguments",
        "terminal.option-as-meta",
        // Finding 3 of the review B of stage 3 (docs/decisions/0063).
        "terminal.programs-write-the-clipboard",
        "terminal.font-family",
        "terminal.font-size",
    ];
    assert_eq!(settings(&rt).shown(), terminal);
    page(&mut rt, "Git");
    let of_git = [
        "git.path",
        "git.repositories-inside",
        "git.cherry-pick-suffix",
        "git.cherry-pick-empty",
        "git.issue-links",
        "git.log-branch-click",
    ];
    let git = settings(&rt).shown();
    assert_eq!(git[..of_git.len()], of_git);
    // Who changed a line, the differences and the merges (G16, G48, G21) have their parts of the page.
    for key in [
        "editor.inline-blame",
        "git.diff-ignore",
        "git.merge-takes-changes",
    ] {
        assert!(git.iter().any(|it| it == key), "{key}: {git:?}");
    }
    for (query, found) in [
        (
            "shell of a new tab",
            &[
                terminal[0],
                terminal[1],
                "terminal.environment",
                "terminal.shell-integration",
            ][..],
        ),
        ("font terminal", &terminal[4..]),
        ("as meta key", &terminal[2..3]),
        ("osc 52", &terminal[3..4]),
        ("git.path", &["git.path"][..]),
    ] {
        search(&mut rt, SETTINGS_SEARCH_ID, query);
        assert_eq!(settings(&rt).found(), found, "{query}");
    }
}

/// U45: no setting of git is left on the page of the plugin among the others: the ones of a commit and of the tasks have
/// pages of their own.
#[cfg(feature = "builtin-git")]
#[test]
fn g40_u45_every_setting_of_git_is_on_a_page_of_the_tree() {
    use webcyclone_core::api::settings::Setting;

    let project = support::project();
    let mut rt = window(&project);
    let registry = &rt.state.project.as_ref().expect("the project").registry;
    let of_git = registry.all::<Setting>().into_iter();
    let of_git = of_git.filter(|entry| entry.plugin.as_str() == "git");
    let keys: Vec<String> = of_git.map(|entry| entry.value.key.clone()).collect();
    assert!(keys.len() > 40, "{keys:?}");
    let without: Vec<&String> = keys
        .iter()
        .filter(|key| settings_window::pages::place_of(key).is_none())
        .collect();
    assert_eq!(without, Vec::<&String>::new());

    page(&mut rt, "Commit");
    let commit = settings(&rt).shown();
    assert_eq!(commit[..2], ["git.changes-open", "git.subject-limit"]);
    assert!(
        commit.iter().any(|key| key == "git.warn-crlf"),
        "{commit:?}"
    );
    page(&mut rt, "Tasks");
    let tasks = ["git.task-query", "git.task-branch", "git.task-message"];
    assert_eq!(settings(&rt).shown(), tasks);
}

/// UI-1: every command of the build is on the keymap page by its title and with its keys, and nothing is wrong with the
/// keys but for the ones of the reference that the system takes (docs/decisions/0031, 0033).
#[cfg(target_os = "macos")]
#[test]
fn rs3_ui1_the_keymap_page_lists_the_commands_of_the_build() {
    let project = support::project();
    let mut rt = window(&project);
    page(&mut rt, "Keymap");
    for (query, title) in [
        ("save", "Save All"),
        ("close tab", "Close Tab"),
        ("reload", "Reload from Disk"),
        ("everywhere", "Search Everywhere"),
        ("go to", "Go to File"),
        ("files", "Find in Files"),
        ("open project", "Open Project…"),
        ("next project", "Next Project"),
    ] {
        search(&mut rt, KEYMAP_SEARCH_ID, query);
        let rows = settings(&rt).bindings();
        let row = rows.iter().find(|row| row[0] == title);
        let row = row.unwrap_or_else(|| panic!("{title}: {rows:?}"));
        assert!(!row[1].is_empty() && row[3].is_empty(), "{row:?}");
    }
    search(&mut rt, KEYMAP_SEARCH_ID, "");
    click(&mut rt, PROBLEMS_ONLY_ID);
    settle(&mut rt, 2);
    let mut rows = settings(&rt).bindings();
    rows.sort();
    let rows: Vec<String> = rows.iter().map(|row| row.join(" | ")).collect();
    webcyclone_ui::testing::golden(
        env!("CARGO_MANIFEST_DIR"),
        "s3-keys-with-problems",
        &(rows.join("\n") + "\n"),
    );
}

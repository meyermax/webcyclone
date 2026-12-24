//! RS-3 (stage S, station S3, docs/decisions/0164): the settings window over a project with the built-in plugins of this
//! build, without a screen: their pages, their settings, their keys. What the window does with a plugin of its own is
//! tested beside it (`crates/ui/src/settings_window/tests.rs`).

#[cfg(all(feature = "builtin-project-tree", feature = "builtin-git"))]
mod restored;
#[cfg(feature = "builtin-terminal")]
mod running;
#[path = "../support/mod.rs"]
mod support;

use rune::Runtime;
#[cfg(all(feature = "builtin-git", feature = "builtin-terminal"))]
use webcyclone_ui::settings_window::SETTINGS_SEARCH_ID;
use webcyclone_ui::{
    State,
    settings_window::{KEYMAP_SEARCH_ID, PROBLEMS_ONLY_ID, SettingsWindow, page_key},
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
    let at = pages.iter().position(|page| page == name);
    let at = at.unwrap_or_else(|| panic!("no page {name}: {pages:?}"));
    // An entry that is not in sight cannot be pressed.
    rt.update(move |_, tx| tx.scroll_into_view(page_key(at)));
    settle(rt, 20);
    click(rt, &page_key(at));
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

/// UI-6: a page for every plugin of the build with settings, the keymap first.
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
    assert_eq!(pages[0], "Keymap");
    for page in [
        "Interface",
        "Application",
        "Editor",
        "TypeScript Language Server",
        "Git",
        "Terminal",
    ] {
        let times = pages.iter().filter(|found| *found == page).count();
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
        "terminal.font-family",
        "terminal.font-size",
        "terminal.option-as-meta",
        // Finding 3 of the review B of stage 3 (docs/decisions/0063).
        "terminal.programs-write-the-clipboard",
    ];
    assert_eq!(settings(&rt).shown(), terminal);
    page(&mut rt, "Git");
    assert_eq!(settings(&rt).shown(), ["git.path"]);
    for (query, found) in [
        ("shell of a new tab", &terminal[..2]),
        ("font terminal", &terminal[2..4]),
        ("meta", &terminal[4..5]),
        ("osc 52", &terminal[5..]),
        ("git.path", &["git.path"][..]),
    ] {
        search(&mut rt, SETTINGS_SEARCH_ID, query);
        assert_eq!(settings(&rt).shown(), found, "{query}");
    }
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

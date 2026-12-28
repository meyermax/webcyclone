//! RU-4 (stage R, station R2, docs/decisions/0157): the tool windows of the built-in plugins on Rune, without a window
//! and without the screen — the window Project of `project-tree` on a temporary project: its root and its files, a
//! file opened by the command of the editor (`editor.open-file`, the seam of R3), the menu of the right button of the
//! window (UI-23), the colors of the statuses of a real repository of git (GIT-1).
//!
//! The tests of `crates/app/tests/builtin/project_tree.rs` and `application/project_menu.rs` of `main` are the
//! reference; which of them are here and which are not is in `docs/plans/stage-r/report-tool-windows.md`.

// The window Project and the window Git are of two built-in plugins: a build without one of them has neither test.
#![cfg(all(feature = "builtin-project-tree", feature = "builtin-git"))]

// The server of the test is a script of the shell.
#[cfg(all(unix, feature = "builtin-lsp"))]
mod documents;
mod files;
#[cfg(feature = "builtin-terminal")]
use crate::terminal::played;
// The compiler of the test is a script of the shell.
#[cfg(all(unix, feature = "builtin-lsp"))]
mod problems;
use crate::support;
mod tabs;

use std::{path::Path, process::Command as Process};

use rune::{Key, KeyEvent, Mods, Runtime};
use webcyclone_core::{
    ExtensionPoint,
    api::{
        icons::{ActionIcon, Icon},
        tool_windows::{ContentKind, Dock, ToolWindow},
    },
};
use webcyclone_ui::{
    State, editor, icons,
    menus::Line,
    testing::{TestProject, click, element_text, headless, settle, wait_until},
    tool_windows::{content_key, menu_item_key, row_key, submenu_key},
};

use support::project;

const TREE: &str = "project-tree.project";

/// Whether the editor has a tab of the file (`editor.open-file`, the seam of R3).
fn is_opened(s: &State, path: &str) -> bool {
    s.editor.named(path).is_some()
}

/// The window of the project, with the window Project shown at the start and its first rows there: the root and what is
/// in it, none that says that it loads.
fn open(project: &TestProject) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the rows of the window Project", |s| {
        // Under the root there is first a row that says the level is loading.
        let rows = s.tool_windows.rows(TREE);
        rows.len() > 1 && rows.iter().all(|row| row.trim() != "…")
    });
    settle(&mut rt, 2);
    rt
}

fn rows(rt: &Runtime<State>) -> Vec<String> {
    rt.state.tool_windows.rows(TREE)
}

/// The person said before that the project is trusted.
#[cfg(all(unix, feature = "builtin-lsp"))]
fn trusted(project: &TestProject) {
    let root = project.root().canonicalize().expect("the root");
    let file = project.paths().settings();
    let directory = file.parent().expect("the directory of the settings");
    let text = format!("projects = [{:?}]\n", root.to_str().expect("UTF-8"));
    std::fs::write(directory.join("trusted-projects.toml"), text).expect("written");
}

fn double_click(rt: &mut Runtime<State>, key: &str) {
    click(rt, key);
    click(rt, key);
}

/// U1: no two tool windows of the program have the same picture on the stripe.
#[test]
fn u1_every_tool_window_has_a_picture_of_its_own() {
    // The window Git has the branch of the reference: the one of the buttons beside it is the same drawing.
    let branch = icons::branch();
    let of_the_reviews = icons::of_window("git.merge-requests", None).expect("G27: a picture");
    assert_ne!(
        of_the_reviews.path_for(false, 20.),
        branch.path_for(false, 20.)
    );

    let project = project().file("README.md", "");
    let rt = open(&project);
    let registry = &rt.state.project.as_ref().expect("the project").registry;
    let mut seen = std::collections::BTreeMap::new();
    for window in registry.all::<ToolWindow>() {
        let (id, icon) = (window.value.id.clone(), window.value.icon.as_ref());
        let picture = icons::of_window(&id, icon).unwrap_or_else(|| panic!("{id} has none"));
        for dark in [false, true] {
            let path = (dark, picture.path_for(dark, 20.));
            let other = seen.insert(path, id.clone());
            assert!(other.is_none(), "{id} and {other:?} have {}", path.1);
        }
    }
    assert!(seen.len() > 20, "{seen:?}");
    // The windows that come once somebody asks for them.
    let action = |icon| Icon::Action(icon);
    let later = [
        (editor::debugger::plugin::WINDOW, action(ActionIcon::Run)),
        (editor::docker::plugin::WINDOW, action(ActionIcon::Package)),
        (
            editor::endpoints::plugin::WINDOW,
            action(ActionIcon::Branch),
        ),
        (editor::http::window::WINDOW, action(ActionIcon::Run)),
        (editor::runs::WINDOW, action(ActionIcon::Run)),
    ];
    for (id, icon) in later {
        let picture = icons::of_window(id, Some(&icon)).expect("it has an icon");
        for dark in [false, true] {
            let path = (dark, picture.path_for(dark, 20.));
            let other = seen.insert(path, id.to_owned());
            let is_free = other.as_ref().is_none_or(|other| other == id);
            assert!(is_free, "{id} and {other:?} have {}", path.1);
        }
    }
}

/// RU-4, AR-5: the window Project is data of the plugin `project-tree`: a tree at the left, with its title and the
/// contributions of the reference.
#[test]
fn ru4_ar5_the_project_is_a_tree_on_the_left() {
    let project = project().file("README.md", "");
    let rt = open(&project);
    let registry = &rt.state.project.as_ref().expect("the project").registry;
    let window = registry.find::<ToolWindow>(TREE).expect("the window");
    assert_eq!(window.plugin.as_str(), "project-tree");
    assert_eq!(window.value.location, Dock::Left);
    assert_eq!(window.value.content, ContentKind::Tree);
    assert_eq!(
        registry.text("project-tree", &window.value.title_key, "en"),
        "Project"
    );
    let points = registry.contributions("project-tree").into_iter();
    let windows = points.filter(|(_, point)| *point == ExtensionPoint::ToolWindows);
    assert_eq!(windows.count(), 1);
    let title =
        element_text(&rt, &webcyclone_ui::tool_windows::title_key(TREE)).expect("the title");
    assert!(title.contains("\"Project\""), "{title}");
}

/// RU-4, UI-13, AR-3, UI-19: the top of the tree is the root of the project, expanded, in bold; below it the directories
/// and then the files by name in any case; the directory of git and `.DS_Store` are not shown.
#[test]
fn ru4_ui13_the_tree_is_the_root_and_then_directories_and_files_by_name() {
    let project = project()
        .file("src/b.ts", "")
        .file("Zeta.md", "")
        .file("alpha.json", "{}")
        .file("docs/a.md", "")
        .file(".DS_Store", "")
        .file(".git/HEAD", "ref: refs/heads/main\n");
    let rt = open(&project);
    let name = project
        .root()
        .file_name()
        .expect("a name")
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        rows(&rt),
        [
            name.clone(),
            "  docs".into(),
            "  src".into(),
            "  alpha.json".into(),
            "  Zeta.md".into()
        ]
    );
    let root = element_text(&rt, &row_key(TREE, "")).expect("the row of the root");
    assert!(
        root.contains("\"expanded\""),
        "the root is expanded: {root}"
    );
    assert!(root.contains(&format!("\"name\": \"{name}\"")), "{root}");
}

/// RU-4, AR-3: a double click on a file opens it with the command of the editor (`editor.open-file`, the seam of R3),
/// Enter on a selected file too; a double click on a directory opens nothing and expands it.
#[test]
fn ru4_ar3_an_activated_file_is_opened_with_the_command_of_the_editor() {
    let project = project()
        .file("src/open-me.ts", "export {};\n")
        .file("lib/x.ts", "");
    let mut rt = open(&project);
    double_click(&mut rt, &row_key(TREE, "src"));
    wait_until(&mut rt, "src is expanded", |s| {
        s.tool_windows
            .rows(TREE)
            .iter()
            .any(|row| row.trim() == "open-me.ts")
    });
    assert!(rt.state.editor.tabs.is_empty(), "a directory is not opened");
    double_click(&mut rt, &row_key(TREE, "src/open-me.ts"));
    wait_until(&mut rt, "the file is opened", |s| {
        is_opened(s, "src/open-me.ts")
    });
    click(&mut rt, &row_key(TREE, "lib"));
    rt.key(KeyEvent {
        key: Key::Right,
        mods: Mods::default(),
    });
    wait_until(&mut rt, "lib is expanded", |s| {
        s.tool_windows
            .rows(TREE)
            .iter()
            .any(|row| row.trim() == "x.ts")
    });
    rt.key(KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    });
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    wait_until(&mut rt, "Enter opens the file", |s| {
        is_opened(s, "lib/x.ts")
    });
}

/// RU-4, UI-23: the right button on a file selects it and opens the menu of the window Project with the items of the
/// plugins in their groups, a line between two groups, the keys of an item at its right; an item works on the file.
#[test]
fn ru4_ui23_the_right_button_opens_the_menu_of_the_window_project() {
    let project = project().file("menu-file.ts", "");
    let mut rt = open(&project);
    let (x, y) = rt.find(&row_key(TREE, "menu-file.ts")).expect("the row");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt, 2);
    assert_eq!(
        rt.state.tool_windows.selected_element(TREE).as_deref(),
        Some("menu-file.ts")
    );
    let lines = rt.state.tool_windows.menu(TREE).expect("the menu is open");
    let shown: Vec<String> = lines
        .iter()
        .map(|line| match line {
            Line::Separator => "—".to_owned(),
            Line::Item(item) => match (&item.keys, item.is_available) {
                (Some(keys), true) => format!("{} {keys}", item.title),
                (None, true) => item.title.clone(),
                (_, false) => format!("{} (off)", item.title),
            },
            Line::Submenu { title, .. } => format!("{title} ▸"),
        })
        .collect();
    // The items of `project-tree` and of the other built-in plugins of the branch; the ones of the editor and of the
    // terminal, which are not in the branch yet, are not (R3, R5).
    for expected in [
        "New ▸",
        "Cut File ⌘X",
        "Copy File ⌘C",
        "Copy Path/Reference ▸",
        "Refactor ▸",
        "Delete… ⌫",
    ] {
        assert!(
            shown.iter().any(|line| line == expected),
            "{expected:?} in {shown:#?}"
        );
    }
    assert!(
        shown.contains(&"—".to_owned()),
        "lines between the groups: {shown:#?}"
    );
    let menu = element_text(&rt, &webcyclone_ui::tool_windows::menu_key(TREE)).expect("drawn");
    assert!(
        menu.contains("\"menu\"") && menu.contains("Copy Path"),
        "{menu}"
    );
    // U8: a submenu opens under the pointer, with the keys of its commands; Escape closes it before the menu.
    let refactor = submenu_key(TREE, "refactor");
    let (x, y) = rt.find(&refactor).expect("the line of the submenu");
    rt.pointer_move(x, y);
    settle(&mut rt, 2);
    let rename = menu_item_key(TREE, "project-tree.rename");
    let rename = element_text(&rt, &rename).expect("Rename is drawn");
    assert!(rename.contains("⇧F6"), "{rename}");
    let escape = |rt: &mut Runtime<State>| {
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        settle(rt, 1);
    };
    escape(&mut rt);
    assert!(rt.state.tool_windows.menu(TREE).is_some(), "still open");
    let rename = menu_item_key(TREE, "project-tree.rename");
    assert!(rt.find(&rename).is_none(), "the submenu closed");
    // Escape closes it, the focus stays in the window.
    escape(&mut rt);
    assert!(rt.state.tool_windows.menu(TREE).is_none(), "closed");
}

/// RU-4, UI-23: Cut of the menu mutes the row of the file until Paste moves it (`ui.show-cut`), and a reader hears it.
#[test]
fn ru4_ui23_a_file_that_cut_took_is_muted() {
    let project = project().file("cut-me.ts", "");
    let mut rt = open(&project);
    let (x, y) = rt.find(&row_key(TREE, "cut-me.ts")).expect("the row");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt, 1);
    click(&mut rt, &menu_item_key(TREE, "project-tree.cut"));
    wait_until(&mut rt, "the row is muted", |s| {
        s.tool_windows.cut() == Some("cut-me.ts")
    });
    settle(&mut rt, 1);
    let row = element_text(&rt, &row_key(TREE, "cut-me.ts")).expect("the row");
    assert!(row.contains("cut"), "a reader hears that it is cut: {row}");
}

fn git(root: &Path, args: &[&str]) {
    git_at(root, 0, args);
}

/// The same, with the dates of a commit `ago` seconds before now: commits of one test made within one second have equal
/// dates, and the order of the log is then not the one they were made in.
fn git_at(root: &Path, ago: u64, args: &[&str]) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("a clock after 1970")
        .as_secs();
    let date = format!("{} +0000", now - ago);
    let status = Process::new("/usr/bin/git")
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_COMMITTER_DATE", &date)
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args([
            "-c",
            "init.defaultBranch=main",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(root)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .expect("git runs");
    assert!(status.success(), "git {args:?}");
}

/// RU-4, GIT-1: in a real repository of git the window Project has the colors of the statuses that the plugin `git`
/// gives the core: a modified file, a new one; a reader hears them after the name.
#[test]
fn ru4_git1_the_files_of_a_repository_have_their_statuses() {
    let project = project()
        .file("kept.ts", "export const a = 1;\n")
        .file("changed.ts", "export const b = 1;\n");
    git(project.root(), &["init", "-q"]);
    git(project.root(), &["add", "."]);
    git(project.root(), &["commit", "-q", "-m", "first"]);
    std::fs::write(project.root().join("changed.ts"), "export const b = 2;\n").expect("written");
    std::fs::write(project.root().join("new.ts"), "export const c = 3;\n").expect("written");
    let mut rt = open(&project);
    wait_until(&mut rt, "the statuses of git", |s| {
        let Some(project) = &s.project else {
            return false;
        };
        let statuses = project.services.vcs.statuses();
        statuses.of("changed.ts").is_some() && statuses.of("new.ts").is_some()
    });
    wait_until(&mut rt, "the row of the new file", |s| {
        s.tool_windows
            .rows(TREE)
            .iter()
            .any(|row| row.trim() == "new.ts")
    });
    settle(&mut rt, 2);
    let changed = element_text(&rt, &row_key(TREE, "changed.ts")).expect("the changed file");
    assert!(changed.contains("Modified"), "{changed}");
    let new = element_text(&rt, &row_key(TREE, "new.ts")).expect("the new file");
    assert!(new.contains("Unversioned"), "{new}");
    let kept = element_text(&rt, &row_key(TREE, "kept.ts")).expect("the kept file");
    assert!(
        !kept.contains("Modified") && !kept.contains("Unversioned"),
        "{kept}"
    );
    let window = element_text(&rt, &content_key(TREE)).expect("the window");
    assert!(window.contains("kept.ts"), "{window}");

    // A file of the tree changes on the disk: only its status changes, and the tree is drawn again with it.
    std::fs::write(project.root().join("kept.ts"), "export const a = 2;\n").expect("written");
    wait_until(&mut rt, "the new status of the file", |s| {
        let statuses = s
            .project
            .as_ref()
            .map(|project| project.services.vcs.statuses());
        statuses.is_some_and(|statuses| statuses.of("kept.ts").is_some())
    });
    settle(&mut rt, 2);
    let kept = element_text(&rt, &row_key(TREE, "kept.ts")).expect("the kept file");
    assert!(
        kept.contains("Modified"),
        "drawn again with its status: {kept}"
    );
}

/// Frames until what a screen reader is given of the element `key` has `needle`, at most 10 s: the threads of the view
/// read the repository in real time. Returns what it has then.
fn wait_for_text(rt: &mut Runtime<State>, key: &str, needle: &str) -> String {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        settle(rt, 1);
        let text = element_text(rt, key).unwrap_or_default();
        if text.contains(needle) || std::time::Instant::now() > deadline {
            return text;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The tool window Git of the plugin `git`.
const GIT: &str = "git.log";

/// RU-4, GIT-6, UI-25: the window Git on a real repository: the tabs Log and Console in its title, the commits of
/// every branch with their labels, the panel of the selected commit with its message and its files, the tree of the
/// branches at the left whose branch shows its commits only.
#[test]
fn ru4_git6_the_window_git_shows_the_log_of_a_real_repository() {
    use webcyclone_builtin_git::views::{PANEL, STATUS, branch_key, commit_key};
    use webcyclone_ui::tool_windows::content_tab_key;

    let project = project().file("one.ts", "1\n");
    let root = project.root();
    git(root, &["init", "-q"]);
    git(root, &["add", "."]);
    git_at(root, 3, &["commit", "-q", "-m", "First commit"]);
    git(root, &["checkout", "-q", "-b", "feature"]);
    std::fs::write(root.join("two.ts"), "2\n").expect("written");
    git(root, &["add", "."]);
    git_at(root, 2, &["commit", "-q", "-m", "Second commit on feature"]);
    git(root, &["checkout", "-q", "main"]);
    std::fs::write(root.join("one.ts"), "1, again\n").expect("written");
    git_at(root, 1, &["commit", "-q", "-am", "Third commit on main"]);
    let mut rt = open(&project);
    let host = rt.state.project.as_ref().expect("the project").host.clone();
    host.tool_windows.show(GIT.into(), false).expect("shown");
    wait_until(&mut rt, "the commits of the log", |s| {
        s.tool_windows.has_content(GIT)
    });
    let text = |rt: &Runtime<State>, key: &str| element_text(rt, key).unwrap_or_default();
    let status = wait_for_text(&mut rt, STATUS, "3 commits");
    assert!(status.contains("3 commits"), "{status}");
    assert!(
        rt.find(&content_tab_key(GIT, "log")).is_some(),
        "the tab Log in the title"
    );
    assert!(
        rt.find(&content_tab_key(GIT, "console")).is_some(),
        "the tab Console in the title"
    );
    let first = text(&rt, &commit_key(0));
    assert!(
        first.contains("Third commit on main") && first.contains("main"),
        "{first}"
    );
    let all: String = (0..3).map(|index| text(&rt, &commit_key(index))).collect();
    assert!(
        all.contains("Second commit on feature"),
        "every branch: {all}"
    );

    click(&mut rt, &commit_key(0));
    let panel = wait_for_text(&mut rt, PANEL, "one.ts");
    assert!(
        panel.contains("Third commit on main") && panel.contains("1 file"),
        "{panel}"
    );
    assert_eq!(
        rt.state
            .tool_windows
            .selected_element(GIT)
            .map(|id| id.len()),
        Some(40),
        "the commands of the log get the selected commit"
    );

    // The branch feature: its two commits only.
    let branches = wait_for_text(&mut rt, "git-log-branches", "feature");
    assert!(
        branches.contains("feature"),
        "the branch in the tree: {branches}"
    );
    click(&mut rt, &branch_key("refs/heads/feature"));
    let status = wait_for_text(&mut rt, STATUS, "2 commits");
    assert!(status.contains("2 commits"), "{status}");

    click(&mut rt, &content_tab_key(GIT, "console"));
    settle(&mut rt, 2);
    assert!(rt.find("git-console").is_some(), "the console in front");
    assert!(rt.find(STATUS).is_none(), "the log behind it");
}

/// GIT-6, UI-26 (the report of the owner of 2026-12-23): the labels of a commit that has more of them than fits are cut
/// before its subject is, and are not drawn over its author; a folder of the branches has an arrow.
#[test]
fn rs5_ui26_long_labels_leave_the_subject_and_the_author_of_a_commit() {
    use webcyclone_builtin_git::views::{
        STATUS, arrow_key, author_key, branch_key, labels_key, subject_key,
    };

    let subject = "A subject that is the same";
    let project = project().file("one.ts", "1\n");
    let root = project.root();
    git(root, &["init", "-q"]);
    git(root, &["add", "."]);
    git_at(root, 3, &["commit", "-q", "-m", subject]);
    git_at(root, 2, &["commit", "-q", "--allow-empty", "-m", subject]);
    for number in 1..=6 {
        let branch =
            format!("fix/PDU-{number}-a-name-of-a-branch-that-is-much-too-long-for-the-row");
        git(root, &["branch", &branch]);
    }
    let mut rt = open(&project);
    let host = rt.state.project.as_ref().expect("the project").host.clone();
    host.tool_windows.show(GIT.into(), false).expect("shown");
    let status = wait_for_text(&mut rt, STATUS, "2 commits");
    assert!(status.contains("2 commits"), "{status}");
    settle(&mut rt, 2);
    let rect = |rt: &Runtime<State>, key: String| {
        rt.presented(&key)
            .unwrap_or_else(|| panic!("no element {key}"))
            .0
    };
    let (labels, author) = (rect(&rt, labels_key(0)), rect(&rt, author_key(0)));
    assert!(labels[2] > 40., "the labels are there: {labels:?}");
    assert!(
        labels[0] + labels[2] <= author[0],
        "the labels {labels:?} end before the author {author:?}"
    );
    assert!(rt.find(&labels_key(1)).is_none(), "no labels, no room");
    let (with, without) = (rect(&rt, subject_key(0)), rect(&rt, subject_key(1)));
    assert!(
        (with[2] - without[2]).abs() < 0.5,
        "the subject is whole beside its labels: {with:?} {without:?}"
    );
    assert!(with[0] + with[2] <= labels[0], "{with:?} {labels:?}");
    // A press on the arrow of the folder `fix` opens it, and the arrow turns; a press on its row selects it only, as in
    // `main` (docs/decisions/0149).
    let branch = "refs/heads/fix/PDU-1-a-name-of-a-branch-that-is-much-too-long-for-the-row";
    let is_there = |rt: &Runtime<State>| rt.find(&branch_key(branch)).is_some();
    let (folder, closed, opened) = (
        branch_key("folder:local:fix"),
        arrow_key("folder:local:fix", false),
        arrow_key("folder:local:fix", true),
    );
    let branches = wait_for_text(&mut rt, "git-log-branches", "fix");
    assert!(branches.contains("fix") && !is_there(&rt), "{branches}");
    assert!(rt.find(&closed).is_some() && rt.find(&opened).is_none());
    click(&mut rt, &folder);
    settle(&mut rt, 2);
    assert!(!is_there(&rt), "one press selects the folder");
    click(&mut rt, &closed);
    settle(&mut rt, 2);
    assert!(is_there(&rt), "the folder is open");
    assert!(rt.find(&opened).is_some() && rt.find(&closed).is_none());
}

/// RU-4, PL-9: a selection that the core or a plugin makes in the window Project (`tool-windows.select`) is shown when
/// the level of the node comes.
#[test]
fn ru4_pl9_a_node_of_the_project_selected_by_the_core_is_shown_selected() {
    let project = project().file("chosen.json", "{}").file("other.ts", "");
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    let host = rt.state.project.as_ref().expect("the project").host.clone();
    host.tool_windows
        .select(TREE.into(), "chosen.json".into())
        .expect("selected");
    wait_until(&mut rt, "the node is selected", |s| {
        s.tool_windows.selected_element(TREE).as_deref() == Some("chosen.json")
    });
}

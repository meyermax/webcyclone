//! RU-4 (stage R, station R2, docs/decisions/0157): the tool windows of the built-in plugins on Rune, without a window
//! and without the screen — the window Project of `project-tree` on a temporary project: its root and its files, a
//! file opened by the command of the editor (`editor.open-file`, the seam of R3), the menu of the right button of the
//! window (UI-23), the colors of the statuses of a real repository of git (GIT-1).
//!
//! The tests of `crates/app/tests/builtin/project_tree.rs` and `application/project_menu.rs` of `main` are the
//! reference; which of them are here and which are not is in `docs/plans/stage-r/report-tool-windows.md`.

#[path = "../support/mod.rs"]
mod support;

use std::{
    path::Path,
    process::Command as Process,
    sync::{Arc, Mutex, PoisonError},
};

use rune::{Key, KeyEvent, Mods, Runtime};
use webcyclone_core::{
    ExtensionPoint, Registry, TrustLevel,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        manifest::{Manifest, StringResource},
        tool_windows::{ContentKind, Dock, ToolWindow},
        values::{Value, ValueKind},
    },
};
use webcyclone_ui::{
    State,
    testing::{TestProject, click, element_text, headless, settle, wait_until},
    tool_windows::{MenuLine, content_key, menu_item_key, row_key},
};

const TREE: &str = "project-tree.project";

/// The files the command of the editor was asked to open, by every test of this binary: each test has its own names.
static OPENED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn opened() -> Vec<String> {
    OPENED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// The command `editor.open-file` of the editor (R3) as a test plugin has it: it writes down the path.
struct Editor;

impl CommandHandler for Editor {
    fn run(&self, _command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            for arg in args {
                if let (true, Value::Text(path)) = (arg.name == "path", arg.value) {
                    OPENED
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(path);
                }
            }
            Ok(())
        })
    }
}

fn editor(_host: Host) -> Plugin {
    let parameter = |name: &str, kind| Parameter {
        name: name.into(),
        kind,
        required: name == "path",
    };
    Plugin {
        manifest: Manifest {
            id: "editor".into(),
            name_key: "name".into(),
            version: "0.1.0".into(),
            api_version: VERSION.into(),
            contributions: vec![
                Command {
                    id: "editor.open-file".into(),
                    title_key: "open".into(),
                    condition: None,
                    parameters: vec![
                        parameter("path", ValueKind::Text),
                        parameter("line", ValueKind::Integer),
                        parameter("column", ValueKind::Integer),
                    ],
                }
                .into(),
            ],
            strings: vec![StringResource {
                locale: "en".into(),
                toml: "name = \"Editor\"\nopen = \"Open File\"".into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            command_handler: Some(Arc::new(Editor)),
            ..Handlers::default()
        },
    }
}

/// The built-in plugins of this build and the command of the editor that opens a file.
fn with_editor(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let mut errors = webcyclone_app::register_builtin_plugins(registry, host);
    let created = || editor(registry.host_of(host, "editor"));
    errors.extend(
        registry
            .register_created("editor", created, TrustLevel::BuiltIn)
            .err(),
    );
    errors
}

fn project() -> TestProject {
    TestProject::new().with_plugins(with_editor, webcyclone_app::register_builtin_views)
}

/// The window of the project, with the window Project shown at the start and its first rows there.
fn open(project: &TestProject) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the rows of the window Project", |s| {
        s.tool_windows.rows(TREE).len() > 1
    });
    settle(&mut rt, 2);
    rt
}

fn rows(rt: &Runtime<State>) -> Vec<String> {
    rt.state.tool_windows.rows(TREE)
}

fn double_click(rt: &mut Runtime<State>, key: &str) {
    click(rt, key);
    click(rt, key);
}

/// RU-4, AR-5: the window Project is data of the plugin `project-tree`: a tree at the left, with its title and the
/// contributions of the reference.
#[test]
fn ru4_ar5_the_project_is_a_tree_on_the_left() {
    let project = project();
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
    assert!(
        !opened().iter().any(|path| path == "src"),
        "a directory is not opened"
    );
    double_click(&mut rt, &row_key(TREE, "src/open-me.ts"));
    wait_until(&mut rt, "the file is opened", |_| {
        opened().iter().any(|path| path == "src/open-me.ts")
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
    wait_until(&mut rt, "Enter opens the file", |_| {
        opened().iter().any(|path| path == "lib/x.ts")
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
            MenuLine::Separator => "—".to_owned(),
            MenuLine::Item(item) => match (&item.keys, item.is_available) {
                (Some(keys), true) => format!("{} {keys}", item.title),
                (None, true) => item.title.clone(),
                (_, false) => format!("{} (off)", item.title),
            },
        })
        .collect();
    // The items of `project-tree` and of the other built-in plugins of the branch; the ones of the editor and of the
    // terminal, which are not in the branch yet, are not (R3, R5).
    for expected in [
        "New File or Directory… ⌘N",
        "Cut File ⌘X",
        "Copy File ⌘C",
        "Copy Path ⇧⌘C",
        "Rename File… ⇧F6",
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
    // Escape closes it, the focus stays in the window.
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt, 1);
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
    let status = Process::new("/usr/bin/git")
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
}

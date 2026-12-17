//! The built-in plugin `project-tree`.

use std::{fs, path::Path, sync::Arc, time::Duration};

use gpui_kit::TestAppContext;
use webcyclone_app::register_builtin_plugins;
use webcyclone_core::{
    ExtensionPoint, LocalProject,
    api::{
        BoxFuture, Host,
        commands::Command,
        errors::ApiError,
        icons::Icon,
        keymap::{KeyBinding, Platform},
        project::{ChangeKind, DirectoryEntry, EntryKind, FileChange, Project, ProjectEvent},
        texts::Label,
        tool_windows::{ContentKind, Dock, ToolWindow, ToolWindowEvent, TreeNode},
    },
};

use crate::{
    host::take,
    support::{Application, HeldTasks, application, core, directory, result, run},
};

const WINDOW: &str = "project-tree.project";

fn children(
    app: &Application,
    parent: Option<&str>,
    cx: &mut TestAppContext,
) -> Result<Vec<TreeNode>, ApiError> {
    result(app.calls.tree_children(WINDOW, parent).unwrap(), cx)
}

fn ids(nodes: &[TreeNode]) -> Vec<&str> {
    nodes.iter().map(|node| node.id.as_str()).collect()
}

fn event(app: &Application, event: ToolWindowEvent, cx: &mut TestAppContext) {
    let call = app.calls.tool_window_event(WINDOW, event).unwrap();
    assert_eq!(result(call, cx), Ok(()));
}

fn activate(app: &Application, id: &str, cx: &mut TestAppContext) -> Vec<String> {
    event(app, ToolWindowEvent::Activated(id.into()), cx);
    take(&app.log)
}

/// AR-5: the window is data.
#[gpui_kit::test]
fn ar5_the_project_is_a_tree_on_the_left(cx: &mut TestAppContext) {
    let registry = application(Path::new("/work"), cx).registry;

    let window = registry.find::<ToolWindow>(WINDOW).unwrap();
    assert_eq!(window.plugin.as_str(), "project-tree");
    assert_eq!(window.value.location, Dock::Left);
    assert_eq!(window.value.content, ContentKind::Tree);
    let title = registry.text("project-tree", &window.value.title_key, "en");
    assert_eq!(title, "Project");

    let points = registry.contributions("project-tree").into_iter();
    let points: Vec<_> = points.map(|(_, point)| point).collect();
    use ExtensionPoint::{
        Commands, KeyBindings, MenuItems, Notifications, ProjectListeners, TextPrompts, ToolWindows,
    };
    assert_eq!(
        points,
        [
            ToolWindows,
            // Toggle, New File or Directory…, the answer of its field, Select Opened File (UI-13).
            Commands,
            Commands,
            Commands,
            Commands,
            // Select Opened File without a file, with one outside of the project (UI-13).
            Notifications,
            Notifications,
            TextPrompts,
            // Toggle and New File or Directory…, each on macOS and on Windows and Linux.
            KeyBindings,
            KeyBindings,
            KeyBindings,
            KeyBindings,
            ProjectListeners,
        ]
        .into_iter()
        // The menu of the right button (UI-23, docs/decisions/0147): eleven commands of the items and the answers of
        // the fields of Rename… and Paste, the two fields, what Paste says, the twelve items and the keys of seven
        // items on macOS and on Windows and Linux.
        .chain(std::iter::repeat_n(Commands, 13))
        .chain([TextPrompts, TextPrompts, Notifications, Notifications])
        .chain(std::iter::repeat_n(MenuItems, 12))
        .chain(std::iter::repeat_n(KeyBindings, 19))
        .collect::<Vec<_>>()
    );
}

/// ED-5: what the watcher of the core saw comes as events of the project, the tree reads again the
/// directories whose entries came or went.
#[gpui_kit::test]
fn ed5_the_tree_reads_again_the_directories_whose_entries_came_or_went(cx: &mut TestAppContext) {
    let app = application(Path::new("/work"), cx);
    let file = |path: &str, kind| FileChange {
        path: path.into(),
        kind,
    };
    let told = |event: ProjectEvent, cx: &mut TestAppContext| {
        app.calls.project_event(event);
        cx.run_until_parked();
        take(&app.log)
    };
    let changes = ProjectEvent::FilesChanged(vec![
        file("src/new.ts", ChangeKind::Created),
        file("src/deep/gone.ts", ChangeKind::Deleted),
        file("src/other.ts", ChangeKind::Created),
        file("README.md", ChangeKind::Changed),
    ]);
    assert_eq!(
        told(changes, cx),
        [
            "refresh project-tree.project Some(\"src\")",
            "refresh project-tree.project Some(\"src/deep\")",
        ]
    );
    let changes = ProjectEvent::FilesChanged(vec![file("src/a.ts", ChangeKind::Changed)]);
    assert_eq!(told(changes, cx), [""; 0], "the entries are the same");
    let at_the_top = ProjectEvent::FilesChanged(vec![file("new.ts", ChangeKind::Created)]);
    assert_eq!(
        told(at_the_top, cx),
        ["refresh project-tree.project Some(\"\")"]
    );
    let again = ProjectEvent::Rescan(vec!["node_modules/a".into()]);
    assert_eq!(
        told(again, cx),
        [
            "refresh project-tree.project Some(\"node_modules\")",
            "refresh project-tree.project Some(\"node_modules/a\")",
        ]
    );
    let everything = ProjectEvent::Rescan(Vec::new());
    assert_eq!(told(everything, cx), ["refresh project-tree.project None"]);
    assert_eq!(told(ProjectEvent::TrustChanged(true), cx), [""; 0]);
}

#[gpui_kit::test]
fn ar3_the_tree_is_directories_and_then_files_by_name_in_any_case(cx: &mut TestAppContext) {
    let root = directory(&[
        "b.ts",
        "A.ts",
        "c.ts",
        "README.md",
        ".hidden",
        "Я.ts",
        "ю.ts",
        "zeta/",
        "Docs/",
        "src/z.ts",
        "src/a.ts",
        "src/lib/deep/x.ts",
    ]);
    let app = application(root.path(), cx);

    let top = children(&app, Some(""), cx).unwrap();
    let expected = [
        "Docs",
        "src",
        "zeta",
        ".hidden",
        "A.ts",
        "b.ts",
        "c.ts",
        "README.md",
        "ю.ts",
        "Я.ts",
    ];
    assert_eq!(ids(&top), expected);
    for (index, node) in top.iter().enumerate() {
        assert_eq!(node.label, Label::Data(node.id.clone()));
        assert_eq!(node.expandable, index < 3, "{}", node.id);
        // UI-5: the core draws the picture of the type of the file.
        let icon = match index < 3 {
            true => Icon::Directory,
            false => Icon::File(node.id.clone()),
        };
        assert_eq!(node.icon, Some(icon), "{}", node.id);
    }

    // The id is the path in the project, the label is the name.
    let nested = children(&app, Some("src"), cx).unwrap();
    assert_eq!(ids(&nested), ["src/lib", "src/a.ts", "src/z.ts"]);
    let labels: Vec<_> = nested.iter().map(|node| node.label.clone()).collect();
    assert_eq!(labels, ["lib", "a.ts", "z.ts"].map(Label::from));
    let deep = children(&app, Some("src/lib/deep"), cx).unwrap();
    assert_eq!(ids(&deep), ["src/lib/deep/x.ts"]);
    assert_eq!(children(&app, Some("Docs"), cx), Ok(Vec::new()));
}

/// The order does not depend on the order of the disk when names differ only in case. The disk of a
/// Mac has no such names, so the project is replaced.
#[gpui_kit::test]
fn ar3_names_that_differ_in_case_have_an_order(cx: &mut TestAppContext) {
    struct Names(Vec<&'static str>);

    impl Project for Names {
        fn root(&self) -> BoxFuture<'_, String> {
            Box::pin(std::future::ready("/work".into()))
        }

        fn is_trusted(&self) -> bool {
            false
        }

        fn read_directory(
            &self,
            _: String,
        ) -> BoxFuture<'_, Result<Vec<DirectoryEntry>, ApiError>> {
            let entries = self.0.iter().map(|name| DirectoryEntry {
                name: (*name).into(),
                kind: EntryKind::File,
                symbolic_link: false,
            });
            Box::pin(std::future::ready(Ok(entries.collect())))
        }
    }

    let expected = ["README", "Readme", "readme"];
    for names in [expected, ["readme", "Readme", "README"]] {
        let app = core(Path::new("/work"), cx);
        let host = Host {
            project: Arc::new(Names(names.to_vec())),
            ..app.host.clone()
        };
        assert_eq!(register_builtin_plugins(&app.registry, &host), []);
        assert_eq!(ids(&children(&app, Some(""), cx).unwrap()), expected);
    }
}

#[cfg(unix)]
#[gpui_kit::test]
fn ar3_a_link_to_a_directory_expands_and_a_broken_one_does_not(cx: &mut TestAppContext) {
    use std::os::unix::{fs::symlink, net::UnixListener};

    let root = directory(&["src/a.ts", "z.ts"]);
    symlink("src", root.path().join("m-directory")).unwrap();
    symlink("z.ts", root.path().join("m-file")).unwrap();
    symlink("nowhere", root.path().join("m-broken")).unwrap();
    let _socket = UnixListener::bind(root.path().join("m-socket")).unwrap();
    let app = application(root.path(), cx);

    let nodes = children(&app, Some(""), cx).unwrap();
    let nodes: Vec<_> = nodes
        .iter()
        .map(|node| (node.id.as_str(), node.expandable))
        .collect();
    let expected = [
        ("m-directory", true),
        ("src", true),
        ("m-broken", false),
        ("m-file", false),
        ("m-socket", false),
        ("z.ts", false),
    ];
    assert_eq!(nodes, expected);
    let nested = children(&app, Some("m-directory"), cx).unwrap();
    assert_eq!(ids(&nested), ["m-directory/a.ts"]);

    assert_eq!(
        activate(&app, "m-file", cx),
        ["editor.open-file Text(\"m-file\")"]
    );
    for not_a_file in ["m-directory", "m-broken", "m-socket"] {
        assert_eq!(activate(&app, not_a_file, cx), [""; 0], "{not_a_file}");
    }
}

#[gpui_kit::test]
fn ar3_an_activated_file_is_opened_with_the_command_of_the_core(cx: &mut TestAppContext) {
    let root = directory(&["main.ts", "src/lib/a b.ts"]);
    let app = application(root.path(), cx);
    for parent in [None, Some("src"), Some("src/lib")] {
        children(&app, parent, cx).unwrap();
    }

    for file in ["main.ts", "src/lib/a b.ts"] {
        let opened = format!("editor.open-file Text({file:?})");
        assert_eq!(activate(&app, file, cx), [opened]);
        for other in [ToolWindowEvent::Selected, ToolWindowEvent::Expanded] {
            event(&app, other(file.into()), cx);
            assert_eq!(take(&app.log), [""; 0]);
        }
    }
    assert_eq!(app.registry.stats("editor").unwrap().calls, 2);
    assert_eq!(app.registry.stats("project-tree").unwrap().errors, 0);
}

#[gpui_kit::test]
fn ar3_an_activated_directory_is_not_opened(cx: &mut TestAppContext) {
    let root = directory(&["src/lib/a.ts", "lib", "empty/"]);
    let app = application(root.path(), cx);
    for parent in [Some(""), Some("src")] {
        children(&app, parent, cx).unwrap();
    }
    for path in ["src", "src/lib", "empty"] {
        assert_eq!(activate(&app, path, cx), [""; 0], "{path}");
    }
    // A file of the same name in another directory is.
    assert_eq!(activate(&app, "lib", cx).len(), 1);
}

/// The tree follows the disk: what a name was when it was read last counts.
#[gpui_kit::test]
fn ar3_a_directory_that_became_a_file_is_opened(cx: &mut TestAppContext) {
    let root = directory(&["src/a/x.ts"]);
    let app = application(root.path(), cx);
    children(&app, Some("src"), cx).unwrap();
    assert_eq!(activate(&app, "src/a", cx), [""; 0]);

    fs::remove_dir_all(root.path().join("src/a")).unwrap();
    fs::write(root.path().join("src/a"), "").unwrap();
    children(&app, Some("src"), cx).unwrap();
    assert_eq!(activate(&app, "src/a", cx).len(), 1);
}

/// REL-1: the core shows the error, the plugin goes on.
#[gpui_kit::test]
fn rel1_a_directory_that_is_gone_is_an_error_of_one_level(cx: &mut TestAppContext) {
    let root = directory(&["src/a.ts"]);
    let app = application(root.path(), cx);
    let error = children(&app, Some("gone"), cx).unwrap_err();
    assert_eq!(error.code, "project.not-found");
    assert_eq!(app.registry.stats("project-tree").unwrap().errors, 1);
    assert_eq!(ids(&children(&app, Some(""), cx).unwrap()), ["src"]);
}

/// AR-4: a disk that does not answer costs one request, and only until its limit.
#[gpui_kit::test]
fn ar4_a_disk_that_hangs_ends_with_a_timeout(cx: &mut TestAppContext) {
    let root = directory(&["a.ts"]);
    let app = core(root.path(), cx);
    let disk = Arc::new(HeldTasks::default());
    let host = Host {
        project: Arc::new(LocalProject::new(root.path(), disk.clone()).unwrap()),
        ..app.host.clone()
    };
    assert_eq!(register_builtin_plugins(&app.registry, &host), []);

    let call = app.calls.tree_children(WINDOW, Some("")).unwrap();
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(5));
    assert_eq!(result(call, cx).unwrap_err().code, "call.timeout");

    let call = app.calls.tree_children(WINDOW, Some("")).unwrap();
    cx.run_until_parked();
    // The disk is back, the first answer has nobody to go to.
    let tasks = std::mem::take(&mut *disk.0.lock().unwrap());
    assert_eq!(tasks.len(), 2);
    for task in tasks {
        cx.executor().spawn(task).detach();
    }
    assert_eq!(ids(&result(call, cx).unwrap()), ["a.ts"]);
}

/// Opening fails at once when nobody has the command: a build without the editor.
#[gpui_kit::test]
fn ar1_the_tree_works_without_the_editor(cx: &mut TestAppContext) {
    let root = directory(&["a.ts"]);
    let app = application(root.path(), cx);
    app.registry.unregister("editor").unwrap();
    assert_eq!(ids(&children(&app, Some(""), cx).unwrap()), ["a.ts"]);
    let activated = ToolWindowEvent::Activated("a.ts".into());
    let call = app.calls.tool_window_event(WINDOW, activated).unwrap();
    assert_eq!(result(call, cx).unwrap_err().code, "commands.unknown");
}

#[gpui_kit::test]
fn ar3_the_command_toggles_the_window(cx: &mut TestAppContext) {
    let app = application(Path::new("/work"), cx);
    let command = app.registry.find::<Command>("project-tree.toggle").unwrap();
    assert!(command.value.parameters.is_empty(), "for Find Action");
    let title = &command.value.title_key;
    let title = app.registry.text("project-tree", title, "en");
    assert_eq!(title, "Toggle Project Tree");

    assert_eq!(run(&app, "project-tree.toggle", cx), Ok(()));
    assert_eq!(take(&app.log), ["toggle project-tree.project"]);
}

#[gpui_kit::test]
fn ui1_the_command_has_one_shortcut_on_every_platform(cx: &mut TestAppContext) {
    let registry = application(Path::new("/work"), cx).registry;
    let bindings = registry.all::<KeyBinding>();
    for (platform, keys) in [
        (Platform::Macos, "cmd-1"),
        (Platform::Windows, "alt-1"),
        (Platform::Linux, "alt-1"),
    ] {
        let bindings = bindings.iter().filter(|binding| {
            let platforms = &binding.value.platforms;
            let is_here = platforms.is_empty() || platforms.contains(&platform);
            is_here && binding.value.command == "project-tree.toggle"
        });
        let bindings: Vec<_> = bindings
            .map(|binding| (binding.value.keys.as_str(), &binding.value.context))
            .collect();
        assert_eq!(bindings, [(keys, &None)], "{platform:?}");
    }
}

/// A window of another content is not asked for.
#[gpui_kit::test]
fn ar3_the_window_has_no_list_and_no_text(cx: &mut TestAppContext) {
    let app = application(Path::new("/work"), cx);
    let list = app.calls.list_items(WINDOW).err().unwrap();
    assert_eq!(list.code, "tool-windows.wrong-content");
    let text = app.calls.text(WINDOW).err().unwrap();
    assert_eq!(text.code, "tool-windows.wrong-content");
}

/// UI-13: the top of the tree is one node, the root of the project — its name, where it is, expanded — with the top
/// of the project below it; it opens nothing.
#[gpui_kit::test]
fn ui13_the_top_of_the_tree_is_the_root_of_the_project(cx: &mut TestAppContext) {
    let root = directory(&["src/a.ts", "b.ts"]);
    let app = application(root.path(), cx);
    let top = children(&app, None, cx).unwrap();
    let name = root
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(top.len(), 1, "{top:?}");
    let node = &top[0];
    assert_eq!(
        (node.id.as_str(), &node.label, node.path.as_deref()),
        ("", &Label::Data(name.clone()), Some(""))
    );
    assert!(node.expandable && node.expanded, "{node:?}");
    assert_eq!(node.icon, Some(Icon::Directory));
    let detail = node.detail.clone().unwrap();
    assert!(detail.ends_with(&format!("/{name}")), "{detail}");
    assert_eq!(ids(&children(&app, Some(""), cx).unwrap()), ["src", "b.ts"]);
    assert_eq!(activate(&app, "", cx), [""; 0]);
}

/// UI-19: the tree does not show the directories where version control keeps its own data — `.git`, `.hg`, `.svn` —,
/// and what changes in them does not read the tree again; the other directories that start with a dot are shown.
#[gpui_kit::test]
fn ui19_the_tree_does_not_show_the_directories_of_version_control(cx: &mut TestAppContext) {
    let root = directory(&[
        ".git/HEAD",
        ".hg/store/a",
        ".svn/entries",
        ".github/workflows/ci.yml",
        ".vscode/settings.json",
        "src/a.ts",
        "web/.git",
    ]);
    let app = application(root.path(), cx);
    assert_eq!(
        ids(&children(&app, Some(""), cx).unwrap()),
        [".github", ".vscode", "src", "web"]
    );
    // A worktree or a submodule has a file `.git`.
    assert_eq!(ids(&children(&app, Some("web"), cx).unwrap()), [""; 0]);
    take(&app.log);
    let file = |path: &str| FileChange {
        path: path.into(),
        kind: ChangeKind::Created,
    };
    let changes = ProjectEvent::FilesChanged(vec![
        file(".git/index.lock"),
        file(".git/refs/heads/main"),
        file("src/b.ts"),
    ]);
    app.calls.project_event(changes);
    cx.run_until_parked();
    assert_eq!(
        take(&app.log),
        ["refresh project-tree.project Some(\"src\")"]
    );
}

/// UI-19: the tree does not show `.DS_Store`, which only the Finder writes, in any directory, and the Finder writing
/// one does not read the tree again; the other files that start with a dot are shown.
#[gpui_kit::test]
fn ui19_the_tree_does_not_show_what_the_finder_writes(cx: &mut TestAppContext) {
    let root = directory(&[".DS_Store", ".env", "src/.DS_Store", "src/a.ts"]);
    let app = application(root.path(), cx);
    assert_eq!(ids(&children(&app, Some(""), cx).unwrap()), ["src", ".env"]);
    assert_eq!(ids(&children(&app, Some("src"), cx).unwrap()), ["src/a.ts"]);
    take(&app.log);
    let file = |path: &str| FileChange {
        path: path.into(),
        kind: ChangeKind::Created,
    };
    let changes = ProjectEvent::FilesChanged(vec![file(".DS_Store"), file("src/.DS_Store")]);
    app.calls.project_event(changes);
    cx.run_until_parked();
    assert_eq!(take(&app.log), [""; 0]);
}

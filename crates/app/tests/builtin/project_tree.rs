//! The plugin `project-tree` behind a host that the test plays: what it asks of its window, what its tree has of a project
//! on the disk. The window itself is in `tests/tool_windows`. The tests of `main` have their text.

use std::{cell::RefCell, fs, path::Path, sync::Arc, thread, time::Duration};

use webcyclone_core::{
    Call, Calls, LocalProject, Registry, Runtime as _, TrustLevel,
    api::{
        BoxFuture, Host,
        commands::{Argument, Command},
        errors::ApiError,
        icons::Icon,
        keymap::{KeyBinding, Platform},
        project::{
            ChangeKind, DirectoryEntry, EntryKind, EntryTime, FileChange, Project, ProjectEvent,
        },
        texts::Label,
        tool_windows::{ToolWindowEvent, TreeNode},
    },
    testing::{ManualRuntime, Pool, TestHost, eventually, wait},
};

use crate::on_disk::{HeldTasks, directory};

const WINDOW: &str = "project-tree.project";
const ROW: &str = "src/a.ts";

/// What the tree selects by itself after Move… of [`ROW`] to `lib`, when the person selects these rows before the project
/// says that the file moved.
fn selected_after(rows: &[&str]) -> Vec<String> {
    let runtime = Pool::new(2);
    let host = TestHost::with_calls(Calls::new(Registry::new(), runtime.clone()), runtime);
    host.register(webcyclone_builtin_project_tree::plugin);
    let element = vec![Argument::new("element", ROW)];
    // The dialog is of the editor, which is not here.
    let _ = wait(
        host.calls
            .run_command("project-tree.move", element)
            .unwrap(),
    );
    for row in rows {
        let event = ToolWindowEvent::Selected((*row).into());
        let told = host.calls.tool_window_event_by_person(WINDOW, event);
        wait(told.unwrap()).unwrap();
    }
    host.take_log();
    let change = |path: &str, kind| FileChange {
        path: path.into(),
        kind,
    };
    host.calls.project_event(ProjectEvent::FilesChanged(vec![
        change(ROW, ChangeKind::Deleted),
        change("lib/a.ts", ChangeKind::Created),
    ]));
    let log = RefCell::new(Vec::new());
    eventually(|| {
        log.borrow_mut().extend(host.take_log());
        log.borrow().contains(&format!("refresh {WINDOW} src"))
    });
    // The selection comes after the rows are asked for again.
    thread::sleep(Duration::from_millis(50));
    let mut log = log.into_inner();
    log.extend(host.take_log());
    let selected = format!("select {WINDOW} ");
    let selected = log.iter().filter_map(|line| line.strip_prefix(&selected));
    selected.map(str::to_owned).collect()
}

/// UI-61, U34: the row of a file that moved is selected where it went, unless the person selected another one meanwhile.
#[test]
fn u34_ui61_a_choice_of_the_person_stays_after_a_move() {
    assert_eq!(selected_after(&[]), ["lib"], "on the way to the file");
    assert_eq!(selected_after(&[ROW]), ["lib"], "the row that moves");
    assert_eq!(selected_after(&["notes.txt"]), [""; 0]);
}

/// The plugin with a project on the disk and a clock that the test moves.
struct Desk {
    runtime: Arc<ManualRuntime>,
    host: TestHost,
}

impl Desk {
    /// A project that is not there.
    fn empty() -> Self {
        Self::on(Path::new("/work"))
    }

    fn on(root: &Path) -> Self {
        Self::of(root, |runtime| {
            Arc::new(LocalProject::new(root, runtime).unwrap())
        })
    }

    fn of(root: &Path, project: impl FnOnce(Arc<ManualRuntime>) -> Arc<dyn Project>) -> Self {
        let runtime = ManualRuntime::new();
        let host = TestHost::at(root, runtime.clone());
        let services = Host {
            project: project(runtime.clone()),
            ..host.host()
        };
        let plugin = webcyclone_builtin_project_tree::plugin(services);
        host.registry.register(plugin, TrustLevel::BuiltIn).unwrap();
        Self { runtime, host }
    }

    /// What a call made of it, which must have ended.
    fn result<T: 'static>(&self, call: Call<T>) -> Result<T, ApiError> {
        let result = self.runtime.result(&mut Box::pin(call));
        result.expect("the call ended")
    }

    fn children(&self, parent: Option<&str>) -> Result<Vec<TreeNode>, ApiError> {
        self.result(self.host.calls.tree_children(WINDOW, parent).unwrap())
    }

    fn event(&self, event: ToolWindowEvent) {
        let call = self.host.calls.tool_window_event(WINDOW, event).unwrap();
        assert_eq!(self.result(call), Ok(()));
    }

    /// What came of Enter on a row. The editor of the test opens any file.
    fn activate(&self, id: &str) -> Vec<String> {
        self.host.documents.add_file(id, "");
        self.event(ToolWindowEvent::Activated(id.into()));
        self.host.take_log()
    }

    fn run(&self, command: &str) -> Result<(), ApiError> {
        self.result(self.host.calls.run_command(command, Vec::new()).unwrap())
    }
}

fn ids(nodes: &[TreeNode]) -> Vec<&str> {
    nodes.iter().map(|node| node.id.as_str()).collect()
}

/// ED-5: what the watcher of the core saw comes as events of the project, the tree reads again the
/// directories whose entries came or went.
#[test]
fn ed5_the_tree_reads_again_the_directories_whose_entries_came_or_went() {
    let app = Desk::empty();
    let file = |path: &str, kind| FileChange {
        path: path.into(),
        kind,
    };
    let told = |event: ProjectEvent| {
        app.host.calls.project_event(event);
        app.runtime.run();
        app.host.take_log()
    };
    let changes = ProjectEvent::FilesChanged(vec![
        file("src/new.ts", ChangeKind::Created),
        file("src/deep/gone.ts", ChangeKind::Deleted),
        file("src/other.ts", ChangeKind::Created),
        file("README.md", ChangeKind::Changed),
    ]);
    assert_eq!(
        told(changes),
        [
            "refresh project-tree.project src",
            "refresh project-tree.project src/deep",
        ]
    );
    let changes = ProjectEvent::FilesChanged(vec![file("src/a.ts", ChangeKind::Changed)]);
    assert_eq!(told(changes), [""; 0], "the entries are the same");
    let at_the_top = ProjectEvent::FilesChanged(vec![file("new.ts", ChangeKind::Created)]);
    assert_eq!(told(at_the_top), ["refresh project-tree.project "]);
    let again = ProjectEvent::Rescan(vec!["node_modules/a".into()]);
    assert_eq!(
        told(again),
        [
            "refresh project-tree.project node_modules",
            "refresh project-tree.project node_modules/a",
        ]
    );
    let everything = ProjectEvent::Rescan(Vec::new());
    assert_eq!(told(everything), ["refresh project-tree.project"]);
    assert_eq!(told(ProjectEvent::TrustChanged(true)), [""; 0]);
}

#[test]
fn ar3_the_tree_is_directories_and_then_files_by_name_in_any_case() {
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
    let app = Desk::on(root.path());

    let top = app.children(Some("")).unwrap();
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
    let nested = app.children(Some("src")).unwrap();
    assert_eq!(ids(&nested), ["src/lib", "src/a.ts", "src/z.ts"]);
    let labels: Vec<_> = nested.iter().map(|node| node.label.clone()).collect();
    assert_eq!(labels, ["lib", "a.ts", "z.ts"].map(Label::from));
    let deep = app.children(Some("src/lib/deep")).unwrap();
    assert_eq!(ids(&deep), ["src/lib/deep/x.ts"]);
    assert_eq!(app.children(Some("Docs")), Ok(Vec::new()));
}

/// The order does not depend on the order of the disk when names differ only in case. The disk of a
/// Mac has no such names, so the project is replaced.
#[test]
fn ar3_names_that_differ_in_case_have_an_order() {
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

        fn read_times(&self, _: String) -> BoxFuture<'_, Result<Vec<EntryTime>, ApiError>> {
            Box::pin(std::future::ready(Ok(Vec::new())))
        }

        fn absolute_path(&self, path: String) -> Result<String, ApiError> {
            Ok(format!("/work/{path}"))
        }
    }

    let expected = ["README", "Readme", "readme"];
    for names in [expected, ["readme", "Readme", "README"]] {
        let names = Names(names.to_vec());
        let app = Desk::of(Path::new("/work"), |_| Arc::new(names));
        assert_eq!(ids(&app.children(Some("")).unwrap()), expected);
    }
}

#[cfg(unix)]
#[test]
fn ar3_a_link_to_a_directory_expands_and_a_broken_one_does_not() {
    use std::os::unix::{fs::symlink, net::UnixListener};

    let root = directory(&["src/a.ts", "z.ts"]);
    symlink("src", root.path().join("m-directory")).unwrap();
    symlink("z.ts", root.path().join("m-file")).unwrap();
    symlink("nowhere", root.path().join("m-broken")).unwrap();
    let _socket = UnixListener::bind(root.path().join("m-socket")).unwrap();
    let app = Desk::on(root.path());

    let nodes = app.children(Some("")).unwrap();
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
    let nested = app.children(Some("m-directory")).unwrap();
    assert_eq!(ids(&nested), ["m-directory/a.ts"]);

    assert_eq!(app.activate("m-file"), ["open m-file"]);
    for not_a_file in ["m-directory", "m-broken", "m-socket"] {
        assert_eq!(app.activate(not_a_file), [""; 0], "{not_a_file}");
    }
}

#[test]
fn ar3_an_activated_file_is_opened_with_the_command_of_the_core() {
    let root = directory(&["main.ts", "src/lib/a b.ts"]);
    let app = Desk::on(root.path());
    for parent in [None, Some("src"), Some("src/lib")] {
        app.children(parent).unwrap();
    }

    for file in ["main.ts", "src/lib/a b.ts"] {
        let opened = format!("open {file}");
        assert_eq!(app.activate(file), [opened]);
        for other in [ToolWindowEvent::Selected, ToolWindowEvent::Expanded] {
            app.event(other(file.into()));
            assert_eq!(app.host.take_log(), [""; 0]);
        }
    }
    assert_eq!(app.host.registry.stats("editor").unwrap().calls, 2);
    assert_eq!(app.host.registry.stats("project-tree").unwrap().errors, 0);
}

#[test]
fn ar3_an_activated_directory_is_not_opened() {
    let root = directory(&["src/lib/a.ts", "lib", "empty/"]);
    let app = Desk::on(root.path());
    for parent in [Some(""), Some("src")] {
        app.children(parent).unwrap();
    }
    for path in ["src", "src/lib", "empty"] {
        assert_eq!(app.activate(path), [""; 0], "{path}");
    }
    // A file of the same name in another directory is.
    assert_eq!(app.activate("lib").len(), 1);
}

/// The tree follows the disk: what a name was when it was read last counts.
#[test]
fn ar3_a_directory_that_became_a_file_is_opened() {
    let root = directory(&["src/a/x.ts"]);
    let app = Desk::on(root.path());
    app.children(Some("src")).unwrap();
    assert_eq!(app.activate("src/a"), [""; 0]);

    fs::remove_dir_all(root.path().join("src/a")).unwrap();
    fs::write(root.path().join("src/a"), "").unwrap();
    app.children(Some("src")).unwrap();
    assert_eq!(app.activate("src/a").len(), 1);
}

/// REL-1: the core shows the error, the plugin goes on.
#[test]
fn rel1_a_directory_that_is_gone_is_an_error_of_one_level() {
    let root = directory(&["src/a.ts"]);
    let app = Desk::on(root.path());
    let error = app.children(Some("gone")).unwrap_err();
    assert_eq!(error.code, "project.not-found");
    assert_eq!(app.host.registry.stats("project-tree").unwrap().errors, 1);
    assert_eq!(ids(&app.children(Some("")).unwrap()), ["src"]);
}

/// AR-4: a disk that does not answer costs one request, and only until its limit.
#[test]
fn ar4_a_disk_that_hangs_ends_with_a_timeout() {
    let root = directory(&["a.ts"]);
    let disk = Arc::new(HeldTasks::default());
    let tasks_of = disk.clone();
    let app = Desk::of(root.path(), |_| {
        Arc::new(LocalProject::new(root.path(), tasks_of).unwrap())
    });

    let call = app.host.calls.tree_children(WINDOW, Some("")).unwrap();
    app.runtime.run();
    app.runtime.advance(Duration::from_secs(5));
    assert_eq!(app.result(call).unwrap_err().code, "call.timeout");

    let call = app.host.calls.tree_children(WINDOW, Some("")).unwrap();
    app.runtime.run();
    // The disk is back, the first answer has nobody to go to.
    let tasks = std::mem::take(&mut *disk.0.lock().unwrap());
    assert_eq!(tasks.len(), 2);
    for task in tasks {
        app.runtime.spawn(task);
    }
    assert_eq!(ids(&app.result(call).unwrap()), ["a.ts"]);
}

/// Opening fails at once when nobody has the command: a build without the editor.
#[test]
fn ar1_the_tree_works_without_the_editor() {
    let root = directory(&["a.ts"]);
    let app = Desk::on(root.path());
    app.host.registry.unregister("editor").unwrap();
    assert_eq!(ids(&app.children(Some("")).unwrap()), ["a.ts"]);
    let activated = ToolWindowEvent::Activated("a.ts".into());
    let call = app.host.calls.tool_window_event(WINDOW, activated).unwrap();
    assert_eq!(app.result(call).unwrap_err().code, "commands.unknown");
}

#[test]
fn ar3_the_command_toggles_the_window() {
    let app = Desk::empty();
    let command = app
        .host
        .registry
        .find::<Command>("project-tree.toggle")
        .unwrap();
    assert!(command.value.parameters.is_empty(), "for Find Action");
    let title = &command.value.title_key;
    let title = app.host.registry.text("project-tree", title, "en");
    assert_eq!(title, "Toggle Project Tree");

    assert_eq!(app.run("project-tree.toggle"), Ok(()));
    assert_eq!(app.host.take_log(), ["toggle project-tree.project"]);
}

#[test]
fn ui1_the_command_has_one_shortcut_on_every_platform() {
    let registry = Desk::empty().host.registry;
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
#[test]
fn ar3_the_window_has_no_list_and_no_text() {
    let app = Desk::empty();
    let list = app.host.calls.list_items(WINDOW).err().unwrap();
    assert_eq!(list.code, "tool-windows.wrong-content");
    let text = app.host.calls.text(WINDOW).err().unwrap();
    assert_eq!(text.code, "tool-windows.wrong-content");
}

/// UI-13: the top of the tree is one node, the root of the project — its name, where it is, expanded — with the top
/// of the project below it; it opens nothing.
#[test]
fn ui13_the_top_of_the_tree_is_the_root_of_the_project() {
    let root = directory(&["src/a.ts", "b.ts"]);
    let app = Desk::on(root.path());
    let top = app.children(None).unwrap();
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
    assert_eq!(ids(&app.children(Some("")).unwrap()), ["src", "b.ts"]);
    assert_eq!(app.activate(""), [""; 0]);
}

/// UI-19: the tree does not show the directories where version control keeps its own data — `.git`, `.hg`, `.svn` —,
/// and what changes in them does not read the tree again; the other directories that start with a dot are shown.
#[test]
fn ui19_the_tree_does_not_show_the_directories_of_version_control() {
    let root = directory(&[
        ".git/HEAD",
        ".hg/store/a",
        ".svn/entries",
        ".github/workflows/ci.yml",
        ".vscode/settings.json",
        "src/a.ts",
        "web/.git",
    ]);
    let app = Desk::on(root.path());
    assert_eq!(
        ids(&app.children(Some("")).unwrap()),
        [".github", ".vscode", "src", "web"]
    );
    // A worktree or a submodule has a file `.git`.
    assert_eq!(ids(&app.children(Some("web")).unwrap()), [""; 0]);
    app.host.take_log();
    let file = |path: &str| FileChange {
        path: path.into(),
        kind: ChangeKind::Created,
    };
    let changes = ProjectEvent::FilesChanged(vec![
        file(".git/index.lock"),
        file(".git/refs/heads/main"),
        file("src/b.ts"),
    ]);
    app.host.calls.project_event(changes);
    app.runtime.run();
    assert_eq!(app.host.take_log(), ["refresh project-tree.project src"]);
}

/// UI-19: the tree does not show `.DS_Store`, which only the Finder writes, in any directory, and the Finder writing
/// one does not read the tree again; the other files that start with a dot are shown.
#[test]
fn ui19_the_tree_does_not_show_what_the_finder_writes() {
    let root = directory(&[".DS_Store", ".env", "src/.DS_Store", "src/a.ts"]);
    let app = Desk::on(root.path());
    assert_eq!(ids(&app.children(Some("")).unwrap()), ["src", ".env"]);
    assert_eq!(ids(&app.children(Some("src")).unwrap()), ["src/a.ts"]);
    app.host.take_log();
    let file = |path: &str| FileChange {
        path: path.into(),
        kind: ChangeKind::Created,
    };
    let changes = ProjectEvent::FilesChanged(vec![file(".DS_Store"), file("src/.DS_Store")]);
    app.host.calls.project_event(changes);
    app.runtime.run();
    assert_eq!(app.host.take_log(), [""; 0]);
}

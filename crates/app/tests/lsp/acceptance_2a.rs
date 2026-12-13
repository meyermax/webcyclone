//! The acceptance of stage 2a (UI-8, REL-3, NAV-3; docs/plans/stage-2a.md, "Цель и приёмка") as one test,
//! with the keys and the commands of the user and the real `tsc --lsp` of two trusted projects: started
//! by `launch_any` as `webcyclone` starts, the directory of Open Project… answered by the test platform as
//! the system answers it.
//!
//! The same scenario in the real window: `crates/app/examples/window_pictures/acceptance-2a`.

use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, FocusHandle, TestAppContext, Window,
    test::{TestQueryExt as _, TestWindowExt as _},
};
use tempfile::TempDir;
use webcyclone_app::{
    Application, Launching, NEXT_PROJECT, OPEN_PROJECT, PREVIOUS_PROJECT, QUIT, Reports, Startup,
    WAITING_ID, active_project, launch_any, project_windows,
};
use webcyclone_builtin_lsp as lsp;
use webcyclone_core::{Paths, api::text::Position};
use webcyclone_editor::{GO_TO_DECLARATION, GO_TO_LINE};
use webcyclone_ui::{PlaceState, search::GO_TO_FILE};

use crate::{acceptance, window::NoNetwork};

const MAIN: &str = "src/main.ts";
const SHAPES: &str = "src/фигуры.ts";
const DECLARED: &str = "src/объявления.ts";
/// The same files in both projects: a file opened in the wrong one would be seen.
const FILES: &[(&str, &str)] = &[
    ("tsconfig.json", acceptance::CONFIG),
    (
        MAIN,
        "import { площадь } from \"./фигуры\";\nimport { объявлено } from \"./объявления\";\n\nexport const итог = площадь(2) + объявлено;\nconsole.log(итог);\n",
    ),
    (
        SHAPES,
        "export function площадь(сторона: number): number {\n  return сторона * сторона;\n}\n",
    ),
    (DECLARED, "export const объявлено = 42;\n"),
];

/// Two projects of one user: their directories and the files of the user.
struct User {
    a: TempDir,
    b: TempDir,
    config: TempDir,
}

impl User {
    /// `None` without the network: `acceptance::typescript` says so.
    fn new() -> Option<Self> {
        let package = acceptance::typescript()?;
        let user = Self {
            a: tempfile::tempdir().unwrap(),
            b: tempfile::tempdir().unwrap(),
            config: tempfile::tempdir().unwrap(),
        };
        for root in [user.a(), user.b()] {
            for (path, text) in FILES {
                let file = root.join(path);
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(file, text).unwrap();
            }
            acceptance::put_typescript(&root, user.config.path(), &package);
        }
        let trusted = format!("projects = [{:?}, {:?}]\n", user.a(), user.b());
        std::fs::write(user.config.path().join("trusted-projects.toml"), trusted).unwrap();
        Some(user)
    }

    fn a(&self) -> PathBuf {
        self.a.path().canonicalize().unwrap()
    }

    fn b(&self) -> PathBuf {
        self.b.path().canonicalize().unwrap()
    }

    /// Starts the application as `webcyclone` does: with the directory of the command line, or without one
    /// as from Finder.
    fn launch(&self, named: Option<PathBuf>, cx: &TestAppContext) -> Run {
        let config = self.config.path().to_owned();
        let launching = Launching {
            project: named,
            from_the_system: Vec::new(),
            paths: Ok(Paths::new(&config)),
            opening: Rc::new(move |project| Startup {
                paths: Ok(Paths::new(&config)),
                fetch: Arc::new(NoNetwork),
                // The real one, as in `Startup::new`.
                watch_the_disk: true,
                open_file: Rc::new(|_, _, _| {}),
                register_plugins: webcyclone_app::register_builtin_plugins,
                ..Startup::new(project)
            }),
        };
        let cx = cx.new_app();
        // The threads of the system wake the tasks: the watcher, the server, the files of the user.
        cx.executor().allow_parking();
        let quits = Rc::new(Cell::new(0));
        let counted = quits.clone();
        let quit = move |_: &App| counted.set(counted.get() + 1);
        cx.update(|cx| launch_any(launching, Reports::default(), quit, cx));
        let run = Run { cx, quits };
        run.wait_until("a project in front", |run| run.front().is_some());
        run
    }
}

/// What a project shows the user: its tabs with their carets, the one that is current, the splits, the
/// tool windows.
#[derive(Debug, PartialEq)]
struct Shown {
    tabs: Vec<(String, Position)>,
    current: Option<String>,
    layout: String,
    tool_windows: Vec<PlaceState>,
}

/// One run of the application.
struct Run {
    cx: TestAppContext,
    quits: Rc<Cell<usize>>,
}

impl Run {
    fn settle(&self) {
        for _ in 0..2 {
            self.cx.run_until_parked();
            self.cx.executor().advance_clock(Duration::from_millis(20));
            for window in self.cx.read(|cx| cx.windows()) {
                let mut cx = self.cx.clone();
                let _ = cx.update_window(window, |_, window, cx| window.render_frame(cx));
            }
        }
        self.cx.run_until_parked();
    }

    /// Waits on the real clock: the server and the disk are real.
    fn wait_until(&self, what: &str, condition: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            self.settle();
            if condition(self) {
                return;
            }
            assert!(Instant::now() < deadline, "{what}: not in 30 s");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The roots of the projects in their order, and which of them are put together.
    fn projects(&self) -> Vec<(PathBuf, bool)> {
        let windows = self.cx.update(project_windows);
        let windows = windows.into_iter();
        windows
            .map(|shown| (shown.root, shown.application.is_some()))
            .collect()
    }

    fn window_of(&self, root: &Path) -> AnyWindowHandle {
        let windows = self.cx.update(project_windows);
        let shown = windows.into_iter().find(|shown| shown.root == root);
        shown.expect("the project is open").window
    }

    /// The root of the project in front.
    fn front(&self) -> Option<PathBuf> {
        let front = self
            .cx
            .update(|cx| active_project(cx).map(|app| app.window))?;
        let windows = self.cx.update(project_windows);
        let shown = windows.into_iter().find(|shown| shown.window == front)?;
        Some(shown.root)
    }

    /// The project of a root, put together.
    fn app(&self, root: &Path) -> Application {
        let windows = self.cx.update(project_windows);
        let shown = windows.into_iter().find(|shown| shown.root == root);
        let shown = shown.expect("the project is open");
        shown.application.expect("the project is put together")
    }

    fn update<R>(
        &self,
        window: AnyWindowHandle,
        update: impl FnOnce(&mut Window, &mut App) -> R,
    ) -> R {
        let mut cx = self.cx.clone();
        cx.update_window(window, |_, window, cx| update(window, cx))
            .expect("the window is open")
    }

    /// The keys of a command, in the window of the project in front, as the user presses them.
    fn press_command(&self, front: &Path, command: &str) {
        let keys = self.app(front).keymap.keymap();
        let keys = keys.shortcuts(command);
        let keys = keys
            .first()
            .unwrap_or_else(|| panic!("{command} has no shortcut"))
            .to_string();
        self.press(front, &keys);
    }

    fn press(&self, front: &Path, keys: &str) {
        assert_eq!(
            self.front().as_deref(),
            Some(front),
            "the keys go to {front:?}"
        );
        let window = self.window_of(front);
        for key in keys.split(' ') {
            self.update(window, |window, cx| window.press(key, cx));
        }
        self.settle();
    }

    fn type_text(&self, front: &Path, text: &str) {
        let window = self.window_of(front);
        self.update(window, |window, cx| window.input(text, cx));
        self.settle();
    }

    /// Go to File, the name typed, Enter: the file opens in the project in front.
    fn open_by_name(&self, front: &Path, path: &str) {
        self.press_command(front, GO_TO_FILE);
        self.type_text(front, path);
        // The rows come from the index of the files, in the background.
        let name = Path::new(path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let window = self.window_of(front);
        self.wait_until("the file in Go to File", |run| {
            run.update(window, |window, _| {
                let rows = window.find_all_by_role(gpui_kit::Role::ListBoxOption);
                rows.iter()
                    .any(|row| row.label().unwrap_or_default().contains(&name))
            })
        });
        self.press(front, "enter");
        self.wait_until("the tab is current", |run| {
            run.shown(front).current.as_deref() == Some(path)
        });
    }

    /// Go to Line with `line:column`, from 1, in the current tab of the project in front.
    fn go_to_line(&self, front: &Path, place: &str) {
        self.press_command(front, GO_TO_LINE);
        self.type_text(front, place);
        self.press(front, "enter");
    }

    fn shown(&self, root: &Path) -> Shown {
        let app = self.app(root);
        self.cx.read(|cx| {
            let places = app.tabs.read(cx).places(cx).tabs.into_iter();
            let document = app.tabs.read(cx).active_document();
            let main = app.main_window.read(cx);
            Shown {
                tabs: places.map(|tab| (tab.path, tab.caret)).collect(),
                current: document.map(|document| document.read(cx).name().to_owned()),
                layout: main.editor_area().read(cx).shape(cx),
                tool_windows: main.place_states(cx),
            }
        })
    }

    /// Waits until a project shows what is expected: its tabs are read in the background. Else says how it
    /// differs.
    fn wait_for_shown(&self, root: &Path, expected: &Shown, what: &str) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            self.settle();
            let shown = self.shown(root);
            if shown == *expected || Instant::now() >= deadline {
                assert_eq!(shown, *expected, "{what}");
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// What has the focus in the window of a project.
    fn focus(&self, root: &Path) -> Option<FocusHandle> {
        let window = self.window_of(root);
        self.update(window, |window, cx| window.focused(cx))
    }

    /// What the window of a project that waits says.
    fn waiting(&self, root: &Path) -> Option<String> {
        let window = self.window_of(root);
        self.update(window, |window, _| {
            let line = window.try_find(WAITING_ID)?;
            Some(line.label().unwrap_or_default().to_owned())
        })
    }

    fn says_ready(&self, root: &Path) -> bool {
        let ready = format!("TypeScript {}", lsp::PINNED);
        let app = self.app(root);
        let items = app.services.status_items.items("en").into_iter();
        items.map(|item| item.text).any(|text| text == ready)
    }

    /// Quits by the keys, then as GPUI quits: the servers end with the application. The run stays with the
    /// test until its end: the tasks it left in the executor of the tests must find their application.
    fn quit(&self, front: &Path) {
        self.press_command(front, QUIT);
        assert_eq!(self.quits.get(), 1, "the application quits");
        self.cx.quit();
        // The writer of the set of projects looks every 2 s of the clock (`session::INTERVAL`) and ends at its
        // next look once the application quit. It must look while the application is there: the tests drop
        // it at their end, the product never does, and a look after that would find nothing to look at.
        self.cx.executor().advance_clock(Duration::from_secs(3));
        self.cx.run_until_parked();
        let deadline = Instant::now() + Duration::from_secs(30);
        while !servers().is_empty() {
            assert!(Instant::now() < deadline, "the servers end: not in 30 s");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// The processes of the language servers this test started, each with the directory it runs in: the root
/// of its project. The children of the test that `ps` lists, `ps` itself aside.
fn servers() -> Vec<(u32, PathBuf)> {
    // By its path, not by its name: a name is looked for in every directory of `PATH`, and each directory
    // without the program is a start that fails — for a moment a child of the test with the name of the test,
    // which the list would count (docs/decisions/0123).
    let ps = std::process::Command::new("/bin/ps")
        .args(["-A", "-o", "pid=,ppid="])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let ps_id = ps.id();
    let listed = ps.wait_with_output().unwrap();
    let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
    let me = std::process::id();
    let children = listed.lines().filter_map(|line| {
        let mut numbers = line.split_whitespace().map(|number| number.parse::<u32>());
        let (Some(Ok(pid)), Some(Ok(parent))) = (numbers.next(), numbers.next()) else {
            return None;
        };
        (parent == me && pid != ps_id).then_some(pid)
    });
    let children: Vec<u32> = children.collect();
    children
        .into_iter()
        .filter_map(|pid| Some((pid, directory_of(pid)?)))
        .collect()
}

/// The working directory of a process, as `lsof` tells it.
fn directory_of(pid: u32) -> Option<PathBuf> {
    let output = std::process::Command::new("lsof")
        .args(["-a", "-p", &pid.to_string(), "-d", "cwd", "-Fn"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let line = text.lines().find_map(|line| line.strip_prefix('n'))?;
    Some(PathBuf::from(line))
}

/// The roots that have a server, in the order of their PIDs.
fn server_roots() -> Vec<PathBuf> {
    servers().into_iter().map(|(_, root)| root).collect()
}

/// UI-8, REL-3, NAV-3: the acceptance of stage 2a. Project A; Open Project… opens B as the second project, in
/// front; two files in A and one in B with their carets; Next and Previous Project by the keys; Go to
/// Declaration in A opens a file in A and changes nothing in B, each with its server; quit; a start without
/// a directory opens both in their order, the one in front in front, the other waiting without a server,
/// the files, the carets and the current tabs as they were; shown, the one that waits is put together as it
/// was left.
#[gpui_kit::test]
fn ui8_rel3_nav3_acceptance_two_projects_in_one_window_quit_and_start_again(
    cx: &mut TestAppContext,
) {
    let Some(user) = User::new() else {
        return;
    };
    let (a, b) = (user.a(), user.b());
    let run = user.launch(Some(a.clone()), cx);
    assert_eq!(run.projects(), [(a.clone(), true)]);

    // Open Project…: the system asks for a directory, B opens as the second project, in front.
    run.press_command(&a, OPEN_PROJECT);
    run.cx.simulate_path_prompt_response(|options| {
        assert!(
            options.directories && !options.files && !options.multiple,
            "one directory"
        );
        Some(vec![user.b.path().to_owned()])
    });
    run.wait_until("B opens", |run| run.projects().len() == 2);
    assert_eq!(run.projects(), [(a.clone(), true), (b.clone(), true)]);
    assert_eq!(run.front(), Some(b.clone()), "the new one in front");

    // Previous Project: A. Two files and their carets, one of them with a Cyrillic name.
    run.press_command(&b, PREVIOUS_PROJECT);
    assert_eq!(run.front(), Some(a.clone()));
    run.open_by_name(&a, MAIN);
    run.go_to_line(&a, "4:34");
    run.open_by_name(&a, SHAPES);
    run.go_to_line(&a, "2:10");
    // Next Project: B, one file.
    run.press_command(&a, NEXT_PROJECT);
    assert_eq!(run.front(), Some(b.clone()));
    run.open_by_name(&b, MAIN);
    run.go_to_line(&b, "5:9");
    run.wait_until("both servers say hello", |run| {
        run.says_ready(&a) && run.says_ready(&b)
    });
    let mut roots = server_roots();
    roots.sort();
    let mut both = vec![a.clone(), b.clone()];
    both.sort();
    assert_eq!(roots, both, "a server for each project, in its directory");
    let pids: Vec<u32> = servers().into_iter().map(|(pid, _)| pid).collect();

    // Back to A; Go to Declaration on the use of `объявлено` in main.ts opens its file in A.
    run.press_command(&b, PREVIOUS_PROJECT);
    assert_eq!(run.front(), Some(a.clone()));
    let in_b = run.shown(&b);
    let focus_in_b = run.focus(&b);
    assert_eq!(
        in_b.tabs,
        [(MAIN.to_owned(), Position::new(4, 8))],
        "B: its file and caret"
    );
    run.open_by_name(&a, MAIN);
    run.press_command(&a, GO_TO_DECLARATION);
    run.wait_until("the declaration opens in A", |run| {
        run.shown(&a).current.as_deref() == Some(DECLARED)
    });
    let in_a = run.shown(&a);
    assert_eq!(
        in_a.tabs,
        [
            (MAIN.to_owned(), Position::new(3, 33)),
            (SHAPES.to_owned(), Position::new(1, 9)),
            (DECLARED.to_owned(), Position::new(0, 13)),
        ],
        "A: the declaration opened in A, at its name"
    );
    assert_eq!(run.front(), Some(a.clone()));
    assert_eq!(run.shown(&b), in_b, "nothing opened or changed in B");
    assert!(run.focus(&b) == focus_in_b, "the focus of B stays");
    let now: Vec<u32> = servers().into_iter().map(|(pid, _)| pid).collect();
    assert_eq!(now, pids, "the same server processes");
    // Next Project: B in front again; quit there, start without a directory.
    run.press_command(&a, NEXT_PROJECT);
    assert_eq!(run.front(), Some(b.clone()));
    let left_a = run.shown(&a);
    let left_b = run.shown(&b);
    assert_eq!(left_b, in_b, "B as it was");
    run.quit(&b);
    let first = run;
    let run = user.launch(None, cx);
    assert_eq!(
        run.projects(),
        [(a.clone(), false), (b.clone(), true)],
        "in their order; the one in front put together, the other waits"
    );
    assert_eq!(run.front(), Some(b.clone()), "the one that was in front");
    assert_eq!(
        run.waiting(&a).as_deref(),
        Some("The project opens when this window is in front")
    );
    run.wait_for_shown(&b, &left_b, "B as it was left");
    run.wait_until("the server of B says hello", |run| run.says_ready(&b));
    assert_eq!(
        server_roots(),
        std::slice::from_ref(&b),
        "the project that waits has no server"
    );

    // Previous Project: A, put together as it was left, with its own server.
    run.press_command(&b, PREVIOUS_PROJECT);
    assert_eq!(run.front(), Some(a.clone()));
    assert_eq!(run.projects(), [(a.clone(), true), (b.clone(), true)]);
    run.wait_for_shown(&a, &left_a, "A as it was left");
    run.wait_until("the server of A says hello", |run| run.says_ready(&a));
    let mut roots = server_roots();
    roots.sort();
    assert_eq!(roots, both);
    run.quit(&a);
    drop(first);
}

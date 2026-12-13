//! The application as `run` leaves it (ED-4, ED-5, NAV-1, NAV-6, NAV-7, PL-6, UI-1, UI-6;
//! docs/decisions/0024, "Кто что держит"): started by `launch`, which keeps nothing of what it started,
//! with the real watcher of the disk, the built-in plugins and, for the language server, the real
//! `tsc --lsp` of a trusted project.
//!
//! A test holds the window and nothing else, and looks at the project of the window through `project_of`,
//! one look at a time: whatever has to work while the application runs must be kept by the application
//! itself. Several projects of one process (UI-8) are opened with `open_project`, the way the product does. The
//! other tests of the application keep the value that `start` returns and tell the watcher themselves what
//! changed, so a part that lived only as long as that value would work in them and not for the user.

use std::{
    cell::RefCell,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Focusable as _, Role, TestAppContext, Window,
    WindowVisibility,
    component::Theme as KitTheme,
    test::{ElementSnapshot, TestWindowExt as _},
};
use tempfile::TempDir;
use webcyclone_app::{
    Application, Launching, Opened, QUIT, Reports, Startup, TRUST_ID, TRUST_PROJECT, close_project,
    launch, launch_any, open_project, project_of, project_windows, running,
};
use webcyclone_builtin_lsp as lsp;
use webcyclone_core::{
    Paths, Registry, TrustLevel,
    api::{
        BoxFuture, Handlers, Host,
        commands::{Argument, Commands as _},
        documents::Indentation,
        errors::ApiError,
        listeners::ProjectListener,
        project::ProjectEvent,
        project_handler::ProjectHandler,
    },
    testing::plugin,
};
use webcyclone_ui::search::{GO_TO_FILE, SEARCH_EVERYWHERE_ID};

use crate::{acceptance, window::NoNetwork};

/// The paths of the files of `files-changed` that the plugin `listener` heard.
type Heard = Arc<Mutex<Vec<String>>>;

thread_local! {
    /// What the next start gives the plugin `listener`: `register_plugins` is a function pointer.
    static HEARD: RefCell<Heard> = RefCell::default();
}

/// The built-in plugins and `listener`, which writes down what the watcher of the project tells plugins.
fn register(registry: &Registry, host: &Host) -> Vec<ApiError> {
    struct Listener(Heard);

    impl ProjectHandler for Listener {
        fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
            if let ProjectEvent::FilesChanged(files) = event {
                let mut heard = self.0.lock().unwrap();
                heard.extend(files.into_iter().map(|file| file.path));
            }
            Box::pin(std::future::ready(Ok(())))
        }
    }

    let mut problems = webcyclone_app::register_builtin_plugins(registry, host);
    let listens = ProjectListener { file_changes: true };
    let mut listener = plugin("listener", vec![listens.into()]);
    let heard = HEARD.with(|heard| heard.borrow().clone());
    listener.handlers = Handlers {
        project_handler: Some(Arc::new(Listener(heard))),
        ..Handlers::default()
    };
    problems.extend(registry.register(listener, TrustLevel::BuiltIn).err());
    problems
}

pub struct Launched {
    cx: RefCell<TestAppContext>,
    window: AnyWindowHandle,
    root: PathBuf,
    config: PathBuf,
    heard: Heard,
    _project: TempDir,
    _config: TempDir,
}

impl Launched {
    /// A project with the files; with `typescript` a trusted one with TypeScript 7 in `node_modules`, `None`
    /// then without the network.
    fn start(files: &[(&str, &str)], typescript: bool, cx: &TestAppContext) -> Option<Self> {
        let package = match typescript {
            true => Some(acceptance::typescript()?),
            false => None,
        };
        let project = tempfile::tempdir().unwrap();
        let root = project.path().canonicalize().unwrap();
        for (path, text) in files {
            let file = root.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        let config = tempfile::tempdir().unwrap();
        if let Some(package) = package {
            acceptance::put_typescript(&root, config.path(), &package);
        }
        let heard = Heard::default();
        HEARD.with(|slot| *slot.borrow_mut() = heard.clone());
        let startup = Startup {
            paths: Ok(Paths::new(config.path())),
            fetch: Arc::new(NoNetwork),
            // The real one, as in `Startup::new`.
            watch_the_disk: true,
            open_file: Rc::new(|_, _, _| {}),
            register_plugins: register,
            ..Startup::new(root.clone())
        };
        let cx = cx.new_app();
        // The threads of the system wake the tasks: the watcher, the server, the files of the user.
        cx.executor().allow_parking();
        cx.update(|cx| launch(startup, Reports::default(), |_| {}, cx));
        // The project opens once the files of the last run are looked at, in the background (REL-3).
        cx.run_until_parked();
        // The first project of the process: the last one opened, the only one.
        let window = cx.read(|cx| running(cx).expect("the application runs").window);
        let launched = Self {
            cx: RefCell::new(cx),
            window,
            root,
            config: config.path().to_owned(),
            heard,
            _project: project,
            _config: config,
        };
        launched.settle();
        Some(launched)
    }

    /// One look at the project of the window: the caller drops the handles when it is done.
    fn app(&self) -> Application {
        let window = self.window.window_id();
        self.read(|cx| project_of(window, cx).expect("the project is open"))
    }

    /// Another project of the same user in the same application (UI-8), as the product opens it: with
    /// `typescript` both are trusted and have TypeScript 7, `None` then without the network.
    fn open_another(&self, files: &[(&str, &str)], typescript: bool) -> Option<Self> {
        let package = match typescript {
            true => Some(acceptance::typescript()?),
            false => None,
        };
        let project = tempfile::tempdir().unwrap();
        let root = project.path().canonicalize().unwrap();
        for (path, text) in files {
            let file = root.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        let trusts = package.is_some();
        if let Some(package) = package {
            acceptance::put_typescript(&root, &self.config, &package);
            let roots = format!("projects = [{:?}, {:?}]\n", self.root, root);
            std::fs::write(self.config.join("trusted-projects.toml"), roots).unwrap();
        }
        // The system may still tell a watcher that starts now of the files just written, more often on a
        // busy machine (seen with a load of 30): the tests are about what changes after the start.
        std::thread::sleep(Duration::from_millis(300));
        let heard = Heard::default();
        HEARD.with(|slot| *slot.borrow_mut() = heard.clone());
        let startup = Startup {
            paths: Ok(Paths::new(&self.config)),
            fetch: Arc::new(NoNetwork),
            watch_the_disk: true,
            open_file: Rc::new(|_, _, _| {}),
            register_plugins: register,
            ..Startup::new(root.clone())
        };
        let cx = self.cx.borrow().clone();
        let task = cx.update(|cx| open_project(startup, cx));
        let opened = Rc::new(RefCell::new(None));
        let put = opened.clone();
        cx.update(|cx| {
            cx.spawn(async move |_| *put.borrow_mut() = Some(task.await))
                .detach();
        });
        let deadline = Instant::now() + Duration::from_secs(30);
        while opened.borrow().is_none() {
            assert!(Instant::now() < deadline, "the project opens: not in 30 s");
            self.settle();
        }
        let opened = opened.borrow_mut().take().unwrap();
        let Ok(Opened::New(app)) = opened else {
            panic!("a new project opens");
        };
        let another = Self {
            cx: RefCell::new(cx),
            window: app.window,
            root,
            config: self.config.clone(),
            heard,
            _project: project,
            _config: tempfile::tempdir().unwrap(),
        };
        drop(app);
        another.settle();
        // The person trusts it in its window: a list of trusted projects written after the start of the process
        // trusts nothing in it (docs/decisions/0108); the file above is for the next run.
        if trusts {
            let runner = another.app().runner;
            runner.execute(TRUST_PROJECT.into(), Vec::new()).unwrap();
            another.settle();
            another.update(|window, cx| window.click(TRUST_ID, cx));
            another.settle();
        }
        Some(another)
    }

    /// A new run of the application for the same user, started without a directory as from Finder: it opens
    /// what the last run left open (REL-3). The one in front is the project of the result; the files of the
    /// projects belong to the runs before it, which have to be there as long as it is.
    fn restart(&self, cx: &TestAppContext) -> Self {
        let heard = Heard::default();
        HEARD.with(|slot| *slot.borrow_mut() = heard.clone());
        let nowhere = tempfile::tempdir().unwrap();
        let config = self.config.clone();
        let launching = Launching {
            project: None,
            from_the_system: Vec::new(),
            paths: Ok(Paths::new(&self.config)),
            opening: Rc::new(move |project| Startup {
                paths: Ok(Paths::new(&config)),
                fetch: Arc::new(NoNetwork),
                watch_the_disk: true,
                open_file: Rc::new(|_, _, _| {}),
                register_plugins: register,
                ..Startup::new(project)
            }),
        };
        let cx = cx.new_app();
        cx.executor().allow_parking();
        cx.update(|cx| launch_any(launching, Reports::default(), |_| {}, cx));
        cx.run_until_parked();
        let front = cx.read(|cx| running(cx).expect("the application runs"));
        let root = front.paths.root().to_owned();
        let restarted = Self {
            cx: RefCell::new(cx),
            window: front.window,
            root,
            config: self.config.clone(),
            heard,
            _project: nowhere,
            _config: tempfile::tempdir().unwrap(),
        };
        drop(front);
        restarted.settle();
        restarted
    }

    /// The window of an open project of this run, also of one that waits to be shown.
    fn window_of(&self, root: &std::path::Path) -> AnyWindowHandle {
        let windows = self.cx.borrow().update(project_windows);
        let shown = windows.into_iter().find(|shown| shown.root == root);
        shown.expect("the project is open").window
    }

    /// Closes the project of the window, as the command of step 2 will.
    fn close(&self) {
        self.update(close_project);
    }

    fn is_open(&self) -> bool {
        let window = self.window.window_id();
        self.read(|cx| project_of(window, cx).is_some())
    }

    fn read<R>(&self, read: impl FnOnce(&App) -> R) -> R {
        self.cx.borrow().read(read)
    }

    fn update<R>(&self, update: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let mut cx = self.cx.borrow_mut();
        cx.update_window(self.window, |_, window, cx| update(window, cx))
            .expect("the window is open")
    }

    /// Runs what can run, lets the clock of the test go on a little (the watcher waits 50 ms for more, the
    /// files of the user are looked at every 500 ms) and draws a frame.
    fn settle(&self) {
        let cx = self.cx.borrow().clone();
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(20));
        cx.run_until_parked();
        self.update(|window, cx| window.render_frame(cx));
        cx.run_until_parked();
    }

    /// Waits on the real clock; the clock of the test goes twice as fast.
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

    fn press(&self, keys: &str) {
        for key in keys.split(' ') {
            self.update(|window, cx| window.press(key, cx));
        }
        self.settle();
    }

    fn type_text(&self, text: &str) {
        self.update(|window, cx| window.input(text, cx));
        self.settle();
    }

    fn open_file(&self, path: &str) {
        let arguments = vec![Argument::new("path", path)];
        let runner = self.app().runner;
        runner
            .execute("editor.open-file".into(), arguments)
            .unwrap();
        self.wait_until("the document is open", |launched| {
            launched.text(path).is_some()
        });
    }

    /// The text of an open document.
    fn text(&self, path: &str) -> Option<String> {
        let tabs = self.app().tabs;
        self.read(|cx| {
            let document = tabs.read(cx).document(path)?.read(cx);
            Some(document.editor().read(cx).text().to_string())
        })
    }

    fn indentation(&self, path: &str) -> Option<Indentation> {
        let tabs = self.app().tabs;
        self.read(|cx| Some(tabs.read(cx).document(path)?.read(cx).indentation()))
    }

    fn status(&self) -> Vec<String> {
        let items = self.app().services.status_items.items("en").into_iter();
        items.map(|item| item.text).collect()
    }

    /// The rows of Go to File for a query; the palette is closed again.
    fn files_found(&self, query: &str) -> Vec<String> {
        let runner = self.app().runner;
        runner.execute(GO_TO_FILE.into(), Vec::new()).unwrap();
        self.settle();
        self.type_text(query);
        let rows = self.update(|window, _| {
            let palette = window.within(SEARCH_EVERYWHERE_ID);
            let mut rows = palette.find_all_by_role(Role::ListBoxOption);
            rows.retain(ElementSnapshot::visible);
            let rows = rows.iter();
            rows.map(|row| row.label().unwrap_or_default().to_owned())
                .collect::<Vec<_>>()
        });
        self.press("escape");
        rows
    }

    fn file(&self, path: &str) -> PathBuf {
        self.root.join(path)
    }

    fn paths(&self) -> Paths {
        Paths::new(&self.config)
    }
}

const FILE: &str = "src/main.ts";
const FILES: &[(&str, &str)] = &[(FILE, "export const a = 1;\n")];

/// ED-5: a file that another program changed is the text of its document, which had no changes of the
/// user.
#[gpui_kit::test]
fn ed5_the_application_as_run_leaves_it_takes_a_change_of_the_disk_into_a_document(
    cx: &mut TestAppContext,
) {
    let launched = Launched::start(FILES, false, cx).unwrap();
    launched.open_file(FILE);
    std::fs::write(launched.file(FILE), "export const b = 2;\n").unwrap();
    launched.wait_until("the document has the text of the disk", |launched| {
        launched.text(FILE).as_deref() == Some("export const b = 2;\n")
    });
}

/// NAV-6, NAV-7: the list of files of the plugin `search` (the source `search.files`) has a file that
/// another program made.
#[cfg_attr(not(feature = "builtin-search"), ignore = "needs the plugin search")]
#[gpui_kit::test]
fn nav6_nav7_the_application_as_run_leaves_it_finds_a_file_made_by_another_program(
    cx: &mut TestAppContext,
) {
    let launched = Launched::start(FILES, false, cx).unwrap();
    launched.wait_until("the list of files is built", |launched| {
        launched.files_found("main") == ["main.ts"]
    });
    std::fs::write(launched.file("src/zebra-new.ts"), "").unwrap();
    launched.wait_until("the new file is found", |launched| {
        launched.files_found("zebra") == ["zebra-new.ts"]
    });
}

/// ED-4: an `.editorconfig` that another program wrote indents the open document.
#[gpui_kit::test]
fn ed4_the_application_as_run_leaves_it_applies_a_changed_editorconfig(cx: &mut TestAppContext) {
    let launched = Launched::start(FILES, false, cx).unwrap();
    launched.open_file(FILE);
    let spaces = Indentation {
        size: 4,
        tabs: false,
    };
    assert_eq!(launched.indentation(FILE), Some(spaces));
    let config = "root = true\n[*.ts]\nindent_style = tab\ntab_width = 3\n";
    std::fs::write(launched.file(".editorconfig"), config).unwrap();
    let tabs = Indentation {
        size: 3,
        tabs: true,
    };
    launched.wait_until("the document is indented with tabs", |launched| {
        launched.indentation(FILE) == Some(tabs)
    });
}

/// PL-6: a plugin hears `files-changed` about a file that another program changed.
#[gpui_kit::test]
fn pl6_the_application_as_run_leaves_it_tells_plugins_what_changed_on_the_disk(
    cx: &mut TestAppContext,
) {
    let launched = Launched::start(FILES, false, cx).unwrap();
    std::fs::write(launched.file("src/other.ts"), "").unwrap();
    launched.wait_until("the plugin hears it", |launched| {
        let heard = launched.heard.lock().unwrap();
        heard.iter().any(|path| path == "src/other.ts")
    });
}

/// UI-1, UI-6: the keymap file and the settings file of the user are followed: a binding that is written
/// there works, a theme that is chosen there is the theme of the window.
#[cfg_attr(not(feature = "builtin-themes"), ignore = "needs the plugin themes")]
#[gpui_kit::test]
fn ui1_ui6_the_application_as_run_leaves_it_follows_the_files_of_the_user(cx: &mut TestAppContext) {
    let launched = Launched::start(FILES, false, cx).unwrap();
    let paths = launched.paths();
    // The first reading found no files.
    launched.wait_until("the files of the user are read", |launched| {
        launched.app().configuration_read.is_closed()
    });
    let binding = "[[bindings]]\nkeys = \"ctrl-alt-shift-9\"\ncommand = \"ui.find-action\"\n";
    std::fs::write(paths.keymap(), binding).unwrap();
    launched.wait_until("the binding of the file works", |launched| {
        let keymap = launched.app().keymap.keymap();
        let shortcuts = keymap.shortcuts("ui.find-action");
        shortcuts
            .iter()
            .any(|keys| keys.to_string() == "ctrl-alt-shift-9")
    });
    launched.press("ctrl-alt-shift-9");
    let palette = launched.update(|window, _| window.try_find(webcyclone_ui::FIND_ACTION_ID));
    assert!(palette.is_some(), "the binding opens Find Action");
    launched.press("escape");

    assert!(!launched.read(|cx| KitTheme::global(cx).is_dark()));
    std::fs::write(paths.settings(), "[ui]\ntheme = \"themes.dark\"\n").unwrap();
    launched.wait_until("the window is dark", |launched| {
        launched.read(|cx| KitTheme::global(cx).is_dark())
    });
}

/// NAV-1: the language server of the project starts for a document, answers, and starts again after
/// Restart.
#[gpui_kit::test]
fn nav1_the_application_as_run_leaves_it_starts_and_restarts_the_language_server(
    cx: &mut TestAppContext,
) {
    let files = [
        ("tsconfig.json", acceptance::CONFIG),
        (FILE, "export const число = 1;\nчисло.toFixed();\n"),
    ];
    let Some(launched) = Launched::start(&files, true, cx) else {
        return; // no network: `acceptance::typescript` said so
    };
    launched.wait_until("the trust is read", |launched| {
        launched.app().trust.is_trusted()
    });
    launched.open_file(FILE);
    let ready = format!("TypeScript {}", lsp::PINNED);
    let says_ready = |launched: &Launched| launched.status().contains(&ready);
    launched.wait_until("the server says hello", says_ready);
    let declaration = |launched: &Launched| {
        go_to_declaration(launched);
        caret_line(launched) == 1
    };
    launched.wait_until("the server answers", declaration);

    // A restart is quick: the status may say so between two looks. The process of the server is another.
    let before = server_processes();
    assert_eq!(before.len(), 1, "one server: {before:?}");
    let runner = launched.app().runner;
    runner.execute(lsp::RESTART.into(), Vec::new()).unwrap();
    launched.wait_until("the server is restarted", |launched| {
        let now = server_processes();
        now.len() == 1 && now != before && says_ready(launched)
    });
    launched.wait_until("the server answers again", declaration);
}

/// The processes that this test started, but `ps` that lists them: the server is the only one.
fn server_processes() -> Vec<u32> {
    // By its path, not by its name: a name is looked for in every directory of `PATH`, and each directory
    // without the program is a start that fails — for a moment a child of the test with the name of the test,
    // which the list would count (docs/decisions/0123).
    let ps = std::process::Command::new("/bin/ps")
        .args(["-A", "-o", "pid=,ppid=,comm="])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let listed = ps.wait_with_output().unwrap();
    let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
    let me = std::process::id();
    // By the program too: the server is the only child this test asks about.
    let children = listed.lines().filter_map(|line| {
        let mut words = line.split_whitespace();
        let (Some(Ok(pid)), Some(Ok(parent)), Some(program)) = (
            words.next().map(str::parse::<u32>),
            words.next().map(str::parse::<u32>),
            words.next(),
        ) else {
            return None;
        };
        let is_server = program.rsplit('/').next() == Some(lsp::EXECUTABLE);
        (parent == me && is_server).then_some(pid)
    });
    children.collect()
}

/// REL-3, NAV-4, NAV-1, AR-4 with the real `tsc --lsp`: the next run opens both projects again; in the tab of the
/// project in front Go to Declaration works, and the project behind has no server process — neither while it waits
/// to be put together nor once it is put together off the screen, as a tab behind (docs/decisions/0119) — until it
/// is shown (by the PIDs of the children of the test). Before step 5a it had one as soon as it was put together.
#[gpui_kit::test]
fn rel3_nav4_nav1_after_a_restart_a_reopened_tab_goes_to_the_declaration_and_a_project_behind_has_no_server(
    cx: &mut TestAppContext,
) {
    let files = [
        ("tsconfig.json", acceptance::CONFIG),
        (FILE, "export const число = 1;\nчисло.toFixed();\n"),
    ];
    let Some(first) = Launched::start(&files, true, cx) else {
        return; // no network: `acceptance::typescript` said so
    };
    let second = first.open_another(&files, true).unwrap();
    let ready = format!("TypeScript {}", lsp::PINNED);
    for launched in [&first, &second] {
        launched.wait_until("the trust is read", |launched| {
            launched.app().trust.is_trusted()
        });
        launched.open_file(FILE);
        launched.wait_until("the server says hello", |launched| {
            launched.status().contains(&ready)
        });
    }
    assert_eq!(server_processes().len(), 2, "a server for each project");
    second.update(|window, _| window.activate_window());
    second.settle();
    let runner = second.app().runner;
    runner.execute(QUIT.into(), Vec::new()).unwrap();
    second.settle();
    // The application quits as GPUI quits it: the servers end with it.
    first.cx.borrow().quit();
    no_servers_left();

    let restarted = first.restart(cx);
    assert_eq!(restarted.root, second.root, "the one in front in front");
    let waiting = restarted.window_of(&first.root);
    let built: Vec<bool> = restarted.cx.borrow().update(|cx| {
        let windows = project_windows(cx);
        windows
            .iter()
            .map(|shown| shown.application.is_some())
            .collect()
    });
    assert_eq!(built, [false, true]);
    restarted.wait_until("the server says hello", |launched| {
        launched.status().contains(&ready)
    });
    assert_eq!(
        restarted.text(FILE).as_deref(),
        Some(files[1].1),
        "the tab is open again"
    );
    let servers = server_processes();
    assert_eq!(
        servers.len(),
        1,
        "the project that waits has no server: {servers:?}"
    );
    let declaration = |restarted: &Launched| {
        go_to_declaration(restarted);
        caret_line(restarted) == 1
    };
    restarted.wait_until("Go to Declaration in the tab opened again", declaration);

    // Put together as a tab behind the one in front, as the control API does: still no server.
    restarted
        .cx
        .borrow()
        .simulate_window_visibility_change(waiting, WindowVisibility::Hidden);
    restarted.update(|_, cx| {
        assert!(webcyclone_app::build(waiting.window_id(), cx).is_some());
    });
    for _ in 0..50 {
        restarted.settle();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        server_processes().len(),
        1,
        "put together off the screen: no server"
    );
    restarted
        .cx
        .borrow()
        .simulate_window_visibility_change(waiting, WindowVisibility::Visible);
    restarted.update(|_, cx| {
        let _ = waiting.update(cx, |_, window, _| window.activate_window());
    });
    restarted.wait_until("the project shown has its server", |_| {
        server_processes().len() == 2
    });
    assert!(server_processes().contains(&servers[0]));
    restarted.cx.borrow().quit();
    no_servers_left();
}

/// Waits on the real clock until no server of the application that quit runs.
fn no_servers_left() {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !server_processes().is_empty() {
        assert!(Instant::now() < deadline, "the servers end: not in 30 s");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Puts the caret on the use of `число` on the second line and asks for its declaration.
fn go_to_declaration(launched: &Launched) {
    let tabs = launched.app().tabs;
    let place = "export const число = 1;\n".len() + 2;
    launched.update(|window, cx| {
        let document = tabs.read(cx).document(FILE).unwrap().clone();
        let editor = document.read(cx).editor().clone();
        editor.update(cx, |editor, cx| editor.set_selected_range(place..place, cx));
        window.focus(&editor.read(cx).focus_handle(cx), cx);
    });
    launched.settle();
    let keys = launched.app().keymap.keymap();
    let keys = keys.shortcuts(webcyclone_editor::GO_TO_DECLARATION)[0].to_string();
    launched.press(&keys);
}

/// The line of the caret of [`FILE`], from 1.
fn caret_line(launched: &Launched) -> usize {
    let tabs = launched.app().tabs;
    launched.read(|cx| {
        let document = tabs.read(cx).document(FILE).unwrap().read(cx);
        let editor = document.editor().read(cx);
        let text = editor.text().to_string();
        text[..editor.cursor()].matches('\n').count() + 1
    })
}

/// UI-8, ED-5, PL-6: with two projects of one process, a change of the disk in one reaches its documents and
/// its plugins only, through the real watcher of each.
///
/// What a plugin heard is told by the names of files, and the names of the files the test writes before a
/// project opens are the same in both. The system may tell a watcher of what was written a moment before it
/// started (docs/plans/stage-2a/report-step-1-flaky-tests.md), so a plugin is asked about files that only
/// its own project ever had, written while both watch.
#[gpui_kit::test]
fn ui8_a_change_of_the_disk_reaches_the_project_it_is_in_only(cx: &mut TestAppContext) {
    const ONLY_FIRST: &str = "src/only-in-the-first.ts";
    const ONLY_SECOND: &str = "src/only-in-the-second.ts";
    let first = Launched::start(FILES, false, cx).unwrap();
    let second = first.open_another(FILES, false).unwrap();
    first.open_file(FILE);
    second.open_file(FILE);
    std::fs::write(first.file(FILE), "export const b = 2;\n").unwrap();
    std::fs::write(first.file(ONLY_FIRST), "").unwrap();
    first.wait_until(
        "the document of the first project has the text of its disk",
        |first| first.text(FILE).as_deref() == Some("export const b = 2;\n"),
    );
    let has_heard = |launched: &Launched, path: &str| {
        launched
            .heard
            .lock()
            .unwrap()
            .iter()
            .any(|heard| heard == path)
    };
    first.wait_until("its plugin hears of its file", |first| {
        has_heard(first, ONLY_FIRST)
    });
    std::fs::write(second.file(ONLY_SECOND), "").unwrap();
    second.wait_until(
        "the plugin of the second project hears of its file",
        |second| has_heard(second, ONLY_SECOND),
    );
    // Time for what did not come to come.
    for _ in 0..20 {
        first.settle();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(second.text(FILE).as_deref(), Some("export const a = 1;\n"));
    let heard_by_second = second.heard.lock().unwrap().clone();
    assert!(!has_heard(&second, ONLY_FIRST), "{heard_by_second:?}");
    let heard_by_first = first.heard.lock().unwrap().clone();
    assert!(!has_heard(&first, ONLY_SECOND), "{heard_by_first:?}");
}

/// UI-8, NAV-1, NAV-4: two trusted projects of one process each get a real `tsc --lsp` of their own — the second one
/// only once it is on the screen: while it is a tab behind the first, its server waits (docs/decisions/0119); a
/// rename in one changes the files of that one only; closing it ends its server, by its process, and the server of the
/// other one answers. Before step 5a both servers started at once, whatever was shown.
#[gpui_kit::test]
fn ui8_nav4_nav1_two_projects_get_a_server_each_once_shown_and_a_rename_stays_in_its_project(
    cx: &mut TestAppContext,
) {
    const OTHER: &str = "src/other.ts";
    const OTHER_TEXT: &str = "import { число } from \"./main\";\nexport const ещё = число;\n";
    let files = [
        ("tsconfig.json", acceptance::CONFIG),
        (FILE, "export const число = 1;\nчисло.toFixed();\n"),
        (OTHER, OTHER_TEXT),
    ];
    let Some(first) = Launched::start(&files, true, cx) else {
        return; // no network: `acceptance::typescript` said so
    };
    let second = first.open_another(&files, true).unwrap();
    // The second one is a tab behind the first: not drawn, not active.
    first.update(|window, _| window.activate_window());
    let hidden = WindowVisibility::Hidden;
    first
        .cx
        .borrow()
        .simulate_window_visibility_change(second.window, hidden);
    let ready = format!("TypeScript {}", lsp::PINNED);
    for launched in [&first, &second] {
        launched.wait_until("the trust is read", |launched| {
            launched.app().trust.is_trusted()
        });
        launched.open_file(FILE);
    }
    first.wait_until("the server says hello", |launched| {
        launched.status().contains(&ready)
    });
    for _ in 0..20 {
        second.settle();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(server_processes().len(), 1, "the one behind waits");
    let waiting = "TypeScript: waiting to start".to_owned();
    assert!(second.status().contains(&waiting), "{:?}", second.status());
    // The person brings it to the front.
    let shown = WindowVisibility::Visible;
    first
        .cx
        .borrow()
        .simulate_window_visibility_change(second.window, shown);
    second.update(|window, _| window.activate_window());
    second.wait_until("the server says hello", |launched| {
        launched.status().contains(&ready)
    });
    let servers = server_processes();
    assert_eq!(servers.len(), 2, "a server for each project: {servers:?}");

    // Rename in the first project: its file that is not open is written, the second project's is not.
    let tabs = first.app().tabs;
    first.update(|window, cx| {
        let document = tabs.read(cx).document(FILE).unwrap().clone();
        let editor = document.read(cx).editor().clone();
        let place = "export const ".len() + 2;
        editor.update(cx, |editor, cx| editor.set_selected_range(place..place, cx));
        window.focus(&editor.read(cx).focus_handle(cx), cx);
    });
    first.settle();
    drop(tabs);
    let keys = first.app().keymap.keymap();
    let keys = keys.shortcuts(webcyclone_editor::RENAME)[0].to_string();
    first.press(&keys);
    let field = |launched: &Launched| {
        launched.update(|window, _| window.try_find(webcyclone_editor::RENAME_ID).is_some())
    };
    first.wait_until("the field of a new name", field);
    first.press("cmd-a");
    first.type_text("цифра");
    first.press("enter");
    first.wait_until("the other file of the first project is renamed", |first| {
        std::fs::read_to_string(first.file(OTHER))
            .unwrap()
            .contains("цифра")
    });
    assert!(first.text(FILE).unwrap().contains("export const цифра"));
    for _ in 0..20 {
        second.settle();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        std::fs::read_to_string(second.file(OTHER)).unwrap(),
        OTHER_TEXT
    );
    assert_eq!(
        second.text(FILE).as_deref(),
        Some("export const число = 1;\nчисло.toFixed();\n")
    );

    // Saved, the first project is closed: its server ends, the second one's goes on and answers.
    first.press("cmd-s");
    first.wait_until("saved", |first| {
        std::fs::read_to_string(first.file(FILE))
            .unwrap()
            .contains("цифра")
    });
    first.close();
    second.wait_until("the first project is closed", |_| !first.is_open());
    second.wait_until("its server ends", |_| server_processes().len() == 1);
    let left = server_processes();
    assert!(
        servers.contains(&left[0]),
        "the server of the second project: {left:?} of {servers:?}"
    );
    let declaration = |second: &Launched| {
        go_to_declaration(second);
        caret_line(second) == 1
    };
    second.wait_until("the server of the second project answers", declaration);
}

//! The application as `run` leaves it (ED-4, ED-5, NAV-1, NAV-6, NAV-7, PL-6, UI-1, UI-6;
//! docs/decisions/0024, "Кто что держит"): started by `launch`, which keeps nothing of what it started,
//! with the real watcher of the disk, the built-in plugins and, for the language server, the real
//! `tsc --lsp` of a trusted project.
//!
//! A test holds the window and nothing else, and looks at the application through `running`, one look at
//! a time: whatever has to work while the application runs must be kept by the application itself. The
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
    component::Theme as KitTheme,
    test::{ElementSnapshot, TestWindowExt as _},
};
use tempfile::TempDir;
use webcyclone_app::{Application, Reports, Startup, launch, running};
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

    /// One look at the application: the caller drops the handles when it is done.
    fn app(&self) -> Application {
        self.read(|cx| running(cx).expect("the application runs"))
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
    let ps = std::process::Command::new("ps")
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
    children.collect()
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

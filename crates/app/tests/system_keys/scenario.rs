//! The application as `webcyclone` starts it, three projects: `alpha` and `beta` are tabs of one window,
//! `gamma` was moved out to a window of its own. In `alpha` four files are open and the editor has the focus.
//! Each keystroke is an event of AppKit for the key window; then the test looks at what ran.

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    process::exit,
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use gpui_kit::{App, AppContext as _, AsyncApp, WindowId, component::WindowExt as _};
use webcyclone_app::{
    Application, Hide, HideOthers, Launching, Minimize, Reports, ShowAll, Startup, Zoom,
    active_project, gpui_application, launch_any, open_directory, project_windows, projects,
    welcome_window,
};
use webcyclone_core::{
    Paths, Source,
    api::{
        commands::{Argument, Commands as _},
        documents::Documents as _,
    },
};

use crate::{
    TEST, appkit,
    keys::{self, Stroke},
};

/// Quitting was asked for: the application does not quit, the test looks at it.
static QUIT: AtomicBool = AtomicBool::new(false);

/// The digits are the same in the layouts of the user: the field of a palette filters by them.
const FILES: [&str; 4] = ["d4.ts", "a1.ts", "b2.ts", "c3.ts"];

struct Directories {
    alpha: PathBuf,
    beta: PathBuf,
    gamma: PathBuf,
}

pub fn run() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(600));
        eprintln!("test {TEST} failed: it took more than 10 minutes");
        exit(1);
    });
    let directory = tempfile::tempdir().expect("a temporary directory");
    let root = directory.path().canonicalize().expect("the directory");
    let made = |name: &str, files: &[(&str, &str)]| {
        let project = root.join(name);
        std::fs::create_dir_all(&project).expect("the project");
        for (file, text) in files {
            std::fs::write(project.join(file), text).expect("the file");
        }
        project
    };
    let lines = "const first = 1;\nconst second = 2;\nconst third = 3;\n";
    let alpha = made(
        "alpha",
        &[
            ("a1.ts", lines),
            ("b2.ts", lines),
            ("c3.ts", lines),
            ("d4.ts", ""),
        ],
    );
    let beta = made("beta", &[("x.ts", lines)]);
    let gamma = made("gamma", &[("y.ts", lines)]);
    let config = root.join("config");
    std::fs::create_dir_all(&config).expect("the configuration");
    // A change stays a change, so that quitting asks.
    let paths = Paths::new(&config);
    std::fs::write(paths.settings(), "[editor]\nautosave = false\n").expect("the settings");
    let paths = Ok(paths);
    let launching = Launching {
        project: Some(alpha.clone()),
        from_the_system: Vec::new(),
        paths: paths.clone(),
        opening: Rc::new(move |project| Startup {
            paths: paths.clone(),
            ..Startup::new(project)
        }),
    };
    let directories = Directories { alpha, beta, gamma };
    gpui_application().run(move |cx| {
        launch_any(
            launching,
            Reports::default(),
            |_| QUIT.store(true, Ordering::SeqCst),
            cx,
        );
        cx.spawn(async move |cx| {
            let clipboard = cx.update(|cx| cx.read_from_clipboard());
            let failures = scenario(&directories, cx).await;
            // Copying and cutting wrote to the clipboard of the user.
            if let Some(clipboard) = clipboard {
                cx.update(|cx| cx.write_to_clipboard(clipboard));
            }
            drop(directory);
            if failures.is_empty() {
                println!("test {TEST}: ok");
                exit(0);
            }
            for failure in &failures {
                eprintln!("FAILED {failure}");
            }
            eprintln!("test {TEST} failed: {} keystrokes", failures.len());
            exit(1);
        })
        .detach();
    });
}

async fn wait(cx: &AsyncApp, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

async fn until(
    cx: &mut AsyncApp,
    seconds: u64,
    what: &str,
    mut done: impl FnMut(&mut App) -> bool,
) -> bool {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        if cx.update(&mut done) {
            return true;
        }
        if Instant::now() > deadline {
            println!("TIMEOUT {what}");
            return false;
        }
        wait(cx, 50).await;
    }
}

fn project_at(root: &Path, cx: &mut App) -> Option<Application> {
    projects(cx)
        .into_iter()
        .find(|app| app.paths.root() == root)
}

async fn open_file(project: &Application, path: &str, cx: &mut AsyncApp) {
    let arguments = vec![Argument::new("path", path)];
    if let Err(error) = project.runner.execute("editor.open-file".into(), arguments) {
        println!("REFUSED open {path}: {error}");
    }
    let documents = project.documents.clone();
    until(cx, 10, path, |_| {
        documents.active().is_some_and(|active| active.path == path)
    })
    .await;
}

async fn bring(window: gpui_kit::AnyWindowHandle, cx: &mut AsyncApp) {
    let _ = cx.update_window(window, |_, window, _| window.activate_window());
    appkit::activate();
    until(cx, 10, "the window in front", |cx| {
        cx.active_window() == Some(window)
    })
    .await;
    wait(cx, 200).await;
}

/// What the application and the system show.
#[derive(Clone, Debug, PartialEq)]
struct State {
    front: Option<WindowId>,
    /// The tabs of the window of `alpha`.
    group: Vec<WindowId>,
    projects: Vec<WindowId>,
    file: Option<String>,
    files: Vec<String>,
    dialogs: Vec<WindowId>,
    shown: appkit::Shown,
}

fn state(alpha: &Application, cx: &mut App) -> State {
    let front = cx.active_window().map(|window| window.window_id());
    let group = alpha
        .window
        .update(cx, |_, window, _| {
            window.tabbed_windows().unwrap_or_default()
        })
        .unwrap_or_default();
    let shown_windows: Vec<_> = project_windows(cx)
        .into_iter()
        .map(|shown| shown.window)
        .collect();
    let dialogs = shown_windows
        .iter()
        .filter(|window| {
            window
                .update(cx, |_, window, cx| window.has_active_dialog(cx))
                .unwrap_or(false)
        })
        .map(|window| window.window_id())
        .collect();
    State {
        front,
        group: group.into_iter().map(|tab| tab.id).collect(),
        projects: shown_windows
            .iter()
            .map(|window| window.window_id())
            .collect(),
        file: alpha.documents.active().map(|active| active.path),
        files: alpha
            .documents
            .open_documents()
            .into_iter()
            .map(|document| document.path)
            .collect(),
        dialogs,
        shown: appkit::shown(),
    }
}

/// What ran for a keystroke: the commands of the registry, the items of the menu, the actions of the menu
/// that the test catches (they would hide the application or minimize its window).
#[derive(Default)]
struct Log {
    ran: Rc<RefCell<Vec<String>>>,
    chosen: Rc<RefCell<Vec<String>>>,
    actions: Rc<RefCell<Vec<&'static str>>>,
}

#[derive(Debug)]
struct Seen {
    ran: Vec<String>,
    chosen: Vec<String>,
    actions: Vec<&'static str>,
}

impl Log {
    fn clear(&self) {
        self.ran.borrow_mut().clear();
        self.chosen.borrow_mut().clear();
        self.actions.borrow_mut().clear();
    }

    fn take(&self) -> Seen {
        Seen {
            ran: std::mem::take(&mut self.ran.borrow_mut()),
            chosen: std::mem::take(&mut self.chosen.borrow_mut()),
            actions: std::mem::take(&mut self.actions.borrow_mut()),
        }
    }
}

fn listen(cx: &mut App) -> Log {
    let log = Log {
        chosen: appkit::chosen_items(),
        ..Log::default()
    };
    let ran = log.ran.clone();
    webcyclone_ui::commands::on_run(move |id, _| ran.borrow_mut().push(id.to_owned()), cx);
    // Later than the handlers of the menu, so before them: the action stops here, also when no window
    // handles it (then GPUI does not stop it by itself). Hide Others would hide the other applications of the
    // user.
    let caught = |name: &'static str| {
        let actions = log.actions.clone();
        move |cx: &mut App| {
            actions.borrow_mut().push(name);
            cx.stop_propagation();
        }
    };
    let hide = caught("Hide");
    cx.on_action(move |_: &Hide, cx| hide(cx));
    let others = caught("HideOthers");
    cx.on_action(move |_: &HideOthers, cx| others(cx));
    let all = caught("ShowAll");
    cx.on_action(move |_: &ShowAll, cx| all(cx));
    let minimize = caught("Minimize");
    cx.on_action(move |_: &Minimize, cx| minimize(cx));
    let zoom = caught("Zoom");
    cx.on_action(move |_: &Zoom, cx| zoom(cx));
    log
}

async fn press(stroke: &Stroke, log: &Log, cx: &mut AsyncApp) -> Seen {
    log.clear();
    appkit::press(stroke);
    wait(cx, 400).await;
    log.take()
}

/// Presses the keystroke with the window of alpha as the key window. Another program on the machine may take
/// the key window meanwhile (windows of other programs open and close): then what the key did is put back and
/// it is pressed again, three times at most. `in_tool_window`: the focus is put in a tool window first;
/// `may_leave`: the key may leave no window of the application in front (the panel of the system).
async fn attempt(
    label: &str,
    stroke: &Stroke,
    alpha: &Application,
    (in_tool_window, may_leave): (bool, bool),
    log: &Log,
    cx: &mut AsyncApp,
) -> (State, Seen, State) {
    let here = alpha.window.window_id();
    let mut round = 0;
    loop {
        round += 1;
        if cx.update(|cx| cx.active_window()) != Some(alpha.window) {
            bring(alpha.window, cx).await;
        }
        if in_tool_window {
            let _ = alpha
                .runner
                .execute("navigation.toggle-structure".into(), Vec::new());
            wait(cx, 300).await;
        }
        let before = cx.update(|cx| state(alpha, cx));
        let seen = press(stroke, log, cx).await;
        let after = cx.update(|cx| state(alpha, cx));
        let taken = before.front != Some(here) || (!may_leave && after.front.is_none());
        if !taken || round == 3 {
            return (before, seen, after);
        }
        println!(
            "AGAIN {label}: the key window was taken, {:?} -> {:?}",
            before.front, after.front
        );
        put_back(alpha, log, cx).await;
    }
}

fn stroke(text: &str) -> Stroke {
    keys::stroke(text).unwrap_or_else(|| panic!("the table has the key {text}"))
}

/// The keystrokes of the default keymap with Command or Control, each with what it runs where the editor
/// has the focus, or else in a tool window: `(keys, command, in a tool window)`.
fn shortcuts(alpha: &Application) -> Vec<(String, String, bool)> {
    let keymap = alpha.keymap.keymap();
    let mut found: Vec<(String, String, bool)> = Vec::new();
    for binding in keymap.bindings() {
        let text = binding.keys.to_string();
        if binding.source != Source::Default || text.contains(' ') {
            continue;
        }
        let Some(stroke) = keys::stroke(&text) else {
            println!("NO KEY IN THE TABLE {text}");
            continue;
        };
        if !keys::is_shortcut(&stroke) {
            continue;
        }
        let context = binding.context.as_ref().map(ToString::to_string);
        let in_tool_window = context.as_deref() == Some("tool-window");
        let here = context.is_none() || context.as_deref() == Some("editor") || in_tool_window;
        if !here {
            println!("NOT TRIED {text} {} {context:?}", binding.command);
            continue;
        }
        // The later binding is the stronger one.
        found.retain(|(keys, _, _)| *keys != text);
        found.push((text, binding.command.clone(), in_tool_window));
    }
    found
}

struct Check<'a> {
    keys: &'a str,
    expected: Vec<String>,
    actions: Vec<&'static str>,
    before: State,
    after: State,
    seen: Seen,
    failures: &'a mut Vec<String>,
}

impl Check<'_> {
    fn new<'a>(
        keys: &'a str,
        expected: Option<&str>,
        before: State,
        after: State,
        seen: Seen,
        failures: &'a mut Vec<String>,
    ) -> Check<'a> {
        Check {
            keys,
            expected: expected.into_iter().map(str::to_owned).collect(),
            actions: Vec::new(),
            before,
            after,
            seen,
            failures,
        }
    }

    fn fail(&mut self, why: impl Into<String>) {
        self.failures.push(format!("{}: {}", self.keys, why.into()));
    }

    /// The command ran once, nothing else ran, the menu chose nothing, the windows of the projects are as
    /// they were.
    fn common(&mut self, same_front: bool) {
        let Check {
            seen,
            before,
            after,
            ..
        } = self;
        let line = format!(
            "KEY {:<18} ran={:?} menu={:?} actions={:?} front {} ({:?} -> {:?}) file {:?} -> {:?} files {} -> {} dialogs {:?} shown {:?}",
            self.keys,
            seen.ran,
            seen.chosen,
            seen.actions,
            if before.front == after.front {
                "same"
            } else {
                "CHANGED"
            },
            before.front,
            after.front,
            before.file,
            after.file,
            before.files.len(),
            after.files.len(),
            after.dialogs,
            after.shown,
        );
        println!("{line}");
        if self.seen.ran != self.expected {
            let why = format!("ran {:?}, expected {:?}", self.seen.ran, self.expected);
            self.fail(why);
        }
        if !self.seen.chosen.is_empty() {
            let why = format!("the menu chose {:?}", self.seen.chosen);
            self.fail(why);
        }
        if self.seen.actions != self.actions {
            let why = format!(
                "actions {:?}, expected {:?}",
                self.seen.actions, self.actions
            );
            self.fail(why);
        }
        if same_front && self.after.front != self.before.front {
            let why = format!(
                "another window or tab is in front: {:?} -> {:?}",
                self.before.front, self.after.front
            );
            self.fail(why);
        }
        if self.after.group != self.before.group || self.after.projects != self.before.projects {
            self.fail("the windows or tabs of the projects changed");
        }
        if self.after.shown.hidden || self.after.shown.minimized > 0 {
            self.fail(format!("the system did something: {:?}", self.after.shown));
        }
    }
}

async fn put_back(alpha: &Application, log: &Log, cx: &mut AsyncApp) {
    appkit::press(&stroke("escape"));
    wait(cx, 150).await;
    appkit::put_back();
    cx.update(|cx| {
        let shown: Vec<WindowId> = project_windows(cx)
            .into_iter()
            .map(|shown| shown.window.window_id())
            .collect();
        let welcome = welcome_window(cx);
        for window in cx.windows() {
            if shown.contains(&window.window_id()) {
                let _ = window.update(cx, |_, window, cx| {
                    if window.has_active_dialog(cx) {
                        window.close_dialog(cx);
                    }
                });
            } else if Some(window) != welcome {
                let _ = window.update(cx, |_, window, _| window.remove_window());
            }
        }
    });
    // A window that closed gives the key back a moment later.
    wait(cx, 150).await;
    if cx.update(|cx| cx.active_window()) != Some(alpha.window) {
        bring(alpha.window, cx).await;
    }
    let open: Vec<String> = alpha
        .documents
        .open_documents()
        .into_iter()
        .map(|document| document.path)
        .collect();
    for file in FILES {
        if !open.iter().any(|path| path == file) {
            open_file(alpha, file, cx).await;
        }
    }
    wait(cx, 100).await;
    log.clear();
}

async fn scenario(directories: &Directories, cx: &mut AsyncApp) -> Vec<String> {
    let mut failures = Vec::new();
    let alpha_root = directories.alpha.clone();
    until(cx, 60, "alpha", |cx| project_at(&alpha_root, cx).is_some()).await;
    let alpha = cx
        .update(|cx| project_at(&alpha_root, cx))
        .expect("alpha is open");
    for file in FILES {
        open_file(&alpha, file, cx).await;
    }
    for (directory, tabs) in [(&directories.beta, 2), (&directories.gamma, 3)] {
        let directory = directory.clone();
        cx.update(|cx| open_directory(directory.clone(), cx));
        until(cx, 30, "a tab of the project", |cx| {
            project_at(&directory, cx).is_some()
                && alpha
                    .window
                    .update(cx, |_, window, _| {
                        window.tabbed_windows().map_or(0, |tabs| tabs.len())
                    })
                    .unwrap_or(0)
                    == tabs
        })
        .await;
        wait(cx, 300).await;
    }
    let beta = cx
        .update(|cx| project_at(&directories.beta, cx))
        .expect("beta");
    let gamma = cx
        .update(|cx| project_at(&directories.gamma, cx))
        .expect("gamma");
    let _ = cx.update_window(gamma.window, |_, window, _| window.move_tab_to_new_window());
    until(cx, 10, "gamma in a window of its own", |cx| {
        alpha
            .window
            .update(cx, |_, window, _| {
                window.tabbed_windows().map_or(0, |tabs| tabs.len())
            })
            .unwrap_or(0)
            == 2
    })
    .await;
    bring(alpha.window, cx).await;
    open_file(&alpha, "c3.ts", cx).await;
    let log = cx.update(listen);
    appkit::open_window_menu();
    wait(cx, 300).await;
    let items = appkit::menu_items();
    for item in &items {
        println!("MENU {item}");
    }
    if !items
        .iter()
        .any(|item| item.starts_with("Window/Show Next Tab ⌃⇥"))
    {
        failures.push("the menu has no item of the system for the next tab".to_owned());
    }

    // Every shortcut of the default keymap.
    for (keys, command, in_tool_window) in shortcuts(&alpha) {
        if command == "app.quit" {
            continue;
        }
        let how = (in_tool_window, keys == "alt-cmd-shift-o");
        let (before, seen, after) = attempt(&keys, &stroke(&keys), &alpha, how, &log, cx).await;
        let mut check = Check::new(&keys, Some(&command), before, after, seen, &mut failures);
        let to_front = match keys.as_str() {
            "alt-cmd-`" => Some(beta.window.window_id()),
            "alt-cmd-~" => Some(gamma.window.window_id()),
            _ => None,
        };
        // The panel of the system to choose a folder is in front then.
        check.common(to_front.is_none() && keys != "alt-cmd-shift-o");
        if let Some(window) = to_front
            && check.after.front != Some(window)
        {
            check.fail("the project in front is not the next one in the order of the tabs");
        }
        let (file, files) = (&check.after.file, check.after.files.len());
        let wrong = match keys.as_str() {
            "ctrl-tab" | "ctrl-shift-tab" | "cmd-}" | "cmd-{" | "ctrl-right" | "ctrl-left" => {
                (*file == check.before.file).then_some("the tab of the file did not change")
            }
            "cmd-w" => (files + 1 != check.before.files.len())
                .then_some("the tab of the file did not close"),
            "alt-cmd-shift-o" => {
                (!check.after.shown.panel).then_some("the system does not ask for a folder")
            }
            _ => None,
        };
        if let Some(wrong) = wrong {
            check.fail(wrong);
        }
        put_back(&alpha, &log, cx).await;
    }

    // Ctrl+Shift+Tab, whatever the keymap says: Show Previous Tab of the system has it too.
    let keys = "ctrl-shift-tab";
    let (before, seen, after) =
        attempt(keys, &stroke(keys), &alpha, (false, false), &log, cx).await;
    let expected = Some("navigation.switcher");
    let mut check = Check::new(
        "ctrl-shift-tab again",
        expected,
        before,
        after,
        seen,
        &mut failures,
    );
    check.common(true);
    if check.after.file == check.before.file {
        check.fail("the tab of the file did not change");
    }
    put_back(&alpha, &log, cx).await;

    // Keys that are not in the keymap: of the menu, and the window of the system.
    for (keys, expected, action) in [
        ("cmd-m", None, Some("Minimize")),
        ("cmd-h", None, Some("Hide")),
        ("alt-cmd-h", None, Some("HideOthers")),
        ("cmd-`", None, None),
    ] {
        let (before, seen, after) =
            attempt(keys, &stroke(keys), &alpha, (false, false), &log, cx).await;
        let mut check = Check::new(keys, expected, before, after, seen, &mut failures);
        check.actions = action.into_iter().collect();
        check.common(keys != "cmd-`");
        put_back(&alpha, &log, cx).await;
    }

    // Typing, also with Option, in the editor and in the field of a palette.
    open_file(&alpha, "d4.ts", cx).await;
    let text_of = |cx: &mut AsyncApp| {
        let documents = alpha.documents.clone();
        cx.update(|_| {
            documents
                .text("d4.ts".into())
                .map(|text| text.text)
                .unwrap_or_default()
        })
    };
    let before = text_of(cx);
    log.clear();
    // What the keys give in the input source of the machine, as the system says.
    let mut given = String::new();
    for keys in ["w", "c", "alt-a", "alt-o", "shift-q", "7"] {
        given.push_str(&appkit::press(&stroke(keys)));
        wait(cx, 120).await;
    }
    wait(cx, 300).await;
    let seen = log.take();
    let typed = text_of(cx);
    println!(
        "TYPED {before:?} -> {typed:?}, the keys give {given:?}, ran={:?} menu={:?}",
        seen.ran, seen.chosen
    );
    let typed_all = given.chars().count() == 6 && typed == format!("{before}{given}");
    if !typed_all || !seen.ran.is_empty() || !seen.chosen.is_empty() {
        failures.push(format!(
            "typing in the editor: {typed:?}, {given:?}, {seen:?}"
        ));
    }
    // Recent Files filters its files by what is typed in its field.
    let seen = press(&stroke("cmd-e"), &log, cx).await;
    if seen.ran != ["navigation.recent-files"] {
        failures.push(format!("the palette: {seen:?}"));
    }
    let main_window = alpha.main_window.clone();
    let rows = |cx: &mut AsyncApp| {
        cx.update(|cx| {
            let palette = webcyclone_ui::navigation::inspect::palette(&main_window, cx);
            palette.map(|palette| {
                palette
                    .rows
                    .into_iter()
                    .map(|row| row.label)
                    .collect::<Vec<_>>()
            })
        })
    };
    let all = rows(cx);
    appkit::press(&stroke("3"));
    wait(cx, 400).await;
    let with_3 = rows(cx);
    let option = appkit::press(&stroke("alt-a"));
    wait(cx, 400).await;
    let with_option = rows(cx);
    let seen = log.take();
    let still = text_of(cx);
    println!(
        "PALETTE rows {all:?} -> 3 {with_3:?} -> {option:?} {with_option:?} editor {still:?} ran={:?} menu={:?}",
        seen.ran, seen.chosen
    );
    let filtered = with_3.as_deref() == Some(&["c3.ts".to_owned()][..]);
    // No file has the character of Option after the 3.
    let none = with_option.as_ref().is_some_and(Vec::is_empty);
    if still != typed || !seen.ran.is_empty() || !seen.chosen.is_empty() || !filtered || !none {
        failures.push(format!(
            "typing in the palette: {with_3:?}, {with_option:?}, editor {still:?}, {seen:?}"
        ));
    }
    put_back(&alpha, &log, cx).await;

    // Quitting with changes in two projects: one question, in the tab in front.
    bring(beta.window, cx).await;
    open_file(&beta, "x.ts", cx).await;
    appkit::press(&stroke("z"));
    wait(cx, 300).await;
    bring(alpha.window, cx).await;
    let before = cx.update(|cx| state(&alpha, cx));
    let seen = press(&stroke("cmd-q"), &log, cx).await;
    wait(cx, 400).await;
    let after = cx.update(|cx| state(&alpha, cx));
    let quit = QUIT.load(Ordering::SeqCst);
    let mut check = Check::new(
        "cmd-q",
        Some("app.quit"),
        before,
        after,
        seen,
        &mut failures,
    );
    check.common(true);
    if check.after.dialogs != [alpha.window.window_id()] {
        let why = format!("the questions are in {:?}", check.after.dialogs);
        check.fail(why);
    }
    if quit {
        check.fail("it quit without asking");
    }
    appkit::press(&stroke("escape"));
    wait(cx, 400).await;
    let after = cx.update(|cx| state(&alpha, cx));
    println!(
        "AFTER ESCAPE dialogs {:?} projects {}",
        after.dialogs,
        after.projects.len()
    );
    if !after.dialogs.is_empty() || QUIT.load(Ordering::SeqCst) {
        failures.push("cmd-q: Escape does not leave the question".to_owned());
    }

    // The close button of the tab of beta, which is not the one shown, with a change in beta: the question is
    // in beta, and its tab is the one shown (the review of stage 2a, 6).
    let beta_title = cx
        .update_window(beta.window, |_, window, _| window.window_title())
        .unwrap_or_default();
    appkit::perform_close(&beta_title);
    wait(cx, 600).await;
    let after = cx.update(|cx| state(&alpha, cx));
    println!(
        "CLOSE BETA dialogs {:?} front {:?} beta {:?}",
        after.dialogs,
        after.front,
        beta.window.window_id()
    );
    if after.dialogs != [beta.window.window_id()] {
        failures.push(format!(
            "the close button of a tab: the questions are in {:?}",
            after.dialogs
        ));
    }
    if after.front != Some(beta.window.window_id()) {
        failures.push(
            "the close button of a tab: its question is in a tab that is not shown".to_owned(),
        );
    }
    appkit::press(&stroke("escape"));
    wait(cx, 400).await;
    let after = cx.update(|cx| state(&alpha, cx));
    if !after.dialogs.is_empty() || after.projects.len() != 3 {
        failures.push(format!(
            "Escape: {:?}, {} projects",
            after.dialogs,
            after.projects.len()
        ));
    }

    // Without windows (the review of stage 2a, 3): the keys of the items go to the menu, and the runner of the
    // process does their commands.
    cx.update(|cx| {
        for window in cx.windows() {
            let _ = window.update(cx, |_, window, _| window.remove_window());
        }
    });
    until(cx, 10, "no window", |cx| {
        let welcome = welcome_window(cx);
        if let Some(welcome) = welcome {
            let _ = welcome.update(cx, |_, window, _| window.remove_window());
        }
        cx.windows().is_empty()
    })
    .await;
    wait(cx, 500).await;
    for (keys, command, item) in [
        ("alt-cmd-shift-o", "app.open-project", "Open Project…"),
        ("cmd-q", "app.quit", "Quit WebCyclone"),
    ] {
        let seen = press(&stroke(keys), &log, cx).await;
        let shown = appkit::shown();
        let quit = QUIT.load(Ordering::SeqCst);
        println!(
            "WITHOUT WINDOWS {keys} ran={:?} menu={:?} {shown:?} quit={quit}",
            seen.ran, seen.chosen
        );
        if seen.ran != [command] || seen.chosen != [item] {
            failures.push(format!("{keys} without windows: {seen:?}"));
        }
        if keys == "alt-cmd-shift-o" && !shown.panel {
            failures.push("without windows the system is not asked for a folder".to_owned());
        }
        if keys == "cmd-q" && !quit {
            failures.push("cmd-q without windows does not quit".to_owned());
        }
        appkit::put_back();
        wait(cx, 300).await;
    }
    let _ = active_project;
    failures
}

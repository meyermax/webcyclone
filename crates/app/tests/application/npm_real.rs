//! A real script through a package manager of the test (RUN-2, REL-1; docs/decisions/0060): the shell of the
//! user, login and interactive, with a home of a temporary directory whose `.zshrc` and `.bashrc` put the
//! directory of a `pnpm` of the test into `PATH`, as `nvm` does — the application itself does not have it. No
//! real `npm` and no network. The shell is read by a thread of the system, so the test allows parking and
//! waits on the real clock.

use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{
    InputEvent as _, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    TestAppContext, test::TestWindowExt as _,
};
use webcyclone_app::{RegisteredViews, Startup, register_builtin_views};
use webcyclone_builtin_npm::{STOP, TOGGLE, WINDOW};
use webcyclone_core::{
    Registry,
    api::{
        BoxFuture, Host,
        errors::ApiError,
        processes::{
            EnvironmentVariable, ForegroundGroup, ProcessCommand, ProcessOutput, Processes,
            TerminalSize,
        },
    },
};
use webcyclone_ui::tool_window_action_id;

use crate::support::{Profile, Running};

/// The `pnpm` of the test: says where it runs and each of its words, then ends as its script says.
const PNPM: &str = "#!/bin/sh
printf 'pnpm of the test\\n'
printf 'cwd=%s\\n' \"$(pwd -P)\"
for word in \"$@\"; do printf 'word=[%s]\\n' \"$word\"; done
case \"$2\" in
  sleep) printf 'sleeping\\n'; exec sleep 30;;
  check) printf 'src/линия.ts:2:5 - error TS2322: the type is wrong\\n'; exec sleep 30;;
  fail) exit 3;;
esac
exit 0
";

/// The home of the shells of this process: the files of the shell and the directory of the manager.
fn home() -> PathBuf {
    let home = std::env::temp_dir().join(format!("webcyclone-npm-home-{}", std::process::id()));
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let pnpm = bin.join("pnpm");
    std::fs::write(&pnpm, PNPM).unwrap();
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(&pnpm, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("export PATH=\"{}:$PATH\"\n", bin.display());
    for file in [".zshrc", ".bashrc", ".profile"] {
        std::fs::write(home.join(file), &path).unwrap();
    }
    home
}

/// The real processes of the application, with the home of the test for the shells.
struct Isolated {
    real: Arc<dyn Processes>,
}

impl Processes for Isolated {
    fn start(
        &self,
        process: String,
        command: ProcessCommand,
    ) -> BoxFuture<'_, Result<u32, ApiError>> {
        let home = home().display().to_string();
        let mut command = command;
        command.environment.extend([
            EnvironmentVariable::set("HOME", &home),
            EnvironmentVariable::set("ZDOTDIR", &home),
        ]);
        self.real.start(process, command)
    }

    fn write(&self, process: u32, data: Vec<u8>) -> Result<(), ApiError> {
        self.real.write(process, data)
    }

    fn close_input(&self, process: u32) -> Result<(), ApiError> {
        self.real.close_input(process)
    }

    fn read(&self, process: u32) -> BoxFuture<'_, Result<ProcessOutput, ApiError>> {
        self.real.read(process)
    }

    fn kill(&self, process: u32) -> Result<(), ApiError> {
        self.real.kill(process)
    }

    fn finish_before_leaving(
        &self,
        process: u32,
        doing: webcyclone_core::api::texts::Message,
    ) -> Result<(), ApiError> {
        self.real.finish_before_leaving(process, doing)
    }

    fn resize(&self, process: u32, size: TerminalSize) -> Result<(), ApiError> {
        self.real.resize(process, size)
    }

    fn foreground(&self, process: u32) -> Result<Option<ForegroundGroup>, ApiError> {
        self.real.foreground(process)
    }
}

fn with_isolated(registry: &Registry, host: &Host) -> RegisteredViews {
    let host = Host {
        processes: Arc::new(Isolated {
            real: host.processes.clone(),
        }),
        ..host.clone()
    };
    register_builtin_views(registry, &host)
}

const PACKAGE: &str = "пакеты/веб сайт";

fn start(cx: &TestAppContext, lock: &str) -> (std::rc::Rc<Profile>, Running) {
    let profile = Profile::new();
    let scripts = r#"{"name": "веб", "scripts": {"сборка 'x' \"y\"": "build", "sleep": "sleep", "fail": "fail"}}"#;
    crate::npm::write(
        &profile,
        &[(lock, ""), (&format!("{PACKAGE}/package.json"), scripts)],
    );
    let startup = Startup {
        register_plugins_with_views: with_isolated,
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    // The threads of the system wake the tasks: the shell is read by one.
    running.cx.borrow().executor().allow_parking();
    running.app.trust.set(true);
    running.execute(TOGGLE, Vec::new());
    running.focus_tool_window(WINDOW);
    (profile, running)
}

impl Running {
    /// The screen of the tab in front, once it has `what`, on the real clock.
    fn wait_for_the_screen(&self, what: &str) -> String {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            self.settle();
            let screen = self.front_screen();
            if screen.contains(what) {
                return screen;
            }
            assert!(Instant::now() < deadline, "no {what:?} in 30 s: {screen}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The tabs of the terminal, each with how it ended (`[fail* ended Some(3)]`), and the screen of the one in
    /// front.
    fn front_screen(&self) -> String {
        let Some(view) = self.terminal_view() else {
            return String::new();
        };
        let cx = self.cx.borrow();
        cx.read(|cx| view.read(cx).describe())
    }

    /// Whether the window shows a script as busy, on the real clock until it is `busy`.
    fn wait_until_busy(&self, busy: bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            self.settle();
            let marks = self.update(|window, _| {
                let panel = window.within(webcyclone_ui::tool_window_element_id(WINDOW));
                panel.find_all(webcyclone_ui::BUSY_ID).len()
            });
            if (marks > 0) == busy {
                return;
            }
            assert!(Instant::now() < deadline, "busy is not {busy} in 30 s");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// RUN-2: the manager of the lock file runs from the `PATH` that only the files of the shell give, in the
/// directory of the package, with the name of the script as one word whatever is in it — spaces, quotes,
/// Cyrillic; its end shows its code, and the node is not busy any more.
#[gpui_kit::test]
fn run2_a_real_script_runs_through_the_shell_of_the_user_with_its_words_as_they_are(
    cx: &mut TestAppContext,
) {
    let (profile, running) = start(cx, "pnpm-lock.yaml");
    running.click_row(WINDOW, "сборка 'x' \"y\"", 2);
    let screen = running.wait_for_the_screen("ended Some(0)]");
    let directory = profile.project().join(PACKAGE).canonicalize().unwrap();
    for line in [
        "pnpm of the test".to_owned(),
        format!("cwd={}", directory.display()),
        "word=[run]".to_owned(),
        "word=[сборка 'x' \"y\"]".to_owned(),
    ] {
        assert!(screen.contains(&line), "{line:?} in {screen}");
    }
    running.wait_until_busy(false);

    running.click_row(WINDOW, "fail", 2);
    running.wait_for_the_screen("[fail* ended Some(3)]");
    running.wait_until_busy(false);
}

/// RUN-2, REL-1: Stop ends a script that runs, as `kill` ends a program; Ctrl+C in its tab ends it as in a
/// terminal: the shell is replaced by the program, which is in the foreground.
#[gpui_kit::test]
fn run2_rel1_a_real_script_ends_by_stop_and_by_ctrl_c(cx: &mut TestAppContext) {
    let (_profile, running) = start(cx, "pnpm-lock.yaml");
    running.click_row(WINDOW, "sleep", 2);
    running.wait_for_the_screen("sleeping");
    running.wait_until_busy(true);
    running.focus_tool_window(WINDOW);
    running.update(|window, cx| window_click(window, STOP, cx));
    running.wait_until_busy(false);
    running.wait_for_the_screen("[sleep* ended None]");

    running.click_row(WINDOW, "sleep", 2);
    running.wait_for_the_screen("sleeping");
    running.wait_until_busy(true);
    // Ctrl+C typed into the tab of the run.
    running.focus_tool_window(crate::support::TERMINAL);
    running.press("ctrl-c");
    running.wait_until_busy(false);
    // Ended by the signal of Ctrl+C, without a code, as when it runs directly.
    running.wait_for_the_screen("[sleep ended None] [sleep* ended None]");
}

fn window_click(window: &mut gpui_kit::Window, command: &str, cx: &mut gpui_kit::App) {
    window.click(tool_window_action_id(command), cx);
}

/// RUN-2: a manager that is not in the `PATH` of the shell says so in the tab, with the code 127.
#[gpui_kit::test]
fn run2_a_manager_that_is_not_there_says_so_in_the_tab(cx: &mut TestAppContext) {
    let (_profile, running) = start(cx, "yarn.lock");
    running.click_row(WINDOW, "fail", 2);
    let screen = running.wait_for_the_screen("[fail* ended Some(127)]");
    assert!(
        screen.contains("yarn is not found in the PATH of"),
        "{screen}"
    );
    running.wait_until_busy(false);
}

/// The rows of the window of the scripts, the selected one, once it is `label`, by Down.
fn select_by_keys(running: &Running, label: &str) {
    for _ in 0..10 {
        if running.selected_row(WINDOW).as_deref() == Some(label) {
            return;
        }
        running.press("down");
    }
    panic!(
        "no row {label:?} by Down: {:?} selected of {:?}",
        running.selected_row(WINDOW),
        running.rows(WINDOW)
    );
}

/// The line and the column of the first cell of `what` on the screen of the tab in front.
fn cell_of(running: &Running, what: &str) -> (usize, usize) {
    let screen = running.front_screen();
    // The first line names the tabs.
    let lines = screen.lines().skip(1);
    for (line, text) in lines.enumerate() {
        if let Some(at) = text.find(what) {
            return (line, text[..at].chars().count());
        }
    }
    panic!("no {what:?} on the screen: {screen}");
}

/// RUN-1, RUN-2, RUN-3: the acceptance of the terminal and npm of stage 3 with the keys and the commands of the
/// user — the window of the scripts (its command), a script by Down and Enter, the tab of its name with its
/// output, Cmd+click on the path with its place in it opens the file there, Stop ends the script, a new tab of
/// the shell (Cmd+T) runs what is typed. The shell of the user is real, with a home of the test; the manager of
/// the packages is the one of the test (`PNPM`).
#[gpui_kit::test]
fn run1_run2_run3_acceptance_a_script_a_path_in_its_output_stop_and_a_shell(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let file = format!("{PACKAGE}/src/линия.ts");
    crate::npm::write(
        &profile,
        &[
            ("pnpm-lock.yaml", ""),
            (
                &format!("{PACKAGE}/package.json"),
                r#"{"name": "веб", "scripts": {"check": "tsc --noEmit"}}"#,
            ),
            (&file, "let a;\nlet bb: number = \"x\";\nlet c;\n"),
        ],
    );
    let startup = Startup {
        register_plugins_with_views: with_isolated,
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    running.app.trust.set(true);

    // The window of the scripts and the script `check`: Down to it, Enter.
    running.execute(TOGGLE, Vec::new());
    running.focus_tool_window(WINDOW);
    select_by_keys(&running, "check");
    running.press("enter");
    let screen = running.wait_for_the_screen("src/линия.ts:2:5");
    assert!(
        screen.starts_with("[check*]"),
        "a tab of the name of the script, in front: {screen}"
    );
    running.wait_until_busy(true);

    // The pointer with Cmd over the path underlines it once the core says that the file is there; Cmd+click
    // opens it at line 2, column 5. Events of the mouse to the window, where the cell was drawn.
    let (line, column) = cell_of(&running, "src/линия.ts:2:5");
    let view = running.terminal_view().expect("the terminal is shown");
    let at = running
        .cx
        .borrow()
        .read(|cx| view.read(cx).point_of_cell(line, column + 2));
    let cmd = Modifiers {
        platform: true,
        ..Modifiers::default()
    };
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        running.update(|window, cx| {
            let event = MouseMoveEvent {
                position: at,
                pressed_button: None,
                modifiers: cmd,
            };
            window.dispatch_event(event.to_platform_input(), cx);
        });
        running.settle();
        let underlined = running
            .cx
            .borrow()
            .read(|cx| view.read(cx).underlined().map(<[_]>::to_vec));
        if let Some(underlined) = underlined {
            let path = "src/линия.ts:2:5".chars().count();
            assert_eq!(underlined, vec![(line, column, column + path)]);
            break;
        }
        assert!(Instant::now() < deadline, "the path is not a link");
        std::thread::sleep(Duration::from_millis(20));
    }
    running.update(|window, cx| {
        let down = MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: cmd,
            click_count: 1,
            first_mouse: false,
        };
        window.dispatch_event(down.to_platform_input(), cx);
        let up = MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: cmd,
            click_count: 1,
        };
        window.dispatch_event(up.to_platform_input(), cx);
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    // Line 2, column 5: the offset 11 of the text.
    while running.place() != Some((file.clone(), 11)) {
        assert!(
            Instant::now() < deadline,
            "the file is not open at its place: {:?}",
            running.place()
        );
        running.settle();
        std::thread::sleep(Duration::from_millis(20));
    }

    // Back to the window of the scripts (its command gives the shown window the focus), Stop as Find Action
    // runs it there: the script of the selected row ends.
    running.execute(TOGGLE, Vec::new());
    assert_eq!(
        running.context().element(),
        Some("пакеты/веб сайт/package.json::check"),
        "the window of the scripts has the focus, its row of the script is selected"
    );
    running.press_shortcut(webcyclone_ui::FIND_ACTION);
    running.input_at_once("Stop Script");
    assert_eq!(
        running.found().first().map(String::as_str),
        Some("Stop Script"),
        "Find Action has Stop of the window first"
    );
    running.press("enter");
    running.wait_until_busy(false);
    running.wait_for_the_screen("[check* ended None]");

    // A new tab of the shell (Alt+F12 to the terminal, Cmd+T), a command, its output.
    running.press("alt-f12");
    running.press_shortcut(webcyclone_builtin_terminal::NEW_TAB);
    running.wait_for_the_screen("[check ended None] [");
    running.input_at_once("echo приёмка-$((40+2))");
    running.press("enter");
    let screen = running.wait_for_the_screen("приёмка-42");
    let tabs = screen.lines().next().unwrap_or_default().to_owned();
    assert!(
        tabs.starts_with("[check ended None] [") && tabs.ends_with("*]"),
        "the tab of the script and the new tab of the shell, in front: {tabs}"
    );
}

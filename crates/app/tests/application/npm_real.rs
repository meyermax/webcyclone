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

use gpui_kit::{TestAppContext, test::TestWindowExt as _};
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

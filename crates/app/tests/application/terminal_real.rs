//! Real runs in the terminal (RUN-1, RUN-3, AG-18, REL-1; docs/decisions/0055, 0060, 0112): the shell of the user,
//! login and interactive, with a home of a temporary directory whose `.zshrc` and `.bashrc` put the directory of a
//! `tool` of the test into `PATH`, as `nvm` does — the application itself does not have it. A program that a built-in
//! plugin runs by its name in a tab of the terminal (`terminals.run`, as Agent runs Claude Code) goes through that
//! shell; a program typed into a tab of the shell is the acceptance of the terminal of stage 3. No network. The shell
//! is read by a thread of the system, so the tests allow parking and wait on the real clock.
//!
//! The runner of these tests was the built-in plugin npm, removed by the owner (docs/decisions/0152): a plugin of the
//! test runs the programs now, and the acceptance types its program into the shell.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use gpui_kit::{
    InputEvent as _, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    TestAppContext,
};
use webcyclone_app::{RegisteredViews, Startup, register_builtin_plugins, register_builtin_views};
use webcyclone_core::{
    Registry, TrustLevel,
    api::{
        BoxFuture, Handlers, Host, Plugin,
        command_handler::CommandHandler,
        commands::{Argument, Command},
        errors::ApiError,
        manifest::{Contribution, Manifest, StringResource},
        processes::{
            EnvironmentVariable, ForegroundGroup, ProcessCommand, ProcessOutput, Processes,
            TerminalSize,
        },
    },
};

use crate::support::{Profile, Running};

/// The `tool` of the test: `check` writes a path with its place, as a type checker does, and runs on; the others say
/// where it runs and each of its words, then end as the first word says.
const TOOL: &str = "#!/bin/sh
if [ \"$1\" = check ]; then
  printf 'src/линия.ts:2:5 - error TS2322: the type is wrong\\n'
  exec sleep 600
fi
printf 'tool of the test\\n'
printf 'cwd=%s\\n' \"$(pwd -P)\"
for word in \"$@\"; do printf 'word=[%s]\\n' \"$word\"; done
case \"$1\" in
  sleep) printf 'sleeping\\n'; exec sleep 600;;
  fail) exit 3;;
esac
exit 0
";

/// The home of the shells of this process: the files of the shell and the directory of the tool.
fn home() -> PathBuf {
    let home =
        std::env::temp_dir().join(format!("webcyclone-terminal-home-{}", std::process::id()));
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let tool = bin.join("tool");
    std::fs::write(&tool, TOOL).unwrap();
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    // A short prompt with the last directory, `веб сайт %`: the lines of the screen are not wrapped, and the name of
    // the machine is not on it. In zsh `PS1` is `PROMPT`, so each shell gets its own.
    let path = format!("export PATH=\"{}:$PATH\"\n", bin.display());
    std::fs::write(home.join(".zshrc"), format!("{path}PROMPT='%1~ %% '\n")).unwrap();
    for file in [".bashrc", ".profile"] {
        std::fs::write(home.join(file), format!("{path}PS1='\\W % '\n")).unwrap();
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

/// The command of the runner that runs [`NEXT`] in a new tab of the terminal.
const RUN: &str = "runner.run";
/// The one that ends its last run (`terminals.stop`).
const STOP: &str = "runner.stop";

/// What the runner runs next: the title of the tab and the program.
static NEXT: Mutex<Option<(String, ProcessCommand)>> = Mutex::new(None);
/// The runs it started, the last one at the end.
static RUNS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// A built-in plugin of the test that runs programs in the terminal through the core, as Agent runs Claude Code.
struct Runner(Host);

impl CommandHandler for Runner {
    fn run(&self, command: String, _: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let terminals = &self.0.terminals;
            if command == STOP {
                let last = RUNS.lock().unwrap().last().copied();
                return terminals.stop(last.expect("a run to stop"));
            }
            let next = NEXT.lock().unwrap().take();
            let (title, program) = next.expect("a program to run");
            let run = terminals.run(title, program).await?;
            RUNS.lock().unwrap().push(run);
            Ok(())
        })
    }
}

fn with_the_runner(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let command = |id: &str| -> Contribution {
        Command {
            id: id.into(),
            title_key: "title".into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into()
    };
    let runner = Plugin {
        manifest: Manifest {
            id: "runner".into(),
            name_key: "title".into(),
            version: "0.1.0".into(),
            api_version: webcyclone_core::api::VERSION.into(),
            contributions: vec![command(RUN), command(STOP)],
            strings: vec![StringResource {
                locale: "en".into(),
                toml: "title = \"Runner\"".into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            command_handler: Some(Arc::new(Runner(registry.host_of(host, "runner")))),
            ..Handlers::default()
        },
    };
    let mut errors = register_builtin_plugins(registry, host);
    errors.extend(registry.register(runner, TrustLevel::BuiltIn).err());
    errors
}

/// A directory of the project with a space and Cyrillic in its name.
const DIRECTORY: &str = "пакеты/веб сайт";

/// The application on a trusted project with [`DIRECTORY`] and `files` in it, with the runner and the real processes.
fn start(cx: &TestAppContext, files: &[(&str, &str)]) -> (std::rc::Rc<Profile>, Running) {
    let profile = Profile::new();
    std::fs::create_dir_all(profile.project().join(DIRECTORY)).unwrap();
    for (path, text) in files {
        let path = profile.project().join(DIRECTORY).join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let startup = Startup {
        register_plugins: with_the_runner,
        register_plugins_with_views: with_isolated,
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    // The threads of the system wake the tasks: the shell is read by one.
    running.cx.borrow().executor().allow_parking();
    running.app.trust.set(true);
    (profile, running)
}

impl Running {
    /// The runner runs `program` in a new tab named `title`.
    fn run_in_the_terminal(&self, title: &str, program: ProcessCommand) {
        *NEXT.lock().unwrap() = Some((title.to_owned(), program));
        self.execute(RUN, Vec::new());
    }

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
}

/// `tool` with `words`, in [`DIRECTORY`].
fn tool(words: &[&str]) -> ProcessCommand {
    ProcessCommand {
        directory: Some(DIRECTORY.into()),
        ..ProcessCommand::new("tool", words.iter().copied())
    }
}

/// AG-18, RUN-1: a program that a built-in plugin runs by its name in a tab of the terminal — as Agent runs `claude` —
/// is found in the `PATH` that only the files of the shell give, runs in the directory it is given with its words as
/// they are — spaces, quotes, Cyrillic —, and its end shows its code. One that is not in that `PATH` says so in its
/// tab with the code 127, which Agent turns into its card (docs/decisions/0112).
#[gpui_kit::test]
fn ag18_run1_a_program_by_its_name_runs_through_the_shell_of_the_user_with_its_words_as_they_are(
    cx: &mut TestAppContext,
) {
    let (profile, running) = start(cx, &[]);
    running.run_in_the_terminal("сборка", tool(&["build", "сборка 'x' \"y\""]));
    let screen = running.wait_for_the_screen("[сборка* ended Some(0)]");
    let directory = profile.project().join(DIRECTORY).canonicalize().unwrap();
    for line in [
        "tool of the test".to_owned(),
        format!("cwd={}", directory.display()),
        "word=[build]".to_owned(),
        "word=[сборка 'x' \"y\"]".to_owned(),
    ] {
        assert!(screen.contains(&line), "{line:?} in {screen}");
    }

    running.run_in_the_terminal("fail", tool(&["fail"]));
    running.wait_for_the_screen("[fail* ended Some(3)]");

    let missing = ProcessCommand::new("no-such-tool", ["x"]);
    running.run_in_the_terminal("missing", missing);
    let screen = running.wait_for_the_screen("[missing* ended Some(127)]");
    assert!(
        screen.contains("no-such-tool is not found in the PATH of"),
        "{screen}"
    );
}

/// PL-12, RUN-1: `terminals.stop` ends a real run, as `kill` ends a program; Ctrl+C in its tab ends it as in a
/// terminal: the shell is replaced by the program, which is in the foreground.
#[gpui_kit::test]
fn pl12_run1_a_real_run_ends_by_stop_and_by_ctrl_c(cx: &mut TestAppContext) {
    let (_profile, running) = start(cx, &[]);
    running.run_in_the_terminal("sleep", tool(&["sleep"]));
    running.wait_for_the_screen("sleeping");
    running.execute(STOP, Vec::new());
    running.wait_for_the_screen("[sleep* ended None]");

    running.run_in_the_terminal("sleep", tool(&["sleep"]));
    running.wait_for_the_screen("[sleep ended None] [sleep*]");
    running.wait_for_the_screen("sleeping");
    // Ctrl+C typed into the tab of the run.
    running.focus_tool_window(crate::support::TERMINAL);
    running.press("ctrl-c");
    // Ended by the signal of Ctrl+C, without a code, as when it runs directly.
    running.wait_for_the_screen("[sleep ended None] [sleep* ended None]");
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

/// RUN-1, RUN-3: the acceptance of the terminal of stage 3 with the keys of the user — Alt+F12 shows the terminal with
/// the shell of the user, a program typed into it in a directory of the project writes a path with its place,
/// Cmd+click on the path opens the file there, Ctrl+C ends the program and the shell takes the next command, a new tab
/// of the shell (Cmd+T) runs what is typed. The shell of the user is real, with a home of the test; the program is the
/// one of the test (`TOOL`). Before docs/decisions/0152 the program was a script of the window of npm.
#[gpui_kit::test]
fn run1_run3_acceptance_a_program_a_path_in_its_output_ctrl_c_and_a_shell(cx: &mut TestAppContext) {
    let (_profile, running) = start(
        cx,
        &[("src/линия.ts", "let a;\nlet bb: number = \"x\";\nlet c;\n")],
    );
    let file = format!("{DIRECTORY}/src/линия.ts");

    // The shell of the terminal; the directory, then the program, as a person types them. The terminal learns where
    // the shell is at most every 200 ms (`DIRECTORY_INTERVAL` of the plugin): what `cd … && tool` prints at once may
    // be taken for the lines of the directory before, so the program comes after the prompt and a pause.
    running.press("alt-f12");
    running.type_text(&format!("cd '{DIRECTORY}'\r"));
    running.wait_for_the_screen("веб сайт %");
    std::thread::sleep(Duration::from_millis(500));
    running.settle();
    running.type_text("tool check\r");
    running.wait_for_the_screen("src/линия.ts:2:5 - error");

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

    // Back to the terminal (Alt+F12 from the editor), Ctrl+C: the program ends, the shell takes the next command —
    // the program sleeps for ten minutes, so its answer comes only after the end.
    running.press("alt-f12");
    running.press("ctrl-c");
    running.type_text("echo после-$((1+1))\r");
    let screen = running.wait_for_the_screen("после-2");
    let tabs = screen.lines().next().unwrap_or_default().to_owned();
    assert!(
        !tabs.contains("ended"),
        "the shell goes on after the program: {tabs}"
    );

    // A new tab of the shell (Cmd+T), a command, its output.
    running.press_shortcut(webcyclone_builtin_terminal::NEW_TAB);
    running.input_at_once("echo приёмка-$((40+2))");
    running.press("enter");
    let screen = running.wait_for_the_screen("приёмка-42");
    let tabs = screen.lines().next().unwrap_or_default().to_owned();
    assert!(
        tabs.matches('[').count() == 2 && tabs.ends_with("*]") && !tabs.contains("ended"),
        "the tab of the first shell and the new one, in front: {tabs}"
    );
}

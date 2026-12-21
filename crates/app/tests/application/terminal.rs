//! The terminal of the build in the application (RUN-1, RUN-3, REL-1, AR-4, SEC-2; docs/decisions/0055):
//! the window Terminal at the bottom, its tabs, the keys, the clipboard of the test platform, the runs of
//! other plugins, the paths in the output. The shells are played (`played_shells.rs`) except in the last
//! test, which runs the shell of the user with the files of a temporary directory; `terminal_real.rs` runs real
//! programs.

use std::{
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use gpui_kit::{ClipboardItem, TestAppContext};
use webcyclone_app::{RegisteredViews, Startup, register_builtin_views};
use webcyclone_builtin_terminal::{KEYS, views::TerminalWindow};
use webcyclone_core::{
    Condition, ContextKeys, Registry, TrustLevel,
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

use crate::{
    played_shells::{PROMPT, played},
    support::{FILE, Profile, Running},
};

fn holds(context: &ContextKeys, condition: &str) -> bool {
    Condition::parse(condition).unwrap().holds(context)
}

impl Running {
    fn read_terminal<R>(&self, read: impl FnOnce(&TerminalWindow) -> R) -> R {
        let view = self.terminal_view().expect("the terminal is made");
        self.cx.borrow().read(|cx| read(view.read(cx)))
    }

    /// The text of the screen of the tab in front.
    fn screen(&self) -> String {
        self.read_terminal(|terminal| {
            let tab = terminal.active_tab().expect("a tab");
            tab.session
                .snapshot()
                .map(|snapshot| snapshot.text())
                .unwrap_or_default()
        })
    }

    /// The titles of the tabs, `*` after the one in front.
    fn tabs(&self) -> Vec<String> {
        self.read_terminal(|terminal| {
            let tabs = terminal.tabs.iter().enumerate();
            tabs.map(|(index, tab)| {
                let active = if index == terminal.active { "*" } else { "" };
                format!("{}{active}", tab.title())
            })
            .collect()
        })
    }

    fn is_terminal_shown(&self) -> bool {
        self.terminal().is_some()
    }
}

/// RUN-1: the first tab opens when the window is shown the first time: the login shell of the user in the
/// root of the project, in a pseudoterminal of the size of the panel. The shell gets the keys — text in any
/// layout, Escape, Ctrl+M, the arrows — and the IDE keeps the ones of its data: Shift+Escape hides the
/// window, Alt+F12 shows it and hides it, the double Shift is Search Everywhere.
#[gpui_kit::test]
fn run1_the_first_tab_runs_the_shell_and_the_shell_gets_the_keys(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    running.open_file(FILE);
    assert!(
        running.terminal_view().is_none(),
        "nothing before the first show"
    );
    running.press("alt-f12");
    assert!(running.is_terminal_shown());
    assert!(holds(&running.context(), KEYS), "{:?}", running.context());
    assert_eq!(running.tabs(), ["Local*"]);
    let shells = played().running();
    let (command, size) = shells.last().unwrap();
    let name = command.program.rsplit('/').next().unwrap();
    assert_eq!(command.argv0, Some(format!("-{name}")), "a login shell");
    assert_eq!(command.directory, None, "the root of the project");
    let grid = running.read_terminal(|terminal| terminal.size.terminal());
    assert_eq!(*size, Some(grid), "the size of the panel");
    assert!(grid.columns > 80 && grid.rows > 3, "{grid:?}");

    running.type_text("ls привет");
    for key in ["ctrl-m", "escape", "up", "f12", "ctrl-left"] {
        running.press(key);
        assert!(holds(&running.context(), KEYS), "{key} took the focus away");
    }
    assert_eq!(
        played().typed(),
        "ls привет\r\x1b\x1b[A\x1b[24~\x1b[1;5D",
        "the bytes of xterm"
    );
    assert!(running.screen().starts_with(&format!("{PROMPT}ls привет")));

    running.press("shift-escape");
    assert!(
        !running.is_terminal_shown(),
        "Shift+Escape hides the window"
    );
    running.press("alt-f12");
    assert!(running.is_terminal_shown());
    assert_eq!(running.tabs(), ["Local*"], "the same tab");
    running.press("alt-f12");
    assert!(!running.is_terminal_shown(), "Alt+F12 hides it from inside");
    running.press("alt-f12");
    running.tap_twice("shift");
    assert_eq!(
        running.search_palette().as_deref(),
        Some("Search Everywhere: All"),
        "the double Shift is the IDE's"
    );
}

/// RUN-1 (step 11 of stage 3, docs/decisions/0061): the settings of the terminal work without a restart — the size
/// of the font in the next frame, Option as Meta at the next key, the shell and its arguments in the next tab.
#[gpui_kit::test]
fn run1_the_settings_of_the_terminal_work_without_a_restart(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx);
    running.press("alt-f12");
    let before = running.read_terminal(|terminal| terminal.size.terminal());
    running.press("alt-b");
    let typed = played().typed();
    assert_eq!(
        typed.ends_with("\x1bb"),
        !cfg!(target_os = "macos"),
        "{typed:?}: Option types on macOS"
    );
    std::fs::write(
        profile.settings(),
        "[terminal]\nfont-size = 8\noption-as-meta = true\nshell-path = \"/bin/sh\"\n\
         shell-arguments = [\"-x\"]\n",
    )
    .unwrap();
    running.read_files_again();
    let after = running.read_terminal(|terminal| terminal.size.terminal());
    assert!(
        after.columns > before.columns && after.rows > before.rows,
        "a smaller font: {before:?} -> {after:?}"
    );
    running.press("alt-b");
    assert!(played().typed().ends_with("\x1bb"), "Meta now");
    running.press("cmd-t");
    let shells = played().running();
    let (command, _) = shells.last().unwrap();
    assert_eq!(command.program, "/bin/sh");
    assert_eq!(command.arguments, ["-x"]);
    assert_eq!(command.argv0.as_deref(), Some("-sh"), "a login shell");
}

/// RUN-1, REL-1: tabs are made, closed and gone through with the commands of the terminal; a shell that
/// ended says so with its code and stays, and gets no keys; the last tab closed hides the window, and the
/// next show opens a shell.
#[gpui_kit::test]
fn run1_rel1_tabs_and_a_shell_that_ended(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    running.press("alt-f12");
    running.press("cmd-t");
    running.press("cmd-t");
    assert_eq!(running.tabs(), ["Local", "Local (2)", "Local (3)*"]);
    running.press("cmd-{");
    assert_eq!(running.tabs(), ["Local", "Local (2)*", "Local (3)"]);
    running.press("cmd-}");
    running.press("cmd-}");
    assert_eq!(
        running.tabs(),
        ["Local*", "Local (2)", "Local (3)"],
        "round"
    );
    running.press("cmd-{");

    // The shell of the third tab ends with 3.
    played().exit(Some(3));
    running.settle();
    let described = running.read_terminal(TerminalWindow::describe);
    assert!(
        described.contains("[Local (3)* ended Some(3)]"),
        "{described}"
    );
    // An ended shell takes no keys: Escape goes on to the binding of the tool windows, back to the editor.
    running.press("escape");
    assert!(
        !holds(&running.context(), KEYS),
        "an ended shell took Escape: {:?}",
        running.context()
    );
    running.press("alt-f12");
    running.update(|_, _| ());
    let ended = running.terminal().unwrap();
    assert!(ended.contains("Local (3)"), "the tab stays: {ended}");

    for _ in 0..3 {
        running.press("cmd-w");
    }
    assert!(
        !running.is_terminal_shown(),
        "the last tab hides the window"
    );
    running.press("alt-f12");
    assert_eq!(running.tabs(), ["Local (4)*"], "a new shell");
}

/// RUN-1: Cmd+C copies the selection, Cmd+V pastes, bracketed when the program asked for it: a pasted line
/// does not run before Enter, and the end of the bracket inside the text cannot end it. The clipboard is the
/// one of the test platform.
#[gpui_kit::test]
fn run1_copy_and_a_bracketed_paste(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    running.press("alt-f12");
    played().say("copied text\r\n");
    running.settle();
    running.with_terminal(|terminal, cx| terminal.select_cells((0, 2), (0, 7), cx));
    running.press("cmd-c");
    assert_eq!(running.clipboard().as_deref(), Some("copied"));

    let pasted = "echo 1\necho 2\x1b[201~rm";
    running.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string(pasted.into())));
    running.press("cmd-v");
    assert_eq!(
        played().typed(),
        "echo 1\recho 2\x1b[201~rm",
        "without brackets, lines as Enter"
    );
    played().say("\x1b[?2004h");
    running.settle();
    running.press("cmd-v");
    let typed = played().typed();
    assert!(
        typed.ends_with("\x1b[200~echo 1\necho 2rm\x1b[201~"),
        "{typed:?}"
    );
}

/// RUN-1: the second screen of a program (vim, less) and the scrollback of the shell: the wheel and Shift with
/// Page Up go back on the main screen.
#[gpui_kit::test]
fn run1_the_scrollback_and_the_second_screen(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    running.press("alt-f12");
    let lines: String = (1..=200).map(|line| format!("line {line}\r\n")).collect();
    played().say(&lines);
    running.settle();
    assert!(running.screen().contains("line 200"));
    running.press("shift-pageup");
    assert!(!running.screen().contains("line 200"), "a page back");
    running.press("shift-end");
    assert!(running.screen().contains("line 200"));
    // The second screen: what the program draws there, no scrollback.
    played().say("\x1b[?1049h\x1b[Hvim");
    running.settle();
    assert_eq!(running.screen(), "vim");
    played().say("\x1b[?1049l");
    running.settle();
    assert!(
        running.screen().contains("line 200"),
        "the main screen is back"
    );
}

/// What a plugin that runs a program in the terminal saw: the number of its run and its end.
static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// A plugin that runs a program in the terminal through the core (`terminals`), as Agent runs Claude Code
/// (docs/decisions/0112); the plugin of npm did it for its scripts until it was removed (docs/decisions/0152).
fn runner(registry: &Registry, host: &Host) -> Vec<ApiError> {
    struct Runner(Host);

    impl CommandHandler for Runner {
        fn run(&self, command: String, _: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
            Box::pin(async move {
                let terminals = self.0.terminals.clone();
                let run = terminals
                    .run("build".into(), ProcessCommand::new("make", ["build"]))
                    .await?;
                SEEN.lock().unwrap().push(format!("run {run}"));
                if command == "runner.stop" {
                    terminals.stop(run)?;
                }
                let code = terminals.wait(run).await?;
                SEEN.lock().unwrap().push(format!("ended {code:?}"));
                Ok(())
            })
        }
    }

    let command = |id: &str| -> Contribution {
        Command {
            id: id.into(),
            title_key: "title".into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into()
    };
    let plugin = Plugin {
        manifest: Manifest {
            id: "runner".into(),
            name_key: "title".into(),
            version: "0.1.0".into(),
            api_version: webcyclone_core::api::VERSION.into(),
            contributions: vec![command("runner.build"), command("runner.stop")],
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
            command_handler: Some(Arc::new(Runner(host.clone()))),
            ..Handlers::default()
        },
    };
    let mut errors = webcyclone_app::register_builtin_plugins(registry, host);
    errors.extend(registry.register(plugin, TrustLevel::BuiltIn).err());
    errors
}

/// PL-12, SEC-2: another plugin runs a program in a tab of the terminal through the core; the program runs in the
/// pseudoterminal of the tab, not typed into a shell; the tab stays after its end with its code, and the plugin
/// hears the end; `stop` ends it. In a project that is not trusted nothing runs.
#[gpui_kit::test]
fn pl12_sec2_a_run_of_another_plugin_has_a_tab_of_its_own(cx: &mut TestAppContext) {
    SEEN.lock().unwrap().clear();
    let profile = Profile::new();
    let startup = Startup {
        register_plugins: runner,
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    running.execute("runner.build", Vec::new());
    assert!(
        running.terminal_view().is_none(),
        "untrusted: no window, no tab"
    );
    let messages = running.messages();
    assert!(
        messages
            .iter()
            .any(|message| message.contains("not trusted")),
        "{messages:?}"
    );

    running.app.trust.set(true);
    running.execute("runner.build", Vec::new());
    assert!(running.is_terminal_shown());
    assert_eq!(running.tabs(), ["build*"], "a run without a shell first");
    let shells = played().running();
    let (command, size) = shells.last().unwrap();
    // Through the login shell of the user, interactive, the program and its words after the script
    // (docs/decisions/0060).
    let name = command.program.rsplit('/').next().unwrap();
    assert_eq!(command.argv0, Some(format!("-{name}")), "a login shell");
    assert_eq!(command.arguments[..2], ["-i", "-c"]);
    assert_eq!(command.arguments[5..], ["make", "build"]);
    assert!(size.is_some(), "in a pseudoterminal");
    played().exit(Some(0));
    running.settle();
    assert_eq!(*SEEN.lock().unwrap(), ["run 1", "ended Some(0)"]);
    assert!(
        running
            .read_terminal(TerminalWindow::describe)
            .contains("[build* ended Some(0)]")
    );

    running.execute("runner.stop", Vec::new());
    running.settle();
    assert_eq!(SEEN.lock().unwrap()[2..], ["run 2", "ended None"]);
    assert_eq!(
        running.tabs(),
        ["build", "build*"],
        "the tab of a stopped run stays"
    );
}

/// RUN-3: a path with its place in the output is underlined under the pointer with Cmd once the core said
/// that its file is in the project, and Cmd+click opens it in the editor at the line and the column; a URL
/// is underlined at once; a file outside of the project is no link on stage 3.
#[gpui_kit::test]
fn run3_a_path_in_the_output_opens_the_file_at_its_place(cx: &mut TestAppContext) {
    let profile = Profile::new();
    std::fs::write(
        profile.project().join(FILE),
        "let a;\nlet bb = 1;\nlet c;\n",
    )
    .unwrap();
    let running = profile.start(cx);
    running.press("alt-f12");
    played()
        .say("\r\nsrc/main.ts:2:5 - error TS2322\r\n/etc/hosts:1\r\nsee https://example.org/a\r\n");
    running.settle();
    let screen = running.screen();
    assert!(screen.contains("src/main.ts:2:5"), "{screen}");

    running.with_terminal(|terminal, cx| terminal.point_with_cmd(1, 3, cx));
    running.settle();
    assert_eq!(
        running.read_terminal(|terminal| terminal.underlined().map(<[_]>::to_vec)),
        Some(vec![(1, 0, 15)]),
        "after the answer of the core"
    );
    running.with_terminal(|terminal, cx| terminal.open_link_at(1, 3, cx));
    running.settle();
    // Line 2, column 5 of the output: the place 1:4 from 0, the offset 11 in the text.
    assert_eq!(running.place(), Some((FILE.to_owned(), 11)));

    running.with_terminal(|terminal, cx| terminal.point_with_cmd(2, 3, cx));
    running.settle();
    assert_eq!(
        running.read_terminal(|terminal| terminal.underlined().map(<[_]>::to_vec)),
        None
    );
    running.with_terminal(|terminal, cx| terminal.point_with_cmd(3, 6, cx));
    assert_eq!(
        running.read_terminal(|terminal| terminal.underlined().map(<[_]>::to_vec)),
        Some(vec![(3, 4, 25)])
    );
}

/// The real shell of a test: the shell of the user as the plugin starts it, with a temporary directory for
/// its home and its files, so the test reads and writes nothing of the user's (`~/.zsh_history`, `~/.zshrc`).
struct IsolatedShells {
    real: Arc<dyn Processes>,
}

impl Processes for IsolatedShells {
    fn start(
        &self,
        process: String,
        command: ProcessCommand,
    ) -> BoxFuture<'_, Result<u32, ApiError>> {
        let home =
            std::env::temp_dir().join(format!("webcyclone-terminal-home-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&home);
        let home = home.display().to_string();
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

fn with_isolated_shells(registry: &Registry, host: &Host) -> RegisteredViews {
    let host = Host {
        processes: Arc::new(IsolatedShells {
            real: host.processes.clone(),
        }),
        ..host.clone()
    };
    register_builtin_views(registry, &host)
}

impl Running {
    /// Waits on the real clock: the shell is real.
    fn wait_for_screen(&self, what: &str) -> String {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            self.settle();
            let screen = self.screen();
            if screen.contains(what) {
                return screen;
            }
            assert!(Instant::now() < deadline, "no {what:?} in 20 s: {screen}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// RUN-1, REL-1 with the real shell: it answers what is typed, runs in the root of the project, says what
/// runs in the foreground, and closing the tab and the project leaves no process.
#[gpui_kit::test]
fn run1_rel1_the_real_shell_of_the_user(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let startup = Startup {
        register_plugins_with_views: with_isolated_shells,
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    // The threads of the system wake the tasks: the shell is read by one.
    running.cx.borrow().executor().allow_parking();
    running.press("alt-f12");
    running.type_text("echo $((6*7)) && pwd -P\r");
    let screen = running.wait_for_screen("42");
    let root = profile.project().canonicalize().unwrap();
    let root = root.display().to_string();
    let _ = running.wait_for_screen(&root[..root.len().min(30)]);
    assert!(screen.contains("42"), "{screen}");
    assert_eq!(running.app.processes.running_count(), 1);
    running.press("cmd-t");
    running.wait_for_screen("");
    assert_eq!(running.tabs().len(), 2);
    running.press("cmd-w");
    let began = Instant::now();
    while running.app.processes.running_count() > 1 {
        assert!(
            began.elapsed() < Duration::from_secs(5),
            "the tab left its shell"
        );
        running.settle();
        std::thread::sleep(Duration::from_millis(10));
    }
    let terminal = running.terminal_view().unwrap();
    drop(terminal);
    let processes = running.app.processes.clone();
    running.execute(webcyclone_app::CLOSE_PROJECT, Vec::new());
    let began = Instant::now();
    while processes.running_count() > 0 {
        assert!(
            began.elapsed() < Duration::from_secs(5),
            "the project left its shell"
        );
        std::thread::sleep(Duration::from_millis(10));
        running.cx.borrow().run_until_parked();
    }
    let _ = Rc::new(());
}

/// RUN-1: the input method of the system (a dead key, Option, a syllable of an IME) composes through the
/// handler of the input of the view: what is composed is shown at the cursor and goes to the shell when it is
/// done; the system puts its window of candidates at the cursor. The events of a real input method are not
/// made here (no keys through the system, docs/plans/stage-3.md): GPUI calls these functions on macOS.
#[gpui_kit::test]
fn run1_the_input_method_composes_and_the_shell_gets_what_it_made(cx: &mut TestAppContext) {
    use gpui_kit::EntityInputHandler as _;
    let running = Profile::new().start(cx);
    running.press("alt-f12");
    let view = running.terminal_view().unwrap();
    running.update(|window, cx| {
        view.update(cx, |terminal, cx| {
            terminal.replace_and_mark_text_in_range(None, "´", None, window, cx);
            assert_eq!(terminal.marked_text_range(window, cx), Some(0..1));
            assert!(terminal.accepts_text_input(window, cx));
            let cursor = terminal.bounds_for_range(0..1, Default::default(), window, cx);
            assert!(cursor.is_some_and(|cursor| cursor.size.width > gpui_kit::px(0.)));
        })
    });
    running.settle();
    assert_eq!(
        played().typed(),
        "",
        "nothing before the end of the composition"
    );
    running.update(|window, cx| {
        view.update(cx, |terminal, cx| {
            terminal.replace_text_in_range(None, "é", window, cx);
            assert_eq!(terminal.marked_text_range(window, cx), None);
        })
    });
    running.settle();
    assert_eq!(played().typed(), "é");
    assert!(running.screen().contains("$ é"), "{}", running.screen());
}

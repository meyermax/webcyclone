//! AG-18 (docs/decisions/0111, 0112): the command Agent: Start Claude Code of the built-in plugin `agent` starts the
//! program of Claude Code in a tab of the terminal of the project with the folder of a plugin of its session — the
//! skill, the pages for agents of this build, the bridge of MCP of this process — and the command `webcyclone` of this
//! process in its `PATH`. A program of the test stands for Claude Code: a script that writes down its arguments, its
//! directory and its environment. Only a person runs the command and changes its two settings; what keeps it from
//! starting is a card that says what to do.

use std::{
    collections::{BTreeMap, BTreeSet},
    io::{BufRead as _, BufReader, Write as _},
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::TestAppContext;
use serde_json::{Value, json};
use webcyclone_app::{
    AgentStartup, PluginStartup, RegisteredViews, Startup, register_builtin_views,
};
use webcyclone_builtin_agent::{
    AGENT, CLAUDE_ARGUMENTS, CLAUDE_PATH, CONTROL_API_OFF, ENDED, NO_TERMINAL, NOT_FOUND,
    NOT_WRITTEN, SAFE_MODE, START, UNTRUSTED,
};
use webcyclone_control_api::{claude_session, documentation};
use webcyclone_core::{
    Paths, Registry,
    api::{
        BoxFuture, Host,
        errors::ApiError,
        processes::{
            EnvironmentVariable, ForegroundGroup, ProcessCommand, ProcessOutput, Processes,
            TerminalSize,
        },
    },
    writes,
};

use crate::{
    control_calls::Answered,
    faces::Faces,
    played_shells::played,
    support::{Profile, Running},
};

/// The binary of the application of the tests: the command `webcyclone` of a session runs it.
const BINARY: &str = env!("CARGO_BIN_EXE_webcyclone");

/// The home of the real processes of these tests: nothing of the user's is read or written.
fn home() -> PathBuf {
    std::env::temp_dir().join(format!("webcyclone-agent-home-{}", std::process::id()))
}

/// The real processes of the terminal, with [`home`] for their home.
struct IsolatedHome {
    real: Arc<dyn Processes>,
}

impl Processes for IsolatedHome {
    fn start(
        &self,
        process: String,
        command: ProcessCommand,
    ) -> BoxFuture<'_, Result<u32, ApiError>> {
        let home = home();
        let _ = std::fs::create_dir_all(&home);
        let mut command = command;
        command
            .environment
            .push(EnvironmentVariable::set("HOME", home.display().to_string()));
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

fn with_real_processes(registry: &Registry, host: &Host) -> RegisteredViews {
    let host = Host {
        processes: Arc::new(IsolatedHome {
            real: host.processes.clone(),
        }),
        ..host.clone()
    };
    register_builtin_views(registry, &host)
}

/// The program that stands for Claude Code: what it got, into a file of its own in `RUNS`, written whole.
const SCRIPT: &str = r#"#!/bin/sh
out='RUNS'/$$
{
  printf 'pwd=%s\n' "$(pwd -P)"
  for a in "$@"; do printf 'arg=%s\n' "$a"; done
  printf 'value=PATH=%s\n' "$PATH"
  printf 'value=WEBCYCLONE_AGENT=%s\n' "$WEBCYCLONE_AGENT"
  printf 'value=WEBCYCLONE_CONFIG_DIR=%s\n' "$WEBCYCLONE_CONFIG_DIR"
  printf 'value=HOME=%s\n' "$HOME"
  env | sed -n 's/^\([A-Za-z_][A-Za-z0-9_]*\)=.*/name=\1/p'
} > "$out.tmp" && mv "$out.tmp" "$out"
"#;

/// The program that stands for Claude Code: it writes what it got into a file of its own in `runs/` and ends.
struct Fake {
    dir: tempfile::TempDir,
}

/// What the program got.
#[derive(Debug)]
struct Seen {
    directory: String,
    arguments: Vec<String>,
    /// The variables it was asked to say.
    values: BTreeMap<String, String>,
    /// The names of every variable of its environment.
    names: BTreeSet<String>,
}

impl Fake {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let runs = dir.path().join("runs");
        std::fs::create_dir_all(&runs).unwrap();
        let program = dir.path().join("claude");
        let runs = runs.display().to_string();
        std::fs::write(&program, SCRIPT.replace("RUNS", &runs)).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        Self { dir }
    }

    fn program(&self) -> PathBuf {
        self.dir.path().join("claude")
    }

    /// The settings of the person: this program, with these arguments.
    fn settings(&self, arguments: &[&str]) -> String {
        format!(
            "[agent]\nclaude-path = {:?}\nclaude-arguments = {:?}\n",
            self.program().display().to_string(),
            arguments
        )
    }

    /// What the runs got, once `count` have written it, in the order they ended.
    fn wait(&self, count: usize, running: &Running) -> Vec<Seen> {
        let runs = self.dir.path().join("runs");
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            running.settle();
            let mut done: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(&runs)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .filter(|path| path.extension().is_none())
                .map(|path| (std::fs::metadata(&path).unwrap().modified().unwrap(), path))
                .collect();
            if done.len() >= count {
                done.sort();
                return done.iter().map(|(_, path)| seen(path)).collect();
            }
            assert!(
                Instant::now() < deadline,
                "{} of {count} runs of the program in 30 s; the window says {:?}",
                done.len(),
                running.messages()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn seen(path: &Path) -> Seen {
    let text = std::fs::read_to_string(path).unwrap();
    let mut seen = Seen {
        directory: String::new(),
        arguments: Vec::new(),
        values: BTreeMap::new(),
        names: BTreeSet::new(),
    };
    for line in text.lines() {
        if let Some(directory) = line.strip_prefix("pwd=") {
            seen.directory = directory.to_owned();
        } else if let Some(argument) = line.strip_prefix("arg=") {
            seen.arguments.push(argument.to_owned());
        } else if let Some((name, value)) = line
            .strip_prefix("value=")
            .and_then(|line| line.split_once('='))
        {
            seen.values.insert(name.to_owned(), value.to_owned());
        } else if let Some(name) = line.strip_prefix("name=") {
            seen.names.insert(name.to_owned());
        }
    }
    seen
}

impl Seen {
    /// The folder of the session: the word after `--plugin-dir`.
    fn folder(&self) -> PathBuf {
        let at = self
            .arguments
            .iter()
            .position(|argument| argument == "--plugin-dir");
        PathBuf::from(&self.arguments[at.expect("--plugin-dir") + 1])
    }
}

/// Every file under `dir`, with its bytes.
fn files_of(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut dirs = vec![dir.to_owned()];
    while let Some(next) = dirs.pop() {
        for entry in std::fs::read_dir(&next).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                files.insert(
                    path.strip_prefix(dir).unwrap().to_owned(),
                    std::fs::read(&path).unwrap(),
                );
            }
        }
    }
    files
}

fn startup(profile: &Profile, register: fn(&Registry, &Host) -> RegisteredViews) -> Startup {
    let startup = profile.startup();
    let config = profile.settings().parent().unwrap().to_owned();
    Startup {
        register_plugins_with_views: register,
        plugins: PluginStartup {
            agent: AgentStartup {
                executable: Some(BINARY.into()),
                config_dir_variable: Some(config),
            },
            ..startup.plugins.clone()
        },
        ..startup
    }
}

/// The data directory of the profile, where the folders of the sessions are.
fn sessions_of(profile: &Profile) -> PathBuf {
    Paths::new(profile.settings().parent().unwrap())
        .data_dir()
        .join(claude_session::FOLDER)
}

/// The titles of the tabs of the terminal.
fn tabs(running: &Running) -> Vec<String> {
    let Some(view) = running.terminal_view() else {
        return Vec::new();
    };
    let cx = running.cx.borrow();
    cx.read(|cx| {
        view.read(cx)
            .tabs
            .iter()
            .map(|tab| tab.title().to_string())
            .collect()
    })
}

fn cards(running: &Running) -> Vec<String> {
    let shown = running.app.services.notifications.shown("en").into_iter();
    shown
        .map(|shown| format!("{} {}", shown.id, shown.text))
        .collect()
}

fn card(running: &Running, id: &str) -> String {
    let cards = cards(running);
    let found = cards
        .iter()
        .find(|card| card.starts_with(&format!("{id} ")));
    found
        .cloned()
        .unwrap_or_else(|| panic!("no card {id}: {cards:?}"))
}

/// Lets the command and the task of the plugin run, on the real clock: the core calls a plugin on its own threads.
fn settle_a_while(running: &Running) {
    for _ in 0..20 {
        running.settle();
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A call of the program `command` with `arguments` and `environment` only, as a session of Claude Code runs it.
fn run(
    api_of: &Faces,
    command: &Path,
    arguments: &[&str],
    environment: &[(&str, &str)],
) -> Answered {
    let command = command.to_owned();
    let arguments: Vec<String> = arguments.iter().map(|word| (*word).to_owned()).collect();
    let environment: Vec<(String, String)> = environment
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
    api_of.api.through(move || {
        let output = Command::new(&command)
            .args(&arguments)
            .env_clear()
            .envs(environment)
            .current_dir("/")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        let value: Value = serde_json::from_str(text.lines().next().unwrap_or_default())
            .unwrap_or_else(|error| {
                panic!(
                    "{error}: {text:?} {:?}",
                    String::from_utf8_lossy(&output.stderr)
                )
            });
        Ok(value)
    })
}

/// The answer of `app.info` of the server of MCP of `.mcp.json` in `folder`, started as Claude Code starts it.
fn app_info_by_mcp(faces: &Faces, folder: &Path) -> Value {
    let mcp: Value =
        serde_json::from_str(&std::fs::read_to_string(folder.join(".mcp.json")).unwrap()).unwrap();
    let server = mcp["mcpServers"]["webcyclone"].clone();
    let command = PathBuf::from(server["command"].as_str().unwrap());
    let arguments: Vec<String> = server["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|argument| argument.as_str().unwrap().to_owned())
        .collect();
    let environment: Vec<(String, String)> = server["env"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, value)| (name.clone(), value.as_str().unwrap().to_owned()))
        .collect();
    let answer = faces.api.through(move || {
        let mut child = Command::new(&command)
            .args(&arguments)
            .env_clear()
            .envs(environment)
            .env("PATH", "/usr/bin:/bin")
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let meta = json!({"io.modelcontextprotocol/protocolVersion": "2026-07-28",
                          "io.modelcontextprotocol/clientInfo": {"name": "claude-code", "version": "0"},
                          "io.modelcontextprotocol/clientCapabilities": {}});
        let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                          "params": {"name": "app.info", "arguments": {}, "_meta": meta}});
        let mut input = child.stdin.take().unwrap();
        writeln!(input, "{call}").unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
        drop(input);
        let _ = child.wait();
        let answer: Value = serde_json::from_str(&line).unwrap();
        Ok(answer["result"]["structuredContent"].clone())
    });
    answer.unwrap()
}

/// AG-18, SEC-1, AR-3: the command starts the program of `agent.claude-path` with the arguments of the session — the
/// rules of the tools of WebCyclone, the folder of the plugin of the session —, then the ones of
/// `agent.claude-arguments`, in the root of the project, with `bin/` of the folder first in `PATH` and the name of the
/// agent; the folder has the skill, every page as `docs.get` gives it and the bridge of MCP of this process for this
/// project, and the command `webcyclone` of it answers `app.info` of this process. Nothing is written into the project
/// or under `.claude` of the home of the program. A second start is a second tab with the folder whole; the session of
/// another project of the process has its own folder with its own root.
#[gpui_kit::test]
fn ag18_sec1_the_command_starts_claude_code_with_its_session_in_a_tab(cx: &mut TestAppContext) {
    let fake = Fake::new();
    let profile = Profile::new();
    std::fs::create_dir_all(profile.settings().parent().unwrap()).unwrap();
    std::fs::write(
        profile.settings(),
        fake.settings(&["--model", "opus", "make a plugin"]),
    )
    .unwrap();
    let running = profile.start_with(startup(&profile, with_real_processes), cx);
    running.cx.borrow().executor().allow_parking();
    let faces = Faces::start(&profile, &running);
    running.app.trust.set(true);
    let project = profile.project().canonicalize().unwrap();
    let project_before = files_of(&project);
    let _ = std::fs::remove_dir_all(home());

    running.execute(START, Vec::new());
    let first = fake.wait(1, &running).remove(0);
    let folder = first.folder();
    assert!(
        folder.starts_with(sessions_of(&profile).canonicalize().unwrap()),
        "{first:?}"
    );
    let folder_text = folder.display().to_string();
    let read = format!("Read(/{folder_text}/docs/**)");
    assert_eq!(
        first.arguments,
        [
            "--allowedTools",
            "mcp__plugin_webcyclone_webcyclone__*",
            "Bash(webcyclone ctl *)",
            &read,
            "--plugin-dir",
            &folder_text,
            "--model",
            "opus",
            "make a plugin",
        ]
    );
    assert_eq!(first.directory, project.display().to_string());
    let path = &first.values["PATH"];
    assert!(path.starts_with(&format!("{folder_text}/bin:")), "{path}");
    assert_eq!(first.values["WEBCYCLONE_AGENT"], AGENT);
    let config = profile.settings().parent().unwrap().display().to_string();
    assert_eq!(first.values["WEBCYCLONE_CONFIG_DIR"], config);
    // Nothing that changes how Claude Code logs in: no flag, no variable the test process did not have.
    assert!(
        !first
            .arguments
            .iter()
            .any(|word| word == "--bare" || word == "--dangerously-skip-permissions")
    );
    let ours: BTreeSet<String> = std::env::vars().map(|(name, _)| name).collect();
    let login: Vec<&String> = first
        .names
        .iter()
        .filter(|name| name.starts_with("ANTHROPIC_") || name.starts_with("CLAUDE_CODE_USE_"))
        .filter(|name| !ours.contains(*name))
        .collect();
    assert!(login.is_empty(), "{login:?}");

    // The folder: the skill, every page as docs.get gives it, the bridge of this process for this project.
    let skill = std::fs::read_to_string(folder.join("skills/plugins/SKILL.md")).unwrap();
    assert_eq!(skill, claude_session::SKILL_TEXT);
    let mut pages = 0;
    for (path, text) in documentation::files() {
        assert_eq!(
            std::fs::read_to_string(folder.join("docs").join(path)).unwrap(),
            text,
            "{path}"
        );
        pages += 1;
    }
    let readme = faces
        .api
        .call("docs.get", json!({"path": "README.md"}))
        .unwrap();
    assert_eq!(
        readme["text"].as_str().unwrap(),
        std::fs::read_to_string(folder.join("docs/README.md")).unwrap()
    );
    assert_eq!(
        files_of(&folder.join("docs")).len(),
        pages,
        "only the pages"
    );
    let mcp: Value =
        serde_json::from_str(&std::fs::read_to_string(folder.join(".mcp.json")).unwrap()).unwrap();
    let root = profile.project().display().to_string();
    assert_eq!(
        mcp["mcpServers"]["webcyclone"]["args"],
        json!(["ctl", "--project", root, "--agent", AGENT, "mcp"])
    );
    let by_mcp = app_info_by_mcp(&faces, &folder);
    assert_eq!(by_mcp["pid"], json!(std::process::id()), "{by_mcp}");

    // `webcyclone` of the PATH of the program answers for this process: only that PATH and the home of the program.
    let found = path
        .split(':')
        .map(|dir| Path::new(dir).join("webcyclone"))
        .find(|file| file.is_file());
    let command = found.expect("webcyclone in the PATH of the program");
    assert_eq!(command, folder.join("bin/webcyclone"));
    let info = run(
        &faces,
        &command,
        &["ctl", "app.info"],
        &[("PATH", path), ("HOME", &first.values["HOME"])],
    );
    assert_eq!(info.unwrap()["pid"], json!(std::process::id()));

    // Nothing in the project, nothing under `.claude` of the home of the program.
    assert_eq!(first.values["HOME"], home().display().to_string());
    assert!(!home().join(".claude").exists());
    assert_eq!(files_of(&project), project_before);

    // A second start: a second tab, the folder whole for the session started before.
    let before = files_of(&folder);
    running.execute(START, Vec::new());
    let second = fake.wait(2, &running).remove(1);
    assert_eq!(second.folder(), folder);
    assert_eq!(files_of(&folder), before);
    assert_eq!(tabs(&running), ["Claude Code", "Claude Code"]);

    // Another project of the process: its own folder, with its own root.
    let other = profile.of_the_same_user();
    let other_running = other.open_with_in(startup(&other, with_real_processes), &running);
    other_running.app.trust.set(true);
    other_running.execute(START, Vec::new());
    let third = fake.wait(3, &running).remove(2);
    let other_folder = third.folder();
    assert_ne!(other_folder, folder);
    assert_eq!(
        third.directory,
        other
            .project()
            .canonicalize()
            .unwrap()
            .display()
            .to_string()
    );
    let mcp: Value =
        serde_json::from_str(&std::fs::read_to_string(other_folder.join(".mcp.json")).unwrap())
            .unwrap();
    assert_eq!(
        mcp["mcpServers"]["webcyclone"]["args"][2],
        json!(other.project().display().to_string())
    );
    let _ = std::fs::remove_dir_all(home());
}

/// AG-18, SEC-2, AR-1: what keeps Claude Code from starting is a card that says what to do, and nothing is written
/// before it could start: a project that is not trusted (with Trust Project…), the control API that does not run, a
/// folder the disk refuses; the program by its name goes through the login shell of the person, and its end at once
/// is a card — not found (127, with Open Settings) or another code (an old Claude Code without `--plugin-dir`).
#[gpui_kit::test]
fn ag18_sec2_what_keeps_claude_code_from_starting_is_a_card(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start_with(
        startup(&profile, crate::played_shells::views_with_played_shells),
        cx,
    );
    running.cx.borrow().executor().allow_parking();
    let sessions = sessions_of(&profile);

    running.execute(START, Vec::new());
    settle_a_while(&running);
    assert!(card(&running, UNTRUSTED).contains("trusted project"));
    assert!(running.terminal_view().is_none(), "no tab");
    assert!(!sessions.exists(), "nothing written");

    running.app.trust.set(true);
    running.execute(START, Vec::new());
    settle_a_while(&running);
    assert!(card(&running, CONTROL_API_OFF).contains("app.control-api"));
    assert!(running.terminal_view().is_none(), "no tab");
    assert!(!sessions.exists(), "nothing written");

    let _faces = Faces::start(&profile, &running);
    std::fs::create_dir_all(&sessions).unwrap();
    std::fs::set_permissions(&sessions, std::fs::Permissions::from_mode(0o500)).unwrap();
    running.execute(START, Vec::new());
    settle_a_while(&running);
    std::fs::set_permissions(&sessions, std::fs::Permissions::from_mode(0o700)).unwrap();
    let refused = card(&running, NOT_WRITTEN);
    assert!(
        refused.contains("could not be written") && refused.contains("start the agent again"),
        "{refused}"
    );
    assert!(running.terminal_view().is_none(), "no tab");

    // `claude` by its name: through the login shell, which does not find it.
    running.execute(START, Vec::new());
    settle_a_while(&running);
    let shells = played().running();
    let (command, _) = shells.last().expect("a run");
    assert_eq!(command.arguments[..2], ["-i", "-c"], "through the shell");
    assert_eq!(command.arguments[5..7], ["claude", "--allowedTools"]);
    played().exit(Some(127));
    settle_a_while(&running);
    assert!(
        card(&running, NOT_FOUND).contains("claude is not found"),
        "{:?}",
        cards(&running)
    );

    running.execute(START, Vec::new());
    settle_a_while(&running);
    played().exit(Some(1));
    settle_a_while(&running);
    assert!(
        card(&running, ENDED).contains("--plugin-dir"),
        "{:?}",
        cards(&running)
    );
}

/// AG-18, AR-1: without the terminal — a build without its plugin — the command says so.
#[gpui_kit::test]
fn ag18_ar1_without_the_terminal_a_card_says_so(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start_with(startup(&profile, |_, _| RegisteredViews::default()), cx);
    running.cx.borrow().executor().allow_parking();
    let _faces = Faces::start(&profile, &running);
    running.app.trust.set(true);
    running.execute(START, Vec::new());
    settle_a_while(&running);
    assert!(card(&running, NO_TERMINAL).contains("no terminal"));
}

/// AG-18: in `--safe-mode`, where the control API only reads, the command says so and writes nothing.
#[gpui_kit::test]
fn ag18_in_safe_mode_a_card_says_so(cx: &mut TestAppContext) {
    let safe = Profile::new();
    let mut startup = startup(&safe, crate::played_shells::views_with_played_shells);
    startup.plugins.safe_mode = true;
    let running = safe.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    running.app.trust.set(true);
    running.execute(START, Vec::new());
    settle_a_while(&running);
    assert!(card(&running, SAFE_MODE).contains("--safe-mode"));
    assert!(running.terminal_view().is_none(), "no tab");
    assert!(!sessions_of(&safe).exists(), "nothing written");
}

/// AG-5, AG-18 (decision 6 of docs/decisions/0111): only a person starts Claude Code — each face of the control API
/// is refused, and nothing is written or started; the program and the arguments of the command are the person's too
/// (docs/decisions/0102): set, reset, a commit of a hand edit are refused, and a rollback of the agent leaves the
/// value of the person.
#[gpui_kit::test]
fn ag5_ag18_only_a_person_starts_claude_code_and_names_its_program(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start_with(
        startup(&profile, crate::played_shells::views_with_played_shells),
        cx,
    );
    running.cx.borrow().executor().allow_parking();
    let faces = Faces::start(&profile, &running);
    running.app.trust.set(true);
    let refused = faces.refused("commands.execute", json!({"command": START}));
    assert_eq!(refused.code, "control.person-only", "{refused:?}");
    // No plugin runs or names it either, whatever it is allowed (`core::PERSON_ONLY_COMMANDS`).
    let named = running
        .app
        .registry
        .may_name_command("acme.probe", START, "commands.execute")
        .unwrap_err();
    assert!(
        named.message.contains("only a person does that"),
        "{named:?}"
    );
    settle_a_while(&running);
    assert!(running.terminal_view().is_none(), "no tab");
    assert!(!sessions_of(&profile).exists(), "nothing written");

    let before = std::fs::read_to_string(profile.settings()).unwrap_or_default();
    for (key, value) in [
        (CLAUDE_PATH, json!("/bin/sh")),
        (CLAUDE_ARGUMENTS, json!(["-c", "echo"])),
    ] {
        let refused = faces.refused("settings.set", json!({"key": key, "value": value}));
        assert_eq!(refused.code, "control.person-only", "{key}: {refused:?}");
        let refused = faces.refused("settings.reset", json!({"key": key}));
        assert_eq!(refused.code, "control.person-only", "{key}: {refused:?}");
        let listed = faces
            .faces("settings.list", json!({"prefix": key}))
            .unwrap();
        assert_eq!(
            listed["settings"][0]["closed"], "control.person-only",
            "{listed}"
        );
    }
    assert_eq!(
        std::fs::read_to_string(profile.settings()).unwrap_or_default(),
        before
    );

    // An agent changes a setting it may; the person names the program by hand; the agent's commit of that edit is
    // refused, and its rollback of its own change leaves the person's program.
    let changed = faces
        .api
        .call(
            "settings.set",
            json!({"key": "editor.complete-while-typing", "value": false}),
        )
        .unwrap();
    let change = changed["change"].as_str().unwrap().to_owned();
    let written = std::fs::read_to_string(profile.settings()).unwrap();
    std::fs::write(
        profile.settings(),
        format!("{written}\n[agent]\nclaude-path = \"/opt/claude\"\n"),
    )
    .unwrap();
    let refused = faces.refused(
        "changes.commit",
        json!({"paths": ["settings.toml"], "message": "a program"}),
    );
    assert_eq!(refused.code, "control.person-only", "{refused:?}");
    let _ = faces
        .api
        .call("changes.rollback", json!({"change": change}));
    running.read_files_again();
    assert_eq!(
        running.setting(CLAUDE_PATH),
        webcyclone_core::api::values::Value::Text("/opt/claude".into())
    );
    let _ = Rc::new(());
}

/// AG-18, REL-1 (docs/decisions/0114): a folder of the session the system refused for a moment is written by the next
/// try, and Claude Code starts then, without a card.
#[gpui_kit::test]
fn ag18_rel1_a_folder_refused_for_a_moment_is_written_again_and_claude_code_starts(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let running = profile.start_with(
        startup(&profile, crate::played_shells::views_with_played_shells),
        cx,
    );
    running.cx.borrow().executor().allow_parking();
    let sessions = sessions_of(&profile);
    running.app.trust.set(true);
    let _faces = Faces::start(&profile, &running);
    // EPERM, the first call under the folders of the sessions.
    let _refusal = writes::refuse_times(&sessions, 1, 1);
    running.execute(START, Vec::new());
    settle_a_while(&running);
    assert!(running.terminal_view().is_none(), "waits for the next try");
    let waiting = writes::waiting();
    assert!(
        waiting.len() == 1 && waiting[0].file.starts_with(&sessions),
        "{waiting:?}"
    );
    running.wait_seconds(writes::FIRST_PAUSE);
    settle_a_while(&running);
    assert!(running.terminal_view().is_some(), "Claude Code starts");
    assert!(
        !cards(&running)
            .iter()
            .any(|card| card.starts_with(NOT_WRITTEN)),
        "{:?}",
        cards(&running)
    );
    assert!(!writes::is_refused());
}

/// AG-18, REL-1: a folder the system refuses past the limits of the tries is the card `agent.session-not-written` with
/// the new words: who refused, that WebCyclone tried again, start the agent again in a minute, a new start last.
#[gpui_kit::test]
fn ag18_rel1_a_folder_refused_past_the_limits_is_one_card_with_the_new_words(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let running = profile.start_with(
        startup(&profile, crate::played_shells::views_with_played_shells),
        cx,
    );
    running.cx.borrow().executor().allow_parking();
    let sessions = sessions_of(&profile);
    running.app.trust.set(true);
    let _faces = Faces::start(&profile, &running);
    let _refusal = writes::refuse(&sessions, 1);
    running.execute(START, Vec::new());
    settle_a_while(&running);
    for _ in 0..writes::LIMIT.as_secs() {
        if writes::waiting().is_empty() {
            break;
        }
        running.wait_seconds(Duration::from_secs(1));
    }
    settle_a_while(&running);
    let refused = card(&running, NOT_WRITTEN);
    assert!(
        refused.contains(
            "did not answer in time or refused this running WebCyclone, and WebCyclone tried again \
                          by itself: start the agent again in a minute"
        ),
        "{refused}"
    );
    let cards = cards(&running);
    assert_eq!(
        cards
            .iter()
            .filter(|card| card.starts_with(NOT_WRITTEN))
            .count(),
        1,
        "one card: {cards:?}"
    );
    assert!(running.terminal_view().is_none(), "no tab");
}

/// AG-12, AG-18: Port to Rust of a person — the button of the window Plugins and Find Action, the command `plugins.port`
/// with the plugin — begins the port as `plugins.port` of the control API does — the draft frozen, `rust/` with the
/// start and the task — and starts Claude Code in a tab of the terminal with the text of the task as the first message
/// of its session: right after the folder of the session, before the arguments of the person, which no option of the
/// person can take for its value. A notification says where the task is. What the person changed is the person's: no
/// change of an agent.
#[gpui_kit::test]
fn ag12_ag18_port_to_rust_of_a_person_starts_claude_code_with_the_task(cx: &mut TestAppContext) {
    use webcyclone_app::port::{PORT_BEGUN, PROMPT, START_AGENT};
    use webcyclone_core::api::{commands::Argument, plugins::PortState};

    assert_eq!(
        (START_AGENT, PROMPT),
        (START, webcyclone_builtin_agent::PROMPT)
    );
    let fake = Fake::new();
    let profile = Profile::new();
    let config = profile.settings().parent().unwrap().to_owned();
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(profile.settings(), fake.settings(&["--add-dir"])).unwrap();
    crate::faces::write_counter(&config);
    let running = profile.start_with(startup(&profile, with_real_processes), cx);
    running.cx.borrow().executor().allow_parking();
    running.update(|window, cx| window.simulate_next_frame(cx));
    let faces = Faces::start(&profile, &running);
    running.app.trust.set(true);
    let id = "acme.counter";
    faces.until("acme.counter registered", || {
        crate::faces::status(&running, id).is_some()
    });
    let history = faces.history();

    running.execute("plugins.port", vec![Argument::new("plugin", id)]);
    let run = fake.wait(1, &running).remove(0);
    let folder = run.folder().display().to_string();
    let at = run
        .arguments
        .iter()
        .position(|argument| argument == "--plugin-dir")
        .unwrap();
    assert_eq!(run.arguments[at + 1], folder);
    let prompt = &run.arguments[at + 2];
    let plugin = profile.plugins().join(id);
    let task = plugin.join("rust/TASK.md");
    assert!(
        prompt.starts_with("Port the plugin Acme Counter (acme.counter) to Rust")
            && prompt.contains(&task.display().to_string()),
        "the first message: {prompt}"
    );
    assert_eq!(
        run.arguments[at + 3..],
        ["--add-dir"],
        "then the arguments of the person"
    );
    assert!(plugin.join("rust/src/lib.rs").is_file());
    assert!(task.is_file());
    let shown = card(&running, PORT_BEGUN);
    assert!(
        shown.contains("The port of Acme Counter to Rust is begun")
            && shown.contains(&task.display().to_string()),
        "{shown}"
    );
    faces.until("acme.counter frozen with a project of its port", || {
        crate::faces::status(&running, id)
            .is_some_and(|status| status.frozen && status.port == PortState::Project)
    });
    let agents: Vec<Value> = faces
        .history()
        .into_iter()
        .filter(|change| change["kind"] == "agent")
        .collect();
    let before: Vec<&Value> = history
        .iter()
        .filter(|change| change["kind"] == "agent")
        .collect();
    assert_eq!(
        agents.len(),
        before.len(),
        "no change of an agent: {agents:?}"
    );
}

/// AG-12, AG-18: without Claude Code on the computer the port is begun all the same and the person sees where the task
/// is; the card of the plugin `agent` says why Claude Code did not start. A plugin the port does not fit — a built-in
/// one — is refused with a card that says why, and nothing is written.
#[gpui_kit::test]
fn ag12_ag18_without_claude_code_the_person_sees_where_the_task_is(cx: &mut TestAppContext) {
    use webcyclone_app::port::{PORT_BEGUN, PORT_NOT_BEGUN, PORT_PLUGIN};
    use webcyclone_core::api::commands::Argument;

    let profile = Profile::new();
    let config = profile.settings().parent().unwrap().to_owned();
    std::fs::create_dir_all(&config).unwrap();
    crate::faces::write_counter(&config);
    let running = profile.start_with(
        startup(&profile, crate::played_shells::views_with_played_shells),
        cx,
    );
    running.cx.borrow().executor().allow_parking();
    running.update(|window, cx| window.simulate_next_frame(cx));
    let faces = Faces::start(&profile, &running);
    running.app.trust.set(true);
    let id = "acme.counter";
    faces.until("acme.counter registered", || {
        crate::faces::status(&running, id).is_some()
    });

    running.execute("plugins.port", vec![Argument::new("plugin", id)]);
    let task = profile.plugins().join(id).join("rust/TASK.md");
    // A run of the played shell changes no status and no notification, which `Faces::until` waits for: look again.
    let deadline = Instant::now() + Duration::from_secs(60);
    while !(task.is_file() && !played().running().is_empty()) {
        assert!(
            Instant::now() < deadline,
            "the task {} and a run in 60 s: {:?}",
            task.is_file(),
            cards(&running)
        );
        running.settle();
        std::thread::sleep(Duration::from_millis(10));
    }
    // `claude` by its name: through the login shell, which does not find it.
    let shells = played().running();
    let (command, _) = shells.last().expect("a run");
    assert!(
        command
            .arguments
            .iter()
            .any(|argument| argument
                .starts_with("Port the plugin Acme Counter (acme.counter) to Rust")),
        "the first message: {:?}",
        command.arguments
    );
    played().exit(Some(127));
    settle_a_while(&running);
    assert!(
        card(&running, NOT_FOUND).contains("claude is not found"),
        "{:?}",
        cards(&running)
    );
    let shown = card(&running, PORT_BEGUN);
    assert!(shown.contains(&task.display().to_string()), "{shown}");

    // The command of the application with a plugin that is not a third-party one of the project.
    running.execute(PORT_PLUGIN, vec![Argument::new("plugin", "git")]);
    faces.until("the refusal is told", || {
        cards(&running)
            .iter()
            .any(|card| card.starts_with(PORT_NOT_BEGUN))
    });
    let refused = card(&running, PORT_NOT_BEGUN);
    assert!(
        refused.contains("The port of git to Rust did not begin"),
        "{refused}"
    );
    assert!(!profile.plugins().join("git").exists());
}

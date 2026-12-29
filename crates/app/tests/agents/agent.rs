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

use serde_json::{Value, json};
use webcyclone_app::{AgentStartup, register_builtin_views};
use webcyclone_builtin_agent::{
    AGENT, CLAUDE_ARGUMENTS, CLAUDE_PATH, CONTROL_API_OFF, ENDED, NO_TERMINAL, NOT_FOUND,
    NOT_WRITTEN, OPEN, REFERENCE, SAFE_MODE, SHARE_SELECTION, START, UNTRUSTED,
};
use webcyclone_control_api::{claude_session, documentation};
use webcyclone_core::{
    Paths, Registry,
    api::{
        BoxFuture, Host,
        commands::{Argument, Commands as _},
        errors::ApiError,
        processes::{
            EnvironmentVariable, ForegroundGroup, ProcessCommand, ProcessOutput, Processes,
            TerminalSize,
        },
        settings::Settings as _,
        values::Value as CommandValue,
    },
    writes,
};
use webcyclone_ui::projects::desk::{Directory, Person, cards as cards_of};
use webcyclone_view_api::NativeViews;

use crate::agents::{
    control_calls::Answered,
    faces::Faces,
    played::played,
    support::{Clock, Profile, Running, Starting},
    together::{Together, root},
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

fn with_real_processes(registry: &Registry, host: &Host) -> Registered {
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
        self.wait_as(count, || running.settle(), || running.messages())
    }

    /// The same with the windows of the test: `settle` gives them turns, `messages` says what they show.
    fn wait_as(
        &self,
        count: usize,
        settle: impl Fn(),
        messages: impl Fn() -> Vec<String>,
    ) -> Vec<Seen> {
        let runs = self.dir.path().join("runs");
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            settle();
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
                messages()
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

type Registered = (Vec<NativeViews>, Vec<ApiError>);

fn startup(profile: &Profile, register: fn(&Registry, &Host) -> Registered) -> Starting {
    let mut startup = profile.startup();
    startup.window.register_plugins_with_views = register;
    startup.plugins.agent = AgentStartup {
        executable: Some(BINARY.into()),
        config_dir_variable: Some(profile.settings().parent().unwrap().to_owned()),
    };
    startup
}

/// The built-in plugins with views of this build, the shells of the terminal played.
fn with_played_shells(registry: &Registry, host: &Host) -> Registered {
    let host = Host {
        processes: Arc::new(played()),
        ..host.clone()
    };
    register_builtin_views(registry, &host)
}

/// The data directory of the profile, where the folders of the sessions are.
fn sessions_of(profile: &Profile) -> PathBuf {
    Paths::new(profile.settings().parent().unwrap())
        .data_dir()
        .join(claude_session::FOLDER)
}

/// The titles of the tabs of the terminal.
fn tabs(running: &Running) -> Vec<String> {
    running.terminal_tabs()
}

fn cards(running: &Running) -> Vec<String> {
    let shown = running.app.services.notifications.shown("en").into_iter();
    shown
        .map(|shown| format!("{} {}", shown.id, shown.text))
        .collect()
}

fn card(running: &Running, id: &str) -> String {
    let shown = |running: &Running| {
        let mut cards = cards(running).into_iter();
        cards.find(|card| card.starts_with(&format!("{id} ")))
    };
    running.until(&format!("the card {id}"), |running| {
        shown(running).is_some()
    });
    shown(running).expect("it was there")
}

/// Lets the command and the task of the plugin run, on the real clock: the core calls a plugin on its own threads.
fn settle_a_while(running: &Running) {
    for _ in 0..20 {
        running.frame();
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
#[test]
fn ag18_sec1_the_command_starts_claude_code_with_its_session_in_a_tab() {
    let fake = Fake::new();
    let profile = Profile::new();
    std::fs::create_dir_all(profile.settings().parent().unwrap()).unwrap();
    std::fs::write(
        profile.settings(),
        fake.settings(&["--model", "opus", "make a plugin"]),
    )
    .unwrap();
    let running = profile.start_with(startup(&profile, with_real_processes));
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

    let _ = std::fs::remove_dir_all(home());
}

/// AG-18, UI-8: another project of the process has a session of its own: the program runs in its directory, and the
/// bridge of its folder names its root — so what the agent of one session asks for is done in the window of that project.
#[test]
fn ag18_ui8_the_session_of_another_project_has_its_own_folder_and_root() {
    let fake = Fake::new();
    let person = Person::new().settings(&fake.settings(&[]));
    let [a, b] = ["a", "b"].map(|name| Directory::new(name).file("f.ts", "let a;\n"));
    let config = person.paths().settings().parent().unwrap().to_owned();
    let together = Together::start_with(&person, Some(&a), |startup| {
        startup.making.with_views = with_real_processes;
        startup.plugins.agent = AgentStartup {
            executable: Some(BINARY.into()),
            config_dir_variable: Some(config),
        };
    });
    together.open(&b);
    let mut folders = Vec::new();
    for (count, project) in [(1, &a), (2, &b)] {
        let app = together.app(project);
        app.trust.set(true);
        let key = together.desk().key_of(project.root());
        together.desk().focus(&key);
        app.runner.execute(START.into(), Vec::new()).unwrap();
        let messages = || {
            let desk = together.desk();
            let cards = desk.windows.iter().map(|window| cards_of(&window.rt));
            cards
                .flatten()
                .map(|error| format!("{error:?}"))
                .collect::<Vec<_>>()
        };
        let session = fake
            .wait_as(count, || together.settle(), messages)
            .remove(count - 1);
        assert_eq!(session.directory, root(project));
        let mcp = std::fs::read_to_string(session.folder().join(".mcp.json")).unwrap();
        let mcp: Value = serde_json::from_str(&mcp).unwrap();
        assert_eq!(
            mcp["mcpServers"]["webcyclone"]["args"],
            json!(["ctl", "--project", root(project), "--agent", AGENT, "mcp"])
        );
        folders.push(session.folder());
    }
    assert_ne!(folders[0], folders[1]);
    // Quitting asks about a program that still runs in the terminal: the sessions end first.
    together.until("the sessions end", |_| {
        let apps = [&a, &b].map(|project| together.app(project));
        apps.iter().all(|app| app.own.leaving.is_empty())
    });
    let _ = std::fs::remove_dir_all(home());
}

/// L38, LG-140: the person asks for a session in a new worktree and names the branch. Git makes the tree, it opens as a project
/// of its own, and Claude Code starts there once the person trusts it; the project it was asked in has none.
#[cfg(feature = "builtin-git")]
#[test]
fn l38_lg140_a_session_begins_in_a_new_worktree() {
    use webcyclone_builtin_agent::START_IN_WORKTREE;
    let fake = Fake::new();
    let person = Person::new().settings(&fake.settings(&[]));
    let shop = Directory::new("shop").file("f.ts", "let a;\n");
    let git = |arguments: &[&str]| {
        let output = Command::new("/usr/bin/git")
            .args([
                "-c",
                "user.name=Tester",
                "-c",
                "user.email=tester@example.org",
            ])
            .args(arguments)
            .current_dir(shop.root())
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(output.status.success(), "git {arguments:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "first"]);
    let config = person.paths().settings().parent().unwrap().to_owned();
    let together = Together::start_with(&person, Some(&shop), |startup| {
        startup.making.with_views = with_real_processes;
        startup.plugins.agent = AgentStartup {
            executable: Some(BINARY.into()),
            config_dir_variable: Some(config),
        };
    });
    let app = together.app(&shop);
    app.trust.set(true);
    together.until("the repository", |_| {
        let items = app.services.status_items.items("en").into_iter();
        items.map(|item| item.id).any(|id| id == "git.branch")
    });
    let ran = app
        .runner
        .execute_by_person(START_IN_WORKTREE.into(), Vec::new());
    ran.unwrap();
    // The branch, then the directory, which is offered.
    for typed in ["card", ""] {
        let is_asked = |together: &Together| {
            let mut desk = together.desk();
            let open = &desk.front().rt.state.palettes.open;
            open.as_ref()
                .is_some_and(|open| open.query.text.is_empty() == !typed.is_empty())
        };
        together.until("the field", is_asked);
        let mut desk = together.desk();
        let rt = &mut desk.front().rt;
        webcyclone_ui::testing::type_text(rt, typed);
        webcyclone_ui::testing::press_keys(rt, "enter");
    }
    together.until("the project of the tree", |together| {
        together.desk().titles().len() == 2
    });
    let trees = git(&["worktree", "list", "--porcelain"]);
    let mut of_the_tree = trees
        .lines()
        .filter_map(|line| line.strip_prefix("worktree "));
    let tree = of_the_tree.next_back().unwrap().to_owned();
    assert!(tree.ends_with(".worktrees/card"), "{trees}");
    // It is not trusted yet: nothing has started.
    let of_the_window = |together: &Together| {
        let desk = together.desk();
        let mut projects = desk
            .windows
            .iter()
            .filter_map(|window| window.rt.state.project.clone());
        projects.find(|project| {
            project
                .root
                .canonicalize()
                .is_ok_and(|root| root == Path::new(&tree))
        })
    };
    together.until("the card", |together| {
        of_the_window(together).is_some_and(|project| {
            let shown = project.services.notifications.shown("en").into_iter();
            shown.map(|shown| shown.id).any(|id| id == UNTRUSTED)
        })
    });
    let runs = std::fs::read_dir(fake.dir.path().join("runs")).unwrap();
    assert_eq!(runs.count(), 0, "nothing has started");
    let project = of_the_window(&together).unwrap();
    project.trust.set(true);
    let session = fake.wait_as(1, || together.settle(), Vec::new).remove(0);
    assert_eq!(session.directory, tree);
    together.until("the session ends", |_| project.own.leaving.is_empty());
    let _ = std::fs::remove_dir_all(home());
}

/// AG-18, SEC-2, AR-1: what keeps Claude Code from starting is a card that says what to do, and nothing is written
/// before it could start: a project that is not trusted (with Trust Project…), the control API that does not run, a
/// folder the disk refuses; the program by its name goes through the login shell of the person, and its end at once
/// is a card — not found (127, with Open Settings) or another code (an old Claude Code without `--plugin-dir`).
#[test]
fn ag18_sec2_what_keeps_claude_code_from_starting_is_a_card() {
    let profile = Profile::new();
    let running = profile.start_with(startup(&profile, with_played_shells));
    let sessions = sessions_of(&profile);

    running.execute(START, Vec::new());
    assert!(card(&running, UNTRUSTED).contains("trusted project"));
    assert!(tabs(&running).is_empty(), "no tab");
    assert!(!sessions.exists(), "nothing written");

    running.app.trust.set(true);
    running.execute(START, Vec::new());
    assert!(card(&running, CONTROL_API_OFF).contains("app.control-api"));
    assert!(tabs(&running).is_empty(), "no tab");
    assert!(!sessions.exists(), "nothing written");

    let _faces = Faces::start(&profile, &running);
    std::fs::create_dir_all(&sessions).unwrap();
    std::fs::set_permissions(&sessions, std::fs::Permissions::from_mode(0o500)).unwrap();
    running.execute(START, Vec::new());
    let refused = card(&running, NOT_WRITTEN);
    std::fs::set_permissions(&sessions, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(
        refused.contains("could not be written") && refused.contains("start the agent again"),
        "{refused}"
    );
    assert!(tabs(&running).is_empty(), "no tab");

    // `claude` by its name: through the login shell, which does not find it.
    running.execute(START, Vec::new());
    running.until("a run in the terminal", |_| !played().running().is_empty());
    let shells = played().running();
    let (command, _) = shells.last().expect("a run");
    assert_eq!(command.arguments[..2], ["-i", "-c"], "through the shell");
    assert_eq!(command.arguments[5..7], ["claude", "--allowedTools"]);
    played().exit(Some(127));
    assert!(
        card(&running, NOT_FOUND).contains("claude is not found"),
        "{:?}",
        cards(&running)
    );

    running.execute(START, Vec::new());
    running.until("a run in the terminal", |_| !played().running().is_empty());
    played().exit(Some(1));
    assert!(
        card(&running, ENDED).contains("--plugin-dir"),
        "{:?}",
        cards(&running)
    );
}

/// AG-18, AR-1: without the terminal — a build without its plugin — the command says so.
#[test]
fn ag18_ar1_without_the_terminal_a_card_says_so() {
    let profile = Profile::new();
    let running = profile.start_with(startup(&profile, |_, _| (Vec::new(), Vec::new())));
    let _faces = Faces::start(&profile, &running);
    running.app.trust.set(true);
    running.execute(START, Vec::new());
    assert!(card(&running, NO_TERMINAL).contains("no terminal"));
}

/// AG-18: in `--safe-mode`, where the control API only reads, the command says so and writes nothing.
#[test]
fn ag18_in_safe_mode_a_card_says_so() {
    let safe = Profile::new();
    let mut startup = startup(&safe, with_played_shells);
    startup.plugins.safe_mode = true;
    let running = safe.start_with(startup);
    running.app.trust.set(true);
    running.execute(START, Vec::new());
    assert!(card(&running, SAFE_MODE).contains("--safe-mode"));
    assert!(tabs(&running).is_empty(), "no tab");
    assert!(!sessions_of(&safe).exists(), "nothing written");
}

/// AG-5, AG-18 (decision 6 of docs/decisions/0111): only a person starts Claude Code — each face of the control API
/// is refused, and nothing is written or started; the program and the arguments of the command are the person's too
/// (docs/decisions/0102): set, reset, a commit of a hand edit are refused, and a rollback of the agent leaves the
/// value of the person.
#[test]
fn ag5_ag18_only_a_person_starts_claude_code_and_names_its_program() {
    let profile = Profile::new();
    let running = profile.start_with(startup(&profile, with_played_shells));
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
    assert!(tabs(&running).is_empty(), "no tab");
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
            json!({"key": "terminal.option-as-meta", "value": true}),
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
#[test]
fn ag18_rel1_a_folder_refused_for_a_moment_is_written_again_and_claude_code_starts() {
    let profile = Profile::new();
    let mut startup = startup(&profile, with_played_shells);
    let clock = Clock::new();
    startup.window.runtime = Some(clock.clone());
    let running = profile.start_with(startup);
    let sessions = sessions_of(&profile);
    running.app.trust.set(true);
    let _faces = Faces::start(&profile, &running);
    // EPERM, the first call under the folders of the sessions.
    let _refusal = writes::refuse_times(&sessions, 1, 1);
    running.execute(START, Vec::new());
    running.until("a write that waits", |_| !writes::waiting().is_empty());
    assert!(tabs(&running).is_empty(), "waits for the next try");
    let waiting = writes::waiting();
    assert!(
        waiting.len() == 1 && waiting[0].file.starts_with(&sessions),
        "{waiting:?}"
    );
    clock.wait(writes::FIRST_PAUSE);
    running.until("Claude Code starts", |running| !tabs(running).is_empty());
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
#[test]
fn ag18_rel1_a_folder_refused_past_the_limits_is_one_card_with_the_new_words() {
    let profile = Profile::new();
    let mut startup = startup(&profile, with_played_shells);
    let clock = Clock::new();
    startup.window.runtime = Some(clock.clone());
    let running = profile.start_with(startup);
    let sessions = sessions_of(&profile);
    running.app.trust.set(true);
    let _faces = Faces::start(&profile, &running);
    let _refusal = writes::refuse(&sessions, 1);
    running.execute(START, Vec::new());
    running.until("a write that waits", |_| !writes::waiting().is_empty());
    // Seconds of the clock until the tries end.
    running.until("the end of the tries", |_| {
        clock.wait(Duration::from_secs(1));
        writes::waiting().is_empty()
    });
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
    assert!(tabs(&running).is_empty(), "no tab");
}

/// AG-12, AG-18: Port to Rust of a person — the button of the window Plugins and Find Action, the command `plugins.port`
/// with the plugin — begins the port as `plugins.port` of the control API does — the draft frozen, `rust/` with the
/// start and the task — and starts Claude Code in a tab of the terminal with the text of the task as the first message
/// of its session: right after the folder of the session, before the arguments of the person, which no option of the
/// person can take for its value. A notification says where the task is. What the person changed is the person's: no
/// change of an agent.
#[test]
fn ag12_ag18_port_to_rust_of_a_person_starts_claude_code_with_the_task() {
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
    crate::agents::faces::write_counter(&config);
    let running = profile.start_with(startup(&profile, with_real_processes));
    let faces = Faces::start(&profile, &running);
    running.app.trust.set(true);
    let id = "acme.counter";
    faces.until("acme.counter registered", || {
        crate::agents::faces::status(&running, id).is_some()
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
        crate::agents::faces::status(&running, id)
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
#[test]
fn ag12_ag18_without_claude_code_the_person_sees_where_the_task_is() {
    use webcyclone_app::port::{PORT_BEGUN, PORT_NOT_BEGUN, PORT_PLUGIN};
    use webcyclone_core::api::commands::Argument;

    let profile = Profile::new();
    let config = profile.settings().parent().unwrap().to_owned();
    std::fs::create_dir_all(&config).unwrap();
    crate::agents::faces::write_counter(&config);
    let running = profile.start_with(startup(&profile, with_played_shells));
    let faces = Faces::start(&profile, &running);
    running.app.trust.set(true);
    let id = "acme.counter";
    faces.until("acme.counter registered", || {
        crate::agents::faces::status(&running, id).is_some()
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

/// The code that the person is at in the tests of L10.
const CODE: &str = "let a;\nlet sum = 1;\nlet c;\n";

/// Claude Code runs in a tab, played, and the person is at `src/sum.ts`.
fn at_the_code(profile: &Rc<Profile>) -> Running {
    let project = profile.project();
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(project.join("src/sum.ts"), CODE).unwrap();
    std::fs::write(project.join(".env"), "TOKEN=1\n").unwrap();
    let running = profile.start_with(startup(profile, with_played_shells));
    running.app.trust.set(true);
    running
}

fn commands_run(running: &Running) -> usize {
    settle_a_while(running);
    played().running().len()
}

/// L10, LG-132: ⌘Esc and the button go to the Claude Code that runs, and start one when none does.
#[test]
fn l10_lg132_the_key_goes_to_the_claude_code_that_runs() {
    let profile = Profile::new();
    let running = at_the_code(&profile);
    let _faces = Faces::start(&profile, &running);
    running.execute_by_person(OPEN, Vec::new());
    running.until("Claude Code starts", |running| {
        tabs(running) == ["Claude Code"]
    });
    assert_eq!(commands_run(&running), 1);
    running.execute_by_person("terminal.new-tab", Vec::new());
    // The tab is there before its shell is: on a busy machine the shell comes a while later.
    running.until("a shell beside it", |running| {
        tabs(running).len() == 2 && played().running().len() == 2
    });
    running.execute_by_person(OPEN, Vec::new());
    assert_eq!(commands_run(&running), 2, "none is started");
    // What is written now goes to Claude Code, whose tab is in front, and not to the shell.
    running.open_file("src/sum.ts");
    running.execute_by_person(REFERENCE, Vec::new());
    settle_a_while(&running);
    assert_eq!(played().typed(), "", "the shell was started last");
    // Of two of them it is the one that was started last.
    running.execute_by_person(START, Vec::new());
    running.until("another Claude Code", |running| tabs(running).len() == 3);
    running.open_file("src/sum.ts");
    running.execute_by_person(REFERENCE, Vec::new());
    running.until("the reference", |_| {
        played().typed().contains("@src/sum.ts")
    });
}

/// L10, LG-134: the file and the selected lines stand in the prompt; nothing is sent. Without Claude Code it is started.
#[test]
fn l10_lg134_a_reference_goes_into_the_prompt() {
    let profile = Profile::new();
    let running = at_the_code(&profile);
    let _faces = Faces::start(&profile, &running);
    running.open_file("src/sum.ts");
    running.execute_by_person(REFERENCE, Vec::new());
    running.until("Claude Code starts", |running| {
        tabs(running) == ["Claude Code"]
    });
    assert_eq!(commands_run(&running), 1);
    assert_eq!(played().typed(), "");

    let of = |text: &str| CODE.find(text).unwrap();
    running.select(of("let sum")..of("let c"));
    running.execute_by_person(REFERENCE, Vec::new());
    running.until("the line", |_| played().typed() == "@src/sum.ts#L2 ");
    running.select(0..of(" c;"));
    running.execute_by_person(REFERENCE, Vec::new());
    running.until("the lines", |_| {
        played().typed() == "@src/sum.ts#L2 @src/sum.ts#L1-3 "
    });

    // A line break would send it: the terminal takes one line only.
    let typed = played().typed();
    for run in 0..8 {
        let arguments = vec![
            Argument::new("run", CommandValue::Integer(run)),
            Argument::new("text", "ls\n".to_owned()),
        ];
        let runner = &running.app.runner;
        let _ = runner.execute_by_person("terminal.type-into-run".into(), arguments);
    }
    settle_a_while(&running);
    assert_eq!(played().typed(), typed);
}

/// What the person says to Claude Code in [`heard`].
const MESSAGE: &str = "Fix the sum\nin src/sum.ts";

/// What Claude Code hears with a message of the person.
fn heard(faces: &Faces, profile: &Profile) -> String {
    let event = json!({ "prompt": MESSAGE });
    heard_of(faces, profile, "UserPromptSubmit", event)
}

/// What the hook of the folder of the session prints, run by `sh` as Claude Code does.
fn heard_of(faces: &Faces, profile: &Profile, hook: &str, mut event: Value) -> String {
    // The root as the program was given it.
    let folder = claude_session::folder_of(
        Paths::new(profile.settings().parent().unwrap()).data_dir(),
        profile.project(),
    );
    let text = std::fs::read_to_string(folder.join("hooks/hooks.json")).unwrap();
    let hooks: Value = serde_json::from_str(&text).unwrap();
    let command = &hooks["hooks"][hook][0]["hooks"][0]["command"];
    let command = command.as_str().unwrap().to_owned();
    let input = folder.join("input-of-the-test.json");
    event["hook_event_name"] = hook.into();
    std::fs::write(&input, event.to_string()).unwrap();
    let answer = faces.api.through(move || {
        let output = Command::new("/bin/sh")
            .args(["-c", &command])
            .env_clear()
            .env("CLAUDE_PLUGIN_ROOT", &folder)
            .env("HOME", home())
            .current_dir("/")
            .stdin(std::fs::File::open(&input).unwrap())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        Ok(json!(String::from_utf8_lossy(&output.stdout)))
    });
    answer.unwrap().as_str().unwrap().to_owned()
}

/// L10, LG-133: with a message of the person Claude Code hears which file they are at and what is selected; it hears nothing
/// of a file with secrets, nor when the person turned it off.
#[test]
fn l10_lg133_claude_code_hears_where_the_person_is() {
    let profile = Profile::new();
    let running = at_the_code(&profile);
    let faces = Faces::start(&profile, &running);
    running.execute_by_person(START, Vec::new());
    running.until("Claude Code starts", |running| !tabs(running).is_empty());
    assert_eq!(heard(&faces, &profile), "", "no file is open");
    running.open_file("src/sum.ts");
    let said = heard(&faces, &profile);
    assert!(
        said.starts_with("The person has src/sum.ts open in front"),
        "{said}"
    );
    assert!(!said.contains("selected"), "{said}");
    let of = |text: &str| CODE.find(text).unwrap();
    running.select(of("sum")..of(" = 1"));
    let said = heard(&faces, &profile);
    assert!(
        said.contains("line 2 are selected:\n<selection>\nsum\n</selection>"),
        "{said}"
    );
    running.open_file(".env");
    assert_eq!(heard(&faces, &profile), "");

    let quiet = Profile::new();
    std::fs::create_dir_all(quiet.settings().parent().unwrap()).unwrap();
    let setting = SHARE_SELECTION.strip_prefix("agent.").unwrap();
    std::fs::write(quiet.settings(), format!("[agent]\n{setting} = false\n")).unwrap();
    let running = at_the_code(&quiet);
    let faces = Faces::start(&quiet, &running);
    running.execute_by_person(START, Vec::new());
    running.until("Claude Code starts", |running| !tabs(running).is_empty());
    running.open_file("src/sum.ts");
    assert_eq!(heard(&faces, &quiet), "");
}

/// L37, LG-142: a message to Claude Code begins a turn in the local history, whether it hears where the person is or not.
#[test]
fn l37_lg142_a_message_begins_a_turn() {
    use webcyclone_core::local_history::{Condition, LocalHistory, store::What};
    let profile = Profile::new();
    std::fs::create_dir_all(profile.settings().parent().unwrap()).unwrap();
    let setting = SHARE_SELECTION.strip_prefix("agent.").unwrap();
    std::fs::write(profile.settings(), format!("[agent]\n{setting} = false\n")).unwrap();
    let running = at_the_code(&profile);
    let faces = Faces::start(&profile, &running);
    let history = |running: &Running| -> LocalHistory {
        running.update(|s| s.project.as_ref().unwrap().local_history.clone())
    };
    running.until("the history begins", |running| {
        history(running).condition() == Condition::Ready
    });
    running.execute_by_person(START, Vec::new());
    running.until("Claude Code starts", |running| !tabs(running).is_empty());
    assert_eq!(heard(&faces, &profile), "");
    let turn = history(&running).last_turn().map(|record| record.what);
    assert_eq!(turn, Some(What::Turn("Fix the sum".into())));
}

/// L11, LG-135: when Claude Code is about to ask whether it may change a file, the window shows the difference and asks; the
/// hook gives the answer with the words of the person, and writes nothing. Unless the person turned it on, the question is
/// the one of the terminal.
#[test]
fn l11_lg135_the_window_asks_about_an_edit() {
    use webcyclone_builtin_agent::REVIEW_EDITS;
    const ASKS: &str = "app.agent-asks-to-edit";
    let profile = Profile::new();
    std::fs::create_dir_all(profile.settings().parent().unwrap()).unwrap();
    let running = at_the_code(&profile);
    let faces = Faces::start(&profile, &running);
    running.execute_by_person(START, Vec::new());
    running.until("Claude Code starts", |running| !tabs(running).is_empty());
    let project = profile.project();
    let data = Paths::new(profile.settings().parent().unwrap());
    let folder = claude_session::folder_of(data.data_dir(), project);
    let text = std::fs::read_to_string(folder.join("hooks/hooks.json")).unwrap();
    let hooks: Value = serde_json::from_str(&text).unwrap();
    let of_the_edits = &hooks["hooks"]["PermissionRequest"][0];
    assert_eq!(of_the_edits["matcher"], "Edit|Write");
    assert_eq!(of_the_edits["hooks"][0]["timeout"], 600);
    let command = of_the_edits["hooks"][0]["command"].as_str().unwrap();
    let command = command.to_owned();
    let input = folder.join("edit-of-the-test.json");
    let edit = json!({
        "file_path": project.join("src/sum.ts"), "old_string": "let sum", "new_string": "let total",
    });
    let said = json!({ "session_id": "1", "tool_name": "Edit", "tool_input": edit });
    std::fs::write(&input, said.to_string()).unwrap();
    let shell = move |command: String| {
        let mut shell = Command::new("/bin/sh");
        shell
            .args(["-c", &command])
            .env_clear()
            .env("CLAUDE_PLUGIN_ROOT", &folder)
            .env("HOME", home())
            .current_dir("/")
            .stdin(std::fs::File::open(&input).unwrap())
            .stdout(Stdio::piped());
        shell
    };

    let off = shell(command.clone()).spawn().unwrap();
    let answered = faces.api.through(move || {
        let output = off.wait_with_output().unwrap();
        Ok(json!(String::from_utf8_lossy(&output.stdout)))
    });
    assert_eq!(answered.unwrap(), "", "the terminal asks");

    let setting = REVIEW_EDITS.strip_prefix("agent.").unwrap();
    std::fs::write(profile.settings(), format!("[agent]\n{setting} = true\n")).unwrap();
    running.until("the setting is read", |running| {
        let value = running.app.settings.get(REVIEW_EDITS.into());
        matches!(value, Ok(CommandValue::Boolean(true)))
    });
    // The hook waits, and the window works on: here until the question is there.
    let asks = || {
        let hook = shell(command.clone()).spawn().unwrap();
        let is_asked = (0..400).any(|_| {
            let wait = faces.api.through(|| {
                std::thread::sleep(Duration::from_millis(50));
                Ok(json!(true))
            });
            wait.unwrap();
            cards(&running).iter().any(|card| card.contains(ASKS))
        });
        assert!(is_asked, "the question is there");
        assert!(card(&running, ASKS).contains("src/sum.ts"));
        hook
    };
    let answer = |hook: std::process::Child| -> Value {
        let output = hook.wait_with_output().unwrap();
        let said: Value = serde_json::from_slice(&output.stdout).unwrap();
        said["hookSpecificOutput"]["decision"].clone()
    };
    let hook = asks();
    running.execute_by_person("app.accept-agent-edit", Vec::new());
    assert_eq!(answer(hook), json!({ "behavior": "allow" }));
    assert!(cards(&running).iter().all(|card| !card.contains(ASKS)));

    let hook = asks();
    let words = vec![Argument::new("text", "Call it amount".to_owned())];
    running.execute_by_person("app.reject-agent-edit-saying", words);
    let rejected = answer(hook);
    assert_eq!(rejected["behavior"], "deny");
    let message = rejected["message"].as_str().unwrap();
    assert!(message.ends_with("Call it amount"), "{message}");
    let file = std::fs::read_to_string(project.join("src/sum.ts")).unwrap();
    assert_eq!(file, CODE, "nothing is written here");
}

/// L38, LG-138: the window has the session of the tab with what its hooks said last, and the button of the status bar says when it
/// asks; Enter goes to its tab, and after its end goes on with it in a new one.
#[test]
fn l38_lg138_the_window_of_the_sessions() {
    use webcyclone_builtin_agent::{OPEN_SESSION, SESSION_EVENT, SESSIONS, TOGGLE_SESSIONS};
    const ID: &str = "11111111-aaaa-4aaa-8aaa-111111111111";
    let profile = Profile::new();
    let running = at_the_code(&profile);
    let _faces = Faces::start(&profile, &running);
    let rows = |running: &Running| -> Vec<String> {
        let rows = running.update(|s| s.tool_windows.rows(SESSIONS));
        rows.iter().map(|row| row.trim().to_owned()).collect()
    };
    running.execute_by_person(TOGGLE_SESSIONS, Vec::new());
    running.until("nothing yet", |running| {
        rows(running) == ["Claude Code was not started here yet"]
    });
    running.execute_by_person(START, Vec::new());
    running.until("Claude Code starts", |running| {
        tabs(running) == ["Claude Code"]
    });
    let started = |running: &Running| {
        settle_a_while(running);
        played().running().pop().unwrap().0
    };
    let tab_of = |command: &ProcessCommand| {
        let mut variables = command.environment.iter();
        let tab = variables.find(|one| one.name == "WEBCYCLONE_AGENT_TAB");
        tab.and_then(|one| one.value.clone()).unwrap()
    };
    let tab: i64 = tab_of(&started(&running)).parse().unwrap();
    let hears = |event: &str, words: &str| {
        let arguments = vec![
            Argument::new("event", event.to_owned()),
            Argument::new("session", ID.to_owned()),
            Argument::new("words", words.to_owned()),
            Argument::new("tab", CommandValue::Integer(tab)),
        ];
        running.execute_by_person(SESSION_EVENT, arguments);
    };
    hears("session-start", "");
    hears("user-prompt", "Fix the sum\nplease");
    running.until("it works", |running| {
        rows(running) == ["Works · Fix the sum"]
    });
    hears("asks", "");
    running.until("it asks", |running| {
        rows(running) == ["Asks you · Fix the sum"]
    });
    hears("goes-on", "");
    running.until("it works again", |running| {
        rows(running) == ["Works · Fix the sum"]
    });
    hears("stop", "");
    running.until("it waits", |running| {
        rows(running) == ["Waits · Fix the sum"]
    });
    let open = || {
        let row = vec![Argument::new("element", ID.to_owned())];
        running.execute_by_person(OPEN_SESSION, row);
    };
    open();
    assert_eq!(commands_run(&running), 1, "it goes to the tab");

    played().exit(Some(0));
    running.until("it is over", |running| {
        rows(running) == ["Over · Fix the sum · Enter goes on"]
    });
    open();
    running.until("it goes on", |running| tabs(running).len() == 2);
    let command = started(&running);
    let mut words = command.arguments.windows(2);
    assert!(words.any(|two| two == ["--resume", ID]), "{command:?}");
    assert_ne!(tab_of(&command), tab.to_string());
}

/// L38, LG-138: the hooks themselves say how the session is, as Claude Code runs them: a helper of the agent that goes on says
/// nothing of the question of another one, and a message ends with its answer, with an error of the server or with Esc.
#[test]
fn l38_lg138_the_hooks_say_how_the_session_is() {
    use webcyclone_builtin_agent::{SESSIONS, TOGGLE_SESSIONS};
    const ID: &str = "11111111-aaaa-4aaa-8aaa-111111111111";
    let profile = Profile::new();
    let running = at_the_code(&profile);
    let faces = Faces::start(&profile, &running);
    running.execute_by_person(START, Vec::new());
    running.until("Claude Code starts", |running| !tabs(running).is_empty());
    running.execute_by_person(TOGGLE_SESSIONS, Vec::new());
    let says = |hook: &str, mut event: Value, state: &str| {
        event["session_id"] = ID.into();
        assert_eq!(heard_of(&faces, &profile, hook, event), "", "{hook}");
        settle_a_while(&running);
        running.until(&format!("{hook}: {state}"), |running| {
            let rows = running.update(|s| s.tool_windows.rows(SESSIONS));
            rows.iter()
                .map(|row| row.trim())
                .eq([format!("{state} · Fix the sum")])
        });
    };
    let message = || json!({ "prompt": "Fix the sum" });
    says("UserPromptSubmit", message(), "Works");
    says("Notification", json!({}), "Asks you");
    says("PostToolBatch", json!({ "agent_id": "a1" }), "Asks you");
    says("PostToolBatch", json!({}), "Works");
    for end in ["Stop", "StopFailure", "Interrupt"] {
        says("UserPromptSubmit", message(), "Works");
        says(end, json!({}), "Waits");
    }
}

/// L35, LG-125, LG-126: a request about the selected code stands in the prompt of Claude Code and waits for the person to send
/// it; the ones of the person are in the list after the ones that are there. Without Claude Code it begins a session.
#[test]
fn l35_lg125_a_request_about_the_code() {
    use webcyclone_builtin_agent::{ACTIONS, ASK, FIX_PROBLEM, REQUEST, REQUESTS, TELL};
    let profile = Profile::new();
    std::fs::create_dir_all(profile.settings().parent().unwrap()).unwrap();
    let setting = REQUESTS.strip_prefix("agent.").unwrap();
    let own = r#"["Count :: Count the lines of {code} twice", ":: nothing"]"#;
    std::fs::write(profile.settings(), format!("[agent]\n{setting} = {own}\n")).unwrap();
    let running = at_the_code(&profile);
    let _faces = Faces::start(&profile, &running);
    running.open_file("src/sum.ts");
    let ask = |words: &str| {
        let arguments = vec![Argument::new(REQUEST, words.to_owned())];
        running.execute_by_person(ASK, arguments);
    };
    ask("Explain {code}");
    running.until("Claude Code starts", |running| {
        tabs(running) == ["Claude Code"]
    });
    let (command, _) = played().running().pop().unwrap();
    let arguments = command.arguments.join(" ");
    assert!(arguments.contains("Explain @src/sum.ts#L1"), "{arguments}");
    assert_eq!(played().typed(), "");

    let of = |text: &str| CODE.find(text).unwrap();
    running.select(of("let sum")..of(" c;"));
    ask("Explain {code}");
    running.until("the request", |_| {
        played().typed() == "Explain @src/sum.ts#L2-3"
    });
    let arguments = vec![
        Argument::new("problem", "Wrong\n sum".to_owned()),
        Argument::new("line", CommandValue::Integer(1)),
    ];
    running.execute_by_person(FIX_PROBLEM, arguments);
    let fixed = "Fix this problem, and say what caused it: Wrong sum @src/sum.ts#L2";
    running.until("the problem", |_| played().typed().ends_with(fixed));
    assert_eq!(commands_run(&running), 1);
    // Words that name their places themselves get no other one (L37).
    let notes = "Notes: (1) @src/a.ts#L3 rename it";
    running.execute_by_person(TELL, vec![Argument::new("text", notes.to_owned())]);
    running.until("the notes", |_| played().typed().ends_with(notes));

    running.execute_by_person(ACTIONS, Vec::new());
    running.until("the list", |running| running.palette_labels().len() == 8);
    let labels = running.palette_labels();
    assert_eq!(labels[0], "Explain Code");
    assert_eq!(labels[6..], ["Count", "Ask…"]);
}

/// L35, LG-126: Explain with AI gives the output of the terminal to the Claude Code that runs. Without one it is started, and
/// the person asks again: an output may have a password in it, and other programs see the arguments of a program.
#[test]
fn l35_lg126_an_output_of_the_terminal_is_explained() {
    use webcyclone_builtin_agent::ASK_AGAIN;
    const EXPLAIN: &str = "terminal.explain-with-ai";
    let profile = Profile::new();
    let running = at_the_code(&profile);
    let _faces = Faces::start(&profile, &running);
    running.execute_by_person("terminal.toggle", Vec::new());
    running.until("the shell", |running| tabs(running).len() == 1);
    played().say("\r\nFAIL sum.test.ts\r\n  expected 2");
    settle_a_while(&running);
    running.execute_by_person(EXPLAIN, Vec::new());
    assert!(card(&running, ASK_AGAIN).contains("Explain with AI again"));
    running.until("Claude Code starts", |running| {
        tabs(running).contains(&"Claude Code".to_owned())
    });
    let (command, _) = played().running().pop().unwrap();
    assert!(
        !format!("{command:?}").contains("expected 2"),
        "{command:?}"
    );
    assert_eq!(played().typed(), "");

    running.execute_by_person("terminal.previous-tab", Vec::new());
    settle_a_while(&running);
    running.execute_by_person(EXPLAIN, Vec::new());
    running.until("the request", |_| {
        let typed = played().typed();
        typed.starts_with("Explain this output")
            && typed.ends_with("FAIL sum.test.ts ⏎   expected 2")
    });
}

/// L39, LG-137, LG-148: Codex starts in a tab with the server of MCP of this process for this session and this project only;
/// one that takes no server for a session starts as it is; a name that is not known starts nothing.
#[test]
fn l39_lg137_another_agent_in_a_tab() {
    use webcyclone_builtin_agent::{NAME, START_OTHER};
    let profile = Profile::new();
    let running = at_the_code(&profile);
    let _faces = Faces::start(&profile, &running);
    let project_before = files_of(profile.project());
    let start = |name: &str| {
        let arguments = vec![Argument::new(NAME, name.to_owned())];
        running.execute_by_person(START_OTHER, arguments);
    };
    start("codex");
    running.until("Codex starts", |running| tabs(running) == ["Codex"]);
    let (command, _) = played().running().pop().unwrap();
    let arguments = command.arguments.join(" ");
    let root = profile.project();
    for words in [
        "mcp_servers.webcyclone.command=",
        "mcp_servers.webcyclone.args=",
        BINARY,
        root.to_str().unwrap(),
    ] {
        assert!(arguments.contains(words), "{words}: {arguments}");
    }
    let named = |command: &ProcessCommand| {
        let mut variables = command.environment.iter();
        variables.any(|one| one.name == "WEBCYCLONE_AGENT" && one.value.as_deref() == Some("codex"))
    };
    assert!(named(&command), "{command:?}");

    start("gemini");
    running.until("Gemini starts", |running| tabs(running).len() == 2);
    let (command, _) = played().running().pop().unwrap();
    assert!(!command.arguments.join(" ").contains("mcp"), "{command:?}");
    start("another");
    assert_eq!(commands_run(&running), 2);
    assert_eq!(
        files_of(profile.project()),
        project_before,
        "nothing in the project"
    );
}

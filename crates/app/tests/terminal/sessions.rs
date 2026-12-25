//! A new tab with another shell or with `ssh` (U55, UI-149, docs/decisions/0190), in the whole window of the program: the
//! arrow beside `+`, the list, the field for a server. The scripts that look for the shells and read the configuration of
//! `ssh` run for real, in a home of the test; the shells and `ssh` are played, so no test connects to anything.

use webcyclone_builtin_terminal::{SPLIT_RIGHT, views::SESSIONS_BUTTON};
use webcyclone_ui::{
    State,
    palettes::{PICK_LIST_ID, PROMPT_ID},
    testing::{press_keys, quit, settle, type_text as type_in},
};

use super::{
    editor_tab::{execute, has_the_keys, until, window},
    *,
};

/// Where the system has these shells; `/bin` of Linux is a link.
const BIN: &str = if MACOS { "/bin" } else { "/usr/bin" };

/// A project whose terminal has a shell with arguments, in a home with the files.
fn at_home(files: &[(&str, &str)], settings: &str) -> (TestProject, tempfile::TempDir) {
    let home = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let path = home.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    played().set_home(home.path());
    let shell = format!("shell-path = \"{BIN}/bash\"\nshell-arguments = [\"--norc\"]\n");
    let settings = format!("[terminal]\n{shell}{settings}");
    (project().settings(&settings), home)
}

/// Opens the list by its arrow: what its rows say, and the paths beside them.
fn sessions(rt: &mut Runtime<State>) -> Vec<(String, Option<String>)> {
    webcyclone_ui::testing::click(rt, SESSIONS_BUTTON);
    until(rt, "the list", |rt| rt.find("palette-row-0").is_some());
    settle(rt, 2);
    assert!(rt.find(PICK_LIST_ID).is_some());
    let said = |key: String| {
        let found = element(rt, &key)?;
        let name = found.get("name").and_then(Value::as_str);
        name.map(str::to_owned)
    };
    // A row says its label and what is beside it.
    let row = |index: usize| {
        let row = said(format!("palette-row-{index}"))?;
        Some(match row.split_once(" /") {
            Some((name, path)) => (name.to_owned(), Some(format!("/{path}"))),
            None => (row, None),
        })
    };
    (0..).map_while(row).collect()
}

/// Chooses the row that says this, beside it or in it.
fn choose(rt: &mut Runtime<State>, what: &str) {
    let rows = sessions(rt);
    let is_it =
        |(name, detail): &(String, Option<String>)| name == what || detail.as_deref() == Some(what);
    let index = rows.iter().position(is_it);
    let index = index.unwrap_or_else(|| panic!("no {what} in {rows:?}"));
    webcyclone_ui::testing::click(rt, &format!("palette-row-{index}"));
    until(rt, "the list goes", |rt| rt.find(PICK_LIST_ID).is_none());
}

/// Waits for a number of programs: the last one.
fn started(rt: &mut Runtime<State>, count: usize) -> ProcessCommand {
    until(rt, "the program starts", |_| {
        played().running().len() == count
    });
    has_the_keys(rt, SCREEN);
    played().running().pop().unwrap().0
}

/// What `ssh` was started with, by the shell of the settings.
fn arguments_of_ssh(command: &ProcessCommand) -> Vec<&str> {
    assert_eq!(command.program, format!("{BIN}/bash"));
    let mut arguments = command.arguments.iter().map(String::as_str);
    assert!(arguments.any(|argument| argument == "ssh"), "{command:?}");
    arguments.collect()
}

fn says(rt: &Runtime<State>) -> String {
    let status = element(rt, STATUS_ID);
    let name = status.as_ref().and_then(|it| it.get("name")?.as_str());
    name.unwrap_or_default().to_owned()
}

/// UI-149: the list has the shells that are on the computer, the one of a new tab first and once, and a tab gets the
/// chosen one as a login shell. The arguments of the settings are for their shell.
#[test]
fn u55_ui149_a_tab_with_another_shell() {
    let (project, _home) = at_home(&[], "");
    let mut rt = window(&project);
    let rows = sessions(&mut rt);
    assert_eq!(rows[0], ("bash".into(), Some(format!("{BIN}/bash"))));
    let of_the_system = rows.iter().filter(|(_, path)| *path == rows[0].1);
    assert_eq!(of_the_system.count(), 1, "{rows:?}");
    assert_eq!(rows.last().unwrap(), &("SSH Session…".to_owned(), None));
    press_keys(&mut rt, "escape");
    until(&mut rt, "the list goes", |rt| {
        rt.find(PICK_LIST_ID).is_none()
    });

    // The shell of the settings is a new tab as any other.
    choose(&mut rt, &format!("{BIN}/bash"));
    let shell = started(&mut rt, 2);
    assert_eq!(shell.arguments, ["--norc"]);
    assert_eq!(tabs(&rt), ["Local", "Local (2)*"]);

    // Each system has `zsh` or not; macOS has it.
    if MACOS {
        choose(&mut rt, "/bin/zsh");
        let shell = started(&mut rt, 3);
        assert_eq!(shell.program, "/bin/zsh");
        assert_eq!(shell.argv0.as_deref(), Some("-zsh"));
        assert!(shell.arguments.is_empty());
        assert_eq!(tabs(&rt), ["Local", "Local (2)", "zsh*"]);
        execute(&rt, SPLIT_RIGHT, Vec::new());
        assert_eq!(started_beside(&mut rt, 4).program, "/bin/zsh");
    }
}

/// The same for a part of a tab, whose screen has another key.
fn started_beside(rt: &mut Runtime<State>, count: usize) -> ProcessCommand {
    until(rt, "the program starts", |_| {
        played().running().len() == count
    });
    played().running().pop().unwrap().0
}

/// UI-149: the servers of the configuration of `ssh` and of the files it includes are in the list; the program `ssh`
/// connects, and closing the tab asks, since the connection ends with it.
#[test]
fn u55_ui149_a_connection_to_a_server() {
    let files = [
        (
            ".ssh/config",
            "Include conf.d/* nothing.conf\nHost last build\n  IdentityFile ~/.ssh/key\nHost *\n",
        ),
        (".ssh/conf.d/a file", "Host build\n  HostName 10.0.0.1"),
        (".ssh/conf.d/b", "Include ~/more\nInclude config\nHost b"),
        ("more", "Host of-more"),
        ("nothing.conf", "Host not-in-ssh"),
    ];
    let (project, _home) = at_home(&files, "environment = [\"LANG=C\"]\n");
    let mut rt = window(&project);
    let rows = sessions(&mut rt);
    let servers = rows.iter().filter(|(_, path)| path.is_none());
    let servers: Vec<&str> = servers.map(|(name, _)| name.as_str()).collect();
    assert_eq!(servers, ["build", "of-more", "b", "last", "SSH Session…"]);
    press_keys(&mut rt, "escape");
    until(&mut rt, "the list goes", |rt| {
        rt.find(PICK_LIST_ID).is_none()
    });

    choose(&mut rt, "build");
    let ssh = started(&mut rt, 2);
    assert_eq!(arguments_of_ssh(&ssh), ["--", "build"]);
    assert_eq!(ssh.environment[0].name, "LANG");
    assert_eq!(tabs(&rt), ["Local", "build*"]);
    execute(&rt, CLOSE_TAB, Vec::new());
    until(&mut rt, "the question", |rt| says(rt).contains("ssh build"));
    assert_eq!(played().running().len(), 2);

    // Beside a connection another one to the same server.
    execute(&rt, SPLIT_RIGHT, Vec::new());
    let ssh = started_beside(&mut rt, 3);
    assert_eq!(arguments_of_ssh(&ssh), ["--", "build"]);
}

/// UI-149: a server that no configuration names is typed; nothing typed is nothing to do.
#[test]
fn u55_ui149_a_server_a_person_types() {
    let (project, _home) = at_home(&[], "");
    let mut rt = window(&project);
    choose(&mut rt, "SSH Session…");
    until(&mut rt, "the field", |rt| rt.find(PROMPT_ID).is_some());
    settle(&mut rt, 2);
    type_in(&mut rt, "ssh me@other:2200");
    press_keys(&mut rt, "enter");
    let ssh = started(&mut rt, 2);
    assert_eq!(arguments_of_ssh(&ssh), ["-p", "2200", "--", "me@other"]);
    assert_eq!(tabs(&rt), ["Local", "me@other:2200*"]);

    let nothing = vec![Argument::new("text", " ")];
    execute(&rt, "terminal.new-ssh-session", nothing);
    settle(&mut rt, 20);
    assert_eq!(played().running().len(), 2);
}

/// UI-147: the tabs come back with what they ran. A shell starts when its tab is in front; a connection waits for a
/// person, also when the window is shown.
#[test]
fn u55_ui147_what_runs_comes_back() {
    let (project, _home) = at_home(&[], "");
    let mut rt = window(&project);
    let path = format!("{BIN}/another");
    let shell = vec![Argument::new("shell", path.clone())];
    execute(&rt, "terminal.new-shell-session", shell);
    started(&mut rt, 2);
    let server = vec![Argument::new("text", "build")];
    execute(&rt, "terminal.new-ssh-session", server);
    started(&mut rt, 3);
    assert_eq!(tabs(&rt), ["Local", "another", "build*"]);
    played().say("welcome\r\n");
    until(&mut rt, "what the server says", |rt| {
        screen_of(rt, SCREEN).contains("welcome")
    });
    quit(&mut rt.state);
    drop(rt);
    let deadline = Instant::now() + Duration::from_secs(20);
    while !played().running().is_empty() {
        assert!(Instant::now() < deadline, "a program goes on");
        std::thread::sleep(Duration::from_millis(5));
    }

    let mut rt = window(&project);
    assert_eq!(tabs(&rt), ["Local", "another", "build*"]);
    until(&mut rt, "why it waits", |rt| says(rt).contains("to build"));
    settle(&mut rt, 20);
    assert!(played().running().is_empty());
    press_keys(&mut rt, "x");
    let ssh = started(&mut rt, 1);
    assert_eq!(arguments_of_ssh(&ssh), ["--", "build"]);
    execute(&rt, PREVIOUS_TAB, Vec::new());
    assert_eq!(started(&mut rt, 2).program, path);
}

/// UI-154: a tab closes with its shell when the settings say so; what `ssh` said of a connection that failed stays.
#[test]
fn u55_ui154_a_failed_connection_stays() {
    let (project, _home) = at_home(&[], "close-on-exit = true\n");
    let mut rt = window(&project);
    let connect = |rt: &mut Runtime<State>, count| {
        let server = vec![Argument::new("text", "build")];
        execute(rt, "terminal.new-ssh-session", server);
        started(rt, count);
    };
    connect(&mut rt, 2);
    played().exit(Some(255));
    until(&mut rt, "the end", |rt| says(rt).contains("255"));
    assert_eq!(tabs(&rt), ["Local", "build*"]);
    connect(&mut rt, 2);
    played().exit(Some(0));
    until(&mut rt, "the tab closes", |rt| {
        tabs(rt) == ["Local", "build*"]
    });
}

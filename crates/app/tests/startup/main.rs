//! RU-2 (stage R, docs/decisions/0155): `webcyclone /path` opens the window of the project on Rune with the core, the
//! registry, the built-in plugins, the settings and the theme of the person; without a path the window without a
//! project, with its button "Open Project".

#[path = "../support/mod.rs"]
mod support;

use rune::Runtime;
use webcyclone_core::api::{errors::ApiError, tool_windows::ToolWindow};
use webcyclone_ui::{
    State,
    testing::{headless, settle, wait_until},
};

/// The plugins of the core and the built-in ones of a full build.
const PLUGINS: [&str; 9] = [
    "ui",
    "lsp",
    "project-tree",
    "search",
    "themes",
    "plugins",
    "agent",
    "git",
    "terminal",
];

/// RU-2: the project opens with every built-in plugin and the theme the person chose in their settings; the window
/// asks the appearance of that theme.
#[test]
fn ru2_the_project_opens_with_the_built_in_plugins_and_the_theme_of_the_person() {
    let project = support::project()
        .file("src/a.ts", "export const a = 1;\n")
        .settings("[ui]\ntheme = \"themes.dark\"\n");
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the theme of the settings", |s| {
        s.look.id == "themes.dark"
    });
    settle(&mut rt, 2);
    let state = &rt.state;
    assert!(state.look.dark);
    assert_eq!(state.scheme_dark, Some(true), "the window is dark too");
    let opened = state.project.as_ref().expect("the project is open");
    assert_eq!(opened.root, project.root(), "the directory as it was given");
    let plugins = opened.registry.plugins();
    let ids: Vec<&str> = plugins.iter().map(|plugin| plugin.id.as_str()).collect();
    for plugin in PLUGINS {
        assert!(ids.contains(&plugin), "{plugin} is registered: {ids:?}");
    }
    let windows = opened.registry.all::<ToolWindow>();
    assert!(
        windows
            .iter()
            .any(|window| window.value.id == "project-tree.project"),
        "the window Project"
    );
    // The window Project is open at the start, at the left.
    assert!(rt.find("tool-window-title-project-tree.project").is_some());
    assert!(rt.find("project-button").is_some());
}

/// RU-2, RU-3: without a theme in the settings of the person the look is the built-in theme of the appearance of the
/// system, and follows it when it changes; a theme the person writes later is followed without a restart and stays
/// whatever the system is; without it the system decides again.
#[test]
fn ru2_ru3_the_window_follows_the_theme_of_the_settings_or_the_system() {
    let project = support::project();
    let mut rt = headless(State::opening(project.startup(), None), true);
    let shows = |rt: &mut Runtime<State>, id: &str, dark: bool| {
        wait_until(rt, id, |s| s.look.id == id && s.scheme_dark == Some(dark));
        assert_eq!(rt.state.look.dark, dark);
    };
    shows(&mut rt, "themes.dark", true);
    rt.set_system_dark(false);
    shows(&mut rt, "themes.light", false);
    let settings = rt.state.project.as_ref().unwrap().settings.clone();
    let user = webcyclone_core::SettingsLayer::User;
    drop(settings.set(user, "ui.theme", "themes.dark").unwrap());
    shows(&mut rt, "themes.dark", true);
    rt.set_system_dark(true);
    settle(&mut rt, 3);
    rt.set_system_dark(false);
    settle(&mut rt, 3);
    shows(&mut rt, "themes.dark", true);
    drop(settings.reset(user, "ui.theme").unwrap());
    shows(&mut rt, "themes.light", false);
}

/// RU-2, REL-1, AG-6: the start of a project with the plugins of this build has nothing to say: every plugin is
/// registered, and its views fit its manifest but for the ones the stage does not draw yet.
#[test]
fn ru2_ag6_the_start_with_the_built_in_plugins_has_no_problems() {
    let project = support::project();
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    settle(&mut rt, 5);
    let opened = rt.state.project.as_ref().unwrap();
    assert_eq!(opened.messages.on_screen(), Vec::<ApiError>::new());
}

/// RU-2: the program opens the project of its command line: the button of the project says its name, the window Project
/// is in its place; without a directory the window offers to open one. Both without a window (Rune's `--tree`).
#[test]
fn ru2_the_program_opens_the_project_of_its_command_line() {
    let config = tempfile::tempdir().unwrap();
    let tree = config.path().join("tree.json");
    let tree_arg = tree.to_str().unwrap();
    let sample = support::sample();
    support::run(config.path(), &[&sample], &["--tree", tree_arg, "--settle"]);
    let text = std::fs::read_to_string(&tree).unwrap();
    let tree_json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let accessibility = &tree_json["accessibility"];
    let button =
        support::element(accessibility, "project-button").expect("the button of the project");
    // The label of the shell (R1, UI-9): "Project sample: open projects and recent ones".
    let name = button["name"].as_str().unwrap_or_default();
    assert!(name.contains("Project sample"), "{name}");
    assert!(support::element(accessibility, "tool-window-title-project-tree.project").is_some());
    // The built-in plugins of the program are registered, the ones that draw views of their own among them: their
    // windows have buttons in the columns.
    for window in ["project-tree.project", "git.log", "terminal.window"] {
        let button = format!("stripe-button-{window}");
        assert!(
            support::element(accessibility, &button).is_some(),
            "{button}"
        );
    }

    support::run(config.path(), &[], &["--tree", tree_arg, "--settle"]);
    let text = std::fs::read_to_string(&tree).unwrap();
    let tree_json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let accessibility = &tree_json["accessibility"];
    // The window without a project (RS-3, UI-8): its button, and the project of the run before among the recent ones.
    let open = support::element(accessibility, "welcome-open-project");
    let open = open.expect("the button Open Project");
    assert_eq!(open["name"], "Open Project…");
    assert!(support::element(accessibility, "project-button").is_none());
}

/// RU-2: a directory that is not there is said in the window, as in `main`: the core looks at it in the background.
#[test]
fn ru2_a_project_that_cannot_be_read_is_said_in_the_window() {
    let project = support::project();
    let mut startup = project.startup();
    startup.project = project.root().join("no-such-project");
    let mut rt = headless(State::opening(startup, None), false);
    let not_found = |s: &State| {
        let errors = s.shell.messages.iter().flat_map(|message| &message.errors);
        errors
            .into_iter()
            .any(|error| error.code == "project.not-found")
    };
    wait_until(&mut rt, "the message about the project", not_found);
    settle(&mut rt, 1);
    assert!(webcyclone_ui::testing::tree_text(&rt).contains("there is no such file or directory"));
}

/// The program plays `events` over a copy of the sample until its script ends or it quits; the copy.
fn played(config: &std::path::Path, events: &str, more: &[&str]) -> std::path::PathBuf {
    let script = config.join("script.json");
    std::fs::write(&script, events).unwrap();
    let sample = support::sample_copy(config);
    let mut rune = vec!["--script", script.to_str().unwrap(), "--realtime"];
    rune.extend(more);
    support::run(config, &[&sample], &rune);
    sample
}

/// ED-5, RU-2: the program that is told to quit a moment after the last key — Quit WebCyclone, Cmd+Q, the button of the
/// window — writes the document first; told to quit, it ends by itself long before its script does. (A program without a
/// screen plays its script to the end after its window closed.)
#[test]
fn ru2_ed5_the_program_writes_what_was_typed_before_it_ends() {
    std::thread::scope(|scope| {
        for (how, last) in [("quit_request", 40.0), ("close_request", 3.0)] {
            scope.spawn(move || {
                let config = tempfile::tempdir().unwrap();
                let started = std::time::Instant::now();
                let events = serde_json::json!([
                    {"t": 0.5, "type": "type", "text": "// last words\n", "every": 0.01},
                    {"t": 0.8, how: true},
                    {"t": last, "type": "mark", "name": "the end"},
                ]);
                let scene = ["--scene", "r3-editor"];
                let sample = played(config.path(), &events.to_string(), &scene);
                let text = std::fs::read_to_string(sample.join("src/greet.ts")).unwrap();
                assert!(text.starts_with("// last words\n"), "{how}: {text}");
                let took = started.elapsed();
                assert!(took.as_secs() < 30, "{how}: it ends by itself: {took:?}");
            });
        }
    });
}

/// REL-1, RU-7: the programs of the project end with the program, also a shell that does not listen to the signals that
/// ask for it: the program waits for them a moment.
#[cfg(unix)]
#[test]
fn ru7_rel1_the_programs_of_the_project_end_with_the_program() {
    use std::os::unix::fs::PermissionsExt as _;

    let config = tempfile::tempdir().unwrap();
    let number = config.path().join("shell.pid");
    let shell = config.path().join("deaf-shell");
    let script = format!(
        "#!/bin/sh\ntrap '' HUP TERM INT\necho $$ > '{}'\nwhile :; do sleep 0.2; done\n",
        number.display()
    );
    std::fs::write(&shell, script).unwrap();
    std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o755)).unwrap();
    let settings = format!("[terminal]\nshell-path = {shell:?}\n");
    std::fs::write(config.path().join("settings.toml"), settings).unwrap();
    let events = serde_json::json!([
        {"t": 0.7, "type": "tap", "key": "stripe-button-terminal.window", "wait_s": 5},
        {"t": 3.0, "quit_request": true},
        {"t": 3.5, "type": "mark", "name": "the end"},
    ]);
    played(config.path(), &events.to_string(), &[]);
    let number = std::fs::read_to_string(&number).expect("the shell started");
    let alive = || {
        let ps = std::process::Command::new("/bin/ps")
            .args(["-o", "stat=", "-p", number.trim()])
            .output()
            .unwrap();
        let stat = String::from_utf8_lossy(&ps.stdout).trim().to_owned();
        !stat.is_empty() && !stat.starts_with('Z')
    };
    let mut lives = alive();
    for _ in 0..20 {
        if !lives {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        lives = alive();
    }
    if lives {
        // It is this test's own: nobody else would end it.
        let _ = std::process::Command::new("/bin/kill")
            .args(["-KILL", number.trim()])
            .status();
    }
    assert!(!lives, "the shell lives on");
}

/// RU-2, RS-3, UI-8: a directory the system opens with the running program — `open -a WebCyclone <directory>` — is one
/// more project, the last opened one; the window of the first one stays with it. (Rune draws the first window only without a
/// screen.)
#[test]
fn ru2_rs3_ui8_a_directory_the_system_opens_is_one_more_project() {
    let config = tempfile::tempdir().unwrap();
    let other = config.path().join("other");
    std::fs::create_dir(&other).unwrap();
    let tree = config.path().join("tree.json");
    let events = serde_json::json!([
        {"t": 0.5, "open_files": [other]},
        {"t": 1.5, "type": "mark", "name": "opened"},
    ]);
    played(
        config.path(),
        &events.to_string(),
        &["--tree", tree.to_str().unwrap()],
    );
    let text = support::accessibility_text(&tree);
    assert!(
        text.contains("Project sample"),
        "the first window stays: {text}"
    );
    let recent = std::fs::read_to_string(config.path().join("recent-projects.toml")).unwrap();
    let recent: toml::Table = recent.parse().unwrap();
    let recent = recent["projects"].as_array().unwrap();
    let names = recent.iter().map(|root| {
        let root = std::path::Path::new(root.as_str().unwrap());
        root.file_name().unwrap().to_str().unwrap().to_owned()
    });
    assert_eq!(
        names.collect::<Vec<_>>(),
        ["other", "sample"],
        "both opened"
    );
}

/// RU-2, UI-8 (SF-4, docs/decisions/0171): an argument that neither the program nor Rune knows is refused with a message
/// and a code before anything starts, also after `--`, where Rune would pass it over; so is a name in one argument with
/// its value, as a shell may give it. The arguments of Rune and the one older systems add go on to work.
#[test]
fn sa_ru2_ui8_an_argument_nobody_knows_is_refused() {
    let run = |args: &[&str]| {
        let person = tempfile::tempdir().unwrap();
        let project = person.path().join("project");
        let config = person.path().join("config");
        std::fs::create_dir(&project).unwrap();
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_webcyclone"))
            .arg(&project)
            .args(args)
            .env("WEBCYCLONE_CONFIG_DIR", &config)
            .env("HOME", person.path())
            .output()
            .expect("the program starts");
        let said = String::from_utf8_lossy(&output.stderr).into_owned();
        let shown = String::from_utf8_lossy(&output.stdout).into_owned();
        (output.status.code(), said, shown, config.exists())
    };
    for (args, named) in [
        (&["--bogus"][..], "unknown option `--bogus`"),
        (
            &["--", "--list-scenes", "--bogus", "value"],
            "unknown option of Rune `--bogus`",
        ),
        (
            &["--", "--frames", "1", "--scene r1-busy"],
            "unknown option of Rune `--scene r1-busy`",
        ),
        (
            &["--", "--frames", "1", "src/a.ts"],
            "unknown option of Rune `src/a.ts`",
        ),
    ] {
        let (code, said, shown, has_started) = run(args);
        assert_eq!(code, Some(2), "{args:?}: {said}");
        assert!(said.contains(named), "{args:?}: {said}");
        assert!(said.contains("Usage: webcyclone"), "{args:?}: {said}");
        assert_eq!(shown, "", "{args:?}");
        assert!(!has_started, "{args:?}: nothing of the program started");
    }
    for args in [
        &["-psn_0_12345", "--", "--list-scenes"][..],
        &["--safe-mode", "--", "--scene", "r1-busy", "--frames", "1"],
    ] {
        let (code, said, _, _) = run(args);
        assert_eq!(code, Some(0), "{args:?}: {said}");
    }
}

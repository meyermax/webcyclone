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
    let open = support::element(accessibility, "open-project").expect("the button Open Project");
    assert_eq!(open["name"], "Open Project…");
    assert!(
        support::element(accessibility, "project-button")
            .is_some_and(|button| button["name"] == "WebCyclone")
    );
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
    assert!(webcyclone_ui::testing::tree_text(&rt).contains("there is no such directory"));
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

/// ED-5, RU-2: the program that is told to quit a moment after the last key — Quit WebCyclone, Cmd+Q, the end of the
/// session — writes the document first and quits by itself, long before its script ends.
#[test]
fn ru2_ed5_the_program_writes_what_was_typed_before_it_quits() {
    let config = tempfile::tempdir().unwrap();
    let started = std::time::Instant::now();
    let sample = played(
        config.path(),
        r#"[{"t": 0.5, "type": "type", "text": "// last words\n", "every": 0.01},
            {"t": 0.8, "quit_request": true},
            {"t": 40.0, "type": "mark", "name": "not reached"}]"#,
        &["--scene", "r3-editor"],
    );
    let text = std::fs::read_to_string(sample.join("src/greet.ts")).unwrap();
    assert!(text.starts_with("// last words\n"), "{text}");
    let took = started.elapsed();
    assert!(took.as_secs() < 30, "it quits by itself: {took:?}");
}

/// RU-2, UI-9: a directory the system opens with the running program — `open -a WebCyclone <directory>` — is its project
/// from then on.
#[test]
fn ru2_ui9_a_directory_the_system_opens_is_the_project() {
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
    assert!(text.contains("Project other"), "{text}");
    assert!(!text.contains("Project sample"));
}

//! Startup: what the application does before the user, and what it starts without (REL-1).

use gpui_kit::{AppContext as _, TestAppContext, test::TestWindowExt as _};
use webcyclone_app::{RegisteredViews, Startup, register_builtin_plugins, start};
use webcyclone_core::{
    ErrorCode, Registry, TrustLevel,
    api::{Host, commands::Command, errors::ApiError, values::Value},
};
use webcyclone_ui::{FIND_ACTION, THEME_SETTING, tool_window_element_id};

use crate::support::{
    FILE, HAS_AGENT, HAS_GIT, HAS_LSP, HAS_NPM, HAS_PLUGINS, HAS_SEARCH, HAS_TERMINAL, HAS_THEMES,
    HAS_TREE, Log, Profile, TOGGLE_THEME, TOGGLE_TREE, TREE, binding, command, test_plugin,
    user_binding,
};

const NOTHING: [&str; 0] = [];

/// AR-4: the window is there before anything is read from the disk.
#[gpui_kit::test]
fn ar4_the_window_does_not_wait_for_the_files(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let text = "[ui]\ntheme = \"themes.dark\"\n";
    std::fs::write(profile.settings(), text).unwrap();
    std::fs::write(profile.keymap(), user_binding("f6", FIND_ACTION)).unwrap();

    let running = profile.start_and_look(profile.startup(), cx);
    // The executor of the test has run no task yet.
    running.update(|window, cx| window.render_frame(cx));
    let is_visible = running.update(|window, _| window.find("main-window").visible());
    assert!(is_visible);
    assert_eq!(running.setting(THEME_SETTING), Value::from(""));
    assert!(!running.theme().is_dark());
    let shortcut = running.shortcut(FIND_ACTION).to_string();
    assert!(
        !shortcut.is_empty() && shortcut != "f6",
        "the default keymap is there"
    );
    if HAS_TREE {
        assert_eq!(running.rows(TREE).unwrap(), NOTHING, "the panel is there");
    }

    running.settle();
    assert_eq!(running.setting(THEME_SETTING), Value::from("themes.dark"));
    assert_eq!(running.theme().is_dark(), HAS_THEMES);
    assert_eq!(running.shortcut(FIND_ACTION).to_string(), "f6");
    if HAS_TREE {
        assert_eq!(
            running.rows(TREE).unwrap(),
            [profile.root_row(), "src".into()]
        );
    }
    assert_eq!(running.messages(), NOTHING);
}

#[gpui_kit::test]
fn ar1_the_plugins_of_the_core_and_of_the_build_are_registered(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    let plugins = running.app.registry.plugins().into_iter();
    let plugins: Vec<_> = plugins
        .map(|plugin| {
            assert_eq!(plugin.trust, TrustLevel::BuiltIn, "{plugin:?}");
            plugin.id.to_string()
        })
        .collect();
    let mut expected = vec!["app", "editor", "navigation", "ui"];
    // Claude Code in a tab of the terminal (docs/decisions/0112).
    expected.extend(HAS_AGENT.then_some("agent"));
    expected.extend(HAS_GIT.then_some("git"));
    expected.extend(HAS_LSP.then_some("lsp"));
    expected.extend(HAS_NPM.then_some("npm"));
    // The window Plugins (docs/decisions/0081).
    expected.extend(HAS_PLUGINS.then_some("plugins"));
    expected.extend(HAS_TREE.then_some("project-tree"));
    expected.extend(HAS_SEARCH.then_some("search"));
    expected.extend(HAS_TERMINAL.then_some("terminal"));
    expected.extend(HAS_THEMES.then_some("themes"));
    expected.sort_unstable();
    assert_eq!(plugins, expected);
    for plugin in plugins {
        let stats = running.app.registry.stats(&plugin).unwrap();
        assert_eq!(stats.errors, 0, "{plugin}: {:?}", stats.last_error);
    }
    assert_eq!(running.app.keymap.keymap().conflicts(), []);
    assert_eq!(running.app.keymap.keymap().problems(), []);
    assert_eq!(running.messages(), NOTHING);
}

/// AR-1: without all plugins of the build.
#[gpui_kit::test]
fn ar1_the_application_starts_without_built_in_plugins(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let startup = Startup {
        register_plugins: |_, _| Vec::new(),
        register_plugins_with_views: |_, _| RegisteredViews::default(),
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    let core = [
        "Back",
        "Basic Completion",
        "Close Other Tabs",
        "Close Tab",
        "File Structure",
        "Find Tool Window",
        "Find Action",
        "Find Usages",
        "Find in Files",
        "Focus Editor",
        "Forward",
        "Go to Declaration",
        "Go to File",
        "Go to Implementation",
        "Go to Next Split",
        "Go to Symbol",
        "Go to Type Declaration",
        "Keep Unsaved Changes",
        "Move Tab to Next Split",
        "Next Highlighted Error",
        "Open Keymap File",
        "Open Settings File",
        "Open in Find Window",
        "Optimize Imports",
        "Parameter Info",
        "Previous Highlighted Error",
        "Problems",
        "Quick Documentation",
        "Quit",
        "Recent Files",
        "Reformat Code",
        "Reload from Disk",
        "Rename…",
        "Save",
        "Save All",
        "Search Everywhere",
        "Settings",
        "Show Context Actions",
        "Show Error Description",
        "Show Usages",
        "Shrink Tool Window",
        "Split and Move Down",
        "Split and Move Left",
        "Split and Move Right",
        "Split and Move Up",
        "Stretch Tool Window",
        "Structure",
        "Trust Project",
        // The projects (UI-8, step 2 of stage 2a).
        "Open Project…",
        "Recent Projects",
        "Close Project",
        "Next Project",
        "Next Tab of Tool Window",
        "Previous Project",
        "Previous Tab of Tool Window",
        // NAV-8 (stage 2a).
        "Go to Super Method",
        "Go to Previous Split",
        "Hide Active Tool Window",
        "Hide All Tool Windows",
        "Jump to Last Tool Window",
        // The button "…" of the left column (UI-19, docs/decisions/0142).
        "More Tool Windows",
        // The trees of the tool windows (UI-13, docs/decisions/0140).
        "Expand Selected",
        "Collapse All Nodes",
        // The list of the operations that run (UI-10, docs/decisions/0115).
        "Show Background Operations",
        "Reopen Closed Tab",
        "Select Next Tab",
        "Select Previous Tab",
        "Switcher",
        // The permissions of third-party plugins (PL-15, step 5 of stage 4); the rest of what a person does to a
        // plugin is the built-in plugin `plugins` (docs/decisions/0081).
        "Answer Plugin Permission Requests…",
        // The changes of agents to the configuration (AG-4, docs/decisions/0094).
        "Roll Back Last Agent Change",
        "Undo Agent Changes",
        "Redo Agent Changes",
        "Show Agent Changes",
        // The tests of plugins, their recordings replayed (AG-11, docs/decisions/0098).
        "Run Plugin Tests",
        // The question about the download of the compiler of Rust of the ports of plugins (AG-13,
        // docs/decisions/0127).
        "Download the Rust Compiler…",
    ];
    // The actions of the editor (docs/decisions/0029) are a part of the core too.
    let registry = &running.app.registry;
    let editor = webcyclone_editor::editor_actions().into_iter().map(|id| {
        let entry = registry.find::<Command>(id).unwrap();
        registry.text("editor", &entry.value.title_key, "en")
    });
    let mut core: Vec<String> = core.into_iter().map(str::to_owned).chain(editor).collect();
    core.sort();
    let catalog = running.app.runner.catalog();
    let titles = catalog.actions(&running.context(), "en").into_iter();
    let mut titles: Vec<_> = titles.map(|action| action.title).collect();
    titles.sort();
    assert_eq!(titles, core, "the actions of the core only");
    running.open_palette();
    // As many as there are rows in sight, around the highlighted one.
    let found = running.found();
    let in_order = core.windows(found.len()).any(|rows| rows == found);
    assert!(found.len() >= 5 && in_order, "{found:?}");
    running.press("escape");
    running.open_file(FILE);
    assert!(running.tab(FILE).is_some());
    assert_eq!(running.messages(), NOTHING);
}

/// No home directory and no variable.
#[gpui_kit::test]
fn rel1_the_application_starts_without_a_configuration_directory(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let startup = Startup {
        paths: Err(ErrorCode::PathsNoConfigDirectory.error(
            "configuration directory",
            "the home directory of the user is not known",
            "a home directory",
            "set WEBCYCLONE_CONFIG_DIR",
        )),
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    let message = running.the_message();
    assert!(message.contains("the home directory of the user is not known"));
    assert!(message.contains("To fix it: set WEBCYCLONE_CONFIG_DIR"));

    if HAS_TREE {
        running.press_shortcut(TOGGLE_TREE);
        assert!(running.context().has_value("tool-window", TREE));
    }
    if HAS_THEMES {
        // There is nowhere to keep the choice.
        running.execute(TOGGLE_THEME, Vec::new());
        assert!(!running.theme().is_dark());
        let messages = running.messages();
        assert_eq!(messages.len(), 2, "{messages:?}");
        let is_about_file = |message: &String| message.contains("there is no settings file");
        assert!(messages.iter().any(is_about_file), "{messages:?}");
    }
    running.open_palette();
    running.type_text("quit");
    assert_eq!(running.found().first().map(String::as_str), Some("Quit"));
}

/// The settings of the project work without the ones of the user.
#[cfg_attr(not(feature = "builtin-themes"), ignore = "needs the themes")]
#[gpui_kit::test]
fn ui6_the_settings_of_the_project_are_read_without_the_user(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let file = webcyclone_core::Paths::project_settings(profile.project());
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, "[ui]\ntheme = \"themes.dark\"\n").unwrap();
    let no_paths = ErrorCode::PathsNoConfigDirectory.error("", "", "", "");
    let startup = Startup {
        paths: Err(no_paths),
        ..profile.startup()
    };
    assert!(profile.start_with(startup, cx).theme().is_dark());
}

/// A plugin that cannot be registered does not take the others with it.
#[gpui_kit::test]
fn rel1_the_application_starts_without_a_plugin_that_is_wrong(cx: &mut TestAppContext) {
    fn register(registry: &Registry, host: &Host) -> Vec<ApiError> {
        let mut errors = register_builtin_plugins(registry, host);
        let foreign = vec![command("foreign.one", None)];
        let plugin = test_plugin(foreign, &Log::default());
        errors.extend(registry.register(plugin, TrustLevel::BuiltIn).err());
        errors
    }
    let profile = Profile::new();
    let startup = Startup {
        register_plugins: register,
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    let message = running.the_message();
    assert!(message.contains("foreign.one"), "{message}");
    if HAS_TREE {
        assert_eq!(
            running.rows(TREE).unwrap(),
            [profile.root_row(), "src".into()]
        );
    }
    if HAS_THEMES {
        running.run_from_palette("toggle light and dark");
        assert!(running.theme().is_dark());
    }
    running.run_from_palette("quit");
    assert_eq!(running.quits.get(), 1);
}

/// A contribution that does not work is told too: the plugin is there without it.
#[gpui_kit::test]
fn ag6_a_contribution_with_a_wrong_condition_is_told(cx: &mut TestAppContext) {
    fn register(registry: &Registry, _: &Host) -> Vec<ApiError> {
        let contributions = vec![
            command("test.one", Some("editor &")),
            command("test.two", None),
            binding("Ctrl+T", "test.two", None),
        ];
        let plugin = test_plugin(contributions, &Log::default());
        registry
            .register(plugin, TrustLevel::BuiltIn)
            .err()
            .into_iter()
            .collect()
    }
    let profile = Profile::new();
    let startup = Startup {
        register_plugins: register,
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    let message = running.the_message();
    for place in [
        "plugin test, command test.one, condition",
        "plugin test, key binding Ctrl+T of test.two, keys",
    ] {
        assert!(message.contains(place), "{message}");
    }
    running.run_from_palette("test.two");
    assert!(!running.is_palette_open());
}

/// The good part of the files is used, the rest is told with its place.
#[gpui_kit::test]
fn rel1_the_application_starts_with_mistakes_in_the_files_of_the_user(cx: &mut TestAppContext) {
    let profile = Profile::new();
    std::fs::write(profile.settings(), "[ui]\ntheme = 5\n[gone]\nkey = 1\n").unwrap();
    let keymap = user_binding("f6", FIND_ACTION) + "[[bindings]]\nkeys = \"Cmd+X\"\n";
    std::fs::write(profile.keymap(), keymap).unwrap();
    let running = profile.start(cx);

    let message = running.the_message();
    assert!(message.contains("settings.toml, line 2"), "{message}");
    assert!(message.contains("setting ui.theme"), "{message}");
    // A key nobody has is not a mistake: its plugin may come back.
    assert!(!message.contains("gone"), "{message}");
    assert!(message.contains("keymap.toml, line 5"), "{message}");

    assert!(!running.theme().is_dark());
    running.press("f6");
    assert!(running.is_palette_open());
}

#[gpui_kit::test]
fn rel1_the_application_starts_with_a_file_that_cannot_be_parsed(cx: &mut TestAppContext) {
    let profile = Profile::new();
    std::fs::write(profile.settings(), "[ui\n").unwrap();
    std::fs::write(profile.keymap(), "[[bindings\n").unwrap();
    let running = profile.start(cx);
    let message = running.the_message();
    for file in ["settings.toml", "keymap.toml"] {
        assert!(message.contains(file), "{message}");
    }
    running.press_shortcut(FIND_ACTION);
    assert!(running.is_palette_open(), "the default keymap works");
}

/// Whatever is wrong, the user sees that there is more than one thing: the messages of gpui-kit lie on
/// top of each other.
#[gpui_kit::test]
fn rel1_all_that_is_wrong_at_the_start_is_in_sight(cx: &mut TestAppContext) {
    fn register(registry: &Registry, _: &Host) -> Vec<ApiError> {
        let contributions = vec![
            command("test.one", Some("editor &")),
            binding("Ctrl+T", "test.one", None),
        ];
        let plugin = test_plugin(contributions, &Log::default());
        let registered = registry.register(plugin, TrustLevel::BuiltIn);
        registered.err().into_iter().collect()
    }
    let profile = Profile::new();
    std::fs::write(profile.settings(), "[ui\n").unwrap();
    let line = "[[bindings]]\nkeys = \"Cmd+X\"\ncommand = \"a.b\"\n";
    std::fs::write(profile.keymap(), line.repeat(20)).unwrap();
    let startup = Startup {
        register_plugins: register,
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    let message = running.the_message();
    for part in [
        "plugin test, command test.one, condition",
        "settings.toml, line 1",
        "keymap.toml, line 2",
    ] {
        assert!(message.contains(part), "{part} is not in {message}");
    }
    // 20 in the file, the key binding of the plugin and the two others.
    assert!(message.ends_with("And 18 more"), "{message}");

    let (card, window) = running.update(|window, _| {
        let card = window.find(webcyclone_ui::MESSAGE_ID);
        assert!(card.visible());
        (card.bounds(), window.find("main-window").bounds())
    });
    assert!(window.contains(&card.origin), "{card:?}");
    assert!(window.contains(&card.bottom_right()), "{card:?}");
}

/// One message, however many mistakes a file has.
#[gpui_kit::test]
fn ag6_many_mistakes_are_one_message(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let line = "[[bindings]]\nkeys = \"Cmd+X\"\ncommand = \"a.b\"\n";
    std::fs::write(profile.keymap(), line.repeat(20)).unwrap();
    let message = profile.start(cx).the_message();
    assert!(message.ends_with("And 15 more"), "{message}");
    assert_eq!(message.lines().count(), 6, "{message}");
}

/// What the user has to correct stays on the screen until it is closed.
#[gpui_kit::test]
fn rel1_what_is_wrong_at_the_start_stays_on_the_screen(cx: &mut TestAppContext) {
    let profile = Profile::new();
    std::fs::write(profile.settings(), "[ui\n").unwrap();
    let running = profile.start(cx);
    for _ in 0..200 {
        let cx = running.cx.borrow();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(100));
        cx.run_until_parked();
    }
    running.settle();
    assert_eq!(running.messages().len(), 1);
}

/// The application says it itself: a build may have no plugin that shows the project (AR-1).
#[gpui_kit::test]
fn rel1_a_project_that_cannot_be_read_is_told(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let closed = profile.project().join("closed");
    std::fs::create_dir(&closed).unwrap();
    let set_mode = |mode| {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    set_mode(0o000);
    for (project, message) in [
        ("missing", "there is no such directory"),
        (FILE, "it is not a directory"),
        (
            "closed",
            "the system does not let the application read it: Permission denied",
        ),
    ] {
        for register_plugins in [register_builtin_plugins, |_: &_, _: &_| Vec::new()] {
            let project = profile.project().join(project);
            let startup = Startup {
                project: project.clone(),
                register_plugins,
                ..profile.startup()
            };
            let running = profile.start_with(startup, cx);
            let told = running.the_message();
            let expected = format!("project {}: {message}", project.display());
            assert!(told.contains(&expected), "{told}");
            assert_eq!(told.matches("project /").count(), 1, "{told}");
            // The rest works.
            running.run_from_palette("quit");
            assert_eq!(running.quits.get(), 1);
        }
    }
    set_mode(0o700);
}

#[cfg_attr(
    not(feature = "builtin-project-tree"),
    ignore = "needs the project tree"
)]
#[gpui_kit::test]
fn rel1_a_project_that_does_not_exist_is_told_in_the_tree_too(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let startup = Startup {
        project: profile.project().join("missing"),
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    let told = running.update(|window, _| {
        let panel = window.within(tool_window_element_id(TREE));
        panel.find("message").label().unwrap().to_owned()
    });
    assert!(told.contains("there is no such directory"), "{told}");
    if HAS_THEMES {
        running.run_from_palette("toggle light");
        assert!(running.theme().is_dark());
    }
}

/// AR-4: a disk that does not answer does not keep the window.
#[gpui_kit::test]
fn ar4_the_window_does_not_wait_for_the_project(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start_and_look(profile.startup(), cx);
    running.update(|window, cx| window.render_frame(cx));
    assert!(
        running.app.project_checked.is_empty(),
        "no task has run yet"
    );
    running.settle();
    assert_eq!(running.app.project_checked.try_recv(), Ok(Ok(())));
}

/// There is nothing to open.
#[gpui_kit::test]
fn rel1_without_a_path_of_the_project_the_start_is_an_error(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let startup = Startup {
        project: std::path::PathBuf::new(),
        ..profile.startup()
    };
    let error = cx.update(|cx| start(startup, |_| {}, cx)).err().unwrap();
    assert!(
        error.to_string().contains("project.invalid-root"),
        "{error}"
    );
    assert_eq!(cx.windows(), []);
}

/// A path as it is given on the command line.
#[gpui_kit::test]
fn ui2_a_relative_project_is_found_from_the_current_directory(cx: &mut TestAppContext) {
    // The current directory is in the repository of WebCyclone: the plugin git reads it on threads of its own
    // (docs/decisions/0053).
    cx.executor().allow_parking();
    let profile = Profile::new();
    let startup = Startup {
        project: ".".into(),
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    if HAS_TREE {
        let rows = running.rows(TREE).unwrap();
        assert!(rows.contains(&"Cargo.toml".to_owned()), "{rows:?}");
    }
    let cx = running.cx.borrow();
    let project = cx.read_entity(&running.app.main_window, |main_window, _| {
        main_window.project().to_owned()
    });
    assert_eq!(project, std::env::current_dir().unwrap());
    drop(cx);
    running.open_file("src/main.rs");
    assert!(running.tab("src/main.rs").is_some());
}

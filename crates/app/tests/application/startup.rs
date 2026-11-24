//! Startup: what the application does before the user, and what it starts without (REL-1).

use gpui_kit::{AppContext as _, TestAppContext, test::TestWindowExt as _};
use webcyclone_app::{Startup, register_builtin_plugins, start};
use webcyclone_core::{
    ErrorCode, Registry, TrustLevel,
    api::{Host, errors::ApiError, values::Value},
};
use webcyclone_ui::{FIND_ACTION, THEME_SETTING, tool_window_element_id};

use crate::support::{
    FILE, HAS_THEMES, HAS_TREE, Log, Profile, TOGGLE_THEME, TOGGLE_TREE, TREE, binding, command,
    test_plugin, user_binding,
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
        assert_eq!(running.rows(TREE).unwrap(), ["src"]);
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
    let mut expected = vec!["app", "editor", "ui"];
    expected.extend(HAS_TREE.then_some("project-tree"));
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
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    running.open_palette();
    assert_eq!(running.found(), ["Find Action", "Quit"]);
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
    let messages = running.messages();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("the home directory of the user is not known"));
    assert!(messages[0].contains("To fix it: set WEBCYCLONE_CONFIG_DIR"));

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
    assert!(running.found().contains(&"Quit".to_owned()));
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
    let messages = running.messages();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("foreign.one"), "{messages:?}");
    if HAS_TREE {
        assert_eq!(running.rows(TREE).unwrap(), ["src"]);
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
    let messages = running.messages().join("\n");
    for place in [
        "plugin test, command test.one, condition",
        "plugin test, key binding Ctrl+T of test.two, keys",
    ] {
        assert!(messages.contains(place), "{messages}");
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

    let messages = running.messages();
    assert_eq!(messages.len(), 2, "{messages:?}");
    let about = |file: &str| {
        let mut messages = messages.iter();
        messages.find(|message| message.contains(file)).expect(file)
    };
    let settings = about("settings.toml, line 2");
    assert!(settings.contains("setting ui.theme"), "{settings}");
    // A key nobody has is not a mistake: its plugin may come back.
    assert!(!settings.contains("gone"), "{settings}");
    assert!(about("keymap.toml").contains("line 5"), "{messages:?}");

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
    assert_eq!(running.messages().len(), 2, "{:?}", running.messages());
    running.press_shortcut(FIND_ACTION);
    assert!(running.is_palette_open(), "the default keymap works");
}

/// One message for a file, however many mistakes it has.
#[gpui_kit::test]
fn ag6_many_mistakes_are_one_message(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let line = "[[bindings]]\nkeys = \"Cmd+X\"\ncommand = \"a.b\"\n";
    std::fs::write(profile.keymap(), line.repeat(20)).unwrap();
    let running = profile.start(cx);
    let messages = running.messages();
    assert_eq!(messages.len(), 1);
    assert!(messages[0].ends_with("And 15 more"), "{messages:?}");
    assert_eq!(messages[0].lines().count(), 6, "{messages:?}");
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

#[cfg_attr(
    not(feature = "builtin-project-tree"),
    ignore = "needs the project tree"
)]
#[gpui_kit::test]
fn rel1_a_project_that_does_not_exist_is_told_in_the_tree(cx: &mut TestAppContext) {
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
    assert_eq!(running.messages(), NOTHING);
    if HAS_THEMES {
        running.run_from_palette("toggle light");
        assert!(running.theme().is_dark());
    }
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

//! Where the parts of the application meet: each seam works with the real parts on both sides.

use gpui_kit::{
    Action as _, Focusable as _, TestAppContext, component::ThemeMode, test::TestWindowExt as _,
};
use webcyclone_core::{
    SettingsLayer,
    api::{commands::Argument, settings::Settings as _, values::Value},
};
use webcyclone_ui::{
    FIND_ACTION, SELECT_THEME, THEME_SETTING, commands::RunCommand, tool_window_element_id,
};

use crate::support::{
    FILE, HAS_TREE, Profile, Running, TOGGLE_THEME, TOGGLE_TREE, TREE, binding, command, take,
    user_binding,
};

const NOTHING: [&str; 0] = [];
const DARK: &str = "themes.dark";
const LIGHT: &str = "themes.light";

fn select_theme(running: &Running, theme: &str) {
    running.execute(SELECT_THEME, vec![Argument::new("theme", theme)]);
}

fn is_dark(running: &Running) -> bool {
    running.theme().is_dark()
}

fn write_settings(profile: &Profile, theme: &str) {
    let text = format!("[ui]\ntheme = \"{theme}\"\n");
    std::fs::write(profile.settings(), text).unwrap();
}

/// What the theme plugin says, not what gpui-kit has on its own.
fn has_colors_of_a_plugin(running: &Running, mode: ThemeMode) -> bool {
    let applied = running.theme().background;
    let cx = running.cx.borrow();
    let own = cx.new_app();
    own.update(|cx| {
        gpui_kit::init(cx);
        gpui_kit::component::Theme::change(mode, None, cx);
        gpui_kit::component::Theme::global(cx).background != applied
    })
}

// The theme and the settings.

#[cfg_attr(not(feature = "builtin-themes"), ignore = "needs the themes")]
#[gpui_kit::test]
fn ui5_the_choice_of_a_theme_survives_a_restart(cx: &mut TestAppContext) {
    let profile = Profile::new();
    {
        let running = profile.start(cx);
        assert!(!is_dark(&running));
        running.execute(TOGGLE_THEME, Vec::new());
        assert!(is_dark(&running));
        assert!(has_colors_of_a_plugin(&running, ThemeMode::Dark));
        let written = std::fs::read_to_string(profile.settings()).unwrap();
        assert_eq!(written, "[ui]\ntheme = \"themes.dark\"\n");
    }
    {
        let running = profile.start(cx);
        assert!(is_dark(&running), "it is dark after a restart");
        running.execute(TOGGLE_THEME, Vec::new());
        assert!(!is_dark(&running));
        assert_eq!(running.setting(THEME_SETTING), Value::from(LIGHT));
    }
    assert!(!is_dark(&profile.start(cx)));
}

#[cfg_attr(not(feature = "builtin-themes"), ignore = "needs the themes")]
#[gpui_kit::test]
fn ui5_a_theme_is_written_to_the_file_of_the_user(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let text = "# mine\n[other]\nkey = 1\n";
    std::fs::create_dir_all(profile.settings().parent().unwrap()).unwrap();
    std::fs::write(profile.settings(), text).unwrap();
    let running = profile.start(cx);
    select_theme(&running, DARK);
    let written = std::fs::read_to_string(profile.settings()).unwrap();
    assert!(written.starts_with(text), "{written}");
    assert!(
        written.contains("[ui]\ntheme = \"themes.dark\""),
        "{written}"
    );
    let in_project = webcyclone_core::Paths::project_settings(profile.project());
    assert!(!in_project.exists());
}

/// Whoever changed the setting: here the file, at the start and later.
#[cfg_attr(not(feature = "builtin-themes"), ignore = "needs the themes")]
#[gpui_kit::test]
fn ui5_the_theme_follows_the_settings_file(cx: &mut TestAppContext) {
    let profile = Profile::new();
    write_settings(&profile, DARK);
    let running = profile.start(cx);
    assert!(is_dark(&running), "after the first reading");
    write_settings(&profile, LIGHT);
    assert!(is_dark(&running), "nobody read the file again");
    running.read_files_again();
    assert!(!is_dark(&running));
    assert!(has_colors_of_a_plugin(&running, ThemeMode::Light));
    std::fs::remove_file(profile.settings()).unwrap();
    running.read_files_again();
    assert!(!has_colors_of_a_plugin(&running, ThemeMode::Light));
    assert_eq!(running.messages(), NOTHING);
}

/// The file of the project is stronger than the one of the user.
#[cfg_attr(not(feature = "builtin-themes"), ignore = "needs the themes")]
#[gpui_kit::test]
fn ui6_the_project_decides_about_the_theme(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let in_project = webcyclone_core::Paths::project_settings(profile.project());
    std::fs::create_dir_all(in_project.parent().unwrap()).unwrap();
    std::fs::write(&in_project, "[ui]\ntheme = \"themes.dark\"\n").unwrap();
    write_settings(&profile, LIGHT);
    let running = profile.start(cx);
    assert!(is_dark(&running));
    std::fs::remove_file(&in_project).unwrap();
    running.read_files_again();
    assert!(!is_dark(&running));
}

#[cfg_attr(not(feature = "builtin-themes"), ignore = "needs the themes")]
#[gpui_kit::test]
fn ui5_a_change_of_another_setting_is_not_a_change_of_the_theme(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    select_theme(&running, DARK);
    let red = gpui_kit::red();
    running.update(|_, cx| gpui_kit::component::Theme::update(cx, |theme| theme.caret = red));
    let set = running
        .app
        .settings
        .set(SettingsLayer::User, THEME_SETTING, DARK);
    set.unwrap().detach();
    running.settle();
    assert_eq!(running.theme().caret, red, "nothing is applied again");
}

#[cfg_attr(not(feature = "builtin-themes"), ignore = "needs the themes")]
#[gpui_kit::test]
fn ui5_a_theme_nobody_has_is_the_standard_look(cx: &mut TestAppContext) {
    let profile = Profile::new();
    write_settings(&profile, "gone.theme");
    let running = profile.start(cx);
    assert!(!is_dark(&running));
    assert_eq!(running.setting(THEME_SETTING), Value::from("gone.theme"));
    // The value is not lost while the plugin is away.
    write_settings(&profile, DARK);
    running.read_files_again();
    running.app.registry.unregister("themes").unwrap();
    running.settle();
    assert!(!is_dark(&running));
    assert_eq!(running.setting(THEME_SETTING), Value::from(DARK));
}

/// The file has a mistake: the user is told, the file is not overwritten.
#[cfg_attr(not(feature = "builtin-themes"), ignore = "needs the themes")]
#[gpui_kit::test]
fn ui6_a_theme_that_cannot_be_written_is_told(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx);
    std::fs::create_dir_all(profile.settings().parent().unwrap()).unwrap();
    std::fs::write(profile.settings(), "[ui\n").unwrap();
    running.execute(TOGGLE_THEME, Vec::new());
    assert!(!is_dark(&running), "it is taken back");
    let messages = running.messages();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(
        messages[0].contains("settings.toml, line 1"),
        "{messages:?}"
    );
    let text = std::fs::read_to_string(profile.settings()).unwrap();
    assert_eq!(text, "[ui\n");
}

// The project and the editor.

#[cfg_attr(
    not(feature = "builtin-project-tree"),
    ignore = "needs the project tree"
)]
#[gpui_kit::test]
fn ui2_a_file_opens_from_the_tree_by_enter_and_by_a_double_click(cx: &mut TestAppContext) {
    let profile = Profile::new();
    std::fs::write(profile.project().join("README.md"), "# Read me\n").unwrap();
    let running = profile.start(cx);
    let root = profile.root_row();
    assert_eq!(
        running.rows(TREE).unwrap(),
        [root, "src".into(), "README.md".into()]
    );

    running.press_shortcut(TOGGLE_TREE);
    // The root of the project, then `src`.
    running.press("down down right");
    running.press("down enter");
    let tab = running.tab(FILE).expect("Enter opens the file");
    running.update(|window, cx| {
        assert!(tab.read(cx).focus_handle(cx).is_focused(window));
        let text = tab.read(cx).editor().read(cx).text().to_string();
        assert_eq!(text, "let a;\n");
    });

    running.click_row(TREE, "README.md", 1);
    assert!(running.tab("README.md").is_none(), "one click selects");
    running.click_row(TREE, "README.md", 2);
    assert!(running.tab("README.md").is_some());
    assert!(running.context().contains("editor"));
    assert_eq!(running.messages(), NOTHING);
}

/// The path of the project is resolved in one place, by the rules of `project.wit`.
#[gpui_kit::test]
fn ag6_what_cannot_be_opened_is_told_to_the_user(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx);
    for (path, message) in [
        ("missing.ts", "there is no such file"),
        ("../outside.ts", "the path leads out of the project"),
        ("src//main.ts", "is not a name"),
        ("src", "it is a directory"),
    ] {
        let before = running.messages();
        running.open_file(path);
        let messages = running.messages();
        let new: Vec<_> = messages
            .iter()
            .filter(|message| !before.contains(message))
            .collect();
        assert_eq!(new.len(), 1, "{path}: {messages:?}");
        assert!(new[0].contains(message), "{path}: {new:?}");
        assert!(new[0].contains(path), "{path}: {new:?}");
    }
    running.open_file(FILE);
    assert!(running.tab(FILE).is_some(), "the application works");
}

/// The file was removed after the tree was read.
#[cfg_attr(
    not(feature = "builtin-project-tree"),
    ignore = "needs the project tree"
)]
#[gpui_kit::test]
fn ag6_a_file_of_the_tree_that_is_gone_is_told_to_the_user(cx: &mut TestAppContext) {
    let profile = Profile::new();
    std::fs::write(profile.project().join("gone.ts"), "").unwrap();
    let running = profile.start(cx);
    std::fs::remove_file(profile.project().join("gone.ts")).unwrap();
    running.click_row(TREE, "gone.ts", 2);
    let messages = running.messages();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("gone.ts"), "{messages:?}");
    running.click_row(TREE, "gone.ts", 2);
    assert_eq!(running.messages(), messages, "the same is told once");
}

// Commands, keys and contexts.

#[cfg_attr(
    not(feature = "builtin-project-tree"),
    ignore = "needs the project tree"
)]
#[gpui_kit::test]
fn ui2_the_keys_of_the_tree_show_focus_and_hide_it(cx: &mut TestAppContext) {
    let keys = if cfg!(target_os = "macos") {
        "cmd-1"
    } else {
        "alt-1"
    };
    let running = Profile::new().start(cx);
    running.open_file(FILE);
    assert!(running.rows(TREE).is_some(), "it is there from the start");
    running.press(keys);
    assert!(running.context().has_value("tool-window", TREE));
    running.press(keys);
    assert_eq!(running.rows(TREE), None);
    assert!(running.context().contains("editor"), "the focus goes back");
    running.press(keys);
    assert!(running.rows(TREE).is_some());
    assert!(running.context().has_value("tool-window", TREE));
}

/// A plugin writes the id of a window in its condition as it is.
#[cfg_attr(
    not(feature = "builtin-project-tree"),
    ignore = "needs the project tree"
)]
#[gpui_kit::test]
fn ui1_a_condition_of_a_plugin_sees_the_tool_window_of_another(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    let in_tree = "tool-window == project-tree.project && tool-window-content == tree";
    let log = running.register(vec![
        command("test.in-tree", Some(in_tree)),
        command("test.in-editor", Some("editor")),
        command("test.anywhere", None),
        binding("f6", "test.in-tree", None),
        binding("f7", "test.in-editor", None),
        binding("f8", "test.anywhere", Some("main-window && !editor")),
    ]);
    let pressed = || {
        running.press("f6 f7 f8");
        // Commands do not wait for each other.
        let mut ran = take(&log);
        ran.sort();
        ran
    };
    assert_eq!(pressed(), ["test.anywhere"], "in the window");
    running.focus_tool_window(TREE);
    assert_eq!(pressed(), ["test.anywhere", "test.in-tree"], "in the tree");
    running.open_file(FILE);
    assert_eq!(pressed(), ["test.in-editor"], "in the editor");
    assert_eq!(running.messages(), NOTHING);
}

/// The keys of the panels and of gpui-kit are not a part of the keymap.
#[cfg_attr(
    not(feature = "builtin-project-tree"),
    ignore = "needs the project tree"
)]
#[gpui_kit::test]
fn ui1_a_new_keymap_leaves_the_keys_of_the_components(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx);
    let log = running.register(vec![command("test.one", None)]);
    running.open_file(FILE);
    let tab = running.tab(FILE).unwrap();
    for (number, keys) in ["f6", "f7", "f8"].into_iter().enumerate() {
        std::fs::write(profile.keymap(), user_binding(keys, "test.one")).unwrap();
        running.read_files_again();
        running.press(keys);
        assert_eq!(take(&log), ["test.one"], "the keymap is the new one");

        // The panel: its own keys.
        running.focus_tool_window(TREE);
        // The root of the project and `src`, expanded or not.
        let expanded = running.rows(TREE).unwrap().len() > 2;
        running.press(if expanded { "left" } else { "down down right" });
        assert_ne!(running.rows(TREE).unwrap().len() > 2, expanded, "{number}");

        // gpui-kit: the editor and the palette.
        running.update(|window, cx| {
            let focus = tab.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        });
        running.type_text("x");
        running.press("backspace");
        let text = running.update(|_, cx| tab.read(cx).editor().read(cx).text().to_string());
        assert_eq!(text, "let a;\n", "{number}");
        running.open_palette();
        let first = running.highlighted();
        running.press("down");
        assert_ne!(running.highlighted(), first, "{number}");
        running.press("escape");
        assert!(!running.is_palette_open(), "{number}");
    }
}

/// A menu or a button may ask for what is not there.
#[gpui_kit::test]
fn ui1_a_command_that_is_not_started_is_told_to_the_user(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    running.register(vec![command("test.in-editor", Some("editor"))]);
    let choose = |command: &'static str| {
        running.update(|window, cx| {
            window.dispatch_action(RunCommand::new(command).boxed_clone(), cx);
        });
        running.settle();
        running.messages()
    };
    running.update(|window, _| window.activate_window());
    let messages = choose("test.none");
    assert_eq!(messages.len(), 1);
    assert!(
        messages[0].contains("there is no such command"),
        "{messages:?}"
    );
    let messages = choose("test.in-editor");
    assert_eq!(messages.len(), 2, "{messages:?}");
    let told = messages
        .iter()
        .find(|message| message.contains("test.in-editor"));
    assert!(told.unwrap().contains("not available"), "{messages:?}");
    running.open_palette();
    assert!(running.is_palette_open(), "the application works");
}

/// What is told is a text of the resources around the diagnostic (QA-4).
#[gpui_kit::test]
fn qa4_the_texts_of_a_message_are_resources(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    running.open_file("missing.ts");
    assert_eq!(
        running.messages(),
        ["document missing.ts: there is no such file. \
             To fix it: read the directory again: the file was removed or renamed."]
    );
    for (key, text) in [
        ("messages.command_refused", "The action cannot be run"),
        ("messages.command_failed", "The action did not work"),
        (
            "messages.not_used",
            "Something does not work as it is set up",
        ),
        ("commands.find_action", "Find Action"),
    ] {
        assert_eq!(running.app.registry.text("ui", key, "en"), text);
    }
}

/// REL-1: the plugin whose command failed is still there.
#[gpui_kit::test]
fn rel1_a_message_goes_away_and_the_window_stays(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    running.open_file("missing.ts");
    assert_eq!(running.messages().len(), 1);
    for _ in 0..200 {
        let cx = running.cx.borrow();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(50));
        cx.run_until_parked();
    }
    running.settle();
    assert_eq!(running.messages(), NOTHING);
    let main_window = running.update(|window, _| window.find("main-window"));
    assert!(main_window.visible());
    if HAS_TREE {
        let panel = running.update(|window, _| window.find(tool_window_element_id(TREE)));
        assert!(panel.visible());
    }
}

/// The service of the host and the palette run the same commands.
#[gpui_kit::test]
fn ui1_a_plugin_can_open_the_palette(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    running.execute(FIND_ACTION, Vec::new());
    assert!(running.is_palette_open());
    assert_eq!(
        running.app.settings.get(THEME_SETTING.into()),
        Ok(Value::from(""))
    );
}

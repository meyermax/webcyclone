//! Find Action (UI-4): the palette with all actions.

use gpui_kit::{
    Focusable as _, Keystroke, TestAppContext, component::kbd::Kbd, test::TestWindowExt as _,
};
use webcyclone_core::{Keys, api::commands::Command};
use webcyclone_ui::{FIND_ACTION, FIND_ACTION_ID, OPEN_KEYMAP_FILE, commands::keystrokes};

use crate::support::{
    FILE, HAS_THEMES, HAS_TREE, Profile, Running, TOGGLE_THEME, TOGGLE_TREE, TREE, binding,
    command, plugins_with_actions, take, user_binding,
};

const NOTHING: [&str; 0] = [];

/// The shortcut as the palette shows it.
fn shown(keys: &str) -> Option<String> {
    let keys = keystrokes(&Keys::parse(keys).unwrap());
    let keys: Vec<String> = keys.iter().map(Kbd::format).collect();
    Some(keys.join(" "))
}

fn title(running: &Running, command: &str) -> String {
    let entry = running.app.registry.find::<Command>(command).unwrap();
    let plugin = entry.plugin.as_str();
    running
        .app
        .registry
        .text(plugin, &entry.value.title_key, "en")
}

/// Commands with required parameters are not actions (docs/decisions/0008). That every action is found
/// is checked by the scenario.
#[gpui_kit::test]
fn ui4_the_palette_lists_the_actions_by_their_titles(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    let commands = running.app.registry.all::<Command>().into_iter();
    let is_action = |command: &Command| command.parameters.iter().all(|one| !one.required);
    let actions = commands.filter(|command| is_action(&command.value));
    let mut titles: Vec<_> = actions
        .map(|action| title(&running, &action.value.id))
        .collect();
    titles.sort();
    running.open_palette();
    let found = running.found();
    let expected = plugins_with_actions();
    // The rows in sight are the ones around the highlighted action, in the order of their titles.
    let in_order = titles.windows(found.len()).any(|rows| rows == found);
    assert!(found.len() >= expected && in_order, "{found:?}");
    // The editor has no document here: its actions are not available, and the first one that is is
    // highlighted.
    let catalog = running.app.runner.catalog();
    let available = catalog.actions(&running.context(), "en").into_iter();
    let available: Vec<_> = available.filter(|action| action.is_available).collect();
    let first = found
        .iter()
        .find(|title| available.iter().any(|action| &action.title == *title));
    assert_eq!(running.highlighted().as_ref(), first);
    running.press("escape");

    for (query, is_there) in [
        ("Find Action", true),
        ("Quit", true),
        ("Toggle Project Tree", HAS_TREE),
        ("Toggle Light and Dark Theme", HAS_THEMES),
        ("Open File", false),
        ("Select Theme", false),
    ] {
        running.open_palette();
        running.type_text(query);
        assert_eq!(
            running.found().contains(&query.to_owned()),
            is_there,
            "{query}"
        );
        running.press("escape");
    }
}

/// The default keymap of the platform.
#[gpui_kit::test]
fn ui1_the_default_keys_open_the_palette(cx: &mut TestAppContext) {
    let keys = if cfg!(target_os = "macos") {
        "cmd-shift-a"
    } else {
        "ctrl-shift-a"
    };
    let running = Profile::new().start(cx);
    running.press(keys);
    assert!(running.is_palette_open());
}

#[cfg_attr(
    not(all(feature = "builtin-project-tree", feature = "builtin-themes")),
    ignore = "needs the project tree and the themes"
)]
#[gpui_kit::test]
fn ui4_the_query_finds_the_best_match_and_enter_runs_it(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    let log = running.register(vec![
        command("test.tree", None),
        command("test.other", None),
    ]);
    for (query, found) in [
        // "oth" alone finds "Close Other Tabs" of the editor first (step 10): the word starts there.
        ("test oth", &["Test.other"][..]),
        ("TRE ", &["Test.tree", "Toggle Project Tree"]),
        ("tree project", &["Toggle Project Tree"]),
        ("tpt", &["Toggle Project Tree"]),
    ] {
        running.open_palette();
        running.type_text(query);
        let first: Vec<_> = running.found().into_iter().take(found.len()).collect();
        assert_eq!(first, found, "{query}");
        assert_eq!(running.highlighted().as_deref(), Some(found[0]), "{query}");
        running.press("escape");
    }
    running.run_from_palette("test other");
    assert_eq!(take(&log), ["test.other"]);
    assert!(!running.is_palette_open());

    // Nothing matches: there is nothing to run.
    running.run_from_palette("nothing like that");
    assert!(running.is_palette_open());
    assert_eq!(running.found(), NOTHING);
    assert_eq!(take(&log), NOTHING);
}

#[gpui_kit::test]
fn ui4_the_arrows_and_the_mouse_choose_another_action(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    let log = running.register(vec![command("test.one", None), command("test.two", None)]);
    running.open_palette();
    running.type_text("test.");
    assert_eq!(running.found(), ["Test.one", "Test.two"]);
    running.press("down");
    assert_eq!(running.highlighted().as_deref(), Some("Test.two"));
    running.press("enter");
    assert_eq!(take(&log), ["test.two"]);

    running.open_palette();
    running.type_text("test.");
    running.click_in_palette("Test.two");
    assert_eq!(take(&log), ["test.two"]);
    assert!(!running.is_palette_open());
}

/// The keys come one after another, no task runs between them.
#[gpui_kit::test]
fn ui4_enter_right_after_typing_runs_what_was_typed(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    let log = running.register(vec![command("test.one", None), command("test.two", None)]);
    running.open_palette();
    for key in ["t", "w", "o", "enter"] {
        let key = Keystroke::parse(key).unwrap().with_simulated_ime();
        running.update(|window, cx| window.dispatch_keystroke(key, cx));
    }
    running.settle();
    assert_eq!(take(&log), ["test.two"]);
}

#[cfg_attr(
    not(all(feature = "builtin-project-tree", feature = "builtin-themes")),
    ignore = "needs the project tree and the themes"
)]
#[gpui_kit::test]
fn ui4_the_strongest_shortcut_is_shown(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let file = user_binding("ctrl-alt-f1", TOGGLE_TREE)
        + &user_binding("ctrl-k ctrl-t", TOGGLE_THEME)
        + &user_binding("f9", "test.one");
    std::fs::write(profile.keymap(), file).unwrap();
    let running = profile.start(cx);
    running.register(vec![
        command("test.one", None),
        command("test.two", Some("tool-window")),
        binding("f7", "test.one", None),
        binding("f8", "test.two", None),
    ]);
    for (command, keys) in [
        // Of the user, over the one of the plugin.
        (TOGGLE_TREE, shown("ctrl-alt-f1")),
        ("test.one", shown("f9")),
        // The whole chord.
        (TOGGLE_THEME, shown("ctrl-k ctrl-t")),
        // It does not work in the palette or where the user was, it is still the shortcut.
        ("test.two", shown("f8")),
        (
            FIND_ACTION,
            shown(&running.shortcut(FIND_ACTION).to_string()),
        ),
    ] {
        let title = title(&running, command);
        // More actions than rows in sight.
        running.open_palette();
        running.type_text(&title);
        assert_eq!(running.shown_shortcut(&title), keys, "{command}");
        running.press("escape");
    }
    // An action without a shortcut by default.
    let running = Profile::new().start(cx);
    running.open_palette();
    let keymap_file = title(&running, OPEN_KEYMAP_FILE);
    // More actions than rows in sight.
    running.type_text(&keymap_file);
    assert_eq!(running.shown_shortcut(&keymap_file), None);
}

#[gpui_kit::test]
fn ui4_escape_closes_the_palette_and_the_focus_is_where_it_was(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    let close_and_compare = |place: &str| {
        for query in ["", "tree"] {
            let before = running.context();
            running.open_palette();
            assert_ne!(running.context(), before, "the palette has the focus");
            running.type_text(query);
            running.press("escape");
            assert!(!running.is_palette_open(), "{place}, query `{query}`");
            assert_eq!(running.context(), before, "{place}, query `{query}`");
        }
    };
    close_and_compare("window");
    if HAS_TREE {
        running.focus_tool_window(TREE);
        close_and_compare("tool window");
    }
    running.open_file(FILE);
    close_and_compare("editor");

    // The keys go there too.
    let tab = running.tab(FILE).unwrap();
    running.type_text("// ");
    let text = running.update(|_, cx| tab.read(cx).editor().read(cx).text().to_string());
    assert_eq!(text, "// let a;\n");
}

#[gpui_kit::test]
fn ui4_a_click_outside_closes_the_palette(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    if HAS_TREE {
        running.focus_tool_window(TREE);
    }
    let before = running.context();
    running.open_palette();
    running.update(|window, cx| {
        let outside = gpui_kit::point(gpui_kit::px(700.), gpui_kit::px(800.));
        window.click_at("main-window", outside, cx);
    });
    running.settle();
    assert!(!running.is_palette_open());
    assert_eq!(running.context(), before);
    running.open_palette();
    running.press("escape");
    assert_eq!(running.context(), before, "it opens again");
}

/// The query of the last time is not kept.
/// A plugin that names `main-window` leaves the keys of the palette alone. One that does not has them in
/// the palette too: its bindings are stronger than the ones of the components (docs/decisions/0016).
#[gpui_kit::test]
fn ui1_a_binding_for_the_main_window_leaves_the_palette_its_keys(cx: &mut TestAppContext) {
    let keys = ["enter", "escape", "down", "a", "backspace"];
    for (condition, is_taken) in [
        (Some("main-window"), false),
        (Some("main-window && !editor"), false),
        (None, true),
        (Some("!editor"), true),
    ] {
        for keys in keys {
            let running = Profile::new().start(cx);
            let binding = binding(keys, "test.one", condition);
            let log = running.register(vec![command("test.one", None), binding]);
            running.open_palette();
            running.type_text("nothing like that");
            running.press(keys);
            let ran = !take(&log).is_empty();
            assert_eq!(ran, is_taken, "{keys}, condition {condition:?}");
            let is_closed = !is_taken && keys == "escape";
            assert_eq!(running.is_palette_open(), !is_closed, "{keys}");
        }
    }
}

#[gpui_kit::test]
fn ui4_the_palette_opens_with_an_empty_query_and_only_once(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    running.open_palette();
    let all = running.found();
    running.type_text("quit");
    running.press_shortcut(FIND_ACTION);
    assert!(running.is_palette_open());
    // `Quick Documentation` has the letters of `quit` too.
    let found = running.found();
    assert_eq!(
        found.first().map(String::as_str),
        Some("Quit"),
        "it is open already"
    );
    assert_eq!(
        running.update(|window, _| window.find_all(FIND_ACTION_ID).len()),
        1
    );
    running.press("escape");
    assert!(!running.is_palette_open());
    running.open_palette();
    assert_eq!(running.found(), all);
}

/// The context of the actions is the one before the palette took the focus.
#[cfg_attr(
    not(feature = "builtin-project-tree"),
    ignore = "needs the project tree"
)]
#[gpui_kit::test]
fn ui4_an_action_is_available_where_the_focus_was(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    let condition = Some("tool-window == project-tree.project");
    let log = running.register(vec![
        command("test.in-tree", condition),
        command("test.in-editor", Some("editor")),
        command("test.tree", None),
    ]);
    running.focus_tool_window(TREE);
    running.run_from_palette("test.in-tree");
    assert_eq!(take(&log), ["test.in-tree"]);

    // It is there by its name, and it cannot be run.
    running.open_palette();
    running.type_text("test.in-editor");
    assert_eq!(running.found(), ["Test.in-editor"]);
    assert_eq!(running.highlighted(), None);
    running.press("enter");
    running.click_in_palette("Test.in-editor");
    assert!(running.is_palette_open());
    running.press("escape");
    assert_eq!(take(&log), NOTHING);

    running.open_file(FILE);
    running.run_from_palette("test.in-editor");
    assert_eq!(take(&log), ["test.in-editor"]);
    // The best match is not available: the highlight does not stay on it.
    running.open_palette();
    running.type_text("test.tree");
    running.press("enter");
    assert_eq!(take(&log), ["test.tree"]);
    assert_eq!(running.messages(), NOTHING);
}

#[gpui_kit::test]
fn ui4_the_list_follows_the_plugins(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    running.open_palette();
    running.type_text("test.");
    assert_eq!(running.found(), NOTHING);

    running.register(vec![command("test.two", None)]);
    assert_eq!(running.found(), ["Test.two"]);
    assert_eq!(running.highlighted().as_deref(), Some("Test.two"));
    let later = running
        .app
        .registry
        .contribute("test", command("test.later", None));
    running.settle();
    // The new one comes first in the list; the highlight stays on the same action.
    assert_eq!(running.found(), ["Test.later", "Test.two"]);
    assert_eq!(running.highlighted().as_deref(), Some("Test.two"));

    running.app.registry.withdraw(later.unwrap()).unwrap();
    running.settle();
    assert_eq!(running.found(), ["Test.two"]);
    running.app.registry.unregister("test").unwrap();
    running.settle();
    assert_eq!(running.found(), NOTHING);
    running.press("enter");
    assert!(running.is_palette_open(), "there is nothing to run");
}

#[gpui_kit::test]
fn ui4_the_list_follows_the_keymap(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx);
    running.register(vec![command("test.one", None)]);
    running.open_palette();
    running.type_text("test.");
    let title = title(&running, "test.one");
    assert_eq!(running.shown_shortcut(&title), None);
    for keys in ["f6", "ctrl-k f6"] {
        std::fs::write(profile.keymap(), user_binding(keys, "test.one")).unwrap();
        running.read_files_again();
        assert_eq!(running.shown_shortcut(&title), shown(keys));
    }
    std::fs::remove_file(profile.keymap()).unwrap();
    running.read_files_again();
    assert_eq!(running.shown_shortcut(&title), None);
    assert_eq!(running.found(), [title], "the query is the same");
}

/// The user runs what they see. A frame may be late.
#[gpui_kit::test]
fn ui4_the_list_changes_and_enter_runs_what_is_on_the_screen(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    let log = running.register(vec![command("test.a", None), command("test.b", None)]);
    running.open_palette();
    running.type_text("test.");
    running.press("down");
    assert_eq!(running.highlighted().as_deref(), Some("Test.b"));
    // `test.a` goes away while the second row is highlighted.
    let a = running.app.registry.find::<Command>("test.a").unwrap().id;
    running.app.registry.withdraw(a).unwrap();
    running.settle();
    assert_eq!(running.highlighted().as_deref(), Some("Test.b"));
    running.press("enter");
    assert_eq!(take(&log), ["test.b"]);
}

/// What had the focus before is gone when the palette closes.
#[cfg_attr(
    not(feature = "builtin-project-tree"),
    ignore = "needs the project tree"
)]
#[gpui_kit::test]
fn ui4_the_focus_goes_to_the_editor_when_there_is_nowhere_to_return(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    running.open_file(FILE);
    running.focus_tool_window(TREE);
    running.open_palette();
    running.app.registry.unregister("project-tree").unwrap();
    running.settle();
    running.press("escape");
    assert!(!running.is_palette_open());
    assert!(running.context().contains("editor"));
}

/// Keys work over the palette; what they show must not stay under it.
#[cfg_attr(
    not(feature = "builtin-project-tree"),
    ignore = "needs the project tree"
)]
#[gpui_kit::test]
fn ui4_what_moves_the_focus_closes_the_palette(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    running.open_palette();
    running.press_shortcut(TOGGLE_TREE);
    assert!(!running.is_palette_open());
    assert!(running.context().has_value("tool-window", TREE));

    running.open_palette();
    running.press_shortcut(TOGGLE_TREE);
    assert!(!running.is_palette_open());
    assert_eq!(running.rows(TREE), None, "as if it was pressed in the tree");
    running.press_shortcut(TOGGLE_TREE);

    for times in ["a new tab", "a tab that is open"] {
        running.open_palette();
        running.open_file(FILE);
        assert!(!running.is_palette_open(), "{times}");
        assert!(running.context().contains("editor"), "{times}");
        running.focus_tool_window(TREE);
    }
}

/// The action works where the user was, not in the palette.
#[cfg_attr(
    not(feature = "builtin-project-tree"),
    ignore = "needs the project tree"
)]
#[gpui_kit::test]
fn ui4_an_action_from_the_palette_sees_the_focus_that_was(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    running.focus_tool_window(TREE);
    running.run_from_palette("toggle project tree");
    assert_eq!(
        running.rows(TREE),
        None,
        "it had the focus, so it is hidden"
    );
    running.run_from_palette("toggle project tree");
    assert!(running.rows(TREE).is_some());
    assert!(running.context().has_value("tool-window", TREE));
}

/// AR-4: the palette takes everything from memory.
#[gpui_kit::test]
fn ar4_the_palette_does_not_wait_for_plugins(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    let log = running.register(vec![command("test.hang", None), command("test.one", None)]);
    let clock = running.cx.borrow().executor().now();
    for _ in 0..10 {
        running.run_from_palette("test.hang");
    }
    assert_eq!(take(&log).len(), 10, "none of them has ended");
    running.run_from_palette("test.one");
    assert_eq!(take(&log), ["test.one"]);
    assert_eq!(running.cx.borrow().executor().now(), clock);
}

/// Without the command nothing opens the palette, and nothing breaks.
#[gpui_kit::test]
fn ar1_the_window_works_without_the_plugin_of_the_interface(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    let keys = running.shortcut(FIND_ACTION);
    running.open_palette();
    running.app.registry.unregister("ui").unwrap();
    running.settle();
    // More actions than rows in sight: each is looked for.
    running.type_text("Find Action");
    let found = running.found();
    assert!(!found.contains(&"Find Action".to_owned()), "{found:?}");
    running.press("cmd-a");
    running.type_text("Quit");
    let found = running.found();
    assert!(found.contains(&"Quit".to_owned()), "{found:?}");
    running.press("escape");
    running.press_keys(&keys);
    assert!(!running.is_palette_open());
    if HAS_TREE {
        running.press_shortcut(TOGGLE_TREE);
        assert!(running.context().has_value("tool-window", TREE));
    }
}

#[gpui_kit::test]
fn ui4_the_palette_has_the_focus_and_the_window_below_is_untouched(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    running.open_file(FILE);
    let tab = running.tab(FILE).unwrap();
    running.open_palette();
    running.type_text("quit");
    let (text, has_focus) = running.update(|window, cx| {
        let text = tab.read(cx).editor().read(cx).text().to_string();
        (text, tab.read(cx).focus_handle(cx).is_focused(window))
    });
    assert_eq!(text, "let a;\n");
    assert!(!has_focus);
}

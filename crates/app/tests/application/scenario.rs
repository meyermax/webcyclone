//! The acceptance criterion of stage 1: any action runs from Find Action and by a shortcut (UI-1, UI-4).
//!
//! The actions are the ones in the registry, so a new one is tested without changing this file. What
//! an action does is compared with what it does when the core runs it directly, in all that a user can
//! see; different actions must be seen to do different things, else the test could not tell them apart.

use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

use gpui_kit::TestAppContext;
use webcyclone_core::{CommandInfo, ContextKeys, Source};

use crate::support::{
    FILE, HAS_THEMES, HAS_TREE, Profile, Running, State, TREE, plugins_with_actions, user_binding,
};

/// Where the user may be when they run an action.
#[derive(Clone, Copy, Debug)]
enum Place {
    Window,
    ToolWindow,
    Editor,
}

impl Place {
    /// The tree is the only tool window, so a build without it has no such place.
    fn all() -> impl Iterator<Item = Self> {
        let all = [Self::Window, Self::ToolWindow, Self::Editor];
        all.into_iter()
            .filter(|place| HAS_TREE || !matches!(place, Self::ToolWindow))
    }

    /// Starts an application and goes there.
    fn start(self, profile: &Rc<Profile>, cx: &TestAppContext) -> Running {
        let running = profile.start(cx);
        match self {
            Self::Window => {}
            Self::ToolWindow => running.focus_tool_window(TREE),
            Self::Editor => running.open_file(FILE),
        }
        running
    }
}

/// The first place where the condition holds.
fn place_where(
    what: &str,
    cx: &TestAppContext,
    holds: impl Fn(&Running, &ContextKeys) -> bool,
) -> Place {
    let place = Place::all().find(|place| {
        let running = place.start(&Profile::new(), cx);
        holds(&running, &running.context())
    });
    place.unwrap_or_else(|| panic!("{what} works in none of the places"))
}

fn place_of(action: &str, cx: &TestAppContext) -> Place {
    place_where(action, cx, |running, context| {
        running.app.runner.catalog().check(action, context).is_ok()
    })
}

fn actions(cx: &TestAppContext) -> Vec<CommandInfo> {
    let running = Profile::new().start(cx);
    let actions = running
        .app
        .runner
        .catalog()
        .actions(&ContextKeys::new(), "en");
    assert!(actions.len() >= plugins_with_actions(), "{actions:?}");
    actions
}

/// What is seen after the core ran an action.
fn result_of(action: &str, place: Place, profile: &Rc<Profile>, cx: &TestAppContext) -> State {
    let running = place.start(profile, cx);
    let before = running.state();
    running.app.runner.run(action, &running.context());
    running.settle();
    let after = running.state();
    assert_ne!(
        before, after,
        "{action} changes nothing the test sees: add what it changes to `State`"
    );
    after
}

#[gpui_kit::test]
fn ui4_every_action_is_found_by_its_title_and_runs_from_the_palette(cx: &mut TestAppContext) {
    for action in actions(cx) {
        let place = place_of(&action.id, cx);
        // Profiles of their own: the actions change the files of the user.
        let expected = result_of(&action.id, place, &Profile::new(), cx);

        let running = place.start(&Profile::new(), cx);
        running.open_palette();
        running.type_text(&action.title);
        assert!(
            running.found().contains(&action.title),
            "{}: {:?}",
            action.id,
            running.found()
        );
        assert_eq!(
            running.highlighted().as_deref(),
            Some(&*action.title),
            "the title itself is the best match"
        );
        running.press("enter");
        assert_eq!(running.state(), expected, "{} from the palette", action.id);
        assert_eq!(running.messages(), [""; 0], "{}", action.id);
    }
}

/// The test would not notice that one action runs instead of another if they did the same.
#[gpui_kit::test]
fn ui4_different_actions_are_seen_to_do_different_things(cx: &mut TestAppContext) {
    let mut results: Vec<(String, State)> = Vec::new();
    let mut titles = BTreeMap::new();
    for action in actions(cx) {
        let result = result_of(&action.id, Place::Window, &Profile::new(), cx);
        if let Some((other, _)) = results.iter().find(|(_, other)| *other == result) {
            panic!("{} and {other} look the same", action.id);
        }
        results.push((action.id.clone(), result));
        let other = titles.insert(action.title.clone(), action.id.clone());
        assert_eq!(other, None, "{} has the same title", action.id);
    }
}

#[gpui_kit::test]
fn ui1_every_action_with_a_default_shortcut_runs_by_it(cx: &mut TestAppContext) {
    let bindings = {
        let running = Profile::new().start(cx);
        running.app.keymap.keymap().bindings().to_vec()
    };
    let sources: Vec<_> = bindings.iter().map(|binding| &binding.source).collect();
    assert!(sources.contains(&&Source::Default), "{sources:?}");
    let of_plugins = |source: &&Source| matches!(source, Source::Plugin(_));
    assert_eq!(sources.iter().any(of_plugins), HAS_TREE, "{sources:?}");

    for binding in bindings {
        let (action, keys) = (&binding.command, &binding.keys);
        let what = format!("{keys} of {action}");
        let place = place_where(&what, cx, |_, context| {
            let mut when = binding.when.iter();
            when.all(|when| when.holds(context))
        });
        let expected = result_of(action, place, &Profile::new(), cx);

        let running = place.start(&Profile::new(), cx);
        running.press_keys(keys);
        assert_eq!(running.state(), expected, "{what}");
    }
}

/// Every action can be given a shortcut, also one that has none by default (docs/decisions/0004).
#[gpui_kit::test]
fn ui1_every_action_runs_by_a_shortcut_of_the_user(cx: &mut TestAppContext) {
    let actions = actions(cx);
    let with_shortcuts: Vec<String> = {
        let running = Profile::new().start(cx);
        let keymap = running.app.keymap.keymap();
        let with_shortcuts = actions
            .iter()
            .filter(|action| !keymap.shortcuts(&action.id).is_empty());
        with_shortcuts.map(|action| action.id.clone()).collect()
    };
    assert!(
        with_shortcuts.len() < actions.len() || !HAS_THEMES,
        "some action has no shortcut by default: {with_shortcuts:?}"
    );

    // `ctrl-alt-f1`, …, `ctrl-alt-f35`, `ctrl-alt-shift-f1`, …
    let keys: Vec<String> = ["ctrl-alt", "ctrl-alt-shift", "ctrl-shift"]
        .iter()
        .flat_map(|modifiers| (1..=35).map(move |number| format!("{modifiers}-f{number}")))
        .collect();
    assert!(actions.len() <= keys.len(), "more keys are needed");
    let file: String = actions
        .iter()
        .zip(&keys)
        .map(|(action, keys)| user_binding(keys, &action.id))
        .collect();
    let with_file = || {
        let profile = Profile::new();
        std::fs::write(profile.keymap(), &file).unwrap();
        profile
    };
    for (action, keys) in actions.iter().zip(&keys) {
        let place = place_of(&action.id, cx);
        // With the same file: the palette shows its shortcuts.
        let expected = result_of(&action.id, place, &with_file(), cx);
        let running = place.start(&with_file(), cx);
        assert_eq!(running.app.keymap.keymap().problems(), []);
        running.press(keys);
        assert_eq!(running.state(), expected, "{keys} of {}", action.id);
    }
}

/// AR-1: a plugin leaves with its actions, the rest works.
#[gpui_kit::test]
fn ar1_without_a_plugin_its_actions_are_not_in_the_palette(cx: &mut TestAppContext) {
    let all = actions(cx);
    let plugins = all.iter().map(|action| action.plugin.as_str().to_owned());
    let plugins: BTreeSet<_> = plugins.collect();
    // The palette itself belongs to `ui`.
    for plugin in plugins.iter().filter(|plugin| *plugin != "ui") {
        let running = Profile::new().start(cx);
        let is_found = |action: &CommandInfo| running.found().contains(&action.title);
        let (gone, left): (Vec<_>, Vec<_>) = all
            .iter()
            .partition(|action| action.plugin.as_str() == plugin);
        // While the palette shows one of them.
        running.open_palette();
        running.type_text(&gone[0].title);
        assert!(is_found(gone[0]), "{}", gone[0].id);
        running.app.registry.unregister(plugin).unwrap();
        running.settle();
        assert!(!is_found(gone[0]), "{}", gone[0].id);
        running.press("escape");
        assert!(!running.is_palette_open());

        for (actions, is_there) in [(gone, false), (left, true)] {
            for action in actions {
                running.open_palette();
                running.type_text(&action.title);
                assert_eq!(is_found(action), is_there, "{} without {plugin}", action.id);
                running.press("escape");
            }
        }
        running.open_file(FILE);
        assert!(running.tab(FILE).is_some(), "without {plugin}");
        assert!(running.context().contains("editor"));
        assert_eq!(running.messages(), [""; 0], "without {plugin}");
    }
    assert!(plugins.len() >= plugins_with_actions(), "{plugins:?}");
}

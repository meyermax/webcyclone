//! The acceptance criterion of stage 1: any action runs from Find Action and by a shortcut (UI-1, UI-4).
//!
//! The actions are the ones in the registry, so a new one is tested without changing this file. What
//! an action does is compared with what it does when the core runs it directly, in all that a user can
//! see; different actions must be seen to do different things, else the test could not tell them apart.
//! All of it in every place where the action is available: what works in one place may not in another.

use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

use gpui_kit::TestAppContext;
use webcyclone_core::{Condition, ContextKeys, Source, api::commands::Command};

use crate::support::{
    FILE, HAS_THEMES, HAS_TREE, Place, Profile, Running, State, plugins_with_actions, user_binding,
};

/// An action as its plugin contributes it.
struct Action {
    id: String,
    plugin: String,
    title: String,
    condition: Option<Condition>,
}

/// Asks the registry and not the catalog of the core: the palette is made of the catalog, so what is
/// lost there would be lost for the test too. The rule of what an action is comes from `commands.wit`.
fn actions(running: &Running) -> Vec<Action> {
    let registry = &running.app.registry;
    let commands = registry.all::<Command>().into_iter();
    let actions = commands.filter(|entry| {
        let mut parameters = entry.value.parameters.iter();
        parameters.all(|parameter| !parameter.required)
    });
    let actions: Vec<_> = actions
        .map(|entry| {
            let command = &entry.value;
            let condition = command.condition.as_deref().map(Condition::parse);
            Action {
                id: command.id.clone(),
                plugin: entry.plugin.to_string(),
                title: registry.text(entry.plugin.as_str(), &command.title_key, "en"),
                condition: condition.transpose().expect("the condition is right"),
            }
        })
        .collect();
    let plugins: BTreeSet<_> = actions.iter().map(|action| &action.plugin).collect();
    assert!(plugins.len() >= plugins_with_actions(), "{plugins:?}");
    actions
}

/// The places and what conditions see there.
struct Places(Vec<(Place, ContextKeys)>);

impl Places {
    fn new(cx: &TestAppContext) -> Self {
        let places = Place::all().map(|place| {
            let running = place.start(&Profile::new(), cx);
            (place, running.context())
        });
        Self(places.collect())
    }

    /// Where a condition holds.
    fn of(&self, what: &str, condition: Option<&Condition>) -> Vec<Place> {
        let places = self.0.iter().filter(|(_, context)| {
            let mut condition = condition.iter();
            condition.all(|condition| condition.holds(context))
        });
        let places: Vec<_> = places.map(|(place, _)| *place).collect();
        assert!(!places.is_empty(), "{what} works in none of the places");
        places
    }

    fn of_action(&self, action: &Action) -> Vec<Place> {
        self.of(&action.id, action.condition.as_ref())
    }
}

/// Actions that may leave all as it was, and why.
const MAY_CHANGE_NOTHING: [(&str, &str); 5] = [
    (
        "editor.complete",
        "the project of the test has no language server: the question has no answer (crates/app/tests/lsp)",
    ),
    ("editor.parameter-info", "the same"),
    ("editor.quick-documentation", "the same"),
    (
        "editor.previous-error",
        "without problems it says what Next Highlighted Error says: there are none (crates/app/tests/lsp)",
    ),
    (
        "lsp.restart",
        "the project of the test has no language server: with a TypeScript file open it was looked for \
     already, and the restart finds none again (crates/app/tests/lsp)",
    ),
];

/// What is seen after the core ran an action.
fn result_of(action: &str, place: Place, profile: &Rc<Profile>, cx: &TestAppContext) -> State {
    let running = place.start(profile, cx);
    let before = running.state();
    running.app.runner.run(action, &running.context());
    running.settle();
    let after = running.state();
    let may = MAY_CHANGE_NOTHING.iter().any(|(id, _)| *id == action);
    if may && before == after {
        return after;
    }
    assert_ne!(
        before, after,
        "{action} in {place:?} changes nothing the test sees: add what it changes to `State`"
    );
    after
}

#[gpui_kit::test]
fn ui4_every_action_is_found_by_its_title_and_runs_from_the_palette(cx: &mut TestAppContext) {
    let places = Places::new(cx);
    for action in actions(&Profile::new().start(cx)) {
        for place in places.of_action(&action) {
            let what = format!("{} in {place:?}", action.id);
            // Profiles of their own: the actions change the files of the user.
            let expected = result_of(&action.id, place, &Profile::new(), cx);

            let running = place.start(&Profile::new(), cx);
            running.open_palette();
            running.type_text(&action.title);
            let found = running.found();
            assert!(found.contains(&action.title), "{what}: {found:?}");
            assert_eq!(
                running.highlighted().as_deref(),
                Some(&*action.title),
                "{what}: the title itself is the best match"
            );
            running.press("enter");
            assert_eq!(running.state(), expected, "{what} from the palette");
            assert_eq!(running.messages(), [""; 0], "{what}");
        }
    }
}

/// The other way round: what the palette offers is what the registry has. Every place has all of it, what
/// cannot be run there too.
#[gpui_kit::test]
fn ui4_the_palette_shows_the_actions_of_the_registry(cx: &mut TestAppContext) {
    for place in Place::all() {
        let running = place.start(&Profile::new(), cx);
        let actions = actions(&running).into_iter();
        let titles: BTreeSet<_> = actions.map(|action| action.title).collect();
        running.open_palette();
        // The rows in sight, if there are more than fit.
        let shown = running.found();
        assert!(!shown.is_empty());
        for title in &shown {
            assert!(titles.contains(title), "{title} in {place:?}");
        }
        running.press("escape");
        for title in &titles {
            running.open_palette();
            running.type_text(title);
            let found = running.found_from_the_top();
            assert!(found.contains(title), "{title} in {place:?}: {found:?}");
            running.press("escape");
        }
    }
}

/// The test would not notice that one action runs instead of another if they did the same.
#[gpui_kit::test]
fn ui4_different_actions_are_seen_to_do_different_things(cx: &mut TestAppContext) {
    let places = Places::new(cx);
    let actions = actions(&Profile::new().start(cx));
    let mut results: Vec<(Place, &str, State)> = Vec::new();
    for action in &actions {
        // What may change nothing looks like the others that change nothing.
        if MAY_CHANGE_NOTHING.iter().any(|(id, _)| *id == action.id) {
            continue;
        }
        for place in places.of_action(action) {
            let result = result_of(&action.id, place, &Profile::new(), cx);
            let same =
                |(there, _, other): &&(Place, &str, State)| *there == place && *other == result;
            if let Some((_, other, _)) = results.iter().find(same) {
                panic!("{} and {other} look the same in {place:?}", action.id);
            }
            results.push((place, &action.id, result));
        }
    }

    let mut titles = BTreeMap::new();
    for action in &actions {
        assert_ne!(action.title.trim(), "", "{} has no title", action.id);
        let other = titles.insert(&action.title, &action.id);
        assert_eq!(other, None, "{} has the same title", action.id);
    }
}

#[gpui_kit::test]
fn ui1_every_action_with_a_default_shortcut_runs_by_it(cx: &mut TestAppContext) {
    let bindings = {
        let running = Profile::new().start(cx);
        let keymap = running.app.keymap.keymap();
        // Else a binding would not run its action where a stronger one works.
        assert_eq!(keymap.conflicts(), []);
        keymap.bindings().to_vec()
    };
    let sources: Vec<_> = bindings.iter().map(|binding| &binding.source).collect();
    assert!(sources.contains(&&Source::Default), "{sources:?}");
    let of_plugins = |source: &&Source| matches!(source, Source::Plugin(_));
    assert_eq!(sources.iter().any(of_plugins), HAS_TREE, "{sources:?}");

    let places = Places::new(cx);
    for binding in bindings {
        let (action, keys) = (&binding.command, &binding.keys);
        let what = format!("{keys} of {action}");
        for place in places.of(&what, binding.when.as_ref()) {
            let expected = result_of(action, place, &Profile::new(), cx);
            let running = place.start(&Profile::new(), cx);
            running.press_keys(keys);
            assert_eq!(running.state(), expected, "{what} in {place:?}");
        }
    }
}

/// Every action can be given a shortcut, also one that has none by default (docs/decisions/0004).
#[gpui_kit::test]
fn ui1_every_action_runs_by_a_shortcut_of_the_user(cx: &mut TestAppContext) {
    let (actions, with_shortcuts) = {
        let running = Profile::new().start(cx);
        let actions = actions(&running);
        let keymap = running.app.keymap.keymap();
        let has_shortcut = |action: &&Action| !keymap.shortcuts(&action.id).is_empty();
        let with_shortcuts = actions.iter().filter(has_shortcut).count();
        (actions, with_shortcuts)
    };
    assert!(
        with_shortcuts < actions.len() || !HAS_THEMES,
        "some action has no shortcut by default"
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
    let places = Places::new(cx);
    for (action, keys) in actions.iter().zip(&keys) {
        for place in places.of_action(action) {
            // With the same file: the palette shows its shortcuts.
            let expected = result_of(&action.id, place, &with_file(), cx);
            let running = place.start(&with_file(), cx);
            assert_eq!(running.app.keymap.keymap().problems(), []);
            running.press(keys);
            let what = format!("{keys} of {} in {place:?}", action.id);
            assert_eq!(running.state(), expected, "{what}");
        }
    }
}

/// AR-1: a plugin leaves with its actions, the rest works.
#[gpui_kit::test]
fn ar1_without_a_plugin_its_actions_are_not_in_the_palette(cx: &mut TestAppContext) {
    let all = actions(&Profile::new().start(cx));
    let plugins: BTreeSet<_> = all.iter().map(|action| &action.plugin).collect();
    // The palette itself belongs to `ui`, the tabs to `editor`: neither is a plugin that may be missing.
    let is_core = |plugin: &&&String| ["ui", "editor"].contains(&plugin.as_str());
    for plugin in plugins.into_iter().filter(|plugin| !is_core(&plugin)) {
        let running = Profile::new().start(cx);
        let is_found = |action: &Action| running.found_from_the_top().contains(&action.title);
        let (gone, left): (Vec<_>, Vec<_>) =
            all.iter().partition(|action| action.plugin == *plugin);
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
}

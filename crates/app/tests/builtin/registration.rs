//! The built-in plugins come and go through the registry (AR-1).

use std::{path::Path, sync::Arc};

use gpui_kit::TestAppContext;
use webcyclone_core::{
    Registry, TrustLevel,
    api::{
        commands::Command, keymap::KeyBinding, settings::Setting, themes::Theme,
        tool_windows::ToolWindow,
    },
};

use crate::support::{Application, core, register_built_in};

/// The plugins of this build, by id.
fn built_in() -> Vec<&'static str> {
    let mut plugins = Vec::new();
    if cfg!(feature = "builtin-agent") {
        plugins.push("agent");
    }
    if cfg!(feature = "builtin-git") {
        plugins.push("git");
    }
    if cfg!(feature = "builtin-lsp") {
        plugins.push("lsp");
    }
    if cfg!(feature = "builtin-npm") {
        plugins.push("npm");
    }
    if cfg!(feature = "builtin-plugins") {
        plugins.push("plugins");
    }
    if cfg!(feature = "builtin-project-tree") {
        plugins.push("project-tree");
    }
    if cfg!(feature = "builtin-search") {
        plugins.push("search");
    }
    if cfg!(feature = "builtin-terminal") {
        plugins.push("terminal");
    }
    if cfg!(feature = "builtin-themes") {
        plugins.push("themes");
    }
    plugins
}

fn registered(registry: &Registry) -> Vec<String> {
    let plugins = registry.plugins().into_iter();
    plugins.map(|plugin| plugin.id.to_string()).collect()
}

/// How many contributions each extension point has.
fn contributions(registry: &Registry) -> [usize; 5] {
    [
        registry.all::<Command>().len(),
        registry.all::<KeyBinding>().len(),
        registry.all::<Setting>().len(),
        registry.all::<ToolWindow>().len(),
        registry.all::<Theme>().len(),
    ]
}

/// How many owners the services of the host have.
fn owners(app: &Application) -> [usize; 4] {
    [
        Arc::strong_count(&app.host.commands),
        Arc::strong_count(&app.host.settings),
        Arc::strong_count(&app.host.tool_windows),
        Arc::strong_count(&app.host.project),
    ]
}

#[gpui_kit::test]
fn ar1_the_plugins_of_the_build_are_registered_as_built_in(cx: &mut TestAppContext) {
    let app = core(Path::new("/work"), cx);
    assert_eq!(register_built_in(&app.registry, &app.host), []);
    assert_eq!(registered(&app.registry), built_in());
    for plugin in app.registry.plugins() {
        assert_eq!(plugin.trust, TrustLevel::BuiltIn);
        assert_eq!(plugin.version.to_string(), env!("CARGO_PKG_VERSION"));
        let contributions = app.registry.contributions(plugin.id.as_str());
        assert!(!contributions.is_empty(), "{}", plugin.id);
    }
}

#[gpui_kit::test]
fn ar1_nothing_stays_of_a_plugin_that_was_removed(cx: &mut TestAppContext) {
    let app = core(Path::new("/work"), cx);
    let empty = (contributions(&app.registry), owners(&app));
    assert_eq!(empty, ([0; 5], [1; 4]));

    for _ in 0..2 {
        assert_eq!(register_built_in(&app.registry, &app.host), []);
        for plugin in built_in() {
            app.registry.unregister(plugin).unwrap();
            assert!(app.registry.contributions(plugin).is_empty(), "{plugin}");
        }
        assert_eq!(registered(&app.registry), [""; 0]);
        // The handlers are dropped in the background.
        cx.run_until_parked();
        let left = (contributions(&app.registry), owners(&app));
        assert_eq!(left, empty, "the registry and the services are as before");
    }
}

/// REL-1: a plugin that cannot be registered does not take the others with it.
#[gpui_kit::test]
fn rel1_one_plugin_that_fails_does_not_stop_the_others(cx: &mut TestAppContext) {
    for missing in built_in() {
        let app = core(Path::new("/work"), cx);
        assert_eq!(register_built_in(&app.registry, &app.host), []);
        app.registry.unregister(missing).unwrap();

        let errors = register_built_in(&app.registry, &app.host);
        let codes: Vec<_> = errors.iter().map(|error| error.code.as_str()).collect();
        assert_eq!(codes, vec!["plugin.duplicate"; built_in().len() - 1]);
        assert_eq!(registered(&app.registry), built_in());
    }
}

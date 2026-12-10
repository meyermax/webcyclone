//! The built-in plugins of this build. Each one is behind its own cargo feature, so the
//! application compiles without any of them (AR-1).

use webcyclone_core::{
    Registry, TrustLevel,
    api::{Host, Plugin, errors::ApiError},
};
use webcyclone_view_api::NativeViews;

/// The name of a plugin, which says who it is when it cannot say it itself, and its function `plugin`.
type BuiltIn = (&'static str, fn(Host) -> Plugin);

const PLUGINS: &[BuiltIn] = &[
    #[cfg(feature = "builtin-lsp")]
    ("lsp", webcyclone_builtin_lsp::plugin),
    #[cfg(feature = "builtin-project-tree")]
    ("project-tree", webcyclone_builtin_project_tree::plugin),
    // After the tree: the first window of a place is the one in front, and npm is on the left too.
    #[cfg(feature = "builtin-npm")]
    ("npm", webcyclone_builtin_npm::plugin),
    #[cfg(feature = "builtin-search")]
    ("search", webcyclone_builtin_search::plugin),
    #[cfg(feature = "builtin-themes")]
    ("themes", webcyclone_builtin_themes::plugin),
    // The window Plugins at the bottom and its details on the right, after the windows of the core there: shown
    // when a person asks (docs/decisions/0081).
    #[cfg(feature = "builtin-plugins")]
    ("plugins", webcyclone_builtin_plugins::plugin),
    // Claude Code in a tab of the terminal (AG-12, docs/decisions/0112): a command and two settings, no window.
    #[cfg(feature = "builtin-agent")]
    ("agent", webcyclone_builtin_agent::plugin),
];

/// Registers the built-in plugins of this build. Returns the errors of the ones that could not be
/// registered or panicked in their function `plugin`; the other ones work without them (REL-1).
#[must_use = "the application has to say which plugins it runs without"]
pub fn register_builtin_plugins(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let plugins = PLUGINS.iter();
    // Each one with the services that know it calls them: its data, its secrets, its mark (docs/decisions/0073).
    register(
        registry,
        plugins.map(|&(name, plugin)| (name, move || plugin(registry.host_of(host, name)))),
    )
}

/// A built-in plugin that draws views of its own (docs/decisions/0052): its name, and its function `plugin`,
/// which gives its record together with the factories of its views.
pub type PluginWithViews = (&'static str, fn(Host) -> (Plugin, NativeViews));

/// The built-in plugins with native views of this build, each behind its own feature as the others: `git`
/// draws the tab of a difference (step 5 of stage 3, docs/decisions/0056), `terminal` its window (step 9,
/// docs/decisions/0055).
const WITH_VIEWS: &[PluginWithViews] = &[
    #[cfg(feature = "builtin-git")]
    ("git", webcyclone_builtin_git::plugin),
    #[cfg(feature = "builtin-terminal")]
    ("terminal", webcyclone_builtin_terminal::plugin),
];

/// What the built-in plugins with native views give the window of their project.
#[derive(Default)]
pub struct RegisteredViews {
    pub views: Vec<NativeViews>,
    /// Of the plugins that could not be registered, and of the views that do not fit their manifests.
    pub errors: Vec<ApiError>,
}

/// Registers the built-in plugins of this build that draw views of their own; their views are for the window
/// of the project, the errors for the user (REL-1).
#[must_use = "the views are the window's, the errors the user's"]
pub fn register_builtin_views(registry: &Registry, host: &Host) -> RegisteredViews {
    register_views(registry, host, WITH_VIEWS.iter().copied())
}

/// Registers plugins with native views as the built-in ones are: for the tests too, which register their
/// samples.
pub fn register_views(
    registry: &Registry,
    host: &Host,
    plugins: impl IntoIterator<Item = PluginWithViews>,
) -> RegisteredViews {
    let mut registered = RegisteredViews::default();
    for (name, plugin) in plugins {
        let mut views = None;
        let create = || {
            let (plugin, own) = plugin(registry.host_of(host, name));
            views = Some(own);
            plugin
        };
        match registry.register_created(name, create, TrustLevel::BuiltIn) {
            Ok(id) => {
                let views = views.unwrap_or_default();
                let errors = webcyclone_ui::native_views::check(registry, id.as_str(), &views);
                registered.errors.extend(errors);
                registered.views.push(views);
            }
            Err(error) => registered.errors.push(error),
        }
    }
    registered
}

/// The themes of the built-in plugins, for the window without a project (UI-8): there is no project to give
/// the plugins, so only what needs none of it, the themes, is there.
pub(crate) fn register_themes(registry: &Registry) -> Vec<ApiError> {
    register(registry, THEMES.iter().copied())
}

/// The name of a plugin and its function that gives its themes alone.
type Themes = (&'static str, fn() -> Plugin);

const THEMES: &[Themes] = &[
    #[cfg(feature = "builtin-themes")]
    ("themes", webcyclone_builtin_themes::themes),
];

fn register<F: FnOnce() -> Plugin>(
    registry: &Registry,
    plugins: impl Iterator<Item = (&'static str, F)>,
) -> Vec<ApiError> {
    let registered =
        plugins.map(|(name, create)| registry.register_created(name, create, TrustLevel::BuiltIn));
    registered.filter_map(Result::err).collect()
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::{
        Handlers, VERSION,
        manifest::{Manifest, StringResource},
    };

    use super::*;

    fn plugin(id: &str) -> Plugin {
        Plugin {
            manifest: Manifest {
                id: id.into(),
                name_key: "title".into(),
                version: "0.1.0".into(),
                api_version: VERSION.into(),
                contributions: Vec::new(),
                strings: vec![StringResource {
                    locale: "en".into(),
                    toml: "title = \"Title\"".into(),
                }],
                implementation: None,
                main: None,
                activation: Vec::new(),
                permissions: None,
            },
            handlers: Handlers::default(),
        }
    }

    /// The application starts without the plugin and has something to say about it.
    #[test]
    fn rel1_a_built_in_plugin_that_panics_does_not_stop_the_others() {
        let registry = Registry::new();
        let create = |name: &'static str| {
            let create = move || match name {
                "broken" => panic!("broken on purpose"),
                "invalid" => plugin("Not an id"),
                id => plugin(id),
            };
            (name, create)
        };
        let names = ["first", "broken", "invalid", "last"];
        let errors = register(&registry, names.into_iter().map(create));
        let errors: Vec<_> = errors
            .iter()
            .map(|error| (error.code.as_str(), error.place.as_str()))
            .collect();
        let expected = [
            ("plugin.panic", "plugin broken"),
            ("plugin.invalid-id", "plugin Not an id"),
        ];
        assert_eq!(errors, expected);
        let plugins = registry.plugins();
        let ids: Vec<_> = plugins.iter().map(|plugin| plugin.id.as_str()).collect();
        assert_eq!(ids, ["first", "last"]);
    }

    /// The name is for the error of a plugin that could not say its id.
    #[test]
    fn ar1_the_names_are_the_directories_of_the_plugins() {
        let with_views = WITH_VIEWS.iter().map(|(name, _)| name);
        for name in PLUGINS.iter().map(|(name, _)| name).chain(with_views) {
            let directory = format!("../builtin/{}", name.replace('-', "_"));
            let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(directory);
            assert!(directory.is_dir(), "{}", directory.display());
        }
    }
}

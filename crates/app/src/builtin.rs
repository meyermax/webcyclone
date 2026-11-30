//! The built-in plugins of this build. Each one is behind its own cargo feature, so the
//! application compiles without any of them (AR-1).

use webcyclone_core::{
    Registry, TrustLevel,
    api::{Host, Plugin, errors::ApiError},
};

/// The name of a plugin, which says who it is when it cannot say it itself, and its function `plugin`.
type BuiltIn = (&'static str, fn(Host) -> Plugin);

const PLUGINS: &[BuiltIn] = &[
    #[cfg(feature = "builtin-git")]
    ("git", webcyclone_builtin_git::plugin),
    #[cfg(feature = "builtin-lsp")]
    ("lsp", webcyclone_builtin_lsp::plugin),
    #[cfg(feature = "builtin-project-tree")]
    ("project-tree", webcyclone_builtin_project_tree::plugin),
    #[cfg(feature = "builtin-search")]
    ("search", webcyclone_builtin_search::plugin),
    #[cfg(feature = "builtin-themes")]
    ("themes", webcyclone_builtin_themes::plugin),
];

/// Registers the built-in plugins of this build. Returns the errors of the ones that could not be
/// registered or panicked in their function `plugin`; the other ones work without them (REL-1).
#[must_use = "the application has to say which plugins it runs without"]
pub fn register_builtin_plugins(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let plugins = PLUGINS.iter();
    register(
        registry,
        plugins.map(|&(name, plugin)| (name, move || plugin(host.clone()))),
    )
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
        for (name, _) in PLUGINS {
            let directory = format!("../builtin/{}", name.replace('-', "_"));
            let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(directory);
            assert!(directory.is_dir(), "{}", directory.display());
        }
    }
}

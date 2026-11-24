//! The built-in plugins of this build. Each one is behind its own cargo feature, so the
//! application compiles without any of them (AR-1).

use webcyclone_core::{
    Registry, TrustLevel,
    api::{Host, Plugin, errors::ApiError},
};

/// Registers the built-in plugins of this build. Returns the errors of the ones that could not be
/// registered; the other ones work without them.
#[must_use = "the application has to say which plugins it runs without"]
pub fn register_builtin_plugins(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let plugins = plugins(host).into_iter();
    plugins
        .filter_map(|plugin| registry.register(plugin, TrustLevel::BuiltIn).err())
        .collect()
}

// A build without plugins does not use the host.
#[allow(unused_variables)]
fn plugins(host: &Host) -> Vec<Plugin> {
    Vec::from([
        #[cfg(feature = "builtin-project-tree")]
        webcyclone_builtin_project_tree::plugin(host.clone()),
        #[cfg(feature = "builtin-themes")]
        webcyclone_builtin_themes::plugin(host.clone()),
    ])
}

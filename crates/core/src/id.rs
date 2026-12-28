//! Identifiers.

use std::{fmt, sync::Arc};

/// Id of a registered plugin.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PluginId(Arc<str>);

impl PluginId {
    pub(crate) fn new(id: &str) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PluginId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Id the registry gives to a contribution: unlike commands or themes, key bindings have no id of
/// their own. Never reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContributionId(pub(crate) u64);

/// The first segments that a third-party plugin cannot have: the names of the core and of the built-in plugins
/// of the product, also of the ones a build leaves out, and names that the product may need
/// (docs/decisions/0069, 0070). A built-in plugin has one segment, so no third-party plugin takes its name or
/// continues it, whichever is registered first.
pub const RESERVED: [&str; 33] = [
    // The core: crates/ui, ui/navigation, editor, app, the tools and the types of files of the person, the packages of
    // `package.json`, the help in style sheets, the files of settings and data, the menus and the quick lists of the
    // person.
    "ui",
    "navigation",
    "editor",
    "app",
    "data-files",
    "file-encodings",
    "external-tools",
    "file-types",
    // What the grammars of plugins say of the texts.
    "grammars",
    "packages",
    "styles",
    "own-menus",
    "quick-lists",
    // The help in Markdown and in scripts of the shell.
    "markdown",
    "shell",
    // The built-in plugins: crates/builtin.
    "agent",
    "biome",
    "git",
    "lsp",
    "oxlint",
    // Removed from the product by its owner (docs/decisions/0152); the name stays reserved, as the keys of users may
    // still name its commands. Whether to free it is a question to the owner.
    "npm",
    "project-tree",
    "search",
    "terminal",
    "themes",
    // What the product may need: the window Plugins, the host, the SDK, the settings.
    "webcyclone",
    "plugins",
    "plugin",
    "host",
    "sdk",
    "core",
    "settings",
    "system",
];

/// The prefix of the ids of the built-in clients of the language servers that plugins describe (`lsp-…`, docs/
/// decisions/0077, 0084): no third-party plugin starts its id with it.
pub const CLIENT_PREFIX: &str = "lsp-";

/// The id of the client of a language server that a plugin describes, by the id of the server: its segments, each after its
/// length, `acme.toml.taplo` → `lsp-4-acme-4-toml-5-taplo` (docs/decisions/0084). The client makes it itself
/// (`webcyclone_builtin_lsp::plugin_id`); the window names the commands of the client by it.
pub fn client_of_server(server: &str) -> String {
    let segments = server.split('.');
    let segments = segments.map(|segment| format!("{}-{segment}", segment.len()));
    format!("{CLIENT_PREFIX}{}", segments.collect::<Vec<_>>().join("-"))
}

/// Segments joined with dots; a segment is lowercase letters, digits and single dashes and starts
/// with a letter (`webcyclone:plugin`, the rules of the package).
pub(crate) fn is_valid(id: &str) -> bool {
    id.split('.').all(is_segment)
}

pub(crate) fn is_segment(segment: &str) -> bool {
    let words_are_valid = segment.split('-').all(|word| {
        !word.is_empty()
            && word
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    });
    words_are_valid && segment.starts_with(|first: char| first.is_ascii_lowercase())
}

/// Whether `id` belongs to the plugin: `acme.hello.greet` to `acme.hello` and to `acme`.
pub(crate) fn is_in_namespace(id: &str, plugin: &str) -> bool {
    id.strip_prefix(plugin)
        .is_some_and(|rest| rest.starts_with('.') && rest.len() > 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pl2_ids_are_lowercase_segments_joined_with_dots() {
        for id in ["themes", "project-tree", "acme.hello", "a.b-2.c3-d"] {
            assert!(is_valid(id), "{id}");
        }
        let invalid = [
            "", ".", "a.", ".a", "a..b", "A", "a_b", "a b", "-a", "a-", "a--b", "1a", "a.1", "é",
        ];
        for id in invalid {
            assert!(!is_valid(id), "{id}");
        }
    }

    #[test]
    fn pl2_a_contribution_belongs_to_the_plugin_its_id_starts_with() {
        assert!(is_in_namespace("themes.toggle", "themes"));
        assert!(is_in_namespace("acme.hello.greet", "acme.hello"));
        for id in ["themes", "themes.", "themes-2.toggle", "other.toggle"] {
            assert!(!is_in_namespace(id, "themes"), "{id}");
        }
    }
}

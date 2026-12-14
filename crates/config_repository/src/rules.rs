//! What in the directory of the settings is configuration and goes into the repository (question 2 of the probe).
//!
//! The rule is written here, not in a `.gitignore`: a `.gitignore` in the folder of a plugin (`*.wasm`, `dist/`,
//! `*`) or `info/exclude` changed by somebody would hide a file of the plugin from a commit, and its rollback
//! would leave it. What git ignores is read with `--ignored` and decided by this rule; a file is added with
//! `--force`.
//!
//! Configuration:
//! - `settings.toml`, `keymap.toml`;
//! - every file of `plugins/<id>/`, `frozen/` with it (the snapshot of a frozen plugin travels with the plugin,
//!   docs/decisions/0079);
//!
//! and nothing of these:
//! - anything else at the top: with `WEBCYCLONE_CONFIG_DIR` the data of the application is in the same directory
//!   (`plugin-permissions.toml`, `trusted-projects.toml`, `plugin-cache/`, `plugin-data/`, `downloads/`,
//!   `recent-projects.toml`, `session.toml` and their `.lock` files, `port-gates/` of the gate of the ports to Rust,
//!   `port-fell-backs/` of their fall-backs, `core::paths`), and the answers about permissions and the records of the gate must never be in a commit an agent
//!   can make or roll back (AG-5, SEC-1, docs/decisions/0131);
//! - a name that begins with a dot at any depth below `plugins/`: `.DS_Store` of Finder, the temporary files of
//!   a save (`.settings.toml.<pid>-<n>.tmp` of the core, `.main.ts.swp` of vim), `.frozen-new-…` and
//!   `.frozen-old-…` of a freeze cut in the middle (docs/decisions/0079), a `.git` of a plugin, a `.gitignore`
//!   or `.gitattributes` of a plugin (they would change what git does here); the converter of TypeScript and
//!   the search for plugins read no hidden name either;
//! - `node_modules/` (the SDK has no packages of npm; a folder of them is not the plugin).

/// The top-level files that are configuration.
pub const FILES: [&str; 2] = ["settings.toml", "keymap.toml"];

/// The folder of the plugins.
pub const PLUGINS: &str = "plugins";

/// Whether a path relative to the directory of the settings, with `/` between its parts, is configuration.
pub fn is_configuration(path: &str) -> bool {
    if FILES.contains(&path) {
        return true;
    }
    let Some(rest) = path.strip_prefix("plugins/") else {
        return false;
    };
    let mut parts = rest.split('/');
    let Some(id) = parts.next() else {
        return false;
    };
    let rest: Vec<&str> = parts.collect();
    // A file directly in `plugins/` is not a plugin.
    !id.is_empty()
        && !rest.is_empty()
        && std::iter::once(id)
            .chain(rest.iter().copied())
            .all(|part| !part.is_empty() && !part.starts_with('.') && part != "node_modules")
}

/// The id of the plugin a path belongs to.
pub fn plugin_of(path: &str) -> Option<&str> {
    path.strip_prefix("plugins/")?.split('/').next()
}

/// `info/exclude` of the repository: the same rule for a person who runs `git status` by hand in the directory;
/// the code does not depend on it.
pub const EXCLUDE: &str = "\
# WebCyclone: only the configuration is in this repository (settings, key bindings, plugins).
/*
!/settings.toml
!/keymap.toml
!/plugins/
/plugins/*
!/plugins/*/
/plugins/**/.*
/plugins/**/node_modules/
";

#[cfg(test)]
mod tests {
    use super::*;

    /// AG-4, AG-5: the settings, the key bindings and the files of plugins are configuration; the data of the
    /// application, hidden names and packages of npm are not.
    #[test]
    fn ag4_ag5_what_is_configuration() {
        for yes in [
            "settings.toml",
            "keymap.toml",
            "plugins/acme.hello/plugin.toml",
            "plugins/acme.hello/src/main.ts",
            "plugins/acme.hello/frozen/frozen.toml",
            "plugins/acme.hello/frozen/src/main.ts",
            "plugins/acme.lines/grammar.wasm",
            "plugins/acme.hello/recordings/first.json",
            "plugins/acme.x/src/имя файла.ts",
        ] {
            assert!(is_configuration(yes), "{yes}");
        }
        for no in [
            "plugin-permissions.toml",
            "plugin-permissions.toml.lock",
            "trusted-projects.toml",
            // The records of the gate of the ports to Rust and what a build needs (docs/decisions/0131).
            "port-gates/acme.todo.toml",
            "port-fell-backs/acme.todo.toml",
            "rust-sets/0123abcd/Cargo.toml",
            "plugin-cache/bytecode/x.wcbc",
            "plugin-data/acme.hello/global.json",
            "downloads/typescript/x",
            "session.toml",
            "recent-projects.toml",
            ".settings.toml.123-0.tmp",
            ".DS_Store",
            "configuration.git/HEAD",
            "plugins/README.md",
            "plugins/.DS_Store",
            "plugins/.hidden/plugin.toml",
            "plugins/acme.hello/.DS_Store",
            "plugins/acme.hello/.git/config",
            "plugins/acme.hello/.gitignore",
            "plugins/acme.hello/.gitattributes",
            "plugins/acme.hello/.frozen-new-1/frozen.toml",
            "plugins/acme.hello/.frozen-old-1/frozen.toml",
            "plugins/acme.hello/src/.main.ts.swp",
            "plugins/acme.hello/node_modules/x/index.js",
            "plugins/acme.hello/",
            "plugins/acme.hello",
            "plugins//x",
        ] {
            assert!(!is_configuration(no), "{no}");
        }
        assert_eq!(
            plugin_of("plugins/acme.hello/src/main.ts"),
            Some("acme.hello")
        );
        assert_eq!(plugin_of("settings.toml"), None);
    }
}

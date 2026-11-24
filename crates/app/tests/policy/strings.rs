//! QA-4: the string resources and the code that uses them agree.
//!
//! `rust_i18n` shows the key itself when a text is missing, so a typo in a key compiles.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use crate::workspace;

/// The keys of a locale file, nested tables joined with dots.
fn resource_keys(table: &toml::Table, prefix: &str, keys: &mut BTreeSet<String>) {
    for (name, value) in table {
        let key = match prefix {
            "" => name.clone(),
            prefix => format!("{prefix}.{name}"),
        };
        match value {
            toml::Value::Table(table) => resource_keys(table, &key, keys),
            _ => {
                keys.insert(key);
            }
        }
    }
}

/// The keys of the `t!` calls in a source file. A call whose key is not a literal is an error:
/// this check would not see it.
fn used_keys(source: &str) -> Result<BTreeSet<String>, String> {
    let mut keys = BTreeSet::new();
    for (start, call) in source.match_indices("t!(") {
        let before = source[..start].chars().next_back();
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            continue; // another macro, such as `assert!(`
        }
        let argument = source[start + call.len()..].trim_start();
        let key = argument
            .strip_prefix('"')
            .and_then(|key| key.split_once('"'))
            .ok_or_else(|| {
                let shown: String = argument.chars().take(40).collect();
                format!("the key of a `t!` call must be a string literal: t!({shown}")
            })?;
        keys.insert(key.0.to_owned());
    }
    Ok(keys)
}

/// The keys that a plugin names in its contributions (`title-key` and the like). The other
/// direction, a key without a text, is an error of the registry.
fn contributed_keys(resources: &BTreeSet<String>, sources: &[String]) -> BTreeSet<String> {
    let named = |key: &&String| {
        let literal = format!("\"{key}\"");
        sources.iter().any(|source| source.contains(&literal))
    };
    resources.iter().filter(named).cloned().collect()
}

fn rust_files(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("the source directory is readable") {
        let path = entry.expect("the directory entry is readable").path();
        if path.is_dir() {
            rust_files(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

/// The directories of all crates of the workspace.
fn crate_dirs() -> Vec<PathBuf> {
    workspace::members(&workspace::metadata())
        .into_iter()
        .map(|package| {
            let manifest = Path::new(workspace::text(package, "manifest_path"));
            manifest.parent().expect("a crate directory").to_owned()
        })
        .collect()
}

#[test]
fn qa4_every_used_string_has_an_english_text_and_every_text_is_used() {
    let mut problems = Vec::new();
    let mut checked = 0;
    for dir in crate_dirs() {
        let mut files = Vec::new();
        rust_files(&dir.join("src"), &mut files);
        let mut used = BTreeSet::new();
        let mut sources = Vec::new();
        for file in files {
            let source = std::fs::read_to_string(&file).expect("the source file is readable");
            match used_keys(&source) {
                Ok(keys) => used.extend(keys),
                Err(problem) => problems.push(format!("{}: {problem}", file.display())),
            }
            sources.push(source);
        }

        let locale = dir.join("locales/en.toml");
        let mut resources = BTreeSet::new();
        if locale.exists() {
            let text = std::fs::read_to_string(&locale).expect("the locale file is readable");
            let table = text.parse().unwrap_or_else(|error| {
                panic!("{}: {error}", locale.display());
            });
            resource_keys(&table, "", &mut resources);
            // Without this a changed text does not reach the binary until something else changes.
            let build = std::fs::read_to_string(dir.join("build.rs")).unwrap_or_default();
            if !build.contains("cargo:rerun-if-changed=locales") {
                problems.push(format!(
                    "{}: build.rs must print `cargo:rerun-if-changed=locales`",
                    dir.display()
                ));
            }
        }
        for key in used.difference(&resources) {
            problems.push(format!("{}: no text for `{key}`", locale.display()));
        }
        let is_builtin = dir
            .parent()
            .is_some_and(|dir| dir.ends_with("crates/builtin"));
        // The crates of the core that register a plugin of their own.
        let core_plugins = ["crates/app", "crates/editor", "crates/ui"];
        let is_core_plugin = core_plugins.iter().any(|plugin| dir.ends_with(plugin));
        if is_builtin || is_core_plugin {
            used.extend(contributed_keys(&resources, &sources));
        }
        for key in resources.difference(&used) {
            problems.push(format!("{}: `{key}` is not used", locale.display()));
        }
        checked += used.len();
    }
    assert!(checked > 0, "no string resources found");
    assert!(
        problems.is_empty(),
        "the string resources and the code disagree:\n  {}",
        problems.join("\n  ")
    );
}

#[test]
fn qa4_used_keys_are_found_in_any_layout_of_the_call() {
    let source = r#"
        let a = t!("window.title");
        let b = t!(
            "cli.error",
            reason = error
        );
        assert!("not a key".is_empty());
    "#;
    let expected = ["cli.error", "window.title"].map(str::to_owned);
    assert_eq!(used_keys(source), Ok(BTreeSet::from(expected)));
    assert!(
        used_keys("t!(key)").is_err(),
        "the check cannot see the key"
    );
}

#[test]
fn qa4_keys_in_the_contributions_of_a_builtin_plugin_are_used() {
    let resources = BTreeSet::from(["a.title", "a.title_2", "b"].map(str::to_owned));
    let sources = [
        "title_key: \"a.title\".into(),".to_owned(),
        "// b".to_owned(),
    ];
    assert_eq!(
        contributed_keys(&resources, &sources),
        BTreeSet::from(["a.title".to_owned()])
    );
}

#[test]
fn qa4_resource_keys_join_nested_tables() {
    let table = "top = \"1\"\n[a]\nb = \"2\"\n[a.c]\nd = \"3\""
        .parse()
        .unwrap();
    let mut keys = BTreeSet::new();
    resource_keys(&table, "", &mut keys);
    assert_eq!(
        keys,
        BTreeSet::from(["a.b", "a.c.d", "top"].map(str::to_owned))
    );
}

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

/// The files of the English texts of a crate, as `rust_i18n` finds them: `en.toml` and, for a part of the crate,
/// `<part>.en.toml` in a directory below (docs/decisions/0175).
fn english_files(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("the directory of the texts is readable") {
        let path = entry.expect("the directory entry is readable").path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if path.is_dir() {
            english_files(&path, files);
        } else if name == "en.toml" || name.ends_with(".en.toml") {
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
            let mut files = Vec::new();
            english_files(&dir.join("locales"), &mut files);
            assert!(files.contains(&locale), "{files:?}");
            for file in files {
                let text = std::fs::read_to_string(&file).expect("the locale file is readable");
                let table = text.parse().unwrap_or_else(|error| {
                    panic!("{}: {error}", file.display());
                });
                let mut keys = BTreeSet::new();
                resource_keys(&table, "", &mut keys);
                for key in keys {
                    if !resources.insert(key.clone()) {
                        problems.push(format!("{}: `{key}` is given twice", file.display()));
                    }
                }
            }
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

/// The texts of the errors of the application that are written into its code: the fields of an `ApiError`,
/// the arguments of `ErrorCode::….error(…)` and `io::Error::other(…)` that are string literals. The tests of
/// a file (after its `#[cfg(test)]`) do not count.
fn texts_in_the_code(source: &str) -> Vec<(usize, String)> {
    let code = source.split("#[cfg(test)]").next().unwrap_or_default();
    let lines: Vec<&str> = code.lines().collect();
    let is_text = |text: &str| text.starts_with('"') || text.starts_with("format!(\"");
    let mut found = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        let field = ["place: ", "message: ", "expected: ", "fix: "]
            .iter()
            .any(|field| trimmed.strip_prefix(field).is_some_and(is_text));
        let other = trimmed
            .split_once("Error::other(")
            .is_some_and(|(_, after)| is_text(after.trim_start()));
        let mut call = false;
        if let Some((_, after)) = line.split_once(".error(") {
            call = is_text(after.trim_start());
            for (next, argument) in lines.iter().enumerate().skip(at + 1).take(5) {
                let argument = argument.trim();
                if argument.starts_with(')') {
                    break;
                }
                if is_text(argument) {
                    found.push((next + 1, argument.to_owned()));
                }
            }
        }
        if field || other || call {
            found.push((at + 1, trimmed.to_owned()));
        }
    }
    found
}

/// QA-4: what the application tells the user in its errors is a resource, not a text in its code. The test
/// above sees the keys that are used and the texts that are there; a text written into the code has no key
/// to miss, so it did not see the messages of the set of projects (finding 12 of the review of stage 2a,
/// docs/decisions/0044). This looks at the code of the application (`crates/app/src`), whose errors are
/// shown in its windows. The core and the plugins say their errors in English to the developers of
/// plugins too (docs/decisions/0005) and are not looked at.
#[test]
fn qa4_the_errors_the_application_shows_are_texts_of_its_resources() {
    let app = crate_dirs()
        .into_iter()
        .find(|dir| dir.ends_with("crates/app"))
        .expect("the crate of the application");
    let mut files = Vec::new();
    rust_files(&app.join("src"), &mut files);
    let mut problems = Vec::new();
    for file in files {
        let source = std::fs::read_to_string(&file).expect("the source file is readable");
        for (line, text) in texts_in_the_code(&source) {
            problems.push(format!("{}:{line}: {text}", file.display()));
        }
    }
    assert!(
        problems.is_empty(),
        "texts for the user in the code, not in `locales/en.toml`:\n  {}",
        problems.join("\n  ")
    );
}

#[test]
fn qa4_texts_in_the_code_are_found_in_every_form_of_an_error() {
    let source = "let a = ApiError {\n    message: \"text\".into(),\n    fix: format!(\"x {y}\"),\n    expected: t!(\"key\").into(),\n};\nlet b = std::io::Error::other(\"gone\");\nlet c = code.error(\n    format!(\"project {}\", root),\n    message,\n    \"expected\",\n    t!(\"fix\"),\n);\nlet d = code.error(\"place\", m, e, f);\n#[cfg(test)]\nmod tests { const X: &str = message: \"in a test\"; }\n";
    let found: Vec<usize> = texts_in_the_code(source)
        .into_iter()
        .map(|(line, _)| line)
        .collect();
    assert_eq!(found, [2, 3, 6, 8, 10, 13]);
}

//! AR-3: a built-in plugin reaches the disk and other programs only through the services of the core. The
//! dependency rules do not see it: `std` has the file system, and `ignore`, which the plugin `search` uses
//! for the rules of `.gitignore`, can walk directories too (docs/decisions/0028).

use std::{fs, path::Path};

use crate::workspace;

/// What the code of a built-in plugin must not call.
const FORBIDDEN: [&str; 12] = [
    "std::fs",
    "fs::",
    "std::process",
    "std::net",
    "File::",
    "WalkBuilder",
    "WalkParallel",
    "Walk::",
    "Gitignore::new",
    "Gitignore::global",
    "build_global",
    "gitconfig_excludes_path",
];

/// What is not the disk nor another program: the number of this process, which the plugin `lsp` gives its
/// server as `processId` so that the server ends with the application (docs/decisions/0025).
const ALLOWED: [&str; 1] = ["std::process::id()"];

/// Where a forbidden call is, as `file:line: text`.
fn violations(source: &str, file: &str) -> Vec<String> {
    let lines = source.lines().enumerate();
    let code = lines.filter(|(_, line)| !line.trim_start().starts_with("//"));
    let found = code.filter_map(|(number, line)| {
        let rest = ALLOWED
            .iter()
            .fold(line.to_owned(), |rest, allowed| rest.replace(allowed, ""));
        let call = FORBIDDEN.iter().find(|call| rest.contains(*call))?;
        Some(format!(
            "{file}:{}: {call} in `{}`",
            number + 1,
            line.trim()
        ))
    });
    found.collect()
}

fn sources(directory: &Path, found: &mut Vec<std::path::PathBuf>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

#[test]
fn ar3_the_plugin_search_reads_the_disk_only_through_the_core() {
    let root = workspace::root();
    let mut files = Vec::new();
    for plugin in fs::read_dir(root.join("crates/builtin")).unwrap() {
        sources(&plugin.unwrap().path().join("src"), &mut files);
    }
    assert!(
        files
            .iter()
            .any(|file| file.ends_with("crates/builtin/search/src/files.rs")),
        "the plugin search is looked at"
    );
    let mut found = Vec::new();
    for file in &files {
        let source = fs::read_to_string(file).unwrap();
        let name = file.strip_prefix(&root).unwrap().display().to_string();
        found.extend(violations(&source, &name));
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn ar3_a_call_of_the_disk_is_seen_and_a_comment_is_not() {
    let source = "use std::fs;\n// std::fs in a comment\nlet walk = ignore::WalkBuilder::new(root);\n\
        let id = std::process::id();\nlet child = std::process::Command::new(\"tsc\");\n";
    assert_eq!(
        violations(source, "a.rs"),
        [
            "a.rs:1: std::fs in `use std::fs;`",
            "a.rs:3: WalkBuilder in `let walk = ignore::WalkBuilder::new(root);`",
            "a.rs:5: std::process in `let child = std::process::Command::new(\"tsc\");`"
        ]
    );
}

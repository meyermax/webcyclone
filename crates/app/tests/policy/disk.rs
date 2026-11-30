//! AR-3: a built-in plugin reaches the disk and other programs only through the services of the core. The
//! dependency rules do not see it: `std` has the file system, and `ignore`, which the plugin `search` uses
//! for the rules of `.gitignore`, can walk directories too (docs/decisions/0028).

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::workspace;

/// What the code of a built-in plugin must not call. A fast first look at the text: Clippy sees what a path
/// resolves to (`crates/builtin/clippy.toml`), this test sees the usual spellings, also with an alias.
const FORBIDDEN: [&str; 19] = [
    "std::fs",
    "fs::",
    "fs as",
    "process::",
    "Command::new",
    "net::",
    "File::",
    "WalkBuilder",
    "WalkParallel",
    "Walk::",
    "Gitignore::new",
    "Gitignore::global",
    // `GitignoreBuilder::add` reads a file; `add_line` takes a text.
    ".add(",
    "build_global",
    "gitconfig_excludes_path",
    "set_current_dir",
    "extern \"",
    "unsafe",
    // An `allow` of what Clippy forbids.
    "clippy::disallowed",
];

/// The line in `lib.rs` of every built-in plugin: no `unsafe`, so no `extern "C"`, and nothing Clippy
/// forbids, and no `allow` can undo it.
const FORBID: &str =
    "#![forbid(unsafe_code, clippy::disallowed_methods, clippy::disallowed_types)]";

/// What is not the disk nor another program: the number of this process, which the plugin `lsp` gives its
/// server as `processId` so that the server ends with the application (docs/decisions/0025); the results
/// of a search, which go to the service `search` of the core (`search.add`); what a plugin asks the service
/// `processes` of the core to run (`ProcessCommand::new`, docs/decisions/0051); the line above.
const ALLOWED: [&str; 4] = [
    "std::process::id()",
    "search.add(",
    "ProcessCommand::new(",
    FORBID,
];

/// What Clippy must forbid in the built-in plugins: one path of each kind of the review of stage 2.
const CLIPPY_FORBIDS: [&str; 9] = [
    "std::fs::File",
    "std::fs::read_to_string",
    "std::process::Command",
    "std::net::TcpStream",
    "std::os::unix::net::UnixStream",
    "std::path::Path::exists",
    "ignore::WalkBuilder",
    "ignore::gitignore::GitignoreBuilder::add",
    "ignore::gitignore::Gitignore::new",
];

/// What Clippy must forbid in the module of the native views of a built-in plugin, which has GPUI: what
/// changes the whole process (docs/decisions/0051). `BorrowAppContext` is how a context that is not `App`
/// reaches the same globals: the trait has a path of its own.
const GPUI_FORBIDS: [&str; 8] = [
    "gpui::App::set_global",
    "gpui::App::bind_keys",
    "gpui::App::open_window",
    "gpui::App::quit",
    "gpui::BorrowAppContext::set_global",
    "gpui::BorrowAppContext::update_global",
    "gpui_component::theme::Theme::change",
    "gpui_component::theme::Theme::global_mut",
];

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

/// The directories of the built-in plugins.
fn plugins(root: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(root.join("crates/builtin")).unwrap();
    let paths = entries.map(|entry| entry.unwrap().path());
    let mut plugins: Vec<_> = paths.filter(|path| path.is_dir()).collect();
    plugins.sort();
    plugins
}

fn sources(directory: &Path, found: &mut Vec<PathBuf>) {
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
    for plugin in plugins(&root) {
        sources(&plugin.join("src"), &mut files);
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
        let id = std::process::id();\nlet child = std::process::Command::new(\"tsc\");\n\
        let asked = ProcessCommand::new(\"git\", [\"status\"]);\nlet c = Command::new(\"sh\");\n";
    assert_eq!(
        violations(source, "a.rs"),
        [
            "a.rs:1: std::fs in `use std::fs;`",
            "a.rs:3: WalkBuilder in `let walk = ignore::WalkBuilder::new(root);`",
            "a.rs:5: process:: in `let child = std::process::Command::new(\"tsc\");`",
            // The request to the service is not the type of `std` of the same name.
            "a.rs:7: Command::new in `let c = Command::new(\"sh\");`"
        ]
    );
}

/// The ways around the rule that the review of stage 2 found (finding 2): each is seen.
#[test]
fn ar3_the_ways_around_the_core_of_the_review_are_seen() {
    for (line, call) in [
        ("use std::{fs as f, process::Command};", "fs as"),
        ("let shell = Command::new(\"sh\").spawn();", "Command::new"),
        (
            "let socket = std::os::unix::net::UnixStream::connect(path);",
            "net::",
        ),
        ("use std::os::unix::{net::UnixStream};", "net::"),
        ("#[allow(unsafe_code)]", "unsafe"),
        (
            "unsafe extern \"C\" { fn system(command: *const i8) -> i32; }",
            "extern \"",
        ),
        ("extern \"C\" {", "extern \""),
        (
            "let _ = builder.add(\"/Users/someone/.ssh/config\");",
            ".add(",
        ),
        ("#[allow(clippy::disallowed_methods)]", "clippy::disallowed"),
        (
            "std::env::set_current_dir(\"/\").unwrap();",
            "set_current_dir",
        ),
    ] {
        let found = violations(line, "a.rs");
        assert_eq!(found, [format!("a.rs:1: {call} in `{line}`")], "{line}");
    }
    for allowed in [
        "if !self.host.search.add(query.run, results)? {",
        "\"processId\": std::process::id(),",
        FORBID,
    ] {
        assert_eq!(
            violations(allowed, "a.rs"),
            Vec::<String>::new(),
            "{allowed}"
        );
    }
}

/// AR-3, step 13 of stage 2: Clippy forbids the paths in every built-in plugin, and `forbid` keeps any
/// `allow` from undoing it. Clippy reads the nearest `clippy.toml` above the directory of the crate, so the
/// file is in `crates/builtin` and no plugin has one of its own.
#[test]
fn ar3_every_built_in_plugin_forbids_unsafe_and_what_clippy_forbids() {
    let root = workspace::root();
    let plugins = plugins(&root);
    assert!(plugins.len() >= 4, "{plugins:?}");
    for plugin in &plugins {
        let name = plugin.strip_prefix(&root).unwrap().display().to_string();
        assert!(plugin.join("Cargo.toml").is_file(), "{name} is a crate");
        let lib = fs::read_to_string(plugin.join("src/lib.rs")).unwrap();
        assert!(
            lib.lines().any(|line| line.trim() == FORBID),
            "{name}/src/lib.rs has no line {FORBID}"
        );
        for own in ["clippy.toml", ".clippy.toml"] {
            let own = plugin.join(own);
            assert!(
                !own.exists(),
                "{}: Clippy would read it instead",
                own.display()
            );
        }
    }
    let clippy = fs::read_to_string(root.join("crates/builtin/clippy.toml"))
        .expect("crates/builtin/clippy.toml: what Clippy forbids in the built-in plugins");
    let table: toml::Table = clippy.parse().unwrap();
    let paths: Vec<&str> = ["disallowed-types", "disallowed-methods"]
        .iter()
        .flat_map(|key| table[*key].as_array().unwrap())
        .map(|entry| entry["path"].as_str().unwrap())
        .collect();
    for forbidden in CLIPPY_FORBIDS.iter().chain(&GPUI_FORBIDS) {
        assert!(
            paths.contains(forbidden),
            "clippy.toml does not forbid {forbidden}"
        );
    }
    for name in [".clippy.toml", "clippy.toml"] {
        assert!(
            !root.join(name).exists(),
            "{name} at the root: Clippy of the plugins would still read crates/builtin/clippy.toml, but \
             the rules would be in two places"
        );
    }
}

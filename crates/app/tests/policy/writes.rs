//! REL-1 (docs/decisions/0047, 0114): every write of a file of the product goes through `webcyclone_core::writes` —
//! the calls that make, rename and link files there, and `writes::write`, which does again a write the system refused
//! this process. A new writer that calls the system around it would not be done again and would turn the refusal of
//! the process on at its first refusal. A fast first look at the text of the sources: the usual spellings of the calls
//! of `std` that write; a line that calls `writes::` is the core's.
//!
//! What writes around it on purpose is named below with why.

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::workspace;

/// The calls of the system that make, write over, rename or link a file or a directory.
const WRITES: [&str; 14] = [
    "fs::write(",
    "fs::rename(",
    "File::create(",
    "File::create_new(",
    "fs::copy(",
    "fs::hard_link(",
    "DirBuilder::new(",
    "fs::create_dir_all(",
    "fs::create_dir(",
    ".create(true)",
    ".create_new(true)",
    ".persist(",
    "renameat_with(",
    " symlink(",
];

/// The files that write around `writes`, with why (docs/decisions/0114, the table of the report).
const AROUND: [(&str, &str); 13] = [
    ("crates/core/src/writes.rs", "the calls themselves"),
    (
        "crates/core/src/downloads.rs",
        "SEC-3: what is downloaded is not a file of the person; the plugin downloads again (docs/decisions/0047)",
    ),
    (
        "crates/core/src/downloads/archive.rs",
        "SEC-3: as downloads.rs",
    ),
    (
        "crates/core/src/program_log.rs",
        "the log of the program: a line that cannot be written is lost without a word, and the next one looks for the \
         file again (docs/decisions/0191)",
    ),
    (
        "crates/config_repository/src/repository.rs",
        "the repository of the settings: git, another process, writes it; its calls end the change of an agent, who \
         repeats it",
    ),
    ("crates/config_repository/src/saves.rs", "as repository.rs"),
    (
        "crates/app/src/control/plugins/act.rs",
        "`plugins.create`: the folder of a plugin in the repository of the settings, an act of an agent",
    ),
    (
        "crates/control_api/src/socket.rs",
        "the directory of the socket of the control API: made once when the API starts; turning it off and on again \
         starts it again",
    ),
    (
        "crates/control_api/src/server.rs",
        "the socket of the control API: as socket.rs",
    ),
    (
        "crates/plugin_host/src/lifecycle/bytecode.rs",
        "the cache of the compiled code of a plugin: made again at the next loading",
    ),
    (
        "crates/plugin_host/src/lifecycle/frozen.rs",
        "the frozen copy of a plugin: a person or an agent freezes again; tried three times at once (docs/decisions/0046)",
    ),
    (
        "crates/plugin_host/src/lifecycle/global.rs",
        "the folder of the global plugins, made to be watched; nothing is lost without it",
    ),
    (
        "crates/plugin_host/src/set/mod.rs",
        "the closed set of the versions in Rust laid out from the archive the application carries: whole or not at \
         all, through one rename, and laid out again at the next build (docs/decisions/0126)",
    ),
];

#[test]
fn rel1_every_write_of_the_product_goes_through_the_core() {
    let root = workspace::root();
    let mut found = Vec::new();
    for file in product_sources(&root.join("crates")) {
        let name = relative(&root, &file);
        if AROUND.iter().any(|(around, _)| *around == name) {
            continue;
        }
        let text = fs::read_to_string(&file).unwrap();
        for (number, line) in product_text(&text).lines().enumerate() {
            let code = line.trim_start();
            if code.starts_with("//") || line.contains("writes::") {
                continue;
            }
            if let Some(call) = WRITES.iter().find(|call| line.contains(**call)) {
                found.push(format!("{name}:{}: `{call}`: {code}", number + 1));
            }
        }
    }
    assert!(
        found.is_empty(),
        "writes around `webcyclone_core::writes` (call `writes::write` and the calls of `writes`, or name the file in \
         AROUND with why):\n{}",
        found.join("\n")
    );
}

/// The list of what writes around the core is about files that are there and still write.
#[test]
fn rel1_what_writes_around_the_core_is_there() {
    let root = workspace::root();
    for (file, why) in AROUND {
        assert!(!why.is_empty());
        let text = fs::read_to_string(root.join(file)).unwrap_or_else(|_| panic!("{file} is gone"));
        let text = product_text(&text);
        assert!(
            WRITES.iter().any(|call| text.contains(call)),
            "{file} writes nothing any more: take it out of AROUND"
        );
    }
}

/// The text before the tests that are written in the same file.
fn product_text(text: &str) -> &str {
    let mut at = 0;
    let mut lines = text.split_inclusive('\n').peekable();
    while let Some(line) = lines.next() {
        let is_test = line.trim_start().starts_with("#[cfg(") && line.contains("test");
        if is_test
            && lines
                .peek()
                .is_some_and(|next| next.trim_start().starts_with("mod ") && next.contains('{'))
        {
            return &text[..at];
        }
        at += line.len();
    }
    text
}

/// The `.rs` files of the product under `crates`: not the tests, the examples, the benchmark and the build scripts,
/// nor the modules that only the tests compile.
fn product_sources(crates: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut directories = vec![crates.to_owned()];
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if path.is_dir() {
                let skipped = ["tests", "examples", "benchmark", "target", "guest"];
                if !skipped.contains(&name.as_str()) && !name.ends_with("_tests") {
                    directories.push(path);
                }
            } else if name.ends_with(".rs")
                && name != "build.rs"
                && !name.starts_with("tests")
                && !name.ends_with("_tests.rs")
            {
                files.push(path);
            }
        }
    }
    let only_for_tests = modules_of_tests(&files);
    files.retain(|file| !only_for_tests.contains(file));
    files.sort();
    files
}

/// The files of the modules declared under `#[cfg(test)]` (or `#[cfg(all(test, …))]`), with `#[path]` too.
fn modules_of_tests(files: &[PathBuf]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for file in files {
        let text = fs::read_to_string(file).unwrap();
        let lines: Vec<&str> = text.lines().map(str::trim).collect();
        for (index, line) in lines.iter().enumerate() {
            if !(line.starts_with("#[cfg(") && line.contains("test")) {
                continue;
            }
            let mut path = None;
            for next in &lines[index + 1..] {
                if let Some(given) = next.strip_prefix("#[path = \"") {
                    path = given.strip_suffix("\"]").map(str::to_owned);
                    continue;
                }
                if let Some(module) = next
                    .strip_prefix("mod ")
                    .or_else(|| next.strip_prefix("pub mod "))
                    .or_else(|| next.strip_prefix("pub(crate) mod "))
                    .and_then(|rest| rest.strip_suffix(';'))
                {
                    let stem = file.file_stem().unwrap().to_string_lossy();
                    let directory = match stem.as_ref() {
                        "mod" | "lib" | "main" => file.parent().unwrap().to_owned(),
                        _ => file.with_extension(""),
                    };
                    match &path {
                        Some(path) => found.push(file.parent().unwrap().join(path)),
                        None => {
                            found.push(directory.join(format!("{module}.rs")));
                            found.push(directory.join(module).join("mod.rs"));
                        }
                    }
                }
                break;
            }
        }
    }
    found
}

fn relative(root: &Path, file: &Path) -> String {
    file.strip_prefix(root)
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

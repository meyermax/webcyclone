//! A plugin of several files: from the entry along its imports, each file converted in an instance of its
//! own; the engine gets "module → JavaScript", the table of resolved imports and the order of the modules.
//!
//! The rules of an import (docs/decisions/0072):
//! - `webcyclone:plugin` is the SDK, the host gives it;
//! - `./x` and `../x` are files of the plugin: `x.ts` as written, `x.js` for `x.ts` (the custom of
//!   TypeScript), without an extension `x.ts` and then `x/index.ts`, `./x/` and `.` for `x/index.ts`; never
//!   outside of the folder of the plugin;
//! - a package of npm, a module of Node.js (`node:fs`), a URL: refused, a plugin of API 0.4 has no
//!   dependencies;
//! - `import type` is erased and loads nothing, so it is not resolved;
//! - a cycle of imports is allowed: QuickJS runs it as ES modules do, a name read before it is
//!   initialized is a `ReferenceError` at run time, with its place.
//!
//! Paths are compared as they are written, letter case too: a plugin that runs on macOS runs on Linux.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    time::Instant,
};

use webcyclone_plugin_api::{positions::Lines, text::Range};

pub use crate::answer::ImportKind;
use crate::{
    answer::{self, Answer},
    problem::{Code, Place, Problem},
    sandbox::{Limits, Run, Sandbox, Watchdog},
};

/// The name of the SDK in the source of a plugin (docs/decisions/0069).
pub const SDK_MODULE: &str = "webcyclone:plugin";

/// A plugin converted to JavaScript.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Converted {
    /// The entry, a key of `modules`.
    pub entry: String,
    /// The module name — the path of the file from the folder of the plugin — and its JavaScript. The lines
    /// and the UTF-16 columns of the JavaScript are those of the TypeScript.
    pub modules: BTreeMap<String, String>,
    /// For the loader of the engine: (the importing module, the specifier as written) → the module it names
    /// or [`SDK_MODULE`]. Static and dynamic imports with a literal; `import type` is not here.
    pub imports: BTreeMap<(String, String), String>,
    /// Every module once, a module after the modules it imports (as far as a cycle allows), the entry last.
    pub order: Vec<String>,
}

pub(crate) fn convert(
    sandbox: &Sandbox,
    files: &BTreeMap<String, String>,
    entry: &str,
    limits: &Limits,
) -> Result<Converted, Vec<Problem>> {
    check_files(files, limits)?;
    if !files.contains_key(entry) {
        return Err(vec![Problem::new(
            Code::MissingFile,
            Some(Place::file(entry)),
            format!("the entry `{entry}` is not a file of the plugin"),
            "a TypeScript file of the plugin as its entry (`main` of plugin.toml)",
            "create the file or name an existing one in `main`",
        )]);
    }
    let deadline = Instant::now() + limits.time;
    let _watchdog = Watchdog::start(sandbox.engine(), deadline);
    let mut converted = Converted {
        entry: entry.to_owned(),
        ..Converted::default()
    };
    let mut problems = Vec::new();
    // Each module with the modules it imports, in the order of its source.
    let mut edges: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut queue = VecDeque::from([entry.to_owned()]);
    let mut seen = BTreeSet::from([entry.to_owned()]);
    while let Some(module) = queue.pop_front() {
        let text = &files[&module];
        let file = match convert_file(sandbox, &module, text, limits, deadline) {
            Ok(file) => file,
            Err(Failed {
                problems: found,
                stop,
            }) => {
                problems.extend(found);
                if stop {
                    break;
                }
                continue;
            }
        };
        let lines = Lines::new(text);
        let (javascript, imports) = (file.javascript, file.imports);
        let mut targets = Vec::new();
        for import in imports {
            if import.kind == ImportKind::Type {
                continue;
            }
            let range = lines.range(text, import.start..import.end);
            match resolve(files, &module, &import.specifier) {
                Ok(target) => {
                    converted
                        .imports
                        .insert((module.clone(), import.specifier.clone()), target.clone());
                    if target != SDK_MODULE {
                        targets.push(target.clone());
                        if seen.insert(target.clone()) {
                            queue.push_back(target);
                        }
                    }
                }
                Err(refusal) => problems.push(Problem::new(
                    refusal.code,
                    Some(Place::at(module.clone(), range)),
                    refusal.message,
                    refusal.expected,
                    refusal.fix,
                )),
            }
        }
        edges.insert(module.clone(), targets);
        converted.modules.insert(module, javascript);
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    converted.order = order(entry, &edges);
    Ok(converted)
}

/// One file converted: its JavaScript and its imports, without following them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConvertedFile {
    pub javascript: String,
    /// In the order of the source.
    pub imports: Vec<Import>,
}

/// An import of a file or an export `… from`, as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Import {
    /// The specifier, the value of the string.
    pub specifier: String,
    /// `import type`, `export type … from` or a dynamic `import()` with a string.
    pub kind: ImportKind,
    /// The string with its quotes.
    pub range: Range,
}

pub(crate) struct Failed {
    pub problems: Vec<Problem>,
    /// The deadline of the whole conversion passed: no other file converts either.
    pub stop: bool,
}

impl Failed {
    fn one(problem: Problem) -> Self {
        Self {
            problems: vec![problem],
            stop: false,
        }
    }
}

/// One file in an instance of its own: its JavaScript and its imports with their byte offsets, or its problems.
pub(crate) fn convert_file(
    sandbox: &Sandbox,
    module: &str,
    text: &str,
    limits: &Limits,
    deadline: Instant,
) -> Result<FileAnswer, Failed> {
    let lines = Lines::new(text);
    let place = |start: usize, end: usize| Place::at(module, lines.range(text, start..end));
    if let Some(at) = text.find('\0') {
        return Err(Failed::one(Problem::new(
            Code::NotText,
            Some(place(at, at + 1)),
            "the file holds the character NUL",
            "TypeScript text",
            "remove the character, or write `\\0` in a string",
        )));
    }
    if text.len() > limits.file_bytes {
        return Err(Failed::one(too_big_file(module, text.len(), limits)));
    }
    let answer = match sandbox.run(text.as_bytes(), limits.memory_bytes, deadline) {
        Run::Answer(bytes) => answer::read(&bytes).map_err(|error| {
            Failed::one(failed(module, &format!("its answer is broken: {error}")))
        })?,
        Run::TooDeep => {
            return Err(Failed::one(Problem::new(
                Code::TooDeep,
                Some(Place::file(module)),
                "the file is nested deeper than the converter can follow",
                "brackets, conditions and calls nested a few hundred levels deep at most",
                "split the deeply nested expression into named parts",
            )));
        }
        Run::TooBig => {
            return Err(Failed::one(Problem::new(
                Code::TooBig,
                Some(Place::file(module)),
                format!(
                    "the conversion of the file needs more than {} of memory",
                    size(limits.memory_bytes)
                ),
                "a file that a person writes",
                "split the file into several modules",
            )));
        }
        Run::TooSlow => {
            return Err(Failed {
                problems: vec![Problem::new(
                    Code::TooSlow,
                    Some(Place::file(module)),
                    format!(
                        "the conversion of the plugin took more than {} s",
                        limits.time.as_secs_f64()
                    ),
                    "a plugin that converts in a fraction of a second",
                    "split large files; a file of 10 000 lines converts in a few milliseconds",
                )],
                stop: true,
            });
        }
        Run::Failed(message) => return Err(Failed::one(failed(module, &message))),
    };
    match answer {
        Answer::Converted {
            javascript,
            imports,
        } => Ok(FileAnswer {
            javascript,
            imports,
        }),
        Answer::Problems {
            problems: found,
            omitted,
        } => {
            let mut problems = Vec::with_capacity(found.len() + 1);
            for problem in found {
                let Some(code) = Code::from_guest(&problem.code) else {
                    problems.push(failed(
                        module,
                        &format!("it wrote the code `{}`", problem.code),
                    ));
                    continue;
                };
                problems.push(Problem::new(
                    code,
                    Some(place(problem.start, problem.end)),
                    problem.message,
                    problem.expected,
                    problem.fix,
                ));
            }
            if omitted > 0 {
                problems.push(Problem::new(
                    code_of_last(&problems),
                    Some(Place::file(module)),
                    format!("{omitted} more problems in the file are not shown"),
                    "a file without these problems",
                    "fix the problems above first",
                ));
            }
            Err(Failed {
                problems,
                stop: false,
            })
        }
    }
}

/// What the guest answered for a file, with byte offsets.
pub(crate) struct FileAnswer {
    pub javascript: String,
    pub imports: Vec<answer::Import>,
}

impl FileAnswer {
    pub fn into_public(self, text: &str) -> ConvertedFile {
        let lines = Lines::new(text);
        ConvertedFile {
            javascript: self.javascript,
            imports: self
                .imports
                .into_iter()
                .map(|import| Import {
                    specifier: import.specifier,
                    kind: import.kind,
                    range: lines.range(text, import.start..import.end),
                })
                .collect(),
        }
    }
}

fn too_big_file(module: &str, length: usize, limits: &Limits) -> Problem {
    Problem::new(
        Code::TooBig,
        Some(Place::file(module)),
        format!(
            "the file has {length} bytes, more than {}",
            size(limits.file_bytes)
        ),
        format!("a file of at most {}", size(limits.file_bytes)),
        "split the file into several modules",
    )
}

fn code_of_last(problems: &[Problem]) -> Code {
    problems
        .last()
        .map_or(Code::TypescriptSyntax, |problem| problem.code)
}

fn failed(module: &str, what: &str) -> Problem {
    Problem::new(
        Code::ConverterFailed,
        Some(Place::file(module)),
        format!("the converter of TypeScript failed on the file: {what}"),
        "a conversion that ends with JavaScript or with problems of the file",
        "report it as a defect of WebCyclone, with the file",
    )
}

fn size(bytes: usize) -> String {
    if bytes >= 1 << 20 {
        format!("{} MiB", bytes >> 20)
    } else {
        format!("{bytes} bytes")
    }
}

/// The limits of the files themselves, before any of them is converted.
fn check_files(files: &BTreeMap<String, String>, limits: &Limits) -> Result<(), Vec<Problem>> {
    if files.len() > limits.files {
        return Err(vec![Problem::new(
            Code::TooBig,
            None,
            format!(
                "the plugin has {} files, more than {}",
                files.len(),
                limits.files
            ),
            format!("at most {} TypeScript files", limits.files),
            "remove the files the plugin does not use",
        )]);
    }
    let mut problems = Vec::new();
    let mut total = 0usize;
    for (path, text) in files {
        if let Err(why) = check_path(path) {
            problems.push(Problem::new(
                Code::Outside,
                None,
                format!("`{path}` is not a path inside the folder of the plugin: {why}"),
                "a path from the folder of the plugin with `/`, without `.` and `..`",
                "give the files of the plugin by their paths from its folder",
            ));
        }
        if text.len() > limits.file_bytes {
            problems.push(too_big_file(path, text.len(), limits));
        }
        total = total.saturating_add(text.len());
    }
    if total > limits.plugin_bytes {
        problems.push(Problem::new(
            Code::TooBig,
            None,
            format!(
                "the files of the plugin have {total} bytes, more than {}",
                size(limits.plugin_bytes)
            ),
            format!("at most {} of TypeScript", size(limits.plugin_bytes)),
            "remove the files the plugin does not use",
        ));
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

/// Whether a key of the map is a path from the folder of the plugin.
pub(crate) fn check_path(path: &str) -> Result<(), &'static str> {
    if path.is_empty() {
        return Err("it is empty");
    }
    if path.starts_with('/') {
        return Err("it is absolute");
    }
    if path.contains('\\') {
        return Err("it has `\\`; the separator is `/`");
    }
    if path.chars().any(char::is_control) {
        return Err("it has a control character");
    }
    if path
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err("it has an empty part, `.` or `..`");
    }
    Ok(())
}

pub(crate) struct Refusal {
    pub code: Code,
    pub message: String,
    pub expected: String,
    pub fix: String,
}

impl Refusal {
    fn new(code: Code, message: String, expected: &str, fix: &str) -> Self {
        Self {
            code,
            message,
            expected: expected.to_owned(),
            fix: fix.to_owned(),
        }
    }
}

/// The module an import of `importer` names, by the rules above.
pub(crate) fn resolve(
    files: &BTreeMap<String, String>,
    importer: &str,
    specifier: &str,
) -> Result<String, Refusal> {
    const EXPECTED: &str =
        "`webcyclone:plugin` or a file of the plugin by a path that starts with `./` or `../`";
    if specifier == SDK_MODULE {
        return Ok(SDK_MODULE.to_owned());
    }
    let relative = specifier == "."
        || specifier == ".."
        || specifier.starts_with("./")
        || specifier.starts_with("../");
    if !relative {
        if specifier.starts_with('/') {
            return Err(Refusal::new(
                Code::Outside,
                format!("`{specifier}` is an absolute path"),
                EXPECTED,
                "import the files of the plugin with a path that starts with `./` or `../`",
            ));
        }
        let (message, fix) = if specifier.starts_with("node:") {
            (
                format!(
                    "`{specifier}` is a module of Node.js; a plugin runs in its own engine, not in Node.js"
                ),
                "use the services of `webcyclone:plugin`",
            )
        } else if specifier.contains(':') {
            (
                format!("`{specifier}` is not a file of the plugin"),
                "copy the code into the folder of the plugin and import it with `./`",
            )
        } else {
            (
                format!(
                    "`{specifier}` is a package of npm; a plugin of API 0.4 has no dependencies from npm"
                ),
                "copy the code you need into the folder of the plugin and import it with `./`",
            )
        };
        return Err(Refusal::new(Code::NpmImport, message, EXPECTED, fix));
    }
    let directory = importer
        .rsplit_once('/')
        .map_or("", |(directory, _)| directory);
    let mut parts: Vec<&str> = directory
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    for part in specifier.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Err(Refusal::new(
                        Code::Outside,
                        format!("`{specifier}` leads outside of the folder of the plugin"),
                        EXPECTED,
                        "keep every file of the plugin inside its folder",
                    ));
                }
            }
            part => parts.push(part),
        }
    }
    let name = parts.join("/");
    let folder = specifier.ends_with('/')
        || specifier.ends_with("/.")
        || specifier.ends_with("/..")
        || specifier == "."
        || specifier == "..";
    let candidates: Vec<String> = if folder {
        vec![if name.is_empty() {
            "index.ts".to_owned()
        } else {
            format!("{name}/index.ts")
        }]
    } else if name.ends_with(".ts") {
        vec![name.clone()]
    } else if let Some(stem) = name.strip_suffix(".js") {
        vec![format!("{stem}.ts")]
    } else {
        vec![format!("{name}.ts"), format!("{name}/index.ts")]
    };
    if let Some(found) = candidates
        .iter()
        .find(|candidate| files.contains_key(*candidate))
    {
        return Ok(found.clone());
    }
    Err(Refusal::new(
        Code::MissingFile,
        format!(
            "`{specifier}` names no file of the plugin: tried {}",
            candidates.join(", ")
        ),
        "a TypeScript file of the plugin that exists",
        "correct the path; a folder is imported through its `index.ts`",
    ))
}

/// A module after the modules it imports, the entry last: a depth-first walk in the order of the imports.
/// In a cycle the module met first comes last of it.
fn order(entry: &str, edges: &BTreeMap<String, Vec<String>>) -> Vec<String> {
    let mut order = Vec::with_capacity(edges.len());
    let mut seen = BTreeSet::from([entry.to_owned()]);
    // No recursion: an import chain is as long as the plugin has files.
    let mut stack: Vec<(&str, usize)> = vec![(entry, 0)];
    while let Some((module, next)) = stack.pop() {
        let targets = edges.get(module).map_or(&[][..], Vec::as_slice);
        if let Some(target) = targets.get(next) {
            stack.push((module, next + 1));
            if seen.insert(target.clone()) {
                stack.push((target, 0));
            }
        } else {
            order.push(module.to_owned());
        }
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(paths: &[&str]) -> BTreeMap<String, String> {
        paths
            .iter()
            .map(|path| ((*path).to_owned(), String::new()))
            .collect()
    }

    fn resolved(
        files: &BTreeMap<String, String>,
        importer: &str,
        specifier: &str,
    ) -> Result<String, (Code, String)> {
        resolve(files, importer, specifier).map_err(|refusal| (refusal.code, refusal.message))
    }

    #[test]
    fn pl1_imports_name_files_of_the_plugin_by_the_rules() {
        let files = files(&[
            "src/main.ts",
            "src/util.ts",
            "src/model/index.ts",
            "src/model/item.ts",
            "index.ts",
        ]);
        let ok = |specifier: &str, expected: &str| {
            assert_eq!(
                resolved(&files, "src/main.ts", specifier),
                Ok(expected.to_owned()),
                "{specifier}"
            );
        };
        ok("./util", "src/util.ts");
        ok("./util.ts", "src/util.ts");
        ok("./util.js", "src/util.ts");
        ok("./model", "src/model/index.ts");
        ok("./model/", "src/model/index.ts");
        ok("./model/item", "src/model/item.ts");
        ok("./model/../util", "src/util.ts");
        ok("..", "index.ts");
        ok("../index", "index.ts");
        ok("webcyclone:plugin", "webcyclone:plugin");
        assert_eq!(
            resolved(&files, "src/model/item.ts", "./index.js"),
            Ok("src/model/index.ts".to_owned())
        );
    }

    #[test]
    fn pl1_imports_that_name_no_file_of_the_plugin_are_refused() {
        let files = files(&["src/main.ts", "src/Util.ts"]);
        let refused = |specifier: &str| {
            resolved(&files, "src/main.ts", specifier)
                .expect_err(specifier)
                .0
        };
        assert_eq!(refused("lodash"), Code::NpmImport);
        assert_eq!(refused("@scope/package"), Code::NpmImport);
        assert_eq!(refused("node:fs"), Code::NpmImport);
        assert_eq!(refused("https://example.com/x.js"), Code::NpmImport);
        assert_eq!(refused("/etc/passwd"), Code::Outside);
        assert_eq!(refused("../../secret"), Code::Outside);
        assert_eq!(refused("./missing"), Code::MissingFile);
        // The letter case of a path counts, as on Linux.
        assert_eq!(refused("./util"), Code::MissingFile);
        let (_, message) = resolved(&files, "src/main.ts", "./missing").expect_err("missing");
        assert_eq!(
            message,
            "`./missing` names no file of the plugin: tried src/missing.ts, src/missing/index.ts"
        );
    }

    #[test]
    fn pl1_the_order_puts_a_module_after_its_imports_and_the_entry_last() {
        let edges: BTreeMap<String, Vec<String>> = [
            ("main", vec!["a", "b"]),
            ("a", vec!["c"]),
            ("b", vec!["c", "main"]),
            ("c", vec![]),
        ]
        .into_iter()
        .map(|(module, targets)| {
            (
                module.to_owned(),
                targets.into_iter().map(str::to_owned).collect(),
            )
        })
        .collect();
        assert_eq!(order("main", &edges), ["c", "a", "b", "main"]);
    }

    #[test]
    fn pl1_a_key_of_the_map_is_a_path_inside_the_folder() {
        for good in ["src/main.ts", "main.ts", "a b/ё.ts"] {
            assert_eq!(check_path(good), Ok(()), "{good}");
        }
        for bad in [
            "",
            "/src/main.ts",
            "../main.ts",
            "src/../main.ts",
            "./main.ts",
            "src//main.ts",
            "src\\main.ts",
            "a\nb.ts",
        ] {
            assert!(check_path(bad).is_err(), "{bad:?}");
        }
    }
}

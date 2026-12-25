//! The runs that the code has by itself (R2, R4, docs/decisions/0201): the test or the script at the caret, the file. Nobody sets
//! them up.

use std::ops::Range;

use rust_i18n::t;
use webcyclone_core::{
    run_configurations::{Configuration, Kind, Tests},
    test_runs::frameworks::is_named_as_tests,
};

use crate::editor::{Tab, caret_of, packages::list::fields, test_runs};

/// A script of a `package.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Script {
    pub name: String,
    /// The name in the text, inside of its quotes.
    pub at: Range<usize>,
}

pub fn scripts(text: &str) -> Vec<Script> {
    let scripts = fields(text).into_iter().filter_map(|field| {
        let list = field.list?;
        (&text[list] == "scripts").then(|| Script {
            name: text[field.name.clone()].to_owned(),
            at: field.name,
        })
    });
    scripts.collect()
}

/// The name of a file of a path.
fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

pub fn is_a_manifest(path: &str) -> bool {
    last(path) == "package.json"
}

/// The run of a script; `path`: of the `package.json`, from the root of the project.
pub fn of_a_script(path: &str, script: &str) -> Configuration {
    let package = path.rsplit_once('/').map_or("", |(directory, _)| directory);
    let kind = Kind::Npm {
        package: package.to_owned(),
        script: script.to_owned(),
        arguments: String::new(),
        options: String::new(),
    };
    Configuration::new(script, kind)
}

/// The run of a file by its name: JavaScript, TypeScript, a script of the shell. `None`: such a file does not run.
pub fn of_a_file(path: &str) -> Option<Configuration> {
    let name = last(path);
    let (stem, extension) = name.rsplit_once('.')?;
    let kind = match extension {
        // Only types: there is nothing to run.
        "ts" | "mts" | "cts" if stem.ends_with(".d") => return None,
        "js" | "mjs" | "cjs" | "ts" | "mts" | "cts" => Kind::Node {
            file: path.to_owned(),
            options: String::new(),
            arguments: String::new(),
        },
        "sh" | "bash" | "zsh" => {
            let program = if extension == "sh" { "sh" } else { extension };
            let quoted = path.replace('\'', r"'\''");
            Kind::Command {
                line: format!("{program} '{quoted}'"),
            }
        }
        _ => return None,
    };
    Some(Configuration::new(name, kind))
}

/// The package and the name of the script that a run is; `None`: it is something else.
pub fn script_of(kind: &Kind) -> Option<(&str, &str)> {
    match kind {
        Kind::Npm {
            package, script, ..
        } => Some((package, script)),
        _ => None,
    }
}

/// The run of a row of the window Project: the tests of a directory or of a file that is named as tests, else the file.
/// `is_directory`: `None`, when nobody knows, goes by the name.
pub fn of_a_row(path: &str, is_directory: Option<bool>) -> Option<Configuration> {
    let name = last(path);
    let tests = |name: String| {
        let tests = Tests {
            path: path.to_owned(),
            ..Tests::default()
        };
        Some(Configuration::new(name, Kind::Tests(tests)))
    };
    if path.is_empty() {
        return tests(t!("editor.runs.all_tests").into_owned());
    }
    if is_directory.unwrap_or(!name.contains('.')) {
        return tests(t!("editor.runs.tests_in", name = name).into_owned());
    }
    match is_named_as_tests(path) {
        true => tests(name.to_owned()),
        false => of_a_file(path),
    }
}

/// The run of the text at a line, from zero: its test, its script, else the whole file. `is_whole`: the line does not matter.
pub fn at_a_line(tab: &Tab, line: usize, is_whole: bool) -> Option<Configuration> {
    let path = tab.name.as_str();
    // Beyond every test: all of them.
    let of_the_tests = if is_whole { usize::MAX } else { line };
    if let Some((name, tests)) = test_runs::tests_at(tab, of_the_tests) {
        return Some(Configuration::new(name, Kind::Tests(tests)));
    }
    if is_a_manifest(path) {
        let text = &tab.snapshot;
        let line_of = |at: usize| text[..at].matches('\n').count();
        let mut scripts = scripts(text).into_iter();
        let script = scripts.find(|script| !is_whole && line_of(script.at.start) == line)?;
        return Some(of_a_script(path, &script.name));
    }
    of_a_file(path)
}

pub fn at_the_caret(tab: &Tab) -> Option<Configuration> {
    at_a_line(tab, caret_of(tab).line as usize, false)
}

/// The run of the whole file in front (RN-04).
pub fn of_the_whole_file(tab: &Tab) -> Option<Configuration> {
    at_a_line(tab, 0, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RN-05, RN-91: what runs by its name, and how.
    #[test]
    fn r2_rn05_the_run_of_a_file() {
        let kind = |path: &str| of_a_file(path).map(|run| (run.name, run.kind));
        let node = |path: &str| Kind::Node {
            file: path.into(),
            options: String::new(),
            arguments: String::new(),
        };
        assert_eq!(
            kind("src/main.ts"),
            Some(("main.ts".into(), node("src/main.ts")))
        );
        assert_eq!(kind("a.cjs"), Some(("a.cjs".into(), node("a.cjs"))));
        let line = "sh 'it'\\''s/run.sh'".to_owned();
        assert_eq!(
            kind("it's/run.sh"),
            Some(("run.sh".into(), Kind::Command { line }))
        );
        for path in ["src/a.d.ts", "App.tsx", "README.md", "Makefile"] {
            assert_eq!(kind(path), None, "{path}");
        }
    }

    /// RN-05: a row of the window Project: tests by the name of the file, a directory, the root; the others run by themselves.
    #[test]
    fn r2_rn05_the_run_of_a_row() {
        let tests = |path: &str, is_directory| {
            of_a_row(path, is_directory).map(|run| match run.kind {
                Kind::Tests(tests) => (run.name, Some(tests.path)),
                _ => (run.name, None),
            })
        };
        let of = |name: &str, path: Option<&str>| Some((name.into(), path.map(str::to_owned)));
        assert_eq!(tests("", Some(true)), of("All Tests", Some("")));
        assert_eq!(
            tests("src/a.b", Some(true)),
            of("Tests in a.b", Some("src/a.b"))
        );
        assert_eq!(tests("src", None), of("Tests in src", Some("src")));
        assert_eq!(
            tests("src/a.spec.ts", Some(false)),
            of("a.spec.ts", Some("src/a.spec.ts"))
        );
        assert_eq!(tests("src/a.ts", None), of("a.ts", None));
        assert_eq!(tests("notes.txt", Some(false)), None);
        assert_eq!(tests("Makefile", Some(false)), None);
    }

    /// RN-25: the scripts of a `package.json` with their places; other objects have none.
    #[test]
    fn r4_rn25_the_scripts_of_a_file() {
        let text = r#"{ "name": "a", "scripts": { "dev": "x", "start:prod": "y" }, "jest": { "dev": "z" } }"#;
        let found = scripts(text);
        let names: Vec<&str> = found.iter().map(|script| script.name.as_str()).collect();
        assert_eq!(names, ["dev", "start:prod"]);
        assert_eq!(&text[found[1].at.clone()], "start:prod");
        let run = of_a_script("apps/api/package.json", "dev");
        assert_eq!(run.name, "dev");
        assert!(matches!(run.kind, Kind::Npm { package, .. } if package == "apps/api"));
        let of_the_root = of_a_script("package.json", "dev");
        assert!(matches!(of_the_root.kind, Kind::Npm { package, .. } if package.is_empty()));
    }
}

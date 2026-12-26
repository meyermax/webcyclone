//! What runs the tests of a project (R13, R24, docs/decisions/0204): Jest, Vitest, Mocha, `node --test`, Playwright. Which of
//! them a package has, which one a file is for, and the command that runs all the tests, a directory, a file, a suite or a
//! test.
//!
//! A test is named to its framework by a regular expression over the names of its suites and its own, which the frameworks
//! join with spaces, Vitest from its version 5 on with ` > `. Playwright is given the line instead: it adds the name of the
//! file and of the browser.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::source::Part;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Framework {
    Vitest,
    Jest,
    Mocha,
    Playwright,
    Node,
}

impl Framework {
    /// In the order they are looked for: the tests of a file belong to the first one that is there.
    pub const ALL: [Self; 5] = [
        Self::Vitest,
        Self::Jest,
        Self::Mocha,
        Self::Playwright,
        Self::Node,
    ];

    /// Its name for the person: a name of a program is the same in every language.
    pub fn title(self) -> &'static str {
        match self {
            Self::Vitest => "Vitest",
            Self::Jest => "Jest",
            Self::Mocha => "Mocha",
            Self::Playwright => "Playwright",
            Self::Node => "Node.js",
        }
    }

    /// The word of the settings and of the environment.
    pub fn word(self) -> &'static str {
        match self {
            Self::Vitest => "vitest",
            Self::Jest => "jest",
            Self::Mocha => "mocha",
            Self::Playwright => "playwright",
            Self::Node => "node",
        }
    }

    pub fn by_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|it| it.word() == word)
    }

    /// The program in `node_modules/.bin`; `None`: Node.js itself.
    pub fn program(self) -> Option<&'static str> {
        (self != Self::Node).then(|| self.word())
    }

    /// The packages that bring it.
    fn packages(self) -> &'static [&'static str] {
        match self {
            Self::Vitest => &["vitest"],
            Self::Jest => &["jest", "@jest/core", "ts-jest", "react-scripts"],
            Self::Mocha => &["mocha"],
            Self::Playwright => &["@playwright/test"],
            Self::Node => &[],
        }
    }

    /// The modules that a file of its tests takes its functions from.
    fn modules(self) -> &'static [&'static str] {
        match self {
            Self::Vitest => &["vitest"],
            Self::Jest => &["@jest/globals"],
            Self::Mocha => &["mocha"],
            Self::Playwright => &["@playwright/test"],
            Self::Node => &["node:test"],
        }
    }

    /// How the name of its file of settings begins.
    fn settings(self) -> &'static [&'static str] {
        match self {
            Self::Vitest => &["vitest.config.", "vitest.workspace."],
            Self::Jest => &["jest.config.", "jest-e2e."],
            Self::Mocha => &[".mocharc."],
            Self::Playwright => &["playwright.config."],
            Self::Node => &[],
        }
    }

    /// Whether it can repeat only the tests whose snapshots are old, and update them.
    pub fn has_snapshots(self) -> bool {
        matches!(self, Self::Vitest | Self::Jest | Self::Playwright)
    }

    /// Whether it finds the tests that import a file ([`Scope::About`]).
    pub fn knows_what_is_about(self) -> bool {
        matches!(self, Self::Vitest | Self::Jest)
    }
}

/// The frameworks of a package by its `package.json` and by the names of the files beside it.
pub fn frameworks_of(manifest: &Value, files: &[String]) -> Vec<Framework> {
    let has = |package: &str| {
        let kinds = ["dependencies", "devDependencies", "optionalDependencies"];
        let mut lists = kinds.iter().filter_map(|kind| manifest.get(kind));
        lists.any(|list| list.get(package).is_some())
    };
    let scripts = manifest.get("scripts").and_then(Value::as_object);
    let runs_node = scripts.is_some_and(|scripts| {
        let mut commands = scripts.values().filter_map(Value::as_str);
        commands.any(|command| command.contains("node") && command.contains("--test"))
    });
    let is_there = |framework: &Framework| {
        let beside = |start: &&str| files.iter().any(|file| file.starts_with(*start));
        framework.packages().iter().any(|package| has(package))
            || framework.settings().iter().any(beside)
            || match framework {
                Framework::Jest => manifest.get("jest").is_some(),
                Framework::Mocha => manifest.get("mocha").is_some(),
                Framework::Node => runs_node,
                Framework::Vitest | Framework::Playwright => false,
            }
    };
    Framework::ALL.into_iter().filter(is_there).collect()
}

/// The framework whose functions a file asks for by name.
pub fn named_in(text: &str) -> Option<Framework> {
    let is_named = |module: &&str| {
        let mut quoted = ['"', '\'']
            .iter()
            .map(|quote| format!("{quote}{module}{quote}"));
        quoted.any(|name| {
            let mut lines = text.lines();
            lines.any(|line| {
                line.contains(&name) && (line.contains("from") || line.contains("require"))
            })
        })
    };
    let mut all = Framework::ALL.into_iter();
    all.find(|framework| framework.modules().iter().any(is_named))
}

/// Whether the name of a file, or a directory it is in, says that it has tests.
pub fn is_named_as_tests(path: &str) -> bool {
    let (directory, name) = path.rsplit_once(['/', '\\']).unwrap_or(("", path));
    let Some((stem, "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "mts" | "cts")) =
        name.rsplit_once('.')
    else {
        return false;
    };
    let last = stem.rsplit(['.', '-', '_']).next().unwrap_or(stem);
    let is_named = matches!(last, "test" | "tests" | "spec" | "e2e") && last != stem;
    let mut directories = directory.split(['/', '\\']);
    is_named || directories.any(|name| matches!(name, "__tests__" | "test" | "tests"))
}

/// The framework of the tests of a file: the one it names, else the first one of its package. The files of Playwright name
/// it always, as it has no functions of its own in the air.
pub fn framework_of(path: &str, text: &str, of_the_package: &[Framework]) -> Option<Framework> {
    if let Some(named) = named_in(text) {
        return Some(named);
    }
    let mut others = of_the_package.iter().copied();
    let first = others.find(|it| !matches!(it, Framework::Playwright | Framework::Node))?;
    is_named_as_tests(path).then_some(first)
}

/// What is run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Everything the package has.
    All,
    Directory(PathBuf),
    File(PathBuf),
    /// A suite or a test of a file: the names from the outermost suite on, and its line from one.
    Named {
        file: PathBuf,
        names: Vec<Vec<Part>>,
        is_suite: bool,
        line: Option<u32>,
    },
    /// Some tests of some files, such as the ones that failed.
    Several(Vec<Chosen>),
    /// The tests that these files have to do with, by who imports them (G40). Only Jest and Vitest know it
    /// ([`Framework::knows_what_is_about`]): the others take the files as the tests.
    About(Vec<PathBuf>),
}

/// A test of [`Scope::Several`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chosen {
    pub file: PathBuf,
    pub names: Vec<String>,
    pub line: Option<u32>,
}

/// What a run has besides its scope.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Extra {
    /// The options of the person for the framework.
    pub options: Vec<String>,
    /// The file of settings, when it is not the one the framework finds itself.
    pub settings: Option<PathBuf>,
    /// The snapshots are written anew.
    pub updates_snapshots: bool,
    /// Where the coverage goes, when it is measured.
    pub coverage: Option<PathBuf>,
    /// The debugger is there: a test may stand for as long as the person looks, and the files run one after another.
    pub is_debugged: bool,
    /// The package has `tsx`, which Node.js and Mocha run TypeScript with.
    pub has_tsx: bool,
}

/// The longest time that Jest takes for a limit: it has no word for none.
const LONGEST: i32 = i32::MAX;

/// The programs that measure what the tests of Mocha went through, which measures nothing itself: the first one that is
/// installed does.
pub const MEASURERS: [&str; 2] = ["nyc", "c8"];

/// The arguments of one of [`MEASURERS`] around a program and its own ones. The folder gets the report and what the program
/// writes on the way, which would go into the project otherwise.
pub fn measured(
    measurer: &str,
    folder: &Path,
    program: &str,
    arguments: Vec<String>,
) -> Vec<String> {
    let folder = shown(folder);
    let (report, on_the_way) = match measurer {
        "nyc" => ("--report-dir", "--temp-dir"),
        _ => ("--reports-dir", "--temp-directory"),
    };
    let own = [
        "--reporter=json".to_owned(),
        format!("{report}={folder}"),
        format!("{on_the_way}={folder}/raw"),
        program.to_owned(),
    ];
    own.into_iter().chain(arguments).collect()
}

/// The arguments of the program of a framework ([`Framework::program`], or `node`), run in the directory of the package.
/// `reporter` is the file that tells this program how the tests go.
pub fn arguments(
    framework: Framework,
    scope: &Scope,
    extra: &Extra,
    reporter: &Path,
) -> Vec<String> {
    let mut arguments = Vec::new();
    let mut add = |argument: String| arguments.push(argument);
    let reporter = shown(reporter);
    let settings = extra.settings.as_deref().map(shown);
    let coverage = extra.coverage.as_deref().map(shown);
    let names = pattern(framework, scope);
    let files = files(scope);
    match framework {
        Framework::Jest => {
            add("--reporters=default".into());
            add(format!("--reporters={reporter}"));
            add("--testLocationInResults".into());
            if let Some(settings) = settings {
                add(format!("--config={settings}"));
            }
            if extra.updates_snapshots {
                add("--updateSnapshot".into());
            }
            if let Some(coverage) = coverage {
                add("--coverage".into());
                add("--coverageReporters=json".into());
                add(format!("--coverageDirectory={coverage}"));
            }
            if extra.is_debugged {
                add("--runInBand".into());
                add(format!("--testTimeout={LONGEST}"));
            }
            if let Some(names) = names {
                add(format!("--testNamePattern={names}"));
            }
            extra.options.iter().cloned().for_each(&mut add);
            match scope {
                Scope::All => {}
                // The words that are left are regular expressions over the paths.
                Scope::Directory(directory) => add(format!("{}/", escaped(&shown(directory)))),
                Scope::About(_) => {
                    add("--passWithNoTests".into());
                    add("--findRelatedTests".into());
                    files.into_iter().for_each(&mut add);
                }
                _ => {
                    add("--runTestsByPath".into());
                    files.into_iter().for_each(&mut add);
                }
            }
        }
        Framework::Vitest => {
            if let Scope::About(_) = scope {
                add("related".into());
                add("--run".into());
                add("--passWithNoTests".into());
            } else {
                add("run".into());
            }
            add("--reporter=default".into());
            add(format!("--reporter={reporter}"));
            add("--includeTaskLocation".into());
            if let Some(settings) = settings {
                add(format!("--config={settings}"));
            }
            if extra.updates_snapshots {
                add("--update".into());
            }
            if let Some(coverage) = coverage {
                add("--coverage.enabled".into());
                add("--coverage.reporter=json".into());
                add(format!("--coverage.reportsDirectory={coverage}"));
            }
            if extra.is_debugged {
                add("--no-file-parallelism".into());
                add("--testTimeout=0".into());
                add("--hookTimeout=0".into());
            }
            if let Some(names) = names {
                add(format!("--testNamePattern={names}"));
            }
            extra.options.iter().cloned().for_each(&mut add);
            // Parts of the paths.
            if let Scope::Directory(directory) = scope {
                add(format!("{}/", shown(directory)));
            }
            files.into_iter().for_each(&mut add);
        }
        Framework::Mocha => {
            add("--reporter".into());
            add(reporter);
            if let Some(settings) = settings {
                add(format!("--config={settings}"));
            }
            if extra.is_debugged {
                add("--timeout".into());
                add("0".into());
            }
            if let Some(names) = names {
                add(format!("--grep={names}"));
            }
            extra.options.iter().cloned().for_each(&mut add);
            if let Scope::Directory(directory) = scope {
                add("--recursive".into());
                add(shown(directory));
            }
            files.into_iter().for_each(&mut add);
        }
        Framework::Playwright => {
            add("test".into());
            // The report is for a person who looks at it afterwards; the debugger has the page before them.
            add(match extra.is_debugged {
                true => format!("--reporter=list,{reporter}"),
                false => format!("--reporter=list,{reporter},html"),
            });
            if let Some(settings) = settings {
                add(format!("--config={settings}"));
            }
            if extra.updates_snapshots {
                add("--update-snapshots".into());
            }
            if extra.is_debugged {
                add("--workers=1".into());
                add("--timeout=0".into());
            }
            extra.options.iter().cloned().for_each(&mut add);
            let escaped = |path: &Path| escaped(&shown(path));
            match scope {
                Scope::All => {}
                Scope::Directory(directory) => add(format!("{}/", escaped(directory))),
                Scope::File(file) => add(format!("{}$", escaped(file))),
                Scope::Named { file, line, .. } => add(match line {
                    Some(line) => format!("{}:{line}", escaped(file)),
                    None => format!("{}$", escaped(file)),
                }),
                Scope::Several(chosen) => {
                    for one in chosen {
                        add(match one.line {
                            Some(line) => format!("{}:{line}", escaped(&one.file)),
                            None => format!("{}$", escaped(&one.file)),
                        });
                    }
                }
                Scope::About(files) => {
                    for file in files {
                        add(format!("{}$", escaped(file)));
                    }
                }
            }
        }
        Framework::Node => {
            if extra.has_tsx {
                add("--import=tsx".into());
            }
            add("--test".into());
            for (reporter, to) in [("spec", "stdout"), (&*reporter, "stderr")] {
                add(format!("--test-reporter={reporter}"));
                add(format!("--test-reporter-destination={to}"));
            }
            if let Some(coverage) = coverage {
                add("--experimental-test-coverage".into());
                add("--test-reporter=lcov".into());
                add(format!("--test-reporter-destination={coverage}/lcov.info"));
            }
            if let Some(names) = names {
                add(format!("--test-name-pattern={names}"));
            }
            extra.options.iter().cloned().for_each(&mut add);
            if let Scope::Directory(directory) = scope {
                add(format!(
                    "{}/**/*.{{test,spec}}.{{js,mjs,cjs,ts,mts,cts}}",
                    shown(directory)
                ));
            }
            files.into_iter().for_each(&mut add);
        }
    }
    arguments
}

fn shown(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// The files a scope names, once each.
fn files(scope: &Scope) -> Vec<String> {
    match scope {
        Scope::All | Scope::Directory(_) => Vec::new(),
        Scope::File(file) | Scope::Named { file, .. } => vec![shown(file)],
        Scope::Several(chosen) => {
            let mut files: Vec<String> = chosen.iter().map(|one| shown(&one.file)).collect();
            files.sort();
            files.dedup();
            files
        }
        Scope::About(files) => files.iter().map(|file| shown(file)).collect(),
    }
}

/// The regular expression over the full names of the tests of a scope; `None`: all of them.
fn pattern(framework: Framework, scope: &Scope) -> Option<String> {
    let between = match framework {
        // Vitest has ` > ` between the names from its version 5 on, and a space before it.
        Framework::Vitest => "(?: > | )",
        _ => " ",
    };
    let of_parts = |names: &[Vec<Part>]| {
        let names = names.iter().map(|name| {
            let parts = name.iter().map(|part| match part {
                Part::Text(text) => escaped(text),
                Part::Any => ".*".into(),
            });
            parts.collect::<String>()
        });
        names.collect::<Vec<_>>().join(between)
    };
    match scope {
        Scope::Named {
            names, is_suite, ..
        } => Some(match is_suite {
            // The tests of a suite go on after its name.
            true => format!("^{}{between}", of_parts(names)),
            false => format!("^{}$", of_parts(names)),
        }),
        // A file that is wanted whole has no name of a test.
        Scope::Several(chosen) if chosen.iter().any(|one| one.names.is_empty()) => None,
        Scope::Several(chosen) if !chosen.is_empty() => {
            let mut names: Vec<String> = chosen
                .iter()
                .map(|one| {
                    let names = one.names.iter().map(|name| escaped(name));
                    names.collect::<Vec<_>>().join(between)
                })
                .collect();
            names.sort();
            names.dedup();
            Some(format!("^({})$", names.join("|")))
        }
        _ => None,
    }
}

/// A text as a regular expression that finds it.
pub fn escaped(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for letter in text.chars() {
        if r"\^$.|?*+()[]{}".contains(letter) {
            escaped.push('\\');
        }
        escaped.push(letter);
    }
    escaped
}

/// The words of a line of options as a shell has them: quotes keep what is in them together, a backslash keeps a letter.
pub fn words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut letters = line.chars();
    while let Some(letter) = letters.next() {
        match (quote, letter) {
            (Some(own), letter) if own == letter => quote = None,
            (None, '"' | '\'') => {
                quote = Some(letter);
                word.get_or_insert_default();
            }
            (None | Some('"'), '\\') => {
                let next = letters.next().unwrap_or('\\');
                word.get_or_insert_default().push(next);
            }
            (None, letter) if letter.is_whitespace() => words.extend(word.take()),
            (_, letter) => word.get_or_insert_default().push(letter),
        }
    }
    words.extend(word);
    words
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// RN-68, RN-69, RN-70, RN-71: a framework is there by its package, by its file of settings, by its part of
    /// `package.json`, or by a script; a file is for the one whose functions it takes, else for the first one of its
    /// package when its name says that it has tests.
    #[test]
    fn r13_rn68_the_framework_of_a_file() {
        let of = |manifest: Value, files: &[&str]| {
            let files: Vec<String> = files.iter().map(|file| (*file).to_owned()).collect();
            frameworks_of(&manifest, &files)
        };
        assert_eq!(of(json!({}), &["index.js"]), []);
        let nest = json!({ "devDependencies": { "jest": "^29", "ts-jest": "^29" }, "jest": {} });
        assert_eq!(of(nest, &[]), [Framework::Jest]);
        assert_eq!(
            of(
                json!({ "devDependencies": { "@playwright/test": "1" } }),
                &["vitest.config.ts", ".mocharc.json"]
            ),
            [Framework::Vitest, Framework::Mocha, Framework::Playwright]
        );
        let node = json!({ "scripts": { "test": "node --import tsx --test" } });
        assert_eq!(of(node, &[]), [Framework::Node]);

        let both = [Framework::Jest, Framework::Playwright];
        let by = |path: &str, text: &str| framework_of(path, text, &both);
        assert_eq!(by("src/a.spec.ts", "it('a')"), Some(Framework::Jest));
        assert_eq!(by("src/a.ts", "it('a')"), None);
        assert_eq!(
            by("src/a.ts", "import { test } from '@playwright/test';"),
            Some(Framework::Playwright)
        );
        assert_eq!(
            by("a.js", "const { test } = require(\"node:test\");"),
            Some(Framework::Node)
        );
        assert_eq!(
            framework_of("a.test.ts", "", &[Framework::Playwright]),
            None
        );
        for name in [
            "a.test.ts",
            "test/app.e2e-spec.ts",
            "a_test.mjs",
            "src/__tests__/a.tsx",
        ] {
            assert!(is_named_as_tests(name), "{name}");
        }
        for name in [
            "test.ts",
            "latest.ts",
            "a.test.txt",
            "contest/a.ts",
            "a.spec",
        ] {
            assert!(!is_named_as_tests(name), "{name}");
        }
    }

    fn run(framework: Framework, scope: &Scope) -> String {
        let extra = Extra::default();
        arguments(framework, scope, &extra, Path::new("/r.cjs")).join(" ")
    }

    /// RN-68: a file goes by its path, a test by the names of its suites and its own; what only the run knows of a name
    /// is anything.
    #[test]
    fn r13_rn68_the_command_of_a_test() {
        let test = Scope::Named {
            file: "/p/a.test.ts".into(),
            names: vec![
                vec![Part::Text("Shop (new)".into())],
                vec![Part::Text("adds ".into()), Part::Any],
            ],
            is_suite: false,
            line: Some(7),
        };
        assert_eq!(
            run(Framework::Jest, &test),
            "--reporters=default --reporters=/r.cjs --testLocationInResults \
             --testNamePattern=^Shop \\(new\\) adds .*$ --runTestsByPath /p/a.test.ts"
        );
        assert_eq!(
            run(Framework::Vitest, &test),
            "run --reporter=default --reporter=/r.cjs --includeTaskLocation \
             --testNamePattern=^Shop \\(new\\)(?: > | )adds .*$ /p/a.test.ts"
        );
        assert_eq!(
            run(Framework::Mocha, &test),
            "--reporter /r.cjs --grep=^Shop \\(new\\) adds .*$ /p/a.test.ts"
        );
        assert_eq!(
            run(Framework::Playwright, &test),
            "test --reporter=list,/r.cjs,html /p/a\\.test\\.ts:7"
        );
        assert_eq!(
            run(Framework::Node, &test),
            "--test --test-reporter=spec --test-reporter-destination=stdout --test-reporter=/r.cjs \
             --test-reporter-destination=stderr --test-name-pattern=^Shop \\(new\\) adds .*$ /p/a.test.ts"
        );
        let suite = Scope::Named {
            file: "/p/a.test.ts".into(),
            names: vec![vec![Part::Text("Shop".into())]],
            is_suite: true,
            line: None,
        };
        assert!(run(Framework::Jest, &suite).contains("--testNamePattern=^Shop  --runTestsByPath"));
        let all = run(Framework::Jest, &Scope::All);
        assert!(all.ends_with("--testLocationInResults"), "{all}");
        let directory = run(Framework::Jest, &Scope::Directory("/p/a.b".into()));
        assert!(directory.ends_with(" /p/a\\.b/"), "{directory}");
        let directory = run(Framework::Mocha, &Scope::Directory("/p/test".into()));
        assert!(directory.ends_with(" --recursive /p/test"), "{directory}");
    }

    /// RN-74, RN-78, RN-82: the failed tests of several files, the snapshots, the coverage, and the options of the person.
    #[test]
    fn r14_rn74_the_command_of_some_tests() {
        let chosen = |file: &str, names: &[&str]| Chosen {
            file: file.into(),
            names: names.iter().map(|name| (*name).to_owned()).collect(),
            line: Some(3),
        };
        let failed = Scope::Several(vec![
            chosen("/p/b.ts", &["B", "two"]),
            chosen("/p/a.ts", &["one?"]),
            chosen("/p/b.ts", &["B", "one"]),
        ]);
        let jest = run(Framework::Jest, &failed);
        let expected = "--testNamePattern=^(B one|B two|one\\?)$ --runTestsByPath /p/a.ts /p/b.ts";
        assert!(jest.ends_with(expected), "{jest}");
        let with_a_file = Scope::Several(vec![chosen("/p/b.ts", &["B"]), chosen("/p/a.ts", &[])]);
        let jest = run(Framework::Jest, &with_a_file);
        assert!(
            jest.ends_with("Results --runTestsByPath /p/a.ts /p/b.ts"),
            "{jest}"
        );
        // G40: the tests that some files have to do with.
        let about = Scope::About(vec!["/p/b.ts".into(), "/p/a.ts".into()]);
        let jest = run(Framework::Jest, &about);
        assert!(
            jest.ends_with("Results --passWithNoTests --findRelatedTests /p/b.ts /p/a.ts"),
            "{jest}"
        );
        let vitest = run(Framework::Vitest, &about);
        assert!(
            vitest.starts_with("related --run --passWithNoTests --reporter="),
            "{vitest}"
        );
        assert!(vitest.ends_with(" /p/b.ts /p/a.ts"), "{vitest}");
        assert!(run(Framework::Mocha, &about).ends_with(" /p/b.ts /p/a.ts"));
        let playwright = run(Framework::Playwright, &failed);
        assert!(playwright.ends_with(" /p/b\\.ts:3 /p/a\\.ts:3 /p/b\\.ts:3"));

        let extra = Extra {
            options: words(r#"--bail  --env="a b" c\ d '' "#),
            settings: Some("/p/test/jest-e2e.json".into()),
            updates_snapshots: true,
            coverage: Some("/c".into()),
            is_debugged: false,
            has_tsx: true,
        };
        let of = |framework| arguments(framework, &Scope::All, &extra, Path::new("/r"));
        assert_eq!(
            of(Framework::Jest)[2..],
            [
                "--testLocationInResults",
                "--config=/p/test/jest-e2e.json",
                "--updateSnapshot",
                "--coverage",
                "--coverageReporters=json",
                "--coverageDirectory=/c",
                "--bail",
                "--env=a b",
                "c d",
                "",
            ]
        );
        let vitest = of(Framework::Vitest);
        for argument in ["--update", "--coverage.enabled", "--coverage.reporter=json"] {
            assert!(vitest.iter().any(|it| it == argument), "{argument}");
        }
        let node = of(Framework::Node);
        assert_eq!(node[0], "--import=tsx");
        assert!(node.contains(&"--test-reporter-destination=/c/lcov.info".to_owned()));
        assert!(of(Framework::Playwright).contains(&"--update-snapshots".to_owned()));
        assert!(words("  ").is_empty());
    }

    /// RN-71, RN-74: under the debugger no test has a limit of time, and the files run one after another.
    #[test]
    fn r14_rn74_a_debugged_test_has_no_limit() {
        let extra = Extra {
            is_debugged: true,
            ..Extra::default()
        };
        let file = Scope::File("/p/a.ts".into());
        for (framework, expected) in [
            (
                Framework::Jest,
                "--runInBand --testTimeout=2147483647 --runTestsByPath /p/a.ts",
            ),
            (
                Framework::Vitest,
                "--no-file-parallelism --testTimeout=0 --hookTimeout=0 /p/a.ts",
            ),
            (Framework::Mocha, "/r --timeout 0 /p/a.ts"),
            (Framework::Playwright, "--workers=1 --timeout=0 /p/a\\.ts$"),
            // Its tests have no limit of their own.
            (
                Framework::Node,
                "--test-reporter-destination=stderr /p/a.ts",
            ),
        ] {
            let asked = arguments(framework, &file, &extra, Path::new("/r")).join(" ");
            assert!(asked.ends_with(expected), "{asked}");
        }
    }

    /// RN-82: what the tests of Mocha go through measures another program, which writes nothing into the project.
    #[test]
    fn r25_rn82_the_coverage_of_mocha() {
        let around = |measurer: &str| {
            let own = vec!["--reporter".to_owned(), "/r".to_owned()];
            measured(measurer, Path::new("/c"), "/p/mocha", own).join(" ")
        };
        assert_eq!(
            around("nyc"),
            "--reporter=json --report-dir=/c --temp-dir=/c/raw /p/mocha --reporter /r"
        );
        assert_eq!(
            around("c8"),
            "--reporter=json --reports-dir=/c --temp-directory=/c/raw /p/mocha --reporter /r"
        );
    }
}

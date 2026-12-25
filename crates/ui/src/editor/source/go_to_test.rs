//! Go to Test and back (N2, docs/decisions/0183): `cart.service.ts` and its `cart.service.spec.ts`, by the names of the
//! files. The ones beside each other come first, `__tests__` too; only without them the sources of the search are asked for
//! the files of the project with such a name, the nearest first. One opens, more are a list, and a file without a test may
//! get an empty one beside it, which a person chooses.

use std::{cmp::Reverse, sync::Arc, time::Duration};

use rust_i18n::t;
use webcyclone_core::{
    ProjectPaths, SearchResults, SearchUpdate,
    api::{
        commands::Argument,
        search::{SearchKind, SearchOptions, SearchTarget},
    },
};

use crate::{
    editor::{
        Editor,
        files::CREATE_FILE,
        language::tools::{self, Found, Services},
        plugin::{OPEN_FILE, PATH},
    },
    project::Project,
};

pub const GO_TO_TEST: &str = "editor.go-to-test";

/// The files that have tests by these names.
const EXTENSIONS: [&str; 8] = ["ts", "tsx", "js", "jsx", "mts", "cts", "mjs", "cjs"];
/// What the name of a test ends with, before its extension. The first one is of a project that has no tests.
const ENDINGS: [&str; 5] = [".spec", ".test", ".e2e-spec", "-spec", "-test"];
/// The directory whose files are tests whatever their names are.
const TESTS: &str = "__tests__";
/// How long the sources of the search are waited for, and how many files each of them gives.
const LIMIT: Duration = Duration::from_secs(3);
const MOST: u32 = 200;

/// What the path of a file says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Named<'a> {
    /// Empty for the root of the project, without a slash at its end otherwise.
    directory: &'a str,
    /// What a file and its test have in common: `cart.service`.
    subject: &'a str,
    /// `.spec`, or nothing.
    ending: &'a str,
    extension: &'a str,
}

impl<'a> Named<'a> {
    /// `None`: a file of such a kind has no tests.
    fn of(path: &'a str) -> Option<Self> {
        let (directory, name) = path.rsplit_once('/').unwrap_or(("", path));
        let (stem, extension) = name.rsplit_once('.')?;
        // The declarations of a library have none.
        if !EXTENSIONS.contains(&extension) || stem.ends_with(".d") {
            return None;
        }
        let ending = ENDINGS.iter().find(|ending| stem.ends_with(**ending));
        let subject = ending.map_or(stem, |ending| &stem[..stem.len() - ending.len()]);
        (!subject.is_empty()).then_some(Self {
            directory,
            subject,
            ending: &stem[subject.len()..],
            extension,
        })
    }

    /// The last directory of its path.
    fn parent(&self) -> &'a str {
        self.directory.rsplit('/').next().unwrap_or_default()
    }

    fn is_test(&self) -> bool {
        !self.ending.is_empty() || self.parent() == TESTS
    }

    fn is_of(&self, other: &Self) -> bool {
        self.subject == other.subject && self.is_test() != other.is_test()
    }

    /// The directories of its path without the one of the tests.
    fn directories(&self) -> Vec<&'a str> {
        let mut names: Vec<&str> = self.directory.split('/').collect();
        names.retain(|name| !name.is_empty() && *name != TESTS);
        names
    }
}

/// Whether a file is a test, by its name and its directory.
pub(in crate::editor) fn is_test(path: &str) -> bool {
    Named::of(path).is_some_and(|named| named.is_test())
}

/// The tests of a file, or the files of a test, among the files of the project: the ones whose directories are alike at the
/// end and then at the beginning come first. Every directory has its own `index.ts`: one of another directory is not of it.
fn of_the_project(of: &str, files: &[String]) -> Vec<String> {
    let Some(of) = Named::of(of) else {
        return Vec::new();
    };
    let own = of.directories();
    let alike = |file: &str| {
        let named = Named::of(file).filter(|named| named.is_of(&of))?;
        let others = named.directories();
        let ends = own.iter().rev().zip(others.iter().rev());
        let ends = ends.take_while(|(a, b)| a == b).count();
        let starts = own.iter().zip(&others).take_while(|(a, b)| a == b);
        (of.subject != "index" || ends > 0).then_some((ends, starts.count()))
    };
    let mut found: Vec<((usize, usize), &String)> = files
        .iter()
        .filter_map(|file| Some((alike(file)?, file)))
        .collect();
    found.sort_by_key(|(alike, file)| (Reverse(*alike), *file));
    found.dedup_by_key(|(_, file)| *file);
    found.into_iter().map(|(_, file)| file.clone()).collect()
}

/// Where a new test of a file goes: to the directory of the tests if there is one, named as the tests around it are, or as
/// most of the ones of the project.
fn new_test(
    of: &Named,
    has_directory: bool,
    beside: &[String],
    of_the_project: &[String],
) -> String {
    let most_of = |files: &[String]| {
        let count = |ending: &str| {
            let names = files.iter().filter_map(|file| Named::of(file));
            names.filter(|named| named.ending == ending).count()
        };
        let (spec, test) = (count(ENDINGS[0]), count(ENDINGS[1]));
        (spec != test).then_some(if spec > test { ENDINGS[0] } else { ENDINGS[1] })
    };
    let ending = most_of(beside)
        .or_else(|| most_of(of_the_project))
        .unwrap_or(ENDINGS[0]);
    let mut directory = of.directory.to_owned();
    if has_directory {
        directory = joined(&directory, TESTS);
    }
    joined(
        &directory,
        &format!("{}{ending}.{}", of.subject, of.extension),
    )
}

fn joined(directory: &str, name: &str) -> String {
    match directory {
        "" => name.to_owned(),
        directory => format!("{directory}/{name}"),
    }
}

/// What Go to Test found.
pub(in crate::editor) struct Tests {
    title: String,
    files: Vec<String>,
    /// The test that a person may make.
    create: Option<String>,
}

impl Tests {
    /// Files to choose from, none to make: of Go to Related Symbol (N54).
    pub(in crate::editor) fn of(title: String, files: Vec<String>) -> Self {
        Self {
            title,
            files,
            create: None,
        }
    }
}

/// A row of the list.
pub(in crate::editor) enum Row {
    Open(String),
    Create(String),
}

/// What is asked about the names of the files.
#[derive(Clone)]
struct Files {
    paths: Arc<ProjectPaths>,
    search: SearchResults,
    services: Services,
}

impl Files {
    /// The files of a directory with their paths; `None`: there is no such directory.
    fn list(&self, directory: &str) -> Option<Vec<String>> {
        let entries = std::fs::read_dir(self.paths.resolve(directory).ok()?).ok()?;
        let files = entries.flatten().filter(|entry| entry.path().is_file());
        let names = files.filter_map(|entry| entry.file_name().into_string().ok());
        Some(names.map(|name| joined(directory, &name)).collect())
    }

    /// The files of the project that the sources of the search find by a part of their names.
    async fn named(&self, part: &str) -> Vec<String> {
        let options = SearchOptions {
            directory: None,
            match_case: false,
            whole_word: false,
            regular_expression: false,
            files: Vec::new(),
        };
        let run = self.search.start(SearchKind::Files, part, MOST, &options);
        let Ok(mut run) = run else {
            return Vec::new();
        };
        let mut files = Vec::new();
        let reading =
            async {
                while let Some(update) = run.next().await {
                    if let SearchUpdate::Results { results, .. } = update {
                        files.extend(results.into_iter().filter_map(
                            |result| match result.target {
                                SearchTarget::File(path) => Some(path),
                                SearchTarget::Location(_) | SearchTarget::Command(_) => None,
                            },
                        ));
                    }
                }
            };
        futures_lite::future::or(reading, self.services.runtime.timer(LIMIT)).await;
        files
    }

    async fn find(&self, path: &str, named: Named<'_>) -> (Vec<String>, Option<String>) {
        // From `__tests__` to the directory it is in.
        let around = match named.parent() {
            TESTS => named.directory[..named.directory.len() - TESTS.len()].trim_end_matches('/'),
            _ => named.directory,
        };
        let mut beside = self.list(around).unwrap_or_default();
        let tests = self.list(&joined(around, TESTS));
        let has_directory = tests.is_some();
        beside.extend(tests.unwrap_or_default());
        let mut found = of_the_project(path, &beside);
        let is_inside = !path.starts_with('/');
        if found.is_empty() && is_inside {
            found = of_the_project(path, &self.named(named.subject).await);
        }
        if named.is_test() || !is_inside {
            return (found, None);
        }
        let mut others = Vec::new();
        for ending in &ENDINGS[..2] {
            others.extend(self.named(&format!("{ending}.")).await);
        }
        (
            found,
            Some(new_test(&named, has_directory, &beside, &others)),
        )
    }
}

/// The command: `false` without a document in front.
pub(in crate::editor) fn go(editor: &mut Editor, project: Option<&Project>) -> bool {
    let Some(tab) = editor.front() else {
        return false;
    };
    let (path, version) = (tab.name.clone(), tab.version);
    let (Some(services), Some(project)) = (tools::services(editor), project) else {
        return true;
    };
    let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
    let Some(is_test) = Named::of(&path).map(|named| named.is_test()) else {
        tools::say(
            editor,
            t!("editor.source.go_to_test.not_code", name = name).into_owned(),
        );
        return true;
    };
    let files = Files {
        paths: project.paths.clone(),
        search: project.services.search.clone(),
        services,
    };
    tools::ask(editor, move |_| async move {
        let found = match Named::of(&path) {
            Some(named) => files.find(&path, named).await,
            None => Default::default(),
        };
        match found {
            (found, None) if found.is_empty() => Found::Note {
                version: Some(version),
                text: t!("editor.source.go_to_test.no_subject", name = name).into_owned(),
            },
            (files, create) => Found::Tests {
                version,
                tests: Tests {
                    title: match is_test {
                        true => t!("editor.source.go_to_test.subjects", name = name),
                        false => t!("editor.source.go_to_test.tests", name = name),
                    }
                    .into_owned(),
                    files,
                    create,
                },
            },
        }
    });
    true
}

/// The words of a row of the list, and the muted ones behind them.
type Shown = (String, Option<String>);

/// Opens the only file; `None` for the list to choose from otherwise.
pub(in crate::editor) fn show(
    editor: &mut Editor,
    mut tests: Tests,
) -> Option<(String, Vec<Shown>, Vec<Row>)> {
    if tests.files.len() == 1 {
        choose(editor, Row::Open(tests.files.remove(0)));
        return None;
    }
    let mut shown: Vec<Shown> = Vec::new();
    let mut rows = Vec::new();
    for file in tests.files {
        let (directory, name) = file.rsplit_once('/').unwrap_or(("", &file));
        shown.push((name.to_owned(), Some(directory.to_owned())));
        rows.push(Row::Open(file));
    }
    if let Some(file) = tests.create {
        let title = t!("editor.source.go_to_test.create").into_owned();
        shown.push((title, Some(file.clone())));
        rows.push(Row::Create(file));
    }
    Some((tests.title, shown, rows))
}

/// A row that a person chose. The commands say themselves what goes wrong.
pub(in crate::editor) fn choose(editor: &mut Editor, row: Row) {
    let Some(link) = &editor.link else {
        return;
    };
    let (command, path) = match row {
        Row::Open(path) => (OPEN_FILE, path),
        Row::Create(path) => (CREATE_FILE, path),
    };
    if let Ok(call) = link
        .calls
        .run_command(command, vec![Argument::new(PATH, path)])
    {
        link.runtime.spawn(Box::pin(async move {
            let _ = call.await;
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(files: &[&str]) -> Vec<String> {
        files.iter().map(|file| (*file).to_owned()).collect()
    }

    #[test]
    fn n2_the_name_of_a_file_says_whether_it_is_a_test() {
        let read = |path| {
            let named = Named::of(path)?;
            Some((named.subject, named.is_test()))
        };
        let expected = [
            ("src/cart.service.ts", Some(("cart.service", false))),
            ("src/cart.service.spec.ts", Some(("cart.service", true))),
            ("cart.test.tsx", Some(("cart", true))),
            ("test/app.e2e-spec.ts", Some(("app", true))),
            ("src/__tests__/cart.ts", Some(("cart", true))),
            ("src/latest.ts", Some(("latest", false))),
            ("src/cart.d.ts", None),
            ("README.md", None),
            ("src/.spec.ts", None),
            ("Makefile", None),
        ];
        for (path, named) in expected {
            assert_eq!(read(path), named, "{path}");
        }
    }

    #[test]
    fn n2_the_nearest_test_is_the_first() {
        let files = all(&[
            "test/order/cart.spec.ts",
            "src/order/cart.ts",
            "src/order/carts.spec.ts",
            "src/order/cart.spec.md",
            "src/order/__tests__/cart.ts",
            "lib/cart.test.js",
            "src/cart.spec.ts",
            "test/order/cart.spec.ts",
        ]);
        let found = [
            "src/order/__tests__/cart.ts",
            "test/order/cart.spec.ts",
            "src/cart.spec.ts",
            "lib/cart.test.js",
        ];
        assert_eq!(of_the_project("src/order/cart.ts", &files), found);
        let back = of_the_project("test/order/cart.spec.ts", &files);
        assert_eq!(back, ["src/order/cart.ts"]);

        let files = all(&["src/a/index.spec.ts", "test/b/index.spec.ts"]);
        let found = of_the_project("src/b/index.ts", &files);
        assert_eq!(found, ["test/b/index.spec.ts"], "not the one of another");
    }

    #[test]
    fn n2_a_new_test_is_named_as_its_neighbours() {
        let of = Named::of("src/cart.tsx").unwrap();
        let (spec, test) = (all(&["a.spec.ts"]), all(&["b.test.ts", "c.test.ts"]));
        assert_eq!(new_test(&of, false, &[], &[]), "src/cart.spec.tsx");
        assert_eq!(new_test(&of, false, &[], &test), "src/cart.test.tsx");
        assert_eq!(new_test(&of, false, &spec, &test), "src/cart.spec.tsx");
        let inside = new_test(&of, true, &test, &spec);
        assert_eq!(inside, "src/__tests__/cart.test.tsx");
        let of = Named::of("main.ts").unwrap();
        assert_eq!(new_test(&of, false, &[], &[]), "main.spec.ts");
    }
}

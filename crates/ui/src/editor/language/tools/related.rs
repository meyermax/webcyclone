//! Go to Related Symbol (N54, NV-04, docs/decisions/0186): from a file to the ones that belong together with it by their
//! names: the component, its template, its styles, its test. They are in the same directory, `__tests__` of it too, and
//! their names are the same up to the first dot. One opens, more are a list, the nearest names first.

use std::cmp::Reverse;

use rust_i18n::t;

use super::{Found, ask, services};
use crate::{
    editor::{Editor, source::go_to_test::Tests},
    project::Project,
};

pub const GO_TO_RELATED: &str = "editor.go-to-related-symbol";

/// The directory with the tests of the one it is in.
const TESTS: &str = "__tests__";

/// The directory of a path and the name in it.
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

/// The directory the files that belong together are in: a test in `__tests__` is of the files over it.
fn home(path: &str) -> &str {
    let (directory, _) = split(path);
    match split(directory) {
        (outer, TESTS) => outer,
        _ => directory,
    }
}

/// How many parts of the two names, between the dots and without the last one, are the same at their beginning.
fn alike(name: &str, other: &str) -> usize {
    let parts = |name: &str| {
        name.rsplit_once('.')
            .map_or(name, |(stem, _)| stem)
            .to_owned()
    };
    let (name, other) = (parts(name), parts(other));
    let both = name.split('.').zip(other.split('.'));
    both.take_while(|(a, b)| !a.is_empty() && a == b).count()
}

/// The files that belong to `path`, among the ones around it.
fn related(path: &str, around: Vec<String>) -> Vec<String> {
    let (_, name) = split(path);
    let of = |file: &String| {
        let count = alike(name, split(file).1);
        (count > 0 && file != path).then_some(count)
    };
    let mut found: Vec<(usize, String)> = around
        .into_iter()
        .filter_map(|file| Some((of(&file)?, file)))
        .collect();
    found.sort_by(|a, b| (Reverse(a.0), &a.1).cmp(&(Reverse(b.0), &b.1)));
    found.into_iter().map(|(_, file)| file).collect()
}

/// The command, for the document in front.
pub(in crate::editor) fn go(editor: &mut Editor, project: Option<&Project>) {
    let front = editor.front().map(|tab| (tab.name.clone(), tab.version));
    let (Some((path, version)), Some(project)) = (front, project) else {
        return;
    };
    if services(editor).is_none() {
        return;
    }
    let paths = project.paths.clone();
    ask(editor, move |_| async move {
        let files_of = |directory: &str| {
            let entries = paths.resolve(directory).ok().map(std::fs::read_dir);
            let entries = entries.and_then(Result::ok).into_iter().flatten().flatten();
            let files = entries.filter(|entry| entry.path().is_file());
            let names = files.filter_map(|entry| entry.file_name().into_string().ok());
            let in_it = |name: String| match directory {
                "" => name,
                directory => format!("{directory}/{name}"),
            };
            names.map(in_it).collect::<Vec<_>>()
        };
        let home = home(&path);
        let mut around = files_of(home);
        around.extend(files_of(format!("{home}/{TESTS}").trim_start_matches('/')));
        let files = related(&path, around);
        let name = split(&path).1;
        match files.is_empty() {
            true => Found::Note {
                version: Some(version),
                text: t!("editor.code_view.related.none", name = name).into_owned(),
            },
            false => Found::Tests {
                version,
                tests: Tests::of(
                    t!("editor.code_view.related.title", name = name).into_owned(),
                    files,
                ),
            },
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// N54, NV-04: the files with the same name up to the first dot, the ones with more in common first; not the file
    /// itself, not one whose name only begins so.
    #[test]
    fn n54_nv04_the_files_that_belong_together() {
        let around = [
            "app/cart.service.ts",
            "app/cart.component.ts",
            "app/cart.component.scss",
            "app/cart.component.html",
            "app/cart.component.spec.ts",
            "app/carts.ts",
            "app/.env",
            "app/__tests__/cart.ts",
        ];
        let of = |path: &str| related(path, around.map(str::to_owned).to_vec());
        assert_eq!(
            of("app/cart.component.ts"),
            [
                "app/cart.component.html",
                "app/cart.component.scss",
                "app/cart.component.spec.ts",
                "app/__tests__/cart.ts",
                "app/cart.service.ts",
            ]
        );
        assert_eq!(of("app/carts.ts"), [""; 0]);
        assert_eq!(of("app/.env"), [""; 0]);
        assert_eq!(home("app/__tests__/cart.ts"), "app");
        assert_eq!(home("__tests__/cart.ts"), "");
        assert_eq!(home("app/cart.ts"), "app");
    }
}

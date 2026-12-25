//! The groups a place is in (N32): out of its path and of what the code says of it, as the switches ask for them
//! ([`super::shows`]). From the outside in: the tests, the kind of the usage, the module, the directory, the file, the
//! class and the method.

use rust_i18n::t;
use webcyclone_core::api::icons::{ActionIcon, Icon};

use super::{
    facts::{Fact, Use},
    found::Found,
    shows::{Shows, Switch},
    tree::Key,
};
use crate::find_in_files::within::Tests;

/// The directories with a `package.json` around a file, the innermost first; the one of the whole project is empty.
pub type Modules = Vec<String>;

/// The directory of a file; the one of the project is empty.
pub fn directory_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(directory, _)| directory)
}

/// The part of a path below a directory.
fn below<'a>(path: &'a str, directory: &str) -> &'a str {
    match path.strip_prefix(directory) {
        Some(rest) if !directory.is_empty() => rest.strip_prefix('/').unwrap_or(rest),
        _ => path,
    }
}

fn directory(id: &str, label: &str) -> Key {
    Key {
        id: format!("dir:{id}"),
        label: label.to_owned(),
        icon: Some(Icon::Directory),
    }
}

/// The groups of a place in the file `path`. `modules`, `fact`: as far as they are known already.
pub fn keys(
    shows: Shows,
    tests: &Tests,
    path: &str,
    modules: Option<&Modules>,
    fact: Option<&Fact>,
) -> Vec<Key> {
    let mut keys = Vec::new();
    if shows.has(Switch::Tests) {
        let is_of_tests = tests.have(path);
        keys.push(Key {
            id: format!("tests:{}", u8::from(is_of_tests)),
            label: match is_of_tests {
                true => t!("find_window.tests"),
                false => t!("find_window.production"),
            }
            .into_owned(),
            icon: None,
        });
    }
    if shows.has(Switch::UsageType) {
        let used = fact.map_or(Use::Text, |fact| fact.used);
        keys.push(Key {
            id: format!("use:{}", used as u8),
            label: used.title(),
            icon: None,
        });
    }
    // The rest of the path is said from the group it is in.
    let mut from = "";
    if shows.has(Switch::Module)
        && let Some(modules) = modules
        && let Some(innermost) = modules.first()
    {
        let is_flat = shows.has(Switch::FlattenModules) || innermost.is_empty();
        let around = modules.iter().rev().filter(|it| !it.is_empty());
        let chain: Vec<&String> = match is_flat {
            true => vec![innermost],
            // The project is around all of them: a level of its own would say nothing.
            false => around.collect(),
        };
        for module in chain {
            let label = match module.is_empty() {
                true => t!("find_window.root_module").into_owned(),
                false => below(module, from).to_owned(),
            };
            keys.push(Key {
                id: format!("module:{module}"),
                label,
                icon: Some(Icon::Action(ActionIcon::Package)),
            });
            from = module;
        }
    }
    let of_the_file = directory_of(below(path, from));
    let is_by_directory = shows.has(Switch::Directory) || shows.has(Switch::DirectoryStructure);
    if !of_the_file.is_empty() {
        if shows.has(Switch::DirectoryStructure) {
            let parts = of_the_file.split('/').filter(|part| !part.is_empty());
            keys.extend(parts.map(|part| directory(part, part)));
        } else if shows.has(Switch::Directory) {
            keys.push(directory(of_the_file, of_the_file));
        }
    }
    let mut file = Found::key_of_file(path);
    file.label = match is_by_directory {
        true => path.rsplit('/').next().unwrap_or(path).to_owned(),
        false => below(path, from).to_owned(),
    };
    keys.push(file);
    if shows.has(Switch::FileStructure) {
        keys.extend(fact.iter().flat_map(|fact| fact.scopes.iter().cloned()));
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(on: &[Switch], path: &str, modules: &[&str]) -> Vec<String> {
        let shows = on
            .iter()
            .fold(Shows::default(), |shows, it| shows.with(*it, true));
        let modules = modules.iter().map(|it| (*it).to_owned()).collect();
        let fact = Fact {
            used: Use::Call,
            scopes: vec![Key {
                id: "scope:1".into(),
                label: "open()".into(),
                icon: None,
            }],
        };
        let keys = keys(shows, &Tests::default(), path, Some(&modules), Some(&fact)).into_iter();
        keys.map(|key| key.label).collect()
    }

    /// U36: a file of a directory that is marked as one of tests is among the tests.
    #[test]
    fn u36_the_files_of_a_marked_directory_are_tests() {
        let shows = Shows::default().with(Switch::Tests, true);
        let first = |tests: &Tests| {
            keys(shows, tests, "checks/a.ts", None, None)
                .remove(0)
                .label
        };
        assert_eq!(first(&Tests::default()), "Production");
        assert_eq!(first(&Tests::with(&["/checks/".to_owned()])), "Tests");
    }

    /// N32: each switch adds its level; the path of a file is said from the group it is in.
    #[test]
    fn n32_the_levels_of_the_switches() {
        const PATH: &str = "packages/core/lib/src/menu/open.spec.ts";
        let modules = ["packages/core/lib", "packages/core", ""];
        let labels = |on: &[Switch]| labels(on, PATH, &modules);
        assert_eq!(labels(&[]), [PATH]);
        assert_eq!(
            labels(&[Switch::UsageType, Switch::Tests]),
            ["Tests", "Function calls", PATH]
        );
        assert_eq!(
            labels(&[Switch::Directory]),
            ["packages/core/lib/src/menu", "open.spec.ts"]
        );
        assert_eq!(
            labels(&[Switch::Module]),
            ["packages/core", "lib", "src/menu/open.spec.ts"]
        );
        assert_eq!(
            labels(&[Switch::Module, Switch::FlattenModules, Switch::Directory]),
            ["packages/core/lib", "src/menu", "open.spec.ts"]
        );
        assert_eq!(
            labels(&[
                Switch::Module,
                Switch::DirectoryStructure,
                Switch::Directory,
                Switch::FileStructure
            ]),
            [
                "packages/core",
                "lib",
                "src",
                "menu",
                "open.spec.ts",
                "open()"
            ]
        );
    }

    /// N32: the files of the project itself, with and without a `package.json` there.
    #[test]
    fn n32_a_file_of_the_project_itself() {
        let on = [Switch::Module, Switch::Directory];
        assert_eq!(labels(&on, "main.ts", &[""]), ["Root module", "main.ts"]);
        assert_eq!(labels(&on, "src/main.ts", &[]), ["src", "main.ts"]);
        assert_eq!(labels(&[Switch::Module], "src/a.ts", &[]), ["src/a.ts"]);
    }
}

//! AG-7, AG-8: the pages of the extension points (`docs/agent/points`) and the examples the binary carries
//! (`src/points/examples.rs`) are what the contract and the folders of `docs/agent/examples` give. `sh
//! scripts/update-plugin-api.sh` writes both, like every output of the generator of the contract (AR-2): a page is
//! never edited by hand. That each example loads and does what its page says is the test of the host
//! (`crates/plugin_host/tests/points`).

use std::{
    ffi::OsStr,
    fmt::Write as _,
    path::{Path, PathBuf},
};

use webcyclone_control_api::{
    contract::{ExampleFile, PluginExample},
    points::{self, EXAMPLES, INDEX, PAGES, examples},
};

/// Set to `1` by `scripts/update-plugin-api.sh`: write the files instead of checking them.
const UPDATE: &str = "WEBCYCLONE_UPDATE_PLUGIN_API";

/// The file of the examples in the binary, from the root of the repository.
const CARRIED: &str = "crates/control_api/src/points/examples.rs";

fn is_update() -> bool {
    std::env::var_os(UPDATE).is_some_and(|value| value == "1")
}

fn repository() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    dir.ancestors()
        .nth(2)
        .expect("crates/control_api is two levels down")
        .to_owned()
}

/// What differs, or nothing.
fn difference(path: &str, expected: &str) -> Option<String> {
    let actual = std::fs::read_to_string(repository().join(path)).unwrap_or_default();
    if actual == expected {
        return None;
    }
    let line = expected
        .lines()
        .zip(actual.lines().chain(std::iter::repeat("")))
        .enumerate()
        .find(|(_, (expected, actual))| expected != actual);
    Some(match line {
        Some((line, (expected, actual))) => {
            format!(
                "{path}, line {}:\n  expected: {expected}\n  found:    {actual}",
                line + 1
            )
        }
        None => format!("{path}: only the ends of the files differ"),
    })
}

/// The files of a folder of a plugin by their paths from it, in their order.
fn files_of(folder: &Path) -> Vec<ExampleFile> {
    fn walk(root: &Path, dir: &Path, files: &mut Vec<ExampleFile>) {
        let entries =
            std::fs::read_dir(dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
        for entry in entries {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                walk(root, &path, files);
                continue;
            }
            let relative = path.strip_prefix(root).expect("inside the folder");
            let relative = relative.to_string_lossy().replace('\\', "/");
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|error| panic!("{}: {error}: an example is text", path.display()));
            files.push(ExampleFile {
                path: relative,
                text,
            });
        }
    }
    let mut files = Vec::new();
    walk(folder, folder, &mut files);
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files
}

/// The id of the plugin of an example: the key `id` of its `plugin.toml`.
fn id_of(files: &[ExampleFile]) -> String {
    let manifest = files.iter().find(|file| file.path == "plugin.toml");
    let manifest = manifest.map(|file| file.text.as_str()).unwrap_or_default();
    let line = manifest
        .lines()
        .find_map(|line| line.trim().strip_prefix("id = \""));
    line.and_then(|rest| rest.split_once('"'))
        .map(|(id, _)| id.to_owned())
        .unwrap_or_default()
}

/// The folders of `docs/agent/examples`, by name.
fn example_folders() -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(repository().join(EXAMPLES)) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .map(|entry| entry.expect("an entry of the examples"))
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The source of `examples.rs` for these folders.
fn carried(folders: &[(String, PluginExample)]) -> String {
    let mut source = String::from(
        "//! Generated from `docs/agent/examples` by the test `crates/control_api/tests/points.rs`. Do not edit: change the\n\
         //! examples and run `sh scripts/update-plugin-api.sh`.\n\n\
         /// The example of each point: the point, the id of the plugin, its files by their paths.\n",
    );
    if folders.is_empty() {
        source.push_str("pub const EXAMPLES: &[super::Carried] = &[];\n");
        return source;
    }
    source.push_str("pub const EXAMPLES: &[super::Carried] = &[\n");
    for (point, example) in folders {
        let _ = writeln!(
            source,
            "    (\n        {point:?},\n        {:?},\n        &[",
            example.id
        );
        for file in &example.files {
            let _ = writeln!(
                source,
                "            (\n                {:?},\n                include_str!(\"../../../../{EXAMPLES}/{point}/{}\"),\n            ),",
                file.path, file.path
            );
        }
        let _ = writeln!(source, "        ],\n    ),");
    }
    source.push_str("];\n");
    source
}

/// AG-7, AG-8: a page per point, made of the answer of `contract.get` with the example of the folder, the index,
/// and the examples the binary carries. A folder or a page of a point that the contract does not have fails too.
#[test]
fn ag7_ag8_the_pages_and_the_examples_of_the_points_match_the_contract() {
    let names: Vec<&str> = points::names().collect();
    let folders = example_folders();
    let mut problems = Vec::new();
    for folder in &folders {
        if !names.contains(&folder.as_str()) {
            problems.push(format!(
                "{EXAMPLES}/{folder}: the contract has no point {folder}"
            ));
        }
    }
    let mut examples = Vec::new();
    let mut answers = Vec::new();
    for name in &names {
        let folder = repository().join(EXAMPLES).join(name);
        let example = match folder.join("plugin.toml").is_file() {
            true => {
                let files = files_of(&folder);
                PluginExample {
                    id: id_of(&files),
                    files,
                }
            }
            false => {
                problems.push(format!(
                    "{EXAMPLES}/{name}: the point {name} has no example (a folder with plugin.toml)"
                ));
                PluginExample {
                    id: String::new(),
                    files: Vec::new(),
                }
            }
        };
        let mut point = points::get(name).expect("a point of the list");
        point.example = example.clone();
        answers.push(point);
        if !example.files.is_empty() {
            examples.push(((*name).to_owned(), example));
        }
    }
    let mut written = vec![(CARRIED.to_owned(), carried(&examples))];
    for point in &answers {
        written.push((
            format!("{PAGES}/{}.md", point.name),
            format!("{}\n", points::page(point)),
        ));
    }
    written.push((INDEX.to_owned(), points::index(&answers)));
    let pages = std::fs::read_dir(repository().join(PAGES))
        .into_iter()
        .flatten();
    for page in pages {
        let name = page
            .expect("an entry of the pages")
            .file_name()
            .to_string_lossy()
            .into_owned();
        let path = format!("{PAGES}/{name}");
        if !written.iter().any(|(written, _)| *written == path) {
            problems.push(format!("{path}: no point of the contract has this page"));
        }
    }
    if is_update() {
        std::fs::create_dir_all(repository().join(PAGES)).expect("the folder of the pages");
        for (path, text) in &written {
            std::fs::write(repository().join(path), text).expect("a generated file is writable");
        }
    } else {
        for (path, text) in &written {
            if let Some(difference) = difference(path, text) {
                problems.push(format!(
                    "{difference}\n  run `sh scripts/update-plugin-api.sh`"
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    if is_update() {
        // This build carries the examples of the last update; the next build carries the ones just written.
        return;
    }
    // What the binary carries is what the folders have: the answer of `contract.get` is the page.
    for (name, example) in &examples {
        let answer = points::get(name).expect("a point");
        assert_eq!(
            &answer.example, example,
            "{name}: {CARRIED} is behind the folder"
        );
    }
    assert_eq!(examples::EXAMPLES.len(), examples.len());
}

/// AG-2: `contract.get` of every point of `contract.list` answers, and the answer reads back as its type: what the
/// schema of the answer says.
#[test]
fn ag2_every_point_of_the_list_is_given_whole() {
    use webcyclone_control_api::contract::{ContractListAnswer, Point};

    let list = points::list();
    assert!(list.points.len() >= 40, "{} points", list.points.len());
    let back: ContractListAnswer =
        serde_json::from_value(serde_json::to_value(&list).unwrap()).unwrap();
    assert_eq!(back, list);
    for summary in &list.points {
        let point = points::get(&summary.name).expect("a point of the list");
        let back: Point = serde_json::from_value(serde_json::to_value(&point).unwrap()).unwrap();
        assert_eq!(back, point, "{}", summary.name);
        assert_eq!(point.summary, summary.summary);
        assert!(!point.text.is_empty(), "{}", summary.name);
    }
    assert!(
        list.points.iter().all(|point| point.name != "plugins"),
        "only built-in plugins use `plugins`"
    );
}

#[test]
fn ag7_the_check_becomes_an_update_only_on_purpose() {
    let only = |value: &str| OsStr::new(value) == "1";
    assert!(only("1"));
    for value in ["", "0", "true", "11", " 1"] {
        assert!(!only(value), "`{value}`");
    }
}

/// AG-7 (review B of stage 5, section 7): the page of a contribution stands alone — the handler its plugin implements
/// is on it with its functions and types: the reader of `[[document-listener]]` sees `DocumentEvent`, the one of
/// `[[search-source]]` the functions of `searchHandler`; a contribution without code has no such section.
#[test]
fn ag7_the_page_of_a_contribution_has_its_handler_and_its_types() {
    let page_of = |name: &str| points::page(&points::get(name).unwrap());
    let listener = page_of("document-listener");
    assert!(
        listener.contains("## Its handler: `documentHandler`")
            && listener.contains("export type DocumentEvent"),
        "{listener}"
    );
    let source = page_of("search-source");
    assert!(
        source.contains("## Its handler: `searchHandler`"),
        "{source}"
    );
    let theme = page_of("theme");
    assert!(!theme.contains("## Its handler"), "{theme}");
}

/// AG-7 (review B of stage 5, finding B8): a function that does not throw does not name `permissions.not-granted`
/// among its errors: without the permission it leaves out what the plugin may not read — `documents.text` is
/// `undefined`, as the host test of permissions checks.
#[test]
fn ag7_a_function_that_does_not_throw_names_no_refusal_of_a_permission() {
    let page = points::page(&points::get("documents").unwrap());
    let text = page.split("### `documents.text`").nth(1).unwrap();
    let text = text.split("### ").next().unwrap();
    assert!(text.contains("- Does not throw."), "{text}");
    assert!(!text.contains("permissions.not-granted"), "{text}");
    assert!(text.contains("Without the permission: no error"), "{text}");
    let read = page.split("### `documents.read`").nth(1).unwrap();
    let read = read.split("### ").next().unwrap();
    assert!(
        read.contains(
            "Errors: `documents.not-text`, `documents.too-big`, `permissions.not-granted`."
        ),
        "{read}"
    );
}

/// AG-7, AG-2 (docs/decisions/0107): the line of a page that says how to check what a point shows names a point of the
/// contract and methods that answer; and every method that reads what the plugins show the person is named on a page,
/// so that an agent finds it where it writes the plugin.
#[test]
fn ag7_ag2_the_pages_name_the_methods_that_check_what_a_point_shows() {
    use webcyclone_control_api::{Kind, Source, points, table};
    let names: Vec<&str> = points::names().collect();
    let answering: Vec<&str> = table::answering().map(|method| method.name).collect();
    let mut problems = Vec::new();
    for (point, line) in points::CHECKED_BY {
        if !names.contains(&point) {
            problems.push(format!("{point}: no such point"));
        }
        let named: Vec<&str> = line.split('`').skip(1).step_by(2).collect();
        let methods: Vec<&&str> = named.iter().filter(|word| word.contains('.')).collect();
        for method in methods {
            if !answering.contains(method) && table::find(method).is_some() {
                problems.push(format!("{point}: {method} does not answer"));
            }
        }
    }
    for method in table::answering() {
        if method.kind == Kind::Read(&[Source::Shown]) {
            let named = points::CHECKED_BY
                .iter()
                .any(|(_, line)| line.contains(&format!("`{}`", method.name)));
            if !named {
                problems.push(format!(
                    "{} reads what the plugins show and no page of a point names it",
                    method.name
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

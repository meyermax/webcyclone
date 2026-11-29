//! QA-3: the thin fork of the editor (docs/decisions/0020): the patches say what they are for, and the
//! changed files that they are changed.
//!
//! `scripts/update-third-party.sh --check`, a step of `scripts/ci.sh`, compares the copies in `third_party`
//! with the archives and the patches; `architecture.rs` allows the copies and nothing else.

use std::collections::BTreeSet;

use crate::workspace::{self, list, text};

const DIR: &str = "third_party";

/// What a file that a patch changes or adds has in its first line (section 4(b) of the Apache License 2.0).
const CHANGED: &str = "Changed by The WebCyclone Authors, see third_party/README.md.";
const ADDED: &str = "Added by The WebCyclone Authors, see third_party/README.md.";

/// Every patch has these lines in its header, the last one perhaps several times.
const FIELDS: [&str; 4] = ["Why", "Requirement", "Decision", "Test"];

fn read(path: &str) -> Option<String> {
    std::fs::read_to_string(workspace::root().join(path)).ok()
}

fn must_read(path: &str) -> String {
    read(path).unwrap_or_else(|| panic!("{path} is not readable"))
}

/// The crate, the version and the checksum in each line of `archives.txt`.
fn archives(text: &str) -> Vec<[&str; 3]> {
    let lines = text.lines();
    lines
        .map(|line| {
            let fields: Vec<_> = line.split(' ').collect();
            fields
                .try_into()
                .unwrap_or_else(|_| panic!("a crate, a version and a checksum: {line:?}"))
        })
        .collect()
}

/// The names of the patches, in the order in which they are applied.
fn patches() -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(workspace::root().join(DIR).join("patches"))
        .expect("the directory of the patches is readable")
        .map(|entry| entry.expect("the entry is readable").file_name())
        .map(|name| name.into_string().expect("the name is UTF-8"))
        .filter(|name| name != ".DS_Store")
        .collect();
    names.sort();
    names
}

/// The values of a field of the header of a patch.
fn field<'a>(header: &'a str, field: &str) -> Vec<&'a str> {
    let values = header.lines().filter_map(|line| line.strip_prefix(field));
    let values = values.filter_map(|line| line.strip_prefix(':'));
    values.map(str::trim).collect()
}

/// What is wrong with the name and the header of the patch number `number`, from 1. `read` gives the text of a
/// file of the repository.
fn header_problems(
    number: usize,
    name: &str,
    patch: &str,
    read: impl Fn(&str) -> Option<String>,
) -> Vec<String> {
    let mut problems = Vec::new();
    let expected = format!("{number:04}-");
    let is_named = name.strip_prefix(&expected).is_some_and(|title| {
        let title = title.strip_suffix(".patch").unwrap_or_default();
        let is_allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        !title.is_empty() && title.chars().all(is_allowed)
    });
    if !is_named {
        problems.push(format!("the name must be {expected}<what-it-does>.patch"));
    }
    let Some((header, _)) = patch.split_once("\ndiff --git ") else {
        problems.push("there is no change in it".to_owned());
        return problems;
    };
    let title = header.lines().next().unwrap_or_default();
    if title.is_empty() || FIELDS.iter().any(|field| title.starts_with(field)) {
        problems.push("the first line must be a title".to_owned());
    }
    for name in FIELDS {
        let values = field(header, name);
        if values.is_empty() || values.contains(&"") {
            problems.push(format!("the header must have `{name}: …`"));
        }
    }
    for file in field(header, "Decision")
        .into_iter()
        .chain(field(header, "Upstream"))
    {
        if read(file).is_none() {
            problems.push(format!("there is no file {file}"));
        }
    }
    for test in field(header, "Test") {
        let exists = test.split_once(' ').is_some_and(|(file, function)| {
            let source = read(file).unwrap_or_default();
            source.contains(&format!("fn {function}("))
        });
        if !exists {
            problems.push(format!("there is no test {test}"));
        }
    }
    problems
}

/// The files that a patch leaves changed or added, as paths in `third_party`.
fn changed_files(patch: &str) -> BTreeSet<&str> {
    let lines = patch.lines();
    let files = lines.filter_map(|line| line.strip_prefix("+++ b/"));
    files.collect()
}

/// Whether the file says that it is changed, or, if a patch adds it, that it is added.
fn says_so(file: &str, is_added: bool) -> bool {
    let line = file.lines().next().unwrap_or_default();
    line.ends_with(if is_added { ADDED } else { CHANGED })
}

fn assert_none(problems: Vec<String>) {
    assert!(problems.is_empty(), "\n  {}", problems.join("\n  "));
}

#[test]
fn qa3_the_copies_are_the_crates_of_the_archives_and_of_the_version_of_gpui_kit() {
    let metadata = workspace::metadata();
    let packages = list(&metadata, "packages");
    let version = |name: &str| {
        let mut packages = packages.iter();
        let package = packages.find(|package| text(package, "name") == name);
        text(
            package.unwrap_or_else(|| panic!("{name} is in the graph")),
            "version",
        )
    };
    let file = must_read("third_party/archives.txt");
    let archives = archives(&file);
    let names: Vec<_> = archives.iter().map(|[name, ..]| *name).collect();
    assert_eq!(names, ["gpui-base", "gpui-component", "gpui-pre-macos"]);
    for [name, archived, checksum] in archives {
        assert_eq!(archived, version(name), "{name}");
        // The crates of gpui-kit have its version, the platform of macOS the one of the GPUI it takes.
        let of = match name {
            "gpui-pre-macos" => "gpui-pre",
            _ => "gpui-kit",
        };
        assert_eq!(archived, version(of), "{name}");
        assert_eq!(checksum.len(), 64, "SHA-256 of {name}");
    }

    let entries = std::fs::read_dir(workspace::root().join(DIR)).expect("it is readable");
    let entries: BTreeSet<_> = entries
        .map(|entry| entry.expect("the entry is readable").file_name())
        .map(|name| name.into_string().expect("the name is UTF-8"))
        .filter(|name| name != ".DS_Store")
        .collect();
    let expected = [
        "README.md",
        "archives.txt",
        "gpui-base",
        "gpui-component",
        "gpui-pre-macos",
        "patches",
    ];
    assert_eq!(entries, BTreeSet::from(expected.map(str::to_owned)));
}

#[test]
fn qa3_every_patch_says_why_it_is_there_and_names_its_tests() {
    let readme = must_read("third_party/README.md");
    let mut problems = Vec::new();
    for (index, name) in patches().iter().enumerate() {
        let patch = must_read(&format!("{DIR}/patches/{name}"));
        let found = header_problems(index + 1, name, &patch, read);
        problems.extend(found.iter().map(|problem| format!("{name}: {problem}")));
        if !readme.contains(name) {
            problems.push(format!("third_party/README.md does not list {name}"));
        }
    }
    assert_none(problems);
}

#[test]
fn qa3_every_file_that_a_patch_changes_says_so() {
    let texts: Vec<_> = patches()
        .iter()
        .map(|name| must_read(&format!("{DIR}/patches/{name}")))
        .collect();
    let mut files = BTreeSet::new();
    let mut problems = Vec::new();
    for patch in &texts {
        files.extend(changed_files(patch));
    }
    assert!(!files.is_empty(), "else this test looks at nothing");
    for file in files {
        let is_added = texts
            .iter()
            .any(|patch| patch.contains(&format!("--- /dev/null\n+++ b/{file}\n")));
        if !says_so(&must_read(&format!("{DIR}/{file}")), is_added) {
            problems.push(format!("the first line of third_party/{file} must say so"));
        }
    }
    assert_none(problems);
}

/// cargo-about takes them for our own crates if their manifests say that they are not published.
#[test]
fn qa3_the_copies_are_in_the_notice_and_in_the_list_of_licenses() {
    let notice = must_read("NOTICE");
    let licenses = must_read("THIRD_PARTY_LICENSES.md");
    for [name, version, _] in archives(&must_read("third_party/archives.txt")) {
        let named = format!("{name} {version}");
        assert!(notice.contains(&named), "{named} is not in NOTICE");
        let listed = format!("\n- [{named}](");
        assert!(
            licenses.contains(&listed),
            "{named} is not in THIRD_PARTY_LICENSES.md"
        );
        let license = must_read(&format!("{DIR}/{name}/LICENSE-APACHE"));
        let text = license.trim();
        assert!(
            licenses.contains(text),
            "the license of {named} is another one"
        );
    }
}

/// The checks themselves: each kind of mistake is found and named.
mod detection {
    use super::*;

    const PATCH: &str = "Read all\n\nWhy: because\n    of it\nRequirement: ED-2\nDecision: d.md\n\
        Test: t.rs ed2_reads\n\ndiff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n";

    fn problems(name: &str, patch: &str) -> Vec<String> {
        header_problems(2, name, patch, |file| match file {
            "d.md" => Some(String::new()),
            "t.rs" => Some("async fn ed2_reads(cx: &mut TestAppContext) {}".to_owned()),
            _ => None,
        })
    }

    #[test]
    fn qa3_a_patch_with_a_wrong_name_or_header_is_reported() {
        assert_eq!(problems("0002-read-all.patch", PATCH), [""; 0]);

        for name in [
            "0003-read-all.patch",
            "2-read-all.patch",
            "0002-.patch",
            "0002-Read all.patch",
            "0002-read-all.diff",
        ] {
            assert_eq!(
                problems(name, PATCH),
                ["the name must be 0002-<what-it-does>.patch"],
                "{name}"
            );
        }
        for (from, to, expected) in [
            ("Read all", "", "the first line must be a title"),
            ("Read all", "Why: x", "the first line must be a title"),
            ("Why: because", "Because", "the header must have `Why: …`"),
            (
                "Requirement: ED-2",
                "Requirement:",
                "the header must have `Requirement: …`",
            ),
            ("Decision: d.md\n", "", "the header must have `Decision: …`"),
            (
                "Test: t.rs ed2_reads\n",
                "",
                "the header must have `Test: …`",
            ),
            ("d.md", "e.md", "there is no file e.md"),
            ("Test:", "Upstream: u.md\nTest:", "there is no file u.md"),
            ("ed2_reads", "ed2_read", "there is no test t.rs ed2_read"),
            ("t.rs", "u.rs", "there is no test u.rs ed2_reads"),
            ("t.rs ", "", "there is no test ed2_reads"),
            ("\ndiff --git", "\n", "there is no change in it"),
        ] {
            let patch = PATCH.replacen(from, to, 1);
            assert_eq!(
                problems("0002-read-all.patch", &patch),
                [expected],
                "{to:?}"
            );
        }
    }

    #[test]
    fn qa3_the_files_of_a_patch_are_found() {
        let patch = "x\n\ndiff --git a/c/a.rs b/c/a.rs\n--- a/c/a.rs\n+++ b/c/a.rs\n@@ -1 +1 @@\n-a\n+b\n\
            diff --git b/c/new.rs b/c/new.rs\n--- /dev/null\n+++ b/c/new.rs\n@@ -0,0 +1 @@\n+a\n\
            diff --git a/c/gone.rs a/c/gone.rs\n--- a/c/gone.rs\n+++ /dev/null\n@@ -1 +0,0 @@\n-a\n";
        assert_eq!(changed_files(patch), BTreeSet::from(["c/a.rs", "c/new.rs"]));
    }

    #[test]
    fn qa3_a_changed_file_without_a_notice_is_found() {
        let changed = format!("// {CHANGED}\nuse std;\n");
        let added = format!("// {ADDED}\nuse std;\n");
        assert!(says_so(&changed, false) && says_so(&added, true));
        assert!(!says_so(&changed, true) && !says_so(&added, false));
        assert!(!says_so(&format!("use std;\n// {CHANGED}\n"), false));
        assert!(!says_so("", false));
    }
}

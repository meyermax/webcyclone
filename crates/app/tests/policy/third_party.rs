//! QA-3, RS-11: our own copy of Rune (docs/decisions/0166): it is of the revision the workspace is built from, the
//! patches say what they are for, and the changed files that they are changed.
//!
//! `scripts/update-third-party.sh --check`, a step of `scripts/ci.sh`, compares the copy in `third_party` with the
//! files of the revision and the patches; `architecture.rs` allows the copies and nothing else.

use std::collections::BTreeSet;

use crate::workspace::{self, list, text};

const DIR: &str = "third_party";

/// What a file that a patch changes or adds has in its first line.
const CHANGED: &str = "Changed by The WebCyclone Authors, see third_party/README.md.";
const ADDED: &str = "Added by The WebCyclone Authors, see third_party/README.md.";

/// Every patch has these lines in its header, the last one perhaps several times.
const FIELDS: [&str; 4] = ["Why", "Requirement", "Decision", "Test"];

/// The first patches, the notices and the manifest of the copy, are for this repository only; every other one has a
/// draft of the proposal to the authors of Rune.
const OURS_ONLY: usize = 2;

fn read(path: &str) -> Option<String> {
    std::fs::read_to_string(workspace::root().join(path)).ok()
}

fn must_read(path: &str) -> String {
    read(path).unwrap_or_else(|| panic!("{path} is not readable"))
}

/// A line of `archives.txt`: a copy, its repository, the revision, the checksum and the paths that are copied.
struct Archive<'a> {
    name: &'a str,
    repository: &'a str,
    revision: &'a str,
    checksum: &'a str,
    paths: Vec<&'a str>,
}

fn archives(text: &str) -> Vec<Archive<'_>> {
    text.lines()
        .map(|line| {
            let mut fields = line.split(' ');
            let mut next = || {
                let field = fields.next().filter(|field| !field.is_empty());
                field.unwrap_or_else(|| {
                    panic!("a copy, a repository, a revision, a checksum: {line:?}")
                })
            };
            let (name, repository, revision, checksum) = (next(), next(), next(), next());
            Archive {
                name,
                repository,
                revision,
                checksum,
                paths: fields.collect(),
            }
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
    if number > OURS_ONLY && field(header, "Upstream").is_empty() {
        problems.push("the header must have `Upstream: …`".to_owned());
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

/// The names in a directory of the repository.
fn names_in(dir: &str) -> BTreeSet<String> {
    let entries = std::fs::read_dir(workspace::root().join(dir)).expect("it is readable");
    entries
        .map(|entry| entry.expect("the entry is readable").file_name())
        .map(|name| name.into_string().expect("the name is UTF-8"))
        .filter(|name| name != ".DS_Store")
        .collect()
}

fn toml_of(path: &str) -> toml::Table {
    let text = must_read(path);
    text.parse()
        .unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// The crates of Rune among the dependencies of a table, with their repository and revision: the ones of its
/// repository, and the ones that are called so, except the ones of the copy itself.
fn of_rune<'a>(
    table: &'a toml::Value,
    repository: &str,
) -> Vec<(&'a str, Option<&'a str>, Option<&'a str>)> {
    let dependencies = table.as_table().expect("a table of dependencies").iter();
    dependencies
        .filter(|(_, dependency)| dependency.get("path").is_none())
        .map(|(name, dependency)| {
            let field = |key: &str| dependency.get(key).and_then(toml::Value::as_str);
            (name.as_str(), field("git"), field("rev"))
        })
        .filter(|(name, git, _)| {
            *git == Some(repository) || *name == "rune" || name.starts_with("rune-")
        })
        .collect()
}

/// One revision of Rune is built: the one the root manifest names, which the copy and its own manifest name too, and
/// the crates that are copied are the ones the root manifest replaces.
#[test]
fn qa3_rs11_the_copy_is_of_the_revision_of_rune_in_the_manifest() {
    let file = must_read("third_party/archives.txt");
    let archives = archives(&file);
    let names: Vec<_> = archives.iter().map(|archive| archive.name).collect();
    assert_eq!(names, ["rune"]);
    let rune = &archives[0];
    assert_eq!(rune.checksum.len(), 64, "SHA-256 of the archive");
    let pinned = (Some(rune.repository), Some(rune.revision));

    let root = toml_of("Cargo.toml");
    let ours = of_rune(&root["workspace"]["dependencies"], rune.repository);
    assert!(ours.iter().any(|(name, ..)| *name == "rune"), "{ours:?}");
    let copy = toml_of("third_party/rune/Cargo.toml");
    let of_the_copy = of_rune(&copy["workspace"]["dependencies"], rune.repository);
    assert!(of_the_copy.len() > 10, "{of_the_copy:?}");
    for (name, repository, revision) in ours.into_iter().chain(of_the_copy) {
        assert_eq!((repository, revision), pinned, "{name}");
    }

    // The crates of the archive, of its workspace, of the directory, and the ones that are replaced.
    let crates: Vec<_> = rune
        .paths
        .iter()
        .filter_map(|path| path.strip_prefix("crates/"))
        .collect();
    assert_eq!(
        rune.paths,
        [vec!["Cargo.toml", "LICENSE"], rune.paths[2..].to_vec()].concat()
    );
    assert_eq!(crates.len(), rune.paths.len() - 2, "{:?}", rune.paths);
    let members = copy["workspace"]["members"].as_array().expect("a list");
    let members: Vec<_> = members.iter().filter_map(toml::Value::as_str).collect();
    assert_eq!(members, rune.paths[2..]);
    let expected: BTreeSet<_> = crates.iter().map(|name| (*name).to_owned()).collect();
    assert_eq!(names_in("third_party/rune/crates"), expected);
    let replaced = root["patch"][rune.repository].as_table().expect("a table");
    let replaced: Vec<_> = replaced
        .iter()
        .map(|(name, by)| (name.as_str(), by["path"].as_str()))
        .collect();
    let paths: Vec<_> = crates
        .iter()
        .map(|name| format!("third_party/rune/crates/{name}"))
        .collect();
    let expected: Vec<_> = crates
        .iter()
        .zip(&paths)
        .map(|(name, path)| (*name, Some(path.as_str())))
        .collect();
    assert_eq!(replaced, expected);

    let expected = ["README.md", "archives.txt", "patches", "rune"];
    assert_eq!(names_in(DIR), BTreeSet::from(expected.map(str::to_owned)));
}

/// In the graph there is one of each crate of Rune: the copy, or the one of the revision.
#[test]
fn qa3_rs11_every_crate_of_rune_is_built_once() {
    let metadata = workspace::metadata();
    let file = must_read("third_party/archives.txt");
    let archives = archives(&file);
    let mut found = BTreeSet::new();
    for package in list(&metadata, "packages") {
        let name = text(package, "name");
        let path = text(package, "manifest_path");
        let source = package["source"].as_str().unwrap_or_default();
        let of_rune = archives
            .iter()
            .find(|archive| source.starts_with(&format!("git+{}", archive.repository)));
        if of_rune.is_none() && !path.contains("/third_party/rune/") {
            continue;
        }
        assert!(found.insert(name.to_owned()), "{name} is there twice");
        if let Some(archive) = of_rune {
            assert!(source.contains(archive.revision), "{name}: {source}");
            let copied = format!("crates/{name}");
            assert!(
                !archive.paths.contains(&copied.as_str()),
                "{name} is copied"
            );
        }
    }
    assert!(
        found.contains("rune-kit-core") && found.len() > 30,
        "{found:?}"
    );
}

#[test]
fn qa3_rs11_every_patch_says_why_it_is_there_and_names_its_tests() {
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
fn qa3_rs11_every_file_that_a_patch_changes_says_so() {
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
fn qa3_rs11_the_copies_are_in_the_notice_and_in_the_list_of_licenses() {
    let notice = must_read("NOTICE");
    let licenses = must_read("THIRD_PARTY_LICENSES.md");
    for archive in archives(&must_read("third_party/archives.txt")) {
        assert!(notice.contains(archive.repository), "{}", archive.name);
        assert!(notice.contains(archive.revision), "{}", archive.name);
        for path in &archive.paths[2..] {
            let name = path.trim_start_matches("crates/");
            assert!(notice.contains(name), "{name} is not in NOTICE");
            assert!(
                licenses.contains(&format!("\n- [{name} ")),
                "{name} is not in THIRD_PARTY_LICENSES.md"
            );
        }
        // The crates of a git workspace have no file of the license: cargo-about lists them with the general text,
        // without the name of the author.
        let license = must_read(&format!("{DIR}/{}/LICENSE", archive.name));
        assert!(
            notice.contains(license.trim()),
            "the license of {} is not in NOTICE",
            archive.name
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
    fn qa3_rs11_a_patch_with_a_wrong_name_or_header_is_reported() {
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
    fn qa3_rs11_a_patch_of_rune_without_a_proposal_is_reported() {
        let read = |file: &str| match file {
            "d.md" | "u.md" => Some(String::new()),
            "t.rs" => Some("fn ed2_reads() {}".to_owned()),
            _ => None,
        };
        let problems = |patch: &str| header_problems(3, "0003-read-all.patch", patch, read);
        assert_eq!(problems(PATCH), ["the header must have `Upstream: …`"]);
        let with = PATCH.replacen("Test:", "Upstream: u.md\nTest:", 1);
        assert_eq!(problems(&with), [""; 0]);
    }

    #[test]
    fn qa3_rs11_the_files_of_a_patch_are_found() {
        let patch = "x\n\ndiff --git a/c/a.rs b/c/a.rs\n--- a/c/a.rs\n+++ b/c/a.rs\n@@ -1 +1 @@\n-a\n+b\n\
            diff --git b/c/new.rs b/c/new.rs\n--- /dev/null\n+++ b/c/new.rs\n@@ -0,0 +1 @@\n+a\n\
            diff --git a/c/gone.rs a/c/gone.rs\n--- a/c/gone.rs\n+++ /dev/null\n@@ -1 +0,0 @@\n-a\n";
        assert_eq!(changed_files(patch), BTreeSet::from(["c/a.rs", "c/new.rs"]));
    }

    #[test]
    fn qa3_rs11_a_changed_file_without_a_notice_is_found() {
        let changed = format!("// {CHANGED}\nuse std;\n");
        let added = format!("// {ADDED}\nuse std;\n");
        assert!(says_so(&changed, false) && says_so(&added, true));
        assert!(!says_so(&changed, true) && !says_so(&added, false));
        assert!(!says_so(&format!("use std;\n// {CHANGED}\n"), false));
        assert!(!says_so("", false));
    }
}

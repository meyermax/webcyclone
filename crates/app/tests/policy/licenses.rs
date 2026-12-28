//! QA-3: the license settings agree with each other and with the pinned dependencies.
//!
//! `scripts/update-licenses.sh --check`, a step of `scripts/ci.sh`, compares
//! `THIRD_PARTY_LICENSES.md` with the dependency graph.

use std::{collections::BTreeSet, path::Path};

use crate::workspace;

fn read_toml(file: &str) -> toml::Table {
    let text = std::fs::read_to_string(workspace::root().join(file)).expect("the file is readable");
    text.parse()
        .unwrap_or_else(|error| panic!("{file}: {error}"))
}

fn strings(value: &toml::Value) -> Vec<&str> {
    let values = value.as_array().expect("a list");
    values.iter().filter_map(toml::Value::as_str).collect()
}

/// Build tools are checked by cargo-deny but are not a part of the product, so cargo-about does
/// not see them.
const BUILD_ONLY: [&str; 1] = ["cbindgen"];

#[test]
fn qa3_the_license_list_is_generated_by_the_rules_of_the_dependency_policy() {
    let deny = read_toml("deny.toml");
    let about = read_toml("about.toml");

    assert_eq!(
        strings(&about["accepted"]),
        strings(&deny["licenses"]["allow"])
    );
    assert_eq!(
        strings(&about["targets"]),
        strings(&deny["graph"]["targets"])
    );

    // License exceptions of single crates.
    let denied: BTreeSet<_> = deny["licenses"]["exceptions"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|exception| {
            let name = exception["crate"].as_str().expect("a crate name");
            (name, strings(&exception["allow"]))
        })
        .filter(|(name, _)| !BUILD_ONLY.contains(name))
        .collect();
    let accepted: BTreeSet<_> = about
        .iter()
        .filter_map(|(name, settings)| Some((name.as_str(), strings(settings.get("accepted")?))))
        .collect();
    assert_eq!(accepted, denied);
}

/// By default cargo-deny looks neither at the licenses of dev-dependencies nor at what is behind features
/// that are not default ones.
#[test]
fn qa3_the_dependency_policy_covers_tests_and_all_features() {
    let deny = read_toml("deny.toml");
    let yes = toml::Value::Boolean(true);
    assert_eq!(deny["licenses"].get("include-dev"), Some(&yes));
    assert_eq!(deny["licenses"].get("include-build").unwrap_or(&yes), &yes);
    assert_eq!(deny["graph"].get("all-features"), Some(&yes));
    for narrower in [
        "exclude",
        "exclude-dev",
        "exclude-unpublished",
        "no-default-features",
    ] {
        assert_eq!(deny["graph"].get(narrower), None, "{narrower}");
    }
}

/// The directories in `dir` that have a `Cargo.lock`, by their paths in the repository: not the ones of a build and not
/// the packages that lie beside a lock.
fn locks(dir: &str, found: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(workspace::root().join(dir)).expect("the directory is readable")
    {
        let entry = entry.expect("an entry of the directory");
        let name = entry
            .file_name()
            .into_string()
            .expect("a name of the repository");
        if name == "Cargo.lock" {
            found.insert(dir.to_owned());
        }
        let is_looked_at = !name.starts_with('.') && name != "target" && name != "vendor";
        if is_looked_at && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            locks(&format!("{dir}/{name}"), found);
        }
    }
}

/// The packages of crates.io in the lock of a directory: `name version`.
fn packages(dir: &str) -> BTreeSet<String> {
    let lock = read_toml(&format!("{dir}/Cargo.lock"));
    let packages = lock["package"].as_array().expect("a list").iter();
    let packages = packages.filter(|package| package.get("source").is_some());
    packages
        .map(|package| {
            let word = |key: &str| package[key].as_str().expect("a word").to_owned();
            format!("{} {}", word("name"), word("version"))
        })
        .collect()
}

/// QA-3, PL-1: a crate with a lock of its own is not in the graph of the workspace, and what is built from it ships with the
/// product. The step of `scripts/ci.sh` asks cargo-deny about each of them.
#[test]
fn qa3_the_dependency_policy_covers_every_lock_of_the_product() {
    let script = workspace::root().join("scripts/ci.sh");
    let script = std::fs::read_to_string(script).expect("scripts/ci.sh is readable");
    let (_, step) = script
        .split_once("\ndependency_policy() {\n")
        .expect("the step of the policy");
    let (step, _) = step.split_once("\n}\n").expect("the end of the step");
    let asked: BTreeSet<&str> = step.split_whitespace().collect();
    let mut all = BTreeSet::new();
    for dir in ["crates", "plugin-sdk"] {
        locks(dir, &mut all);
    }
    let left = all.iter().filter(|dir| !asked.contains(dir.as_str()));
    let left: Vec<&str> = left.map(String::as_str).collect();
    // The guest of the grammars has a script of its own; the copy of a plugin in Rust is of what the engine is of.
    let (copy, grammar) = ("crates/plugin_host/set/copy", "plugin-sdk/grammar");
    assert_eq!(left, [copy, grammar]);
    assert!(step.contains("sh scripts/build-grammar-modules.sh --deny"));
    let (own, checked) = (packages(copy), packages("crates/plugin_engine"));
    let others: Vec<_> = own.difference(&checked).collect();
    assert_eq!(others, ["webcyclone-plugin-sdk 0.1.0"], "ours");
}

/// UI-18, QA-3: the pictures of the icons taken from the repository of the platform of the reference have their section
/// in `NOTICE`: the repository and its commit, where each part of the files comes from and where they are, their owner
/// and their license, the text of its `NOTICE.txt`, and every file that WebCyclone changed — a file says so in its
/// second line.
#[test]
fn ui18_qa3_notice_names_the_source_of_the_icons_of_the_reference() {
    let notice = std::fs::read_to_string(workspace::root().join("NOTICE")).expect("NOTICE exists");
    // The lines of NOTICE are wrapped: a path may be cut after a `/`.
    let words = notice.split_whitespace().collect::<Vec<_>>().join(" ");
    let joined = words.replace("/ ", "/");
    let start = joined
        .find("The icons of the interface (crates/ui/assets/icons/reference)")
        .expect("NOTICE has the section of the icons");
    let section = &joined[start..];
    let section = &section[..section.find("-----").unwrap_or(section.len())];
    for expected in [
        "https://github.com/JetBrains/intellij-community",
        "commit 6d897c3622f6f81ebe38609652c94453d115b8fa",
        "Copyright JetBrains s.r.o. and contributors",
        "Apache License, Version 2.0",
        "This software includes code from IntelliJ IDEA Copyright (C) JetBrains s.r.o. \
         https://www.jetbrains.com/idea/",
        "docs/decisions/0143",
    ] {
        assert!(section.contains(expected), "{expected}: {section}");
    }
    // The files themselves: the window on Rune loads them from there (docs/decisions/0155).
    let reference = workspace::root().join("crates/ui/assets/icons/reference");
    let mut files = Vec::new();
    svg_files(&reference, &mut files);
    assert!(
        files.len() > 100,
        "the icons of the reference are there: {}",
        files.len()
    );
    let mut sources = BTreeSet::new();
    for file in files {
        let bytes = std::fs::read(&file).expect("the icon is readable");
        let path = file.strip_prefix(&reference).expect("in the directory");
        let path = path
            .to_str()
            .expect("a path of the repository")
            .replace('\\', "/");
        let path = path.as_str();
        // The directory of the icons of a part of the repository: up to `expui` or `new`.
        let parts: Vec<_> = path.split('/').collect();
        let end = parts
            .iter()
            .position(|part| *part == "expui" || *part == "new")
            .expect(path);
        sources.insert(parts[..=end].join("/"));
        let text = std::str::from_utf8(&bytes).unwrap();
        let second = text.lines().nth(1).unwrap_or_default();
        if second.starts_with("<!-- Changed for WebCyclone") {
            let name = path.strip_prefix("platform/icons/src/expui/").expect(path);
            assert!(
                section.contains(name),
                "NOTICE does not say that {path} is changed"
            );
        }
    }
    for source in sources {
        assert!(section.contains(&source), "NOTICE does not name {source}");
    }
}

/// UI-18, RS-12: the icons of Lucide are under the ISC License, the ones that come from Feather under the MIT License: both
/// ask for their texts to travel with the pictures.
#[test]
fn rs12_ui18_notice_carries_the_licenses_of_lucide() {
    let notice = std::fs::read_to_string(workspace::root().join("NOTICE")).expect("NOTICE exists");
    let start = notice.find("Lucide icons (https://lucide.dev), version 1.43.0");
    let section = &notice[start.expect("NOTICE has the section of Lucide")..];
    let section = &section[..section.find("\n-----").unwrap_or(section.len())];
    for expected in [
        "crates/ui/assets/icons/lucide",
        "Copyright (c) 2026 Lucide Icons and Contributors",
        "Permission to use, copy, modify, and/or distribute this software",
        "Copyright (c) 2013-present Cole Bemis",
        "The above copyright notice and this permission notice shall be included in all",
    ] {
        assert!(section.contains(expected), "{expected}: {section}");
    }
    let mut files = Vec::new();
    svg_files(
        &workspace::root().join("crates/ui/assets/icons/lucide"),
        &mut files,
    );
    assert_eq!(files.len(), 11, "as many as NOTICE says: {files:?}");
}

/// UI-17, UI-20, RS-3: the fonts compiled into the product (`crates/ui/assets/fonts`) are under the SIL Open Font License,
/// which asks for its text and the copyright notice to travel with them: `NOTICE` has the whole license of each
/// project as its release has it, and names every file of a font that is there.
#[test]
fn ui17_ui20_notice_carries_the_licenses_of_the_bundled_fonts() {
    let notice = std::fs::read_to_string(workspace::root().join("NOTICE")).expect("NOTICE exists");
    let fonts = workspace::root().join("crates/ui/assets/fonts");
    for license in [
        "Inter-LICENSE.txt",
        "JetBrainsMono-OFL.txt",
        "IBMPlexMono-LICENSE.txt",
    ] {
        let text = std::fs::read_to_string(fonts.join(license)).expect("the license is there");
        // The license of IBM Plex Mono has the ends of lines of Windows, as its project wrote it.
        let text = text.replace("\r\n", "\n");
        assert!(
            text.contains("SIL Open Font License, Version 1.1"),
            "{license}"
        );
        assert!(
            notice.contains(text.trim_end()),
            "NOTICE must contain the whole text of {license}"
        );
    }
    let mut files: Vec<String> = std::fs::read_dir(&fonts)
        .expect("the directory of the fonts")
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".ttf"))
        .collect();
    files.sort();
    assert_eq!(files.len(), 8, "{files:?}");
    for file in files {
        assert!(notice.contains(&file), "NOTICE names {file}");
    }
}

/// What is handed to other people carries the license texts: `scripts/install-macos.sh` copies into the
/// bundle `LICENSE`, `NOTICE`, `THIRD_PARTY_LICENSES.md` and every list of licenses `NOTICE` names by its
/// path, and `scripts/package-macos.sh` puts the first three next to the application in the disk image.
#[test]
fn qa3_the_bundle_and_the_disk_image_carry_the_license_texts() {
    let root = workspace::root();
    let read = |file: &str| {
        std::fs::read_to_string(root.join(file)).unwrap_or_else(|error| panic!("{file}: {error}"))
    };
    let mut expected = BTreeSet::from(["LICENSE", "NOTICE", "THIRD_PARTY_LICENSES.md"]);
    let notice = read("NOTICE");
    for word in notice.split_whitespace() {
        let word = word.trim_end_matches(['.', ',']);
        if word.ends_with("/THIRD_PARTY_LICENSES.md") {
            expected.insert(word);
        }
    }
    for file in &expected {
        assert!(
            root.join(file).is_file(),
            "{file} is a file of the repository"
        );
    }

    let install = read("scripts/install-macos.sh");
    let line = install
        .lines()
        .find_map(|line| line.strip_prefix("licenses=\""))
        .expect("scripts/install-macos.sh lists the license texts of the bundle");
    let carried: BTreeSet<&str> = line.trim_end_matches('"').split_whitespace().collect();
    assert_eq!(carried, expected, "the license texts in the bundle");

    let package = read("scripts/package-macos.sh");
    assert!(
        package.contains("cp LICENSE NOTICE THIRD_PARTY_LICENSES.md \"$image/\""),
        "the license texts next to the application in the disk image"
    );
    assert!(
        package.contains("sh scripts/install-macos.sh"),
        "the disk image is made of the bundle of scripts/install-macos.sh"
    );
}

/// The pictures under `dir`, at any depth.
fn svg_files(dir: &Path, files: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("the directory of the icons") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            svg_files(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "svg") {
            files.push(path);
        }
    }
}

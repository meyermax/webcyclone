//! The project of 100 thousand files for Search Everywhere (NAV-6). The module is shared with the measurement
//! of `crates/app/tests/builtin/search_scale.rs`, so its tests live here and run once.

use std::{collections::BTreeSet, fs};

use webcyclone_app_benchmark::large_project::{
    Contents, FILES, LEFT_OUT, QUERIES, paths, write, write_first,
};

/// The list has exactly as many files as the target says, each once, and the queries have their files.
#[test]
fn nav6_the_large_project_has_100_thousand_files_always_the_same() {
    let paths: Vec<String> = paths().collect();
    assert_eq!(paths.len(), FILES);
    let unique: BTreeSet<&String> = paths.iter().collect();
    assert_eq!(unique.len(), FILES, "no path twice");
    assert_eq!(
        paths,
        webcyclone_app_benchmark::large_project::paths().collect::<Vec<_>>()
    );
    for (_, best) in QUERIES {
        assert!(unique.contains(&best.to_owned()), "{best}");
    }
    let directories: BTreeSet<&str> = paths
        .iter()
        .filter_map(|path| Some(path.rsplit_once('/')?.0))
        .collect();
    assert!(
        (1_000..10_000).contains(&directories.len()),
        "{}",
        directories.len()
    );
    let depth = paths.iter().map(|path| path.matches('/').count()).max();
    assert_eq!(depth, Some(6));
}

/// The whole project is written by the measurement; here the first files of it, which is the same code.
#[test]
fn nav6_the_large_project_is_written_as_the_list_says() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("project");
    let written = write_first(&root, 400, Contents::Lines).unwrap();
    assert_eq!(written.files, 400);
    let gitignore = fs::read_to_string(root.join(".gitignore")).unwrap();
    assert!(gitignore.contains("dist/"));
    assert_eq!(fs::read_dir(root.join("dist")).unwrap().count(), LEFT_OUT);
    let last = paths().nth(399).unwrap();
    let text = fs::read_to_string(root.join(&last)).unwrap();
    assert!(text.contains(&last));
    assert!(
        write(&root, Contents::Empty).is_err(),
        "it does not write over"
    );
    let empty = temporary.path().join("empty");
    write_first(&empty, 3, Contents::Empty).unwrap();
    assert_eq!(fs::read_to_string(empty.join("package.json")).unwrap(), "");
}

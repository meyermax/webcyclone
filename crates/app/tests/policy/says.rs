//! RS-4, docs/decisions/0165: what a view says of its elements to a screen reader it says to an agent of the control API
//! too. Rune does not give `El::a11y_selected` and `El::checked` to a reader of the elements of a frame, so the views
//! say both with `webcyclone_view_api::Says`.

use std::path::{Path, PathBuf};

fn rust_files(folder: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

/// The lines of a view that say it to the screen reader only.
fn said_to_the_screen_reader_only(source: &str) -> Vec<usize> {
    let lines = source.lines().enumerate();
    lines
        .filter(|(_, line)| {
            let line = line.trim_start();
            !line.starts_with("//")
                && (line.contains(".a11y_selected(") || line.starts_with(".checked("))
        })
        .map(|(at, _)| at + 1)
        .collect()
}

#[test]
fn rs4_views_say_selected_and_checked_to_agents_too() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    for folder in ["ui/src", "builtin"] {
        rust_files(&crates.join(folder), &mut files);
    }
    assert!(files.len() > 20, "the views: {files:?}");
    let mut found = Vec::new();
    for file in files {
        let source = std::fs::read_to_string(&file).unwrap();
        for line in said_to_the_screen_reader_only(&source) {
            found.push(format!("{}:{line}", file.display()));
        }
    }
    assert!(
        found.is_empty(),
        "write `.says_selected(…)` and `.says_checked(…)` of webcyclone_view_api::Says: {found:#?}"
    );
}

#[test]
fn rs4_the_words_of_a_screen_reader_are_found() {
    let source = "row()\n    .a11y_selected(on)\n    // .a11y_selected(on)\n    .checked(on)\n    .says_checked(on)";
    assert_eq!(said_to_the_screen_reader_only(source), [2, 4]);
}

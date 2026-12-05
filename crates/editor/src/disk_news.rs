//! What happened to the file of an open document, found out in the background (ED-5, AR-4): the main
//! thread gets the answer, with the edits that make the text of the document the one of the disk.

use std::{ops::Range as Offsets, path::PathBuf, time::Duration};

use gpui_kit::component::input::Rope;
use similar::{DiffTag, TextDiff};
use webcyclone_core::documents::{Now, ReadFile, Unreadable, disk};

use crate::document::OnDisk;

/// A diff that takes longer gives up on the details: the edits become bigger, not wrong.
const DIFF_DEADLINE: Duration = Duration::from_millis(200);

/// What the main thread knew when it asked.
pub(crate) struct Question {
    pub name: String,
    pub file: PathBuf,
    pub version: u32,
    pub text: Rope,
    pub on_disk: OnDisk,
}

pub(crate) enum News {
    /// Nothing that matters.
    Same,
    /// The content is the same, the file is another one (written again or replaced).
    Stamp(disk::Stamp),
    /// Another content; the edits are of the text of the version that was asked about.
    Changed {
        read: ReadFile,
        edits: Vec<(Offsets<usize>, String)>,
    },
    /// The file cannot be read as a text any more: it is its own state, not the same file.
    NotText(Unreadable),
    /// Not there: deleted, or renamed — the main thread knows by the files created lately.
    Missing,
}

/// Reads the disk: not for the main thread.
pub(crate) fn find_out(question: &Question) -> News {
    // A file of the project that became a symbolic link out of it is not read again silently: the document keeps
    // its text and says why (docs/decisions/0084) — a branch of a repository could point it at `~/.ssh/id_rsa`.
    if let Some(error) = leads_out(question) {
        return News::NotText(Unreadable {
            stamp: None,
            hash: None,
            error,
        });
    }
    match disk::now(&question.file, &question.name, question.on_disk.known()) {
        Now::Same => News::Same,
        Now::SameBytes(stamp) => News::Stamp(stamp),
        Now::Changed(read) => {
            let edits = edits(&question.text.to_string(), &read.file.text);
            News::Changed { read, edits }
        }
        Now::NotText(unreadable) => News::NotText(unreadable),
        Now::Missing => News::Missing,
    }
}

/// Why the file of a document of the project is not read again: by its real path it is out of the project now.
fn leads_out(question: &Question) -> Option<webcyclone_core::api::errors::ApiError> {
    let name = std::path::Path::new(&question.name);
    if name.is_absolute() {
        return None;
    }
    let root = question.file.ancestors().nth(name.components().count())?;
    let real_root = root.canonicalize().ok()?;
    let real = question.file.canonicalize().ok()?;
    if real.starts_with(&real_root) {
        return None;
    }
    Some(webcyclone_core::ErrorCode::DocumentsNotText.error(
        format!("file {}", question.name),
        format!(
            "the file of the project is a link to {} now, out of the project: it is not read again",
            real.display()
        ),
        "a file of the project",
        "open the file the link leads to, if you want to see it",
    ))
}

/// Edits of `old` that make `new`, by lines: a cursor on a line that stays stays there.
pub(crate) fn edits(old: &str, new: &str) -> Vec<(Offsets<usize>, String)> {
    if old == new {
        return Vec::new();
    }
    let diff = TextDiff::configure()
        .timeout(DIFF_DEADLINE)
        .diff_lines(old, new);
    let mut old_starts = Vec::with_capacity(diff.old_slices().len() + 1);
    let mut offset = 0;
    for line in diff.old_slices() {
        old_starts.push(offset);
        offset += line.len();
    }
    old_starts.push(offset);
    let new_lines = diff.new_slices();
    let mut edits: Vec<(Offsets<usize>, String)> = Vec::new();
    for op in diff.ops() {
        let (tag, old_lines, new_range) = op.as_tag_tuple();
        if tag == DiffTag::Equal {
            continue;
        }
        let range = old_starts[old_lines.start]..old_starts[old_lines.end];
        edits.push((range, new_lines[new_range].concat()));
    }
    edits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(old: &str, edits: &[(Offsets<usize>, String)]) -> String {
        let mut text = old.to_owned();
        for (range, new) in edits.iter().rev() {
            text.replace_range(range.clone(), new);
        }
        text
    }

    #[test]
    fn ed5_the_edits_of_a_reload_make_the_text_of_the_disk_line_by_line() {
        let old = "one\nдва\nthree 👋\nfour\nfive";
        for new in [
            "one\nдва\nthree 👋\nfour\nfive",
            "zero\none\nдва\nthree 👋\nfour\nfive",
            "one\nTWO\nthree 👋\nfour\nfive\nsix\n",
            "one\nfour\n",
            "",
            "five",
        ] {
            let edits = edits(old, new);
            assert_eq!(apply(old, &edits), new, "{new:?}");
            let starts: Vec<_> = edits.iter().map(|(range, _)| range.start).collect();
            assert!(starts.is_sorted(), "{edits:?}");
        }
        assert_eq!(
            edits(old, "one\nдва\nthree 👋\nчетыре\nfive"),
            [(22..27, "четыре\n".to_owned())],
            "the other lines stay"
        );
    }
}

#[cfg(test)]
mod link_out {
    use super::*;

    /// Review A, finding A-3 (PL-14, ED-5): a file of the project that became a symbolic link out of it is not read
    /// again: the document keeps its text and says why — a branch of a repository could point it at a key of the
    /// user; a link inside the project is read as before.
    #[test]
    fn pl14_ed5_a_file_that_became_a_link_out_of_the_project_is_not_read_again() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("id_rsa"), "PRIVATE KEY\n").unwrap();
        std::fs::write(root.path().join("inside.txt"), "inside\n").unwrap();
        let file = root.path().join("a.txt");
        std::os::unix::fs::symlink(outside.path().join("id_rsa"), &file).unwrap();
        let question = |name: &str, file: PathBuf| Question {
            name: name.to_owned(),
            file,
            version: 1,
            text: Rope::from("a note\n"),
            on_disk: OnDisk::Deleted { was: None },
        };
        match find_out(&question("a.txt", file)) {
            News::NotText(unreadable) => assert!(
                unreadable.error.message.contains("out of the project"),
                "{}",
                unreadable.error
            ),
            _ => panic!("the link out of the project was read"),
        }
        let linked = root.path().join("b.txt");
        std::os::unix::fs::symlink(root.path().join("inside.txt"), &linked).unwrap();
        assert!(
            matches!(find_out(&question("b.txt", linked)), News::Changed { .. }),
            "a link inside the project is read"
        );
    }
}

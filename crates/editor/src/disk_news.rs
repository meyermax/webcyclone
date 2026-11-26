//! What happened to the file of an open document, found out in the background (ED-5, AR-4): the main
//! thread gets the answer, with the edits that make the text of the document the one of the disk.

use std::{ops::Range as Offsets, path::PathBuf, time::Duration};

use gpui_kit::component::input::Rope;
use similar::{DiffTag, TextDiff};
use webcyclone_core::documents::{FileId, ReadFile, disk};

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
    pub id: Option<FileId>,
    /// What appeared on the disk at the same time, with the ids: a file renamed is one of them.
    pub created: Vec<(String, Option<FileId>)>,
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
    Deleted,
    Renamed(String),
}

/// Reads the disk: not for the main thread.
pub(crate) fn find_out(question: &Question) -> News {
    let Ok(stamp) = disk::stamp(&question.file) else {
        let id = question.id;
        let renamed = question
            .created
            .iter()
            .find(|(_, created)| id.is_some() && *created == id);
        return match renamed {
            Some((name, _)) => News::Renamed(name.clone()),
            None => News::Deleted,
        };
    };
    if let OnDisk::File { stamp: known, .. } = question.on_disk
        && known == stamp
    {
        return News::Same;
    }
    // A file that cannot be read now, or is not a text any more, keeps what the document has.
    let Ok(read) = disk::read(&question.file, &question.name) else {
        return News::Same;
    };
    if let OnDisk::File { hash, .. } = question.on_disk
        && hash == read.hash
    {
        return News::Stamp(read.stamp);
    }
    let edits = edits(&question.text.to_string(), &read.file.text);
    News::Changed { read, edits }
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
        let text = new_lines[new_range].concat();
        // Neighbours are one edit: two edits at one place would be an overlap.
        match edits.last_mut() {
            Some((last, last_text)) if last.end == range.start => {
                last.end = range.end;
                last_text.push_str(&text);
            }
            _ => edits.push((range, text)),
        }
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

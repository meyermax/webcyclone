//! Whether a file with a conflict still has the markers of the conflict (GIT-7): the one rule of the window
//! Commit and of Continue (review A, findings 9 and 17, docs/decisions/0062).
//!
//! By what `git` says, not by a search for `=======`: the files are the entries of the index with a conflict,
//! and a marker is as long as the attribute `conflict-marker-size` of the file says (7 when it says nothing),
//! as `git` wrote it. A file has the markers when a line starts a conflict (`<` that many times, alone or with
//! a space after them) and a later line ends one (`>` the same way). A line of `=` alone — the heading of
//! Markdown — is text, and a marker of another length is too.

use std::collections::BTreeMap;

use crate::{
    Git,
    failure::Failure,
    run::{Access, GitRun},
};

/// The length of a marker when the attributes say nothing.
const DEFAULT_SIZE: usize = 7;

/// What a line is to a conflict whose markers have `size` characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Marker {
    Start,
    End,
}

fn marker(line: &str, size: usize) -> Option<Marker> {
    let line = line.strip_suffix('\r').unwrap_or(line);
    for (character, marker) in [('<', Marker::Start), ('>', Marker::End)] {
        let count = line.chars().take_while(|c| *c == character).count();
        let rest = &line[count * character.len_utf8()..];
        if count == size && (rest.is_empty() || rest.starts_with(' ')) {
            return Some(marker);
        }
    }
    None
}

/// Whether the markers of a conflict are in order in these lines: a start, then an end.
fn in_order(markers: impl Iterator<Item = Marker>) -> bool {
    let mut started = false;
    for marker in markers {
        match marker {
            Marker::Start => started = true,
            Marker::End if started => return true,
            Marker::End => {}
        }
    }
    false
}

/// Whether a text has the markers of a conflict of `size`.
pub(crate) fn has_markers(text: &str, size: usize) -> bool {
    in_order(text.lines().filter_map(|line| marker(line, size)))
}

/// `-z` records of `git check-attr`: path, attribute, value.
fn sizes(output: &[u8]) -> BTreeMap<String, usize> {
    let fields: Vec<String> = output
        .split(|byte| *byte == 0)
        .map(|field| String::from_utf8_lossy(field).into_owned())
        .collect();
    let (records, _) = fields.as_chunks::<3>();
    records
        .iter()
        .map(|[path, _, value]| {
            let size = value.parse::<usize>().ok().filter(|size| *size > 0);
            (path.clone(), size.unwrap_or(DEFAULT_SIZE))
        })
        .collect()
}

/// `-z -n` records of `git grep`: path, line number, line.
fn markers_of_grep(output: &[u8], size: usize) -> BTreeMap<String, Vec<(usize, Marker)>> {
    let mut found: BTreeMap<String, Vec<(usize, Marker)>> = BTreeMap::new();
    for line in output.split(|byte| *byte == b'\n') {
        let mut fields = line.splitn(3, |byte| *byte == 0);
        let (Some(path), Some(number), Some(text)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let number = String::from_utf8_lossy(number)
            .parse::<usize>()
            .unwrap_or(0);
        if let Some(marker) = marker(&String::from_utf8_lossy(text), size) {
            let path = String::from_utf8_lossy(path).into_owned();
            found.entry(path).or_default().push((number, marker));
        }
    }
    found
}

impl Git {
    /// Which of `conflicted`, paths of the repository with a conflict in the index, still have the markers: in
    /// the file on the disk, which `git` takes, or in its open document, which the user sees.
    pub(crate) async fn with_markers(&self, conflicted: &[String]) -> Result<Vec<String>, Failure> {
        let Some(target) = self.target() else {
            return Ok(conflicted.to_vec());
        };
        if conflicted.is_empty() {
            return Ok(Vec::new());
        }
        let mut arguments = vec!["check-attr".to_owned(), "-z".into()];
        arguments.extend(["conflict-marker-size".to_owned(), "--".into()]);
        arguments.extend(conflicted.iter().cloned());
        let output = self
            .queue
            .run(&target, GitRun::new(Access::Read, arguments))
            .await?;
        let sizes = sizes(&output.stdout);
        let size_of = |path: &String| sizes.get(path).copied().unwrap_or(DEFAULT_SIZE);
        let mut by_size: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        for path in conflicted {
            by_size.entry(size_of(path)).or_default().push(path.clone());
        }
        let mut on_disk: BTreeMap<String, Vec<(usize, Marker)>> = BTreeMap::new();
        for (size, paths) in by_size {
            let pattern = format!("^(<{{{size}}}|>{{{size}}})( |$)");
            let mut arguments: Vec<String> = ["grep", "-z", "-n", "-I", "-E", "-e"]
                .map(str::to_owned)
                .to_vec();
            arguments.extend([pattern, "--".into()]);
            arguments.extend(paths);
            let run = GitRun {
                environment: vec![("GIT_LITERAL_PATHSPECS".into(), "1".into())],
                ..GitRun::new(Access::Read, arguments)
            };
            match self.queue.run(&target, run).await {
                Ok(output) => on_disk.extend(markers_of_grep(&output.stdout, size)),
                // `git grep` found nothing.
                Err(failure) if failure.code == Some(1) => {}
                Err(failure) => return Err(failure),
            }
        }
        let location = self.location();
        let mut unresolved = Vec::new();
        for path in conflicted {
            let open = location
                .as_ref()
                .and_then(|location| location.in_project(path))
                .and_then(|path| self.host.documents.text(path));
            let in_document = open.is_some_and(|open| has_markers(&open.text, size_of(path)));
            let in_file = on_disk.get(path).is_some_and(|found| {
                let mut found = found.clone();
                found.sort_by_key(|(number, _)| *number);
                in_order(found.into_iter().map(|(_, marker)| marker))
            });
            let has = in_document || in_file;
            if has {
                unresolved.push(path.clone());
            }
        }
        unresolved.sort();
        Ok(unresolved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GIT-7 (review A, findings 9 and 17): a conflict is a start and then an end marker of the size of the
    /// file; a heading of Markdown underlined with seven `=` is text, markers of another size are not these.
    #[test]
    fn git7_the_markers_of_a_conflict_are_the_ones_git_writes() {
        let conflict = "a\n<<<<<<< HEAD\nb\n=======\nc\n>>>>>>> topic\n";
        assert!(has_markers(conflict, 7));
        assert!(has_markers("<<<<<<< HEAD\r\nb\r\n>>>>>>> t\r\n", 7), "CRLF");
        assert!(
            has_markers("<<<<<<<\nb\n>>>>>>>\n", 7),
            "markers without labels"
        );
        assert!(
            !has_markers("Install\n=======\n\nmain and topic\n", 7),
            "a heading of Markdown"
        );
        assert!(!has_markers(conflict, 12), "another size");
        let long = "<<<<<<<<<<<< HEAD\nmain\n============\ntopic\n>>>>>>>>>>>> topic\n";
        assert!(has_markers(long, 12), "conflict-marker-size=12");
        assert!(!has_markers(long, 7));
        assert!(
            !has_markers(">>>>>>> quoted\n<<<<<<< later\n", 7),
            "an end before a start"
        );
        assert!(!has_markers("a <<<<<<< b\n>>>>>>> c\n", 7), "inside a line");
    }

    /// GIT-7: the outputs of `git check-attr -z` and `git grep -z -n`.
    #[test]
    fn git7_the_outputs_of_git_are_read() {
        let sizes = sizes(
            b"b.txt\x00conflict-marker-size\x0012\x00a:b.txt\x00conflict-marker-size\x00unspecified\x00",
        );
        assert_eq!(sizes.get("b.txt"), Some(&12));
        assert_eq!(sizes.get("a:b.txt"), Some(&DEFAULT_SIZE));
        let found = markers_of_grep(b"a:b.txt\x002\0<<<<<<< HEAD\na:b.txt\x006\0>>>>>>> t\n", 7);
        assert_eq!(
            found.get("a:b.txt"),
            Some(&vec![(2, Marker::Start), (6, Marker::End)])
        );
    }
}

//! The patch of a difference in the form of `git diff`, which `DiffFile::parse` of gpui-kit reads: the view of
//! gpui-kit is made of a patch only, and the unified writer of `similar` loses `\r\n` (the tests of gpui-kit
//! say so and write their patches by hand). Every line keeps its own line break; a last line without one is
//! followed by `\ No newline at end of file`. Written from the groups of the difference, so the lines of the
//! view are the lines of the groups.

use std::{fmt::Write as _, ops::Range};

use super::{CONTEXT_LINES, Change, Difference, Group};

/// The patch of `difference`: the whole file in one piece up to `WHOLE_FILE_LINES` lines, else the groups
/// with `CONTEXT_LINES` around them; pieces whose context touches are one.
pub(super) fn write(difference: &Difference) -> String {
    let (old, new) = (difference.old(), difference.new_side());
    let change = difference.change();
    let old_name = format!("a/{}", old.path);
    let new_name = format!("b/{}", new.path);
    let mut patch = String::new();
    let _ = writeln!(
        patch,
        "diff --git {} {}",
        quoted(&old_name),
        quoted(&new_name)
    );
    match change {
        Change::Added => patch.push_str("new file mode 100644\n"),
        Change::Deleted => patch.push_str("deleted file mode 100644\n"),
        Change::Renamed => {
            let _ = writeln!(patch, "rename from {}", quoted(&old.path));
            let _ = writeln!(patch, "rename to {}", quoted(&new.path));
        }
        Change::Modified | Change::Unchanged => {}
    }
    let (old_name, new_name) = match change {
        Change::Added => ("/dev/null".to_owned(), quoted(&new_name)),
        Change::Deleted => (quoted(&old_name), "/dev/null".to_owned()),
        _ => (quoted(&old_name), quoted(&new_name)),
    };
    if difference.is_binary() {
        let _ = writeln!(patch, "Binary files {old_name} and {new_name} differ");
        return patch;
    }
    if difference.groups().is_empty() {
        return patch;
    }
    let _ = writeln!(patch, "--- {old_name}");
    let _ = writeln!(patch, "+++ {new_name}");
    let context = match difference.is_whole_in_the_patch() {
        true => usize::MAX / 4,
        false => CONTEXT_LINES,
    };
    let groups = difference.groups();
    let old_count = difference.line_count(true);
    for piece in pieces(groups, context) {
        let (first, last) = (&groups[piece.start], &groups[piece.end - 1]);
        let before = first.old.start.min(context);
        let after = (old_count - last.old.end).min(context);
        let old_range = first.old.start - before..last.old.end + after;
        let new_range = first.new.start - before..last.new.end + after;
        let _ = writeln!(
            patch,
            "@@ -{} +{} @@",
            header(&old_range),
            header(&new_range)
        );
        let mut at = old_range.start;
        for group in &groups[piece] {
            lines(&mut patch, ' ', difference.lines(true, at..group.old.start));
            lines(&mut patch, '-', difference.lines(true, group.old.clone()));
            lines(&mut patch, '+', difference.lines(false, group.new.clone()));
            at = group.old.end;
        }
        lines(&mut patch, ' ', difference.lines(true, at..old_range.end));
    }
    patch
}

/// The pieces of the patch: groups whose context touches go together. Ranges of `groups`.
fn pieces(groups: &[Group], context: usize) -> Vec<Range<usize>> {
    let mut pieces: Vec<Range<usize>> = Vec::new();
    for (ix, group) in groups.iter().enumerate() {
        match pieces.last_mut() {
            Some(piece)
                if groups[piece.end - 1].old.end.saturating_add(2 * context) >= group.old.start =>
            {
                piece.end = ix + 1;
            }
            _ => pieces.push(ix..ix + 1),
        }
    }
    pieces
}

/// A side of the header of a piece: a side without lines names the line before them.
fn header(range: &Range<usize>) -> String {
    match range.is_empty() {
        true => format!("{},0", range.start),
        false => format!("{},{}", range.start + 1, range.len()),
    }
}

/// Lines with their mark; a text that is not UTF-8 is shown with replacement characters.
fn lines(patch: &mut String, mark: char, lines: Vec<&[u8]>) {
    for line in lines {
        patch.push(mark);
        patch.push_str(&String::from_utf8_lossy(line));
        if !line.ends_with(b"\n") {
            patch.push_str("\n\\ No newline at end of file\n");
        }
    }
}

/// A path as git writes it in a header: in quotes, with `\` before `"`, `\` and the control characters, when
/// it has one of them; letters of any alphabet stay as they are, which the parser of gpui-kit reads.
fn quoted(path: &str) -> String {
    let special = |character: char| character == '"' || character == '\\' || character.is_control();
    if !path.contains(special) {
        return path.to_owned();
    }
    let mut quoted = String::from("\"");
    for character in path.chars() {
        match character {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\t' => quoted.push_str("\\t"),
            '\r' => quoted.push_str("\\r"),
            control if control.is_control() => {
                let mut bytes = [0; 4];
                for byte in control.encode_utf8(&mut bytes).bytes() {
                    let _ = write!(quoted, "\\{byte:03o}");
                }
            }
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;
    use webcyclone_plugin_api::texts::Message;

    use crate::diff::{Content, Side, WHOLE_FILE_LINES};

    fn label() -> Message {
        Message::new("side")
    }

    fn patch(old: &str, new: &str) -> String {
        let side = |text: &str| Side::bytes("src/a.ts", label(), text.as_bytes());
        Difference::new(side(old), side(new)).patch()
    }

    const HEADER: &str = "diff --git a/src/a.ts b/src/a.ts\n--- a/src/a.ts\n+++ b/src/a.ts\n";

    /// GIT-3: a small file is whole in the patch, so that every unchanged line can be shown.
    #[test]
    fn git3_a_small_file_is_whole_in_the_patch() {
        let old = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n";
        let new = "1\n2\nthree\n4\n5\n6\n7\n8\n9\n10\n";
        let expected = "@@ -1,10 +1,10 @@\n 1\n 2\n-3\n+three\n 4\n 5\n 6\n 7\n 8\n 9\n 10\n";
        assert_eq!(patch(old, new), format!("{HEADER}{expected}"));
    }

    /// GIT-3, question 5 of docs/decisions/0050: above the threshold, pieces with three lines around the
    /// groups; pieces whose context touches are one.
    #[test]
    fn git3_a_big_file_has_its_groups_with_three_lines_around() {
        let old: String = (1..=WHOLE_FILE_LINES + 10)
            .map(|line| format!("line {line}\n"))
            .collect();
        let new = old
            .replacen("line 2\n", "line two\n", 1)
            .replacen("line 9\n", "line nine\n", 1)
            .replacen("line 100\n", "line hundred\n", 1);
        let patch = patch(&old, &new);
        let headers: Vec<&str> = patch
            .lines()
            .filter(|line| line.starts_with("@@"))
            .collect();
        // 2 and 9 are 6 lines apart: their context of 3 and 3 touches.
        assert_eq!(headers, ["@@ -1,12 +1,12 @@", "@@ -97,7 +97,7 @@"]);
        // The headers, then a piece: its header, its old lines and the new lines of its groups.
        assert_eq!(patch.lines().count(), 3 + (1 + 12 + 2) + (1 + 7 + 1));
        let small = WHOLE_FILE_LINES.to_string();
        assert!(!patch.contains(&format!("line {small}\n")));
    }

    /// GIT-3: Cyrillic in the lines and in the path; a path with a quote and a tab is quoted as git does.
    #[test]
    fn git3_cyrillic_lines_and_paths() {
        let side = |path: &str, text: &str| Side::bytes(path, label(), text.as_bytes());
        let difference = Difference::new(
            side("src/привет.ts", "const имя = \"Мир\";\n"),
            side("src/привет.ts", "const имя = \"Вселенная\";\n"),
        );
        assert_eq!(
            difference.patch(),
            "diff --git a/src/привет.ts b/src/привет.ts\n--- a/src/привет.ts\n+++ b/src/привет.ts\n\
             @@ -1,1 +1,1 @@\n-const имя = \"Мир\";\n+const имя = \"Вселенная\";\n"
        );
        assert_eq!(quoted("a/x \"y\"\tz"), "\"a/x \\\"y\\\"\\tz\"");
        assert_eq!(quoted("a/\u{1}"), "\"a/\\001\"");
        assert_eq!(quoted("a/с пробелом.ts"), "a/с пробелом.ts");
    }

    /// GIT-3: CRLF stays in the lines; a change of the line break only is a pair of lines that differ in it.
    #[test]
    fn git3_crlf_and_a_change_of_the_line_break_only() {
        let expected = "@@ -1,2 +1,2 @@\n-a\r\n+a\n b\r\n";
        assert_eq!(
            patch("a\r\nb\r\n", "a\nb\r\n"),
            format!("{HEADER}{expected}")
        );
    }

    /// GIT-3: a last line without a line break says so, on the side that has it.
    #[test]
    fn git3_a_file_without_a_line_break_at_its_end() {
        let expected = "@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+b\n";
        assert_eq!(patch("a\nb", "a\nb\n"), format!("{HEADER}{expected}"));
        let expected =
            "@@ -1,1 +1,1 @@\n-x\n\\ No newline at end of file\n+y\n\\ No newline at end of file\n";
        assert_eq!(patch("x", "y"), format!("{HEADER}{expected}"));
    }

    /// GIT-3: empty files, added and deleted ones, and the same text on both sides.
    #[test]
    fn git3_empty_added_deleted_and_unchanged_files() {
        assert_eq!(
            patch("", "one\n"),
            format!("{HEADER}@@ -0,0 +1,1 @@\n+one\n")
        );
        assert_eq!(
            patch("one\n", ""),
            format!("{HEADER}@@ -1,1 +0,0 @@\n-one\n")
        );
        assert_eq!(patch("", ""), "diff --git a/src/a.ts b/src/a.ts\n");
        assert_eq!(
            patch("same\n", "same\n"),
            "diff --git a/src/a.ts b/src/a.ts\n"
        );
        let absent = Side::new("src/new.ts", label(), Content::Absent);
        let added = Difference::new(absent.clone(), Side::bytes("src/new.ts", label(), b"x\n"));
        assert_eq!(
            added.patch(),
            "diff --git a/src/new.ts b/src/new.ts\nnew file mode 100644\n--- /dev/null\n+++ b/src/new.ts\n\
             @@ -0,0 +1,1 @@\n+x\n"
        );
        let empty_added = Difference::new(absent.clone(), Side::bytes("src/new.ts", label(), b""));
        assert_eq!(
            empty_added.patch(),
            "diff --git a/src/new.ts b/src/new.ts\nnew file mode 100644\n"
        );
        let deleted = Difference::new(Side::bytes("src/new.ts", label(), b"x\n"), absent);
        assert_eq!(
            deleted.patch(),
            "diff --git a/src/new.ts b/src/new.ts\ndeleted file mode 100644\n--- a/src/new.ts\n+++ /dev/null\n\
             @@ -1,1 +0,0 @@\n-x\n"
        );
    }

    /// GIT-3: a renamed file names both paths.
    #[test]
    fn git3_a_renamed_file() {
        let renamed = Difference::new(
            Side::bytes("src/old.ts", label(), b"a\nb\n"),
            Side::bytes("src/new.ts", label(), b"a\nB\n"),
        );
        assert_eq!(
            renamed.patch(),
            "diff --git a/src/old.ts b/src/new.ts\nrename from src/old.ts\nrename to src/new.ts\n\
             --- a/src/old.ts\n+++ b/src/new.ts\n@@ -1,2 +1,2 @@\n a\n-b\n+B\n"
        );
    }

    /// GIT-3: a binary file is one line, as `git diff` without `--binary` writes it.
    #[test]
    fn git3_a_binary_file() {
        let binary = Difference::new(
            Side::bytes("logo.png", label(), b"PNG\0\x01"),
            Side::new("logo.png", label(), Content::Binary),
        );
        assert_eq!(
            binary.patch(),
            "diff --git a/logo.png b/logo.png\nBinary files a/logo.png and b/logo.png differ\n"
        );
        let added = Difference::new(
            Side::new("logo.png", label(), Content::Absent),
            Side::bytes("logo.png", label(), b"PNG\0\x01"),
        );
        assert_eq!(
            added.patch(),
            "diff --git a/logo.png b/logo.png\nnew file mode 100644\n\
             Binary files /dev/null and b/logo.png differ\n"
        );
    }

    /// GIT-3: a very long line is one line of the patch, whole; the one after it is a line of its own.
    #[test]
    fn git3_very_long_lines() {
        let long = |marker: &str| {
            let items: String = (0..4000)
                .map(|ix| format!("{{id:{ix},name:\"item{ix}{marker}\"}},"))
                .collect();
            format!("var bundle=[{items}];\nvar end=1;\n")
        };
        let (old, new) = (long(""), long("x"));
        let patch = patch(&old, &new);
        let lines: Vec<&str> = patch.lines().collect();
        assert_eq!(lines.len(), 3 + 1 + 3);
        assert_eq!(lines[4].len(), old.find('\n').unwrap() + 1);
        assert_eq!(lines[6], " var end=1;");
    }

    /// Bytes that are not UTF-8 are shown with replacement characters, line by line.
    #[test]
    fn git3_bytes_that_are_not_utf8() {
        let side = |bytes: &[u8]| Side::bytes("a.txt", label(), bytes);
        let difference = Difference::new(side(b"caf\xe9\n"), side(b"cafe\n"));
        assert_eq!(
            difference.patch(),
            "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1,1 +1,1 @@\n-caf\u{fffd}\n+cafe\n"
        );
    }
}

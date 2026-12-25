//! Prettier of the project formats before the server does (ED-6, L8, docs/decisions/0209): when the project is trusted and
//! the file is in reach of a package `prettier`, whatever its language is. The [`crate::service`] asks it, with the
//! configuration that is the nearest to the file; `.prettierignore` is respected. Its error is the answer: the file is not
//! formatted by the server in another style instead (`format` of the contract).

use serde_json::json;
use webcyclone_plugin_api::{
    documents::Document,
    errors::ApiError,
    positions::Lines,
    text::{Position, Range, TextEdit},
    values::Value as SettingValue,
};

use crate::{Lsp, PRETTIER_ASKED, checkers::Tool};

/// The setting: the program `node` for the programs of the project; empty means the one of `PATH`.
pub(crate) const NODE: &str = "lsp.node";
/// The settings: when Prettier formats, its package when it is not the nearest one, and which files.
pub const WHEN: &str = "lsp.prettier";
pub const AUTOMATIC: &str = "automatic";
/// Only when a person asks for Prettier by its name.
pub const ON_REQUEST: &str = "on-request";
pub const OFF: &str = "off";
pub const PACKAGE: &str = "lsp.prettier-package";
pub const FILES: &str = "lsp.prettier-files";

const FAILED: &str = "lsp.prettier-failed";
/// Lines of the error output that the user reads.
const ERROR_LINES: usize = 5;
/// A middle part of more lines than this is replaced as a whole: the diff is quadratic.
const MOST_DIFF_LINES: usize = 3_000;

impl Lsp {
    /// The answer of the provider: `None` when Prettier is not for the file. The provider that a person names
    /// ([`PRETTIER_ASKED`]) says why instead.
    pub(crate) async fn prettier(
        &self,
        provider: &str,
        document: Document,
        part: Option<Range>,
    ) -> Result<Option<Vec<TextEdit>>, ApiError> {
        let is_asked = provider == PRETTIER_ASKED;
        let path = &document.path;
        let answer = self.formatted(&document, part, is_asked).await?;
        match answer {
            Ok(edits) => Ok(Some(edits)),
            Err(why) if is_asked => Err(ApiError {
                code: why.code().into(),
                ..failed(path, why.words())
            }),
            // The project says that the file stays as it is: nobody else formats it either.
            Err(NotFor::Ignored) => Ok(Some(Vec::new())),
            Err(_) => Ok(None),
        }
    }

    async fn formatted(
        &self,
        document: &Document,
        part: Option<Range>,
        is_asked: bool,
    ) -> Result<Result<Vec<TextEdit>, NotFor>, ApiError> {
        let path = &document.path;
        // A project that is not trusted runs nothing of its own (SEC-2).
        if !self.host.project.is_trusted() {
            return Ok(Err(NotFor::Untrusted));
        }
        let when = self.text_setting(WHEN);
        let is_wanted = match when.as_deref() {
            Some(OFF) => false,
            Some(ON_REQUEST) => is_asked,
            _ => is_asked || self.is_among(FILES, path),
        };
        if !is_wanted {
            return Ok(Err(NotFor::Unwanted));
        }
        let Some(package) = self.package("prettier", path, Some(PACKAGE)).await else {
            return Ok(Err(NotFor::NoPackage));
        };
        let text = self.host.documents.text(path.clone());
        let text = text.filter(|text| text.version == document.version);
        let text = text.ok_or_else(|| self.stale(path))?.text;
        let question = json!({
            "tool": "prettier", "file": self.absolute(path).await, "text": text, "package": package,
            "range": part.map(|part| units(&text, part)),
        });
        let answer = self.ask_the_service(question).await.inspect_err(|error| {
            self.heard_of(Tool::Prettier, Err(error.message.as_str()));
        })?;
        let refused = answer["error"].as_str();
        // A mistake in the file is not a trouble of Prettier.
        let trouble = refused.filter(|_| answer["code"] != "syntax");
        self.heard_of(Tool::Prettier, trouble.map_or(Ok(&answer), Err));
        if let Some(why) = refused {
            let lines: Vec<&str> = why.lines().take(ERROR_LINES).collect();
            return Err(failed(path, &lines.join("\n")));
        }
        if answer["ignored"] == true {
            return Ok(Err(NotFor::Ignored));
        }
        if answer["unknown"] == true {
            return Ok(Err(NotFor::Unknown));
        }
        let formatted = answer["output"].as_str();
        let formatted = formatted.ok_or_else(|| failed(path, "it said nothing"))?;
        Ok(Ok(match part.filter(|_| answer["whole"] == true) {
            // A language that Prettier formats only as a whole: of its edits the ones of the part are made.
            Some(part) => edits_of_a_part(&text, formatted, part),
            None => edits(&text, formatted),
        }))
    }

    /// Whether a file is of the masks of a setting; without masks every file is.
    pub(crate) fn is_among(&self, key: &str, path: &str) -> bool {
        let masks = match self.host.settings.get(key.into()) {
            Ok(SettingValue::Texts(masks)) => masks,
            _ => Vec::new(),
        };
        let is_one = |mask: &String| crate::Glob::new(mask).matches(path);
        masks.is_empty() || masks.iter().any(is_one)
    }
}

/// Why Prettier does not format a file.
#[derive(Clone, Copy, Debug)]
enum NotFor {
    Untrusted,
    /// The person turned it off.
    Unwanted,
    NoPackage,
    /// `.prettierignore`, `.gitignore`, or a file of `node_modules`.
    Ignored,
    Unknown,
}

impl NotFor {
    /// Whether the file itself is not for Prettier: among many files it is passed over.
    fn code(self) -> &'static str {
        match self {
            Self::Ignored | Self::Unknown => "lsp.prettier-skipped",
            Self::Untrusted | Self::Unwanted | Self::NoPackage => FAILED,
        }
    }

    fn words(self) -> &'static str {
        match self {
            Self::Untrusted => {
                "the project is not trusted, and Prettier is a program of the project"
            }
            Self::Unwanted => "it is turned off in the settings",
            Self::NoPackage => {
                "there is no package prettier in node_modules of the project: npm install --save-dev prettier"
            }
            Self::Ignored => ".prettierignore or .gitignore leaves the file out",
            Self::Unknown => "it does not know files of this kind",
        }
    }
}

/// A part of the text as Prettier wants it (N21): it counts the characters as JavaScript does, and formats the whole
/// statements the part is in.
fn units(text: &str, part: Range) -> [usize; 2] {
    let lines = Lines::new(text);
    let units = |position| {
        let before = &text[..lines.offset(text, position)];
        before.encode_utf16().count()
    };
    [units(part.start), units(part.end)]
}

/// Whether an edit of whole lines changes a line of the part.
fn is_in(edit: Range, part: Range) -> bool {
    let is_new = edit.start == edit.end;
    let ends_after = match is_new {
        true => edit.start.line >= part.start.line,
        false => edit.end > Position::new(part.start.line, 0),
    };
    ends_after && edit.start.line <= part.end.line
}

fn failed(path: &str, reason: &str) -> ApiError {
    ApiError {
        code: FAILED.into(),
        place: format!("plugin lsp, Prettier, {path}"),
        message: format!("Prettier did not format the file: {reason}"),
        expected: "Prettier of the project formats the file".into(),
        fix: "correct the file or the configuration of Prettier; `lsp.node` names the program node"
            .into(),
        source: None,
    }
}

/// Runs of lines: the start and the end of the old ones, then of the new ones.
type Hunk = (usize, usize, usize, usize);

/// The edits that make `formatted` of `text`, line by line: the lines that stay are not touched, so the
/// caret and the view stay where they were.
pub(crate) fn edits(text: &str, formatted: &str) -> Vec<TextEdit> {
    let old: Vec<&str> = text.split_inclusive('\n').collect();
    let new: Vec<&str> = formatted.split_inclusive('\n').collect();
    let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let (old_middle, new_middle) = (
        &old[prefix..old.len() - suffix],
        &new[prefix..new.len() - suffix],
    );
    // In lines of the middle.
    let hunks = if old_middle.len().max(new_middle.len()) > MOST_DIFF_LINES {
        vec![(0, old_middle.len(), 0, new_middle.len())]
    } else {
        hunks(old_middle, new_middle)
    };
    let of_all = |(a, b, c, d): Hunk| (prefix + a, prefix + b, prefix + c, prefix + d);
    edits_of(text, &old, &new, hunks.into_iter().map(of_all))
}

fn edits_of(
    text: &str,
    old: &[&str],
    new: &[&str],
    hunks: impl Iterator<Item = Hunk>,
) -> Vec<TextEdit> {
    let lines = Lines::new(text);
    let offset_of_line = |line: usize| old[..line].iter().map(|line| line.len()).sum::<usize>();
    let edits = hunks.map(|(old_start, old_end, new_start, new_end)| {
        let (start, end) = (offset_of_line(old_start), offset_of_line(old_end));
        TextEdit::new(
            lines.range(text, start..end),
            new[new_start..new_end].concat(),
        )
    });
    edits.collect()
}

/// The edits for the lines of a part. The ones of [`edits`] do only together: a bracket that stayed may be another one than
/// the one it was, and some of them without the others would lose code or write it twice.
fn edits_of_a_part(text: &str, formatted: &str, part: Range) -> Vec<TextEdit> {
    let old: Vec<&str> = text.split_inclusive('\n').collect();
    let new: Vec<&str> = formatted.split_inclusive('\n').collect();
    let mut edits = edits_of(text, &old, &new, parts(&old, &new).into_iter());
    edits.retain(|edit| is_in(edit.range, part));
    edits
}

/// The runs of lines that say the same on both sides, whatever the blanks, the quotes and the separators are, without the
/// ones that did not change: each may be put in the place of the old one alone. Where Prettier writes something else, the
/// lines between the ones that say the same are one run.
fn parts(old: &[&str], new: &[&str]) -> Vec<Hunk> {
    let is_said = |sign: &char| !sign.is_whitespace() && !";,'\"`".contains(*sign);
    let said = |lines: &[&str]| -> Vec<String> {
        let lines = lines.iter();
        lines
            .map(|line| line.chars().filter(is_said).collect())
            .collect()
    };
    let (old_said, new_said) = (said(old), said(new));
    let mut cuts = vec![(0, 0)];
    cuts.extend(same_ends(&old_said, &new_said));
    let (i, j) = cuts[cuts.len() - 1];
    // The same from the end, in the lines that are left.
    let turned = |lines: &[String]| -> Vec<String> {
        let lines = lines.iter().rev();
        lines.map(|line| line.chars().rev().collect()).collect()
    };
    let from_the_end = same_ends(&turned(&old_said[i..]), &turned(&new_said[j..]));
    let from_the_end = from_the_end.into_iter().rev();
    cuts.extend(from_the_end.map(|(a, b)| (old.len() - a, new.len() - b)));
    cuts.push((old.len(), new.len()));
    let runs = cuts.windows(2);
    let runs = runs.map(|cut| (cut[0].0, cut[1].0, cut[0].1, cut[1].1));
    runs.filter(|(a, b, c, d)| old[*a..*b] != new[*c..*d])
        .collect()
}

/// How many lines of each side say the same from the start: every place where both have a line that ends.
fn same_ends(old: &[String], new: &[String]) -> Vec<(usize, usize)> {
    let ends = |lines: &[String]| -> Vec<usize> {
        let lengths = lines.iter().scan(0, |all, line| {
            *all += line.len();
            Some(*all)
        });
        lengths.collect()
    };
    let (old_ends, new_ends) = (ends(old), ends(new));
    let (old_said, new_said) = (old.concat(), new.concat());
    let both = old_said.bytes().zip(new_said.bytes());
    let same = both.take_while(|(a, b)| a == b).count();
    let mut found = Vec::new();
    for (at, end) in old_ends.iter().enumerate() {
        if *end > same {
            break;
        }
        // A line that says nothing goes with the one before.
        if old_ends.get(at + 1) == Some(end) {
            continue;
        }
        let next = new_ends.partition_point(|other| other <= end);
        if next.checked_sub(1).map_or(0, |last| new_ends[last]) == *end {
            found.push((at + 1, next));
        }
    }
    found
}

/// The changed runs of lines, by the longest common subsequence.
fn hunks(old: &[&str], new: &[&str]) -> Vec<Hunk> {
    let (n, m) = (old.len(), new.len());
    // `common[i][j]`: the length of the longest common subsequence of `old[i..]` and `new[j..]`.
    let mut common = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            common[i][j] = match old[i] == new[j] {
                true => common[i + 1][j + 1] + 1,
                false => common[i + 1][j].max(common[i][j + 1]),
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut hunks = Vec::new();
    let mut open: Option<(usize, usize)> = None;
    while i < n || j < m {
        if i < n && j < m && old[i] == new[j] {
            if let Some((old_start, new_start)) = open.take() {
                hunks.push((old_start, i, new_start, j));
            }
            i += 1;
            j += 1;
            continue;
        }
        open.get_or_insert((i, j));
        if j < m && (i == n || common[i][j + 1] >= common[i + 1][j]) {
            j += 1;
        } else {
            i += 1;
        }
    }
    if let Some((old_start, new_start)) = open {
        hunks.push((old_start, n, new_start, m));
    }
    hunks
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the edits make of the text, applied from the end.
    fn apply(text: &str, edits: &[TextEdit]) -> String {
        let mut text = text.to_owned();
        for edit in edits.iter().rev() {
            let lines = Lines::new(&text);
            let start = lines.offset(&text, edit.range.start);
            let end = lines.offset(&text, edit.range.end);
            text.replace_range(start..end, &edit.new_text);
        }
        text
    }

    #[test]
    fn ed6_the_lines_that_stay_are_not_touched() {
        let text = "const a=1\n// 😀 привет\nconst b  =  2\nconst c = 3\n";
        let formatted = "const a = 1;\n// 😀 привет\nconst b = 2;\nconst c = 3;\n";
        let made = edits(text, formatted);
        assert_eq!(apply(text, &made), formatted);
        assert_eq!(made.len(), 2, "{made:?}");
        assert_eq!(made[0].range.start, Position::new(0, 0));
        assert_eq!(made[1].range.start, Position::new(2, 0));
        assert!(edits(formatted, formatted).is_empty());
    }

    /// N21: the part is told in the units of JavaScript: a sign outside of the first plane counts for two.
    #[test]
    fn n21_a_part_is_told_in_the_units_of_javascript() {
        let text = "// 😀 привет\nlet a = 1\n";
        let part = |start: (u32, u32), end: (u32, u32)| {
            let at = |(line, character)| Position::new(line, character);
            let lines = Lines::new(text);
            // The columns of the contract, whatever they count.
            let from = lines.offset(text, at(start));
            let to = lines.offset(text, at(end));
            units(text, lines.range(text, from..to))
        };
        let first = text.find("let").unwrap();
        assert_eq!(text[..first].encode_utf16().count(), 13);
        assert_eq!(part((1, 0), (1, 9)), [13, 22]);
        assert_eq!(part((0, 0), (0, 0)), [0, 0]);
    }

    /// L8: the lines of a part get their own edits out of a longer run, and what is around them stays whole: no line is lost
    /// or said twice, also when the lines do not match one to one.
    #[test]
    fn l8_a_part_of_a_longer_change() {
        let of = |text: &str, formatted: &str, line: u32| {
            let part = Range::new(Position::new(line, 0), Position::new(line, 1));
            apply(text, &edits_of_a_part(text, formatted, part))
        };
        let css = "a{b:c}\nd{e:f}\ng{h:i}\n";
        let formatted = "a {\n  b: c;\n}\n\nd {\n  e: f;\n}\n\ng {\n  h: i;\n}\n";
        assert_eq!(of(css, formatted, 1), "a{b:c}\nd {\n  e: f;\n}\n\ng{h:i}\n");
        assert_eq!(of(css, formatted, 2), "a{b:c}\nd{e:f}\ng {\n  h: i;\n}\n");
        // The bracket of the first line went to the next one: they are one part.
        let (text, formatted) = ("a\n{ b:c }\nd{e:f}\n", "a {\n  b: c;\n}\nd {\n  e: f;\n}\n");
        assert_eq!(of(text, formatted, 0), "a {\n  b: c;\n}\nd{e:f}\n");
        assert_eq!(of(text, formatted, 2), "a\n{ b:c }\nd {\n  e: f;\n}\n");
        // Something else was written in a line: the others are still told apart from both ends.
        let (text, formatted) = ("a:1\nb:#FFF\nc:2\n", "a: 1\nb: #fff\nc: 2\n");
        assert_eq!(of(text, formatted, 0), "a: 1\nb:#FFF\nc:2\n");
        assert_eq!(of(text, formatted, 2), "a:1\nb:#FFF\nc: 2\n");
        assert_eq!(of(text, formatted, 1), "a:1\nb: #fff\nc:2\n");
        // The bracket in a line of its own is the one of the first rule, not of the last one.
        let (text, formatted) = ("a{b:c\n}\nd{e:f}\n", "a {\n  b: c;\n}\nd {\n  e: f;\n}\n");
        assert_eq!(of(text, formatted, 2), "a{b:c\n}\nd {\n  e: f;\n}\n");
        assert_eq!(of(text, formatted, 0), "a {\n  b: c;\n}\nd{e:f}\n");
        for (text, formatted) in [("", "a\n"), ("a", "a\n"), ("\n\na:1", "a: 1\n")] {
            let whole = Range::new(Position::new(0, 0), Position::new(9, 0));
            assert_eq!(
                apply(text, &edits_of_a_part(text, formatted, whole)),
                formatted
            );
        }
    }

    /// L8: of a language that is formatted as a whole the edits of the selected lines are made.
    #[test]
    fn l8_the_edits_of_a_part() {
        let at = |line, character| Position::new(line, character);
        let part = Range::new(at(2, 3), at(4, 0));
        for (start, end, expected) in [
            (0, 2, false),
            (1, 3, true),
            (2, 3, true),
            (4, 5, true),
            (5, 6, false),
            // New lines, before the line.
            (1, 1, false),
            (2, 2, true),
            (4, 4, true),
            (5, 5, false),
        ] {
            let edit = Range::new(at(start, 0), at(end, 0));
            assert_eq!(is_in(edit, part), expected, "{start}..{end}");
        }
    }

    #[test]
    fn ed6_lines_are_added_and_removed() {
        for (text, formatted) in [
            ("a\nb\n", "a\nx\nb\n"),
            ("a\nx\nb\n", "a\nb\n"),
            ("a", "a\n"),
            ("", "a\n"),
            ("a\nb\nc\n", "c\nb\na\n"),
        ] {
            assert_eq!(apply(text, &edits(text, formatted)), formatted, "{text:?}");
        }
    }
}

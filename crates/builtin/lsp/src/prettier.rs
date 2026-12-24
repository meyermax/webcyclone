//! Prettier of the project formats before the server does (ED-6): when the project is trusted and has
//! `node_modules/prettier`. It runs as `node <prettier> --stdin-filepath <file>` through the service
//! `processes`; `node` is the one of `PATH` or the setting `lsp.node`. Its error is the answer: the file is
//! not formatted by the server in another style instead (`format` of the contract).

use serde_json::Value;
use webcyclone_plugin_api::{
    documents::Document,
    errors::ApiError,
    positions::Lines,
    processes::{ProcessCommand, ProcessOutput},
    text::{Range, TextEdit},
    values::Value as SettingValue,
};

use crate::Lsp;

/// The contribution of the process.
pub(crate) const PRETTIER_PROCESS: &str = "lsp.prettier";
/// The setting: the program `node` for Prettier; empty means the one of `PATH`.
pub(crate) const NODE: &str = "lsp.node";
const PACKAGE: &str = "node_modules/prettier/package.json";
/// Lines of the error output that the user reads.
const ERROR_LINES: usize = 5;
/// A middle part of more lines than this is replaced as a whole: the diff is quadratic.
const MOST_DIFF_LINES: usize = 3_000;

impl Lsp {
    pub(crate) async fn prettier(
        &self,
        document: Document,
        part: Option<Range>,
    ) -> Result<Option<Vec<TextEdit>>, ApiError> {
        // A project that is not trusted runs nothing of its own (SEC-2).
        if !self.host.project.is_trusted() {
            return Ok(None);
        }
        let Ok(package) = self.host.documents.read(PACKAGE.into()).await else {
            return Ok(None);
        };
        let Some(program) = bin(&package) else {
            return Ok(None);
        };
        let text = self.host.documents.text(document.path.clone());
        let text = text.filter(|text| text.version == document.version);
        let text = text.ok_or_else(|| self.stale(&document.path))?.text;
        let root = self.host.project.root().await;
        let absolute = |path: &str| match path.starts_with('/') {
            true => path.to_owned(),
            false => format!("{root}/{path}"),
        };
        let node = match self.host.settings.get(NODE.into()) {
            Ok(SettingValue::Text(node)) if !node.trim().is_empty() => node,
            _ => "node".to_owned(),
        };
        let mut arguments = vec![
            absolute(&format!("node_modules/prettier/{program}")),
            "--stdin-filepath".into(),
            absolute(&document.path),
        ];
        arguments.extend(part.map(|part| part_of(&text, part)).into_iter().flatten());
        let command = ProcessCommand::new(node, arguments);
        let processes = &self.host.processes;
        let process = processes.start(PRETTIER_PROCESS.into(), command).await?;
        processes.write(process, text.clone().into_bytes())?;
        processes.close_input(process)?;
        let (mut output, mut errors) = (Vec::new(), Vec::new());
        let code = loop {
            match processes.read(process).await? {
                ProcessOutput::Standard(bytes) => output.extend(bytes),
                ProcessOutput::Error(bytes) => errors.extend(bytes),
                ProcessOutput::Exited(code) => break code,
            }
        };
        if code != Some(0) {
            let errors = String::from_utf8_lossy(&errors);
            let lines: Vec<&str> = errors.lines().take(ERROR_LINES).collect();
            return Err(failed(&document.path, &lines.join("\n"), code));
        }
        let formatted = String::from_utf8(output)
            .map_err(|_| failed(&document.path, "the output is not UTF-8", code))?;
        Ok(Some(edits(&text, &formatted)))
    }
}

/// The arguments that format a part of the text (N21): Prettier counts the characters as JavaScript does, and formats the
/// whole statements the part is in.
fn part_of(text: &str, part: Range) -> [String; 2] {
    let lines = Lines::new(text);
    let units = |position| {
        let before = &text[..lines.offset(text, position)];
        before.encode_utf16().count()
    };
    [
        format!("--range-start={}", units(part.start)),
        format!("--range-end={}", units(part.end)),
    ]
}

/// The script of the package: `bin` is a path or a table with `prettier`.
fn bin(package: &str) -> Option<String> {
    let package: Value = serde_json::from_str(package).ok()?;
    let bin = &package["bin"];
    let path = bin.as_str().or(bin["prettier"].as_str())?;
    let path = path.trim_start_matches("./");
    // Inside of the package.
    (!path.contains("..") && !path.starts_with('/')).then(|| path.to_owned())
}

fn failed(path: &str, reason: &str, code: Option<i32>) -> ApiError {
    let code = code.map_or("killed".to_owned(), |code| format!("exit code {code}"));
    ApiError {
        code: "lsp.prettier-failed".into(),
        place: format!("plugin lsp, Prettier, {path}"),
        message: format!("Prettier did not format the file ({code}): {reason}"),
        expected: "Prettier of the project formats the file".into(),
        fix: "correct the file or the configuration of Prettier; `lsp.node` names the program node"
            .into(),
        source: None,
    }
}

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
    // Hunks: (old start, old end, new start, new end) in lines of the middle.
    let hunks = if old_middle.len().max(new_middle.len()) > MOST_DIFF_LINES {
        vec![(0, old_middle.len(), 0, new_middle.len())]
    } else {
        hunks(old_middle, new_middle)
    };
    let lines = Lines::new(text);
    let offset_of_line = |line: usize| old[..line].iter().map(|line| line.len()).sum::<usize>();
    let edits = hunks
        .into_iter()
        .map(|(old_start, old_end, new_start, new_end)| {
            let start = offset_of_line(prefix + old_start);
            let end = offset_of_line(prefix + old_end);
            TextEdit::new(
                lines.range(text, start..end),
                new_middle[new_start..new_end].concat(),
            )
        });
    edits.collect()
}

/// The changed runs of lines, by the longest common subsequence.
fn hunks(old: &[&str], new: &[&str]) -> Vec<(usize, usize, usize, usize)> {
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
    use webcyclone_plugin_api::text::Position;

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
            part_of(text, lines.range(text, from..to))
        };
        let first = text.find("let").unwrap();
        let units = text[..first].encode_utf16().count();
        assert_eq!(units, 13);
        let expected = [
            format!("--range-start={units}"),
            format!("--range-end={}", units + 9),
        ];
        assert_eq!(part((1, 0), (1, 9)), expected);
        assert_eq!(part((0, 0), (0, 0)), ["--range-start=0", "--range-end=0"]);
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

    #[test]
    fn ed6_the_script_of_prettier_is_inside_of_its_package() {
        assert_eq!(
            bin(r#"{"bin": "./bin/prettier.cjs"}"#).as_deref(),
            Some("bin/prettier.cjs")
        );
        assert_eq!(
            bin(r#"{"bin": {"prettier": "./bin/prettier.cjs"}}"#).as_deref(),
            Some("bin/prettier.cjs")
        );
        assert_eq!(bin(r#"{"bin": "../../evil.js"}"#), None);
        assert_eq!(bin("{}"), None);
    }
}

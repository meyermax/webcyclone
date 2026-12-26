//! What the texts of the scripts say (L25, docs/decisions/0208): which shell a script is for, where a note for ShellCheck
//! goes, what is formatted of a selection, and the page that explains a command.

use std::ops::Range;

use crate::editor::typing::change::{Edit, indentation_at, line_end, line_start, lines_of};

/// The page that explains the words of a command.
const PAGE: &str = "https://explainshell.com/explain?cmd=";
const NOTE: &str = "# shellcheck disable=";

/// The shell ShellCheck is told of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shell {
    /// The script says it itself, or ShellCheck asks for it.
    Own,
    Named(&'static str),
}

/// The shell of a script; `None`: ShellCheck does not know it.
pub fn shell_of(path: &str, text: &str) -> Option<Shell> {
    let first = text.lines().next().unwrap_or_default();
    if let Some(program) = first.strip_prefix("#!") {
        let mut words = program.split(['/', ' ', '\t']);
        let is_another = words.any(|word| ["zsh", "fish", "csh", "tcsh", "pwsh"].contains(&word));
        return (!is_another).then_some(Shell::Own);
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    if name.ends_with(".zsh") || name.starts_with(".z") {
        return None;
    }
    if name.ends_with(".ksh") {
        return Some(Shell::Named("ksh"));
    }
    // The settings of a shell have no first line that says it.
    let is_of_bash = name.starts_with('.') || name.ends_with(".bash") || name.ends_with(".command");
    Some(if is_of_bash {
        Shell::Named("bash")
    } else {
        Shell::Own
    })
}

/// The note that has ShellCheck pass over a code on the line of a place.
pub fn ignored(text: &str, at: usize, code: u64) -> Edit {
    let line = line_start(text, at);
    if let Some(before) = line.checked_sub(1) {
        let above = line_start(text, before)..before;
        let words = text[above.clone()].trim();
        // Nothing after its codes: `# shellcheck disable=SC1 # because`.
        let codes = words.strip_prefix(NOTE);
        if codes.is_some_and(|codes| !codes.contains(char::is_whitespace)) {
            let end = above.start + text[above].trim_end().len();
            return (end..end, format!(",SC{code}"));
        }
    }
    let blanks = indentation_at(text, at);
    // The first line stays the first one.
    if text[line..].starts_with("#!") {
        let end = line_end(text, at);
        return (end..end, format!("\n{NOTE}SC{code}"));
    }
    (line..line, format!("{blanks}{NOTE}SC{code}\n"))
}

/// Whole lines that are formatted alone: what the formatter gets has no indentation in common, and gets it back.
pub struct Part {
    pub range: Range<usize>,
    pub text: String,
    indentation: String,
}

impl Part {
    /// Of the lines that a selection touches; `None`: they cannot be moved without another meaning.
    pub fn of(text: &str, selection: &Range<usize>) -> Option<Self> {
        let range = lines_of(text, selection);
        let lines = &text[range.clone()];
        let filled = lines.lines().filter(|line| !line.trim().is_empty());
        let blanks = filled.map(|line| &line[..line.len() - line.trim_start().len()]);
        let indentation = blanks.min_by_key(|blanks| blanks.len())?;
        let is_common = lines
            .lines()
            .all(|line| line.trim().is_empty() || line.starts_with(indentation));
        // The lines of a document in the script are words.
        if !is_common || !indentation.is_empty() && lines.contains("<<") {
            return None;
        }
        let without = lines
            .lines()
            .map(|line| line.strip_prefix(indentation).unwrap_or(""));
        Some(Self {
            text: without.map(|line| format!("{line}\n")).collect(),
            indentation: indentation.to_owned(),
            range,
        })
    }

    /// The lines after the formatter.
    pub fn with(&self, formatted: &str) -> String {
        let lines = formatted
            .trim_end_matches('\n')
            .split('\n')
            .map(|line| match line {
                "" => String::new(),
                line => format!("{}{line}", self.indentation),
            });
        lines.collect::<Vec<String>>().join("\n")
    }
}

/// The page that explains what is selected, or the command of the line of the caret; `None`: there is none.
pub fn explained(text: &str, selection: &Range<usize>) -> Option<String> {
    let mut range = match selection.is_empty() {
        true => line_start(text, selection.start)..line_end(text, selection.end),
        false => selection.clone(),
    };
    // A command goes on after `\`.
    while selection.is_empty() && text[range.clone()].ends_with('\\') && range.end < text.len() {
        range.end = line_end(text, range.end + 1);
    }
    let words = text[range].replace("\\\n", " ");
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.is_empty() || words.starts_with('#') {
        return None;
    }
    let mut page = PAGE.to_owned();
    for byte in words.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                page.push(char::from(byte));
            }
            byte => page.push_str(&format!("%{byte:02X}")),
        }
    }
    Some(page)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::typing::change::edited;

    /// L25, LG-072: the shell of a script by its first line, then by its name.
    #[test]
    fn l25_lg072_the_shell_of_a_script() {
        for (path, text, expected) in [
            ("a.sh", "#!/bin/sh\n", Some(Shell::Own)),
            ("a.sh", "echo a\n", Some(Shell::Own)),
            ("a.sh", "#!/usr/bin/env zsh\n", None),
            ("a/b.zsh", "", None),
            (".zshrc", "", None),
            ("run", "#!/bin/bash -e\n", Some(Shell::Own)),
            ("home/.bashrc", "", Some(Shell::Named("bash"))),
            (".envrc", "", Some(Shell::Named("bash"))),
            ("a.ksh", "", Some(Shell::Named("ksh"))),
        ] {
            assert_eq!(shell_of(path, text), expected, "{path} {text}");
        }
    }

    /// L25, LG-072: a note over the line, or one more code in the note that is there.
    #[test]
    fn l25_lg072_a_note_for_shellcheck() {
        let with =
            |text: &str, at: &str| edited(text, &[ignored(text, text.find(at).unwrap(), 2086)]);
        assert_eq!(
            with("a\n  echo $b\n", "$b"),
            "a\n  # shellcheck disable=SC2086\n  echo $b\n"
        );
        assert_eq!(
            with("# shellcheck disable=SC1\necho $b", "$b"),
            "# shellcheck disable=SC1,SC2086\necho $b"
        );
        assert_eq!(
            with("#!/bin/x\na", "x"),
            "#!/bin/x\n# shellcheck disable=SC2086\na"
        );
    }

    /// L25, LG-072: a selection is formatted without the indentation it has in common.
    #[test]
    fn l25_lg072_a_part_of_a_script() {
        let text = "if a; then\n    b  c\n\n      d\nfi\n";
        let part = Part::of(text, &(12..text.find("fi").unwrap())).unwrap();
        assert_eq!(part.text, "b  c\n\n  d\n");
        assert_eq!(part.with("b c\n\nd\n"), "    b c\n\n    d");
        assert_eq!(&text[part.range], "    b  c\n\n      d");
        assert!(Part::of("  cat <<A\n  x\nA\n", &(0..9)).is_none());
        assert!(Part::of("\n\n", &(0..1)).is_none());
    }

    /// L25, LG-072: the page has the command, also one of several lines; a comment has none.
    #[test]
    fn l25_lg072_the_page_of_a_command() {
        let page = |text: &str, range: Range<usize>| explained(text, &range);
        assert_eq!(
            page("tar -xzf a.tgz | sort", 3..3).as_deref(),
            Some("https://explainshell.com/explain?cmd=tar%20-xzf%20a.tgz%20%7C%20sort")
        );
        assert_eq!(
            page("a \\\n  b\nc", 0..0).as_deref(),
            Some("https://explainshell.com/explain?cmd=a%20b")
        );
        assert_eq!(
            page("a; b", 3..4).as_deref(),
            Some("https://explainshell.com/explain?cmd=b")
        );
        assert_eq!(page("# a", 0..0), None);
        assert_eq!(page("", 0..0), None);
    }
}

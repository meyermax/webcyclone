//! What a save does with a document before it is written (N22, N23, docs/decisions/0183). Save and Save All put its imports
//! and its format in order and let the linter correct it, if the person wants it, for a limited time (AR-4). Every save, the ones the program makes by
//! itself too, cleans the text: the blanks at the ends of the lines, the empty lines at the end of the file, its last line
//! break. `.editorconfig` is stronger than the settings.

use std::{ops::Range, time::Duration};

use webcyclone_core::{
    SettingsStore,
    api::{settings::Settings as _, values::Value},
    documents::{editorconfig::Properties, text_file::Encoding},
    line_changes,
};

use super::tidy::{self, Parts, Step, Then};
use crate::editor::{
    Editor,
    code_view::{
        settings::{choice, is_on},
        wraps,
    },
    language,
    requests::{Answer, Opened},
    structure::{Kind, Structure},
    tab::Tab,
};

/// How long a save waits for the imports and the format together before it writes what there is (AR-4).
const LIMIT: Duration = Duration::from_secs(2);

/// The settings of Save and Save All; `language::FORMAT_ON_SAVE` is the first of them.
pub const FORMAT_SCOPE: &str = "editor.format-on-save-scope";
pub const WHOLE_FILE: &str = "whole-file";
pub const CHANGED_LINES: &str = "changed-lines";
/// The masks of the files that a save formats; none: all of them.
pub const FORMAT_FILES: &str = "editor.format-on-save-files";
pub const OPTIMIZE_IMPORTS: &str = "editor.optimize-imports-on-save";
/// `eslint --fix` (L7, docs/decisions/0209).
pub const FIX: &str = "editor.fix-on-save";

/// The settings of every save.
pub const STRIP: &str = "editor.strip-trailing-spaces";
pub const NONE: &str = "none";
pub const MODIFIED_LINES: &str = "modified-lines";
pub const ALL_LINES: &str = "all-lines";
/// The blanks before the caret stay: the person is about to go on there.
pub const KEEP_AT_THE_CARET: &str = "editor.keep-spaces-at-caret";
pub const REMOVE_BLANK_LINES: &str = "editor.remove-trailing-blank-lines";
pub const FINAL_NEWLINE: &str = "editor.final-newline";

/// Whether the files `.editorconfig` say anything.
pub const EDITORCONFIG: &str = "editor.editorconfig";

/// Save and Save All: the document is put in order as the settings say, then it is written.
pub(in crate::editor) fn save_as_asked(editor: &mut Editor, id: u64, answer: Option<Answer<()>>) {
    let steps = steps_of(editor, id);
    if steps.is_empty() {
        return crate::editor::save(editor, id, answer);
    }
    let then = Then::Save(answer.into_iter().collect());
    tidy::start(editor, id, steps, then, Some(LIMIT));
}

fn steps_of(editor: &Editor, id: u64) -> Vec<Step> {
    let (Some(link), Some(tab)) = (&editor.link, editor.tab(id)) else {
        return Vec::new();
    };
    let is_modified = tab.is_modified() || *tab.edit.text != *tab.saved;
    if !is_modified || tab.conflict.is_some() {
        return Vec::new();
    }
    let settings = &link.settings;
    let mut steps = Vec::new();
    if is_on(settings, OPTIMIZE_IMPORTS) {
        steps.push(Step::Imports);
    }
    // Before the format: Prettier has the last word about what ESLint wrote.
    if is_on(settings, FIX) {
        steps.push(Step::Fixes);
    }
    let is_of_the_files = match settings.get(FORMAT_FILES.into()) {
        Ok(Value::Texts(masks)) if !masks.is_empty() => wraps::is_among(&masks, &tab.name),
        _ => true,
    };
    if is_on(settings, language::FORMAT_ON_SAVE) && is_of_the_files {
        let changed = choice(settings, FORMAT_SCOPE) == CHANGED_LINES;
        steps.push(Step::Format(if changed {
            Parts::Changed
        } else {
            Parts::Whole
        }));
    }
    steps
}

/// Every save cleans the text of the document first.
pub(in crate::editor) fn clean(editor: &mut Editor, id: u64) {
    let id = editor.parts.splits.document_of(id);
    let edits = cleaning(editor, id);
    if edits.is_empty() {
        return;
    }
    if let Some(tab) = editor.tab_mut(id) {
        tidy::make(tab, &edits);
        editor.touched();
    }
}

/// The edits that clean the text of a document; none when the file has it already.
pub(super) fn cleaning(editor: &Editor, id: u64) -> Vec<Edit> {
    let (Some(link), Some(tab)) = (&editor.link, editor.tab(id)) else {
        return Vec::new();
    };
    if *tab.edit.text == *tab.saved || tab.conflict.is_some() || tab.is_composing() {
        return Vec::new();
    }
    let carets = tab.edit.carets().into_iter().map(|caret| caret.focus);
    let wanted = Wanted::of(&link.settings, tab.parts.source.properties, &tab.language);
    wanted.edits(&tab.language, &tab.saved, &tab.edit.text, carets.collect())
}

/// `.editorconfig` says nothing when the person does not want it.
pub(in crate::editor) fn opened(editor: &Editor, opened: &mut Opened) -> Properties {
    let link = editor.link.as_ref();
    if link.is_some_and(|link| !is_on(&link.settings, EDITORCONFIG)) {
        opened.indents.properties = Properties::default();
        opened.end_of_line = None;
    }
    let properties = opened.indents.properties;
    let file = &mut opened.read.file;
    // A file with a text keeps the encoding it has, as it keeps its line breaks.
    if let (true, Some(charset)) = (file.text.is_empty(), properties.charset)
        && file.encoding == Encoding::Utf8
    {
        file.encoding = charset;
    }
    properties
}

type Edit = (Range<usize>, String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Strip {
    None,
    Modified,
    All,
}

/// What a save cleans.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Wanted {
    strip: Strip,
    keeps_at_the_caret: bool,
    removes_blank_lines: bool,
    final_newline: bool,
}

impl Wanted {
    fn of(settings: &SettingsStore, properties: Properties, language: &str) -> Self {
        let strip = match properties.trim_trailing_whitespace {
            Some(true) => Strip::All,
            Some(false) => Strip::None,
            // Two spaces at the end of a line are a line break of Markdown.
            None if language == "markdown" => Strip::None,
            None => match choice(settings, STRIP).as_str() {
                ALL_LINES => Strip::All,
                MODIFIED_LINES => Strip::Modified,
                _ => Strip::None,
            },
        };
        let final_newline = properties.insert_final_newline;
        Self {
            strip,
            keeps_at_the_caret: is_on(settings, KEEP_AT_THE_CARET),
            removes_blank_lines: is_on(settings, REMOVE_BLANK_LINES),
            final_newline: final_newline.unwrap_or_else(|| is_on(settings, FINAL_NEWLINE)),
        }
    }

    /// The edits of a text, in their order. `saved`: the text of the file.
    fn edits(self, language: &str, saved: &str, text: &str, carets: Vec<usize>) -> Vec<Edit> {
        let mut edits = Vec::new();
        // The end of the file first: its empty lines are not cleaned one by one.
        let blank = match self.removes_blank_lines {
            true => self.blank_lines(text, &carets),
            false => text.len()..text.len(),
        };
        if self.strip != Strip::None {
            let modified = (self.strip == Strip::Modified).then(|| modified_lines(saved, text));
            let mut structure = None;
            let mut at = 0;
            for (number, line) in text.split_inclusive('\n').enumerate() {
                let start = at;
                at += line.len();
                if start >= blank.start && !blank.is_empty() {
                    break;
                }
                let line = line.strip_suffix('\n').unwrap_or(line);
                let kept = line.trim_end_matches([' ', '\t', '\u{c}', '\u{b}']).len();
                let blanks = start + kept..start + line.len();
                if blanks.is_empty() || modified.as_ref().is_some_and(|lines| !is_in(lines, number))
                {
                    continue;
                }
                let is_the_line = |caret: &usize| (start..=blanks.end).contains(caret);
                if self.keeps_at_the_caret && carets.iter().any(is_the_line) {
                    continue;
                }
                // The blanks of a string of several lines are its text.
                let structure = structure.get_or_insert_with(|| Structure::of(language, text));
                let around = structure.around(&blanks);
                let kind = around.map(|node| structure.nodes()[node].kind);
                if !matches!(kind, Some(Kind::Template | Kind::String)) {
                    edits.push((blanks, String::new()));
                }
            }
        }
        let rest = &text[..blank.start];
        let needs_a_newline = self.final_newline && !rest.is_empty() && !rest.ends_with('\n');
        match (blank.is_empty(), needs_a_newline) {
            (true, false) => {}
            (_, needs) => {
                let new = if needs { "\n" } else { "" };
                // Behind the blanks that go from the last line.
                edits.push((blank, new.to_owned()));
            }
        }
        edits
    }

    /// The empty lines at the end of a text, without the line break of the last line that has something.
    fn blank_lines(self, text: &str, carets: &[usize]) -> Range<usize> {
        let whole = text.trim_end_matches([' ', '\t', '\n']);
        let line_end = text[whole.len()..].find('\n');
        let mut start = line_end.map_or(text.len(), |at| whole.len() + at + 1);
        if whole.is_empty() {
            start = 0;
        }
        if self.keeps_at_the_caret {
            // The line of the caret stays, with the ones above it.
            let lowest = carets.iter().max().copied().unwrap_or_default();
            if lowest >= start {
                let end = text[lowest..].find('\n');
                start = end.map_or(text.len(), |at| lowest + at + 1);
            }
        }
        start..text.len()
    }
}

/// The lines that the text has and the file does not.
fn modified_lines(saved: &str, text: &str) -> Vec<Range<usize>> {
    if saved.len().max(text.len()) > line_changes::LARGEST {
        return Vec::new();
    }
    let groups = line_changes::compare(saved, text).into_iter();
    groups.map(|group| group.new).collect()
}

fn is_in(lines: &[Range<usize>], line: usize) -> bool {
    let after = lines.partition_point(|lines| lines.end <= line);
    lines.get(after).is_some_and(|lines| lines.start <= line)
}

/// What the part keeps of a tab that opens.
pub(in crate::editor) fn remember(tab: &mut Tab, properties: Properties) {
    tab.parts.source.properties = properties;
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Wanted = Wanted {
        strip: Strip::All,
        keeps_at_the_caret: false,
        removes_blank_lines: false,
        final_newline: false,
    };

    /// The text after the edits; `|` is the caret.
    fn cleaned(wanted: Wanted, language: &str, saved: &str, marked: &str) -> String {
        let carets = marked.find('|').into_iter().collect();
        let mut text = marked.replacen('|', "", 1);
        for (range, new) in wanted
            .edits(language, saved, &text, carets)
            .into_iter()
            .rev()
        {
            text.replace_range(range, &new);
        }
        text
    }

    /// N23: the blanks at the ends of all the lines go, or of the lines that are not in the file; the line of the caret
    /// keeps its own.
    #[test]
    fn n23_the_blanks_at_the_ends_of_the_lines_go() {
        let text = "a  \n\tb\t \n  \nд ";
        assert_eq!(cleaned(ALL, "plaintext", "", text), "a\n\tb\n\nд");
        let modified = Wanted {
            strip: Strip::Modified,
            ..ALL
        };
        let saved = "a  \nb \nc  \n";
        let after = cleaned(modified, "plaintext", saved, "a  \nB  \nnew \nc  \n");
        assert_eq!(after, "a  \nB\nnew\nc  \n");
        let keeps = Wanted {
            keeps_at_the_caret: true,
            ..ALL
        };
        let after = cleaned(keeps, "plaintext", "", "a  \n  |  \nc  \n");
        assert_eq!(after, "a\n    \nc\n");
        let nothing = Wanted {
            strip: Strip::None,
            ..ALL
        };
        assert_eq!(cleaned(nothing, "plaintext", "", text), text);
    }

    /// N23: the blanks in a string of several lines are its text; the ones of the code in it and of a comment are not.
    #[test]
    fn n23_the_blanks_of_a_string_stay() {
        let text = "let a = `x  \ny ${b  \n} z  \n`;  \n/* c  \n*/  \n";
        let after = "let a = `x  \ny ${b\n} z  \n`;\n/* c\n*/\n";
        assert_eq!(cleaned(ALL, "typescript", "", text), after);
    }

    /// N23: the empty lines at the end go and the last line gets its line break; not the ones up to the caret.
    #[test]
    fn n23_the_end_of_the_file_is_cleaned() {
        let ends = Wanted {
            removes_blank_lines: true,
            final_newline: true,
            strip: Strip::None,
            ..ALL
        };
        for (text, expected) in [
            ("a\n\n  \n\n", "a\n"),
            ("a", "a\n"),
            ("a\n", "a\n"),
            ("a  ", "a  \n"),
            ("", ""),
            ("\n\n", ""),
        ] {
            assert_eq!(cleaned(ends, "plaintext", "", text), expected, "{text:?}");
        }
        let only_newline = Wanted {
            removes_blank_lines: false,
            ..ends
        };
        assert_eq!(cleaned(only_newline, "plaintext", "", "a\n\n"), "a\n\n");
        assert_eq!(cleaned(only_newline, "plaintext", "", "a\n b"), "a\n b\n");
        let keeps = Wanted {
            keeps_at_the_caret: true,
            ..ends
        };
        let after = cleaned(keeps, "plaintext", "", "a\n\n |\n\n");
        assert_eq!(after, "a\n\n \n");
        assert_eq!(cleaned(keeps, "plaintext", "", "|a\n\n\n"), "a\n");
        let both = Wanted {
            strip: Strip::All,
            ..ends
        };
        assert_eq!(cleaned(both, "plaintext", "", "a  \nb  \n \n "), "a\nb\n");
        assert_eq!(cleaned(both, "plaintext", "", "a  "), "a\n");
    }
}

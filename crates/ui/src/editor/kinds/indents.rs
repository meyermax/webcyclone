//! The indentation of a file (E52, ED-52, ED-154, docs/decisions/0177): the one its text has already, found from its
//! lines; the indents turned into spaces or tabs; the lines indented anew by the brackets around them (Auto-Indent
//! Lines). Everything here gives edits of the text in bytes, which the editor makes as one step of undo.

use std::ops::Range;

use webcyclone_core::{api::documents::Indentation, documents::editorconfig::Properties};

/// Edits of a text: ranges of the text before, in their order, which do not overlap.
pub type Edits = Vec<(Range<usize>, String)>;

/// What a file says about its indentation; the settings say the rest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Said {
    /// Of `.editorconfig`, the strongest.
    pub properties: Properties,
    /// Of the text itself ([`detect`]).
    pub detected: Option<Indentation>,
}

impl Said {
    /// The indentation of the file. `by_default`: the one of the settings, which also says how wide a tab of a text is
    /// shown; `detects`: whether the settings let the text say it.
    pub fn with(self, by_default: Indentation, detects: bool) -> Indentation {
        let default = match self.detected.filter(|_| detects) {
            Some(Indentation { tabs: true, .. }) => Indentation {
                tabs: true,
                ..by_default
            },
            Some(spaces) => spaces,
            None => by_default,
        };
        self.properties.indent(default).indentation
    }
}

/// How many lines say how a file is indented.
const LOOKED_AT: usize = 1000;
/// The widest level of spaces that is taken for one.
const WIDEST: usize = 8;

/// The blanks a line begins with.
fn blanks(line: &str) -> &str {
    let text = line.trim_start_matches([' ', '\t']);
    &line[..line.len() - text.len()]
}

/// How many columns the blanks take: a tab goes to the next stop.
fn columns(blanks: &str, tab: usize) -> usize {
    blanks.bytes().fold(0, |at, byte| match byte {
        b'\t' => at + tab - at % tab,
        _ => at + 1,
    })
}

/// The blanks that take `columns` columns.
fn blanks_of(columns: usize, indentation: Indentation) -> String {
    let size = indentation.size.max(1) as usize;
    match indentation.tabs {
        true => "\t".repeat(columns / size) + &" ".repeat(columns % size),
        false => " ".repeat(columns),
    }
}

/// The indentation the text has: tabs when more lines begin with one than with spaces, else the step between a line and
/// a deeper one that is met most often. `None` when no line says it. `size`: how wide a tab is shown, which a text
/// indented by tabs does not say.
pub fn detect(text: &str, size: u32) -> Option<Indentation> {
    let (mut tabs, mut spaces) = (0_usize, 0_usize);
    let mut steps = [0_usize; WIDEST + 1];
    let mut before = 0;
    for line in text.lines().take(LOOKED_AT) {
        let blanks = blanks(line);
        let rest = &line[blanks.len()..];
        // The lines inside of a comment stand one column off.
        if rest.is_empty() || rest.starts_with('*') {
            continue;
        }
        if blanks.starts_with('\t') {
            tabs += 1;
            continue;
        }
        let width = blanks.len();
        if width > 0 {
            spaces += 1;
        }
        let step = width.saturating_sub(before);
        if (2..=WIDEST).contains(&step) {
            steps[step] += 1;
        }
        before = width;
    }
    if tabs > spaces {
        return Some(Indentation { size, tabs: true });
    }
    // Of two steps met as often the smaller one: the wider may be two levels at once.
    let (step, met) = steps
        .iter()
        .enumerate()
        .rev()
        .max_by_key(|(_, met)| **met)?;
    (*met > 0).then_some(Indentation {
        size: step as u32,
        tabs: false,
    })
}

/// The starts of the lines that `selected` touches, with the lines without their breaks. A selection that ends at the
/// start of a line does not touch it.
fn lines_of<'a>(text: &'a str, selected: &Range<usize>) -> impl Iterator<Item = (usize, &'a str)> {
    let start = text[..selected.start].rfind('\n').map_or(0, |at| at + 1);
    let last = match selected.end > selected.start && text[..selected.end].ends_with('\n') {
        true => selected.end - 1,
        false => selected.end,
    };
    let end = text[last..].find('\n').map_or(text.len(), |at| last + at);
    let mut at = start;
    text[start..end].split('\n').map(move |line| {
        let here = at;
        at += line.len() + 1;
        (here, line.strip_suffix('\r').unwrap_or(line))
    })
}

/// Puts other blanks before the lines where they are not the wanted ones.
fn blanks_edit(at: usize, line: &str, wanted: String) -> Option<(Range<usize>, String)> {
    let now = blanks(line);
    (now != wanted).then(|| (at..at + now.len(), wanted))
}

/// To Spaces and To Tabs of Convert Indents: the blanks before the lines of `selected`, as wide as they were.
pub fn convert(text: &str, selected: &Range<usize>, to: Indentation) -> Edits {
    let size = to.size.max(1) as usize;
    lines_of(text, selected)
        .filter_map(|(at, line)| {
            let wanted = blanks_of(columns(blanks(line), size), to);
            blanks_edit(at, line, wanted)
        })
        .collect()
}

/// What the end of a line is inside of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Inside {
    #[default]
    Code,
    /// `/* … */`
    Comment,
    /// `` `…` ``: its lines are data.
    Template,
}

/// The brackets that are open, each with the columns of the line that opened it.
#[derive(Debug, Default)]
struct Brackets {
    open: Vec<usize>,
    inside: Inside,
}

impl Brackets {
    /// Reads a line that stands at `column`.
    fn read(&mut self, line: &str, column: usize) {
        let mut chars = line.char_indices().peekable();
        let mut quote = None;
        while let Some((at, char)) = chars.next() {
            let next = chars.peek().map(|(_, next)| *next);
            match (self.inside, quote) {
                (Inside::Comment, _) => {
                    if (char, next) == ('*', Some('/')) {
                        chars.next();
                        self.inside = Inside::Code;
                    }
                }
                (Inside::Template, _) => match char {
                    '\\' => {
                        chars.next();
                    }
                    '`' => self.inside = Inside::Code,
                    _ => {}
                },
                (Inside::Code, Some(end)) => match char {
                    '\\' => {
                        chars.next();
                    }
                    char if char == end => quote = None,
                    _ => {}
                },
                (Inside::Code, None) => match char {
                    '"' | '\'' => quote = Some(char),
                    '`' => self.inside = Inside::Template,
                    '/' if next == Some('*') => {
                        chars.next();
                        self.inside = Inside::Comment;
                    }
                    '/' if line[at..].starts_with("//") => return,
                    '(' | '[' | '{' => self.open.push(column),
                    ')' | ']' | '}' => {
                        self.open.pop();
                    }
                    _ => {}
                },
            }
        }
    }

    /// Where a line that begins with `closed` closing brackets stands, by the ones that are open before it; `outside`
    /// when none is.
    fn column_of(&self, closed: usize, outside: usize, size: usize) -> usize {
        match closed {
            0 => self.open.last().map_or(outside, |column| column + size),
            closed => {
                let opened = self.open.len().checked_sub(closed);
                let opened = opened.and_then(|at| self.open.get(at));
                opened.copied().unwrap_or(outside.saturating_sub(size))
            }
        }
    }
}

/// How many closing brackets a line begins with.
fn closed_first(code: &str) -> usize {
    code.chars()
        .take_while(|char| matches!(char, ')' | ']' | '}'))
        .count()
}

/// Whether the brackets of a language say how its lines are indented.
fn has_brackets(language: &str) -> bool {
    matches!(
        language,
        "typescript"
            | "typescriptreact"
            | "javascript"
            | "javascriptreact"
            | "json"
            | "jsonc"
            | "css"
            | "scss"
            | "less"
            | "postcss"
    )
}

/// Auto-Indent Lines: the lines of `selected` stand where the brackets around them say, counted from the line before the
/// first one; a line that goes on with a call of the one before (`.then(…)`) one level deeper. The lines of a template
/// and of a comment stay as they are. In a language without brackets a line stands as the one before it.
pub fn auto_indent(
    text: &str,
    selected: &Range<usize>,
    indentation: Indentation,
    language: &str,
) -> Edits {
    let size = indentation.size.max(1) as usize;
    let by_brackets = has_brackets(language);
    let mut brackets = Brackets::default();
    // The line before the first one that is not empty: what it opens and where it stands.
    let start = text[..selected.start].rfind('\n').map_or(0, |at| at + 1);
    let before = text[..start].lines().rev();
    let before = before.into_iter().find(|line| !line.trim().is_empty());
    let mut outside = 0;
    // The calls that go on from line to line: how many brackets are open around them, and where they stand. The body of
    // a callback is deeper, so the calls after it stand where the ones before it do.
    let mut chains: Vec<(usize, usize)> = Vec::new();
    if let Some(line) = before {
        outside = columns(blanks(line), size);
        let code = line.trim();
        if by_brackets {
            brackets.read(code, outside);
        }
        if code.starts_with('.') {
            chains.push((0, outside));
            outside = outside.saturating_sub(size);
        }
    }
    let mut edits = Edits::new();
    for (at, line) in lines_of(text, selected) {
        let code = line.trim();
        if brackets.inside != Inside::Code {
            brackets.read(code, columns(blanks(line), size));
            continue;
        }
        if code.is_empty() {
            edits.extend(blanks_edit(at, line, String::new()));
            continue;
        }
        if !by_brackets {
            edits.extend(blanks_edit(at, line, blanks_of(outside, indentation)));
            continue;
        }
        let closed = closed_first(code);
        let depth = brackets.open.len().saturating_sub(closed);
        chains.retain(|(around, _)| *around <= depth);
        let chain = chains.last().filter(|(around, _)| *around == depth);
        let chain = chain.map(|(_, column)| *column);
        let own = brackets.column_of(closed, outside, size);
        let goes_on = code.starts_with('.') && !code.starts_with("..");
        let column = match (goes_on, chain) {
            (true, Some(column)) => column,
            (true, None) => {
                chains.push((depth, own + size));
                own + size
            }
            (false, _) => own,
        };
        // A line of its own ends the calls; one that closes a bracket of theirs does not.
        if !goes_on && closed == 0 && chain.is_some() {
            chains.pop();
        }
        brackets.read(code, column);
        if brackets.open.is_empty() && chains.is_empty() {
            outside = column;
        }
        edits.extend(blanks_edit(at, line, blanks_of(column, indentation)));
    }
    edits
}

#[cfg(test)]
mod tests {
    use super::*;
    use webcyclone_core::documents::editorconfig::IndentSize;

    const fn spaces(size: u32) -> Indentation {
        Indentation { size, tabs: false }
    }

    const fn tabs(size: u32) -> Indentation {
        Indentation { size, tabs: true }
    }

    fn applied(text: &str, edits: &Edits) -> String {
        let mut text = text.to_owned();
        for (range, new) in edits.iter().rev() {
            text.replace_range(range.clone(), new);
        }
        text
    }

    #[test]
    fn e52_the_indentation_is_the_one_the_text_has() {
        let two = "a {\n  b {\n    c\n  }\n}\n";
        assert_eq!(detect(two, 4), Some(spaces(2)));
        let four = "a {\n    b\n    c {\n        d\n    }\n}\n";
        assert_eq!(detect(four, 2), Some(spaces(4)));
        assert_eq!(detect("a {\n\tb\n\t\tc\n}\n", 8), Some(tabs(8)));
        // Nothing says it.
        assert_eq!(detect("", 4), None);
        assert_eq!(detect("a\nb\n", 4), None);
        // The stars of a comment stand one column off, an empty line says nothing.
        let comment = "/**\n * a\n */\nf {\n   \n  b\n}\n";
        assert_eq!(detect(comment, 4), Some(spaces(2)));
        // They are not lines with spaces either, in a text by tabs.
        let comment = "/**\n * a\n * b\n */\nf {\n\tb\n}\n";
        assert_eq!(detect(comment, 4), Some(tabs(4)));
        // One line two levels deeper does not win over the usual step, nor over as many of the smaller one.
        assert_eq!(detect("a\n    b\nc\n  d\n", 4), Some(spaces(2)));
        // More lines with spaces than with tabs.
        assert_eq!(detect("a\n  b\nc\n  d\n\te\n", 4), Some(spaces(2)));
    }

    #[test]
    fn e52_the_file_says_its_indentation_before_the_settings() {
        let of_the_settings = tabs(8);
        let said = |properties, detected| Said {
            properties,
            detected,
        };
        let nothing = Properties::default();
        assert_eq!(
            said(nothing, None).with(of_the_settings, true),
            of_the_settings
        );
        let text = said(nothing, Some(spaces(2)));
        assert_eq!(text.with(of_the_settings, true), spaces(2));
        assert_eq!(text.with(of_the_settings, false), of_the_settings);
        // How wide a tab is the text does not say.
        let by_tabs = said(nothing, Some(tabs(4)));
        assert_eq!(by_tabs.with(spaces(3), true), tabs(3));
        // `.editorconfig` says a part, the text the rest.
        let config = Properties {
            indent_size: Some(IndentSize::Columns(6)),
            ..nothing
        };
        assert_eq!(
            said(config, Some(spaces(2))).with(of_the_settings, true),
            spaces(6)
        );
    }

    #[test]
    fn e52_a_long_text_is_looked_at_from_its_start() {
        let mut text = "a {\n  b\n}\n".to_owned();
        text.push_str(&"x\n".repeat(LOOKED_AT));
        text.push_str(&"y {\n        z\n}\n".repeat(50));
        assert_eq!(detect(&text, 4), Some(spaces(2)));
    }

    #[test]
    fn e52_indents_turn_into_tabs_and_back() {
        let text = "a\n    b\n      c\n\td  e\n";
        let all = 0..text.len();
        let with_tabs = applied(text, &convert(text, &all, tabs(4)));
        assert_eq!(with_tabs, "a\n\tb\n\t  c\n\td  e\n");
        let all = 0..with_tabs.len();
        let back = applied(&with_tabs, &convert(&with_tabs, &all, spaces(4)));
        assert_eq!(back, "a\n    b\n      c\n    d  e\n");
        // Only the lines of the selection; one it ends at the start of is not among them.
        let text = "\ta\n\tb\n\tc\n";
        let second = 4..6;
        let edits = convert(text, &second, spaces(2));
        assert_eq!(applied(text, &edits), "\ta\n  b\n\tc\n");
        // A caret is in its line.
        assert_eq!(convert(text, &(7..7), spaces(2)), [(6..7, "  ".into())]);
        // The break of the line stays.
        assert_eq!(
            convert("\ta\r\n", &(0..2), spaces(2)),
            [(0..1, "  ".into())]
        );
    }

    fn indented(text: &str, language: &str) -> String {
        let edits = auto_indent(text, &(0..text.len()), spaces(2), language);
        applied(text, &edits)
    }

    #[test]
    fn e52_lines_are_indented_by_the_brackets_around_them() {
        let text = "function a() {\nif (b) {\nc([\n1,\n]);\n      } else {\nd({\ne: 1,\n});\n}\n   \n}\nf();\n";
        let expected = "function a() {\n  if (b) {\n    c([\n      1,\n    ]);\n  } else {\n    d({\n      e: 1,\n    });\n  }\n\n}\nf();\n";
        assert_eq!(indented(text, "typescript"), expected);
        // What is right stays: there is nothing to undo.
        assert!(auto_indent(expected, &(0..expected.len()), spaces(2), "typescript").is_empty());
    }

    #[test]
    fn e52_brackets_in_strings_and_comments_open_nothing() {
        let text = "a('{', \"[\", `(`); // {\n/* { */ b();\nc('\\'{');\n";
        assert_eq!(indented(text, "javascript"), text);
        // The lines of a template and of a comment are not touched.
        let text = "a(`\nx {\n    y\n`);\n/*\n   z\n*/\nb();\n";
        assert_eq!(indented(text, "javascript"), text);
    }

    #[test]
    fn e52_a_line_that_goes_on_with_a_call_is_deeper() {
        let text = "a()\n.b()\n.c(() => {\nd();\n})\n.e();\nf(\n...g,\n);\n";
        let expected = "a()\n  .b()\n  .c(() => {\n    d();\n  })\n  .e();\nf(\n  ...g,\n);\n";
        assert_eq!(indented(text, "typescript"), expected);
    }

    #[test]
    fn e52_the_line_before_the_selection_says_where_it_stands() {
        let text = "  a {\n\nb\nc\n}\n";
        let at = text.find('b').unwrap();
        let edits = auto_indent(text, &(at..at), spaces(2), "typescript");
        assert_eq!(applied(text, &edits), "  a {\n\n    b\nc\n}\n");
        // A bracket that closes what the selection does not show stands one level out.
        let text = "    a\n}\n";
        let at = text.find('}').unwrap();
        let edits = auto_indent(text, &(at..at), spaces(2), "typescript");
        assert_eq!(applied(text, &edits), "    a\n  }\n");
        // Without brackets a line stands as the one before it, and tabs are made of columns.
        let text = "\ta {\nb\n";
        let edits = auto_indent(text, &(5..5), tabs(4), "markdown");
        assert_eq!(applied(text, &edits), "\ta {\n\tb\n");
    }
}

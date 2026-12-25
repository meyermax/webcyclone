//! Surround With and Unwrap or Remove (E28, docs/decisions/0178): the lines of a selection, or the statement of the caret, go
//! into an `if`, a loop, a `try`, a function; an expression goes between brackets; elements go into a tag. Unwrap takes what
//! is around the caret away and keeps what is inside.

use std::ops::Range;

use rune::Caret;

use super::{
    change::{Change, indentation, indentation_at, line_end, line_start, lines_of, range_of},
    pieces::{CONTROL, Shifted, levels_of, whole_lines},
};
use crate::editor::{
    data::markup::is_markup,
    structure::{Context, Kind, Separated, Structure, TokenKind},
};

/// What goes around a piece of the code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrap {
    If,
    IfElse,
    While,
    DoWhile,
    For,
    TryCatch,
    TryFinally,
    TryCatchFinally,
    Function,
    Block,
    Parentheses,
    Not,
    Brackets,
    Braces,
    Tag,
}

/// Around statements, as the reference lists them.
const STATEMENTS: [Wrap; 10] = [
    Wrap::If,
    Wrap::IfElse,
    Wrap::While,
    Wrap::DoWhile,
    Wrap::For,
    Wrap::TryCatch,
    Wrap::TryFinally,
    Wrap::TryCatchFinally,
    Wrap::Function,
    Wrap::Block,
];
const EXPRESSIONS: [Wrap; 4] = [Wrap::Parentheses, Wrap::Not, Wrap::Brackets, Wrap::Braces];

impl Wrap {
    /// The code it is, which is its name in the list.
    pub fn code(self) -> &'static str {
        match self {
            Self::If => "if",
            Self::IfElse => "if / else",
            Self::While => "while",
            Self::DoWhile => "do / while",
            Self::For => "for",
            Self::TryCatch => "try / catch",
            Self::TryFinally => "try / finally",
            Self::TryCatchFinally => "try / catch / finally",
            Self::Function => "function",
            Self::Block => "{ }",
            Self::Parentheses => "(…)",
            Self::Not => "!(…)",
            Self::Brackets => "[…]",
            Self::Braces => "{…}",
            Self::Tag => "<tag></tag>",
        }
    }

    /// What is before the lines, with the caret at the end of its first part, and what is after them, where the second
    /// caret is. `\n` before `\t` is a line of the block that is for the person.
    fn lines(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::If => ("if (", ") {", "}"),
            Self::IfElse => ("if (", ") {", "} else {\n\t\n}"),
            Self::While => ("while (", ") {", "}"),
            Self::DoWhile => ("", "do {", "} while (‸);"),
            Self::For => ("for (", ") {", "}"),
            Self::TryCatch => ("", "try {", "} catch (e) {\n\t‸\n}"),
            Self::TryFinally => ("", "try {", "} finally {\n\t‸\n}"),
            Self::TryCatchFinally => ("", "try {", "} catch (e) {\n\t‸\n} finally {\n\t\n}"),
            Self::Function => ("function ", "() {", "}"),
            Self::Tag => ("<", ">", "</‸>"),
            _ => ("", "{", "}"),
        }
    }
}

/// What is surrounded.
enum Target {
    /// Whole lines.
    Lines(Range<usize>),
    /// A piece of a line.
    Piece(Range<usize>),
}

fn target(structure: &Structure, text: &str, caret: &Caret) -> Option<Target> {
    let range = range_of(caret);
    if range.is_empty() {
        let line = line_start(text, range.start)..line_end(text, range.start);
        if text[line.clone()].trim().is_empty() {
            return None;
        }
        let content = line.start + indentation(&text[line.clone()]).len();
        let levels = levels_of(structure, text, content);
        let mut around = levels
            .iter()
            .filter(|level| level.separated != Separated::ByCommas);
        let part = around.find_map(|level| whole_lines(text, &level.parts[level.at]));
        return Some(Target::Lines(part.unwrap_or(line)));
    }
    let words = &text[range.clone()];
    let start = range.start + words.len() - words.trim_start().len();
    let end = start + words.trim().len();
    if start == end {
        return None;
    }
    let lines = lines_of(text, &(start..end));
    let is_whole = text[lines.start..start].trim().is_empty()
        && text[end..lines.end]
            .trim()
            .trim_start_matches(';')
            .is_empty();
    // `a` alone on its line among the arguments is no statement.
    let levels = levels_of(structure, text, start);
    let is_in_a_list = levels
        .first()
        .is_some_and(|level| level.separated == Separated::ByCommas);
    Some(match is_whole && !is_in_a_list {
        true => Target::Lines(lines),
        false => Target::Piece(start..end),
    })
}

fn is_script(language: &str) -> bool {
    matches!(
        language,
        "typescript" | "typescriptreact" | "javascript" | "javascriptreact"
    )
}

/// What the piece at the caret may be surrounded with.
pub fn wraps(text: &str, caret: &Caret, language: &str) -> Vec<Wrap> {
    let structure = Structure::of(language, text);
    let Some(target) = target(&structure, text, caret) else {
        return Vec::new();
    };
    let (Target::Lines(range) | Target::Piece(range)) = &target;
    let start = range.start + indentation(&text[range.clone()]).len();
    let is_markup = structure.context_at(start) == Context::Text;
    let is_code = is_script(structure.language_at(start));
    let language = structure.language_at(start);
    let has_elements =
        is_markup(language) || matches!(language, "typescriptreact" | "javascriptreact");
    match target {
        _ if is_markup && has_elements => vec![Wrap::Tag],
        Target::Lines(_) if is_code => STATEMENTS.to_vec(),
        Target::Piece(_) if is_code => EXPRESSIONS.to_vec(),
        _ => Vec::new(),
    }
}

/// Puts the piece at the caret into `wrap`; the caret goes to what is still to be written.
pub fn surround(text: &str, caret: &Caret, language: &str, unit: &str, wrap: Wrap) -> Change {
    let structure = Structure::of(language, text);
    match target(&structure, text, caret) {
        None => Change::default(),
        Some(Target::Piece(range)) => around_a_piece(text, range, wrap),
        Some(Target::Lines(range)) => around_lines(&structure, text, range, caret, unit, wrap),
    }
}

fn around_a_piece(text: &str, range: Range<usize>, wrap: Wrap) -> Change {
    let (before, after) = match wrap {
        Wrap::Parentheses => ("(", ")"),
        Wrap::Not => ("!(", ")"),
        Wrap::Brackets => ("[", "]"),
        Wrap::Braces => ("{", "}"),
        Wrap::Tag => ("<>", "</>"),
        _ => return Change::default(),
    };
    let carets = match wrap {
        // Both names are typed at once.
        Wrap::Tag => {
            let closing = range.end + before.len() + 2;
            vec![Caret::caret(range.start + 1), Caret::caret(closing)]
        }
        _ => vec![Caret::caret(range.end + before.len() + after.len())],
    };
    let new = format!("{before}{}{after}", &text[range.clone()]);
    Change::new(vec![(range, new)], Some(carets))
}

fn around_lines(
    structure: &Structure,
    text: &str,
    range: Range<usize>,
    caret: &Caret,
    unit: &str,
    wrap: Wrap,
) -> Change {
    let first = text[range.clone()]
        .lines()
        .find(|line| !line.trim().is_empty());
    let deep = indentation(first.unwrap_or_default());
    let inner = Shifted::of(
        structure,
        text,
        range.clone(),
        deep,
        &format!("{deep}{unit}"),
    );
    let (head, rest, tail) = wrap.lines();
    let tail = tail.replace('\n', &format!("\n{deep}")).replace('\t', unit);
    let before = format!("{deep}{head}{rest}\n");
    let (tail_before, tail_after) = tail.split_once('‸').unwrap_or((&tail, ""));
    let body = before.len() + inner.text.len();
    let in_the_tail = range.start + body + 1 + deep.len() + tail_before.len();
    let mut carets = Vec::new();
    if !head.is_empty() {
        carets.push(Caret::caret(range.start + deep.len() + head.len()));
    }
    if tail_after.len() + tail_before.len() < tail.len() {
        carets.push(Caret::caret(in_the_tail));
    }
    if carets.is_empty() {
        // Nothing is to be written: the caret stays in its text.
        let start = range.start + before.len();
        let at = |at: usize| start + inner.place(at.clamp(range.start, range.end));
        carets.push(Caret::selection(at(caret.anchor), at(caret.focus)));
    }
    let new = format!("{before}{}\n{deep}{tail_before}{tail_after}", inner.text);
    Change::new(vec![(range, new)], Some(carets))
}

/// What Unwrap or Remove can take away.
#[derive(Clone, Debug, PartialEq)]
pub struct Taken {
    /// What is inside goes too: Remove.
    pub removes: bool,
    /// What it is, as the code says it: `if`, `else`, `<div>`, `{ }`.
    pub code: String,
    /// All of what changes, for the order: the innermost first.
    range: Range<usize>,
    pub change: Change,
}

/// A branch of a statement: what is before its body, and the body, with braces or without them.
struct Branch {
    word: String,
    /// From the word that begins it to the end of its body.
    range: Range<usize>,
    /// What is between the braces, or the statement without them.
    inside: Range<usize>,
}

/// What can be taken away around the caret, the innermost first.
pub fn unwraps(text: &str, caret: &Caret, language: &str) -> Vec<Taken> {
    let structure = Structure::of(language, text);
    let at = caret.focus;
    let line = line_start(text, at)..line_end(text, at);
    // From the blanks before a statement its own `if` is meant.
    let at = at.max(line.start + indentation(&text[line]).len());
    let mut found = Vec::new();
    for level in levels_of(&structure, text, at) {
        if level.separated != Separated::AsStatements {
            continue;
        }
        let part = &level.parts[level.at].range;
        let branches = branches(&structure, text, level.node, part);
        taken_of(&structure, text, caret, at, part, &branches, &mut found);
    }
    let mut node = structure.around(&(at..at));
    while let Some(one) = node {
        let element = &structure.nodes()[one];
        if element.kind == Kind::Element && !element.closing().is_empty() {
            let tag = &text[element.range()];
            let end = tag[1..]
                .find(|one: char| one.is_whitespace() || matches!(one, '>' | '/'))
                .map_or(tag.len(), |end| end + 1);
            let change = instead(
                &structure,
                text,
                caret,
                element.range(),
                indentation_at(text, element.range().start),
                &[element.inside()],
            );
            found.push(Taken {
                removes: false,
                code: format!("<{}>", &tag[1..end]),
                range: element.range(),
                change,
            });
        }
        node = structure.parent(one);
    }
    found.sort_by_key(|taken| taken.range.len());
    found
}

/// The branches of an `if`, of a `try`, of a loop or a bare block; none of any other statement.
fn branches(
    structure: &Structure,
    text: &str,
    around: Option<usize>,
    part: &Range<usize>,
) -> Vec<Branch> {
    let tokens = structure.tokens(text, around, part.clone());
    let word = |at: usize| {
        tokens
            .get(at)
            .map_or("", |token| &text[token.range.clone()])
    };
    let braces = |at: usize| match tokens.get(at).map(|token| token.kind) {
        Some(TokenKind::Node(node)) => {
            let node = &structure.nodes()[node];
            (node.kind == Kind::Braces).then(|| node.inside())
        }
        _ => None,
    };
    if let Some(inside) = braces(0) {
        let is_all = tokens.len() == 1;
        let block = Branch {
            word: "{ }".into(),
            range: part.clone(),
            inside,
        };
        return if is_all { vec![block] } else { Vec::new() };
    }
    // `do a(); while (b);` without braces is two statements for the structure: `while (b);` alone would go round for ever.
    let is_cut = word(0) == "do" && !(1..tokens.len()).any(|at| word(at) == "while");
    if !CONTROL.contains(&word(0)) || is_cut {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut at = 0;
    while at < tokens.len() {
        let first = at;
        let name = word(at).to_owned();
        at += 1;
        // `else if (…)`, `for await (…)`, `catch (e)`.
        if matches!((name.as_str(), word(at)), ("else", "if") | ("for", "await")) {
            at += 1;
        }
        // Behind a lone `else` and a `do` the parenthesis begins the body.
        let has_a_head = !matches!(name.as_str(), "else" | "do" | "try" | "finally")
            || name == "else" && word(at - 1) == "if";
        if has_a_head && word(at).starts_with('(') {
            at += 1;
        }
        let Some(token) = tokens.get(at) else {
            break;
        };
        let inside = match braces(at) {
            Some(inside) => {
                at += 1;
                inside
            }
            // A statement without braces goes to the next branch of ours: an `if` in it takes the first `else`.
            None => {
                let mut ifs = 0_usize;
                let ends = (at..tokens.len()).find(|&next| match word(next) {
                    "if" => {
                        ifs += 1;
                        false
                    }
                    "else" if ifs > 0 => {
                        ifs -= 1;
                        false
                    }
                    "else" => next > at,
                    "while" => next > at && name == "do",
                    _ => false,
                });
                at = ends.unwrap_or(tokens.len());
                token.range.start..tokens[at - 1].range.end
            }
        };
        let mut end = tokens[at - 1].range.end;
        if name == "do" {
            // Its condition is behind its body.
            end = part.end;
            at = tokens.len();
        }
        found.push(Branch {
            word: name,
            range: tokens[first].range.start..end,
            inside,
        });
    }
    found
}

/// What can be taken away of a statement with branches.
fn taken_of(
    structure: &Structure,
    text: &str,
    caret: &Caret,
    at: usize,
    part: &Range<usize>,
    branches: &[Branch],
    found: &mut Vec<Taken>,
) {
    let Some(first) = branches.first() else {
        return;
    };
    let nth = branches
        .iter()
        .position(|branch| at <= branch.range.end)
        .unwrap_or(0);
    let branch = &branches[nth];
    if branch.word == "else" {
        // From the end of the branch before: the word may be on the line of its brace.
        let gone = branches[nth - 1].range.end..branch.range.end;
        if nth + 1 == branches.len() {
            let deep = indentation_at(text, part.start);
            let mut change = instead(
                structure,
                text,
                caret,
                gone.clone(),
                deep,
                std::slice::from_ref(&branch.inside),
            );
            // What was inside is a statement of its own below.
            if let Some((_, new)) = change.edits.first_mut()
                && !new.is_empty()
            {
                let lead = format!("\n{deep}");
                new.insert_str(0, &lead);
                if let Some(carets) = &mut change.carets {
                    for caret in carets {
                        *caret =
                            Caret::selection(caret.anchor + lead.len(), caret.focus + lead.len());
                    }
                }
            }
            found.push(Taken {
                removes: false,
                code: "else".into(),
                range: gone.clone(),
                change,
            });
        }
        found.push(Taken {
            removes: true,
            code: "else".into(),
            range: gone.clone(),
            change: Change::one(gone.clone(), "", gone.start),
        });
    }
    let kept: Vec<Range<usize>> = match first.word.as_str() {
        // What a `try` does in the end is done without it too.
        "try" => {
            let kept = branches
                .iter()
                .filter(|branch| matches!(branch.word.as_str(), "try" | "finally"));
            kept.map(|branch| branch.inside.clone()).collect()
        }
        _ => vec![first.inside.clone()],
    };
    found.push(Taken {
        removes: false,
        code: first.word.clone(),
        range: part.clone(),
        change: instead(
            structure,
            text,
            caret,
            part.clone(),
            indentation_at(text, part.start),
            &kept,
        ),
    });
}

/// The pieces `kept` of a range in place of it, with the indentation `deep`, each on lines of its own; the caret stays in
/// its text.
fn instead(
    structure: &Structure,
    text: &str,
    caret: &Caret,
    range: Range<usize>,
    deep: &str,
    kept: &[Range<usize>],
) -> Change {
    let mut new = String::new();
    let mut place = None;
    for inside in kept {
        let words = &text[inside.clone()];
        let start = inside.start + words.len() - words.trim_start().len();
        let end = start + words.trim().len();
        if start == end {
            continue;
        }
        if !new.is_empty() {
            new.push('\n');
            new.push_str(deep);
        }
        let first_line = line_start(text, start);
        let begins_its_line = text[first_line..start].trim().is_empty();
        let (lines, old) = match begins_its_line {
            true => (first_line..end, indentation_at(text, start)),
            false => (start..end, ""),
        };
        let has = if begins_its_line { deep } else { "" };
        let shifted = Shifted::of(structure, text, lines.clone(), old, has);
        let begins = new.len();
        if (start..=end).contains(&caret.focus) {
            place = Some(range.start + begins + shifted.place(caret.focus) - has.len());
        }
        new.push_str(&shifted.text[has.len()..]);
    }
    if new.is_empty() {
        // Nothing is left: the line goes with it when it has nothing else.
        let lines = line_start(text, range.start)..line_end(text, range.end);
        let is_alone = text[lines.start..range.start].trim().is_empty()
            && text[range.end..lines.end].trim().is_empty();
        let gone = match is_alone {
            true if lines.end < text.len() => lines.start..lines.end + 1,
            true => lines.start.saturating_sub(1)..lines.end,
            false => range,
        };
        let at = gone.start;
        return Change::one(gone, "", at);
    }
    let at = place.unwrap_or(range.start);
    Change::one(range, new, at)
}

#[cfg(test)]
mod tests {
    use super::super::change::marked;
    use super::*;

    fn with(marked: &str, language: &str, wrap: Wrap) -> String {
        marked::run(marked, |text, carets| {
            assert!(
                wraps(text, &carets[0], language).contains(&wrap),
                "{wrap:?}"
            );
            surround(text, &carets[0], language, "  ", wrap)
        })
    }

    fn ts(marked: &str, wrap: Wrap) -> String {
        with(marked, "typescript", wrap)
    }

    /// E28: the statement of the caret, or the lines of the selection, go into a block; the caret is where the person writes.
    #[test]
    fn e28_statements_go_into_a_block() {
        assert_eq!(
            ts("  a‸();\n  b();", Wrap::If),
            "  if (‸) {\n    a();\n  }\n  b();"
        );
        assert_eq!(
            ts("«a();\nb();»\nc();", Wrap::While),
            "while (‸) {\n  a();\n  b();\n}\nc();"
        );
        assert_eq!(
            ts("f(\n  a‸\n);", Wrap::For),
            "for (‸) {\n  f(\n    a\n  );\n}"
        );
        assert_eq!(
            ts("a‸();", Wrap::IfElse),
            "if (‸) {\n  a();\n} else {\n  \n}"
        );
        assert_eq!(ts("a‸();", Wrap::DoWhile), "do {\n  a();\n} while (‸);");
        assert_eq!(
            ts("a‸();", Wrap::TryCatch),
            "try {\n  a();\n} catch (e) {\n  ‸\n}"
        );
        assert_eq!(
            ts("a‸();", Wrap::TryFinally),
            "try {\n  a();\n} finally {\n  ‸\n}"
        );
        assert_eq!(
            ts("a‸();", Wrap::TryCatchFinally),
            "try {\n  a();\n} catch (e) {\n  ‸\n} finally {\n  \n}"
        );
        assert_eq!(ts("a‸();", Wrap::Function), "function ‸() {\n  a();\n}");
        assert_eq!(ts("a‸();", Wrap::Block), "{\n  a‸();\n}");
        assert_eq!(ts("a(`b\nc`)‸;", Wrap::Block), "{\n  a(`b\nc`)‸;\n}");
    }

    /// E28: a piece of a statement goes between brackets.
    #[test]
    fn e28_an_expression_goes_between_brackets() {
        assert_eq!(ts("a = «b + c»;", Wrap::Parentheses), "a = (b + c)‸;");
        assert_eq!(ts("if («b && c») {}", Wrap::Not), "if (!(b && c)‸) {}");
        assert_eq!(ts("f(\n  «a»,\n)", Wrap::Brackets), "f(\n  [a]‸,\n)");
        assert_eq!(ts("a = « b »;", Wrap::Braces), "a =  {b}‸ ;");
    }

    /// E28: elements go into a tag, whose two names are typed at once.
    #[test]
    fn e28_elements_go_into_a_tag() {
        assert_eq!(
            with("<ul>\n  <li>‸</li>\n</ul>", "html", Wrap::Tag),
            "<ul>\n  <‸>\n    <li></li>\n  </‸>\n</ul>"
        );
        assert_eq!(
            with("a = <b>c «d» e</b>;", "typescriptreact", Wrap::Tag),
            "a = <b>c <‸>d</‸> e</b>;"
        );
        let (text, carets) = marked::read("«a» {}");
        assert_eq!(wraps(&text, &carets[0], "css"), []);
        assert_eq!(wraps("\n", &Caret::caret(0), "typescript"), []);
    }

    /// The list of Unwrap, and the text after each of its rows.
    fn all(marked: &str, language: &str) -> Vec<(String, String)> {
        let (text, carets) = marked::read(marked);
        let taken = unwraps(&text, &carets[0], language).into_iter();
        let shown = taken.map(|taken| {
            let verb = if taken.removes { "remove" } else { "unwrap" };
            let after = marked::run(marked, |_, _| taken.change.clone());
            (format!("{verb} {}", taken.code), after)
        });
        shown.collect()
    }

    fn unwrapped(marked: &str) -> Vec<(String, String)> {
        all(marked, "typescript")
    }

    fn rows(expected: &[(&str, &str)]) -> Vec<(String, String)> {
        let rows = expected.iter();
        rows.map(|(row, text)| ((*row).to_owned(), (*text).to_owned()))
            .collect()
    }

    /// E28: what is inside takes the place of the `if`, of the loop, of the `try` with its `finally`, of the block.
    #[test]
    fn e28_what_is_around_is_taken_away() {
        assert_eq!(
            unwrapped("  if (a) {\n    b‸();\n    c();\n  }\n  d();"),
            rows(&[("unwrap if", "  b‸();\n  c();\n  d();")])
        );
        assert_eq!(unwrapped("if (a) b‸();"), rows(&[("unwrap if", "b‸();")]));
        assert_eq!(
            unwrapped("for (const a of b) {\n  while (c) {\n    d‸();\n  }\n}"),
            rows(&[
                ("unwrap while", "for (const a of b) {\n  d‸();\n}"),
                ("unwrap for", "while (c) {\n  d‸();\n}"),
            ])
        );
        assert_eq!(
            unwrapped("try {\n  a‸();\n} catch (e) {\n  b();\n} finally {\n  c();\n}"),
            rows(&[("unwrap try", "a‸();\nc();")])
        );
        assert_eq!(
            unwrapped("do {\n  a‸();\n} while (b);"),
            rows(&[("unwrap do", "a‸();")])
        );
        assert_eq!(unwrapped("{\n  a‸();\n}"), rows(&[("unwrap { }", "a‸();")]));
        assert_eq!(
            unwrapped("b();\nif (a‸) {\n}\nc();"),
            rows(&[("unwrap if", "b();\n‸c();")])
        );
        assert_eq!(unwrapped("function f() {\n  a‸();\n}"), []);
    }

    /// E28: a body without braces may begin with a loop or with an `if` that has an `else` of its own.
    #[test]
    fn e28_a_body_without_braces_is_whole() {
        assert_eq!(
            unwrapped("if (a) b‸(); else c();"),
            rows(&[("unwrap if", "b‸();")])
        );
        assert_eq!(
            unwrapped("if (a)\n  b();\nelse\n  c(\n    1‸\n  );\nd();"),
            rows(&[
                ("unwrap else", "if (a)\n  b();\nc(\n  1‸\n);\nd();"),
                ("remove else", "if (a)\n  b();‸\nd();"),
                ("unwrap if", "‸b();\nd();"),
            ])
        );
        assert_eq!(
            ts("if (a‸)\n  b();\nelse\n  c();", Wrap::Block),
            "{\n  if (a‸)\n    b();\n  else\n    c();\n}"
        );
        assert_eq!(
            unwrapped("if (a) while (b) c‸();"),
            rows(&[("unwrap if", "while (b) c‸();")])
        );
        assert_eq!(
            unwrapped("if (a) if (b) c‸(); else d();"),
            rows(&[("unwrap if", "if (b) c‸(); else d();")])
        );
        assert_eq!(unwrapped("do a‸(); while (b);"), []);
        assert_eq!(
            unwrapped("do a‸() while (b);"),
            rows(&[("unwrap do", "a‸()")])
        );
    }

    /// E28: an `else` goes with what it does, or what it does goes behind the `if`.
    #[test]
    fn e28_an_else_is_unwrapped_or_removed() {
        assert_eq!(
            unwrapped("if (a) {\n  b();\n} else {\n  c‸();\n}\nd();"),
            rows(&[
                ("unwrap else", "if (a) {\n  b();\n}\nc‸();\nd();"),
                ("remove else", "if (a) {\n  b();\n}‸\nd();"),
                ("unwrap if", "‸b();\nd();"),
            ])
        );
        assert_eq!(
            unwrapped("if (a) {\n  b();\n} else if (c) {\n  d‸();\n} else {\n  e();\n}"),
            rows(&[
                ("remove else", "if (a) {\n  b();\n}‸ else {\n  e();\n}"),
                ("unwrap if", "‸b();"),
            ])
        );
    }

    /// E28: the tag around the caret goes, its elements stay.
    #[test]
    fn e28_a_tag_is_unwrapped() {
        assert_eq!(
            all("<div class=\"a\">\n  <b>c‸</b>\n</div>", "html"),
            rows(&[
                ("unwrap <b>", "<div class=\"a\">\n  c‸\n</div>"),
                ("unwrap <div>", "<b>c‸</b>"),
            ])
        );
    }

    /// E28: the caret before a statement on its line means the statement.
    #[test]
    fn e28_a_caret_in_the_blanks_means_its_statement() {
        assert_eq!(
            unwrapped("‸  if (a) {\n    b();\n  }"),
            rows(&[("unwrap if", "  ‸b();")])
        );
    }
}

//! The suites and the tests in the text of a file (R13, R24, docs/decisions/0204): the calls of `describe`, `it`, `test`
//! and their kin, with the lines they are on and the names the frameworks give them.
//!
//! Nothing is run and nothing is parsed whole: the text is cut into words, strings and brackets, which is enough to know
//! what is inside of what. A file that is being written has brackets without their pair, so the ones that do not fit are
//! passed over.

use std::ops::Range;

/// What a call declares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Suite,
    Test,
}

/// What a suite or a test is called.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Text(String),
    /// What only the run knows: a value in a template, a place of `it.each`.
    Any,
}

/// A suite or a test.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub kind: Kind,
    pub name: Vec<Part>,
    /// The suite it is in, by its place in the list.
    pub parent: Option<usize>,
    /// From zero: the line of the call, and the one after its end.
    pub lines: Range<usize>,
}

impl Found {
    /// The name as a person reads it: `…` stands for what only the run knows.
    pub fn title(&self) -> String {
        let parts = self.name.iter().map(|part| match part {
            Part::Text(text) => text.as_str(),
            Part::Any => "…",
        });
        parts.collect()
    }

    /// Whether its name is known without a run.
    pub fn is_exact(&self) -> bool {
        self.name.iter().all(|part| matches!(part, Part::Text(_)))
    }
}

/// The names from the outermost suite down to `at`.
pub fn names(found: &[Found], at: usize) -> Vec<Vec<Part>> {
    let mut names = Vec::new();
    let mut next = Some(at);
    while let Some(found) = next.and_then(|at| found.get(at)) {
        names.push(found.name.clone());
        next = found.parent;
    }
    names.reverse();
    names
}

/// The suite or the test of a line, from zero: the first one that begins there, whose arrow the line has, else the innermost
/// one that goes on there.
pub fn at_line(found: &[Found], line: usize) -> Option<usize> {
    let begins = found.iter().position(|one| one.lines.start == line);
    // A suite comes before what is in it.
    begins.or_else(|| found.iter().rposition(|one| one.lines.contains(&line)))
}

/// A longer text is a bundle, not a file of tests.
const LONGEST: usize = 2 * 1024 * 1024;

const SUITES: [&str; 7] = [
    "describe",
    "suite",
    "context",
    "fdescribe",
    "xdescribe",
    "xcontext",
    "fcontext",
];
const TESTS: [&str; 8] = [
    "it", "test", "specify", "fit", "xit", "xtest", "xspecify", "ftest",
];
/// What may stand between the name of the function and its arguments, and leaves it what it is.
const CHANGES: [&str; 12] = [
    "only",
    "skip",
    "todo",
    "concurrent",
    "sequential",
    "serial",
    "parallel",
    "failing",
    "fails",
    "fixme",
    "fail",
    "shuffle",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token {
    Word,
    /// A string of one of the quotes, without parts to compute.
    Text,
    Template,
    Open(u8),
    Close(u8),
    Other(u8),
}

struct Lexed {
    token: Token,
    range: Range<usize>,
}

/// The suites and the tests of a text, in their order.
pub fn tests_of(text: &str) -> Vec<Found> {
    if text.len() > LONGEST {
        return Vec::new();
    }
    let tokens = tokens(text);
    let word = |at: usize| match tokens.get(at) {
        Some(lexed) if lexed.token == Token::Word => &text[lexed.range.clone()],
        _ => "",
    };
    let lines = Lines::new(text);
    let mut found: Vec<Found> = Vec::new();
    // The open brackets, each with what its call declares.
    let mut open: Vec<(u8, Option<usize>)> = Vec::new();
    // Where the arguments of a call that was found begin.
    let mut declared: Vec<(usize, usize)> = Vec::new();
    for (at, lexed) in tokens.iter().enumerate() {
        match lexed.token {
            Token::Open(bracket) => {
                let of = declared.iter().rev().find(|(open, _)| *open == at);
                open.push((bracket, of.map(|(_, found)| *found)));
            }
            Token::Close(bracket) => {
                let Some(from) = open.iter().rposition(|(open, _)| *open == bracket) else {
                    continue;
                };
                for (_, of) in open.drain(from..) {
                    if let Some(of) = of {
                        found[of].lines.end = lines.of(lexed.range.start) + 1;
                    }
                }
            }
            Token::Word => {
                let is_a_member =
                    at > 0 && matches!(tokens[at - 1].token, Token::Other(b'.' | b'#'));
                let kind = match word(at) {
                    name if SUITES.contains(&name) => Kind::Suite,
                    name if TESTS.contains(&name) => Kind::Test,
                    _ => continue,
                };
                if is_a_member {
                    continue;
                }
                let Some((kind, is_repeated, arguments)) = call(text, &tokens, at, kind) else {
                    continue;
                };
                let Some(name) = name_of(text, &tokens, arguments, is_repeated) else {
                    continue;
                };
                let line = lines.of(lexed.range.start);
                let own = lines.indent(text, line);
                // The brackets say that it is inside of something that its place says is over.
                let over = open.iter().position(|(_, of)| {
                    of.is_some_and(|of: usize| {
                        let before = lines.indent(text, found[of].lines.start);
                        let is_left = match found[of].kind {
                            Kind::Suite => before > own,
                            Kind::Test => before >= own,
                        };
                        is_left && found[of].lines.start != line
                    })
                });
                for (_, of) in open.drain(over.unwrap_or(open.len())..) {
                    if let Some(of) = of {
                        found[of].lines.end = line;
                    }
                }
                declared.push((arguments, found.len()));
                found.push(Found {
                    kind,
                    name,
                    parent: open.iter().rev().find_map(|(_, of)| *of),
                    lines: line..line + 1,
                });
            }
            _ => {}
        }
    }
    // The end of a call that is not written yet is the end of the file.
    let count = lines.count();
    for (_, of) in open {
        if let Some(of) = of {
            found[of].lines.end = count;
        }
    }
    // Nothing is inside of a test: `test` in it is a call of something else, or a step.
    let is_kept: Vec<bool> = found
        .iter()
        .map(|one| one.parent.is_none_or(|at| found[at].kind == Kind::Suite))
        .collect();
    without(found, &is_kept)
}

/// The list without some of it, the parents by their new places.
fn without(found: Vec<Found>, is_kept: &[bool]) -> Vec<Found> {
    let mut places = Vec::with_capacity(found.len());
    let mut kept: Vec<Found> = Vec::new();
    for (one, own) in found.into_iter().zip(is_kept) {
        // What is in something that went goes too.
        let parent = one.parent.map(|at| places[at]);
        let is_there = *own && parent != Some(None);
        places.push(is_there.then_some(kept.len()));
        if is_there {
            kept.push(Found {
                parent: parent.flatten(),
                ..one
            });
        }
    }
    kept
}

/// What the word at `at` calls: a suite or a test, whether it is one of many (`each`), and the token of the bracket its
/// arguments begin with.
fn call(text: &str, tokens: &[Lexed], at: usize, mut kind: Kind) -> Option<(Kind, bool, usize)> {
    let mut is_repeated = false;
    let mut next = at + 1;
    loop {
        match tokens.get(next)?.token {
            Token::Other(b'.') => {
                let name = tokens.get(next + 1).filter(|it| it.token == Token::Word)?;
                match &text[name.range.clone()] {
                    // `test.describe` of Playwright.
                    "describe" | "suite" => kind = Kind::Suite,
                    // A condition, or the rows of a table: a call before the one with the name.
                    name @ ("each" | "for" | "skipIf" | "runIf") => {
                        is_repeated |= matches!(name, "each" | "for");
                        next = after_the_rows(tokens, next + 2)?;
                        continue;
                    }
                    name if CHANGES.contains(&name) => {}
                    _ => return None,
                }
                next += 2;
            }
            // The types of a call in TypeScript are no part of its name.
            Token::Other(b'<') => next = after_the_types(tokens, next)?,
            Token::Open(b'(') => return Some((kind, is_repeated, next)),
            _ => return None,
        }
    }
}

/// After `([…])`, or after the table of `each` between backticks.
fn after_the_rows(tokens: &[Lexed], at: usize) -> Option<usize> {
    let at = match tokens.get(at)?.token {
        Token::Other(b'<') => after_the_types(tokens, at)?,
        _ => at,
    };
    match tokens.get(at)?.token {
        Token::Template | Token::Text => Some(at + 1),
        Token::Open(_) => after_the_brackets(tokens, at),
        _ => None,
    }
}

fn after_the_brackets(tokens: &[Lexed], at: usize) -> Option<usize> {
    let mut depth = 0_usize;
    for (at, lexed) in tokens.iter().enumerate().skip(at) {
        match lexed.token {
            Token::Open(_) => depth += 1,
            Token::Close(_) => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(at + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// After `<…>`; `None`: it was a comparison.
fn after_the_types(tokens: &[Lexed], at: usize) -> Option<usize> {
    const MOST: usize = 200;
    let mut depth = 0_usize;
    let mut next = at;
    while next < tokens.len().min(at + MOST) {
        match tokens[next].token {
            Token::Other(b'<') => depth += 1,
            Token::Other(b'>') => {
                depth -= 1;
                if depth == 0 {
                    return Some(next + 1);
                }
            }
            Token::Open(_) => {
                next = after_the_brackets(tokens, next)?;
                continue;
            }
            Token::Close(_) | Token::Other(b';') => return None,
            _ => {}
        }
        next += 1;
    }
    None
}

/// The name in the arguments of a call; `None`: they have none, as `test()` of something else.
fn name_of(text: &str, tokens: &[Lexed], arguments: usize, is_repeated: bool) -> Option<Vec<Part>> {
    let first = tokens.get(arguments + 1)?;
    let inside = |range: &Range<usize>| {
        let end = range.end.saturating_sub(1).max(range.start + 1);
        text.get(range.start + 1..end).unwrap_or_default()
    };
    let is_alone = matches!(
        tokens.get(arguments + 2).map(|it| it.token),
        Some(Token::Other(b',') | Token::Close(_)) | None
    );
    let name = match first.token {
        Token::Text if is_alone => vec![Part::Text(unescaped(inside(&first.range)))],
        Token::Template if is_alone => parts_of(inside(&first.range)),
        // A name that is put together of several strings.
        Token::Text | Token::Template => vec![Part::Any],
        // A class, a constant, `Service.name`.
        Token::Word => match &text[first.range.clone()] {
            "function" | "async" => return None,
            _ if is_alone => match tokens.get(arguments + 2)?.token {
                // `test(name)` with nothing to run is no test.
                Token::Other(b',') => vec![Part::Any],
                _ => return None,
            },
            _ => vec![Part::Any],
        },
        _ => return None,
    };
    Some(match is_repeated {
        true => with_places(name),
        false => name,
    })
}

/// A template as what is known of it and what is not.
fn parts_of(template: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut rest = template;
    while let Some(at) = rest.find("${") {
        push_text(&mut parts, &rest[..at]);
        push_any(&mut parts);
        rest = &rest[at + 2..];
        let mut depth = 1_usize;
        let end = rest.bytes().position(|byte| {
            match byte {
                b'{' => depth += 1,
                b'}' => depth -= 1,
                _ => {}
            }
            depth == 0
        });
        rest = end.map_or("", |end| &rest[end + 1..]);
    }
    push_text(&mut parts, rest);
    parts
}

fn push_text(parts: &mut Vec<Part>, text: &str) {
    if !text.is_empty() {
        parts.push(Part::Text(unescaped(text)));
    }
}

fn push_any(parts: &mut Vec<Part>) {
    if parts.last() != Some(&Part::Any) {
        parts.push(Part::Any);
    }
}

/// The places that `each` fills in: `%s` and its kin, `$name` of a table.
fn with_places(name: Vec<Part>) -> Vec<Part> {
    let mut parts = Vec::new();
    for part in name {
        let Part::Text(text) = part else {
            push_any(&mut parts);
            continue;
        };
        let mut known = String::new();
        let mut rest = text.chars().peekable();
        while let Some(letter) = rest.next() {
            let next = rest.peek().copied();
            let is_place = match (letter, next) {
                ('%', Some('%')) => {
                    rest.next();
                    false
                }
                ('%', Some(next)) => "psdifjoOc#$".contains(next),
                ('$', Some(next)) => next.is_alphabetic() || matches!(next, '_' | '#'),
                _ => false,
            };
            if !is_place {
                known.push(letter);
                continue;
            }
            if !known.is_empty() {
                parts.push(Part::Text(std::mem::take(&mut known)));
            }
            push_any(&mut parts);
            rest.next();
            while letter == '$'
                && rest
                    .peek()
                    .is_some_and(|next| next.is_alphanumeric() || matches!(next, '_' | '.'))
            {
                rest.next();
            }
        }
        if !known.is_empty() {
            parts.push(Part::Text(known));
        }
    }
    parts
}

/// The text of a string without its escapes.
fn unescaped(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        if letter != '\\' {
            plain.push(letter);
            continue;
        }
        match letters.next() {
            Some('n') => plain.push('\n'),
            Some('t') => plain.push('\t'),
            Some('r') => plain.push('\r'),
            Some('\n') | None => {}
            Some('x') => plain.extend(by_number(letters.by_ref().take(2).collect())),
            Some('u') => {
                let rest = letters.as_str();
                let digits = match rest.strip_prefix('{').and_then(|rest| rest.split_once('}')) {
                    Some((digits, after)) => {
                        letters = after.chars();
                        digits.to_owned()
                    }
                    None => letters.by_ref().take(4).collect(),
                };
                plain.extend(by_number(digits));
            }
            Some(letter) => plain.push(letter),
        }
    }
    plain
}

fn by_number(digits: String) -> Option<char> {
    char::from_u32(u32::from_str_radix(&digits, 16).ok()?)
}

/// Where the lines begin.
struct Lines(Vec<usize>);

impl Lines {
    fn new(text: &str) -> Self {
        let ends = text.bytes().enumerate().filter(|(_, byte)| *byte == b'\n');
        Self(
            std::iter::once(0)
                .chain(ends.map(|(at, _)| at + 1))
                .collect(),
        )
    }

    fn of(&self, at: usize) -> usize {
        self.0.partition_point(|start| *start <= at) - 1
    }

    /// How far the first word of a line is from its start.
    fn indent(&self, text: &str, line: usize) -> usize {
        let bytes = text.as_bytes()[self.0[line]..].iter();
        bytes
            .take_while(|byte| matches!(byte, b' ' | b'\t'))
            .count()
    }

    fn count(&self) -> usize {
        self.0.len()
    }
}

fn is_of_a_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$') || byte >= 0x80
}

fn tokens(text: &str) -> Vec<Lexed> {
    let bytes = text.as_bytes();
    let mut tokens: Vec<Lexed> = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let start = at;
        let token = match bytes[at] {
            byte if byte.is_ascii_whitespace() => {
                at += 1;
                continue;
            }
            b'/' if bytes.get(at + 1) == Some(&b'/') => {
                at = line_end(bytes, at);
                continue;
            }
            b'/' if bytes.get(at + 1) == Some(&b'*') => {
                let end = text[at + 2..].find("*/");
                at = end.map_or(bytes.len(), |end| at + 2 + end + 2);
                continue;
            }
            b'/' if begins_a_regex(text, tokens.last()) => match regex_end(bytes, at) {
                Some(end) => {
                    at = end;
                    Token::Other(b'/')
                }
                None => {
                    at += 1;
                    Token::Other(b'/')
                }
            },
            quote @ (b'"' | b'\'') => {
                at = string_end(bytes, at, quote);
                Token::Text
            }
            b'`' => {
                at = template_end(bytes, at);
                Token::Template
            }
            byte if is_of_a_word(byte) => {
                while bytes.get(at).copied().is_some_and(is_of_a_word) {
                    at += 1;
                }
                Token::Word
            }
            byte => {
                at += 1;
                match byte {
                    b'(' | b'[' | b'{' => Token::Open(byte),
                    b')' => Token::Close(b'('),
                    b']' => Token::Close(b'['),
                    b'}' => Token::Close(b'{'),
                    // `=>` is no end of the types of a call.
                    b'=' if bytes.get(at) == Some(&b'>') => {
                        at += 1;
                        Token::Other(b'=')
                    }
                    _ => Token::Other(byte),
                }
            }
        };
        tokens.push(Lexed {
            token,
            range: start..at,
        });
    }
    tokens
}

fn line_end(bytes: &[u8], at: usize) -> usize {
    let end = bytes[at..].iter().position(|byte| *byte == b'\n');
    end.map_or(bytes.len(), |end| at + end)
}

/// Whether a slash after a token begins a regular expression: a division stands after a value.
fn begins_a_regex(text: &str, before: Option<&Lexed>) -> bool {
    const BEFORE_A_VALUE: [&str; 10] = [
        "return", "typeof", "case", "in", "of", "delete", "void", "throw", "do", "else",
    ];
    match before {
        None => true,
        Some(lexed) => match lexed.token {
            Token::Word => BEFORE_A_VALUE.contains(&&text[lexed.range.clone()]),
            Token::Text | Token::Template | Token::Close(_) => false,
            // `</a>` of JSX.
            Token::Other(b'<') => false,
            Token::Open(_) | Token::Other(_) => true,
        },
    }
}

/// After the regular expression at `at`; `None`: its line has no end of one.
fn regex_end(bytes: &[u8], at: usize) -> Option<usize> {
    let mut is_in_a_class = false;
    let mut next = at + 1;
    loop {
        match *bytes.get(next)? {
            b'\n' => return None,
            b'\\' => next += 1,
            b'[' => is_in_a_class = true,
            b']' => is_in_a_class = false,
            b'/' if !is_in_a_class => break,
            _ => {}
        }
        next += 1;
    }
    next += 1;
    while bytes.get(next).copied().is_some_and(is_of_a_word) {
        next += 1;
    }
    Some(next)
}

/// After the string at `at`: a string without its end ends with its line, as an apostrophe in a text of JSX.
fn string_end(bytes: &[u8], at: usize, quote: u8) -> usize {
    let mut next = at + 1;
    while let Some(byte) = bytes.get(next) {
        match byte {
            b'\\' => next += 1,
            b'\n' => return next,
            byte if *byte == quote => return next + 1,
            _ => {}
        }
        next += 1;
    }
    bytes.len()
}

/// After the template at `at`, with the code in it.
fn template_end(bytes: &[u8], at: usize) -> usize {
    let mut next = at + 1;
    while let Some(byte) = bytes.get(next) {
        match byte {
            b'\\' => next += 1,
            b'`' => return next + 1,
            b'$' if bytes.get(next + 1) == Some(&b'{') => {
                next = code_end(bytes, next + 2);
                continue;
            }
            _ => {}
        }
        next += 1;
    }
    bytes.len()
}

/// After the bracket that ends the code in a template.
fn code_end(bytes: &[u8], at: usize) -> usize {
    let mut depth = 1_usize;
    let mut next = at;
    while let Some(byte) = bytes.get(next) {
        match byte {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return next + 1;
                }
            }
            quote @ (b'"' | b'\'') => {
                next = string_end(bytes, next, *quote);
                continue;
            }
            b'`' => {
                next = template_end(bytes, next);
                continue;
            }
            _ => {}
        }
        next += 1;
    }
    bytes.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The suites and the tests as `line kind title < parent`, the lines from one.
    fn read(text: &str) -> Vec<String> {
        let found = tests_of(text);
        let all = found.iter().map(|one| {
            let kind = match one.kind {
                Kind::Suite => "suite",
                Kind::Test => "test",
            };
            let of = one.parent.map(|at| format!(" < {}", found[at].title()));
            let of = of.unwrap_or_default();
            let lines = (one.lines.start + 1, one.lines.end);
            format!("{}-{} {kind} {}{of}", lines.0, lines.1, one.title())
        });
        all.collect()
    }

    /// RN-68: a slash after a bracket divides, and one in a class of a regular expression does not end it: the test behind them
    /// is found.
    #[test]
    fn r13_rn68_a_slash_divides_or_begins_an_expression() {
        let divided = "const a = (b) / 2; test('one', () => {}); const c = 1 / 2;\n";
        assert_eq!(read(divided), ["1-1 test one"]);
        let in_a_class = "const a = /[/\"]/; test('two', () => {});\n";
        assert_eq!(read(in_a_class), ["1-1 test two"]);
    }

    /// RN-68: suites in suites with the tests in them, whatever the quotes; the words in comments, in strings and after a
    /// dot declare nothing.
    #[test]
    fn r13_rn68_the_suites_and_the_tests_of_a_file() {
        let text = r#"import { it } from 'vitest';
// describe('no', () => {});
describe("Shop", () => {
  beforeEach(() => { reset({ it: 1 }); });
  describe('cart', () => {
    it('adds (one)', async () => {
      expect(a.test('x')).toBe("it('no')");
    });
    test(`is
      long`, () => {});
  });
  /* it('no', () => {}) */
  it.only('it\'s \u0041', () => {});
});
test('alone', () => { test('a step', () => {}); });
"#;
        assert_eq!(
            read(text),
            [
                "3-14 suite Shop",
                "5-11 suite cart < Shop",
                "6-8 test adds (one) < cart",
                "9-10 test is\n      long < cart",
                "13-13 test it's A < Shop",
                "15-15 test alone",
            ]
        );
        let found = tests_of(text);
        assert_eq!(at_line(&found, 6), Some(2));
        assert_eq!(at_line(&found, 3), Some(0), "between the tests");
        assert_eq!(at_line(&found, 0), None);
        let in_a_line = tests_of("it('one', () => {}); it('two', () => {\n});\n");
        assert_eq!(
            [0, 1].map(|line| at_line(&in_a_line, line)),
            [Some(0), Some(1)]
        );
        let nested = tests_of("describe('Shop', () => { it('adds', () => {}); });\n");
        assert_eq!(at_line(&nested, 0), Some(0), "as the arrow says");
        let names: Vec<String> = names(&found, 2)
            .into_iter()
            .map(|name| format!("{name:?}"))
            .collect();
        assert_eq!(names.len(), 3);
        assert_eq!(names[2], r#"[Text("adds (one)")]"#);
    }

    /// RN-68, RN-69, RN-71: `each` with a list and with a table, the conditions, the types of a call, `test.describe`; what
    /// only the run knows of a name.
    #[test]
    fn r13_rn68_the_names_that_only_the_run_knows() {
        let text = r#"
it.each([[1, 2], [3, 4]])('adds %i and 100%% of %s', (a, b) => {});
it.each`
  a | b
  ${1} | ${2}
`('$a.x plus $b', () => {});
test.each<{ a: number }>([{ a: 1 }])('typed', () => {});
describe.skipIf(isWindows())('unix', () => { it(`is ${name} here`, () => {}); });
describe(Shop.name, () => {});
describe(Shop, () => {});
test.describe('page', () => { test('opens', async ({ page }) => {}); });
test.describe.configure({ mode: 'parallel' });
test.beforeEach(async () => {});
test.step('x', () => {});
it('one' + two, () => {});
"#;
        assert_eq!(
            read(text),
            [
                "2-2 test adds … and 100% of …",
                "3-6 test … plus …",
                "7-7 test typed",
                "8-8 suite unix",
                "8-8 test is … here < unix",
                "9-9 suite …",
                "10-10 suite …",
                "11-11 suite page",
                "11-11 test opens < page",
                "15-15 test …",
            ]
        );
        let found = tests_of(text);
        assert!(!found[0].is_exact() && found[2].is_exact());
    }

    /// R13: a file that is being written, an apostrophe in JSX, a regular expression with a bracket and a call that is no
    /// test do not hide the tests after them.
    #[test]
    fn r13_a_text_that_does_not_fit_hides_no_test() {
        let text = r#"
const view = <p title="a">don't (</p>;
const line = text.replace(/[("']/g, '') / 2;
it('first', () => { render(<a href="x">it's</a>); });
if (re.test(name)) { test(name); it(); }
describe('open', () => {
  it('second', () => {
"#;
        assert_eq!(
            read(text),
            ["4-5 test first", "6-8 suite open", "7-8 test second < open"]
        );
        assert!(tests_of(&"it('a', b);".repeat(300_000)).is_empty());
        assert!(tests_of("it(").is_empty() && tests_of("describe.each(").is_empty());
        assert!(tests_of("it('").len() <= 1 && tests_of("it(`${`").len() <= 1);
    }
}

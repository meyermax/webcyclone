//! A look at the code around the caret without a parser (E21, E46, E47, docs/decisions/0181): the brackets, strings and
//! comments of TypeScript and JavaScript. Back from the caret it goes [`BACK`] bytes at most, so its price does not
//! depend on the length of the file. A guess that is wrong costs a pair of parentheses, not the text.

use std::ops::Range;

/// How far back the code before the caret is looked at.
const BACK: usize = 16 * 1024;

pub fn is_part_of_a_name(character: char) -> bool {
    character.is_alphanumeric() || character == '_' || character == '$'
}

/// The start of the name that ends at `end`.
pub fn name_start(text: &str, end: usize) -> usize {
    text[..end].trim_end_matches(is_part_of_a_name).len()
}

/// The end of the name that starts at `start`.
pub fn name_end(text: &str, start: usize) -> usize {
    text.len() - text[start..].trim_start_matches(is_part_of_a_name).len()
}

/// The indentation of the line that has the byte `at`.
pub fn indent(text: &str, at: usize) -> &str {
    let start = text[..at].rfind('\n').map_or(0, |feed| feed + 1);
    let line = &text[start..at];
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

/// The start of the string that ends with the quote at `quote`, on the same line for `'` and `"`.
fn string_start(text: &str, quote: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mark = bytes[quote];
    let from = quote.saturating_sub(BACK);
    let mut at = quote;
    while at > from {
        at -= 1;
        if bytes[at] == b'\n' && mark != b'`' {
            return None;
        }
        if bytes[at] == mark {
            let slashes = bytes[..at].iter().rev().take_while(|byte| **byte == b'\\');
            if slashes.count() % 2 == 0 {
                return Some(at);
            }
        }
    }
    None
}

/// The opening bracket of the closing one at `close`.
fn open_of(text: &str, close: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let from = close.saturating_sub(BACK);
    let mut depth = 1;
    let mut at = close;
    while at > from {
        at -= 1;
        match bytes[at] {
            b')' | b']' | b'}' => depth += 1,
            b'(' | b'[' | b'{' => {
                depth -= 1;
                if depth == 0 {
                    return Some(at);
                }
            }
            b'"' | b'\'' | b'`' => at = string_start(text, at).unwrap_or(at),
            _ => {}
        }
    }
    None
}

/// The bracket that is open at `at`: its byte and its place.
pub fn opened(text: &str, at: usize) -> Option<(u8, usize)> {
    let bytes = text.as_bytes();
    let from = at.saturating_sub(BACK);
    let mut at = at;
    while at > from {
        at -= 1;
        match bytes[at] {
            b'(' | b'[' | b'{' => return Some((bytes[at], at)),
            b')' | b']' | b'}' => at = open_of(text, at)?,
            b'"' | b'\'' | b'`' => at = string_start(text, at).unwrap_or(at),
            _ => {}
        }
    }
    None
}

/// Whether the brace at `open` begins statements, not an object nor names between braces.
pub fn is_a_block(text: &str, open: usize) -> bool {
    let before = text[..open].trim_end();
    let word = &before[name_start(before, before.len())..];
    match word {
        "" => before.is_empty() || before.ends_with([')', ';', '{', '}']) || before.ends_with("=>"),
        "return" | "import" | "export" | "type" | "const" | "let" | "var" | "default" | "case"
        | "typeof" | "in" | "of" | "yield" | "await" => false,
        _ => true,
    }
}

/// The expression that ends at `end` with its calls, members and indexes: `a.b(c)[d]`, with `new` and `await` before it.
pub fn chain(text: &str, end: usize) -> Option<Range<usize>> {
    // A name that goes on after `end` is not looked at.
    let text = &text[..end];
    let bytes = text.as_bytes();
    let mut start = end;
    // Whether what comes next to the left may be a part of the same expression.
    let mut joined = true;
    while start > 0 {
        let last = bytes[start - 1];
        let next = match last {
            b'!' if joined && start == end => start - 1,
            b')' | b']' if joined => open_of(text, start - 1)?,
            b'}' if joined && start == end => open_of(text, start - 1)?,
            b'"' | b'\'' if joined => {
                start = string_start(text, start - 1)?;
                break;
            }
            b'`' if joined => string_start(text, start - 1)?,
            // The dots of a spread are no part of what is spread.
            b'.' if text[..start].ends_with("...") => break,
            b'.' if start < end => {
                let dot = start - 1;
                let dot = dot - usize::from(dot > 0 && bytes[dot - 1] == b'?');
                // A chain may have each of its calls on a line of its own.
                text[..dot].trim_end().len()
            }
            _ if joined => {
                let name = name_start(text, start);
                if name == start {
                    break;
                }
                name
            }
            _ => break,
        };
        // After a bracket or a template a name or another bracket may stand, after a name only a dot.
        joined = matches!(last, b'.' | b'(' | b')' | b'[' | b']' | b'!' | b'`');
        if last == b'}' {
            start = next;
            break;
        }
        start = next;
    }
    if start == end {
        return None;
    }
    // `if(a)`, `return[b]`: the word before a bracket is no part of the expression.
    let first = name_end(text, start);
    if is_a_keyword(&text[start..first]) {
        start = first;
    }
    let rest = &text[start..end];
    start += rest.len() - rest.trim_start().len();
    for word in ["new", "await"] {
        let before = text[..start].trim_end_matches(' ');
        let from = name_start(before, before.len());
        if before.len() < start && &before[from..] == word {
            start = from;
        }
    }
    (start < end).then_some(start..end)
}

/// Whether the code begins with a word that no expression begins with.
pub fn begins_with_a_keyword(code: &str) -> bool {
    is_a_keyword(&code[..name_end(code, 0)])
}

fn is_a_keyword(word: &str) -> bool {
    matches!(
        word,
        "return"
            | "if"
            | "while"
            | "for"
            | "switch"
            | "case"
            | "throw"
            | "typeof"
            | "void"
            | "delete"
            | "in"
            | "of"
            | "instanceof"
            | "yield"
            | "else"
            | "do"
            | "const"
            | "let"
            | "var"
            | "function"
            | "class"
            | "extends"
            | "import"
            | "export"
            | "from"
            | "catch"
            | "with"
    )
}

/// The end of what starts at `at`: a string, a comment or one character.
pub fn after(text: &str, at: usize) -> usize {
    let bytes = text.as_bytes();
    match bytes[at] {
        quote @ (b'"' | b'\'' | b'`') => {
            let mut at = at + 1;
            while at < bytes.len() {
                match bytes[at] {
                    b'\\' => at += 1,
                    b'\n' if quote != b'`' => return at,
                    byte if byte == quote => return at + 1,
                    _ => {}
                }
                at += 1;
            }
            text.len()
        }
        b'/' if bytes.get(at + 1) == Some(&b'/') => {
            text[at..].find('\n').map_or(text.len(), |feed| at + feed)
        }
        b'/' if bytes.get(at + 1) == Some(&b'*') => text[at + 2..]
            .find("*/")
            .map_or(text.len(), |end| at + 2 + end + 2),
        _ => at + text[at..].chars().next().map_or(1, char::len_utf8),
    }
}

/// The first of `wanted` after `at` that is in no brackets, string or comment, and its place; a closing bracket that
/// was not opened after `at` ends the search.
pub fn find(text: &str, at: usize, wanted: &[u8]) -> Option<(u8, usize)> {
    let bytes = text.as_bytes();
    let (mut at, mut depth) = (at, 0_usize);
    while at < bytes.len() {
        let byte = bytes[at];
        if depth == 0 && wanted.contains(&byte) {
            return Some((byte, at));
        }
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.checked_sub(1)?,
            _ => {}
        }
        at = after(text, at);
    }
    None
}

/// Whether the byte `at` is in a string or in a comment, by its line and by the comment the lines before it opened.
pub fn is_in_words(text: &str, at: usize) -> bool {
    // Of a line that is a file of its own only the end is looked at.
    let near = text.floor_char_boundary(at.saturating_sub(BACK));
    let line = text[near..at]
        .rfind('\n')
        .map_or(near, |feed| near + feed + 1);
    let from = text.floor_char_boundary(line.saturating_sub(BACK));
    let before = &text[from..line];
    let opened = before.rfind("/*");
    if opened.is_some_and(|opened| !before[opened..].contains("*/")) {
        return !text[line..at].contains("*/");
    }
    let mut now = line;
    while now < at {
        let next = after(text, now);
        let it = &text[now..next];
        let is_closed = match text.as_bytes()[now] {
            quote @ (b'"' | b'\'' | b'`') => it.len() > 1 && it.as_bytes().ends_with(&[quote]),
            // A comment to the end of the line has no end in it.
            b'/' if it.starts_with("//") => false,
            b'/' if it.starts_with("/*") => it.ends_with("*/"),
            _ => true,
        };
        if next > at || !is_closed {
            return true;
        }
        now = next;
    }
    false
}

/// Moves over spaces and comments.
pub fn trimmed(text: &str, at: usize) -> usize {
    let mut at = at;
    loop {
        let rest = &text[at..];
        let blank = rest.len() - rest.trim_start().len();
        at += blank;
        if !(text[at..].starts_with("//") || text[at..].starts_with("/*")) {
            return at;
        }
        at = after(text, at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain_of(code: &str) -> Option<&str> {
        chain(code, code.len()).map(|range| &code[range])
    }

    /// E47: the expression before the dot is the whole chain of its members, calls and indexes, and no more.
    #[test]
    fn e47_the_expression_before_the_dot_is_the_whole_chain() {
        for (code, found) in [
            ("a + user.name", "user.name"),
            (
                "x = list[0](1, [2])?.go(\")\")",
                "list[0](1, [2])?.go(\")\")",
            ),
            ("return new Shape(a, b)", "new Shape(a, b)"),
            ("return (a)", "(a)"),
            ("return a", "a"),
            ("return[a]", "[a]"),
            ("f(...items", "items"),
            ("x = .5", ".5"),
            (".5", ".5"),
            ("x = !(a)", "(a)"),
            ("if (x) {}(a)", "(a)"),
            ("if (await load(`${a}`)", "await load(`${a}`)"),
            ("f(\"it's\"", "\"it's\""),
            ("say user!", "user!"),
            ("const привет", "привет"),
            ("({ a: 1 }", "{ a: 1 }"),
            ("x = 'it\\'s'", "'it\\'s'"),
            ("x = `a\nb`", "`a\nb`"),
            ("x = tag`a`.b", "tag`a`.b"),
            ("x = _a.$b", "_a.$b"),
            (
                "b\nlist\n  .map(f)\n  .sort()",
                "list\n  .map(f)\n  .sort()",
            ),
        ] {
            assert_eq!(chain_of(code), Some(found), "{code}");
        }
        for code in ["", "a + ", "return", "a)", "a.", "b'", "x = 'a\nb'"] {
            assert_eq!(chain_of(code), None, "{code}");
        }
        // A name goes on after the place that is asked about.
        assert_eq!(super::chain("const", 3), Some(0..3));
        assert_eq!(super::chain("a + ", 4), None);
    }

    /// E21: the bracket that is open at the caret, over the closed ones and the strings.
    #[test]
    fn e21_the_open_bracket_is_found_over_closed_ones() {
        assert_eq!(opened("f({ a: [1], b: '}' ", 19), Some((b'{', 2)));
        assert_eq!(opened("f(a, (b), ", 10), Some((b'(', 1)));
        assert_eq!(opened("f() ", 4), None);
        for (code, is_block) in [
            ("if (a) {", true),
            ("() => {", true),
            ("else {", true),
            ("import {", false),
            ("f({", false),
            ("a = {", false),
            ("return {", false),
        ] {
            assert_eq!(is_a_block(code, code.len() - 1), is_block, "{code}");
        }
    }

    /// E47: a string and a comment are known by the line and by the comment that is open above it.
    #[test]
    fn e47_a_string_and_a_comment_are_no_code() {
        for (code, is_in) in [
            ("a = 'b|c'", true),
            ("a = 'b|", true),
            ("a = '|", true),
            ("a = 'b'|", false),
            ("a // b|", true),
            ("a /* b */|", false),
            ("/* a\n b| */", true),
            ("/* a */\n b|", false),
            ("a = `b`.c|", false),
            ("привет|", false),
        ] {
            let at = code.find('|').unwrap();
            assert_eq!(is_in_words(&code.replace('|', ""), at), is_in, "{code}");
        }
    }

    /// E47: a string ends at its quote that has no backslash before it, or with its line; a comment at its own end.
    #[test]
    fn e47_the_end_of_a_string_and_of_a_comment() {
        for (code, end) in [
            ("'a\\'b' c", 6),
            ("'a\nb'", 2),
            ("`a\nb` c", 5),
            ("'a", 2),
            ("'a\\", 3),
            ("// a\nb", 4),
            ("// a", 4),
            ("/* a */b", 7),
            ("/* a", 4),
            ("/ a", 1),
            ("привет", 2),
        ] {
            assert_eq!(after(code, 0), end, "{code}");
        }
    }

    /// E47: only the near text is looked at, and it begins with a whole character.
    #[test]
    fn e47_a_long_text_is_looked_at_near_the_caret() {
        let line = "€".repeat(6000);
        assert!(!is_in_words(&line, line.len()));
        let lines = "€aa\n".repeat(4000);
        assert!(!is_in_words(&lines, lines.len()));
        let comment = format!("{line} // a");
        assert!(is_in_words(&comment, comment.len()));
        // What was opened further away is not known.
        let far = format!("/*\n{lines}");
        assert!(!is_in_words(&far, far.len()));
    }

    /// E46: a character is found outside of brackets, strings and comments, and not after the end of the block.
    #[test]
    fn e46_a_character_is_found_outside_of_brackets_and_comments() {
        let code = "a(';', { b; }) /* ; */ // ;\n `;`; c";
        assert_eq!(find(code, 0, b";"), Some((b';', code.len() - 3)));
        assert_eq!(find("a } ;", 0, b";"), None);
        let code = "  // one\n /* two */ x";
        assert_eq!(trimmed(code, 0), code.len() - 1);
        assert_eq!(indent("a\n\t  bc", 6), "\t  ");
    }
}

//! The tokens of a script. The parser asks for them one by one: only it knows whether a `/` divides or begins a regular
//! expression, whether a `<` compares or begins an element, whether `>>` shifts or ends two lists of types.

use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Dialect {
    /// `<a>` begins an element; without them it is a cast, as in a `.ts`.
    pub elements: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TokenKind {
    /// A name or a word of the language, `#name` too.
    Name,
    Number,
    String,
    /// The quote that begins a template.
    Template,
    Sign,
    End,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Token {
    pub kind: TokenKind,
    pub range: Range<usize>,
    /// The line ended before it.
    pub is_on_a_new_line: bool,
}

/// The signs of more than one character, the longer first. The ones that begin with `>` are read by
/// [`greater`], where an operator is expected: in types each `>` is one.
const SIGNS: [&str; 28] = [
    "...", "===", "!==", "**=", "<<=", "&&=", "||=", "??=", "=>", "==", "!=", "<=", "&&", "||",
    "??", "?.", "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "**", "<<",
];

pub(super) fn is_of_a_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$' | 0x80..)
}

/// Goes over the blanks and the comments: where the next token begins, and whether a line ended before it.
pub(super) fn skip(text: &str, from: usize) -> (usize, bool) {
    let bytes = text.as_bytes();
    let mut at = from;
    let mut lines = false;
    loop {
        match bytes.get(at) {
            Some(b'\n' | b'\r') => {
                lines = true;
                at += 1;
            }
            Some(byte) if byte.is_ascii_whitespace() || *byte == 0x0b => at += 1,
            Some(b'/') if bytes.get(at + 1) == Some(&b'/') => {
                let rest = text[at..].find('\n');
                at = rest.map_or(text.len(), |feed| at + feed);
            }
            Some(b'/') if bytes.get(at + 1) == Some(&b'*') => {
                let end = text[at + 2..].find("*/");
                let end = end.map_or(text.len(), |end| at + 2 + end + 2);
                lines |= text[at..end].contains('\n');
                at = end;
            }
            // The mark of the order of the bytes, the blank that does not break.
            Some(0xef) if text[at..].starts_with('\u{feff}') => at += 3,
            Some(0xc2) if text[at..].starts_with('\u{a0}') => at += 2,
            _ => return (at, lines),
        }
    }
}

/// The comments of a part of the text without tokens.
pub(super) fn comments(text: &str, range: Range<usize>) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut at = range.start;
    while let Some(begins) = text[at..range.end].find('/') {
        let start = at + begins;
        let rest = &text[start..range.end];
        let length = match rest.as_bytes().get(1) {
            Some(b'/') => rest.find('\n').unwrap_or(rest.len()),
            Some(b'*') => rest.find("*/").map_or(rest.len(), |end| end + 2),
            _ => {
                at = start + 1;
                continue;
            }
        };
        found.push(start..start + length);
        at = start + length;
    }
    found
}

/// The token that begins behind a place.
pub(super) fn next(text: &str, from: usize) -> Token {
    let bytes = text.as_bytes();
    let (at, is_on_a_new_line) = skip(text, from);
    let token = |kind, end: usize| Token {
        kind,
        range: at..end,
        is_on_a_new_line,
    };
    let Some(byte) = bytes.get(at).copied() else {
        return token(TokenKind::End, at);
    };
    let after = bytes.get(at + 1).copied().unwrap_or(0);
    match byte {
        b'0'..=b'9' => token(TokenKind::Number, number_end(bytes, at)),
        b'.' if after.is_ascii_digit() => token(TokenKind::Number, number_end(bytes, at)),
        b'#' if is_of_a_name(after) => token(TokenKind::Name, name_end(bytes, at + 1)),
        // `\u0061` in a name is read as a part of it.
        _ if is_of_a_name(byte) || byte == b'\\' => token(TokenKind::Name, name_end(bytes, at + 1)),
        b'"' | b'\'' => token(TokenKind::String, string_end(bytes, at)),
        b'`' => token(TokenKind::Template, at + 1),
        _ => {
            let rest = &text[at..];
            let sign = SIGNS.iter().find(|sign| rest.starts_with(**sign));
            let length = match sign {
                // `a ?.5 : b`.
                Some(&"?.") if bytes.get(at + 2).is_some_and(u8::is_ascii_digit) => 1,
                Some(sign) => sign.len(),
                None => 1,
            };
            token(TokenKind::Sign, at + length)
        }
    }
}

/// The end of the operator that begins with the `>` at a place.
pub(super) fn greater(text: &str, at: usize) -> usize {
    let signs = [">>>=", ">>>", ">>=", ">>", ">="];
    let rest = &text[at..];
    let sign = signs.iter().find(|sign| rest.starts_with(**sign));
    at + sign.map_or(1, |sign| sign.len())
}

fn name_end(bytes: &[u8], from: usize) -> usize {
    let rest = bytes[from..].iter();
    from + rest
        .take_while(|byte| is_of_a_name(**byte) || **byte == b'\\')
        .count()
}

fn number_end(bytes: &[u8], from: usize) -> usize {
    let mut at = from;
    let is_decimal = !matches!(bytes.get(from + 1), Some(b'x' | b'X' | b'b' | b'B' | b'o'));
    while let Some(byte) = bytes.get(at) {
        let is_a_sign = is_decimal
            && matches!(byte, b'+' | b'-')
            && at > from
            && matches!(bytes[at - 1], b'e' | b'E');
        // `1..toString()` has one point of the number.
        let is_a_point = *byte == b'.' && !bytes[from..at].contains(&b'.');
        if !(is_of_a_name(*byte) || is_a_sign || is_a_point) {
            break;
        }
        at += 1;
    }
    at
}

/// The end of a string: its quote, or the end of its line.
fn string_end(bytes: &[u8], from: usize) -> usize {
    let mut at = from + 1;
    while let Some(byte) = bytes.get(at) {
        match byte {
            byte if *byte == bytes[from] => return at + 1,
            b'\\' => at += 2,
            b'\n' => return at,
            _ => at += 1,
        }
    }
    bytes.len()
}

/// The end of the regular expression that begins at a place with its flags; `None`: the line has no end of one.
pub(super) fn regular_expression_end(text: &str, from: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut at = from + 1;
    let mut in_class = false;
    loop {
        match bytes.get(at)? {
            b'\\' => at += 1,
            b'[' => in_class = true,
            b']' => in_class = false,
            b'/' if !in_class => return Some(name_end(bytes, at + 1)),
            b'\n' => return None,
            _ => {}
        }
        at += 1;
    }
}

/// The place behind the template whose quote is at a place, with the code in it.
pub(super) fn template_end(text: &str, from: usize) -> usize {
    let bytes = text.as_bytes();
    let mut at = from + 1;
    // How many braces are open in each hole the place is in.
    let mut holes: Vec<usize> = Vec::new();
    while let Some(byte) = bytes.get(at) {
        match (byte, holes.last_mut()) {
            (b'\\', None) => at += 1,
            (b'`', None) => return at + 1,
            (b'$', None) if bytes.get(at + 1) == Some(&b'{') => {
                holes.push(0);
                at += 1;
            }
            (b'{', Some(open)) => *open += 1,
            (b'}', Some(0)) => {
                holes.pop();
            }
            (b'}', Some(open)) => *open -= 1,
            (b'`', Some(_)) => {
                at = template_end(text, at);
                continue;
            }
            _ => {}
        }
        at += 1;
    }
    bytes.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(text: &str) -> Vec<&str> {
        let mut found = Vec::new();
        let mut at = 0;
        loop {
            let token = next(text, at);
            if token.kind == TokenKind::End {
                return found;
            }
            at = token.range.end;
            found.push(&text[token.range]);
        }
    }

    #[test]
    fn n18_the_tokens_of_a_script() {
        assert_eq!(
            all("a?.b ?? #c /* x */ ...1.5e-3.toFixed // end\n>>= 'it\\'s'"),
            [
                "a", "?.", "b", "??", "#c", "...", "1.5e-3", ".", "toFixed", ">", ">", "=",
                "'it\\'s'"
            ]
        );
        assert_eq!(all("a?.5:0x1f_n"), ["a", "?", ".5", ":", "0x1f_n"]);
        assert_eq!(all("\u{feff}имя=é"), ["имя", "=", "é"]);
        assert!(next("a /* \n */ b", 1).is_on_a_new_line);
        assert!(!next("a /* */ b", 1).is_on_a_new_line);
    }

    #[test]
    fn n18_the_ends_of_signs_and_regular_expressions() {
        assert_eq!(greater(">>>= 1", 0), 4);
        assert_eq!(greater("> 1", 0), 1);
        assert_eq!(regular_expression_end("/[/]\\//gi.test", 0), Some(9));
        assert_eq!(regular_expression_end("/ 2\n/", 0), None);
        let template = "`a${ {b: `}`} }\\``;";
        assert_eq!(template_end(template, 0), template.len() - 1);
    }
}

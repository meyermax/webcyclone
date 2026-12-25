//! The words and the signs of a file of TypeScript or JavaScript, as much of the language as the routes of a server need:
//! comments are left out, a string is what it says.

/// What a token is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Name,
    /// A string or a template; `${id}` of a template is `{id}`.
    Text(String),
    Number,
    /// A regular expression.
    Pattern,
    Sign(char),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Token<'a> {
    pub kind: Kind,
    /// As it is in the text.
    pub text: &'a str,
    pub start: usize,
}

impl Token<'_> {
    pub fn is(&self, sign: char) -> bool {
        self.kind == Kind::Sign(sign)
    }

    pub fn is_name(&self, name: &str) -> bool {
        self.kind == Kind::Name && self.text == name
    }

    pub fn end(&self) -> usize {
        self.start + self.text.len()
    }
}

fn is_of_a_name(letter: char) -> bool {
    letter.is_alphanumeric() || matches!(letter, '_' | '$' | '#')
}

pub(super) fn tokens(text: &str) -> Vec<Token<'_>> {
    let mut tokens: Vec<Token<'_>> = Vec::new();
    let mut at = 0;
    while let Some(letter) = text[at..].chars().next() {
        let rest = &text[at..];
        let (kind, length) = match letter {
            _ if letter.is_whitespace() => (None, letter.len_utf8()),
            '/' if rest.starts_with("//") => (None, rest.find('\n').unwrap_or(rest.len())),
            '/' if rest.starts_with("/*") => {
                let end = rest[2..].find("*/").map(|end| end + 4);
                (None, end.unwrap_or(rest.len()))
            }
            '/' if begins_a_pattern(tokens.last()) => match length_of_a_pattern(rest) {
                Some(length) => (Some(Kind::Pattern), length),
                None => (Some(Kind::Sign('/')), 1),
            },
            '\'' | '"' => {
                let (said, length) = string(rest, letter);
                (Some(Kind::Text(said)), length)
            }
            '`' => {
                let (said, length) = template(rest);
                (Some(Kind::Text(said)), length)
            }
            _ if letter.is_ascii_digit() => {
                let end = rest.find(|letter: char| !is_of_a_name(letter) && letter != '.');
                (Some(Kind::Number), end.unwrap_or(rest.len()))
            }
            _ if is_of_a_name(letter) => {
                let end = rest.find(|letter: char| !is_of_a_name(letter));
                (Some(Kind::Name), end.unwrap_or(rest.len()))
            }
            _ => (Some(Kind::Sign(letter)), letter.len_utf8()),
        };
        if let Some(kind) = kind {
            tokens.push(Token {
                kind,
                text: &rest[..length],
                start: at,
            });
        }
        at += length;
    }
    tokens
}

/// After a value a `/` divides it.
fn begins_a_pattern(last: Option<&Token<'_>>) -> bool {
    let Some(last) = last else {
        return true;
    };
    match last.kind {
        Kind::Name => matches!(
            last.text,
            "return" | "case" | "typeof" | "in" | "of" | "await"
        ),
        Kind::Sign(sign) => !matches!(sign, ')' | ']' | '}'),
        Kind::Text(_) | Kind::Number | Kind::Pattern => false,
    }
}

/// `None`: the line ends before it does, so it is none.
fn length_of_a_pattern(rest: &str) -> Option<usize> {
    let mut is_in_a_class = false;
    let mut letters = rest.char_indices().skip(1);
    while let Some((at, letter)) = letters.next() {
        match letter {
            '\n' => return None,
            '\\' => {
                letters.next();
            }
            '[' => is_in_a_class = true,
            ']' => is_in_a_class = false,
            '/' if !is_in_a_class => {
                let flags = rest[at + 1..].find(|letter: char| !letter.is_alphanumeric());
                return Some(flags.map_or(rest.len(), |flags| at + 1 + flags));
            }
            _ => {}
        }
    }
    None
}

/// What a string says, and how long it is with its quotes; one without an end goes to the end of its line.
fn string(rest: &str, quote: char) -> (String, usize) {
    let mut said = String::new();
    let mut letters = rest.char_indices().skip(1);
    while let Some((at, letter)) = letters.next() {
        match letter {
            '\n' => return (said, at),
            '\\' => said.extend(letters.next().map(|(_, letter)| letter)),
            _ if letter == quote => return (said, at + 1),
            _ => said.push(letter),
        }
    }
    (said, rest.len())
}

fn template(rest: &str) -> (String, usize) {
    let mut said = String::new();
    let mut depth = 0_usize;
    let mut letters = rest.char_indices().skip(1).peekable();
    while let Some((at, letter)) = letters.next() {
        match letter {
            '\\' => said.extend(letters.next().map(|(_, letter)| letter)),
            '`' if depth == 0 => return (said, at + 1),
            '$' if depth == 0 && letters.next_if(|(_, next)| *next == '{').is_some() => {
                depth = 1;
                said.push('{');
            }
            '{' if depth > 0 => {
                depth += 1;
                said.push(letter);
            }
            '}' if depth > 0 => {
                depth -= 1;
                said.push(letter);
            }
            _ => said.push(letter),
        }
    }
    (said, rest.len())
}

/// The token that closes the bracket at `open`; the last one when nothing does.
pub(super) fn closing(tokens: &[Token<'_>], open: usize) -> usize {
    let mut depth = 0_usize;
    for (at, token) in tokens.iter().enumerate().skip(open) {
        match token.kind {
            Kind::Sign('(' | '[' | '{') => depth += 1,
            Kind::Sign(')' | ']' | '}') => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return at;
                }
            }
            _ => {}
        }
    }
    tokens.len().saturating_sub(1)
}

/// What is between the brackets that `open` begins, cut at the commas.
pub(super) fn inside<'t, 'a>(tokens: &'t [Token<'a>], open: usize) -> Vec<&'t [Token<'a>]> {
    let end = closing(tokens, open);
    let mut parts = Vec::new();
    let (mut from, mut at) = (open + 1, open + 1);
    while at < end {
        match tokens[at].kind {
            Kind::Sign('(' | '[' | '{') => at = closing(tokens, at),
            Kind::Sign(',') => {
                parts.push(&tokens[from..at]);
                from = at + 1;
            }
            _ => {}
        }
        at += 1;
    }
    // A comma at the end begins nothing.
    if from < end {
        parts.push(&tokens[from..end]);
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> Vec<String> {
        let tokens = tokens(text).into_iter();
        tokens
            .map(|token| match token.kind {
                Kind::Text(said) => format!("'{said}'"),
                _ => token.text.to_owned(),
            })
            .collect()
    }

    /// R29: the comments go, the strings say what they are, a template names its parts, and a sign of a division begins no
    /// regular expression.
    #[test]
    fn r29_the_tokens_of_a_file() {
        let text = "// @Get('no')\n@Get(\"it\\'s\") /* ' */ a(`/x/${b.c({d: 1})}/y`) / 2 / 3";
        let expected = [
            "@",
            "Get",
            "(",
            "'it's'",
            ")",
            "a",
            "(",
            "'/x/{b.c({d: 1})}/y'",
            ")",
            "/",
            "2",
            "/",
            "3",
        ];
        assert_eq!(said(text), expected);
        assert_eq!(
            said("x = /['\"/]+/gi; y"),
            ["x", "=", "/['\"/]+/gi", ";", "y"]
        );
        // A quote without its end goes no further than its line.
        assert_eq!(said("'a\nb"), ["'a'", "b"]);
        let last = tokens("a 'б' c").pop().unwrap();
        assert_eq!((last.start, last.end()), (7, 8));
    }

    /// R29: the arguments of a call, with the commas of what is inside of them.
    #[test]
    fn r29_what_is_between_brackets() {
        let tokens = tokens("f('a', [b, c], (d, e) => { f(g, h); },)");
        let parts = inside(&tokens, 1);
        let firsts = parts.iter().map(|part| (part[0].text, part.len()));
        assert_eq!(
            firsts.collect::<Vec<_>>(),
            [("'a'", 1), ("[", 5), ("(", 16)]
        );
        assert_eq!(inside(&super::tokens("f()"), 1).len(), 0);
        assert_eq!(closing(&super::tokens("f(a"), 1), 2);
    }
}

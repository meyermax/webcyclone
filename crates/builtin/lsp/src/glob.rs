//! The glob patterns of the file watchers that the server registers (LSP 3.17, `GlobPattern`): `*`, `?`,
//! `**`, `{a,b}`, `[a-z]` and `[!a]`.
//!
//! The server writes some of them in lower case on systems where names have no case: so does the match.

/// One pattern with its alternatives spelled out.
#[derive(Clone, Debug)]
pub(crate) struct Glob {
    alternatives: Vec<Vec<Token>>,
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Character(char),
    /// `?`
    One,
    /// `*`: anything without `/`.
    Star,
    /// `**/`: nothing, or anything that ends with `/`.
    Directories,
    /// `**` at the end: anything.
    Everything,
    Class {
        negated: bool,
        ranges: Vec<(char, char)>,
    },
}

/// Names of files on macOS and Windows do not have a case.
const IGNORES_CASE: bool = cfg!(any(target_os = "macos", windows));

impl Glob {
    pub(crate) fn new(pattern: &str) -> Self {
        let alternatives = expand(pattern).iter().map(|one| tokens(one)).collect();
        Self { alternatives }
    }

    pub(crate) fn matches(&self, path: &str) -> bool {
        let path: Vec<char> = path.chars().map(fold).collect();
        self.alternatives
            .iter()
            .any(|tokens| matches(tokens, &path))
    }
}

fn fold(character: char) -> char {
    match IGNORES_CASE {
        true => character.to_lowercase().next().unwrap_or(character),
        false => character,
    }
}

/// `a{b,c}d` is `abd` and `acd`.
fn expand(pattern: &str) -> Vec<String> {
    let characters: Vec<char> = pattern.chars().collect();
    let Some(open) = characters.iter().position(|character| *character == '{') else {
        return vec![pattern.to_owned()];
    };
    let mut depth = 0;
    let mut parts = Vec::new();
    let mut start = open + 1;
    for (index, character) in characters.iter().enumerate().skip(open) {
        match character {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    parts.push(characters[start..index].iter().collect::<String>());
                    let before: String = characters[..open].iter().collect();
                    let after: String = characters[index + 1..].iter().collect();
                    return parts
                        .iter()
                        .flat_map(|part| expand(&format!("{before}{part}{after}")))
                        .collect();
                }
            }
            ',' if depth == 1 => {
                parts.push(characters[start..index].iter().collect::<String>());
                start = index + 1;
            }
            _ => {}
        }
    }
    // A `{` that is never closed is a character.
    vec![pattern.to_owned()]
}

fn tokens(pattern: &str) -> Vec<Token> {
    let characters: Vec<char> = pattern.chars().collect();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < characters.len() {
        let character = characters[index];
        index += 1;
        match character {
            '*' if characters.get(index) == Some(&'*') => {
                index += 1;
                match characters.get(index) {
                    Some('/') => {
                        index += 1;
                        tokens.push(Token::Directories);
                    }
                    _ => tokens.push(Token::Everything),
                }
            }
            '*' => tokens.push(Token::Star),
            '?' => tokens.push(Token::One),
            '[' => match class(&characters[index..]) {
                Some((token, length)) => {
                    tokens.push(token);
                    index += length;
                }
                None => tokens.push(Token::Character('[')),
            },
            character => tokens.push(Token::Character(fold(character))),
        }
    }
    tokens
}

/// `[!a-z_]` after the `[`: the token and how many characters it took, with the `]`.
fn class(characters: &[char]) -> Option<(Token, usize)> {
    let negated = matches!(characters.first(), Some('!' | '^'));
    let mut index = usize::from(negated);
    let mut ranges = Vec::new();
    while index < characters.len() {
        let character = characters[index];
        if character == ']' && !ranges.is_empty() {
            return Some((Token::Class { negated, ranges }, index + 1));
        }
        if characters.get(index + 1) == Some(&'-')
            && characters.get(index + 2).is_some_and(|end| *end != ']')
        {
            ranges.push((fold(character), fold(characters[index + 2])));
            index += 3;
        } else {
            ranges.push((fold(character), fold(character)));
            index += 1;
        }
    }
    None
}

fn matches(tokens: &[Token], path: &[char]) -> bool {
    let Some((token, rest)) = tokens.split_first() else {
        return path.is_empty();
    };
    match token {
        Token::Character(expected) => path.first() == Some(expected) && matches(rest, &path[1..]),
        Token::One => path.first().is_some_and(|c| *c != '/') && matches(rest, &path[1..]),
        Token::Class { negated, ranges } => path.first().is_some_and(|character| {
            let inside = ranges
                .iter()
                .any(|(low, high)| low <= character && character <= high);
            *character != '/' && inside != *negated && matches(rest, &path[1..])
        }),
        Token::Star => {
            let end = path.iter().position(|c| *c == '/').unwrap_or(path.len());
            (0..=end).any(|taken| matches(rest, &path[taken..]))
        }
        Token::Directories => {
            let ends = path.iter().enumerate().filter(|(_, c)| **c == '/');
            matches(rest, path)
                || ends
                    .into_iter()
                    .any(|(slash, _)| matches(rest, &path[slash + 1..]))
        }
        Token::Everything => (0..=path.len()).any(|taken| matches(rest, &path[taken..])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav1_the_patterns_of_the_server_match_the_files_they_are_about() {
        for (pattern, path, expected) in [
            ("/work/app/**/*", "/work/app/src/a.ts", true),
            ("/work/app/**/*", "/work/app/a.ts", true),
            ("/work/app/**/*", "/work/other/a.ts", false),
            ("**/*.{ts,tsx}", "/work/a/b.tsx", true),
            ("**/*.{ts,tsx}", "/work/a/b.js", false),
            ("**/tsconfig.json", "/tsconfig.json", true),
            ("/a/*.ts", "/a/b/c.ts", false),
            ("/a/?.ts", "/a/b.ts", true),
            ("/a/[abc].ts", "/a/b.ts", true),
            ("/a/[!abc].ts", "/a/b.ts", false),
            ("/a/[a-c]x.ts", "/a/cx.ts", true),
            ("/a/**", "/a/b/c/d", true),
            ("/работа/**/*.ts", "/работа/😀/файл.ts", true),
            ("/a/{b,{c,d}}/e", "/a/d/e", true),
            ("/a/{b", "/a/{b", true),
        ] {
            assert_eq!(
                Glob::new(pattern).matches(path),
                expected,
                "{pattern} {path}"
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn nav1_a_pattern_in_lower_case_matches_on_a_system_without_case() {
        let glob = Glob::new("/users/me/work/app/**/*");
        assert!(glob.matches("/Users/me/Work/app/src/A.ts"));
    }
}

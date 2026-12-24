//! What a replacement of a regular expression says (E14, ED-71 of the list of the reference): `$1` and `${1}` are groups by
//! their numbers, `${name}` by their names, `$0` is the match; `\l` and `\u` turn the next character into a small or a
//! capital letter, `\L` and `\U` all of them up to `\E`; `\n`, `\t`, `\r` and `\u0416` are characters. `$$`, `\$` and
//! `\\` are the characters themselves. The number of a group is as long as there is such a group: with one group, `$12` is
//! the first one and a `2`.

use std::{iter::Peekable, str::Chars};

/// The groups of an expression by their numbers, each with its name if it has one; the first one is the whole match.
pub type Groups<'a> = [Option<&'a str>];

/// A replacement that can be made.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Template {
    pieces: Vec<Piece>,
}

/// A group the expression does not have, or a `$` or a `\` that says nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadTemplate;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Piece {
    Text(String),
    Group(usize),
    Case(Case),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    /// The next character: `\l`, `\u`.
    NextLower,
    NextUpper,
    /// Everything up to [`Case::End`]: `\L`, `\U`.
    Lower,
    Upper,
    /// `\E`.
    End,
}

/// Reads a replacement of an expression with these groups.
pub fn parse(written: &str, groups: &Groups<'_>) -> Result<Template, BadTemplate> {
    let mut template = Template::default();
    let mut characters = written.chars().peekable();
    while let Some(character) = characters.next() {
        let piece = match character {
            '$' => group(&mut characters, groups)?,
            '\\' => escape(&mut characters)?,
            other => Piece::Text(other.to_string()),
        };
        match (template.pieces.last_mut(), piece) {
            (Some(Piece::Text(last)), Piece::Text(more)) => last.push_str(&more),
            (_, piece) => template.pieces.push(piece),
        }
    }
    Ok(template)
}

/// What follows a `$`.
fn group(characters: &mut Peekable<Chars<'_>>, groups: &Groups<'_>) -> Result<Piece, BadTemplate> {
    match characters.next() {
        Some('$') => Ok(Piece::Text("$".into())),
        Some('{') => {
            let mut name = String::new();
            loop {
                match characters.next().ok_or(BadTemplate)? {
                    '}' => break,
                    other => name.push(other),
                }
            }
            let by_name = groups
                .iter()
                .position(|known| *known == Some(name.as_str()));
            let by_number = || {
                let number = name.parse::<usize>().ok();
                number.filter(|number| *number < groups.len())
            };
            by_name
                .or_else(by_number)
                .map(Piece::Group)
                .ok_or(BadTemplate)
        }
        Some(first) => {
            let is_a_group = |number: &usize| *number < groups.len();
            let digit = first.to_digit(10).ok_or(BadTemplate)? as usize;
            let mut number = Some(digit).filter(is_a_group).ok_or(BadTemplate)?;
            while let Some(digit) = characters.peek().and_then(|next| next.to_digit(10)) {
                let longer = number * 10 + digit as usize;
                if number == 0 || !is_a_group(&longer) {
                    break;
                }
                number = longer;
                characters.next();
            }
            Ok(Piece::Group(number))
        }
        None => Err(BadTemplate),
    }
}

/// What follows a `\`.
fn escape(characters: &mut Peekable<Chars<'_>>) -> Result<Piece, BadTemplate> {
    Ok(match characters.next().ok_or(BadTemplate)? {
        'n' => Piece::Text("\n".into()),
        't' => Piece::Text("\t".into()),
        'r' => Piece::Text("\r".into()),
        'l' => Piece::Case(Case::NextLower),
        'u' => match code_of(characters) {
            Some(character) => Piece::Text(character.to_string()),
            None => Piece::Case(Case::NextUpper),
        },
        'L' => Piece::Case(Case::Lower),
        'U' => Piece::Case(Case::Upper),
        'E' => Piece::Case(Case::End),
        other => Piece::Text(other.to_string()),
    })
}

/// The character of the four hexadecimal digits that come next, if they do; they are taken then.
fn code_of(characters: &mut Peekable<Chars<'_>>) -> Option<char> {
    let mut ahead = characters.clone();
    let mut code = 0;
    for _ in 0..4 {
        code = code * 16 + ahead.next()?.to_digit(16)?;
    }
    let character = char::from_u32(code)?;
    *characters = ahead;
    Some(character)
}

impl Template {
    /// A text that is put as it is.
    pub fn of(text: &str) -> Self {
        Self {
            pieces: vec![Piece::Text(text.to_owned())],
        }
    }

    /// The text with the groups of a match; a group that took no part in it is empty.
    pub fn expand<'t>(&self, group: impl Fn(usize) -> Option<&'t str>) -> String {
        let mut written = Written::default();
        for piece in &self.pieces {
            match piece {
                Piece::Text(text) => written.push(text),
                Piece::Group(number) => written.push(group(*number).unwrap_or_default()),
                Piece::Case(Case::NextLower) => written.next = Some(false),
                Piece::Case(Case::NextUpper) => written.next = Some(true),
                Piece::Case(Case::Lower) => written.all = Some(false),
                Piece::Case(Case::Upper) => written.all = Some(true),
                Piece::Case(Case::End) => written.all = None,
            }
        }
        written.text
    }
}

/// A text that is written with changes of the case: whether to capitals.
#[derive(Default)]
struct Written {
    text: String,
    next: Option<bool>,
    all: Option<bool>,
}

impl Written {
    fn push(&mut self, text: &str) {
        for character in text.chars() {
            match self.next.take().or(self.all) {
                Some(true) => self.text.extend(character.to_uppercase()),
                Some(false) => self.text.extend(character.to_lowercase()),
                None => self.text.push(character),
            }
        }
    }
}

/// `new` in the case of the text it replaces (Preserve case): the first letter as the first one of `found`, the others all
/// capitals or all small when the ones of `found` are, else as they are written. `getUser` for `fetchUser` keeps the
/// capital inside.
pub fn in_the_case_of(found: &str, new: &str) -> String {
    let mut letters = new.chars();
    let (Some(of_found), Some(first)) = (found.chars().next(), letters.next()) else {
        return new.to_owned();
    };
    let rest = letters.as_str();
    let mut written = Written {
        next: Some(of_found.is_uppercase()),
        ..Written::default()
    };
    written.push(first.encode_utf8(&mut [0; 4]));
    let (mut all_upper, mut all_lower) = is_in_one_case(&found[of_found.len_utf8()..]);
    if found.chars().count() == 1 {
        // One letter says nothing of the others.
        (all_upper, all_lower) = (false, false);
    } else if all_upper && all_lower {
        // No other letter: the first one speaks for all.
        (all_upper, all_lower) = (of_found.is_uppercase(), of_found.is_lowercase());
    }
    let (rest_upper, rest_lower) = is_in_one_case(rest);
    written.all = if all_upper {
        Some(true)
    } else if all_lower && (rest_upper || rest_lower) {
        Some(false)
    } else {
        None
    };
    written.push(rest);
    written.text
}

/// Whether the letters of a text are all capitals, and whether they are all small; both without a letter.
fn is_in_one_case(text: &str) -> (bool, bool) {
    let letters = || text.chars().filter(|character| character.is_alphabetic());
    (
        letters().all(char::is_uppercase),
        letters().all(char::is_lowercase),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `written` makes of a match with these groups: the name and the text of each, the match first.
    fn made(groups: &[(Option<&str>, Option<&str>)], written: &str) -> Result<String, BadTemplate> {
        let names: Vec<_> = groups.iter().map(|(name, _)| *name).collect();
        let template = parse(written, &names)?;
        Ok(template.expand(|number| groups[number].1))
    }

    /// ED-3, E14: groups by number and by name, the match itself; the characters that say something else are written with
    /// a `\` or twice.
    #[test]
    fn e14_a_replacement_has_groups_by_number_and_by_name() {
        let groups = [
            (None, Some("one-two")),
            (None, Some("one")),
            (Some("last"), Some("two")),
        ];
        let of = |written: &str| made(&groups, written).unwrap();
        assert_eq!(of("$2-$1"), "two-one");
        assert_eq!(of("${last}s, ${1}st"), "twos, onest");
        assert_eq!(of("[$0]"), "[one-two]");
        assert_eq!(of(r"$$1 \$1 \\ \t\n"), "$1 $1 \\ \t\n");
        assert_eq!(of(r"\u0416\."), "Ж.");
        // A number is as long as there is such a group.
        assert_eq!(of("$12"), "one2");
        let eleven = "0abcdefghijk".split("").filter(|letter| !letter.is_empty());
        let eleven: Vec<_> = eleven.map(|letter| (None, Some(letter))).collect();
        assert_eq!(made(&eleven, "$11$1").unwrap(), "ka");
        assert_eq!(made(&eleven, "$01").unwrap(), "01");
        // A group that took no part is empty.
        let one_of_two = [(None, Some("b")), (None, None), (None, Some("b"))];
        assert_eq!(made(&one_of_two, "<$1$2>").unwrap(), "<b>");
    }

    /// E14, ED-71: `\l`, `\u`, `\L`, `\U` and `\E` change the case of what follows, groups and Cyrillic too.
    #[test]
    fn e14_a_replacement_changes_the_case_of_its_groups() {
        let groups = [Some("первый SECOND"), Some("первый"), Some("SECOND")];
        let of = |written: &str| made(&groups.map(|text| (None, text)), written).unwrap();
        assert_eq!(of(r"\u$1 \l$2"), "Первый sECOND");
        assert_eq!(of(r"\U$1\E \L$2\E X"), "ПЕРВЫЙ second X");
        assert_eq!(of(r"\u\L$2"), "Second", "the next one, then all of them");
        assert_eq!(of(r"get\u$1"), "getПервый");
        assert_eq!(of(r"\U$1"), "ПЕРВЫЙ", "up to the end");
        // Not four hexadecimal digits: the next character is a capital.
        assert_eq!(of(r"\udef"), "Def");
    }

    /// E14: what no group answers is said, not written into the text.
    #[test]
    fn e14_a_replacement_that_says_nothing_is_refused() {
        for written in ["$2", "$", "$x", "${name}", "${1", "${7}", "\\"] {
            let groups = [(None, Some("a")), (None, Some("a"))];
            assert_eq!(made(&groups, written), Err(BadTemplate), "{written}");
        }
    }

    /// E14, Preserve case: the new text has the case of the one it replaces.
    #[test]
    fn e14_a_replacement_keeps_the_case_of_the_match() {
        for (found, new, expected) in [
            ("user", "client", "client"),
            ("User", "client", "Client"),
            ("USER", "client", "CLIENT"),
            ("user", "CLIENT", "client"),
            ("user", "Client", "client"),
            ("User", "CLIENT", "Client"),
            // Capitals inside: the ones of the new text stay, but for a match in capitals.
            ("user", "bigClient", "bigClient"),
            ("User", "bigClient", "BigClient"),
            ("USER", "bigClient", "BIGCLIENT"),
            ("userName", "client", "client"),
            ("UserName", "client", "Client"),
            ("UserName", "CLIENT", "CLIENT"),
            // One letter says how the first one is written; a letter and digits speak for all of them.
            ("U", "client", "Client"),
            ("U1", "client", "CLIENT"),
            ("u1", "Client", "client"),
            ("1", "Client", "client"),
            ("Цена", "стоимость", "Стоимость"),
            ("ЦЕНА", "стоимость", "СТОИМОСТЬ"),
            ("user", "", ""),
        ] {
            assert_eq!(in_the_case_of(found, new), expected, "{found} -> {new}");
        }
    }
}

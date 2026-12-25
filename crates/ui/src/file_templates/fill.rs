//! What a template says (U32, docs/decisions/0193): `${NAME}` and the other names in capitals are replaced, everything
//! else is a text as it is, `${name}` of a template literal of TypeScript too. `#parse("File Header.ts")` on a line of
//! its own is the text of an include.

use std::collections::BTreeMap;

use crate::editor::templates::live::Now;

/// So many includes may be one in another: two that name each other end too.
const DEEPEST: usize = 5;

/// What a variable of a template is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Values(BTreeMap<String, String>);

/// A piece of a text: what it is and where the next one begins.
enum Piece<'a> {
    Text(&'a str),
    Variable(&'a str),
}

/// The pieces of a text, in their order.
fn pieces(mut text: &str) -> Vec<Piece<'_>> {
    let mut pieces = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find("${").map(|at| from + at) {
        let inside = &text[at + 2..];
        let end = inside.find('}').filter(|end| is_name(&inside[..*end]));
        match end {
            Some(end) => {
                pieces.push(Piece::Text(&text[..at]));
                pieces.push(Piece::Variable(&inside[..end]));
                text = &inside[end + 1..];
                from = 0;
            }
            None => from = at + 2,
        }
    }
    pieces.push(Piece::Text(text));
    pieces
}

/// `NAME`, `DIR_PATH`, `TICKET_2`.
fn is_name(name: &str) -> bool {
    let is_of_one = |byte: u8| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_';
    name.starts_with(|first: char| first.is_ascii_uppercase()) && name.bytes().all(is_of_one)
}

/// The variables of a text, each once, in their order.
pub fn variables(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    for piece in pieces(text) {
        if let Piece::Variable(name) = piece
            && !found.contains(&name)
        {
            found.push(name);
        }
    }
    found
}

/// A text that a template gives as it is: what looks like a variable is none.
pub fn as_it_is(text: &str) -> String {
    let pieces = pieces(text).into_iter().map(|piece| match piece {
        Piece::Text(text) => text.to_owned(),
        Piece::Variable(name) => format!("${{DS}}{{{name}}}"),
    });
    pieces.collect()
}

/// The text with its includes; `include` finds one by its name. The error is the name of one that is not there, or that
/// is deeper than [`DEEPEST`].
pub fn with_includes(
    text: &str,
    include: &dyn Fn(&str) -> Option<String>,
) -> Result<String, String> {
    fn go(
        text: &str,
        include: &dyn Fn(&str) -> Option<String>,
        left: usize,
    ) -> Result<String, String> {
        let mut whole = String::with_capacity(text.len());
        for line in text.split_inclusive('\n') {
            let Some(name) = included(line) else {
                whole.push_str(line);
                continue;
            };
            let found = include(name).filter(|_| left > 0);
            let found = found.ok_or_else(|| name.to_owned())?;
            let found = go(&found, include, left - 1)?;
            whole.push_str(found.trim_end_matches(['\r', '\n']));
            // The line break of the line that names it.
            whole.push_str(&line[line.trim_end_matches(['\r', '\n']).len()..]);
        }
        Ok(whole)
    }
    go(text, include, DEEPEST)
}

/// The name of the include of a line.
fn included(line: &str) -> Option<&str> {
    let inside = line.trim().strip_prefix("#parse(")?.strip_suffix(')')?;
    inside.trim().strip_prefix('"')?.strip_suffix('"')
}

impl Values {
    /// The variables every template has, for the file `path` of the project `project`.
    pub fn of(name: &str, directory: &str, project: &str, user: &str, now: &Now) -> Self {
        let words = words(name);
        let joined = |with: &str| {
            let words = words.iter().map(|word| word.to_lowercase());
            words.collect::<Vec<_>>().join(with)
        };
        let pascal: String = words.iter().map(|word| capitalized(word)).collect();
        let camel = {
            let mut words = words.iter();
            let first = words.next().map(|word| word.to_lowercase());
            let others = words.map(|word| capitalized(word));
            first.into_iter().chain(others).collect()
        };
        let (year, month, day) = (now.year, now.month, now.day);
        let (hour, minute) = (now.hour, now.minute);
        let values = [
            ("NAME", name.to_owned()),
            ("NAME_PASCAL", pascal),
            ("NAME_CAMEL", camel),
            ("NAME_KEBAB", joined("-")),
            ("NAME_SNAKE", joined("_")),
            ("DIR_PATH", directory.to_owned()),
            ("PROJECT_NAME", project.to_owned()),
            ("USER", user.to_owned()),
            ("DATE", format!("{year}-{month:02}-{day:02}")),
            ("TIME", format!("{hour:02}:{minute:02}")),
            ("YEAR", year.to_string()),
            ("MONTH", format!("{month:02}")),
            ("DAY", format!("{day:02}")),
            ("HOUR", format!("{hour:02}")),
            ("MINUTE", format!("{minute:02}")),
            ("DS", "$".to_owned()),
        ];
        Self(values.map(|(name, value)| (name.to_owned(), value)).into())
    }

    pub fn set(&mut self, name: &str, value: &str) {
        self.0.insert(name.to_owned(), value.to_owned());
    }

    pub fn has(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }

    /// The text with the values of its variables; one that nobody knows stays as it is.
    pub fn fill(&self, text: &str) -> String {
        let pieces = pieces(text).into_iter().map(|piece| match piece {
            Piece::Text(text) => text.to_owned(),
            Piece::Variable(name) => match self.0.get(name) {
                Some(value) => value.clone(),
                None => format!("${{{name}}}"),
            },
        });
        pieces.collect()
    }
}

/// The words of a name: `user-profile`, `userProfile` and `UserProfile` have two, `HTTPServer` too.
fn words(name: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let letters: Vec<char> = name.chars().collect();
    let mut begins = true;
    for (at, letter) in letters.iter().enumerate() {
        if !letter.is_alphanumeric() {
            begins = true;
            continue;
        }
        let before = at.checked_sub(1).map(|before| letters[before]);
        let after = letters.get(at + 1);
        let is_a_start = letter.is_uppercase()
            && before.is_some_and(|before| {
                !before.is_uppercase() || after.is_some_and(|after| after.is_lowercase())
            });
        match words.last_mut() {
            Some(word) if !begins && !is_a_start => word.push(*letter),
            _ => words.push(letter.to_string()),
        }
        begins = false;
    }
    words
}

fn capitalized(word: &str) -> String {
    let mut letters = word.chars();
    let first = letters.next().map(|first| first.to_uppercase().to_string());
    let others = letters.as_str().to_lowercase();
    first.unwrap_or_default() + &others
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(name: &str) -> Values {
        let now = Now {
            year: 2026,
            month: 1,
            day: 5,
            hour: 9,
            minute: 7,
            second: 3,
        };
        Values::of(name, "src/users", "shop", "max", &now)
    }

    /// UI-57: the names in capitals are the variables; what is a template literal of the code stays.
    #[test]
    fn u32_ui57_the_variables_are_replaced_and_the_code_is_not() {
        let values = values("user-profile");
        for (template, filled) in [
            ("${NAME}", "user-profile"),
            ("class ${NAME_PASCAL} {}", "class UserProfile {}"),
            ("const ${NAME_CAMEL};", "const userProfile;"),
            ("${NAME_KEBAB}/${NAME_SNAKE}", "user-profile/user_profile"),
            ("${DIR_PATH} of ${PROJECT_NAME}", "src/users of shop"),
            ("${USER} ${DATE} ${TIME}", "max 2026-01-05 09:07"),
            (
                "${YEAR}.${MONTH}.${DAY} ${HOUR}-${MINUTE}",
                "2026.01.05 09-07",
            ),
            ("`${name} ${NAME}`", "`${name} user-profile`"),
            ("`${a + ${NAME}}`", "`${a + user-profile}`"),
            ("${DS}{NAME} $NAME ${", "${NAME} $NAME ${"),
            ("${TICKET}", "${TICKET}"),
            ("no variables\n", "no variables\n"),
        ] {
            assert_eq!(values.fill(template), filled, "{template}");
        }
        assert!(values.has("NAME") && !values.has("TICKET"));
    }

    #[test]
    fn u32_ui57_a_name_has_words() {
        for (name, pascal, kebab) in [
            ("users", "Users", "users"),
            ("UserProfile", "UserProfile", "user-profile"),
            ("userProfile2", "UserProfile2", "user-profile2"),
            ("HTTPServer", "HttpServer", "http-server"),
            ("user_profile page", "UserProfilePage", "user-profile-page"),
            ("профиль", "Профиль", "профиль"),
            ("", "", ""),
        ] {
            let values = values(name);
            assert_eq!(values.fill("${NAME_PASCAL}"), pascal);
            assert_eq!(values.fill("${NAME_KEBAB}"), kebab);
        }
    }

    #[test]
    fn u32_ui57_the_variables_of_a_text_are_found_once() {
        let text = "${B} ${A} ${B} ${a} ${A_1} ${1A} ${} ${A";
        assert_eq!(variables(text), ["B", "A", "A_1"]);
    }

    /// UI-57, Save File as Template: the template of a text gives the same text.
    #[test]
    fn u32_ui57_the_template_of_a_text_gives_the_text() {
        let text = "const a = `${NAME} ${name} ${DS}`;\n";
        let template = as_it_is(text);
        assert_ne!(template, text);
        assert_eq!(values("x").fill(&template), text);
    }

    /// UI-57, Includes: a line that names one is its text; one that is not there is said, and so is a circle.
    #[test]
    fn u32_ui57_an_include_is_a_text_of_a_line() {
        let include = |name: &str| match name {
            "Header" => Some("// ${USER}\n// ${DATE}\n".to_owned()),
            "Both" => Some("#parse(\"Header\")\n// both\n".to_owned()),
            "Round" => Some("#parse(\"Round\")\n".to_owned()),
            _ => None,
        };
        let whole = |text: &str| with_includes(text, &include);
        let header = "// ${USER}\n// ${DATE}";
        let text = "#parse(\"Header\")\r\nlet a;\n";
        assert_eq!(whole(text), Ok(format!("{header}\r\nlet a;\n")));
        assert_eq!(
            whole("a\n  #parse( \"Both\" )"),
            Ok(format!("a\n{header}\n// both"))
        );
        assert_eq!(
            whole("a #parse(\"Header\")"),
            Ok("a #parse(\"Header\")".into())
        );
        assert_eq!(whole("#parse(\"None\")\n"), Err("None".into()));
        assert_eq!(whole("#parse(\"Round\")"), Err("Round".into()));

        // One in another, as deep as it may be, and one more.
        let deep = |name: &str| {
            let at: usize = name.parse().ok()?;
            Some(format!("#parse(\"{}\")\n", at - 1))
                .filter(|_| at > 1)
                .or(Some("end\n".into()))
        };
        let of = |depth: usize| with_includes(&format!("#parse(\"{depth}\")\n"), &deep);
        assert_eq!(of(DEEPEST), Ok("end\n".into()));
        assert_eq!(of(DEEPEST + 1), Err("1".into()));
    }
}

//! The code that a service offers to go on with (L9, LG-119, LG-120, LG-131, docs/decisions/0211): what of it is taken by a
//! word and by a line, what is left of it while a person types the same, and the files that no service may see. Who makes
//! the code is not known here.

/// How many bytes a word more takes: the spaces before it and the letters of it, or one sign.
pub fn next_word(text: &str) -> usize {
    let is_of_a_word = |letter: char| letter.is_alphanumeric() || letter == '_';
    let spaces = text.len() - text.trim_start().len();
    let rest = &text[spaces..];
    let Some(first) = rest.chars().next() else {
        return text.len();
    };
    match is_of_a_word(first) {
        true => {
            spaces
                + rest
                    .find(|letter| !is_of_a_word(letter))
                    .unwrap_or(rest.len())
        }
        false => spaces + first.len_utf8(),
    }
}

/// The rest of the line, and with nothing left of it the break and the next line.
pub fn next_line(text: &str) -> usize {
    let from = text.len() - text.trim_start_matches(['\n', '\r']).len();
    text[from..].find('\n').map_or(text.len(), |end| from + end)
}

/// What is left of a suggestion after a person typed; `None`: they write something else, or all of it is there.
pub fn after_typing<'a>(suggestion: &'a str, typed: &str) -> Option<&'a str> {
    suggestion
        .strip_prefix(typed)
        .filter(|rest| !rest.is_empty())
}

/// The signs that an editor closes by itself: a suggestion stands before them.
pub fn is_closing(rest: &str) -> bool {
    let mut letters = rest.chars();
    letters.all(|letter| letter.is_whitespace() || ")]}>;,'\"`".contains(letter))
}

/// A suggestion often has the closing signs that stand behind the caret already: they are left out at its end.
pub fn without_closed<'a>(suggestion: &'a str, rest: &str) -> &'a str {
    let rest = rest.trim();
    // Only in one line: the signs at the end of several belong to their beginnings.
    if rest.is_empty() || suggestion.contains('\n') {
        return suggestion;
    }
    suggestion
        .trim_end()
        .strip_suffix(rest)
        .unwrap_or(suggestion)
}

/// The names of the files that keep code from the services, the own one first: people have the ones of other tools too.
pub const IGNORE_FILES: [&str; 5] = [
    ".aiignore",
    ".aiexclude",
    ".cursorignore",
    ".codeiumignore",
    ".geminiignore",
];

/// The rules of such files, as git reads `.gitignore`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ignored {
    rules: Vec<Rule>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Rule {
    /// The parts between the slashes; `**` is any number of them.
    parts: Vec<String>,
    is_back: bool,
    only_directories: bool,
}

impl Ignored {
    /// Adds the rules of a file in the root of the project.
    pub fn read(&mut self, text: &str) {
        let lines = text.lines().map(str::trim_end);
        let lines = lines.filter(|line| !line.is_empty() && !line.starts_with('#'));
        self.rules.extend(lines.map(|line| {
            let (is_back, line) = match line.strip_prefix('!') {
                Some(line) => (true, line),
                None => (false, line.strip_prefix('\\').unwrap_or(line)),
            };
            let only_directories = line.ends_with('/');
            let line = line.trim_end_matches('/');
            // A slash inside ties the rule to the root.
            let is_tied = line.contains('/');
            let parts = line.split('/').filter(|part| !part.is_empty());
            let mut parts: Vec<String> = parts.map(str::to_owned).collect();
            if !is_tied {
                parts.insert(0, "**".to_owned());
            }
            Rule {
                parts,
                is_back,
                only_directories,
            }
        }));
    }

    /// Whether a file of the project may not be seen: itself, or a directory it is in. The last rule that fits counts.
    pub fn has(&self, path: &str) -> bool {
        let pieces: Vec<&str> = path.split('/').filter(|piece| !piece.is_empty()).collect();
        // What is in a directory that is left out stays out, whatever is said of it.
        (1..=pieces.len()).any(|length| {
            let is_a_directory = length < pieces.len();
            let mut rules = self.rules.iter().rev();
            let last = rules.find(|rule| {
                (is_a_directory || !rule.only_directories) && fits(&rule.parts, &pieces[..length])
            });
            last.is_some_and(|rule| !rule.is_back)
        })
    }
}

fn fits(parts: &[String], pieces: &[&str]) -> bool {
    match (parts, pieces) {
        ([], []) => true,
        ([any, rest @ ..], _) if any == "**" => {
            fits(rest, pieces) || !pieces.is_empty() && fits(parts, &pieces[1..])
        }
        ([part, rest @ ..], [piece, others @ ..]) => {
            let (part, piece): (Vec<char>, Vec<char>) =
                (part.chars().collect(), piece.chars().collect());
            fits_a_name(&part, &piece) && fits(rest, others)
        }
        _ => false,
    }
}

/// `*` and `?` in one name.
fn fits_a_name(mask: &[char], name: &[char]) -> bool {
    match (mask, name) {
        ([], []) => true,
        (['*', rest @ ..], _) => {
            fits_a_name(rest, name) || !name.is_empty() && fits_a_name(mask, &name[1..])
        }
        (['?', rest @ ..], [_, others @ ..]) => fits_a_name(rest, others),
        ([letter, rest @ ..], [own, others @ ..]) => letter == own && fits_a_name(rest, others),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// L9, LG-120: a suggestion is taken by words and by lines.
    #[test]
    fn l9_lg120_the_parts_of_a_suggestion() {
        let text = "  const user_id = f(1);\n  return é;";
        let mut words = Vec::new();
        let mut rest = text;
        while !rest.is_empty() {
            let length = next_word(rest);
            words.push(&rest[..length]);
            rest = &rest[length..];
        }
        let expected = [
            "  const",
            " user_id",
            " =",
            " f",
            "(",
            "1",
            ")",
            ";",
            "\n  return",
            " é",
            ";",
        ];
        assert_eq!(words, expected);
        assert_eq!(next_line(text), 23);
        assert_eq!(&text[23..][..next_line(&text[23..])], "\n  return é;");
        assert_eq!(next_word("  "), 2);
    }

    /// L9, LG-119: what is typed goes away from the suggestion, and the closed brackets are not there twice.
    #[test]
    fn l9_lg119_what_is_left_of_a_suggestion() {
        assert_eq!(after_typing("name)", "na"), Some("me)"));
        assert_eq!(after_typing("name", "nx"), None);
        assert_eq!(after_typing("na", "na"), None);
        assert!(is_closing(") });") && is_closing("") && !is_closing(") + 1"));
        assert_eq!(without_closed("a, b);", ");"), "a, b");
        assert_eq!(without_closed("a, b", ");"), "a, b");
        assert_eq!(without_closed("{\n})", ")"), "{\n})");
    }

    /// L9, LG-131: the rules of `.aiignore` as git reads its own ones.
    #[test]
    fn l9_lg131_the_files_that_no_service_sees() {
        let mut ignored = Ignored::default();
        ignored.read("# secrets\n.env*\n!.env.example\nkeys/\n/build\nsrc/**/*.pem\ndoc?.md\n");
        for path in [
            ".env",
            "app/.env.local",
            "keys/a.ts",
            "deep/keys/b/c.ts",
            "build/x.js",
            "src/a/b/c.pem",
            "src/c.pem",
            "docs.md",
        ] {
            assert!(ignored.has(path), "{path}");
        }
        for path in [
            ".env.example",
            "keys",
            "app/build/x.js",
            "c.pem",
            "src/a.ts",
            "doc.md",
        ] {
            assert!(!ignored.has(path), "{path}");
        }
        assert!(!Ignored::default().has("a.ts"));
    }
}

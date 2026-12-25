//! A simple type of files that a person describes (L14, LG-002, docs/decisions/0207): the names of its files, how its
//! comments are written and the words that have colors. What the file of them says:
//!
//! ```toml
//! [[type]]
//! name = "Access Log"
//! files = ["*.log", "access-*"]     # `*` is any letters, `?` is one
//! line-comment = "#"                # the rest is optional
//! block-comment = ["/*", "*/"]
//! keywords = ["ERROR", "FATAL"]     # in the color of keywords
//! names = ["WARN"]                  # in the color of constants
//! ignore-case = true
//! ```

use std::{collections::BTreeSet, ops::Range};

use rune_kit::syntax::Syntax;
use toml::{
    Spanned,
    de::{DeTable, DeValue},
};
use webcyclone_core::{ErrorCode, api::errors::ApiError};

use crate::editor::code::CONSTANT;

/// The name of the file, among the settings of the person.
pub const FILE: &str = "file-types.toml";

/// What a new file says: how to write a type.
pub const NEW_FILE: &str = "\
# File types of your own: which files they are, how their comments are written and which words have colors.
#
# [[type]]
# name = \"Access Log\"
# files = [\"*.log\", \"access-*\"]
# line-comment = \"#\"
# block-comment = [\"/*\", \"*/\"]
# keywords = [\"ERROR\", \"FATAL\"]
# names = [\"WARN\"]
# ignore-case = true
#
# In a name of a file * is any letters and ? is one. Only the name and the files are needed.
# The texts between quotes and the numbers have their colors by themselves.
";

/// The keys of a type, as the errors say them.
const KEYS: &str = "name, files, line-comment, block-comment, keywords, names and ignore-case";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnType {
    /// Of the name: `access-log`.
    pub id: String,
    pub name: String,
    pub files: Vec<String>,
    pub line_comment: Option<String>,
    pub block_comment: Option<(String, String)>,
    /// In small letters when their size says nothing.
    keywords: BTreeSet<String>,
    names: BTreeSet<String>,
    ignores_case: bool,
}

/// The id of a language by its name: small letters and digits with single dashes between.
fn id_of(name: &str) -> String {
    let words = name.split(|sign: char| !sign.is_ascii_alphanumeric());
    let words: Vec<String> = words
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    words.join("-")
}

impl OwnType {
    /// The words of a text that have a color, in their order.
    pub fn words(&self, text: &str) -> Vec<(Range<usize>, Syntax)> {
        let mut words = Vec::new();
        let mut at = 0;
        while let Some(sign) = text[at..].chars().next() {
            let rest = &text[at..];
            let (length, kind) = self.word(rest, sign);
            if let Some(kind) = kind {
                words.push((at..at + length, kind));
            }
            at += length;
        }
        words
    }

    /// How long the word is that a text begins with, and what it is.
    fn word(&self, rest: &str, sign: char) -> (usize, Option<Syntax>) {
        let line = rest.find('\n').unwrap_or(rest.len());
        if let Some((open, close)) = &self.block_comment
            && let Some(inside) = rest.strip_prefix(open.as_str())
        {
            let end = inside.find(close.as_str());
            let end = end.map_or(rest.len(), |end| open.len() + end + close.len());
            return (end, Some(Syntax::Comment));
        }
        if let Some(mark) = &self.line_comment
            && rest.starts_with(mark.as_str())
        {
            return (line, Some(Syntax::Comment));
        }
        if matches!(sign, '"' | '\'') {
            // An apostrophe among the words has no pair.
            let end = end_of_string(&rest[..line], sign);
            return end.map_or((1, None), |end| (end, Some(Syntax::String)));
        }
        let is_of_a_word = |sign: char| sign.is_alphanumeric() || sign == '_';
        if !is_of_a_word(sign) {
            return (sign.len_utf8(), None);
        }
        // `no-cache` may be one word of the person.
        let long = end_of_word(rest, |sign| is_of_a_word(sign) || sign == '-');
        let short = end_of_word(rest, is_of_a_word);
        for end in [long, short] {
            if let Some(kind) = self.kind_of(&rest[..end]) {
                return (end, Some(kind));
            }
        }
        if sign.is_ascii_digit() {
            let end = end_of_word(rest, |sign| is_of_a_word(sign) || sign == '.');
            let end = rest[..end].trim_end_matches('.').len();
            return (end, Some(Syntax::Number));
        }
        (short, None)
    }

    fn kind_of(&self, word: &str) -> Option<Syntax> {
        let small = self.ignores_case.then(|| word.to_lowercase());
        let word = small.as_deref().unwrap_or(word);
        if self.keywords.contains(word) {
            return Some(Syntax::Keyword);
        }
        self.names.contains(word).then_some(CONSTANT)
    }
}

fn end_of_word(rest: &str, is_of_it: impl Fn(char) -> bool) -> usize {
    rest.find(|sign: char| !is_of_it(sign))
        .unwrap_or(rest.len())
}

fn end_of_string(line: &str, quote: char) -> Option<usize> {
    let mut is_escaped = false;
    for (at, sign) in line.char_indices().skip(1) {
        match sign {
            _ if is_escaped => is_escaped = false,
            '\\' => is_escaped = true,
            sign if sign == quote => return Some(at + 1),
            _ => {}
        }
    }
    None
}

/// What could be read, and what is wrong with the rest.
#[derive(Debug, Default)]
pub struct Read {
    pub types: Vec<OwnType>,
    pub errors: Vec<ApiError>,
}

/// What is wrong with a type: where, what and what was expected.
type Wrong = (Range<usize>, String, &'static str);

/// Reads the file; `name` is what the errors call it. A type with an error is left out, the others stay.
pub fn parse(text: &str, name: &str) -> Read {
    let mut out = Read::default();
    let error = |at: usize, message: String, expected: &str| {
        let line = text[..at.min(text.len())].matches('\n').count() + 1;
        let place = format!("file {name}, line {line}");
        let fix = "correct the file: Edit File Types opens it";
        ErrorCode::SettingsInvalidFile.error(place, message, expected, fix)
    };
    let (table, syntax_errors) = DeTable::parse_recoverable(text);
    if !syntax_errors.is_empty() {
        let errors = syntax_errors.iter().map(|wrong| {
            let at = wrong.span().map_or(text.len(), |span| span.start);
            let expected = "a TOML document with the tables [[type]]";
            error(at, wrong.message().to_owned(), expected)
        });
        out.errors = errors.collect();
        return out;
    }
    for (key, value) in table.get_ref() {
        let entries = match (key.get_ref().as_ref(), value.get_ref().as_array()) {
            ("type", Some(entries)) => entries,
            (other, _) => {
                let message = format!("`{other}` is not a list of tables of this file");
                out.errors
                    .push(error(key.span().start, message, "[[type]]"));
                continue;
            }
        };
        for entry in entries.iter() {
            match own_type(entry) {
                Ok(new) if out.types.iter().any(|known| known.id == new.id) => {
                    let message = format!("there is a type `{}` above", new.name);
                    let expected = "a name of its own";
                    out.errors
                        .push(error(entry.span().start, message, expected));
                }
                Ok(new) => out.types.push(new),
                Err((span, message, expected)) => {
                    out.errors.push(error(span.start, message, expected));
                }
            }
        }
    }
    out
}

fn own_type(entry: &Spanned<DeValue<'_>>) -> Result<OwnType, Wrong> {
    let whole = entry.span();
    let Some(table) = entry.get_ref().as_table() else {
        return Err((whole, "it is not a table".into(), "a table"));
    };
    let mut new = OwnType::default();
    for (key, value) in table {
        let (at, value) = (value.span(), value.get_ref());
        let key_name = key.get_ref().as_ref();
        let wrong = |expected| Err((at.clone(), format!("`{key_name}` cannot be read"), expected));
        let texts = || {
            let texts = value.as_array()?.iter().map(|text| {
                let text = text.get_ref().as_str()?.trim();
                (!text.is_empty()).then(|| text.to_owned())
            });
            texts.collect::<Option<Vec<String>>>()
        };
        let text = value
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty());
        match key_name {
            "name" => match text.filter(|name| !id_of(name).is_empty()) {
                Some(name) => (new.id, new.name) = (id_of(name), name.to_owned()),
                None => return wrong("a text with Latin letters, such as \"Access Log\""),
            },
            "files" => match texts().filter(|files| files.iter().all(|file| is_a_name(file))) {
                Some(files) => new.files = files,
                None => return wrong("a list of names without directories: [\"*.log\"]"),
            },
            "line-comment" => match text {
                Some(mark) => new.line_comment = Some(mark.to_owned()),
                None => return wrong("a text, such as \"#\""),
            },
            "block-comment" => match texts().as_deref() {
                Some([open, close]) => new.block_comment = Some((open.clone(), close.clone())),
                _ => return wrong("two texts: [\"/*\", \"*/\"]"),
            },
            "keywords" | "names" => match texts() {
                Some(words) if key_name == "names" => new.names = words.into_iter().collect(),
                Some(words) => new.keywords = words.into_iter().collect(),
                None => return wrong("a list of words: [\"ERROR\", \"FATAL\"]"),
            },
            "ignore-case" => match value.as_bool() {
                Some(ignores) => new.ignores_case = ignores,
                None => return wrong("true or false"),
            },
            other => {
                let message = format!("a type has no `{other}`");
                return Err((key.span(), message, KEYS));
            }
        }
    }
    if new.name.is_empty() {
        let expected = "name = \"Access Log\"";
        return Err((whole, "the type has no name".into(), expected));
    }
    if new.files.is_empty() {
        let message = format!("the type `{}` has no files", new.name);
        return Err((whole, message, "files = [\"*.log\"]"));
    }
    if new.ignores_case {
        for words in [&mut new.keywords, &mut new.names] {
            *words = words.iter().map(|word| word.to_lowercase()).collect();
        }
    }
    Ok(new)
}

/// Whether it may be a pattern of a name of a file; `,` and `=` stand between the pairs of the setting.
pub fn is_a_name(pattern: &str) -> bool {
    !pattern.is_empty() && !pattern.contains(['/', '\\', ',', '='])
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "[[type]]\nname = \" Access Log \"\nfiles = [\"*.log\", \"access-*\"]\nline-comment = \"#\"\n\
                       block-comment = [\"/*\", \"*/\"]\nkeywords = [\"ERROR\", \"no-cache\"]\nnames = [\"Warn\"]\n\
                       ignore-case = true\n";

    #[test]
    fn l14_lg002_the_file_of_the_types_is_read() {
        let read = parse(LOG, FILE);
        assert_eq!(read.errors, []);
        let [log] = &read.types[..] else {
            panic!("{:?}", read.types);
        };
        assert_eq!(
            (log.id.as_str(), log.name.as_str()),
            ("access-log", "Access Log")
        );
        assert_eq!(log.files, ["*.log", "access-*"]);
        assert_eq!(log.line_comment.as_deref(), Some("#"));
        let example = parse(NEW_FILE, FILE);
        assert!(example.errors.is_empty() && example.types.is_empty());
        // The example of a new file is right once its marks are taken off.
        let example = NEW_FILE
            .lines()
            .filter(|line| line.contains(" = ") || line.contains("[["));
        let example: String = example.map(|line| format!("{}\n", &line[2..])).collect();
        assert_eq!(parse(&example, FILE).types.len(), 1, "{example}");
    }

    /// LG-002: the comments, the strings, the numbers and the words of the person have their kinds.
    #[test]
    fn l14_lg002_the_words_of_a_type_have_kinds() {
        let log = parse(LOG, FILE).types.remove(0);
        let text = "error 12.5. it's \"a \\\" b\" No-Cache no-cached # rest\nwarn /* a\nb */ x9 'y";
        let words = log.words(text);
        let found: Vec<_> = words
            .into_iter()
            .map(|(at, kind)| (&text[at], kind))
            .collect();
        assert_eq!(
            found,
            [
                ("error", Syntax::Keyword),
                ("12.5", Syntax::Number),
                ("\"a \\\" b\"", Syntax::String),
                ("No-Cache", Syntax::Keyword),
                ("# rest", Syntax::Comment),
                ("warn", CONSTANT),
                ("/* a\nb */", Syntax::Comment),
            ]
        );
        // A comment that does not end, and letters of more than one byte.
        let ends = log.words("ракета 🚀 ERROR /* b");
        let kinds: Vec<_> = ends.iter().map(|(_, kind)| *kind).collect();
        assert_eq!(kinds, [Syntax::Keyword, Syntax::Comment]);
        let strict = OwnType {
            keywords: ["A".to_owned()].into(),
            ..OwnType::default()
        };
        assert_eq!(
            strict.words("a A").len(),
            1,
            "the size of the letters counts"
        );
    }

    /// A type that is wrong is left out and said, with its line; the others stay.
    #[test]
    fn l14_lg002_what_is_wrong_with_a_type_is_said() {
        let good = "[[type]]\nname = \"Good\"\nfiles = [\"a\"]\n";
        for (wrong, line, says) in [
            ("[[type]]\nfiles = [\"a\"]\n", 4, "the type has no name"),
            ("[[type]]\nname = \"B\"\n", 4, "the type `B` has no files"),
            ("[[type]]\nname = \"!\"\n", 5, "`name` cannot be read"),
            (
                "[[type]]\nname = \"B\"\nfiles = [\"a/b\"]\n",
                6,
                "`files` cannot be read",
            ),
            (
                "[[type]]\nblock-comment = [\"/*\"]\n",
                5,
                "`block-comment` cannot be read",
            ),
            (
                "[[type]]\nline-comment = \"\"\n",
                5,
                "`line-comment` cannot be read",
            ),
            (
                "[[type]]\nkeywords = \"a\"\n",
                5,
                "`keywords` cannot be read",
            ),
            (
                "[[type]]\nignore-case = 1\n",
                5,
                "`ignore-case` cannot be read",
            ),
            ("[[type]]\ncolor = \"red\"\n", 5, "a type has no `color`"),
            (
                "[[type]]\nname = \"good\"\nfiles = [\"b\"]\n",
                4,
                "there is a type `good` above",
            ),
            (
                "[types]\n",
                4,
                "`types` is not a list of tables of this file",
            ),
            ("[[type]\n", 4, ""),
        ] {
            let read = parse(&format!("{good}{wrong}"), FILE);
            let [error] = &read.errors[..] else {
                panic!("{wrong}: {:?}", read.errors);
            };
            assert!(error.message.contains(says), "{wrong}: {error}");
            assert_eq!(error.place, format!("file {FILE}, line {line}"), "{wrong}");
            assert_eq!(read.types.len(), usize::from(!says.is_empty()), "{wrong}");
        }
    }
}

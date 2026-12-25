//! The languages that a string may be written in (L45): the names are the ones of the reference, so that a comment
//! `language=SQL` written for it is understood here.

/// A language of a string.
#[derive(Debug, PartialEq, Eq)]
pub struct Embedded {
    /// The name in a comment, in the rules and in the lists.
    pub name: &'static str,
    /// The lexer of Rune.
    pub lexer: &'static str,
    /// Other names of it: they are read, not written.
    others: &'static [&'static str],
}

const fn language(
    name: &'static str,
    lexer: &'static str,
    others: &'static [&'static str],
) -> Embedded {
    Embedded {
        name,
        lexer,
        others,
    }
}

/// By the name.
pub static LANGUAGES: [Embedded; 13] = [
    language("CSS", "css", &[]),
    language("GraphQL", "graphql", &["GQL"]),
    language("HTML", "html", &["SVG"]),
    language("JavaScript", "javascript", &["JS", "ECMAScript 6"]),
    language("JSON", "json", &["JSON5"]),
    language("Markdown", "markdown", &["MD"]),
    language("RegExp", "regexp", &["JSRegexp", "JSUnicodeRegexp"]),
    language("SCSS", "scss", &[]),
    language("Shell Script", "shellscript", &["Bash", "Shell", "sh"]),
    language(
        "SQL",
        "sql",
        &["GenericSQL", "MySQL", "PostgreSQL", "SQLite"],
    ),
    language("TypeScript", "typescript", &["TS"]),
    language("XML", "xml", &[]),
    language("YAML", "yaml", &["YML"]),
];

impl Embedded {
    /// The language of a name, in any case.
    pub fn of(name: &str) -> Option<&'static Self> {
        let is_it = |known: &&str| known.eq_ignore_ascii_case(name);
        LANGUAGES
            .iter()
            .find(|it| is_it(&it.name) || it.others.iter().any(is_it))
    }
}

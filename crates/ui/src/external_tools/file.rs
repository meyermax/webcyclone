//! The tools of the person (R32, RN-113, UI-185, docs/decisions/0202): `external-tools.toml` next to their settings.
//!
//! ```toml
//! [[tool]]
//! name = "Prettier: check"
//! program = "npx"
//! arguments = ["prettier", "--check", "$FilePath$"]
//! directory = "$ProjectFileDir$"   # optional: the root of the project
//! id = "prettier-check"            # optional: made of the name
//! ```

use std::ops::Range;

use toml::{
    Spanned,
    de::{DeTable, DeValue},
};
use webcyclone_core::{ErrorCode, api::errors::ApiError};

/// The name of the file.
pub const FILE: &str = "external-tools.toml";

/// What a new file says: how to write a tool.
pub const NEW_FILE: &str = "\
# Tools of your own: each is a command in Find Action and in the menu of the text, and may have keys in Settings | Keymap.
# It runs in a tab of the terminal.
#
# [[tool]]
# name = \"Prettier: check\"
# program = \"npx\"
# arguments = [\"prettier\", \"--check\", \"$FilePath$\"]
# directory = \"$ProjectFileDir$\"
#
# The program gets each argument as it is, without a shell. In the arguments and in the directory:
# $FilePath$, $FileRelativePath$, $FileDir$, $FileName$, $FileNameWithoutExtension$, $FileExt$ are the file in front,
# $SelectedText$, $LineNumber$, $ColumnNumber$ are the selection and the caret in it,
# $ProjectFileDir$ is the root of the project, $$ is a dollar.
# A tool whose name has no Latin letters needs an id = \"my-tool\": its keys belong to it.
";

/// What stands between two dollars.
pub const MACROS: [&str; 10] = [
    "FilePath",
    "FileRelativePath",
    "FileDir",
    "FileName",
    "FileNameWithoutExtension",
    "FileExt",
    "SelectedText",
    "LineNumber",
    "ColumnNumber",
    PROJECT,
];
/// The only one that needs no file.
pub const PROJECT: &str = "ProjectFileDir";

/// A tool as the file has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tool {
    pub id: String,
    pub name: String,
    pub program: String,
    pub arguments: Vec<String>,
    pub directory: Option<String>,
}

impl Tool {
    /// Whether it is about the file in front.
    pub fn needs_a_file(&self) -> bool {
        let texts = self.arguments.iter().chain(&self.directory);
        let mut names = texts.flat_map(|text| parts(text));
        names.any(|part| matches!(part, Part::Macro(name) if name != PROJECT))
    }
}

/// What could be read, and what is wrong with the rest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tools {
    pub tools: Vec<Tool>,
    pub errors: Vec<ApiError>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part<'a> {
    Text(&'a str),
    /// `$FilePath$` without its dollars.
    Macro(&'a str),
}

/// A text as its parts. A dollar without another one after a name is a dollar.
pub fn parts(text: &str) -> Vec<Part<'_>> {
    let mut parts = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('$') {
        let (before, after) = (&rest[..at], &rest[at + 1..]);
        let end = after.find(|sign: char| !sign.is_ascii_alphanumeric());
        let is_closed = end.is_some_and(|end| after[end..].starts_with('$'));
        let (part, taken) = match (is_closed, end) {
            (true, Some(0)) => (Part::Text("$"), at + 2),
            (true, Some(end)) => (Part::Macro(&after[..end]), at + end + 2),
            _ => (Part::Text("$"), at + 1),
        };
        if !before.is_empty() {
            parts.push(Part::Text(before));
        }
        parts.push(part);
        rest = &rest[taken..];
    }
    if !rest.is_empty() {
        parts.push(Part::Text(rest));
    }
    parts
}

/// A text with the macros that there are put in by `value`; every other dollar stays, also `$$`: a line of the shell has its
/// own.
pub fn with_known(text: &str, value: impl Fn(&str) -> String) -> String {
    let mut filled = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('$') {
        let after = &rest[at + 1..];
        let known = MACROS.into_iter().find(|name| {
            let rest = after.strip_prefix(name);
            rest.is_some_and(|rest| rest.starts_with('$'))
        });
        let taken = match known {
            Some(name) => {
                filled += &rest[..at];
                filled += &value(name);
                at + name.len() + 2
            }
            None => {
                filled += &rest[..=at];
                at + 1
            }
        };
        rest = &rest[taken..];
    }
    filled + rest
}

type Table<'a> = DeTable<'a>;
type Item<'a> = Spanned<DeValue<'a>>;
/// What is wrong with an entry: where, what and what was expected.
type Wrong = (Range<usize>, String, &'static str);

/// Reads the file; `name` is what the errors call it. A tool with an error is left out, the others stay.
pub fn parse(text: &str, name: &str) -> Tools {
    let mut read = Tools::default();
    let error = |at: usize, message: String, expected: &str| {
        let line = text[..at.min(text.len())].matches('\n').count() + 1;
        let place = format!("file {name}, line {line}");
        let fix = "correct the file: Edit External Tools opens it";
        ErrorCode::SettingsInvalidFile.error(place, message, expected, fix)
    };
    let (table, syntax_errors) = DeTable::parse_recoverable(text);
    if !syntax_errors.is_empty() {
        let errors = syntax_errors.iter().map(|wrong| {
            let at = wrong.span().map_or(text.len(), |span| span.start);
            let expected = "a TOML document with the tables [[tool]]";
            error(at, wrong.message().to_owned(), expected)
        });
        read.errors = errors.collect();
        return read;
    }
    for (key, value) in table.get_ref() {
        let entries = value.get_ref().as_array();
        let Some(entries) = entries.filter(|_| key.get_ref().as_ref() == "tool") else {
            let message = format!("`{}` is not a list of tools", key.get_ref());
            let wrong = error(key.span().start, message, "tables with the name [[tool]]");
            read.errors.push(wrong);
            continue;
        };
        for entry in entries {
            let tool = match entry.get_ref().as_table() {
                None => Err((entry.span(), "it is not a table".to_owned(), "a table")),
                Some(table) => tool(table, &entry.span(), &read.tools),
            };
            match tool {
                Ok(tool) => read.tools.push(tool),
                Err((span, message, expected)) => {
                    read.errors.push(error(span.start, message, expected));
                }
            }
        }
    }
    read
}

fn text_of(item: &Item<'_>, key: &str) -> Result<String, Wrong> {
    let text = item.get_ref().as_str().map(str::to_owned);
    text.ok_or_else(|| (item.span(), format!("`{key}` is not a string"), "a string"))
}

fn needed(table: &Table<'_>, key: &str, entry: &Range<usize>) -> Result<String, Wrong> {
    let missing = || {
        let message = format!("`{key}` is missing");
        (entry.clone(), message, "a name and a program")
    };
    let item = table.get(key).ok_or_else(missing)?;
    let text = text_of(item, key)?.trim().to_owned();
    match text.is_empty() {
        true => Err((item.span(), format!("`{key}` is empty"), "a text")),
        false => Ok(text),
    }
}

/// A text of the file whose macros are known.
fn with_macros(item: &Item<'_>, key: &str) -> Result<String, Wrong> {
    let text = text_of(item, key)?;
    let unknown = parts(&text).into_iter().find_map(|part| match part {
        Part::Macro(name) if !MACROS.contains(&name) => Some(name.to_owned()),
        _ => None,
    });
    match unknown {
        Some(name) => {
            let message = format!("there is no `${name}$`");
            Err((
                item.span(),
                message,
                "$FilePath$, $SelectedText$ and the others of the file",
            ))
        }
        None => Ok(text),
    }
}

/// `Prettier: check` is `prettier-check`: what the command of the tool is called.
fn id_of(name: &str) -> String {
    let words = name.split(|sign: char| !sign.is_ascii_alphanumeric());
    let words = words.filter(|word| !word.is_empty());
    let words: Vec<String> = words.map(str::to_ascii_lowercase).collect();
    words.join("-")
}

fn tool(table: &Table<'_>, entry: &Range<usize>, before: &[Tool]) -> Result<Tool, Wrong> {
    let known = ["id", "name", "program", "arguments", "directory"];
    let mut keys = table.iter().map(|(key, _)| key);
    if let Some(key) = keys.find(|key| !known.contains(&key.get_ref().as_ref())) {
        let message = format!("`{}` is not a key of a tool", key.get_ref());
        return Err((
            key.span(),
            message,
            "name, program, arguments, directory or id",
        ));
    }
    let name = needed(table, "name", entry)?;
    let id = match table.get("id") {
        Some(item) => {
            let id = text_of(item, "id")?;
            if id != id_of(&id) || id.is_empty() {
                let message = format!("`{id}` is not an id");
                return Err((item.span(), message, "small Latin letters, digits and -"));
            }
            id
        }
        None => id_of(&name),
    };
    if !id.starts_with(|sign: char| sign.is_ascii_lowercase()) {
        let message = format!("no id can be made of `{name}`");
        return Err((
            entry.clone(),
            message,
            "an id that begins with a Latin letter: id = \"my-tool\"",
        ));
    }
    if before.iter().any(|tool| tool.id == id) {
        let message = format!("there is a tool with the id `{id}` already");
        return Err((entry.clone(), message, "another name, or an id of its own"));
    }
    let arguments = match table.get("arguments") {
        None => Vec::new(),
        Some(item) => {
            let list = item.get_ref().as_array().ok_or_else(|| {
                let message = "`arguments` is not a list".to_owned();
                (
                    item.span(),
                    message,
                    "a list: [\"--check\", \"$FilePath$\"]",
                )
            })?;
            let arguments = list.iter().map(|it| with_macros(it, "arguments"));
            arguments.collect::<Result<_, _>>()?
        }
    };
    let directory = table.get("directory");
    Ok(Tool {
        id,
        name,
        program: needed(table, "program", entry)?,
        arguments,
        directory: directory
            .map(|it| with_macros(it, "directory"))
            .transpose()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RN-113: a tool with its arguments; the id is made of the name, so that its keys stay with it.
    #[test]
    fn r32_the_tools_of_the_file() {
        let text = r#"
[[tool]]
name = "Prettier: check"
program = "npx"
arguments = ["prettier", "--check", "$FilePath$"]
directory = "$ProjectFileDir$/web"

[[tool]]
name = "Сборка"
id = "build"
program = "make"
"#;
        let read = parse(text, "tools");
        assert_eq!(read.errors, []);
        let [check, build] = read.tools.try_into().unwrap();
        assert_eq!(
            (check.id.as_str(), check.program.as_str()),
            ("prettier-check", "npx")
        );
        assert_eq!(check.arguments.len(), 3);
        assert_eq!(check.directory.as_deref(), Some("$ProjectFileDir$/web"));
        assert!(check.needs_a_file() && !build.needs_a_file());
        assert_eq!(build.name, "Сборка");
        assert_eq!(parse(NEW_FILE, "tools"), Tools::default(), "only comments");
    }

    /// RN-113: what is wrong is said with its line, and the other tools stay.
    #[test]
    fn r32_what_is_wrong_in_the_file() {
        let of = |entry: &str| {
            let good = "[[tool]]\nname = \"Good\"\nprogram = \"x\"\n";
            let read = parse(&format!("{good}[[tool]]\n{entry}\n"), "tools");
            assert_eq!(read.tools.len(), 1, "{entry}");
            assert_eq!(read.errors.len(), 1, "{entry}: {:?}", read.errors);
            let error = &read.errors[0];
            (error.place.clone(), error.message.clone())
        };
        for (entry, message) in [
            ("program = \"x\"", "`name` is missing"),
            ("name = \"A\"", "`program` is missing"),
            ("name = \"A\"\nprogram = \" \"", "`program` is empty"),
            (
                "name = \"Сборка\"\nprogram = \"x\"",
                "no id can be made of `Сборка`",
            ),
            (
                "name = \"good\"\nprogram = \"x\"",
                "there is a tool with the id `good` already",
            ),
            (
                "name = \"A\"\nprogram = \"x\"\nid = \"A b\"",
                "`A b` is not an id",
            ),
            (
                "name = \"A\"\nprogram = \"x\"\nshell = true",
                "`shell` is not a key of a tool",
            ),
            (
                "name = \"A\"\nprogram = \"x\"\narguments = \"x\"",
                "`arguments` is not a list",
            ),
            (
                "name = \"A\"\nprogram = \"x\"\narguments = [\"$File$\"]",
                "there is no `$File$`",
            ),
        ] {
            let (place, said) = of(entry);
            assert_eq!(said, message);
            assert!(place.starts_with("file tools, line "), "{place}");
        }
        assert_eq!(parse("[[tool", "tools").errors.len(), 1);
        assert_eq!(parse("tool = 1\n", "tools").errors.len(), 1);
    }

    #[test]
    fn r32_the_parts_of_a_text() {
        use Part::{Macro, Text};
        let cases: [(&str, &[Part<'_>]); 6] = [
            ("--check", &[Text("--check")]),
            ("$FilePath$", &[Macro("FilePath")]),
            (
                "a=$FileDir$/$FileName$!",
                &[
                    Text("a="),
                    Macro("FileDir"),
                    Text("/"),
                    Macro("FileName"),
                    Text("!"),
                ],
            ),
            ("$$HOME", &[Text("$"), Text("HOME")]),
            ("cost $5", &[Text("cost "), Text("$"), Text("5")]),
            ("", &[]),
        ];
        for (text, expected) in cases {
            assert_eq!(parts(text), expected, "{text:?}");
        }
    }
}

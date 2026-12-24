//! The templates of the person (E47, E48, docs/decisions/0181): `live-templates.toml` next to their settings.
//!
//! ```toml
//! [[template]]
//! name = "todo"                      # the abbreviation
//! description = "A note with my name" # optional
//! languages = ["typescript"]         # optional: without it every language
//! text = "// TODO($USER$, $DATE$): $END$"
//! variables = { USER = "user()", DATE = "date()" } # optional: a text to change or a function
//!
//! [[postfix]]
//! name = "json"
//! languages = ["typescript"]
//! takes = "expression"               # or "statement": the whole of it
//! text = "JSON.stringify($EXPR$)"
//! ```

use std::ops::Range;

use toml::{
    Spanned,
    de::{DeTable, DeValue},
};
use webcyclone_core::{ErrorCode, api::errors::ApiError};

use super::{
    live::{FUNCTIONS, Live, unknown_function},
    postfix::{Postfix, Takes},
    template::variables,
};

/// The name of the file.
pub const FILE: &str = "live-templates.toml";

/// What a new file says: how to write a template.
pub const NEW_FILE: &str = "\
# Live templates of your own: type the name and press Tab.
#
# [[template]]
# name = \"todo\"
# description = \"A note with my name\"
# languages = [\"typescript\", \"javascript\"]
# text = \"// TODO($USER$, $DATE$): $END$\"
# variables = { USER = \"user()\", DATE = \"date()\" }
#
# $NAME$ is a place to fill in, $END$ is where the caret goes at the end, $SELECTION$ is the selected text, $$ is a
# dollar. A variable is a text to change or a function: date(\"dd.MM.yyyy\"), time(), user(), fileName(),
# fileNameWithoutExtension().
#
# Postfix templates of your own: type the name after a dot and press Tab.
#
# [[postfix]]
# name = \"json\"
# languages = [\"typescript\", \"javascript\"]
# takes = \"expression\" # or \"statement\": the whole of it
# text = \"JSON.stringify($EXPR$)\"
";

/// A postfix template of the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnPostfix {
    pub name: String,
    pub languages: Vec<String>,
    pub takes: Takes,
    pub template: String,
}

impl OwnPostfix {
    pub fn as_postfix(&self) -> Postfix<'_> {
        Postfix {
            name: &self.name,
            takes: self.takes,
            template: &self.template,
        }
    }
}

/// What could be read, and what is wrong with the rest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Templates {
    pub live: Vec<Live>,
    pub postfix: Vec<OwnPostfix>,
    pub errors: Vec<ApiError>,
}

type Table<'a> = DeTable<'a>;
type Item<'a> = Spanned<DeValue<'a>>;

/// Reads the file; `name` is what the errors call it. An entry with an error is left out, the others stay.
pub fn parse(text: &str, name: &str) -> Templates {
    let mut out = Templates::default();
    let error = |at: usize, message: String, expected: &str| {
        let line = text[..at.min(text.len())].matches('\n').count() + 1;
        let place = format!("file {name}, line {line}");
        let fix = "correct the file: Edit Live Templates opens it";
        ErrorCode::SettingsInvalidFile.error(place, message, expected, fix)
    };
    let (table, syntax_errors) = DeTable::parse_recoverable(text);
    if !syntax_errors.is_empty() {
        let errors = syntax_errors.iter().map(|wrong| {
            let at = wrong.span().map_or(text.len(), |span| span.start);
            let expected = "a TOML document with the tables [[template]] and [[postfix]]";
            error(at, wrong.message().to_owned(), expected)
        });
        out.errors = errors.collect();
        return out;
    }
    for (key, value) in table.get_ref() {
        let is_postfix = match key.get_ref().as_ref() {
            "template" => false,
            "postfix" => true,
            other => {
                let message = format!("`{other}` is not a table of this file");
                let expected = "[[template]] or [[postfix]]";
                out.errors.push(error(key.span().start, message, expected));
                continue;
            }
        };
        let entries = value.get_ref().as_array().into_iter().flatten();
        for entry in entries {
            let read = match (entry.get_ref().as_table(), is_postfix) {
                (None, _) => Err((entry.span(), "it is not a table".into(), "a table")),
                (Some(table), false) => live(table, &entry.span()).map(|it| out.live.push(it)),
                (Some(table), true) => postfix(table, &entry.span()).map(|it| out.postfix.push(it)),
            };
            if let Err((span, message, expected)) = read {
                out.errors.push(error(span.start, message, expected));
            }
        }
        if value.get_ref().as_array().is_none() {
            let message = format!("`{}` is not a list of tables", key.get_ref());
            let expected = "two pairs of brackets: [[template]]";
            out.errors.push(error(key.span().start, message, expected));
        }
    }
    out
}

/// What is wrong with an entry: where, what and what was expected.
type Wrong = (Range<usize>, String, &'static str);

fn text_of(item: &Item<'_>, key: &str) -> Result<String, Wrong> {
    let text = item.get_ref().as_str().map(str::to_owned);
    text.ok_or_else(|| (item.span(), format!("`{key}` is not a string"), "a string"))
}

fn needed(table: &Table<'_>, key: &'static str, entry: &Range<usize>) -> Result<String, Wrong> {
    let missing = || {
        (
            entry.clone(),
            format!("`{key}` is missing"),
            "a name and a text",
        )
    };
    let item = table.get(key).ok_or_else(missing)?;
    let text = text_of(item, key)?;
    if text.is_empty() {
        return Err((item.span(), format!("`{key}` is empty"), "a text"));
    }
    Ok(text)
}

/// The name is typed: letters, digits, `.`, `-` and `_`, as in WebStorm.
fn name_of(table: &Table<'_>, entry: &Range<usize>, more: &[char]) -> Result<String, Wrong> {
    let name = needed(table, "name", entry)?;
    let is_part = |it: char| it.is_alphanumeric() || it == '_' || more.contains(&it);
    match name.chars().all(is_part) {
        true => Ok(name),
        false => Err((
            entry.clone(),
            format!("`{name}` cannot be typed as a name"),
            "letters and digits",
        )),
    }
}

fn languages_of(table: &Table<'_>) -> Result<Vec<String>, Wrong> {
    let Some(item) = table.get("languages") else {
        return Ok(Vec::new());
    };
    let list = item.get_ref().as_array();
    let list = list.ok_or_else(|| {
        let message = "`languages` is not a list".to_owned();
        (item.span(), message, "a list: [\"typescript\"]")
    })?;
    list.iter().map(|it| text_of(it, "languages")).collect()
}

fn known_keys(table: &Table<'_>, known: &[&str]) -> Result<(), Wrong> {
    let other = table
        .iter()
        .find(|(key, _)| !known.contains(&&*key.get_ref().as_ref()));
    other.map_or(Ok(()), |(key, _)| {
        let message = format!("`{}` is not a key of a template", key.get_ref());
        Err((key.span(), message, "name, languages, text and the like"))
    })
}

fn live(table: &Table<'_>, entry: &Range<usize>) -> Result<Live, Wrong> {
    known_keys(
        table,
        &["name", "description", "languages", "text", "variables"],
    )?;
    let template = needed(table, "text", entry)?;
    let mut values = Vec::new();
    if let Some(item) = table.get("variables") {
        let table = item.get_ref().as_table();
        let table = table.ok_or_else(|| {
            let message = "`variables` is not a table".to_owned();
            (item.span(), message, "a table: { NAME = \"value\" }")
        })?;
        let names = variables(&template);
        for (key, value) in table {
            let name = key.get_ref().as_ref();
            let text = text_of(value, name)?;
            if !names.contains(&name) {
                let message = format!("the text has no `${name}$`");
                return Err((key.span(), message, "a variable of the text"));
            }
            if let Some(function) = unknown_function(&text) {
                let message = format!("there is no function `{function}`");
                debug_assert_eq!(FUNCTIONS.len(), 5, "the ones below");
                let expected = "date, time, user, fileName or fileNameWithoutExtension";
                return Err((value.span(), message, expected));
            }
            values.push((name.to_owned(), text));
        }
    }
    let description = table.get("description");
    Ok(Live {
        name: name_of(table, entry, &['.', '-'])?,
        description: description
            .map(|it| text_of(it, "description"))
            .transpose()?,
        languages: languages_of(table)?,
        template,
        variables: values,
        is_own: true,
    })
}

fn postfix(table: &Table<'_>, entry: &Range<usize>) -> Result<OwnPostfix, Wrong> {
    known_keys(table, &["name", "languages", "takes", "text"])?;
    let template = needed(table, "text", entry)?;
    if !variables(&template).contains(&"EXPR") {
        let message = "the text has no `$EXPR$`".to_owned();
        return Err((
            entry.clone(),
            message,
            "$EXPR$ in the place of the expression",
        ));
    }
    let takes = match table.get("takes") {
        None => Takes::Expression,
        Some(item) => match text_of(item, "takes")?.as_str() {
            "expression" => Takes::Expression,
            "statement" => Takes::Statement,
            other => {
                let message = format!("`{other}` is not what a template takes");
                return Err((item.span(), message, "expression or statement"));
            }
        },
    };
    Ok(OwnPostfix {
        name: name_of(table, entry, &[])?,
        languages: languages_of(table)?,
        takes,
        template,
    })
}

/// The entry of a new template, for the end of the file: what is there stays as it is, with its comments.
pub fn entry(live: &Live) -> String {
    let string = |text: &str| toml::Value::String(text.into()).to_string();
    let languages: Vec<String> = live.languages.iter().map(|it| string(it)).collect();
    let mut out = format!("\n[[template]]\nname = {}\n", string(&live.name));
    if !languages.is_empty() {
        out += &format!("languages = [{}]\n", languages.join(", "));
    }
    out + &format!("text = {}\n", string(&live.template))
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: &str = r#"
[[template]]
name = "todo"
description = "A note"
languages = ["typescript"]
text = "// TODO($USER$): $WHAT$"
variables = { USER = "user()", WHAT = "do" }

[[postfix]]
name = "json"
text = "JSON.stringify($EXPR$)"
"#;

    /// E48, E47: the templates of the person are read with their languages and variables.
    #[test]
    fn e48_the_file_of_the_person_has_templates() {
        let read = parse(OWN, "f");
        assert_eq!(read.errors, []);
        let [live] = &read.live[..] else {
            panic!("{:?}", read.live)
        };
        assert_eq!((live.name.as_str(), live.is_own), ("todo", true));
        assert_eq!(live.description.as_deref(), Some("A note"));
        assert_eq!(live.languages, ["typescript"]);
        assert_eq!(live.variables.len(), 2);
        assert_eq!(read.postfix[0].as_postfix().takes, Takes::Expression);
        assert_eq!(parse(NEW_FILE, "f"), Templates::default(), "only comments");
    }

    /// E48: what the new file shows in its comments works when it is uncommented.
    #[test]
    fn e48_the_examples_of_the_new_file_are_right() {
        let code = |line: &str| {
            let line = line.trim_start_matches("# ").to_owned();
            let is_code = line.starts_with("[[") || line.contains(" = ");
            is_code.then_some(line + "\n")
        };
        let text: String = NEW_FILE.lines().filter_map(code).collect();
        let read = parse(&text, "f");
        assert_eq!(read.errors, [], "{text}");
        assert_eq!((read.live.len(), read.postfix.len()), (1, 1));
    }

    /// E48: an entry with an error is left out and said with its line, the others work.
    #[test]
    fn e48_a_wrong_entry_is_said_and_the_others_work() {
        for (wrong, said) in [
            ("[[template]]\nname = \"a\"", "`text` is missing"),
            (
                "[[template]]\nname = \"a b\"\ntext = \"b\"",
                "cannot be typed",
            ),
            ("[[template]]\nname = 1\ntext = \"b\"", "not a string"),
            (
                "[[template]]\nname = \"a\"\ntext = \"b\"\nkey = 1",
                "`key` is not a key",
            ),
            (
                "[[template]]\nname = \"a\"\ntext = \"$B$\"\nvariables = { C = \"\" }",
                "no `$C$`",
            ),
            (
                "[[template]]\nname = \"a\"\ntext = \"$B$\"\nvariables = { B = \"env()\" }",
                "no function `env`",
            ),
            ("[[postfix]]\nname = \"a\"\ntext = \"b\"", "no `$EXPR$`"),
            (
                "[[postfix]]\nname = \"a\"\ntext = \"$EXPR$\"\ntakes = \"all\"",
                "`all`",
            ),
            ("[[other]]\nname = \"a\"", "`other` is not a table"),
        ] {
            let read = parse(&format!("{OWN}\n{wrong}"), "f");
            assert_eq!((read.live.len(), read.postfix.len()), (1, 1), "{wrong}");
            let [error] = &read.errors[..] else {
                panic!("{wrong}: {:?}", read.errors)
            };
            assert!(error.message.contains(said), "{wrong}: {}", error.message);
            assert!(error.place.starts_with("file f, line 1"), "{}", error.place);
        }
        let read = parse("[[template]\n", "f");
        assert!(read.live.is_empty() && !read.errors.is_empty());
    }

    /// E48: a template that is saved is read back as it was.
    #[test]
    fn e48_a_saved_template_is_read_back() {
        let live = Live {
            name: "my".into(),
            languages: vec!["typescript".into()],
            template: "if (\"a\\n\") {\n\t'''$$`\n}".into(),
            is_own: true,
            ..Live::default()
        };
        let read = parse(&format!("{NEW_FILE}{}", entry(&live)), "f");
        assert_eq!(read.errors, []);
        assert_eq!(read.live, [live]);
    }
}

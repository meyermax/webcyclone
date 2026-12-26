//! What a file of scopes says (U50, docs/decisions/0193):
//!
//! ```toml
//! [[scope]]
//! name = "Source"
//! files = ["src/", "!*.spec.ts"] # as the masks of Find in Files: `!` leaves files out
//! color = "green"                # optional: of the files in the window Project and of their tabs
//! ```

use std::ops::Range;

use toml::{
    Spanned,
    de::{DeTable, DeValue},
};
use webcyclone_core::{
    ErrorCode,
    api::{errors::ApiError, themes::ColorRole},
};

use crate::find_in_files::within::Masks;

/// The name of the file, among the settings of the person and in `.webcyclone` of a project.
pub const FILE: &str = "scopes.toml";

/// What a new file says: how to write a scope.
pub const NEW_FILE: &str = "\
# Scopes: sets of files with a name, for Find in Files, the window TODO, Inspect Code and the colors of files.
#
# [[scope]]
# name = \"Source\"
# files = [\"src/\", \"!*.spec.ts\"]
# color = \"green\"
#
# The files are written as the masks of Find in Files, by the rules of .gitignore; ! before a mask leaves its files out.
# The color is optional: blue, cyan, gray, green, red, violet or yellow. The first scope with a color gives a file its own.
";

/// A set of files with a name.
#[derive(Debug)]
pub struct Scope {
    pub name: String,
    /// As they are written.
    pub masks: Vec<String>,
    pub color: Option<ColorRole>,
    /// `None`: every file.
    only: Option<Masks>,
    without: Option<Masks>,
}

impl Scope {
    /// The error is what of the masks cannot be.
    pub fn new(
        name: &str,
        masks: Vec<String>,
        color: Option<ColorRole>,
    ) -> Result<Self, &'static str> {
        let (without, only): (Vec<_>, Vec<_>) = masks
            .iter()
            .map(String::as_str)
            .partition(|mask| mask.trim_start().starts_with('!'));
        let without: Vec<String> = without
            .into_iter()
            .map(|mask| mask.trim_start()[1..].to_owned())
            .collect();
        let only: Vec<String> = only.into_iter().map(str::to_owned).collect();
        let read = |masks: &[String]| match masks.is_empty() {
            true => Ok(None),
            false => Masks::of(masks)
                .map(Some)
                .ok_or("a mask of its files cannot be read"),
        };
        if masks.is_empty() {
            return Err("it has no files");
        }
        Ok(Self {
            name: name.to_owned(),
            only: read(&only)?,
            without: read(&without)?,
            masks,
            color,
        })
    }

    /// Whether a file of the project is in it.
    pub fn has(&self, path: &str) -> bool {
        let is_in = self.only.as_ref().is_none_or(|only| only.has(path));
        is_in
            && !self
                .without
                .as_ref()
                .is_some_and(|without| without.has(path))
    }

    /// The directories and the files the masks name without a sign that stands for others; `None`: some of the masks have
    /// one, so every file has to be asked about.
    pub fn paths(&self) -> Option<Vec<String>> {
        let only = self
            .masks
            .iter()
            .map(|mask| mask.trim())
            .filter(|mask| !mask.starts_with('!'));
        let paths: Option<Vec<String>> = only
            .map(|mask| {
                let path = mask.trim_matches('/');
                // A name without a slash is one of any directory.
                let is_path = mask.trim_end_matches('/').contains('/');
                let is_plain = !path.contains(['*', '?', '[', '{', '\\']);
                (is_path && is_plain).then(|| path.to_owned())
            })
            .collect();
        paths.filter(|paths| !paths.is_empty())
    }
}

/// Two that are written alike are the same.
impl PartialEq for Scope {
    fn eq(&self, other: &Self) -> bool {
        (&self.name, &self.masks, self.color) == (&other.name, &other.masks, other.color)
    }
}

impl Eq for Scope {}

/// The colors by their names.
const COLORS: [(&str, ColorRole); 7] = [
    ("blue", ColorRole::AnsiBlue),
    ("cyan", ColorRole::AnsiCyan),
    ("gray", ColorRole::MutedForeground),
    ("green", ColorRole::AnsiGreen),
    ("red", ColorRole::AnsiRed),
    ("violet", ColorRole::AnsiMagenta),
    ("yellow", ColorRole::AnsiYellow),
];

/// What could be read, and what is wrong with the rest.
#[derive(Debug, Default)]
pub struct Read {
    pub scopes: Vec<Scope>,
    pub errors: Vec<ApiError>,
}

/// What is wrong with a scope: where, what and what was expected.
type Wrong = (Range<usize>, String, &'static str);

/// Reads the file; `name` is what the errors call it. A scope with an error is left out, the others stay.
pub fn parse(text: &str, name: &str) -> Read {
    let mut out = Read::default();
    let error = |at: usize, message: String, expected: &str| {
        let line = text[..at.min(text.len())].matches('\n').count() + 1;
        let place = format!("file {name}, line {line}");
        let fix = "correct the file: Edit Scopes or Edit Scopes of the Project opens it";
        ErrorCode::SettingsInvalidFile.error(place, message, expected, fix)
    };
    let (table, syntax_errors) = DeTable::parse_recoverable(text);
    if !syntax_errors.is_empty() {
        let errors = syntax_errors.iter().map(|wrong| {
            let at = wrong.span().map_or(text.len(), |span| span.start);
            let expected = "a TOML document with the tables [[scope]]";
            error(at, wrong.message().to_owned(), expected)
        });
        out.errors = errors.collect();
        return out;
    }
    for (key, value) in table.get_ref() {
        let entries = match (key.get_ref().as_ref(), value.get_ref().as_array()) {
            ("scope", Some(entries)) => entries,
            (other, _) => {
                let message = format!("`{other}` is not a list of tables of this file");
                out.errors
                    .push(error(key.span().start, message, "[[scope]]"));
                continue;
            }
        };
        for entry in entries.iter() {
            match scope(entry) {
                Ok(scope) if out.scopes.iter().any(|it| it.name == scope.name) => {
                    let message = format!("there is a scope `{}` above", scope.name);
                    let expected = "a name of its own";
                    out.errors
                        .push(error(entry.span().start, message, expected));
                }
                Ok(scope) => out.scopes.push(scope),
                Err((span, message, expected)) => {
                    out.errors.push(error(span.start, message, expected));
                }
            }
        }
    }
    out
}

fn scope(entry: &Spanned<DeValue<'_>>) -> Result<Scope, Wrong> {
    let whole = entry.span();
    let Some(table) = entry.get_ref().as_table() else {
        return Err((whole, "it is not a table".into(), "a table"));
    };
    let (mut name, mut masks, mut color) = (None, None, None);
    for (key, value) in table {
        let (at, value) = (value.span(), value.get_ref());
        match key.get_ref().as_ref() {
            "name" => match value.as_str().filter(|name| !name.trim().is_empty()) {
                Some(text) => name = Some(text.trim().to_owned()),
                None => return Err((at, "`name` is not a name".into(), "a text")),
            },
            "files" => {
                let texts = value.as_array().and_then(|texts| {
                    let texts = texts.iter().map(|text| text.get_ref().as_str());
                    texts
                        .map(|text| text.map(str::to_owned))
                        .collect::<Option<Vec<_>>>()
                });
                let expected = "a list of masks: [\"src/\", \"!*.spec.ts\"]";
                match texts {
                    Some(texts) => masks = Some((at, texts)),
                    None => return Err((at, "`files` is not a list of texts".into(), expected)),
                }
            }
            "color" => {
                let known = COLORS.iter().find(|(name, _)| value.as_str() == Some(name));
                match known {
                    Some((_, role)) => color = Some(*role),
                    None => {
                        let expected = "blue, cyan, gray, green, red, violet or yellow";
                        return Err((at, "there is no such color".into(), expected));
                    }
                }
            }
            other => {
                let message = format!("a scope has no `{other}`");
                return Err((key.span(), message, "name, files and color"));
            }
        }
    }
    let Some(name) = name else {
        return Err((whole, "the scope has no name".into(), "name = \"Source\""));
    };
    let expected = "files = [\"src/\", \"!*.spec.ts\"]";
    let Some((at, masks)) = masks else {
        return Err((whole, format!("the scope `{name}` has no files"), expected));
    };
    Scope::new(&name, masks, color)
        .map_err(|wrong| (at, format!("the scope `{name}`: {wrong}"), expected))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// NV-187, UI-180: only the source without the tests; `!` leaves files out, whatever stands first.
    #[test]
    fn u50_nv187_a_scope_has_files_by_masks() {
        let of = |masks: &[&str]| {
            let masks = masks.iter().map(|mask| (*mask).to_owned()).collect();
            Scope::new("x", masks, None)
        };
        let source = of(&["src/", "!*.spec.ts"]).unwrap();
        assert!(source.has("src/a.ts") && source.has("src/deep/a.ts"));
        assert!(!source.has("src/a.spec.ts") && !source.has("lib/a.ts"));
        let all_but = of(&["!docs/", "!*.md"]).unwrap();
        assert!(all_but.has("src/a.ts"));
        assert!(!all_but.has("docs/a.ts") && !all_but.has("README.md"));
        let several = of(&["/lib/a.ts", "*.css"]).unwrap();
        assert!(several.has("lib/a.ts") && several.has("web/a.css") && !several.has("lib/b.ts"));
        assert!(of(&[]).is_err() && of(&[""]).is_err());
    }

    /// Inspect Code is asked about the paths when the scope names them, else about the whole project.
    #[test]
    fn u50_nv187_the_paths_of_a_scope() {
        let paths = |masks: &[&str]| {
            let masks = masks.iter().map(|mask| (*mask).to_owned()).collect();
            Scope::new("x", masks, None).unwrap().paths()
        };
        let two = vec!["src/api".to_owned(), "lib".to_owned()];
        assert_eq!(paths(&["src/api/", "/lib", "!*.md"]), Some(two));
        assert_eq!(paths(&["src/*.ts", "/lib"]), None);
        assert_eq!(paths(&["lib/"]), None, "of any directory");
        assert_eq!(paths(&["!lib/"]), None);
    }

    #[test]
    fn u50_nv187_the_file_of_the_scopes_is_read() {
        let text = "[[scope]]\nname = \" Source \"\nfiles = [\"src/\"]\ncolor = \"green\"\n\n\
                    [[scope]]\nname = \"Docs\"\nfiles = [\"*.md\"]\n";
        let read = parse(text, "scopes.toml");
        assert_eq!(read.errors, []);
        let found: Vec<_> = read
            .scopes
            .iter()
            .map(|scope| (scope.name.as_str(), scope.color))
            .collect();
        assert_eq!(
            found,
            [("Source", Some(ColorRole::AnsiGreen)), ("Docs", None)]
        );
        assert_eq!(parse(NEW_FILE, "x").errors, []);
        assert!(parse(NEW_FILE, "x").scopes.is_empty());
    }

    /// Each name of a color is its own color.
    #[test]
    fn u50_nv187_the_colors_of_the_scopes() {
        for (name, role) in [
            ("blue", ColorRole::AnsiBlue),
            ("cyan", ColorRole::AnsiCyan),
            ("gray", ColorRole::MutedForeground),
            ("green", ColorRole::AnsiGreen),
            ("red", ColorRole::AnsiRed),
            ("violet", ColorRole::AnsiMagenta),
            ("yellow", ColorRole::AnsiYellow),
        ] {
            let text = format!("[[scope]]\nname = \"A\"\nfiles = [\"a/\"]\ncolor = \"{name}\"\n");
            let read = parse(&text, "scopes.toml");
            assert_eq!(read.scopes[0].color, Some(role), "{name}");
        }
    }

    /// A scope that is wrong is left out and said, with its line; the others stay.
    #[test]
    fn u50_nv187_what_is_wrong_with_a_scope_is_said() {
        let good = "[[scope]]\nname = \"Good\"\nfiles = [\"a/\"]\n";
        for (wrong, line, says) in [
            ("[[scope]]\nfiles = [\"a\"]\n", 4, "the scope has no name"),
            ("[[scope]]\nname = \"B\"\n", 4, "the scope `B` has no files"),
            ("[[scope]]\nname = \"\"\n", 5, "`name` is not a name"),
            (
                "[[scope]]\nname = \"B\"\nfiles = \"a\"\n",
                6,
                "`files` is not a list of texts",
            ),
            (
                "[[scope]]\nname = \"B\"\nfiles = []\n",
                6,
                "the scope `B`: it has no files",
            ),
            (
                "[[scope]]\nname = \"B\"\nfiles = [\"a\"]\ncolor = \"pink\"\n",
                7,
                "there is no such color",
            ),
            (
                "[[scope]]\nname = \"B\"\nfile = \"a\"\n",
                6,
                "a scope has no `file`",
            ),
            (
                "[[scope]]\nname = \"Good\"\nfiles = [\"b\"]\n",
                4,
                "there is a scope `Good` above",
            ),
            (
                "[[scopes]]\n",
                4,
                "`scopes` is not a list of tables of this file",
            ),
        ] {
            let read = parse(&format!("{good}{wrong}"), "scopes.toml");
            let names: Vec<_> = read.scopes.iter().map(|scope| &*scope.name).collect();
            assert_eq!(names, ["Good"], "{wrong}");
            assert_eq!(read.errors.len(), 1, "{wrong}");
            assert_eq!(read.errors[0].message, says);
            let place = format!("file scopes.toml, line {line}");
            assert_eq!(read.errors[0].place, place, "{wrong}");
        }
        let broken = parse("[[scope]\n", "x");
        assert!(broken.scopes.is_empty() && !broken.errors.is_empty());
    }
}

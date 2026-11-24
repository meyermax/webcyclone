//! Keymap files: the default keymaps of the core and the file of the user.
//!
//! ```toml
//! # Adds a binding.
//! [[bindings]]
//! command = "ui.find-action"
//! keys = "cmd-shift-a"
//! context = "editor && !read-only"  # optional: when it works
//! platforms = ["macos"]             # optional: where it works
//!
//! # Removes a binding of a lower layer.
//! [[unbind]]
//! command = "project-tree.toggle"
//! keys = "cmd-1"
//! platforms = ["macos"]             # optional
//! ```

use std::ops::Range;

use toml::{
    Spanned,
    de::{DeTable, DeValue},
};

use super::keys::Keys;
use crate::{
    api::{errors::ApiError, keymap::Platform},
    condition::Condition,
    error::ErrorCode,
    id,
    syntax::SyntaxError,
};

/// The bindings of one file, for all platforms.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct KeymapFile {
    pub(super) bindings: Vec<FileBinding>,
    pub(super) unbind: Vec<Unbind>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FileBinding {
    pub(super) command: String,
    pub(super) keys: Keys,
    pub(super) context: Option<Condition>,
    /// Empty means all.
    pub(super) platforms: Vec<Platform>,
    /// Where it is in the file: the line of `[[bindings]]`.
    pub(super) line: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Unbind {
    pub(super) command: String,
    pub(super) keys: Keys,
    /// Empty means all.
    pub(super) platforms: Vec<Platform>,
}

/// What could be read and what is wrong with the rest.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct ParsedFile {
    /// `None`: the file is not TOML. Otherwise the entries without errors.
    pub(super) file: Option<KeymapFile>,
    pub(super) errors: Vec<ApiError>,
}

const BINDINGS: &str = "bindings";
const UNBIND: &str = "unbind";
const COMMAND: &str = "command";
const KEYS: &str = "keys";
const CONTEXT: &str = "context";
const PLATFORMS: &str = "platforms";

/// `name` is what the errors call the file.
pub(super) fn parse(text: &str, name: &str) -> ParsedFile {
    let mut reader = Reader {
        text,
        name,
        errors: Vec::new(),
    };
    let (table, syntax_errors) = DeTable::parse_recoverable(text);
    if !syntax_errors.is_empty() {
        for error in syntax_errors {
            let start = error.span().map_or(text.len(), |span| span.start);
            reader.error(
                start,
                error.message(),
                "a TOML document with the tables [[bindings]] and [[unbind]]",
                "correct the syntax",
            );
        }
        return ParsedFile {
            file: None,
            errors: reader.errors,
        };
    }
    let file = reader.file(table.get_ref());
    ParsedFile {
        file: Some(file),
        errors: reader.errors,
    }
}

struct Reader<'a> {
    text: &'a str,
    name: &'a str,
    errors: Vec<ApiError>,
}

/// An entry without errors.
struct Entry {
    command: String,
    keys: Keys,
    context: Option<Condition>,
    platforms: Vec<Platform>,
    line: usize,
}

impl Reader<'_> {
    fn file(&mut self, table: &DeTable<'_>) -> KeymapFile {
        let mut file = KeymapFile::default();
        for (name, value) in table {
            match name.get_ref().as_ref() {
                BINDINGS => {
                    let entries = self.entries(value, BINDINGS);
                    file.bindings = entries
                        .into_iter()
                        .map(|entry| FileBinding {
                            command: entry.command,
                            keys: entry.keys,
                            context: entry.context,
                            platforms: entry.platforms,
                            line: entry.line,
                        })
                        .collect();
                }
                UNBIND => {
                    let entries = self.entries(value, UNBIND);
                    file.unbind = entries
                        .into_iter()
                        .map(|entry| Unbind {
                            command: entry.command,
                            keys: entry.keys,
                            platforms: entry.platforms,
                        })
                        .collect();
                }
                unknown => self.error(
                    name.span().start,
                    format!("unknown name `{unknown}`"),
                    "the tables [[bindings]] and [[unbind]]",
                    "correct the name or remove it",
                ),
            }
        }
        file
    }

    fn entries(&mut self, value: &Spanned<DeValue<'_>>, name: &str) -> Vec<Entry> {
        let Some(entries) = value.get_ref().as_array() else {
            self.error(
                value.span().start,
                format!("`{name}` is a {}", value.get_ref().type_str()),
                format!("a list of tables: [[{name}]]"),
                format!("write `[[{name}]]` before every entry"),
            );
            return Vec::new();
        };
        let entries = entries.iter();
        entries
            .filter_map(|entry| self.entry(entry, name))
            .collect()
    }

    /// `None` when the entry has errors; all of them are reported.
    fn entry(&mut self, value: &Spanned<DeValue<'_>>, list: &str) -> Option<Entry> {
        let start = value.span().start;
        let Some(table) = value.get_ref().as_table() else {
            self.error(
                start,
                format!("an entry of `{list}` is a {}", value.get_ref().type_str()),
                format!("a table: [[{list}]]"),
                format!("write `[[{list}]]` before every entry"),
            );
            return None;
        };
        let errors = self.errors.len();
        let (mut command, mut keys) = (None, None);
        let mut context = None;
        let mut platforms = Vec::new();
        for (name, value) in table {
            match name.get_ref().as_ref() {
                COMMAND => command = self.command(value),
                KEYS => keys = self.parsed(value, KEYS, Keys::parse),
                CONTEXT if list == BINDINGS => {
                    context = self.parsed(value, CONTEXT, Condition::parse);
                }
                PLATFORMS => platforms = self.platforms(value),
                unknown => {
                    let expected = match list {
                        BINDINGS => "`command`, `keys`, `context` or `platforms`",
                        _ => "`command`, `keys` or `platforms`",
                    };
                    self.error(
                        name.span().start,
                        format!("unknown name `{unknown}` in [[{list}]]"),
                        expected,
                        "correct the name or remove it",
                    );
                }
            }
        }
        for name in [COMMAND, KEYS] {
            if !table.contains_key(name) {
                self.error(
                    start,
                    format!("there is no `{name}` in [[{list}]]"),
                    "`command` and `keys`",
                    format!("add `{name}`"),
                );
            }
        }
        if self.errors.len() > errors {
            return None;
        }
        Some(Entry {
            command: command?,
            keys: keys?,
            context,
            platforms,
            line: self.line(start),
        })
    }

    fn command(&mut self, value: &Spanned<DeValue<'_>>) -> Option<String> {
        let command = self.string(value, COMMAND)?;
        if id::is_valid(command) {
            return Some(command.to_owned());
        }
        self.error(
            value.span().start,
            format!("`{command}` is not an id of a command"),
            "segments joined with dots; a segment is lowercase letters, digits and single dashes",
            "correct the id, for example `ui.find-action`",
        );
        None
    }

    fn platforms(&mut self, value: &Spanned<DeValue<'_>>) -> Vec<Platform> {
        const EXPECTED: &str = "a list of `macos`, `windows` and `linux`";
        let Some(names) = value.get_ref().as_array() else {
            let message = format!("`{PLATFORMS}` is a {}", value.get_ref().type_str());
            let fix = "write `platforms = [\"macos\"]`";
            self.error(value.span().start, message, EXPECTED, fix);
            return Vec::new();
        };
        let mut platforms = Vec::new();
        for name in names {
            let Some(text) = self.string(name, PLATFORMS) else {
                continue;
            };
            match text {
                "macos" => platforms.push(Platform::Macos),
                "windows" => platforms.push(Platform::Windows),
                "linux" => platforms.push(Platform::Linux),
                unknown => self.error(
                    name.span().start,
                    format!("unknown platform `{unknown}`"),
                    EXPECTED,
                    "correct the name",
                ),
            }
        }
        platforms
    }

    fn parsed<T>(
        &mut self,
        value: &Spanned<DeValue<'_>>,
        name: &str,
        parse: fn(&str) -> Result<T, SyntaxError>,
    ) -> Option<T> {
        let text = self.string(value, name)?;
        match parse(text) {
            Ok(parsed) => Some(parsed),
            Err(error) => {
                let span = value.span();
                let place = match self.offset_in(&span, text, error.offset) {
                    Some(offset) => format!("{}, {name}", self.place(offset)),
                    // With escapes the position in the file is another one.
                    None => format!(
                        "{}, {name}, column {}",
                        self.place(span.start),
                        error.column
                    ),
                };
                self.errors.push(error.at_exactly(place));
                None
            }
        }
    }

    /// Where the character of a text is in the file. `None` for a text that is not written as it is.
    fn offset_in(&self, span: &Range<usize>, text: &str, offset: usize) -> Option<usize> {
        let written = self.text.get(span.clone())?;
        let quotes = (written.len().checked_sub(text.len())?) / 2;
        let is_as_it_is = written.get(quotes..quotes + text.len()) == Some(text);
        is_as_it_is.then_some(span.start + quotes + offset)
    }

    fn string<'v>(&mut self, value: &'v Spanned<DeValue<'_>>, name: &str) -> Option<&'v str> {
        let text = value.get_ref().as_str();
        if text.is_none() {
            self.error(
                value.span().start,
                format!("a value of `{name}` is a {}", value.get_ref().type_str()),
                "a string",
                "put the value in quotes",
            );
        }
        text
    }

    fn error(
        &mut self,
        offset: usize,
        message: impl Into<String>,
        expected: impl Into<String>,
        fix: impl Into<String>,
    ) {
        let place = self.place(offset);
        let error = ErrorCode::KeymapInvalidFile.error(place, message, expected, fix);
        self.errors.push(error);
    }

    /// `file /home/me/keymap.toml, line 3, column 8`
    fn place(&self, offset: usize) -> String {
        let before = self.text.get(..offset).unwrap_or(self.text);
        let line_start = before.rfind('\n').map_or(0, |newline| newline + 1);
        let column = before[line_start..].chars().count() + 1;
        format!(
            "file {}, line {}, column {column}",
            self.name,
            self.line(offset)
        )
    }

    fn line(&self, offset: usize) -> usize {
        let before = self.text.get(..offset).unwrap_or(self.text);
        before.matches('\n').count() + 1
    }
}

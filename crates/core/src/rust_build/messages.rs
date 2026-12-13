//! The messages of the compiler, as `cargo --message-format=json` gives them — an object a line, the ones of `rustc`
//! inside `{"reason":"compiler-message"}` — made into what an answer to an agent needs (AG-6, docs/decisions/0125):
//! level, code, text, the place in the sources of the plugin, the label of the place, the notes and hints with their
//! replacements. Only the messages about the package of the plugin: the closed set is WebCyclone's.

use std::path::Path;

use serde_json::Value;

/// How much a message weighs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Error,
    Warning,
    Note,
    Help,
}

impl Level {
    fn of(level: &str) -> Self {
        match level {
            "error" | "error: internal compiler error" => Self::Error,
            "warning" => Self::Warning,
            "help" => Self::Help,
            _ => Self::Note,
        }
    }
}

/// A place in the sources of the plugin, as the compiler counts: lines and columns from 1, columns in characters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// Relative to the folder of the plugin: `rust/src/lib.rs`.
    pub path: String,
    pub line: u32,
    pub column: u32,
    pub end_line: u32,
    pub end_column: u32,
}

/// A note or a hint of a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    pub level: Level,
    pub message: String,
    pub place: Option<Place>,
    /// What the compiler suggests putting in place of `place`.
    pub replacement: Option<String>,
}

/// A message of the compiler.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub level: Level,
    /// `E0308`; `None` for a message without one.
    pub code: Option<String>,
    pub message: String,
    /// Where in the sources of the plugin; `None` for a message of no place, such as a symbol no file defines.
    pub place: Option<Place>,
    /// What the compiler says at the place.
    pub label: Option<String>,
    pub hints: Vec<Hint>,
}

/// What the lines of `cargo` said.
#[derive(Debug, Default)]
pub(super) struct Read {
    pub(super) messages: Vec<Message>,
    /// The files of the artifact of the package of the plugin: the module of a build.
    pub(super) artifacts: Vec<String>,
}

/// Reads the lines of `cargo`. `manifest` is the `Cargo.toml` of the copy: the messages of its package are kept;
/// `copy` is the real path of the copy, whose `src/` is `rust/src/` of the plugin.
pub(super) fn read(lines: &str, manifest: &Path, copy: &Path) -> Read {
    let mut read = Read::default();
    for line in lines.lines() {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let of_plugin = value
            .get("manifest_path")
            .and_then(Value::as_str)
            .is_some_and(|path| same_file(Path::new(path), manifest));
        match value.get("reason").and_then(Value::as_str) {
            Some("compiler-message") => {
                let Some(message) = value.get("message") else {
                    continue;
                };
                let Some(message) = simple(message, copy) else {
                    continue;
                };
                // Of another package only what stops the build: the set is the application's, not the plugin's.
                if of_plugin || message.level == Level::Error {
                    read.messages.push(message);
                }
            }
            Some("compiler-artifact") if of_plugin => {
                let files = value.get("filenames").and_then(Value::as_array);
                let files = files.into_iter().flatten().filter_map(Value::as_str);
                read.artifacts.extend(files.map(str::to_owned));
            }
            _ => {}
        }
    }
    read
}

fn same_file(a: &Path, b: &Path) -> bool {
    a == b || a.canonicalize().ok().as_deref() == Some(b)
}

/// The message of the compiler, without the summaries it adds at the end ("aborting due to 2 previous errors", "3
/// warnings emitted", the list of codes with explanations): they have no place and say nothing new.
fn simple(message: &Value, copy: &Path) -> Option<Message> {
    let text = message.get("message")?.as_str()?.to_owned();
    let level = message.get("level")?.as_str()?;
    let spans = spans(message);
    let code = message
        .get("code")
        .and_then(|code| code.get("code"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    if level == "failure-note" || (spans.is_empty() && code.is_none() && is_summary(&text)) {
        return None;
    }
    let primary = spans
        .iter()
        .find(|span| span.get("is_primary").and_then(Value::as_bool) == Some(true))
        .or_else(|| spans.first())
        .copied();
    let (place, label) = match primary {
        Some(span) => match in_plugin(span, copy) {
            Some(span) => (place(span, copy), label(span)),
            None => (None, label(span)),
        },
        None => (None, None),
    };
    let children = message.get("children").and_then(Value::as_array);
    let hints = children
        .into_iter()
        .flatten()
        .flat_map(|child| hints(child, copy))
        .collect();
    Some(Message {
        level: Level::of(level),
        code,
        message: text,
        place,
        label,
        hints,
    })
}

fn is_summary(text: &str) -> bool {
    text.starts_with("aborting due to")
        || text.ends_with("warning emitted")
        || text.ends_with("warnings emitted")
        || text.starts_with("Some errors have detailed explanations")
        || text.starts_with("For more information about")
}

fn spans(message: &Value) -> Vec<&Value> {
    let spans = message.get("spans").and_then(Value::as_array);
    spans.into_iter().flatten().collect()
}

fn label(span: &Value) -> Option<String> {
    span.get("label").and_then(Value::as_str).map(str::to_owned)
}

/// The span itself when it is in the sources of the plugin; else the call of the macro it came from, outward, that
/// is.
fn in_plugin<'a>(span: &'a Value, copy: &Path) -> Option<&'a Value> {
    let mut span = span;
    loop {
        if path_in_plugin(span.get("file_name")?.as_str()?, copy).is_some() {
            return Some(span);
        }
        span = span.get("expansion")?.get("span")?;
    }
}

/// `rust/src/…` for a file of the copy's `src/`: relative as cargo gives it, under the copy, or as the copy is
/// renamed in the module.
fn path_in_plugin(file: &str, copy: &Path) -> Option<String> {
    let relative = file
        .strip_prefix("plugin/")
        .or_else(|| {
            Path::new(file)
                .strip_prefix(copy)
                .ok()
                .and_then(|relative| relative.to_str())
        })
        .unwrap_or(file);
    let rest = relative.strip_prefix("src/")?;
    let names = Path::new(rest)
        .components()
        .all(|part| matches!(part, std::path::Component::Normal(_)));
    (names && !rest.is_empty()).then(|| format!("rust/src/{rest}"))
}

fn place(span: &Value, copy: &Path) -> Option<Place> {
    let number = |key: &str| {
        span.get(key)
            .and_then(Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
    };
    Some(Place {
        path: path_in_plugin(span.get("file_name")?.as_str()?, copy)?,
        line: number("line_start")?,
        column: number("column_start")?,
        end_line: number("line_end")?,
        end_column: number("column_end")?,
    })
}

/// A child of a message: a hint for each replacement it suggests, else one with its first place or none.
fn hints(child: &Value, copy: &Path) -> Vec<Hint> {
    let Some(message) = child.get("message").and_then(Value::as_str) else {
        return Vec::new();
    };
    let level = Level::of(child.get("level").and_then(Value::as_str).unwrap_or("note"));
    let spans = spans(child);
    let replaced: Vec<Hint> = spans
        .iter()
        .filter_map(|span| {
            let replacement = span.get("suggested_replacement")?.as_str()?;
            Some(Hint {
                level,
                message: message.to_owned(),
                place: in_plugin(span, copy).and_then(|span| place(span, copy)),
                replacement: Some(replacement.to_owned()),
            })
        })
        .collect();
    if !replaced.is_empty() {
        return replaced;
    }
    let first = spans.iter().find_map(|span| in_plugin(span, copy));
    vec![Hint {
        level,
        message: message.to_owned(),
        place: first.and_then(|span| place(span, copy)),
        replacement: None,
    }]
}

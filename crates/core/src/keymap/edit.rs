//! Changing the keymap file of the user in its text (AG-3, docs/decisions/0097), as the settings file is changed: a
//! binding is added as an entry `[[bindings]]` at the end, keys of a lower layer are taken away by an entry
//! `[[unbind]]` at the end, and the entries of a binding of the user are taken out with their lines; everything else
//! — comments, the order, the entries of others — stays byte for byte. The text after the edit is read again and must
//! say exactly what it said before with that change; otherwise nothing is written.

use super::{
    Keys,
    file::{self, FileBinding, KeymapFile, Unbind},
};
use crate::{
    api::{errors::ApiError, keymap::Platform},
    condition::Condition,
    error::ErrorCode,
};

/// A binding to add to the keymap file of the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewBinding {
    pub command: String,
    pub keys: Keys,
    /// As it was written: a condition that parses.
    pub context: Option<String>,
    /// Empty: every platform.
    pub platforms: Vec<Platform>,
}

/// What a change of the keymap file does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Edit {
    Bind(NewBinding),
    /// Takes `keys` away from `command`: the bindings of the user are taken out; `lower` — a binding of the default
    /// keymap or of a plugin runs it — adds an entry `[[unbind]]`.
    Unbind {
        command: String,
        keys: Keys,
        lower: bool,
    },
    /// Takes the entry `[[unbind]]` of `keys` out: a binding of a lower layer runs `command` again.
    GiveBack {
        command: String,
        keys: Keys,
    },
    /// Takes every entry of the command out: only the lower layers bind it.
    Reset {
        command: String,
    },
    /// One after the other, written together or not at all.
    All(Vec<Edit>),
}

/// The text of the file after `edit`; `name` is what the errors call the file.
pub(super) fn edited(text: &str, name: &str, edit: &Edit) -> Result<String, ApiError> {
    if let Edit::All(edits) = edit {
        let first = text.to_owned();
        return edits
            .iter()
            .try_fold(first, |text, edit| edited(&text, name, edit));
    }
    let before = read_whole(text, name)?;
    let (edited, expected) = match edit {
        Edit::All(_) => return Ok(text.to_owned()),
        Edit::GiveBack { command, keys } => {
            let is_gone = |entry: &Entry| match entry {
                Entry::Binding(_) => false,
                Entry::Unbind(unbind) => unbind.command == *command && unbind.keys == *keys,
            };
            let mut expected = before.clone();
            expected
                .unbind
                .retain(|unbind| !is_gone(&Entry::Unbind(unbind)));
            (without(text, name, is_gone).0, expected)
        }
        Edit::Reset { command } => {
            let is_gone = |entry: &Entry| match entry {
                Entry::Binding(binding) => binding.command == *command,
                Entry::Unbind(unbind) => unbind.command == *command,
            };
            let mut expected = before.clone();
            expected
                .bindings
                .retain(|binding| binding.command != *command);
            expected.unbind.retain(|unbind| unbind.command != *command);
            (without(text, name, is_gone).0, expected)
        }
        Edit::Bind(binding) => {
            let mut expected = before.clone();
            expected.bindings.push(FileBinding {
                command: binding.command.clone(),
                keys: binding.keys.clone(),
                context: match &binding.context {
                    Some(context) => {
                        Some(Condition::parse(context).map_err(|error| error.at(name))?)
                    }
                    None => None,
                },
                platforms: binding.platforms.clone(),
                line: 0,
            });
            (appended(text, &entry_of_binding(binding)), expected)
        }
        Edit::Unbind {
            command,
            keys,
            lower,
        } => {
            let is_gone = |entry: &Entry| match entry {
                Entry::Binding(binding) => binding.command == *command && binding.keys == *keys,
                Entry::Unbind(_) => false,
            };
            let (kept, removed) = without(text, name, is_gone);
            if removed == 0 && !lower {
                return Err(ErrorCode::KeymapInvalidKeys.error(
                    format!("file {name}"),
                    format!("the keys `{keys}` do not run the command {command}"),
                    "keys that commands.list gives for the command",
                    "take the keys from `keys` of the command in commands.list",
                ));
            }
            let mut expected = before.clone();
            expected
                .bindings
                .retain(|binding| !(binding.command == *command && binding.keys == *keys));
            let edited = match lower {
                true => {
                    expected.unbind.push(Unbind {
                        command: command.clone(),
                        keys: keys.clone(),
                        platforms: Vec::new(),
                    });
                    appended(&kept, &entry_of_unbind(command, keys))
                }
                false => kept,
            };
            (edited, expected)
        }
    };
    let after = read_whole(&edited, name)?;
    if same(&after, &expected) {
        Ok(edited)
    } else {
        Err(ErrorCode::KeymapInvalidFile.error(
            format!("file {name}"),
            "the file is laid out so that the change would change more than the one entry",
            "a keymap file of entries [[bindings]] and [[unbind]], each a table of its own",
            "write the change into the file yourself, or lay the file out as entries [[bindings]] and [[unbind]]",
        ))
    }
}

/// The file read, without errors: a file with errors is not changed, they are said first.
fn read_whole(text: &str, name: &str) -> Result<KeymapFile, ApiError> {
    let parsed = file::parse(text, name);
    match (parsed.file, parsed.errors.into_iter().next()) {
        (Some(file), None) => Ok(file),
        (_, Some(error)) => Err(error),
        (None, None) => Err(ErrorCode::KeymapInvalidFile.error(
            format!("file {name}"),
            "the file cannot be read",
            "a TOML document with the tables [[bindings]] and [[unbind]]",
            "correct the file",
        )),
    }
}

/// The same entries, wherever they are in the file.
fn same(left: &KeymapFile, right: &KeymapFile) -> bool {
    let bindings = |file: &KeymapFile| {
        let bindings = file.bindings.iter();
        bindings
            .map(|binding| {
                (
                    binding.command.clone(),
                    binding.keys.clone(),
                    binding.context.as_ref().map(ToString::to_string),
                    binding.platforms.clone(),
                )
            })
            .collect::<Vec<_>>()
    };
    bindings(left) == bindings(right) && left.unbind == right.unbind
}

/// A string of TOML: quoted, with what needs it escaped.
fn quoted(text: &str) -> String {
    toml::Value::String(text.to_owned()).to_string()
}

fn entry_of_binding(binding: &NewBinding) -> String {
    let mut entry = format!(
        "[[bindings]]\ncommand = {}\nkeys = {}\n",
        quoted(&binding.command),
        quoted(&binding.keys.to_string())
    );
    if let Some(context) = &binding.context {
        entry.push_str(&format!("context = {}\n", quoted(context)));
    }
    if !binding.platforms.is_empty() {
        let names: Vec<String> = binding
            .platforms
            .iter()
            .map(|platform| quoted(platform_key(*platform)))
            .collect();
        entry.push_str(&format!("platforms = [{}]\n", names.join(", ")));
    }
    entry
}

fn entry_of_unbind(command: &str, keys: &Keys) -> String {
    format!(
        "[[unbind]]\ncommand = {}\nkeys = {}\n",
        quoted(command),
        quoted(&keys.to_string())
    )
}

/// How the file names a platform.
fn platform_key(platform: Platform) -> &'static str {
    match platform {
        Platform::Macos => "macos",
        Platform::Windows => "windows",
        Platform::Linux => "linux",
    }
}

/// `text` with `entry` at its end, after an empty line.
fn appended(text: &str, entry: &str) -> String {
    let mut edited = text.to_owned();
    if !edited.is_empty() {
        if !edited.ends_with('\n') {
            edited.push('\n');
        }
        edited.push('\n');
    }
    edited.push_str(entry);
    edited
}

/// An entry of the file.
enum Entry<'a> {
    Binding(&'a FileBinding),
    Unbind(&'a Unbind),
}

/// The text without the entries that go, and how many were taken out. An entry is the comment right above its header, the header and the lines up to the next header, and one empty line after it;
/// the comments and empty lines right before the next header stay with that one.
fn without(text: &str, name: &str, is_gone: impl Fn(&Entry) -> bool) -> (String, usize) {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let is_header = |line: &str| line.trim_start().starts_with('[');
    let headers: Vec<usize> = (0..lines.len())
        .filter(|index| is_header(lines[*index]))
        .collect();
    let mut removed = vec![false; lines.len()];
    let mut count = 0;
    for (position, &start) in headers.iter().enumerate() {
        if !matches!(lines[start].trim(), "[[bindings]]" | "[[unbind]]") {
            continue;
        }
        let next = headers.get(position + 1).copied().unwrap_or(lines.len());
        let mut end = next;
        while end > start + 1 {
            let line = lines[end - 1].trim();
            if line.is_empty() || line.starts_with('#') {
                end -= 1;
            } else {
                break;
            }
        }
        let section: String = lines[start..end].concat();
        let mut first = start;
        while first > 0 && lines[first - 1].trim_start().starts_with('#') {
            first -= 1;
        }
        let blank = |index: usize| lines.get(index).is_some_and(|line| line.trim().is_empty());
        let mut last = end;
        if blank(last) && (first == 0 || blank(first - 1)) {
            last += 1;
        }
        let parsed = file::parse(&section, name);
        let Some(file) = parsed.file else {
            continue;
        };
        let matches = parsed.errors.is_empty()
            && match (file.bindings.as_slice(), file.unbind.as_slice()) {
                ([binding], []) => is_gone(&Entry::Binding(binding)),
                ([], [unbind]) => is_gone(&Entry::Unbind(unbind)),
                _ => false,
            };
        if matches {
            count += 1;
            for flag in &mut removed[first..last] {
                *flag = true;
            }
        }
    }
    let kept: String = lines
        .iter()
        .zip(&removed)
        .filter(|(_, removed)| !**removed)
        .map(|(line, _)| *line)
        .collect();
    (kept, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAME: &str = "keymap.toml";

    fn bind(command: &str, keys: &str, context: Option<&str>) -> Edit {
        Edit::Bind(NewBinding {
            command: command.into(),
            keys: Keys::parse(keys).unwrap(),
            context: context.map(Into::into),
            platforms: Vec::new(),
        })
    }

    fn unbind(command: &str, keys: &str, lower: bool) -> Edit {
        Edit::Unbind {
            command: command.into(),
            keys: Keys::parse(keys).unwrap(),
            lower,
        }
    }

    const FILE: &str = "# My keys.\n\n# Find Action my way.\n[[bindings]]\ncommand = \"ui.find-action\"\n\
                        keys = \"cmd-shift-p\"  # like elsewhere\n\n# Not this one.\n[[unbind]]\n\
                        command = \"project-tree.toggle\"\nkeys = \"cmd-1\"\n";

    /// AG-3: a binding is added at the end, and the rest of the file — comments, the order, the entries of others —
    /// stays byte for byte; an empty or missing file gets the entry alone; a context and platforms are written as TOML
    /// strings.
    #[test]
    fn ag3_a_binding_is_added_and_the_rest_of_the_file_stays() {
        let added = edited(FILE, NAME, &bind("editor.duplicate-line", "cmd-d", None)).unwrap();
        assert_eq!(
            added,
            format!(
                "{FILE}\n[[bindings]]\ncommand = \"editor.duplicate-line\"\nkeys = \"cmd-d\"\n"
            )
        );
        let parsed = file::parse(&added, NAME).file.unwrap();
        assert_eq!(
            parsed.bindings.last().unwrap().line,
            13,
            "the line of its header"
        );
        let empty = edited_with("", "ctrl-k ctrl-s", Some("editor && !read-only"));
        assert_eq!(
            empty,
            "[[bindings]]\ncommand = \"editor.duplicate-line\"\nkeys = \"ctrl-k ctrl-s\"\n\
             context = \"editor && !read-only\"\nplatforms = [\"macos\", \"linux\"]\n"
        );
        let no_newline = edited("# x", NAME, &bind("a.b", "f5", None)).unwrap();
        assert_eq!(
            no_newline,
            "# x\n\n[[bindings]]\ncommand = \"a.b\"\nkeys = \"f5\"\n"
        );
    }

    fn edited_with(text: &str, keys: &str, context: Option<&str>) -> String {
        let edit = Edit::Bind(NewBinding {
            command: "editor.duplicate-line".into(),
            keys: Keys::parse(keys).unwrap(),
            context: context.map(Into::into),
            platforms: vec![Platform::Macos, Platform::Linux],
        });
        edited(text, NAME, &edit).unwrap()
    }

    /// AG-3, AG-6: a file with errors is not changed — its first error is the answer —, nor one laid out so that the
    /// entry would change what it says.
    #[test]
    fn ag3_ag6_a_file_with_errors_or_another_layout_is_not_changed() {
        let broken = edited(
            "[[bindings]]\ncommand = 5\n",
            NAME,
            &bind("a.b", "f5", None),
        );
        assert_eq!(broken.unwrap_err().code, "keymap.invalid-file");
        let inline = "bindings = [{ command = \"a.b\", keys = \"f6\" }]\n";
        let refused = edited(inline, NAME, &bind("a.b", "f5", None)).unwrap_err();
        assert_eq!(refused.code, "keymap.invalid-file", "{refused}");
        let bad_context = edited("", NAME, &bind("a.b", "f5", Some("editor &&")));
        assert_eq!(bad_context.unwrap_err().code, "conditions.syntax");
    }

    /// U15: a reset takes out what the file says of the command, both kinds of entries, and nothing else; keys that are
    /// given back lose their entry `[[unbind]]` only; several edits are one text.
    #[test]
    fn u15_the_entries_of_a_command_are_taken_out() {
        let command = || "project-tree.toggle".to_owned();
        let bound = edited(FILE, NAME, &bind("project-tree.toggle", "cmd-7", None)).unwrap();
        let find = "# My keys.\n\n# Find Action my way.\n[[bindings]]\ncommand = \"ui.find-action\"\n\
                    keys = \"cmd-shift-p\"  # like elsewhere\n\n";
        let reset = edited(&bound, NAME, &Edit::Reset { command: command() }).unwrap();
        assert_eq!(reset, find);
        assert_eq!(
            edited(&reset, NAME, &Edit::Reset { command: command() }).unwrap(),
            find,
            "nothing is left to take out"
        );
        let keys = Keys::parse("cmd-1").unwrap();
        let back = Edit::GiveBack {
            command: command(),
            keys,
        };
        let back = edited(&bound, NAME, &back).unwrap();
        assert!(
            back.contains("cmd-7") && !back.contains("[[unbind]]"),
            "{back}"
        );
        let both = Edit::All(vec![
            unbind("ui.find-action", "cmd-shift-p", false),
            bind("a.b", "cmd-shift-p", None),
        ]);
        let both = edited(FILE, NAME, &both).unwrap();
        assert!(!both.contains("ui.find-action"), "{both}");
        assert!(both.ends_with("command = \"a.b\"\nkeys = \"cmd-shift-p\"\n"));
    }

    /// AG-3: keys of the user are taken out with their entry, the comments before the next entry stay; keys of a lower
    /// layer are taken away by an entry `[[unbind]]`; keys that run nothing of the command are refused.
    #[test]
    fn ag3_ag6_keys_are_taken_away_and_the_rest_stays() {
        let removed = edited(FILE, NAME, &unbind("ui.find-action", "cmd-shift-p", false)).unwrap();
        assert_eq!(
            removed,
            "# My keys.\n\n# Not this one.\n[[unbind]]\ncommand = \"project-tree.toggle\"\nkeys = \"cmd-1\"\n"
        );
        let lower = edited(FILE, NAME, &unbind("ui.find-action", "cmd-shift-a", true)).unwrap();
        assert_eq!(
            lower,
            format!("{FILE}\n[[unbind]]\ncommand = \"ui.find-action\"\nkeys = \"cmd-shift-a\"\n")
        );
        let both = edited(FILE, NAME, &unbind("ui.find-action", "cmd-shift-p", true)).unwrap();
        assert!(!both.contains("cmd-shift-p\"  #"), "{both}");
        assert!(
            both.ends_with("[[unbind]]\ncommand = \"ui.find-action\"\nkeys = \"cmd-shift-p\"\n")
        );
        let nothing = edited(FILE, NAME, &unbind("ui.find-action", "cmd-k", false)).unwrap_err();
        assert_eq!(nothing.code, "keymap.invalid-keys", "{nothing}");
    }
}

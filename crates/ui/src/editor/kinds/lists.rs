//! The indentation and the type of the file in front as the person changes them (E52, ED-153, ED-154,
//! docs/decisions/0177): the lists of the commands and what a row of them does, Convert Indents and Auto-Indent Lines.

use std::{collections::BTreeMap, ops::Range};

use rust_i18n::t;
use webcyclone_core::{
    LANGUAGES,
    api::{documents::Indentation, languages::Language},
};

use super::{indents, types};
use crate::{
    editor::{
        Editor, edits,
        menu::view::{List, open_list},
        status,
    },
    menus::{Item, Line},
    shell::status_bar::{self, INDENTATION_KEY},
    window::State,
};

/// The list of the indentations, over the item of the status bar that says the one of the file.
pub const CHOOSE_INDENTATION: &str = "editor.choose-indentation";
pub const CONVERT_TO_SPACES: &str = "editor.convert-indents-to-spaces";
pub const CONVERT_TO_TABS: &str = "editor.convert-indents-to-tabs";
pub const AUTO_INDENT_LINES: &str = "editor.auto-indent-lines";
pub const OVERRIDE_FILE_TYPE: &str = "editor.override-file-type";
pub const ASSOCIATE_WITH_FILE_TYPE: &str = "editor.associate-with-file-type";

/// The sizes the list offers; the one of the file is there too.
const SIZES: [u32; 3] = [2, 4, 8];
/// The rows of the lists that are not commands.
const SPACES: &str = "spaces-";
const TABS: &str = "tabs";
const TYPE: &str = "type-";
/// The name of the file says its type again.
const BY_THE_NAME: &str = "by-the-name";

/// The id of the row of a language, for the tests.
pub fn type_row(language: &str) -> String {
    format!("{TYPE}{language}")
}

pub(super) fn row(id: String, title: String, is_now: bool) -> Line {
    Line::Item(Item {
        detail: is_now.then(|| t!("editor.kinds.lists.now").into_owned()),
        ..Item::new(id, title)
    })
}

/// The line of the row that is chosen when the list opens.
fn line_of(lines: &[Line], id: &str) -> usize {
    let is_it = |line: &Line| matches!(line, Line::Item(item) if item.command == id);
    lines.iter().position(is_it).unwrap_or(0)
}

/// The id of the row of an indentation.
fn indentation_row(indentation: Indentation) -> String {
    match indentation.tabs {
        true => TABS.to_owned(),
        false => format!("{SPACES}{}", indentation.size),
    }
}

/// The list of the indentations; `false`: there is no text in front.
pub(super) fn choose_indentation(s: &mut State) -> bool {
    let front = s.editor.front();
    let Some((now, from)) = front.map(|tab| (tab.indentation, tab.parts.status.from)) else {
        return false;
    };
    let mut sizes = SIZES.to_vec();
    if !now.tabs && !sizes.contains(&now.size) {
        sizes.push(now.size);
        sizes.sort_unstable();
    }
    let spaces = sizes
        .into_iter()
        .map(|size| Indentation { size, tabs: false });
    let tabs = Indentation { tabs: true, ..now };
    let mut lines: Vec<Line> = spaces
        .chain([tabs])
        .map(|one| {
            Line::Item(Item {
                detail: (one == now).then(|| from.name()),
                ..Item::new(indentation_row(one), status_bar::indentation_text(one))
            })
        })
        .collect();
    lines.push(Line::Separator);
    let converts = [
        (
            CONVERT_TO_SPACES,
            t!("editor.kinds.commands.convert_to_spaces"),
        ),
        (CONVERT_TO_TABS, t!("editor.kinds.commands.convert_to_tabs")),
    ];
    lines.extend(converts.map(|(id, title)| row(id.to_owned(), title.into_owned(), false)));
    lines.extend(status::indents::rows(s));
    let line = line_of(&lines, &indentation_row(now));
    open_list(
        s,
        List {
            lines,
            line,
            over: Some(INDENTATION_KEY),
            chosen: Some(|s, id| {
                let size = id.strip_prefix(SPACES).and_then(|size| size.parse().ok());
                let now = s.editor.front().map(|tab| (tab.id, tab.indentation));
                let chosen = match (size, id) {
                    (Some(size), _) => Some(Indentation { size, tabs: false }),
                    (None, TABS) => now.map(|(_, now)| Indentation { tabs: true, ..now }),
                    // Convert Indents is a command.
                    _ => None,
                };
                let (Some((tab, _)), Some(chosen)) = (now, chosen) else {
                    return false;
                };
                indent_by(&mut s.editor, tab, chosen);
                true
            }),
        },
    );
    true
}

/// The document is typed on with this indentation, and the plugins know it.
fn indent_by(editor: &mut Editor, id: u64, indentation: Indentation) {
    if let Some(tab) = editor.tab_mut(id) {
        tab.indentation = indentation;
        tab.parts.status.from = status::indents::From::Person;
    }
    if let Some((tab, link)) = editor.tab_and_link(id) {
        tab.publish(&link.store);
    }
    editor.dirty = true;
}

/// Every language with its name for a person, by the names: the built-in ones and the ones of plugins.
fn languages(editor: &Editor) -> Vec<(String, String)> {
    let built_in = LANGUAGES.map(|id| (id.to_owned(), types::title(id).to_owned()));
    let mut languages = built_in.to_vec();
    if let Some(link) = &editor.link {
        let of_plugins = link.calls.registry().all::<Language>();
        languages.extend(of_plugins.iter().map(|entry| {
            let id = entry.value.id.clone();
            (id.clone(), id)
        }));
    }
    languages.sort_by_key(|(_, title)| title.to_lowercase());
    languages
}

/// The list of the types: for the file in front, or for every file like it.
pub(super) fn choose_type(s: &mut State, is_for_all: bool) -> bool {
    let Some(tab) = s.editor.front() else {
        return false;
    };
    let now = tab.language.clone();
    let mut lines = Vec::new();
    let title = match is_for_all {
        true => {
            let pattern = types::pattern_of(&tab.name);
            t!("editor.kinds.lists.not_associated", pattern = pattern)
        }
        false => t!("editor.kinds.lists.by_the_name"),
    };
    lines.push(row(BY_THE_NAME.to_owned(), title.into_owned(), false));
    lines.push(Line::Separator);
    let languages = languages(&s.editor).into_iter();
    lines.extend(languages.map(|(id, title)| {
        let is_now = id == now;
        row(type_row(&id), title, is_now)
    }));
    let line = line_of(&lines, &type_row(&now));
    let chosen: fn(&mut State, &str) -> bool = match is_for_all {
        true => |s, id| {
            types::associate(&mut s.editor, language_in(id));
            true
        },
        false => |s, id| {
            types::choose(&mut s.editor, language_in(id));
            true
        },
    };
    open_list(
        s,
        List {
            lines,
            line,
            over: None,
            chosen: Some(chosen),
        },
    );
    true
}

/// The language of a row; `None`: the row of the name of the file.
fn language_in(id: &str) -> Option<String> {
    id.strip_prefix(TYPE).map(str::to_owned)
}

/// What the commands change: every selection, the place of a caret without one.
fn selections(editor: &Editor) -> Option<(u64, Vec<Range<usize>>)> {
    let tab = editor.front()?;
    let carets = tab.edit.carets();
    let selections = carets.iter().map(|caret| {
        let (from, to) = (caret.anchor.min(caret.focus), caret.anchor.max(caret.focus));
        from..to
    });
    Some((tab.id, selections.collect()))
}

/// One edit for each place: two carets may be in one line.
fn at_once(edits: impl IntoIterator<Item = (Range<usize>, String)>) -> Vec<(Range<usize>, String)> {
    let by_place = edits.into_iter().map(|edit| (edit.0.start, edit));
    let by_place: BTreeMap<usize, _> = by_place.collect();
    by_place.into_values().collect()
}

/// To Spaces and To Tabs of Convert Indents: the selected lines, or the whole file, which is typed on so from then on.
/// `false`: there is no text in front.
pub(super) fn convert(editor: &mut Editor, tabs: bool) -> bool {
    let Some((id, selections)) = selections(editor) else {
        return false;
    };
    let Some(tab) = editor.tab(id) else {
        return false;
    };
    let to = Indentation {
        tabs,
        ..tab.indentation
    };
    let text = &tab.edit.text;
    let is_whole = selections.iter().all(Range::is_empty);
    let selections = match is_whole {
        true => std::iter::once(0..text.len()).collect(),
        false => selections,
    };
    let made = selections
        .iter()
        .flat_map(|selected| indents::convert(text, selected, to));
    let made = at_once(made);
    // A file of a library may be left as it is: then nothing of it changes.
    let is_done = made.is_empty() || edits::make(editor, id, &made, None);
    if is_done && is_whole {
        indent_by(editor, id, to);
    }
    true
}

/// Auto-Indent Lines: the selected lines, or the one of each caret, stand where the lines around them say.
pub(super) fn auto_indent(editor: &mut Editor) -> bool {
    let Some((id, selections)) = selections(editor) else {
        return false;
    };
    let Some(tab) = editor.tab(id) else {
        return false;
    };
    let made = selections.iter().flat_map(|selected| {
        indents::auto_indent(&tab.edit.text, selected, tab.indentation, &tab.language)
    });
    let made = at_once(made);
    edits::make(editor, id, &made, None);
    true
}

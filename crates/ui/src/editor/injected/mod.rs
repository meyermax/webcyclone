//! Strings in another language (L45, LG-085–LG-087, docs/decisions/0210): a query in a template has the colors of SQL, markup the
//! ones of HTML. Which language a string is in say a comment before it, `language=SQL`, and the rules of the settings
//! ([`find`]). The list of ⌥⏎ puts such a comment, takes it away, and opens the text of the string without its escapes
//! ([`card`]).

pub mod card;
pub mod find;
pub mod languages;
pub mod queries;

#[cfg(test)]
mod tests;

use std::ops::Range;

use rune::{Color, TextHighlight};
use rune_kit::syntax::Syntax;
use rust_i18n::t;
use webcyclone_core::{
    ErrorCode,
    api::{
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        manifest::Contribution,
        settings::{Setting, Settings as _},
        values::{Value, ValueKind},
    },
};

use self::{
    find::{By, Injection, Rule, injections, string_at},
    languages::{Embedded, LANGUAGES},
};
use super::{
    Editor, Tab,
    bookmarks::plugin::text_of,
    code, completion,
    menu::view::{List, open_list},
    refactor::intentions::list::{Refactoring, Row},
    regexp::read,
    structure::Structure,
    text::Change,
    words,
};
use crate::{
    color_schemes,
    menus::{Item, Line},
    window::State,
};

/// The rules: `tag sql: SQL`.
pub const RULES: &str = "editor.language-injections";
/// Puts the comment with a language before the string at the caret; without the language there is a list of them.
pub const INJECT: &str = "editor.inject-language";
/// Takes the comment away.
pub const TAKE_AWAY: &str = "editor.uninject-language";
/// Opens the text of the string at the caret in a card.
pub const EDIT: &str = "editor.edit-fragment";
const LANGUAGE: &str = "language";

/// The rules until the person writes other ones: the tags that the libraries have, and the queries without a tag.
const AT_FIRST: [&str; 11] = [
    "tag sql: SQL",
    "tag gql: GraphQL",
    "tag graphql: GraphQL",
    "tag html: HTML",
    "tag css: CSS",
    "tag styled.*: CSS",
    // `styled(Button)`, also with `.attrs(…)` after it.
    "tag styled()*: CSS",
    "tag keyframes: CSS",
    "tag createGlobalStyle: CSS",
    "text query: SQL",
    "text query: GraphQL",
];
/// A longer string keeps its one color: it is read whole whenever it changes.
const LONGEST: usize = 64 * 1024;

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    pub card: Option<card::Card>,
    /// The rules as the settings have them, and as they are read.
    written: Vec<String>,
    rules: Vec<Rule>,
    /// Grows with other rules.
    version: u32,
}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {
    /// The version of the text and of the rules, and the rows, that were looked at.
    of: Option<(u32, u32, Vec<Range<usize>>)>,
    /// The pieces of the strings there; `None`: of no kind, as the text of the code.
    pieces: Vec<(Range<usize>, Option<Syntax>)>,
}

pub fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str, parameters: Vec<Parameter>| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters,
        })
    };
    let language = Parameter {
        name: LANGUAGE.into(),
        kind: ValueKind::Text,
        required: false,
    };
    let rules = Value::Texts(AT_FIRST.map(str::to_owned).to_vec());
    vec![
        Contribution::from(Setting {
            key: RULES.into(),
            kind: rules.kind(),
            default: rules,
            description_key: "editor.injected.settings.rules".into(),
            choices: Vec::new(),
            program: false,
        }),
        command(INJECT, "editor.injected.commands.inject", vec![language]),
        command(TAKE_AWAY, "editor.injected.commands.take_away", Vec::new()),
        command(EDIT, "editor.injected.commands.edit", Vec::new()),
    ]
}

/// The start of a frame: the strings in sight are looked at when they are other ones. Whether a color changed.
pub fn poll(s: &mut State) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let line = s.code_font.style().line_px();
    let editor = &mut s.editor;
    let written = match project.settings.get(RULES.into()) {
        Ok(Value::Texts(written)) => written,
        _ => Vec::new(),
    };
    let own = &mut editor.parts.injected;
    if own.written != written {
        own.rules = written.iter().filter_map(|rule| Rule::read(rule)).collect();
        own.written = written;
        own.version += 1;
    }
    let mut changed = false;
    for id in editor.texts_in_sight() {
        let height = editor.height.points_of(id);
        let Some(tab) = editor.tabs.iter_mut().find(|tab| tab.id == id) else {
            continue;
        };
        if code::is_a_script(&tab.language) {
            changed |= look(tab, &editor.parts.injected, line, height);
        }
    }
    changed
}

fn look(tab: &mut Tab, own: &InWindow, line: f32, height: f32) -> bool {
    let rows = words::in_sight(tab, &tab.rows(), line, height);
    let now = (tab.version, own.version, rows);
    if tab.parts.injected.of.as_ref() == Some(&now) || *tab.edit.text != *tab.snapshot {
        return false;
    }
    let Some(structure) = tab.structure() else {
        // It is read soon.
        return false;
    };
    let found = injections(structure, &tab.snapshot, &now.2, &own.rules);
    let pieces: Vec<_> = found
        .iter()
        .flat_map(|injection| pieces_of(&tab.snapshot, injection))
        // Only what is in sight: Rune looks through all of them for each letter it paints.
        .filter(|(range, _)| {
            let mut rows = now.2.iter();
            rows.any(|row| range.start < row.end && row.start < range.end)
        })
        .collect();
    let kept = &mut tab.parts.injected;
    kept.of = Some(now);
    let differs = kept.pieces != pieces;
    kept.pieces = pieces;
    differs
}

/// The kinds of the words of a text in a language.
fn kinds_in(language: &Embedded, text: &str) -> Vec<(Range<usize>, Syntax)> {
    if language.lexer != "regexp" {
        return code::tokens(language.lexer, text);
    }
    let parts = read::read(text, read::Flags::default()).parts;
    let kinds = parts.into_iter();
    kinds
        .map(|(range, part)| (range, super::regexp::kind_of(part)))
        .collect()
}

/// The pieces of a string with their kinds: all of it but the code of `${…}`, which has the colors of the code.
fn pieces_of(text: &str, injection: &Injection) -> Vec<(Range<usize>, Option<Syntax>)> {
    let inside = &injection.inside;
    if inside.len() > LONGEST {
        return Vec::new();
    }
    // A name stands where the code is, so that what is around it is read as if the value were there.
    let mut read = injection.prefix.clone();
    let mut at = inside.start;
    for hole in &injection.holes {
        read.push_str(&text[at..hole.start]);
        read.extend(std::iter::repeat_n('x', hole.len()));
        at = hole.end;
    }
    read.push_str(&text[at..inside.end]);
    read.push_str(&injection.suffix);
    let before = injection.prefix.len();
    let mut pieces = Vec::new();
    // What is between the words of the language, without the code.
    let mut push = |range: Range<usize>, kind: Option<Syntax>| {
        let mut at = range.start;
        for hole in &injection.holes {
            if hole.end <= at || hole.start >= range.end {
                continue;
            }
            if at < hole.start {
                pieces.push((at..hole.start, kind));
            }
            at = hole.end;
        }
        if at < range.end {
            pieces.push((at..range.end, kind));
        }
    };
    let mut at = inside.start;
    for (range, kind) in kinds_in(injection.language, &read) {
        if range.end <= before || range.start >= before + inside.len() {
            continue;
        }
        let start = (inside.start + range.start.saturating_sub(before)).max(at);
        let end = (inside.start + range.end - before).min(inside.end);
        if start >= end {
            continue;
        }
        if at < start {
            push(at..start, None);
        }
        push(start..end, Some(kind));
        at = end;
    }
    if at < inside.end {
        push(at..inside.end, None);
    }
    pieces
}

/// The text is another version: the colors behind the edit move with it until the strings are looked at again.
pub fn edited(tab: &mut Tab, change: &Change) {
    let replaced = &change.replaced;
    tab.parts.injected.pieces.retain_mut(|(range, _)| {
        if range.start >= replaced.end {
            let moved = |at: usize| at + change.inserted - replaced.len();
            *range = moved(range.start)..moved(range.end);
            return true;
        }
        range.end <= replaced.start
    });
}

pub fn highlights(s: &State, tab: &Tab) -> Vec<TextHighlight> {
    let pieces = &tab.parts.injected.pieces;
    // Between a key and the next frame the text is newer than its snapshot.
    if pieces.is_empty() || tab.edit.text.len() != tab.snapshot.len() {
        return Vec::new();
    }
    let look = color_schemes::on_code(&s.look);
    let theme = code::syntax_theme(&look, &tab.language);
    let pieces = pieces.iter().map(|(range, kind)| {
        let color = kind.map_or_else(|| look.text(), |kind| theme.color(kind));
        TextHighlight::new(range.clone(), Color::TRANSPARENT)
            .color(color)
            .pad(0.)
            .vpad(0.)
    });
    pieces.collect()
}

/// A string of the text in front that a command is about.
struct Here {
    range: Range<usize>,
    /// Where a comment goes.
    before: usize,
    injection: Option<Injection>,
}

fn at_the_caret(editor: &Editor) -> Option<Here> {
    let tab = editor.front()?;
    if !code::is_a_script(&tab.language) || *tab.edit.text != *tab.snapshot {
        return None;
    }
    let read;
    let structure = match tab.structure() {
        Some(structure) => structure.as_ref(),
        None => {
            read = Structure::of(&tab.language, &tab.snapshot);
            &read
        }
    };
    let text = &tab.snapshot;
    let (range, before) = string_at(structure, text, tab.edit.focus)?;
    let rules = &editor.parts.injected.rules;
    let found = injections(structure, text, std::slice::from_ref(&range), rules);
    let injection = found.into_iter().find(|found| found.range == range);
    Some(Here {
        range,
        before,
        injection,
    })
}

/// What the list of ⌥⏎ has about the string at the caret.
pub(super) fn rows(editor: &Editor) -> Vec<Row> {
    let Some(here) = at_the_caret(editor) else {
        return Vec::new();
    };
    let row = |title: String, command: &'static str| {
        Row::Command(Refactoring::new(title, command, Vec::new()))
    };
    let Some(injection) = here.injection else {
        let title = t!("editor.injected.inject").into_owned();
        return vec![row(title, INJECT)];
    };
    let name = injection.language.name;
    let edit = t!("editor.injected.edit", language = name).into_owned();
    let mut rows = vec![row(edit, EDIT)];
    if matches!(injection.by, By::Comment(_)) {
        let title = t!("editor.injected.take_away", language = name).into_owned();
        rows.push(row(title, TAKE_AWAY));
    }
    rows
}

/// The comment with a language goes before the string at the caret.
fn inject(editor: &mut Editor, language: &Embedded) {
    let here = at_the_caret(editor).filter(|here| here.injection.is_none());
    let (Some(here), Some(tab)) = (here, editor.front()) else {
        return;
    };
    let (id, caret) = (tab.id, tab.edit.focus);
    let comment = format!("/* language={} */ ", language.name);
    let after = caret + comment.len();
    if super::edits::make(
        editor,
        id,
        &[(here.before..here.before, comment)],
        Some((after, after)),
    ) {
        completion::heard(editor, id);
    }
}

/// The comment that says the language of the string at the caret goes, with the blanks behind it.
fn take_away(editor: &mut Editor) {
    let comment = at_the_caret(editor).and_then(|here| match here.injection?.by {
        By::Comment(comment) => Some(comment),
        By::Rule => None,
    });
    let (Some(comment), Some(tab)) = (comment, editor.front()) else {
        return;
    };
    let (id, caret, text) = (tab.id, tab.edit.focus, &tab.snapshot);
    let is_blank = |letter: char| matches!(letter, ' ' | '\t');
    let after = text[comment.end..].trim_start_matches(is_blank);
    let mut range = comment.start..text.len() - after.len();
    // A comment that has a line of its own goes with the line.
    let line = text[..range.start].trim_end_matches(is_blank).len();
    if after.starts_with('\n') && (line == 0 || text[..line].ends_with('\n')) {
        range = line..range.end + 1;
    }
    let after = caret - range.len();
    if super::edits::make(editor, id, &[(range, String::new())], Some((after, after))) {
        completion::heard(editor, id);
    }
}

/// The list of the languages at the caret.
fn choose(s: &mut State) {
    let lines = LANGUAGES.iter().map(|language| {
        Line::Item(Item::new(
            language.name.to_owned(),
            language.name.to_owned(),
        ))
    });
    let list = List {
        chosen: Some(|s, name| {
            let language = Embedded::of(name);
            if let Some(language) = language {
                inject(&mut s.editor, language);
            }
            language.is_some()
        }),
        ..List::of_commands(lines.collect())
    };
    open_list(s, list);
}

/// Does a command of the part; `None`: it is not one.
pub fn run(s: &mut State, command: &str, args: &[Argument]) -> Option<Result<(), ApiError>> {
    if ![INJECT, TAKE_AWAY, EDIT].contains(&command) {
        return None;
    }
    let editor = &mut s.editor;
    let Some(here) = at_the_caret(editor) else {
        let none = t!("editor.injected.none_here").into_owned();
        super::language::tools::say(editor, none);
        return Some(Ok(()));
    };
    match command {
        TAKE_AWAY => take_away(editor),
        EDIT => card::open(s, here.range, here.injection),
        _ => match text_of(args, LANGUAGE) {
            None => choose(s),
            Some(name) => {
                let Some(language) = Embedded::of(name) else {
                    let known: Vec<_> = LANGUAGES.iter().map(|it| it.name).collect();
                    let known = known.join(", ");
                    return Some(Err(ErrorCode::CommandsInvalidArguments.error(
                        format!("command {INJECT}"),
                        format!("no language `{name}` for a string"),
                        "the argument `language`",
                        format!("give one of {known}"),
                    )));
                };
                inject(editor, language);
            }
        },
    }
    Some(Ok(()))
}

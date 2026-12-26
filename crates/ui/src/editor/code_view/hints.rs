//! Inlay hints (N30, NV-32, NV-33, NV-35, docs/decisions/0186): the name of the parameter before an argument, the type of a
//! variable after its name, as the provider of the language knows them. They are no part of the text: the field of Rune
//! keeps a room for each before the letter it stands at ([`Rooms`](super::folding::Rooms)), and here is what is drawn there.
//! At the end of a line there is nothing to move, so a hint there has no room.
//!
//! The provider is asked for the lines in sight after the text has stayed the same for [`PAUSE`], for every kind at once:
//! what a person wants to see is chosen here, so a switch works at once.

use std::time::Duration;

use rune::{El, Mods, PointerPress, TextStyle, Tx, row, text};
use rust_i18n::t;
use webcyclone_core::{
    SettingsStore,
    api::{
        code_insight::{InlayHint, InlayHintKind},
        languages::{Feature, Target},
        positions,
        settings::Settings as _,
        text::{Position, Range},
        values::Value,
    },
};
use webcyclone_view_api::Look;

use super::{
    folding::{self, Rooms, folds::Change},
    marks::Services,
    menu::{self, Act, Item, Line, Menu, Place},
    reading::{Read, Reading},
    rows::Rows,
    settings::{self, choice, is_on},
    wraps::is_among,
};
use crate::{
    editor::{
        Editor, Tab, follow_the_front,
        language::{ask::Question, tools},
        sight::Height,
        splits::view::enter_tab,
        take_focus,
        view::{PAD_X, PAD_Y},
        words,
    },
    settings_window::pages::Page,
    shell::power,
    window::State,
};

/// When they are shown: one of the three below.
pub const HINTS: &str = "editor.inlay-hints";
pub const ALWAYS: &str = "always";
/// While Control and Option are held down (Push-to-Hint of the reference).
pub const WHILE_HELD: &str = "while-held";
pub const NEVER: &str = "never";
/// Which of them.
pub const PARAMETERS: &str = "editor.inlay-hints-parameters";
/// The names before the arguments that say something themselves too: a name, a call, a function.
pub const EVERY_PARAMETER: &str = "editor.inlay-hints-every-parameter";
pub const TYPES: &str = "editor.inlay-hints-types";
/// The values of the members of an enumeration.
pub const VALUES: &str = "editor.inlay-hints-values";
/// The functions whose arguments have no names.
pub const EXCEPT: &str = "editor.inlay-hints-except";
/// Shows them or does not, in every text.
pub const TOGGLE: &str = "editor.toggle-inlay-hints";
pub const CONFIGURE: &str = "editor.configure-inlay-hints";

/// The page of the settings window with its settings.
const IN_THE_SETTINGS: Page = Page::Own("inlay-hints");
/// How long the text stays the same before it is asked about again.
const PAUSE: Duration = Duration::from_millis(250);
/// How much smaller than the code a hint is, and how much of the color of the text its ground has.
const SHARE: f32 = 0.85;
const GROUND: f32 = 0.08;
/// The room between the edge of a hint and its words, and between its edge and the code.
const PAD: f32 = 4.;
const APART: f32 = 1.;
/// A longer hint is cut: a type may take pages.
const LONGEST: usize = 40;
/// How far before an argument the name of its function is looked for, in bytes.
const FAR: usize = 4_000;

/// The key of a hint by the byte it stands before.
pub fn hint_key(offset: usize) -> String {
    format!("inlay-hint-{offset}")
}

/// A hint in a version of the text.
#[derive(Clone, Debug, PartialEq)]
pub struct Hint {
    /// The byte it stands before, and the line of that.
    pub offset: usize,
    pub line: usize,
    pub kind: InlayHintKind,
    pub label: String,
    /// How wide it is, and how many cells of the code it takes. Known once it is shown.
    width: f32,
    cells: usize,
}

/// What an answer is about: the version of the text, the other texts that are open, the lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Of {
    version: u32,
    others: u64,
    first: usize,
    last: usize,
}

/// Which hints a person wants to see now.
#[derive(Clone, Debug, PartialEq)]
struct Wanted {
    parameters: bool,
    every_parameter: bool,
    types: bool,
    values: bool,
    except: Vec<String>,
    style: TextStyle,
}

/// The hints of a tab, in the order of the text.
#[derive(Default)]
pub struct Hints {
    /// All that the provider said.
    all: Vec<Hint>,
    /// The ones that are seen, and what they were chosen by; `None`: they are to be chosen again.
    shown: Vec<Hint>,
    by: Option<Wanted>,
    of: Option<Of>,
    asking: Option<(Of, Question)>,
}

impl Hints {
    /// The text is another version: the hints go with it until the provider is asked again.
    pub fn edited(&mut self, change: &Change) {
        move_hints(&mut self.all, change);
        move_hints(&mut self.shown, change);
    }

    /// The rooms the field keeps for them.
    pub fn rooms(&self) -> Rooms {
        let mut rooms: Rooms = Vec::new();
        for hint in &self.shown {
            match rooms.last_mut() {
                Some((at, cells)) if *at == hint.offset => *cells += hint.cells,
                _ => rooms.push((hint.offset, hint.cells)),
            }
        }
        rooms
    }

    /// The lines that have one, each once.
    pub fn lines(&self) -> Vec<usize> {
        let mut lines: Vec<usize> = self.shown.iter().map(|hint| hint.line).collect();
        lines.dedup();
        lines
    }

    #[cfg(test)]
    pub(super) fn shown(&self) -> &[Hint] {
        &self.shown
    }

    /// Whether the provider said what there is in the text as it is now.
    #[cfg(test)]
    pub(super) fn is_answered(&self) -> bool {
        self.of.is_some() && self.asking.is_none()
    }
}

/// The hints after an edit: one whose letter is gone goes too. What is typed at a hint is the argument its name is for, or
/// the end of the name its type is of.
fn move_hints(hints: &mut Vec<Hint>, change: &Change) {
    let replaced = &change.replaced;
    hints.retain(|hint| !replaced.contains(&hint.offset));
    for hint in hints {
        let is_of_what_is_typed =
            replaced.is_empty() && hint.offset == replaced.start && is_a_parameter(hint.kind);
        if hint.offset >= replaced.end && !is_of_what_is_typed {
            hint.offset = hint.offset + change.inserted - replaced.len();
            hint.line = hint.line.saturating_add_signed(change.lines);
        }
    }
}

fn is_a_parameter(kind: InlayHintKind) -> bool {
    matches!(
        kind,
        InlayHintKind::Parameter | InlayHintKind::ParameterOfExpression
    )
}

/// Whether there is a kind that a person wants to see.
fn is_any_wanted(settings: &SettingsStore) -> bool {
    let kinds = [PARAMETERS, TYPES, VALUES];
    let may = choice(settings, HINTS) != NEVER && !power::is_saved(settings);
    may && kinds.iter().any(|kind| is_on(settings, kind))
}

impl Wanted {
    fn of(settings: &SettingsStore, is_held: bool, style: TextStyle) -> Self {
        let is_seen = match choice(settings, HINTS).as_str() {
            NEVER => false,
            _ if power::is_saved(settings) => false,
            WHILE_HELD => is_held,
            _ => true,
        };
        let except = match settings.get(EXCEPT.into()) {
            Ok(Value::Texts(names)) => names,
            _ => Vec::new(),
        };
        Self {
            parameters: is_seen && is_on(settings, PARAMETERS),
            every_parameter: is_seen
                && is_on(settings, PARAMETERS)
                && is_on(settings, EVERY_PARAMETER),
            types: is_seen && is_on(settings, TYPES),
            values: is_seen && is_on(settings, VALUES),
            except,
            style,
        }
    }

    fn has(&self, hint: &Hint, content: &str) -> bool {
        match hint.kind {
            InlayHintKind::Type => self.types,
            InlayHintKind::EnumValue => self.values,
            InlayHintKind::Other => self.types || self.parameters,
            InlayHintKind::Parameter => self.parameters && !self.leaves_out(hint, content),
            InlayHintKind::ParameterOfExpression => {
                self.every_parameter && !self.leaves_out(hint, content)
            }
        }
    }

    /// Whether the function whose argument it is has no names before its arguments.
    fn leaves_out(&self, hint: &Hint, content: &str) -> bool {
        if self.except.is_empty() {
            return false;
        }
        called(content, hint.offset).is_some_and(|called| {
            is_among(&self.except, &called) || is_among(&self.except, last_of(&called))
        })
    }
}

/// The function an argument is given to, as it is written: `console.log`, `Shop`.
fn called(content: &str, argument: usize) -> Option<String> {
    let bytes = &content.as_bytes()[argument.saturating_sub(FAR)..argument];
    let mut depth = 0_usize;
    let mut quote = None;
    for (at, &byte) in bytes.iter().enumerate().rev() {
        if let Some(sign) = quote {
            let is_escaped = at > 0 && bytes[at - 1] == b'\\';
            if byte == sign && !is_escaped {
                quote = None;
            }
            continue;
        }
        match byte {
            b'"' | b'\'' | b'`' => quote = Some(byte),
            b')' | b']' | b'}' => depth += 1,
            b'(' if depth == 0 => return name_before(&bytes[..at]),
            b'[' | b'{' if depth == 0 => return None,
            b'(' | b'[' | b'{' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// The name a text ends with, without what stands between it and the end: the types it is called with.
fn name_before(bytes: &[u8]) -> Option<String> {
    let mut end = bytes.trim_ascii_end().len();
    if bytes[..end].ends_with(b">") {
        let mut depth = 0_usize;
        end = bytes[..end].iter().rposition(|byte| {
            match byte {
                b'>' => depth += 1,
                b'<' => depth = depth.saturating_sub(1),
                _ => {}
            }
            depth == 0
        })?;
    }
    let is_of_a_name = |byte: &u8| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$' | b'.' | b'?') || *byte >= 0x80
    };
    let start = bytes[..end].iter().rposition(|byte| !is_of_a_name(byte));
    let name = &bytes[start.map_or(0, |start| start + 1)..end];
    let name = String::from_utf8_lossy(name).replace('?', "");
    let name = name.trim_matches('.');
    (!name.is_empty()).then(|| name.to_owned())
}

/// The name of a method without what it is of.
fn last_of(called: &str) -> &str {
    called.rsplit('.').next().unwrap_or(called)
}

/// The hints of an answer at their bytes. `near`: where one of the lines before all of them starts, and the line.
fn placed(content: &str, near: (usize, usize), mut hints: Vec<InlayHint>) -> Vec<Hint> {
    hints.sort_by_key(|hint| hint.position);
    let (mut start, mut line) = near;
    let mut placed = Vec::new();
    for hint in hints {
        let of = hint.position.line as usize;
        while line < of {
            let Some(feed) = content[start..].find('\n') else {
                return placed;
            };
            start += feed + 1;
            line += 1;
        }
        let label = shortened(&hint);
        if line != of || label.is_empty() {
            continue;
        }
        let row = content[start..].split('\n').next().unwrap_or_default();
        let at = Position::new(0, hint.position.character);
        placed.push(Hint {
            offset: start + positions::offset(row, at),
            line,
            kind: hint.kind,
            label,
            width: 0.,
            cells: 0,
        });
    }
    placed
}

/// The words of a hint in one line that is not too long.
fn shortened(hint: &InlayHint) -> String {
    let words: Vec<&str> = hint.label.split_whitespace().collect();
    let words = words.join(" ");
    match words.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", words[..end].trim_end()),
        None => words,
    }
}

/// Asks for the hints of the lines in sight, unless they are there or on their way.
pub(super) fn ask(
    tab: &mut Tab,
    services: &Services,
    others: u64,
    height: &Height,
    reading: &mut Reading,
) {
    let settings = services.settings;
    let is_wanted = is_any_wanted(settings)
        && services
            .calls
            .has_feature(&tab.language, Feature::InlayHints);
    if !is_wanted {
        let hints = &mut tab.parts.code_view.hints;
        *hints = Hints {
            shown: std::mem::take(&mut hints.shown),
            ..Hints::default()
        };
        return;
    }
    let Some((first, last)) = height.lines_around(tab, words::STEP) else {
        return;
    };
    let of = Of {
        version: tab.version,
        others,
        first: first / words::STEP * words::STEP,
        last: ((last / words::STEP + 1) * words::STEP).min(tab.lines.saturating_sub(1)),
    };
    let hints = &tab.parts.code_view.hints;
    let asked = hints.asking.as_ref().map(|(asked, _)| asked);
    if hints.of.as_ref() == Some(&of) || asked == Some(&of) {
        return;
    }
    let near = (tab.start_of(of.first), of.first);
    let end = tab.start_of(of.last);
    let last = tab.snapshot[end..].split('\n').next().unwrap_or_default();
    let line = |line: usize| u32::try_from(line).unwrap_or(u32::MAX);
    let lines = Range {
        start: Position::new(line(of.first), 0),
        end: Position::new(line(of.last), positions::utf16_len(last)),
    };
    let pause = services.runtime.timer(PAUSE);
    let calls = services.calls.clone();
    let (id, record, content) = (tab.id, tab.record(), tab.snapshot.clone());
    let question = reading.ask(move |_| async move {
        pause.await;
        let answer = match calls.inlay_hints(&record, lines) {
            Ok(request) => request.await.ok().flatten(),
            Err(_) => None,
        };
        Read::Hints {
            tab: id,
            of,
            found: answer.map(|answer| placed(&content, near, answer.value)),
        }
    });
    tab.parts.code_view.hints.asking = Some((of, question));
}

/// What the provider answered; `None`: nothing, and what was known stays.
pub(super) fn heard(tab: &mut Tab, of: Of, found: Option<Vec<Hint>>) {
    let version = tab.version;
    let hints = &mut tab.parts.code_view.hints;
    let answered = hints.asking.take_if(|(asked, _)| *asked == of);
    if answered.is_none() || version != of.version {
        return;
    }
    hints.of = Some(of);
    if let Some(found) = found {
        hints.all = found;
        hints.by = None;
    }
}

/// The modifier keys changed: whether the ones that show the hints are held.
pub fn modifiers(editor: &mut Editor, mods: Mods) {
    let is_held = mods.ctrl && mods.alt && !mods.cmd && !mods.shift;
    editor.parts.code_view.hints_held = is_held;
}

/// Chooses which hints of the texts in sight are seen, and makes room for them. Whether a text looks another way.
pub(in crate::editor) fn follow(s: &mut State) -> bool {
    let editor = &mut s.editor;
    let Some(settings) = editor.link.as_ref().map(|link| link.settings.clone()) else {
        return false;
    };
    let is_held = editor.parts.code_view.hints_held;
    let mut changed = false;
    for id in editor.texts_in_sight() {
        // The hints are of a version, the field is newer.
        if editor.dirty && editor.front == Some(id) {
            continue;
        }
        let Some(tab) = editor.tab_mut(id) else {
            continue;
        };
        let hints = &tab.parts.code_view.hints;
        if hints.all.is_empty() && hints.shown.is_empty() {
            continue;
        }
        let wanted = Wanted::of(&settings, is_held, s.code_font.style_of(tab.lines));
        changed |= choose(tab, wanted);
    }
    changed
}

fn choose(tab: &mut Tab, wanted: Wanted) -> bool {
    let hints = &mut tab.parts.code_view.hints;
    if hints.by.as_ref() == Some(&wanted) {
        return false;
    }
    let digit = rune::text::advance("0", wanted.style).max(1.);
    let small = small(wanted.style);
    let seen = hints
        .all
        .iter()
        .filter(|hint| wanted.has(hint, &tab.snapshot));
    let shown: Vec<Hint> = seen
        .map(|hint| {
            let width = rune::text::advance(&hint.label, small).ceil() + 2. * PAD;
            Hint {
                width,
                cells: ((width + 2. * APART) / digit).ceil() as usize,
                ..hint.clone()
            }
        })
        .collect();
    let is_another = hints.shown != shown;
    hints.shown = shown;
    hints.by = Some(wanted);
    let rooms = hints.rooms();
    tab.parts.code_view.folding.keep_rooms(rooms);
    folding::show_in_the_field(tab) | is_another
}

fn small(style: TextStyle) -> TextStyle {
    TextStyle::new(style.size * SHARE, 400.)
}

/// How much the hints at the end of a line take, which no letter makes room for.
pub(in crate::editor) fn after_the_end(tab: &Tab, end: usize, digit: f32) -> f32 {
    let shown = &tab.parts.code_view.hints.shown;
    let from = shown.partition_point(|hint| hint.offset < end);
    let there = shown[from..].iter().take_while(|hint| hint.offset == end);
    there.map(|hint| hint.cells as f32 * digit).sum()
}

/// Does a command of the hints; `false`: it is not one of them.
pub fn run(s: &mut State, command: &str, tx: &mut Tx) -> bool {
    match command {
        TOGGLE => {
            let link = s.editor.link.as_ref();
            let is_shown = link.is_some_and(|link| choice(&link.settings, HINTS) != NEVER);
            settings::set(s, HINTS, toggled(is_shown));
        }
        CONFIGURE => crate::settings_window::open_at(s, IN_THE_SETTINGS, tx),
        _ => return false,
    }
    true
}

fn toggled(is_shown: bool) -> Value {
    Value::Text(if is_shown { NEVER } else { ALWAYS }.to_owned())
}

/// The hints of the lines in sight: `left` is where the field of the text begins.
pub(in crate::editor) fn view(
    tab: &Tab,
    rows: &Rows,
    look: &Look,
    style: TextStyle,
    left: f32,
    height: f32,
) -> Vec<El> {
    let shown = &tab.parts.code_view.hints.shown;
    if shown.is_empty() || *tab.edit.text != *tab.snapshot {
        return Vec::new();
    }
    let line = style.line_px();
    let digit = rune::text::advance("0", style);
    let small = small(style);
    let in_sight = words::rows_in_sight(tab, rows, line, height);
    let (first, last) = (rows.line_at(in_sight.start).0, rows.line_at(in_sight.end).0);
    let from = shown.partition_point(|hint| hint.line < first);
    let there = shown[from..].iter().take_while(|hint| hint.line <= last);
    let folds = tab.parts.code_view.folding.folds();
    let id = tab.id;
    let mut hints = Vec::new();
    // How much of the room of a letter the hints before have.
    let mut taken = (usize::MAX, 0.);
    for hint in there.filter(|hint| !folds.hides(hint.offset)) {
        let (offset, kind) = (hint.offset, hint.kind);
        if taken.0 != offset {
            taken = (offset, 0.);
        }
        let room = hint.cells as f32 * digit;
        let of = rows.shown(hint.line);
        let (part, from_left) = tab.in_its_row(of, offset, style);
        let x = left + PAD_X + from_left + taken.1;
        let y = PAD_Y + (rows.of(of) + part) as f32 * line;
        let key = match taken.1 > 0. {
            true => format!("{}-{}", hint_key(offset), hints.len()),
            false => hint_key(offset),
        };
        taken.1 += room;
        hints.push(
            row()
                .key(key)
                .pin(Some(x + (room - hint.width) / 2.), Some(y + 1.), None, None)
                .w(hint.width)
                .h(line - 2.)
                .center()
                .radius(4.)
                .fill(look.text().alpha(GROUND))
                .role("button")
                .label(hint.label.clone())
                .preserve_focus_on_press(true)
                .on_press(move |s: &mut State, _: &mut Tx| press(&mut s.editor, id, offset, kind))
                .on_secondary_press(move |s: &mut State, at: PointerPress, _: &mut Tx| {
                    enter_tab(&mut s.editor, id);
                    open_menu(s, offset, kind, at);
                })
                .child(
                    text(hint.label.clone())
                        .font(small)
                        .color(look.muted())
                        .nowrap(),
                ),
        );
    }
    hints
}

/// A hint was pressed: the caret goes to the letter it stands before; with Cmd on a type, to the declaration of the type.
fn press(editor: &mut Editor, id: u64, offset: usize, kind: InlayHintKind) {
    enter_tab(editor, id);
    take_focus(editor);
    if editor.dirty {
        follow_the_front(editor);
    }
    let is_a_jump = editor.language.link.is_held() && kind == InlayHintKind::Type;
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    let mut shown = tab.parts.code_view.hints.shown.iter();
    if !shown.any(|hint| hint.offset == offset) {
        return;
    }
    tab.select(offset, offset);
    editor.touched();
    follow_the_front(editor);
    if is_a_jump {
        tools::go_to(editor, Target::TypeDefinition);
    }
}

/// The right button over a hint of the text in front.
fn open_menu(s: &mut State, offset: usize, kind: InlayHintKind, at: PointerPress) {
    let (Some(tab), Some(link)) = (s.editor.front(), s.editor.link.as_ref()) else {
        return;
    };
    let mut lines = Vec::new();
    let called = is_a_parameter(kind)
        .then(|| called(&tab.snapshot, offset))
        .flatten();
    if let Some(called) = called {
        let name = last_of(&called);
        lines.push(Line::Item(Item {
            title: t!("editor.code_view.hints.not_for", name = name).into_owned(),
            is_checked: false,
            act: Act::Set(EXCEPT, settings::with(&link.settings, EXCEPT, name)),
        }));
        lines.push(Line::Separator);
    }
    let is_shown = choice(&link.settings, HINTS) != NEVER;
    lines.push(menu::switch(
        s,
        t!("editor.code_view.hints.parameters").into_owned(),
        PARAMETERS,
    ));
    lines.push(menu::switch(
        s,
        t!("editor.code_view.hints.every_parameter").into_owned(),
        EVERY_PARAMETER,
    ));
    lines.push(menu::switch(
        s,
        t!("editor.code_view.hints.types").into_owned(),
        TYPES,
    ));
    lines.push(menu::switch(
        s,
        t!("editor.code_view.hints.values").into_owned(),
        VALUES,
    ));
    lines.push(Line::Item(Item {
        title: t!("editor.code_view.commands.toggle_inlay_hints").into_owned(),
        is_checked: is_shown,
        act: Act::Set(HINTS, toggled(is_shown)),
    }));
    lines.push(Line::Separator);
    lines.push(menu::command(
        t!("editor.code_view.commands.configure_inlay_hints").into_owned(),
        CONFIGURE,
    ));
    s.editor.parts.code_view.menu = Some(Menu::new(Place::At(at.x, at.y), lines));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hint(offset: usize, line: usize, kind: InlayHintKind) -> Hint {
        Hint {
            offset,
            line,
            kind,
            label: "n:".into(),
            width: 10.,
            cells: 2,
        }
    }

    /// N30, NV-32: the function an argument is given to, whatever stands between the two.
    #[test]
    fn n30_nv32_the_function_of_an_argument() {
        let of = |content: &str| called(content, content.find('|').unwrap());
        for (content, name) in [
            ("send(|1)", Some("send")),
            ("send(a, 'b)', [1, 2], f(3), |1)", Some("send")),
            ("console.log(|1)", Some("console.log")),
            ("new Shop<Map<string, number>>(|1)", Some("Shop")),
            ("items[0]?.push (|1)", Some("push")),
            ("send(\"it\\\"s (\", |1)", Some("send")),
            ("send([|1])", None),
            ("send({ a: |1 })", None),
            ("(|1)", None),
            ("|1", None),
        ] {
            assert_eq!(of(content).as_deref(), name, "{content}");
        }
        assert_eq!(last_of("console.log"), "log");
        assert_eq!(last_of("send"), "send");
    }

    /// N30: the positions of an answer count UTF-16 units; what is on no line of the text is left out, and a long type is cut.
    #[test]
    fn n30_the_hints_are_at_their_bytes() {
        let content = "// é\nconst 漢 = f(1);\nlast";
        let of = |line, character, label: &str| InlayHint {
            position: Position::new(line, character),
            label: label.into(),
            kind: InlayHintKind::Type,
            padding_left: false,
            padding_right: false,
        };
        let long = "x".repeat(LONGEST + 1);
        let hints = vec![
            of(9, 0, "none"),
            of(2, 4, &long),
            of(1, 7, ":  A\n | B"),
            of(1, 12, " "),
        ];
        let start = content.find("const").unwrap();
        let found = placed(content, (start, 1), hints);
        let found: Vec<_> = found
            .iter()
            .map(|hint| (hint.offset, hint.line, hint.label.as_str()))
            .collect();
        let cut = format!("{}…", "x".repeat(LONGEST));
        let after = content.find(" = f").unwrap();
        assert_eq!(
            found,
            [(after, 1, ": A | B"), (content.len(), 2, cut.as_str())]
        );
    }

    /// N30: the hints go with the text; what is typed at one is the argument, or the name, that it is of.
    #[test]
    fn n30_the_hints_go_with_an_edit() {
        use InlayHintKind::{Parameter, ParameterOfExpression, Type};
        let edited = |replaced, inserted, lines| {
            let mut hints = vec![hint(10, 1, Parameter), hint(20, 2, Type)];
            let change = Change {
                replaced,
                inserted,
                lines,
            };
            move_hints(&mut hints, &change);
            let places = hints.iter().map(|hint| (hint.offset, hint.line));
            places.collect::<Vec<_>>()
        };
        assert_eq!(edited(0..0, 3, 1), [(13, 2), (23, 3)]);
        assert_eq!(edited(10..10, 1, 0), [(10, 1), (21, 2)], "the argument");
        assert_eq!(edited(20..20, 1, 0), [(10, 1), (21, 2)], "the name");
        assert_eq!(edited(8..10, 0, 0), [(8, 1), (18, 2)], "before it");
        assert_eq!(edited(10..11, 0, 0), [(19, 2)], "its letter");
        let mut hints = vec![hint(10, 1, ParameterOfExpression)];
        let typed = Change {
            replaced: 10..10,
            inserted: 1,
            lines: 0,
        };
        move_hints(&mut hints, &typed);
        assert_eq!(hints[0].offset, 10, "the same for every argument");
    }

    /// N30: two hints before one letter have one room.
    #[test]
    fn n30_the_rooms_of_the_hints() {
        use InlayHintKind::{Parameter, Type};
        let hints = Hints {
            shown: vec![hint(10, 1, Type), hint(10, 1, Parameter), hint(20, 2, Type)],
            ..Hints::default()
        };
        assert_eq!(hints.rooms(), [(10, 4), (20, 2)]);
        assert_eq!(hints.lines(), [1, 2]);
    }
}

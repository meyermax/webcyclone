//! The card where a person tries a regular expression (LG-089): the expression, a sample, what of the sample it finds, and the
//! parts of the expression in words. The part that is chosen in the list is marked in the expression. What the person
//! changes here goes into the code by a button, or with ⌘⏎.

use std::ops::Range;

use rune::{
    Color, El, Key, KeyEvent, PointerPress, ScrollSpec, TextEdit, TextHighlight, TextStyle,
    Transition, Tx, TxHandler, col, row, text, text_input,
};
use rust_i18n::t;
use webcyclone_core::api::themes::ColorRole;
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE};

use super::{
    Colored, Here,
    explain::{self, Line},
    flaw_in,
    read::{self, Flags, Literal, Pattern, Wrong},
    run::{self, Answer, MOST, Match},
};
use crate::{
    bell::{Inbox, answer_of},
    color_schemes, dialog,
    editor::{self, Editor, code, completion},
    scroll_bars,
    surface::{self, ROW_RADIUS},
    window::State,
};

/// The keys of the card, for the tests and the scenarios.
pub const CARD: &str = "regexp-card";
const LAYER: &str = "regexp-layer";
pub const EXPRESSION: &str = "regexp-expression";
pub const SAMPLE: &str = "regexp-sample";
pub const ANSWER: &str = "regexp-answer";
pub const GROUPS: &str = "regexp-groups";
pub const PARTS: &str = "regexp-parts";
pub const USE_IT: &str = "regexp-use";
pub const CLOSE: &str = "regexp-close";

pub fn part_key(at: usize) -> String {
    format!("regexp-part-{at}")
}

const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 420.);
const WIDTH: f32 = 640.;
/// The sample is three lines high; more scrolls.
const SAMPLE_HEIGHT: f32 = 72.;
/// So high are the lists at most.
const GROUPS_HEIGHT: f32 = 110.;
const PARTS_HEIGHT: f32 = 230.;
const LINE: f32 = 22.;
/// How far a part stands behind the one it is in.
const STEP: f32 = 16.;
/// How much of the color of a warning is under what was found.
const FOUND: f32 = 0.35;

/// What was read of the expression in the field.
#[derive(Default)]
struct Seen {
    lines: Vec<Line>,
    names: Vec<Option<String>>,
    /// What is wrong with it.
    wrong: Option<String>,
    /// Where the pattern starts in the field.
    start: usize,
}

pub struct Card {
    /// The tab with the expression, and the version of its text.
    tab: u64,
    version: u32,
    /// The expression as the code has it.
    here: Here,
    pub expression: TextEdit,
    pub sample: TextEdit,
    seen: Seen,
    /// The part that is marked.
    chosen: Option<usize>,
    /// The expression and the sample the answer is about.
    asked: (String, String),
    pub answer: Option<Answer>,
    asking: Option<Inbox<Answer>>,
    explains: bool,
}

/// Opens the card over the text in front: at the sample, or at the parts of the expression.
pub fn open(s: &mut State, here: Here, explains: bool) {
    let editor = &mut s.editor;
    let mut sample = TextEdit::new(editor.parts.regexp.sample.clone());
    sample.set_selection(0, sample.text.len());
    sample.set_return_inserts_newline(true);
    sample.focused = !explains;
    let Some(tab) = editor.front_mut() else {
        return;
    };
    tab.edit.focused = false;
    let card = Card {
        tab: tab.id,
        version: tab.version,
        expression: TextEdit::new(here.literal.clone()),
        here,
        sample,
        seen: Seen::default(),
        chosen: explains.then_some(0),
        asked: Default::default(),
        answer: None,
        asking: None,
        explains,
    };
    editor.parts.regexp.card = Some(card);
    refresh(s);
}

/// Closes the card; the focus goes back to the text.
pub fn close(editor: &mut Editor) {
    let part = &mut editor.parts.regexp;
    if let Some(card) = part.card.take() {
        part.sample = card.sample.text.as_str().to_owned();
        editor::take_focus(editor);
    }
}

/// The literal in the field, whole and right.
fn pattern_of(text: &str) -> Result<(Pattern, Range<usize>), String> {
    let literal = Literal::at(text, 0).filter(|literal| literal.flags.end == text.len());
    let Some(literal) = literal else {
        return Err(t!("editor.regexp.answers.no_literal").into_owned());
    };
    let Some(flags) = Flags::read(&text[literal.flags.clone()]) else {
        return Err(explain::words_of(Wrong::Flags));
    };
    match read::read(&text[literal.pattern.clone()], flags).pattern {
        Ok(pattern) => Ok((pattern, literal.pattern)),
        Err(flaw) => Err(explain::words_of(flaw.wrong)),
    }
}

/// The expression or the sample is another one: it is read here, and tried on a task of the project.
fn refresh(s: &mut State) {
    let Some(card) = &mut s.editor.parts.regexp.card else {
        return;
    };
    let now = (
        card.expression.text.as_str().to_owned(),
        card.sample.text.as_str().to_owned(),
    );
    if card.asked == now {
        return;
    }
    let is_another_one = card.asked.0 != now.0;
    card.answer = None;
    card.asking = None;
    let read = pattern_of(&now.0);
    let sample = now.1.clone();
    card.asked = now;
    match read {
        Ok((pattern, place)) => {
            if is_another_one {
                card.seen = Seen {
                    lines: explain::explain(&pattern),
                    names: pattern.groups.clone(),
                    wrong: None,
                    start: place.start,
                };
            }
            card.seen.wrong = None;
            if let Some(project) = s.project.as_ref().filter(|_| !sample.is_empty()) {
                let tried = async move { run::run(&pattern, &sample) };
                card.asking = Some(answer_of(project, &s.bell, tried));
            }
        }
        Err(wrong) => {
            card.seen = Seen {
                wrong: Some(wrong),
                ..Seen::default()
            };
        }
    }
    let count = card.seen.lines.len();
    card.chosen = card.chosen.filter(|chosen| *chosen < count);
}

/// Takes what the check said. Whether it said something.
pub(super) fn poll(editor: &mut Editor) -> bool {
    let Some(card) = &mut editor.parts.regexp.card else {
        return false;
    };
    let answer = card.asking.as_ref().and_then(|inbox| inbox.drain().pop());
    let came = answer.is_some();
    if came {
        card.asking = None;
        card.answer = answer;
    }
    came
}

impl Card {
    /// Whether the expression of the card may take the place of the one in the code.
    fn may_be_used(&self) -> bool {
        self.here.place.is_some()
            && self.seen.wrong.is_none()
            && self.expression.text.as_str() != self.here.literal
    }
}

/// Puts the expression of the card into the code and closes the card.
fn use_it(s: &mut State) {
    let editor = &mut s.editor;
    let Some(card) = &editor.parts.regexp.card else {
        return;
    };
    let is_the_same = |tab: &editor::Tab| tab.version == card.version;
    let fits = card.may_be_used() && editor.tab(card.tab).is_some_and(is_the_same);
    let (tab, place) = (card.tab, card.here.place.clone());
    let literal = card.expression.text.as_str().to_owned();
    if let Some(place) = place.filter(|_| fits) {
        close(editor);
        completion::put(
            editor,
            tab,
            place,
            &completion::Put::Text(literal),
            Vec::new(),
        );
    }
}

fn choose(card: &mut Card, by: isize, tx: &mut Tx) {
    let count = card.seen.lines.len() as isize;
    if count > 0 {
        let from = card.chosen.map_or(-by.signum(), |chosen| chosen as isize);
        let next = (from + by).rem_euclid(count) as usize;
        card.chosen = Some(next);
        tx.scroll_into_view(part_key(next));
    }
}

/// A key in the card, before its fields take it.
fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx, is_in_the_list: bool) -> bool {
    let mods = event.mods;
    let plain = !(mods.cmd || mods.ctrl || mods.alt || mods.shift);
    let Some(card) = &mut s.editor.parts.regexp.card else {
        return false;
    };
    match event.key {
        Key::Escape if plain => close(&mut s.editor),
        Key::Enter if (mods.cmd || mods.ctrl) && !mods.alt && !mods.shift => use_it(s),
        Key::Down if plain && is_in_the_list => choose(card, 1, tx),
        Key::Up if plain && is_in_the_list => choose(card, -1, tx),
        _ => return false,
    }
    true
}

/// What the check says, and whether it is good news.
fn said(card: &Card) -> (String, Option<bool>) {
    if let Some(wrong) = &card.seen.wrong {
        return (wrong.clone(), Some(false));
    }
    let sample = card.sample.text.as_str();
    if sample.is_empty() {
        return (t!("editor.regexp.answers.waits").into_owned(), None);
    }
    let Some(answer) = &card.answer else {
        return (t!("editor.regexp.answers.trying").into_owned(), None);
    };
    if answer.is_endless {
        return (
            t!("editor.regexp.answers.endless").into_owned(),
            Some(false),
        );
    }
    match &answer.matches[..] {
        [] => (
            t!("editor.regexp.answers.nothing").into_owned(),
            Some(false),
        ),
        [only] if only.whole() == (0..sample.len()) => {
            (t!("editor.regexp.answers.whole").into_owned(), Some(true))
        }
        all => {
            let words = match all.len() >= MOST {
                true => t!("editor.regexp.answers.many", count = all.len()),
                false => t!("editor.regexp.answers.found", count = all.len()),
            };
            (words.into_owned(), Some(true))
        }
    }
}

/// The card over the window, when it is open.
pub fn view(s: &State) -> Option<El> {
    let card = s.editor.parts.regexp.card.as_ref()?;
    let look = &s.look;
    let title = t!("editor.regexp.title").into_owned();
    let (words, is_good) = said(card);
    let color = match is_good {
        Some(true) => look.color(ColorRole::Success),
        Some(false) => look.color(ColorRole::Error),
        None => look.muted(),
    };
    let answer = text(words)
        .key(ANSWER)
        .role("status")
        .wrap()
        .font(TEXT)
        .color(color);
    let close_it = |s: &mut State, _tx: &mut Tx| close(&mut s.editor);
    let cross = surface::cross(
        &dialog::cross_key(CARD),
        t!("dialog.close").into_owned(),
        look,
        TxHandler::new(close_it),
    );
    let mut buttons = row().justify_end().gap(8.).child(dialog::button(
        look,
        CLOSE,
        t!("editor.regexp.close").into_owned(),
        false,
        close_it,
    ));
    if card.may_be_used() {
        let words = t!("editor.regexp.use_it").into_owned();
        buttons = buttons.child(dialog::button(look, USE_IT, words, true, |s, _| use_it(s)));
    }
    let whole = surface::springs_in(
        surface::card(look.editor_card(), look),
        Transition::scale(0.94),
    )
    .key(CARD)
    .role("dialog")
    .label(title.clone())
    .w(WIDTH)
    .padding(16.)
    .gap(10.)
    .modal_tx(true, close_it)
    .child(
        text(title)
            .role("heading")
            .font(TextStyle::new(16., 600.))
            .color(look.text()),
    )
    .child(named(
        t!("editor.regexp.expression").into_owned(),
        expression(s, card, look),
        look,
    ))
    .child(named(
        t!("editor.regexp.sample").into_owned(),
        sample(s, card, look),
        look,
    ))
    .child(answer)
    .children(groups(s, card, look))
    .children(parts(s, card, look))
    .child(buttons)
    .child(cross);
    Some(surface::over(LAYER, look, whole))
}

/// A field with its name over it.
fn named(name: String, field: El, look: &Look) -> El {
    let name = text(name).font(TEXT).color(look.muted()).a11y_hidden();
    col().gap(4.).child(name).child(field)
}

/// A mark in the text of a field.
fn mark(range: Range<usize>, ground: Color) -> TextHighlight {
    TextHighlight::new(range, ground).pad(0.).vpad(0.)
}

/// The expression with the colors of its parts, and the chosen one marked.
fn expression(s: &State, card: &Card, look: &Look) -> El {
    let on_code = color_schemes::on_code(look);
    let written = card.expression.text.as_str();
    let theme = code::syntax_theme(&on_code, "typescript");
    let mut marks = Vec::new();
    let line = card.chosen.and_then(|chosen| card.seen.lines.get(chosen));
    if let Some(line) = line.filter(|line| !line.range.is_empty()) {
        let from = card.seen.start;
        let range = from + line.range.start..from + line.range.end;
        marks.push(mark(range, look.color(ColorRole::Selection)));
    }
    if let Some(colored) = Colored::at(written, 0) {
        colored.pieces(&colored.range, |range, kind| {
            marks.push(mark(range, Color::TRANSPARENT).color(theme.color(kind)));
        });
    }
    if let Some((_, flaw)) = flaw_in(written, 0) {
        let ground = look.color(ColorRole::Error).alpha(FOUND);
        marks.push(mark(flaw.range, ground));
    }
    let input = text_input(&card.expression, s.code_font.style())
        .key(EXPRESSION)
        .label(t!("editor.regexp.expression").into_owned())
        .single_line()
        .grow(1.)
        .caret_color(look.color(ColorRole::Caret))
        .color(look.text())
        .text_highlights(marks)
        .on_edit_opt(|s: &mut State| {
            let card = s.editor.parts.regexp.card.as_mut();
            card.map(|card| &mut card.expression)
        })
        .on_input_change(|s: &mut State, _tx: &mut Tx| refresh(s))
        .on_input_key(|s: &mut State, event: &KeyEvent, tx: &mut Tx| key(s, event, tx, false));
    surface::field_box(card.seen.wrong.is_some(), look)
        .w_full()
        .child(input)
}

/// The sample with what was found in it.
fn sample(s: &State, card: &Card, look: &Look) -> El {
    let ground = look.color(ColorRole::Warning).alpha(FOUND);
    let answer = card.answer.iter().flat_map(|answer| &answer.matches);
    let found = answer.map(Match::whole).filter(|range| !range.is_empty());
    let marks: Vec<_> = found.map(|range| mark(range, ground)).collect();
    let input = text_input(&card.sample, s.code_font.style())
        .key(SAMPLE)
        .label(t!("editor.regexp.sample").into_owned())
        .placeholder(
            t!("editor.regexp.sample_placeholder").into_owned(),
            look.muted(),
        )
        .return_inserts_newline(true)
        .w_full()
        .min_h(SAMPLE_HEIGHT - 2.)
        .px(10.)
        .py(6.)
        .caret_color(look.color(ColorRole::Caret))
        .color(look.text())
        .text_highlights(marks)
        .on_edit_opt(|s: &mut State| {
            let card = s.editor.parts.regexp.card.as_mut();
            card.map(|card| &mut card.sample)
        })
        .on_input_change(|s: &mut State, _tx: &mut Tx| refresh(s))
        .on_input_key(|s: &mut State, event: &KeyEvent, tx: &mut Tx| key(s, event, tx, false));
    let input = match card.explains {
        true => input,
        false => input.autofocus(),
    };
    let place = col()
        .key("regexp-sample-place")
        .w_full()
        .h(SAMPLE_HEIGHT)
        .radius(surface::CONTROL_RADIUS)
        .clip_rounded(surface::CONTROL_RADIUS)
        .fill(look.field())
        .border(1., look.field_border())
        .focus_within_ring(2., 0., look.color(ColorRole::FocusBorder).alpha(0.5))
        .scroll(ScrollSpec::default())
        .child(input);
    scroll_bars::down(place, look)
}

/// The groups of the first match.
fn groups(s: &State, card: &Card, look: &Look) -> Option<El> {
    let first = card.answer.as_ref()?.matches.first()?;
    // Without groups the marks in the sample say it all.
    if first.0.len() < 2 {
        return None;
    }
    let sample = card.sample.text.as_str();
    let rows = first.0.iter().enumerate().skip(1).map(|(number, range)| {
        let name = card.seen.names.get(number - 1).and_then(Option::as_deref);
        let name = explain::group_of(number, name);
        let (words, color) = match range {
            Some(range) => (
                sample.get(range.clone()).unwrap_or_default().to_owned(),
                look.text(),
            ),
            None => (t!("editor.regexp.no_part").into_owned(), look.muted()),
        };
        row()
            .role("listitem")
            .label(format!("{name}: {words}"))
            .h(LINE)
            .gap(12.)
            .center_y()
            .child(text(name).font(TEXT).color(look.muted()).nowrap())
            .child(
                text(words)
                    .font(s.code_font.style())
                    .color(color)
                    .truncate()
                    .shrink(),
            )
    });
    let list = col()
        .key(GROUPS)
        .role("list")
        .label(t!("editor.regexp.groups").into_owned())
        .w_full()
        .max_h(GROUPS_HEIGHT)
        .scroll(ScrollSpec::default())
        .children(rows.collect::<Vec<_>>());
    Some(scroll_bars::down(list, look))
}

/// The parts of the expression in words, each one under the one it is in.
fn parts(s: &State, card: &Card, look: &Look) -> Option<El> {
    if card.seen.lines.is_empty() {
        return None;
    }
    let title = t!("editor.regexp.parts").into_owned();
    let written = card.expression.text.as_str();
    let pattern = written.get(card.seen.start..).unwrap_or_default();
    let mut list = col()
        .key(PARTS)
        .role("listbox")
        .label(title.clone())
        .w_full()
        .max_h(PARTS_HEIGHT)
        .focusable(true)
        .no_focus_ring()
        .on_key(|s: &mut State, event: &KeyEvent, tx: &mut Tx| key(s, event, tx, true))
        .scroll(ScrollSpec::default());
    if card.explains {
        list = list.autofocus();
    }
    for (at, line) in card.seen.lines.iter().enumerate() {
        let is_on = card.chosen == Some(at);
        let source = pattern.get(line.range.clone()).unwrap_or_default();
        list = list.child(
            row()
                .key(part_key(at))
                .role("option")
                .label(format!("{source}: {}", line.words))
                .says_selected(is_on)
                .h(LINE)
                .pl(8. + STEP * line.depth as f32)
                .pr(8.)
                .gap(12.)
                .center_y()
                .radius(ROW_RADIUS)
                .fill(surface::row_ground(is_on, look))
                .on_pointer_move(move |s: &mut State, _: PointerPress| {
                    if let Some(card) = &mut s.editor.parts.regexp.card {
                        card.chosen = Some(at);
                    }
                })
                .child(
                    text(source.to_owned())
                        .font(s.code_font.style())
                        .color(look.text())
                        .max_w(260.)
                        .truncate(),
                )
                .child(
                    text(line.words.clone())
                        .font(TEXT)
                        .color(look.muted())
                        .truncate()
                        .shrink(),
                ),
        );
    }
    let name = text(title).font(TEXT).color(look.muted()).a11y_hidden();
    let list = scroll_bars::down(list, look);
    Some(col().gap(4.).child(name).child(list))
}

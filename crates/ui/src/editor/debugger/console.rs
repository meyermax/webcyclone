//! The console of the debugger in the window Debug (R21, RN-50, docs/decisions/0203): what the debugged programs write with
//! `console.…`, with levels, groups and styles, and under it the field whose code the program runs, standing or not. An
//! object opens in its row.

use std::{
    borrow::Cow,
    collections::{BTreeSet, HashMap, VecDeque},
    rc::Rc,
    sync::Arc,
};

use rune::{Color, Cursor, El, GrowthSpec, ScrollSpec, Span, Tx, TxHandler, col, el, row, text};
use rust_i18n::t;
use webcyclone_core::{
    api::{
        diagnostics::Severity,
        icons::{ActionIcon, Icon},
        themes::ColorRole,
        tool_windows::TreeNode,
    },
    debugger::{
        Said, Session, Stop, ThreadKey, Why,
        console::{self, Level, Message, Piece, Style, What},
        inspect::Manner,
        values::Remote,
    },
};
use webcyclone_view_api::Look;

use super::{
    expression::without_types,
    named,
    opened::{self, Opened, TEXT},
    plugin::WINDOW,
    variables::{self, At, Looking},
};
use crate::{
    editor::{
        find::view::picture_button,
        history::{self, places::Place as Spotted},
    },
    icons, scroll_bars,
    window::State,
};

/// So many messages are kept; then the oldest ones go, many at once.
const KEPT: usize = 5_000;
const GO: usize = 500;
/// So much of a text is shown.
const LONGEST: usize = 20_000;
const ROW: f32 = 22.;
const INDENT: f32 = 16.;
const SIGN: f32 = 18.;

/// The list, and the button that clears it.
pub const LIST: &str = "debugger-console";
pub const CLEAR: &str = "debugger-console-clear";

pub fn line_key(id: u64) -> String {
    format!("debugger-console-{id}")
}

/// The console of a window.
#[derive(Default)]
pub struct Console {
    lines: VecDeque<Line>,
    last: u64,
    /// The groups that are open in each thread now.
    groups: HashMap<Of, Vec<u64>>,
    /// The groups whose messages are not shown.
    closed: BTreeSet<u64>,
    /// Where the runs write, for as long as somebody may.
    heard: HashMap<u64, async_channel::Receiver<Said>>,
    /// How the objects of each thread are read.
    looking: HashMap<Of, Looking>,
    /// The console is in the place of the variables.
    pub is_shown: bool,
    answers: Answers,
}

/// A thread of a run.
type Of = (u64, ThreadKey);

/// The way of the answers from the threads of the core.
struct Answers(
    async_channel::Sender<Answer>,
    async_channel::Receiver<Answer>,
);

impl Default for Answers {
    fn default() -> Self {
        let (sender, answers) = async_channel::unbounded();
        Self(sender, answers)
    }
}

enum Answer {
    /// What the code of the person gave.
    Value(Of, Result<Remote, String>),
    /// What is in a value of a line.
    Parts(u64, String, Vec<TreeNode>),
}

#[derive(Debug)]
struct Line {
    id: u64,
    of: Of,
    /// The groups it is in, the outermost first.
    groups: Vec<u64>,
    what: Is,
    bits: Vec<Bit>,
    place: Option<Spotted>,
    /// It came so many times in a row.
    times: u32,
}

/// What a line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Is {
    Said(Level),
    Group,
    /// The code of the person, and what it gave.
    Code,
    Value,
}

#[derive(Debug)]
enum Bit {
    Text(String, Style),
    Value(Box<Opened>),
}

impl Line {
    /// The whole text, for a reader of the screen and to find the same line again.
    fn words(&self) -> String {
        let bits = self.bits.iter().map(|bit| match bit {
            Bit::Text(words, _) => words.clone(),
            Bit::Value(value) => opened::words_of(&value.root),
        });
        bits.collect()
    }

    fn is_plain(&self) -> bool {
        self.bits.iter().all(|bit| matches!(bit, Bit::Text(..)))
    }
}

impl Console {
    fn add(&mut self, of: Of, what: Is, pieces: Vec<Piece>, place: Option<Spotted>) -> u64 {
        self.last += 1;
        let id = self.last;
        let bits = pieces.into_iter().enumerate();
        let bits = bits.map(|(at, piece)| match piece {
            Piece::Text(words, style) => {
                let end = words.floor_char_boundary(LONGEST);
                Bit::Text(words[..end].to_owned(), style)
            }
            Piece::Value(value) if value.has_more() => {
                let node = format!("c{id}-{at}");
                let looking = self.looking.entry(of.clone()).or_default();
                Bit::Value(Box::new(Opened::new(looking.hold(&node, *value), false)))
            }
            Piece::Value(value) => Bit::Text(variables::shown(&value), Style::default()),
        });
        let line = Line {
            id,
            bits: bits.collect(),
            groups: self.groups.get(&of).cloned().unwrap_or_default(),
            of,
            what,
            place,
            times: 1,
        };
        let same = self.lines.back_mut().filter(|last| {
            matches!(line.what, Is::Said(_))
                && last.is_plain()
                && line.is_plain()
                && (&last.of, &last.groups, last.what) == (&line.of, &line.groups, line.what)
                && last.place == line.place
                && last.words() == line.words()
        });
        if let Some(last) = same {
            last.times += 1;
            return last.id;
        }
        self.lines.push_back(line);
        if self.lines.len() > KEPT {
            for line in self.lines.drain(..GO) {
                forget(&mut self.looking, &line);
            }
        }
        id
    }

    fn hear(&mut self, of: Of, Message { what, .. }: Message, place: Option<Spotted>) {
        match what {
            What::Says(level, pieces) => {
                self.add(of, Is::Said(level), pieces, place);
            }
            What::Opens(pieces, is_closed) => {
                let id = self.add(of.clone(), Is::Group, pieces, place);
                self.groups.entry(of).or_default().push(id);
                if is_closed {
                    self.closed.insert(id);
                }
            }
            What::Closes => {
                self.groups.entry(of).or_default().pop();
            }
            What::Clears => self.clear(),
        }
    }

    /// The objects of a thread are read from its program, which may stand or not.
    fn reads(&mut self, session: &Session, of: &Of) {
        if self.looking.contains_key(of) {
            return;
        }
        let nowhere = Stop {
            number: 0,
            why: Why::Asked,
            frames: Vec::new(),
        };
        let looking = Looking::default();
        looking.look(Some(At {
            session: session.clone(),
            thread: of.1.clone(),
            stop: Arc::new(nowhere),
            frame: 0,
        }));
        self.looking.insert(of.clone(), looking);
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.closed.clear();
        self.groups.clear();
        self.looking.clear();
    }

    /// The lines that no closed group has.
    fn seen(&self) -> Vec<u64> {
        let lines = self.lines.iter();
        let lines = lines.filter(|line| line.groups.iter().all(|id| !self.closed.contains(id)));
        lines.map(|line| line.id).collect()
    }

    fn line(&self, id: u64) -> Option<&Line> {
        let at = self.lines.binary_search_by_key(&id, |line| line.id).ok()?;
        self.lines.get(at)
    }

    fn line_mut(&mut self, id: u64) -> Option<&mut Line> {
        let at = self.lines.binary_search_by_key(&id, |line| line.id).ok()?;
        self.lines.get_mut(at)
    }

    /// The text of every line, for the tests.
    pub fn words(&self) -> Vec<String> {
        self.lines.iter().map(Line::words).collect()
    }
}

/// The objects of a line are not looked at any more.
fn forget(looking: &mut HashMap<Of, Looking>, line: &Line) {
    let Some(looking) = looking.get(&line.of) else {
        return;
    };
    for bit in &line.bits {
        if let Bit::Value(value) = bit {
            looking.let_go(&value.root.id);
        }
    }
}

/// What the programs have written since. Whether the window has to be built again.
pub(super) fn poll(s: &mut State) -> bool {
    let Some(project) = s.project.clone() else {
        return false;
    };
    let runs = project.debugger.runs.all();
    let console = &mut s.editor.parts.debugger.console;
    if console.heard.is_empty() && !runs.is_empty() {
        // The first program after the others were over: what they wrote is of the past.
        console.clear();
    }
    for run in &runs {
        let there = console.heard.entry(run.id);
        there.or_insert_with(|| run.said.clone());
    }
    let mut news: Vec<(u64, Said)> = Vec::new();
    console.heard.retain(|run, heard| {
        while let Ok(said) = heard.try_recv() {
            news.push((*run, said));
        }
        // The last words of a program come after its end.
        runs.iter().any(|it| it.id == *run) || !heard.is_closed()
    });
    let mut changed = !news.is_empty();
    for (run, Said { thread, message }) in news {
        let place = message.place.as_ref();
        let place = place.and_then(|place| named(&project, place));
        let of = (run, thread);
        if let Some(run) = runs.iter().find(|it| it.id == run) {
            console.reads(&run.session, &of);
        }
        console.hear(of, message, place);
    }
    while let Ok(answer) = console.answers.1.try_recv() {
        changed = true;
        match answer {
            Answer::Value(of, value) => {
                let (what, piece) = match value {
                    Ok(value) => (Is::Value, Piece::Value(Box::new(value))),
                    Err(error) => (Is::Said(Level::Error), Piece::Text(error, Style::default())),
                };
                console.add(of, what, vec![piece], None);
            }
            Answer::Parts(line, node, parts) => {
                if let Some(value) = value_mut(console, line, &node) {
                    value.put(node, parts);
                }
            }
        }
    }
    changed && console.is_shown
}

/// The value of a line that has a node.
fn value_mut<'a>(console: &'a mut Console, line: u64, node: &str) -> Option<&'a mut Opened> {
    let root = node.split(['/', '#']).next().unwrap_or_default();
    let bits = console.line_mut(line)?.bits.iter_mut();
    let mut values = bits.filter_map(|bit| match bit {
        Bit::Value(value) => Some(&mut **value),
        Bit::Text(..) => None,
    });
    values.find(|value| value.root.id == root)
}

/// The program runs the code of the field: in the call that the person looks at while it stands, else as its own console
/// does.
pub(super) fn run_the_code(s: &mut State, code: &str) {
    let Some(project) = s.project.clone() else {
        return;
    };
    let own = &mut s.editor.parts.debugger;
    let looks = own.standing.as_ref();
    let looks = looks.map(|standing| (standing.run, standing.thread.clone()));
    let of = looks.or_else(|| {
        let first = own.threads.first();
        first.map(|(run, thread)| (*run, thread.key.clone()))
    });
    let Some(of) = of else {
        return;
    };
    let Some(run) = project.debugger.runs.get(of.0) else {
        return;
    };
    let words = Piece::Text(code.to_owned(), Style::default());
    own.console.reads(&run.session, &of);
    own.console.add(of.clone(), Is::Code, vec![words], None);
    let at = own
        .stands()
        .then(|| project.debugger.looking.at())
        .flatten();
    let (sender, bell) = (own.console.answers.0.clone(), s.bell.clone());
    let (parts, code) = (project.debugger.clone(), without_types(code));
    project.runtime.spawn(Box::pin(async move {
        let (session, thread) = (&run.session, &of.1);
        let value = match &at {
            Some(at) => {
                let frame = at.stop.frames.get(at.frame);
                let value = session
                    .evaluate(thread, frame, &code, Manner::default())
                    .await;
                // It may have changed anything.
                parts.looking.forget();
                let _ = parts.host.tool_windows.refresh(WINDOW.into(), None);
                value
            }
            None => session.run_code(thread, &code).await,
        };
        let _ = sender.try_send(Answer::Value(of, value));
        bell.ring();
    }));
}

/// Opens a value of a line, or closes it.
fn toggle(s: &mut State, line: u64, node: &str) {
    let Some(project) = s.project.clone() else {
        return;
    };
    let console = &mut s.editor.parts.debugger.console;
    let Some(value) = value_mut(console, line, node) else {
        return;
    };
    if !value.toggle(node) {
        return;
    }
    let of = console.line(line).map(|line| line.of.clone());
    let Some(looking) = of.and_then(|of| console.looking.get(&of)).cloned() else {
        return;
    };
    let (sender, bell, node) = (console.answers.0.clone(), s.bell.clone(), node.to_owned());
    project.runtime.spawn(Box::pin(async move {
        let parts = variables::nodes(&looking, Some(&node)).await;
        let parts = parts.unwrap_or_default();
        let _ = sender.try_send(Answer::Parts(line, node, parts));
        bell.ring();
    }));
}

fn toggle_the_group(s: &mut State, id: u64) {
    let closed = &mut s.editor.parts.debugger.console.closed;
    if !closed.remove(&id) {
        closed.insert(id);
    }
}

/// The lines, over the field.
pub(super) fn view(s: &State) -> El {
    let look = &s.look;
    let console = &s.editor.parts.debugger.console;
    if console.lines.is_empty() {
        let words = text(t!("editor.debugger.console_is_empty").into_owned())
            .font(TEXT)
            .color(look.muted())
            .wrap();
        let place = col().key(LIST).role("log").w_full().grow(1.).min_h(0.);
        return place.padding(10.).child(words);
    }
    let seen = Rc::new(console.seen());
    let (keys, rows, count) = (seen.clone(), seen.clone(), seen.len());
    let lines = col()
        .key("debugger-console-lines")
        .role("log")
        .label(t!("editor.debugger.console").into_owned())
        .w_full()
        .selection_group(true)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            ROW,
            move |_: &State, at| Cow::Owned(line_key(keys.get(at).copied().unwrap_or_default())),
            move |s: &State, at| {
                let console = &s.editor.parts.debugger.console;
                let line = rows.get(at).and_then(|id| console.line(*id));
                line.map_or_else(el, |line| draw(line, console, &s.look))
            },
        );
    let list = col()
        .key(LIST)
        .w_full()
        .h_full()
        .min_h(0.)
        .py(2.)
        .scroll(ScrollSpec::stick_bottom())
        .child(lines);
    scroll_bars::down(list, look).grow(1.).min_h(0.)
}

/// The button that clears the console, for the bar over it.
pub(super) fn clear_button(look: &Look) -> El {
    let pressed = TxHandler::new(|s: &mut State, _: &mut Tx| {
        s.editor.parts.debugger.console.clear();
    });
    let title = t!("editor.debugger.clear_console").into_owned();
    let picture = icons::picture(&Icon::Action(ActionIcon::Close));
    picture_button(CLEAR, title, None, picture, look, pressed)
}

fn color_of(color: console::Color) -> Color {
    Color::srgb_u8(color.0, color.1, color.2)
}

fn draw(line: &Line, console: &Console, look: &Look) -> El {
    let id = line.id;
    let color = match line.what {
        Is::Said(Level::Error) => look.color(ColorRole::Error),
        Is::Said(Level::Debug) | Is::Code => look.muted(),
        _ => look.text(),
    };
    let severity = |severity| icons::element(&Icon::Severity(severity), look.dark, 14.);
    let sign = match line.what {
        Is::Said(Level::Error) => Some(severity(Severity::Error)),
        Is::Said(Level::Warning) => Some(severity(Severity::Warning)),
        Is::Group => {
            let is_open = !console.closed.contains(&id);
            Some(icons::chevron(is_open).element(look.dark, 14., None))
        }
        Is::Code => Some(text("›").font(TEXT).color(look.muted())),
        Is::Value => Some(text("‹").font(TEXT).color(look.muted())),
        Is::Said(_) => None,
    };
    let sign = row()
        .w(SIGN)
        .h(ROW)
        .shrink_by(0.)
        .center_y()
        .children(sign.map(|sign| sign.a11y_hidden()));
    // A message of texts only is one text, so it is selected and copied as one.
    let mut content: Vec<El> = Vec::new();
    let mut words = String::new();
    let mut spans: Vec<Span> = Vec::new();
    let flush = |words: &mut String, spans: &mut Vec<Span>, content: &mut Vec<El>| {
        if !words.is_empty() {
            let words = text(std::mem::take(words))
                .font(TEXT)
                .color(color)
                .spans(std::mem::take(spans))
                .wrap()
                .selectable(true);
            content.push(col().py(2.).min_w(0.).child(words));
        }
    };
    for bit in &line.bits {
        match bit {
            Bit::Text(part, style) => {
                let start = words.len();
                words.push_str(part);
                spans.extend(span(start, words.len(), *style));
            }
            Bit::Value(value) => {
                flush(&mut words, &mut spans, &mut content);
                let rows = value.rows().into_iter().map(|(depth, node)| {
                    let is_open = value.is_open(&node.id);
                    let press = move |s: &mut State, node: &str| toggle(s, id, node);
                    opened::line(node, depth, is_open, false, look, press)
                });
                content.push(col().min_w(0.).children(rows.collect::<Vec<_>>()));
            }
        }
    }
    flush(&mut words, &mut spans, &mut content);
    let times = (line.times > 1).then(|| {
        let words = text(line.times.to_string()).font(TEXT).color(look.muted());
        let badge = row().h(16.).px(6.).center().radius(8.).fill(look.hover());
        row()
            .h(ROW)
            .shrink_by(0.)
            .center_y()
            .child(badge.child(words))
    });
    let place = line.place.clone().map(|place| {
        let file = place.path.rsplit('/').next().unwrap_or_default();
        let words = format!("{file}:{}", place.position.line + 1);
        row()
            .key(format!("{}-place", line_key(id)))
            .role("button")
            .label(words.clone())
            .h(ROW)
            .shrink_by(0.)
            .center_y()
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut State, _: &mut Tx| {
                if let Err(error) = history::go_to(&mut s.editor, &place) {
                    crate::shell::said(s, error);
                }
            })
            .child(text(words).font(TEXT).color(look.muted()).nowrap())
    });
    let ground = match line.what {
        Is::Said(Level::Error) => Some(look.color(ColorRole::Error).alpha(0.08)),
        Is::Said(Level::Warning) => Some(look.color(ColorRole::Warning).alpha(0.08)),
        _ => None,
    };
    let content = row()
        .grow(1.)
        .min_w(0.)
        .flex_wrap()
        .items_start()
        .children(content);
    let drawn = row()
        .key(line_key(id))
        .role("listitem")
        .label(line.words())
        .w_full()
        .min_h(ROW)
        .pl(8. + INDENT * line.groups.len() as f32)
        .pr(12.)
        .gap(6.)
        .items_start()
        .child(sign)
        .child(content)
        .children(times)
        .children(place);
    let drawn = match ground {
        Some(ground) => drawn.fill(ground),
        None => drawn,
    };
    match line.what {
        Is::Group => drawn
            .cursor(Cursor::Pointer)
            .hover(look.hover())
            .on_press(move |s: &mut State, _: &mut Tx| toggle_the_group(s, id)),
        _ => drawn,
    }
}

/// How `%c` wants a part of a text.
fn span(start: usize, end: usize, style: Style) -> Option<Span> {
    if style == Style::default() || start == end {
        return None;
    }
    let mut span = Span::new(start, end);
    if let Some(color) = style.color {
        span = span.color(color_of(color));
    }
    if let Some(ground) = style.ground {
        span = span.bg(color_of(ground), 0.);
    }
    if style.is_bold {
        span = span.bold();
    }
    if style.is_italic {
        span = span.italic();
    }
    if style.is_underlined {
        let color = style.color.map(color_of);
        span = span.underline(color.unwrap_or(Color::srgb(0x80_80_80)));
    }
    Some(span)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of() -> Of {
        let thread = ThreadKey {
            process: 1,
            thread: String::new(),
        };
        (1, thread)
    }

    fn says(console: &mut Console, words: &str) {
        let pieces = vec![Piece::Text(words.into(), Style::default())];
        console.hear(of(), message(What::Says(Level::Log, pieces)), None);
    }

    fn message(what: What) -> Message {
        Message { what, place: None }
    }

    fn seen(console: &Console) -> Vec<String> {
        let seen = console.seen().into_iter();
        let lines = seen.filter_map(|id| console.line(id));
        lines
            .map(|line| {
                format!(
                    "{}{} x{}",
                    "  ".repeat(line.groups.len()),
                    line.words(),
                    line.times
                )
            })
            .collect()
    }

    /// RN-50: the messages of a group are in it and go with it; the same message again is a number at the first one.
    #[test]
    fn r21_rn50_the_groups_and_the_same_message() {
        let mut console = Console::default();
        says(&mut console, "a");
        says(&mut console, "a");
        let group = |words: &str, is_closed: bool| {
            let pieces = vec![Piece::Text(words.into(), Style::default())];
            message(What::Opens(pieces, is_closed))
        };
        console.hear(of(), group("one", false), None);
        says(&mut console, "a");
        console.hear(of(), group("two", true), None);
        says(&mut console, "hidden");
        console.hear(of(), message(What::Closes), None);
        console.hear(of(), message(What::Closes), None);
        says(&mut console, "end");
        let shown = ["a x2", "one x1", "  a x1", "  two x1", "end x1"];
        assert_eq!(seen(&console), shown);
        let two = console.lines.iter().find(|line| line.words() == "two");
        let two = two.unwrap().id;
        console.closed.remove(&two);
        assert_eq!(seen(&console)[4], "    hidden x1");
        console.hear(of(), message(What::Clears), None);
        assert_eq!(seen(&console), [""; 0]);
    }

    /// An endless program does not fill the memory: the oldest messages go.
    #[test]
    fn r21_the_oldest_messages_go() {
        let mut console = Console::default();
        for number in 0..=KEPT {
            says(&mut console, &number.to_string());
        }
        assert_eq!(console.lines.len(), KEPT + 1 - GO);
        assert_eq!(console.words()[0], GO.to_string());
        let last = console.lines.back().unwrap().id;
        assert_eq!(console.line(last).unwrap().words(), KEPT.to_string());
    }
}

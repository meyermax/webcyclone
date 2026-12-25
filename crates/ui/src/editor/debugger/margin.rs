//! The breakpoints before the text (R8, RN-37, RN-38, RN-39, docs/decisions/0203): one stands in the place of the number of
//! its line. A press on the number of a line sets a breakpoint and takes it away, with Option it turns the breakpoint off
//! and on, with Shift it sets one that only writes. The right button has the rest, for the breakpoint of the line.

use std::{collections::BTreeMap, rc::Rc};

use rune::{Cursor, DragPayload, El, Mods, PointerEvent, PointerPress, TextStyle, Tx, el, text};
use rust_i18n::t;
use webcyclone_core::{
    api::{text::Position, themes::ColorRole},
    debugger::Set,
};
use webcyclone_view_api::Look;

use super::{
    Button,
    model::{Breakpoint, Turned},
    plugin, smart,
};
use crate::{
    editor::{
        Editor, Tab,
        bookmarks::margin::ByLine,
        code_view::{
            margin::open_menu,
            menu::{Act, Item, Line, Menu, Place},
            rows::Rows,
            settings::is_on,
        },
        refactor::intentions::list::{Refactoring, Row},
        splits::view::enter_tab,
        text::offset_near,
        view::{PAD_X, PAD_Y},
        words,
    },
    window::State,
};

/// The size of a mark and of the circle in it.
pub const SIZE: f32 = 16.;
const CIRCLE: f32 = 12.;
/// The mark of a breakpoint inside of a line.
const DOT: f32 = 6.;
const SIGN: TextStyle = TextStyle::new(9., 700.);

/// The breakpoints of a tab by their lines, and whether all of them are off for now.
#[derive(Clone, Default)]
pub struct Shown {
    pub by_line: Rc<BTreeMap<usize, Breakpoint>>,
    /// The ones inside of the lines, which stand in the text too.
    inside: Rc<Vec<Breakpoint>>,
    is_muted: bool,
    /// Where the running programs have them.
    set: Rc<BTreeMap<u64, Set>>,
    is_debugged: bool,
    /// A click takes a breakpoint away.
    click_removes: bool,
    /// The window: the ones of the program share a drag, and the numbers of the breakpoints are of a project.
    window: String,
}

/// A breakpoint that is dragged to the number of another line (RN-37).
struct Dragged {
    window: String,
    id: u64,
}

/// The breakpoint that is dragged, when it is one of the file.
fn dragged(s: &State, payload: &DragPayload, path: &str) -> Option<u64> {
    let dragged = payload.downcast_ref::<Dragged>()?;
    let breakpoints = s.project.as_ref()?.debugger.breakpoints.lock();
    let breakpoint = breakpoints.get(dragged.id)?;
    (dragged.window == s.projects.key && breakpoint.path == path).then_some(dragged.id)
}

pub fn mark_key(line: usize) -> String {
    format!("breakpoint-{}", line + 1)
}

pub(crate) fn of(s: &State, tab: &Tab) -> Shown {
    let Some(project) = &s.project else {
        return Shown::default();
    };
    let own = &s.editor.parts.debugger;
    let breakpoints = project.debugger.breakpoints.lock();
    let there = breakpoints.in_file(&tab.name);
    // The file may have become shorter while nobody looked.
    let there = there.filter(|breakpoint| (breakpoint.line as usize) < tab.lines);
    let mut there: Vec<Breakpoint> = there.cloned().collect();
    // The number of a line has its own one, which comes after the ones inside of it.
    there.sort_by_key(|breakpoint| std::cmp::Reverse(breakpoint.column));
    let by_line = there.iter();
    let by_line = by_line.map(|breakpoint| (breakpoint.line as usize, breakpoint.clone()));
    Shown {
        by_line: Rc::new(by_line.collect()),
        inside: Rc::new(there.into_iter().filter(|it| it.column.is_some()).collect()),
        is_muted: breakpoints.is_muted(),
        set: own.set.clone(),
        is_debugged: own.is_debugged,
        click_removes: is_on(&project.settings, plugin::CLICK_REMOVES),
        window: s.projects.key.clone(),
    }
}

/// How a breakpoint looks and what it says to a pointer over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    On,
    Off,
    /// The program has it.
    There,
    /// The program has the file, but no place for it.
    Nowhere,
}

impl Shown {
    fn kind_of(&self, breakpoint: &Breakpoint) -> Kind {
        if !breakpoint.is_on || self.is_muted {
            return Kind::Off;
        }
        match self.set.get(&breakpoint.id) {
            Some(Set::At(_)) => Kind::There,
            Some(Set::Nowhere) => Kind::Nowhere,
            None => Kind::On,
        }
    }

    /// What a pointer over the mark says.
    fn tooltip_of(&self, breakpoint: &Breakpoint) -> String {
        let mut lines = vec![match breakpoint.suspends {
            true => t!("editor.debugger.breakpoint").into_owned(),
            false => t!("editor.debugger.logging_breakpoint").into_owned(),
        }];
        if !breakpoint.condition.is_empty() {
            let condition = &breakpoint.condition;
            lines.push(t!("editor.debugger.with_condition", condition = condition).into_owned());
        }
        if !breakpoint.expression.is_empty() {
            let expression = &breakpoint.expression;
            lines.push(t!("editor.debugger.writes", expression = expression).into_owned());
        }
        match self.kind_of(breakpoint) {
            Kind::Off => lines.push(t!("editor.debugger.is_off").into_owned()),
            Kind::Nowhere => lines.push(t!("editor.debugger.nowhere").into_owned()),
            Kind::On if self.is_debugged => {
                lines.push(t!("editor.debugger.not_loaded").into_owned());
            }
            Kind::On | Kind::There => {}
        }
        lines.join("\n")
    }

    fn color_of(&self, breakpoint: &Breakpoint, look: &Look) -> rune::Color {
        match breakpoint.suspends {
            true => look.color(ColorRole::Error),
            false => look.color(ColorRole::Warning),
        }
    }

    fn mark(&self, breakpoint: &Breakpoint, look: &Look) -> El {
        let color = self.color_of(breakpoint, look);
        let circle = el().size(CIRCLE, CIRCLE).radius(CIRCLE / 2.).center();
        let kind = self.kind_of(breakpoint);
        let (circle, on_it) = match kind {
            Kind::Off | Kind::Nowhere => (circle.border(1.5, color), color),
            Kind::On | Kind::There => (circle.fill(color), look.editor_card()),
        };
        let sign = match kind {
            Kind::Nowhere => "×",
            _ if !breakpoint.condition.is_empty() => "?",
            Kind::There => "✓",
            _ => return circle,
        };
        circle.child(text(sign).font(SIGN).color(on_it))
    }
}

/// Where the marks go: the right edge of the numbers, the height of a line and of the viewport.
pub(crate) struct Numbers {
    pub right: f32,
    pub line: f32,
    pub height: f32,
}

/// The number of a line takes presses: a breakpoint comes or goes (RN-37), with Shift one that writes (RN-39).
pub(crate) fn pressed(number: El, tab: u64, path: &str, line: usize) -> El {
    let press = |button: fn(String, u32) -> Button| {
        let path = path.to_owned();
        move |s: &mut State, _: &mut Tx| {
            enter_tab(&mut s.editor, tab);
            super::press(s, button(path.clone(), line as u32));
        }
    };
    let (takes, drops) = (path.to_owned(), path.to_owned());
    number
        .accepts_payload(move |s: &State, payload| dragged(s, payload, &takes).is_some())
        .on_payload_drop(
            move |s: &mut State, payload: &DragPayload, _: PointerEvent, tx: &mut Tx| {
                let id = dragged(s, payload, &drops);
                if let (Some(id), Some(project)) = (id, &s.project) {
                    // With Cmd it is a copy, as everywhere files and texts are dragged.
                    let mut breakpoints = project.debugger.breakpoints.lock();
                    breakpoints.put_at(id, line as u32, tx.mods().cmd);
                }
            },
        )
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .on_press(press(Button::Toggle))
        .on_press_with(Mods::SHIFT, press(Button::AddLogging))
        .on_secondary_press(move |s: &mut State, at: PointerPress, _: &mut Tx| {
            enter_tab(&mut s.editor, tab);
            open_menu(s, at, Some(line));
        })
}

/// The bookmarks whose lines have no breakpoint: it has the place of the number.
pub(crate) fn without_breakpoints(bookmarks: &ByLine, shown: &Shown) -> ByLine {
    if shown.by_line.is_empty() || bookmarks.is_empty() {
        return bookmarks.clone();
    }
    let left = bookmarks.iter();
    let left = left.filter(|(line, _)| !shown.by_line.contains_key(line));
    Rc::new(left.map(|(line, it)| (*line, it.clone())).collect())
}

/// The marks of the lines in sight.
pub(crate) fn view(
    shown: &Shown,
    tab: &Tab,
    rows: &Rows,
    look: &Look,
    numbers: &Numbers,
) -> Vec<El> {
    if shown.by_line.is_empty() {
        return Vec::new();
    }
    let line = numbers.line;
    let in_sight = words::rows_in_sight(tab, rows, line, numbers.height);
    let (first, last) = (rows.line_at(in_sight.start).0, rows.line_at(in_sight.end).0);
    let there = shown.by_line.range(first..=last);
    let there = there.filter(|(line, _)| !rows.is_hidden(**line));
    let marks = there.map(|(at, breakpoint)| {
        let top = PAD_Y + rows.of(*at) as f32 * line + (line - SIZE) / 2.;
        let name = shown.tooltip_of(breakpoint);
        let id = breakpoint.id;
        let (tab, at) = (tab.id, *at);
        let press =
            move |button: Button| move |s: &mut State, _: &mut Tx| super::press(s, button.clone());
        el().key(mark_key(at))
            .pin(Some((numbers.right - SIZE).max(0.)), Some(top), None, None)
            .size(SIZE, SIZE)
            .center()
            .role("button")
            .label(name.clone())
            .help(name)
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .drag_payload(Dragged {
                window: shown.window.clone(),
                id,
            })
            .on_press(press(match shown.click_removes {
                true => Button::Remove(id),
                false => Button::Turn(id, Turned::On),
            }))
            .on_press_with(Mods::ALT, press(Button::Turn(id, Turned::On)))
            .on_secondary_press(move |s: &mut State, place: PointerPress, _: &mut Tx| {
                enter_tab(&mut s.editor, tab);
                open_menu(s, place, Some(at));
            })
            .child(shown.mark(breakpoint, look).a11y_hidden())
    });
    marks.collect()
}

pub fn inside_key(id: u64) -> String {
    format!("breakpoint-inside-{id}")
}

/// The marks of the breakpoints inside of the lines, at the first letter of their functions: `left` is where the field of
/// the text begins.
pub(crate) fn inside(
    shown: &Shown,
    tab: &Tab,
    rows: &Rows,
    look: &Look,
    style: TextStyle,
    left: f32,
) -> Vec<El> {
    let marks = shown.inside.iter().filter_map(|breakpoint| {
        let line = breakpoint.line as usize;
        if rows.is_hidden(line) {
            return None;
        }
        let at = Position::new(breakpoint.line, breakpoint.column?);
        let at = offset_near(&tab.snapshot, at, tab.anchor);
        let (part, from_left) = tab.in_its_row(line, at, style);
        let top = PAD_Y + (rows.of(line) + part) as f32 * style.line_px();
        let (id, name) = (breakpoint.id, shown.tooltip_of(breakpoint));
        let color = look.color(ColorRole::Error);
        let color = match shown.kind_of(breakpoint) {
            Kind::Off | Kind::Nowhere => color.alpha(0.4),
            _ => color,
        };
        let dot = el().size(DOT, DOT).radius(DOT / 2.).fill(color);
        Some(
            el().key(inside_key(id))
                .pin(Some(left + PAD_X + from_left - DOT), Some(top), None, None)
                .size(DOT + 4., DOT + 4.)
                .center()
                .role("button")
                .label(name.clone())
                .help(name)
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .on_press(move |s: &mut State, _: &mut Tx| super::press(s, Button::Remove(id)))
                .on_press_with(Mods::ALT, move |s: &mut State, _: &mut Tx| {
                    super::press(s, Button::Turn(id, Turned::On));
                })
                .on_secondary_press(move |s: &mut State, at: PointerPress, _: &mut Tx| {
                    let lines = s.project.as_ref().and_then(|project| {
                        let breakpoints = project.debugger.breakpoints.lock();
                        breakpoints.get(id).map(lines_of)
                    });
                    let menu = lines.map(|lines| Menu::new(Place::At(at.x, at.y), lines));
                    s.editor.parts.code_view.menu = menu;
                })
                .child(dot.a11y_hidden()),
        )
    });
    marks.collect()
}

/// What Alt+Enter offers on the line of a breakpoint (RN-45).
pub(in crate::editor) fn rows(editor: &Editor) -> Vec<Row> {
    let Some(tab) = editor.front() else {
        return Vec::new();
    };
    let history = editor.history.borrow();
    let breakpoints = history.breakpoints().lock();
    let Some(breakpoint) = breakpoints.at(&tab.name, tab.caret_line as u32) else {
        return Vec::new();
    };
    let turn = match breakpoint.is_on {
        true => t!("editor.debugger.menu.disable"),
        false => t!("editor.debugger.menu.enable"),
    };
    let rows = [
        (t!("editor.debugger.menu.remove"), plugin::TOGGLE),
        (turn, plugin::TURN),
        (t!("editor.debugger.menu.edit"), plugin::CONDITIONAL),
    ];
    let rows = rows.map(|(title, command)| {
        Row::Command(Refactoring::new(title.into_owned(), command, Vec::new()))
    });
    rows.into()
}

fn item(title: std::borrow::Cow<'_, str>, is_checked: bool, button: Button) -> Line {
    Line::Item(Item {
        title: title.into_owned(),
        is_checked,
        act: Act::Debugger(button),
    })
}

/// The first lines of the menu of the right button on the number of a line: a new breakpoint, or what the one of the line
/// does.
pub(crate) fn lines(s: &State, line: usize) -> Vec<Line> {
    let Some((project, tab)) = s.project.as_ref().zip(s.editor.front()) else {
        return Vec::new();
    };
    let breakpoints = project.debugger.breakpoints.lock();
    let place = (tab.name.clone(), line as u32);
    let mut lines = Vec::new();
    if s.editor.parts.debugger.stands() {
        let to = Button::RunTo(place.0.clone(), place.1);
        lines.push(item(t!("editor.debugger.menu.run_to_line"), false, to));
        lines.push(Line::Separator);
    }
    // The functions inside of the line that have none yet.
    let functions = smart::functions(&tab.language, &tab.snapshot, place.1).into_iter();
    let functions = functions.filter(|function| {
        let column = Some(function.at.character);
        breakpoints.exactly(&place.0, place.1, column).is_none()
    });
    let functions = functions.map(|function| {
        let title = t!("editor.debugger.menu.add_inside", function = function.title);
        let add = Button::AddInside(place.0.clone(), place.1, function.at.character);
        item(title, false, add)
    });
    let functions: Vec<Line> = functions.collect();
    let Some(breakpoint) = breakpoints.at(&place.0, place.1) else {
        let add = |title, button: fn(String, u32) -> Button| {
            item(title, false, button(place.0.clone(), place.1))
        };
        lines.extend([
            add(t!("editor.debugger.menu.add"), Button::Add),
            add(
                t!("editor.debugger.menu.add_conditional"),
                Button::AddConditional,
            ),
            add(t!("editor.debugger.menu.add_logging"), Button::AddLogging),
        ]);
        lines.extend(functions);
        lines.push(Line::Separator);
        return lines;
    };
    lines.extend(lines_of(breakpoint));
    if !functions.is_empty() {
        lines.extend(functions);
        lines.push(Line::Separator);
    }
    lines
}

/// What a breakpoint does, and what can be done with it.
fn lines_of(breakpoint: &Breakpoint) -> Vec<Line> {
    let id = breakpoint.id;
    let turn = |title, is_on: bool, what: Turned| item(title, is_on, Button::Turn(id, what));
    vec![
        turn(
            t!("editor.debugger.menu.enabled"),
            breakpoint.is_on,
            Turned::On,
        ),
        turn(
            t!("editor.debugger.menu.suspends"),
            breakpoint.suspends,
            Turned::Suspends,
        ),
        item(
            t!("editor.debugger.menu.condition"),
            !breakpoint.condition.is_empty(),
            Button::Condition(id),
        ),
        Line::Separator,
        turn(
            t!("editor.debugger.menu.says_hit"),
            breakpoint.says_hit,
            Turned::SaysHit,
        ),
        turn(
            t!("editor.debugger.menu.says_stack"),
            breakpoint.says_stack,
            Turned::SaysStack,
        ),
        item(
            t!("editor.debugger.menu.expression"),
            !breakpoint.expression.is_empty(),
            Button::Expression(id),
        ),
        Line::Separator,
        turn(
            t!("editor.debugger.menu.once"),
            breakpoint.is_once,
            Turned::Once,
        ),
        item(t!("editor.debugger.menu.remove"), false, Button::Remove(id)),
        Line::Separator,
    ]
}

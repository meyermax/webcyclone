//! How a menu with its submenus looks and what the pointer and the keys do in it. It is drawn by the window over
//! everything: no menu of the system, so that a test without a screen sees it and a reader of the screen reads a menu.

use rune::{
    Align, El, Key, KeyEvent, PointerButton, PointerEvent, PointerPress, ScrollSpec, Side,
    TextStyle, Tx, col, el, row, text,
};
use webcyclone_view_api::{Glyph, Look, Says as _};

use super::model::{self, Does, Item, Line, Place, Press, within};
use crate::{
    icons,
    look::{PLATE_RADIUS, ROW_HEIGHT},
    scroll_bars,
    theme::TEXT_SIZE,
    window::State,
};

/// The widest what is beside the title of an item is.
const DETAIL: f32 = 420.;
/// The place of the check mark before the titles.
const CHECK: f32 = 14.;
/// Around the lines, around the plate, and a line between two groups with the room over and under it.
const PADDING: f32 = 4.;
const BORDER: f32 = 1.;
const SEPARATOR: f32 = 1.;
const AROUND_A_SEPARATOR: f32 = 4.;
/// How far a menu stays from the edges of the window.
pub const MARGIN: f32 = 8.;

/// A menu while it is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    lines: Vec<Line>,
    place: Place,
    /// The press that goes down is in a submenu, which hears of it before the menu.
    is_in_a_submenu: bool,
    /// What a person typed to go to a line.
    typed: String,
}

impl Open {
    /// `None` without lines: such a menu does not open.
    pub fn new(lines: Vec<Line>, place: Place) -> Option<Self> {
        (!lines.is_empty()).then_some(Self {
            lines,
            place,
            is_in_a_submenu: false,
            typed: String::new(),
        })
    }

    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    pub fn place(&self) -> &Place {
        &self.place
    }
}

/// Where a menu is kept and what is done with it.
#[derive(Clone, Copy)]
pub struct Whose {
    pub open: fn(&mut State) -> Option<&mut Open>,
    /// An item was chosen: the menu closes and does what it says.
    pub choose: fn(&mut State, &str, &mut Tx),
    /// Nothing was chosen.
    pub close: fn(&mut State, &mut Tx),
    /// The keys of its elements.
    pub names: fn(&State) -> Names,
    /// The element of the menu is a modal one with the submenus inside it: it closes by itself on a press elsewhere.
    pub is_modal: bool,
}

/// The keys of the elements of a menu.
pub struct Names {
    pub menu: String,
    /// Of the submenu that is open; one in it has the number of its level after that.
    pub submenu: String,
    /// What is before the command of an item.
    pub item: String,
    /// What is before the name of a submenu in the key of its line.
    pub theme: String,
}

impl Names {
    fn submenu_at(&self, level: usize) -> String {
        match level {
            1 => self.submenu.clone(),
            level => format!("{}-{level}", self.submenu),
        }
    }
}

/// A key while the menu is open; `false`: the menu does not know it.
pub fn key(s: &mut State, event: &KeyEvent, whose: Whose, tx: &mut Tx) -> bool {
    let press = match event.key {
        Key::Up => Press::Up,
        Key::Down => Press::Down,
        Key::Left => Press::Left,
        Key::Right => Press::Right,
        Key::Enter => Press::Enter,
        Key::Escape => Press::Escape,
        Key::Text(ref text) if !event.mods.cmd && !event.mods.ctrl && !event.mods.alt => {
            return typed(s, text, whose, tx);
        }
        _ => return false,
    };
    self::press(s, press, whose, tx)
}

/// What is typed goes to the line that has it. When none has it together with what was typed before, a person began
/// anew.
fn typed(s: &mut State, text: &str, whose: Whose, tx: &mut Tx) -> bool {
    let Some(open) = (whose.open)(s) else {
        return false;
    };
    let whole = format!("{}{text}", open.typed);
    let found = [whole, text.to_owned()].into_iter().find_map(|typed| {
        let place = model::typed(&open.lines, &open.place, &typed)?;
        Some((place, typed))
    });
    if let Some((place, typed)) = found {
        open.place = place;
        open.typed = typed;
        reveal(s, whose, tx);
    }
    true
}

/// The same for a key that came another way; `false`: the menu is not open.
pub fn press(s: &mut State, press: Press, whose: Whose, tx: &mut Tx) -> bool {
    let Some(open) = (whose.open)(s) else {
        return false;
    };
    open.typed.clear();
    match model::press(&open.lines, &open.place, press) {
        Does::Goes(place) => {
            open.place = place;
            reveal(s, whose, tx);
        }
        Does::Chooses(command) => (whose.choose)(s, &command, tx),
        Does::Closes => (whose.close)(s, tx),
    }
    true
}

/// In a menu that is higher than the window the line that is chosen comes into sight.
fn reveal(s: &mut State, whose: Whose, tx: &mut Tx) {
    let names = (whose.names)(s);
    let Some(Open { lines, place, .. }) = (whose.open)(s) else {
        return;
    };
    let lines = within(lines, &place.open);
    match place.at.and_then(|at| lines.get(at)) {
        Some(Line::Item(item)) => tx.scroll_into_view(format!("{}{}", names.item, item.command)),
        Some(Line::Submenu { name, .. }) => {
            tx.scroll_into_view(format!("{}{name}", names.theme));
        }
        Some(Line::Separator) | None => {}
    }
}

/// How high a menu with these lines is when nothing of it is cut.
pub fn height_of(lines: &[Line]) -> f32 {
    let lines = lines.iter().map(|line| match line {
        Line::Separator => SEPARATOR + 2. * AROUND_A_SEPARATOR,
        Line::Item(_) | Line::Submenu { .. } => ROW_HEIGHT,
    });
    lines.sum::<f32>() + 2. * (PADDING + BORDER)
}

/// The menu under the pointer. When it does not fit there in a window `height` high, it goes up as far as it has to: the
/// menu of a commit is longer than the room under a tool window at the bottom (G8).
pub fn under_the_pointer(menu: El, open: &Open, (x, y): (f32, f32), height: f32) -> El {
    let lowest = height - MARGIN - height_of(&open.lines);
    let y = y.min(lowest).max(MARGIN);
    menu.anchored_rect([x, y, 0., 0.], Side::Bottom, Align::Start, 0.)
}

/// The menu and the submenus that are open, the menu first. `placed` puts the menu where it hangs; a submenu stands at
/// the right of its line. The lines that do not fit in a window `height` high scroll.
pub fn overlay(
    s: &State,
    open: &Open,
    whose: Whose,
    width: f32,
    height: f32,
    placed: impl FnOnce(El) -> El,
) -> Vec<El> {
    let look = &s.look;
    let names = &(whose.names)(s);
    let level = |level: usize, key: String| {
        let lines = within(&open.lines, &open.place.open[..level]);
        let rows = |place: El| rows(place, lines, level, open, names, whose, look);
        let room = height - 2. * MARGIN;
        if height_of(lines) <= room {
            return rows(plate(key, width, look));
        }
        let scrolled = col()
            .key(format!("{key}-lines"))
            .w_full()
            .max_h(room - 2. * (PADDING + BORDER))
            .scroll(ScrollSpec::default());
        plate(key, width, look).child(scroll_bars::down(rows(scrolled), look))
    };
    let menu = placed(level(0, names.menu.clone()));
    let menu = match whose.is_modal {
        true => menu,
        // The submenus stand after the menu, so they hear of a press before it.
        false => menu.on_any_press(
            move |s: &mut State, _: PointerButton, at: PointerEvent, tx: &mut Tx| {
                let was_in_a_submenu =
                    (whose.open)(s).is_some_and(|open| std::mem::take(&mut open.is_in_a_submenu));
                if !is_inside(&at) && !was_in_a_submenu {
                    (whose.close)(s, tx);
                }
            },
        ),
    };
    let mut menus = vec![menu];
    for (at, line) in open.place.open.iter().enumerate() {
        let lines = within(&open.lines, &open.place.open[..at]);
        let Some(Line::Submenu { name, .. }) = lines.get(*line) else {
            break;
        };
        let submenu = level(at + 1, names.submenu_at(at + 1))
            .anchored(
                format!("{}{name}", names.theme),
                Side::Right,
                Align::Start,
                4.,
            )
            .on_any_press(
                move |s: &mut State, _: PointerButton, at: PointerEvent, _: &mut Tx| {
                    if is_inside(&at)
                        && let Some(open) = (whose.open)(s)
                    {
                        open.is_in_a_submenu = true;
                    }
                },
            );
        menus.push(submenu);
    }
    menus
}

fn is_inside(at: &PointerEvent) -> bool {
    (0. ..=at.w).contains(&at.x) && (0. ..=at.h).contains(&at.y)
}

fn plate(key: String, width: f32, look: &Look) -> El {
    col()
        .key(key)
        .role("menu")
        .min_w(width)
        .padding(PADDING)
        .radius(8.)
        .fill(look.popup())
        .border(BORDER, look.line_on(look.popup()))
        .anchored_margin(MARGIN)
}

/// The lines of the menu, or of the submenu that is open at a level.
fn rows(
    mut plate: El,
    lines: &[Line],
    level: usize,
    open: &Open,
    names: &Names,
    whose: Whose,
    look: &Look,
) -> El {
    let has_marks = lines
        .iter()
        .any(|line| matches!(line, Line::Item(item) if item.is_checked.is_some()));
    for (at, line) in lines.iter().enumerate() {
        let is_here = open.place.is_at(level, at);
        let is_a_submenu = matches!(line, Line::Submenu { .. });
        let points = move |s: &mut State| {
            if let Some(open) = (whose.open)(s) {
                open.typed.clear();
                open.place = open.place.pointed(level, at, is_a_submenu);
            }
        };
        let row = match line {
            Line::Separator => {
                plate = plate.child(
                    el().role("separator")
                        .h(SEPARATOR)
                        .my(AROUND_A_SEPARATOR)
                        .mx(4.)
                        .fill(look.line_on(look.popup())),
                );
                continue;
            }
            Line::Item(item) => {
                let key = format!("{}{}", names.item, item.command);
                item_row(key, item, is_here, has_marks, whose, look)
            }
            Line::Submenu { name, title, .. } => {
                let key = format!("{}{name}", names.theme);
                let shown = text(title.clone()).color(look.text()).grow(1.).truncate();
                let row = self::line(key, title.clone(), is_here)
                    .expanded(open.place.open.get(level) == Some(&at))
                    .child(marked(shown, has_marks, false, look))
                    .child(text("›").color(look.muted()));
                let row = match is_here {
                    true => row.fill(look.selected_row()),
                    false => row,
                };
                row.on_press(move |s: &mut State, _: &mut Tx| points(s))
            }
        };
        // The pointer over a gray item closes the submenu of another line too. A menu that opens under a pointer that rests
        // keeps the line it opened with.
        plate = plate.child(row.on_pointer_move(move |s: &mut State, _: PointerPress| points(s)));
    }
    plate
}

fn line(key: String, title: String, is_here: bool) -> El {
    let row = row()
        .key(key)
        .role("menuitem")
        .label(title)
        // What has the focus keeps it: the keys come to the menu from there.
        .focusable(false)
        .w_full()
        .h(ROW_HEIGHT)
        .px(8.)
        .gap(24.)
        .center_y()
        .radius(PLATE_RADIUS);
    match is_here {
        true => row.says_selected(true),
        false => row,
    }
}

/// The title with the place of the check mark before it, in a menu that has marks.
fn marked(title: El, has_marks: bool, is_checked: bool, look: &Look) -> El {
    if !has_marks {
        return title;
    }
    let mark = match is_checked {
        true => icons::glyph(Glyph::Check).element(look.dark, CHECK, Some(look.text())),
        false => el().size(CHECK, CHECK),
    };
    row()
        .grow(1.)
        .min_w(0.)
        .gap(8.)
        .center_y()
        .children([mark, title])
}

fn item_row(
    key: String,
    item: &Item,
    is_here: bool,
    has_marks: bool,
    whose: Whose,
    look: &Look,
) -> El {
    let color = match item.is_available {
        true => look.text(),
        false => look.muted().alpha(0.6),
    };
    let mut line = line(key, item.title.clone(), is_here).disabled(!item.is_available);
    if let Some(is_checked) = item.is_checked {
        line = line.says_checked(is_checked);
    }
    let title = text(item.title.clone()).color(color).grow(1.).truncate();
    let is_checked = item.is_checked == Some(true);
    line = line.child(marked(title, has_marks, is_checked, look));
    if let Some(detail) = &item.detail {
        let detail = text(detail.clone()).color(look.muted());
        line = line.child(detail.max_w(DETAIL).truncate());
    }
    if let Some(keys) = &item.keys {
        line = line.description(keys.clone()).child(
            text(keys.clone())
                .font(TextStyle::new(TEXT_SIZE, 400.))
                .color(look.muted()),
        );
    }
    if is_here && item.is_available {
        line = line.fill(look.selected_row());
    }
    if !item.is_available {
        return line;
    }
    let command = item.command.clone();
    line.on_press(move |s: &mut State, tx: &mut Tx| (whose.choose)(s, &command, tx))
}

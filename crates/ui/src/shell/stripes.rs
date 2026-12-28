//! The buttons of the tool windows at the edges of the window (UI-2, UI-11, UI-19, docs/decisions/0138, 0142): on the
//! left the windows of the left side at the top and the ones of the left half of the bottom below them, on the right the
//! ones of the right side and of the right half of the bottom; without windows there is no column at the right. A line is
//! between the two halves of a side (U1, U2).
//!
//! In each half the windows of the built-in plugins come first, a thin line, then the windows of third-party plugins;
//! without third-party ones there is no line. The top group of the left column ends with "…", which runs
//! `ui.more-tool-windows`: the list of every tool window of the project (the palettes of R4). Buttons the column has no
//! height for are not drawn — the last ones of the bottom group first, then of the top group — and are reached from
//! that list, by their commands and their keys.
//!
//! A built-in plugin may say that one of its windows has no button for now (`webcyclone_view_api::WindowButtons`), such as
//! SonarQube before there is a server: the window is reached the same ways as one without the room.
//!
//! A button runs the command its window names (`tool-window.toggle-command`): the button, a shortcut and Find Action
//! do the same. Its tooltip has the title and the shortcut. It says how its window is: the one with the focus has the
//! accent of the theme, the one that is shown without the focus the color of a selected row, a hidden one none; a
//! reader of the screen hears "checked" for a shown window either way.

use rune::{
    Color, Cursor, Drag, El, Phase, PointerPress, TextStyle, Transition, Tx, col, el, row, text,
};
use rust_i18n::t;
use webcyclone_core::{
    Keys,
    api::tool_windows::{Dock, ToolWindow},
};

use webcyclone_view_api::{Measures, Says as _};

use super::{
    history, moving,
    places::{Half, Slot},
};
use crate::{
    icons, look, plugin::MORE_TOOL_WINDOWS, project::Project, surface::CONTROL_RADIUS, whose,
    window::State,
};

/// How the button of a tool window looks (UI-11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The window is hidden: its place is closed, or another window is in front of it. No background.
    Hidden,
    /// The window is in front of a shown place, and the focus is elsewhere. The color of a selected row.
    Shown,
    /// The window is shown and the focus is in it: the accent of the theme. One button at most.
    Focused,
}

impl Look {
    /// Of a window that is shown or not, with the focus in it or not.
    pub fn of(is_shown: bool, has_focus: bool) -> Self {
        match (is_shown, has_focus) {
            (false, _) => Self::Hidden,
            (true, false) => Self::Shown,
            (true, true) => Self::Focused,
        }
    }

    /// The background of the button and the color of its icon, in a look of the theme.
    pub fn colors(self, look: &crate::theme::Look) -> (Color, Option<Color>) {
        use webcyclone_core::api::themes::ColorRole;
        match self {
            Self::Hidden => (Color::TRANSPARENT, None),
            Self::Shown => (look.selected_row(), None),
            Self::Focused => (look.accent(), Some(look.color(ColorRole::AccentForeground))),
        }
    }
}

/// The key of the button of a tool window.
pub fn button_key(id: &str) -> String {
    format!("stripe-button-{id}")
}

/// The key of the line between the windows of the built-in plugins and of third-party ones of a group.
pub fn separator_key(group: &str) -> String {
    format!("{group}-separator")
}

/// The key of the line between the windows of the two halves of a side.
pub fn halves_key(group: &str) -> String {
    format!("{group}-halves")
}

/// The key of "…".
pub const MORE_KEY: &str = "more-tool-windows";

/// The key of its dots.
pub const MORE_DOTS_KEY: &str = "more-tool-windows-dots";

/// The keys of the columns.
pub const LEFT_KEY: &str = "stripe-left";
pub const RIGHT_KEY: &str = "stripe-right";

/// The key of the edge of a column that has the names, which is dragged.
pub fn edge_key(side: Dock) -> &'static str {
    match side {
        Dock::Left => "stripe-left-edge",
        _ => "stripe-right-edge",
    }
}

/// The key of the name under the icon of a button.
pub fn name_key(id: &str) -> String {
    format!("stripe-name-{id}")
}

/// The size of the names, and how much higher a button with one is.
const NAME_SIZE: f32 = 10.;
const NAME_HEIGHT: f32 = 13.;
/// How wide the edge of a column that is dragged is.
const EDGE: f32 = 4.;

/// Whether the columns are there: the person may hide them (UI-34), and some of the view modes do.
pub(super) fn are_there(s: &State) -> bool {
    s.shell.places.options.has_bars && !s.view_modes.is_quiet()
}

/// How much of the window the column at the left takes.
pub(super) fn width(s: &State) -> f32 {
    if are_there(s) { measures(s).stripe } else { 0. }
}

/// The measures of the columns: with the names of the windows under their icons (UI-33) a column is as wide as the person
/// made it, and a button is higher.
pub(super) fn measures(s: &State) -> Measures {
    let m = *s.look.measures();
    let places = &s.shell.places;
    match places.options.has_names {
        true => Measures {
            stripe: places.names_width(),
            stripe_button: m.stripe_button + NAME_HEIGHT,
            ..m
        },
        false => m,
    }
}

/// How wide a button is: as high as it is, or as the column lets it with a name.
pub(super) fn button_width(s: &State) -> f32 {
    let m = s.look.measures();
    let beside = m.stripe - m.stripe_button;
    measures(s).stripe - beside
}

/// The look of the button of a tool window now.
pub fn look_of(s: &State, id: &str) -> Look {
    let places = &s.shell.places;
    Look::of(places.is_shown(id), places.has_focus(id))
}

/// The keys as a person reads them on macOS: the modifiers as their marks in the order of the system, then the key;
/// the keystrokes of a chord apart.
pub fn keys_text(keys: &Keys) -> String {
    let strokes = keys.keystrokes().iter().map(|stroke| {
        let mut text = String::new();
        let modifiers = stroke.modifiers;
        for (on, mark) in [
            (modifiers.ctrl, "⌃"),
            (modifiers.alt, "⌥"),
            (modifiers.shift, "⇧"),
            (modifiers.cmd, "⌘"),
            (modifiers.function, "fn "),
        ] {
            if on {
                text.push_str(mark);
            }
        }
        let key = match stroke.key.as_str() {
            "escape" => "Esc".to_owned(),
            "enter" => "↩".to_owned(),
            "backspace" => "⌫".to_owned(),
            "delete" => "⌦".to_owned(),
            "left" => "←".to_owned(),
            "right" => "→".to_owned(),
            "up" => "↑".to_owned(),
            "down" => "↓".to_owned(),
            "space" => "Space".to_owned(),
            "tab" => "⇥".to_owned(),
            key if key.chars().count() == 1 => key.to_uppercase(),
            key => {
                let mut chars = key.chars();
                let first = chars.next().map(|c| c.to_uppercase().to_string());
                first.unwrap_or_default() + chars.as_str()
            }
        };
        text.push_str(&key);
        text
    });
    strokes.collect::<Vec<_>>().join(" ")
}

/// The text of the tooltip: the title, and the shortcut as the palette shows it, two spaces apart.
pub fn tooltip_text(title: &str, shortcut: Option<&Keys>) -> String {
    match shortcut {
        Some(keys) => format!("{title}  {}", keys_text(keys)),
        None => title.to_owned(),
    }
}

/// What a button shows and runs.
struct Button {
    id: String,
    title: String,
    /// The title, and of a third-party plugin its name.
    tooltip: String,
    icon: Option<icons::Shown>,
    command: String,
    shortcut: Option<Keys>,
    /// Between the buttons of two sections is a line: the half of the side, then whether its plugin is a third-party one.
    section: u8,
}

/// The buttons of a side: the ones of its first half, then the ones of the second.
fn buttons(s: &State, project: &Project, dock: Dock) -> Vec<Button> {
    let halves = [Slot::first(dock), Slot::second(dock)];
    let halves = halves.into_iter();
    halves
        .flat_map(|slot| buttons_of(s, project, slot))
        .collect()
}

fn buttons_of(s: &State, project: &Project, slot: Slot) -> Vec<Button> {
    let keymap = project.keymap.keymap();
    let windows = s.shell.places.windows(slot).iter();
    let windows = windows.filter(|window| s.tool_windows.has_button(&window.id));
    let windows = windows.filter_map(|window| {
        let entry = project.registry.find::<ToolWindow>(&window.id)?;
        let title = project
            .registry
            .text(entry.plugin.as_str(), &entry.value.title_key, "en");
        let command = entry.value.toggle_command.clone();
        let tooltip = whose::said_with(&project.registry, entry.plugin.as_str(), &title);
        let icon = entry.value.icon.as_ref();
        let icon =
            icon.map(|icon| icons::of_plugin(&project.registry, entry.plugin.as_str(), icon));
        Some(Button {
            id: window.id.clone(),
            tooltip,
            title,
            icon,
            shortcut: keymap.shortcuts(&command).first().cloned(),
            command,
            section: u8::from(slot.half == Half::Second) * 2 + u8::from(window.third_party),
        })
    });
    let mut buttons: Vec<Button> = windows.collect();
    buttons.sort_by_key(|button| button.section);
    buttons
}

/// The height of the first `buttons` of a group with the lines between its sections, and "…".
fn group_height(m: &Measures, sections: &[u8], buttons: usize, more: bool) -> f32 {
    let shown = &sections[..buttons];
    let lines = shown.windows(2).filter(|two| two[0] != two[1]).count();
    let squares = buttons + usize::from(more);
    if squares == 0 {
        return 0.;
    }
    m.stripe_button * squares as f32
        + look::STRIPE_SEPARATOR * lines as f32
        + m.stripe_gap * (squares + lines - 1) as f32
}

/// How many buttons of each group a column of `height` has room for, `top` and `bottom` as the sections of their
/// buttons, a line between two of them: the last ones of the bottom group go first, then the ones of the top group; "…"
/// stays. Without a height, all of them.
pub fn fitting(
    m: &Measures,
    height: Option<f32>,
    top: &[u8],
    bottom: &[u8],
    more: bool,
) -> (usize, usize) {
    let (mut shown_top, mut shown_bottom) = (top.len(), bottom.len());
    let Some(height) = height else {
        return (shown_top, shown_bottom);
    };
    let needed = |shown_top: usize, shown_bottom: usize| {
        // The ends of the column, and at least a gap between the groups.
        m.stripe_gap * 3.
            + group_height(m, top, shown_top, more)
            + group_height(m, bottom, shown_bottom, false)
    };
    while needed(shown_top, shown_bottom) > height {
        if shown_bottom > 0 {
            shown_bottom -= 1;
        } else if shown_top > 0 {
            shown_top -= 1;
        } else {
            break;
        }
    }
    (shown_top, shown_bottom)
}

/// The height of a column in a window of `size`: between the title bar and the status bar.
pub fn column_height(size: (f32, f32), m: &Measures) -> f32 {
    size.1 - look::TITLE_BAR_HEIGHT - m.status_bar
}

fn sections(buttons: &[Button]) -> Vec<u8> {
    buttons.iter().map(|button| button.section).collect()
}

/// The groups of a column: the one at its top, with both halves of the side, the one at its bottom, and whether "…" is
/// after the first.
fn groups(s: &State, project: &Project, side: Dock) -> (Vec<Button>, Vec<Button>, bool) {
    let is_left = side == Dock::Left;
    let bottom = match is_left {
        true => Slot::first(Dock::Bottom),
        false => Slot::second(Dock::Bottom),
    };
    let top = buttons(s, project, side);
    (top, buttons_of(s, project, bottom), is_left)
}

/// Whether the column at the right has a button.
pub(super) fn has_right(s: &State) -> bool {
    let slots = [
        Slot::first(Dock::Right),
        Slot::second(Dock::Right),
        Slot::second(Dock::Bottom),
    ];
    let windows = slots.iter().flat_map(|slot| s.shell.places.windows(*slot));
    let mut ids = windows.map(|window| &window.id);
    ids.any(|id| s.tool_windows.has_button(id))
}

/// The ids of the tool windows whose buttons a column of `height` has no room for (UI-19): they are reached from More
/// Tool Windows.
pub fn hidden(s: &State, height: f32) -> Vec<String> {
    let Some(project) = &s.project else {
        return Vec::new();
    };
    let m = &measures(s);
    let mut hidden = Vec::new();
    for side in [Dock::Left, Dock::Right] {
        let (top, bottom, more) = groups(s, project, side);
        let (shown_top, shown_bottom) =
            fitting(m, Some(height), &sections(&top), &sections(&bottom), more);
        hidden.extend(top.into_iter().skip(shown_top).map(|button| button.id));
        let rest = bottom.into_iter().skip(shown_bottom);
        hidden.extend(rest.map(|button| button.id));
    }
    hidden
}

/// The buttons of a column as they are drawn, for a window that is dragged over it.
#[derive(Clone, Debug)]
pub(super) struct Drawn {
    /// The ids and the sections.
    top: Vec<(String, u8)>,
    bottom: Vec<(String, u8)>,
    side: Dock,
    height: f32,
    m: Measures,
}

/// The place in a column a window that is dragged goes to.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Gap {
    pub slot: Slot,
    /// The window it goes before; `None`: after the last one.
    pub before: Option<String>,
    /// Where the mark of the gap is, from the top of the column.
    pub mark: f32,
}

impl Drawn {
    /// Where each button of a group begins.
    fn tops(&self, group: &[(String, u8)], start: f32) -> Vec<f32> {
        let m = &self.m;
        let mut at = start;
        let mut before = None;
        let tops = group.iter().map(|(_, section)| {
            if before.replace(*section).is_some_and(|it| it != *section) {
                at += look::STRIPE_SEPARATOR + m.stripe_gap;
            }
            let top = at;
            at += m.stripe_button + m.stripe_gap;
            top
        });
        tops.collect()
    }

    /// The gap at `y`: beside the nearer edge of a button. The lower part of the column is of the bottom side; what is
    /// under the buttons of the first half of the other side is of its second half.
    pub(super) fn gap_at(&self, y: f32) -> Gap {
        let m = &self.m;
        let tops = self.tops(&self.top, m.stripe_gap);
        let bottoms: Vec<u8> = self.bottom.iter().map(|(_, section)| *section).collect();
        let height = group_height(m, &bottoms, bottoms.len(), false);
        let bottom_starts = self.height - m.stripe_gap - height;
        let after = |top: f32| top + m.stripe_button + m.stripe_gap;
        let top_ends = tops.last().map_or(m.stripe_gap, |top| after(*top));
        let middle = (top_ends + bottom_starts) / 2.;
        if y >= middle {
            let half = match self.side {
                Dock::Left => Slot::first(Dock::Bottom),
                _ => Slot::second(Dock::Bottom),
            };
            let tops = self.tops(&self.bottom, bottom_starts);
            return gap_of(m, half, &self.bottom, &tops, bottom_starts, y);
        }
        let firsts = self.top.iter().filter(|(_, section)| *section < 2).count();
        let second_starts = match (firsts, tops.get(firsts)) {
            (0, None) => (m.stripe_gap + middle) / 2.,
            (0, Some(top)) => top + m.stripe_button / 2.,
            (_, Some(top)) => top - m.stripe_gap - look::STRIPE_SEPARATOR / 2.,
            (_, None) => top_ends - m.stripe_gap,
        };
        match y < second_starts {
            true => {
                let start = m.stripe_gap;
                let slot = Slot::first(self.side);
                gap_of(m, slot, &self.top[..firsts], &tops[..firsts], start, y)
            }
            false => {
                let slot = Slot::second(self.side);
                gap_of(m, slot, &self.top[firsts..], &tops[firsts..], top_ends, y)
            }
        }
    }
}

fn gap_of(
    m: &Measures,
    slot: Slot,
    group: &[(String, u8)],
    tops: &[f32],
    start: f32,
    y: f32,
) -> Gap {
    let is_after = |top: &f32| top + m.stripe_button / 2. > y;
    let at = tops.iter().position(is_after);
    let mark = match (at, tops.last()) {
        (Some(at), _) => tops[at] - m.stripe_gap / 2.,
        (None, Some(last)) => last + m.stripe_button + m.stripe_gap / 2.,
        (None, None) => start,
    };
    Gap {
        slot,
        before: at.map(|at| group[at].0.clone()),
        mark,
    }
}

/// The column at the left: the windows of the left side, "…", and the ones of the left half of the bottom at its bottom.
pub fn left(s: &State, project: &Project, height: f32) -> El {
    side(s, project, height, Dock::Left)
}

/// The column at the right: the windows of the right side, and the ones of the right half of the bottom.
pub fn right(s: &State, project: &Project, height: f32) -> El {
    side(s, project, height, Dock::Right)
}

fn side(s: &State, project: &Project, height: f32, side: Dock) -> El {
    let m = &measures(s);
    let (top, bottom, more) = groups(s, project, side);
    let (shown_top, shown_bottom) =
        fitting(m, Some(height), &sections(&top), &sections(&bottom), more);
    let drawn = |buttons: &[Button]| -> Vec<(String, u8)> {
        let buttons = buttons.iter();
        buttons.map(|it| (it.id.clone(), it.section)).collect()
    };
    let drawn = Drawn {
        top: drawn(&top[..shown_top]),
        bottom: drawn(&bottom[..shown_bottom]),
        side,
        height,
        m: *m,
    };
    let (key, top_key, bottom_key) = match side {
        Dock::Left => (LEFT_KEY, "stripe-top", "stripe-bottom"),
        _ => (RIGHT_KEY, "stripe-right-top", "stripe-right-bottom"),
    };
    let mut column = column(key, m).child(group(s, top_key, top, shown_top, more));
    if side == Dock::Left || !bottom.is_empty() {
        column = column.child(el().grow(1.).min_h(m.stripe_gap)).child(group(
            s,
            bottom_key,
            bottom,
            shown_bottom,
            false,
        ));
    }
    if s.shell.places.options.has_names {
        column = column.child(edge(side));
    }
    moving::over_a_stripe(s, side, drawn, column)
}

/// The edge of a column with names, toward the cards: dragged, it makes both columns wider or narrower.
fn edge(side: Dock) -> El {
    let edge = el()
        .key(edge_key(side))
        .role("separator")
        .label(t!("shell.resize").into_owned())
        .cursor(Cursor::ResizeColumn)
        .w(EDGE)
        .paint_order(1)
        .transition(Transition::none())
        .on_drag(move |s: &mut State, drag: &mut Drag, tx: &mut Tx| {
            let places = &mut s.shell.places;
            let travel = match side {
                Dock::Left => drag.dx,
                _ => -drag.dx,
            };
            match drag.phase {
                Phase::Down => drag.data = places.names_width(),
                Phase::Move => {
                    places.names_width_to(drag.data + travel);
                    tx.instant();
                }
                Phase::Up if drag.escaped => places.names_width_to(drag.data),
                Phase::Up => {}
            }
        });
    match side {
        Dock::Left => edge.pin(None, Some(0.), Some(0.), Some(0.)),
        _ => edge.pin(Some(0.), Some(0.), None, Some(0.)),
    }
}

fn column(key: &str, m: &Measures) -> El {
    col()
        .key(key.to_owned())
        .role("toolbar")
        .w(m.stripe)
        .h_full()
        .py(m.stripe_gap)
        .items_center()
        .clip_soft(0.)
        // A button runs the command of its window without taking the focus from where it is: the command toggles by
        // the focus (UI-11), as the buttons of GPUI, which were no stops of Tab.
        .preserve_focus_on_press(true)
}

fn group(s: &State, key: &str, buttons: Vec<Button>, shown: usize, more: bool) -> El {
    let (m, sections) = (&measures(s), sections(&buttons));
    let mut group = col().key(key.to_owned()).gap(m.stripe_gap).items_center();
    for (index, button) in buttons.into_iter().take(shown).enumerate() {
        if index > 0 && sections[index - 1] != sections[index] {
            // The line between the halves of a side, and the one before the windows of third-party plugins of each.
            let line = match sections[index - 1] / 2 == sections[index] / 2 {
                true if sections[index] < 2 => separator_key(key),
                true => separator_key(&format!("{key}-second")),
                false => halves_key(key),
            };
            group = group.child(
                el().key(line)
                    .w(button_width(s) - m.stripe_gap * 2.)
                    .h(look::STRIPE_SEPARATOR)
                    .fill(s.look.border()),
            );
        }
        group = group.child(button_view(s, button));
    }
    if more {
        group = group.child(more_view(s));
    }
    group
}

/// A square with rounded corners and the icon of the window in its middle; without an icon, the first letter of its
/// title. The person may want its name under it (UI-33).
fn button_view(s: &State, button: Button) -> El {
    let (m, width) = (&measures(s), button_width(s));
    let look = look_of(s, &button.id);
    let (background, foreground) = look.colors(&s.look);
    let tooltip = tooltip_text(&button.tooltip, button.shortcut.as_ref());
    let is_history = button.id == history::WINDOW;
    let (dark, size) = (s.look.dark, m.stripe_icon);
    let of_the_program = |icon| {
        let picture = icons::of_window(&button.id, icon);
        picture.map(|picture| picture.element(dark, size, foreground))
    };
    let icon = match &button.icon {
        Some(own @ icons::Shown::Picture(_)) => Some(own.element(dark, size, foreground)),
        Some(icons::Shown::Icon(icon)) => of_the_program(Some(icon)),
        None => of_the_program(None),
    };
    let unread = is_history
        .then(|| s.shell.history.borrow().unread())
        .flatten();
    let title = match unread {
        Some(_) => t!("notifications.unread", window = button.title).into_owned(),
        None => button.title.clone(),
    };
    let beside_the_icon = (width - s.look.measures().stripe_button) / 2.;
    let dot = unread.map(|severity| {
        el().key(history::UNREAD_KEY)
            .pin(None, Some(5.), Some(5. + beside_the_icon), None)
            .size(6., 6.)
            .radius(3.)
            .fill(history::dot(severity, &s.look))
            .a11y_hidden()
    });
    let content = match icon {
        Some(icon) => icon.key(format!("stripe-icon-{}", button.id)),
        None => {
            let letter = button.title.chars().next().unwrap_or('?');
            text(letter.to_uppercase().to_string())
                .font(TextStyle::new(13., 600.))
                .color(foreground.unwrap_or_else(|| s.look.muted()))
        }
    };
    let name = s.shell.places.options.has_names.then(|| {
        text(button.title)
            .key(name_key(&button.id))
            .font(TextStyle::new(NAME_SIZE, 400.))
            .color(foreground.unwrap_or_else(|| s.look.text()))
            .truncate()
            .max_w(width - m.stripe_gap)
            .a11y_hidden()
    });
    let command = button.command;
    let window = button.id.clone();
    let view = el()
        .key(button_key(&button.id))
        .size(width, m.stripe_button)
        .radius(CONTROL_RADIUS)
        .center()
        .fill(background)
        // The picture on the accent is made for it: the ground under the pointer stays.
        .hover(match look {
            Look::Focused => background,
            Look::Hidden | Look::Shown => s.look.button_hover(),
        })
        .role("button")
        .label(title)
        .says_checked(look != Look::Hidden)
        .help(tooltip)
        .keyboard_focus_only()
        .on_press(move |s: &mut State, _tx: &mut Tx| super::run_command(s, &command))
        .on_secondary_press({
            let window = window.clone();
            move |s: &mut State, at: PointerPress, tx: &mut Tx| {
                moving::open_menu(s, &window, at, tx);
            }
        })
        .child(match name {
            Some(name) => col().items_center().gap(1.).child(content).child(name),
            None => content,
        })
        .children(dot);
    moving::source(s, &window, view)
}

/// "…": More Tool Windows.
fn more_view(s: &State) -> El {
    let m = measures(s);
    let title = t!("commands.more_tool_windows").into_owned();
    let shortcut = s.project.as_ref().and_then(|project| {
        project
            .keymap
            .keymap()
            .shortcuts(MORE_TOOL_WINDOWS)
            .first()
            .cloned()
    });
    el().key(MORE_KEY)
        .size(button_width(s), m.stripe_button)
        .radius(CONTROL_RADIUS)
        .center()
        .hover(s.look.button_hover())
        .role("button")
        .label(title.clone())
        .help(tooltip_text(&title, shortcut.as_ref()))
        .keyboard_focus_only()
        .on_press(|s: &mut State, _tx: &mut Tx| super::run_command(s, MORE_TOOL_WINDOWS))
        .child(
            // Three dots of 2.7 every 4.7 points in the middle of the button, as the icon of `main` has them.
            row()
                .key(MORE_DOTS_KEY)
                .gap(2.)
                .center_y()
                .children((0..3).map(|_| el().size(2.7, 2.7).radius(1.35).fill(s.look.text())))
                .a11y_hidden(),
        )
}

/// Every place of the stripes, for the tests: the ids of the buttons of a column, from the top.
pub fn order(s: &State, dock: Dock) -> Vec<String> {
    let Some(project) = &s.project else {
        return Vec::new();
    };
    buttons(s, project, dock)
        .into_iter()
        .map(|button| button.id)
        .collect()
}

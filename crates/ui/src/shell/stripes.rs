//! The buttons of the tool windows at the edges of the window (UI-2, UI-11, UI-19, docs/decisions/0138, 0142): on the
//! left the windows of the left side at the top and the ones of the bottom below them, on the right the ones of the
//! right side; a side without windows has no column at the right.
//!
//! In each group the windows of the built-in plugins come first, a thin line, then the windows of third-party plugins;
//! without third-party ones there is no line. The top group of the left column ends with "…", which runs
//! `ui.more-tool-windows`: the list of every tool window of the project (the palettes of R4). Buttons the column has no
//! height for are not drawn — the last ones of the bottom group first, then of the top group — and are reached from
//! that list, by their commands and their keys.
//!
//! A button runs the command its window names (`tool-window.toggle-command`): the button, a shortcut and Find Action
//! do the same. Its tooltip has the title and the shortcut. It says how its window is: the one with the focus has the
//! accent of the theme, the one that is shown without the focus the color of a selected row, a hidden one none; a
//! reader of the screen hears "checked" for a shown window either way.

use rune::{Color, El, PointerPress, TextStyle, Tx, col, el, row, text};
use webcyclone_core::{
    Keys,
    api::tool_windows::{Dock, ToolWindow},
};

use webcyclone_view_api::Says as _;

use super::{moving, places::Slot};
use crate::{
    icons, look, plugin::MORE_TOOL_WINDOWS, project::Project, surface::CONTROL_RADIUS,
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

/// The key of "…".
pub const MORE_KEY: &str = "more-tool-windows";

/// The key of its dots.
pub const MORE_DOTS_KEY: &str = "more-tool-windows-dots";

/// The keys of the columns.
pub const LEFT_KEY: &str = "stripe-left";
pub const RIGHT_KEY: &str = "stripe-right";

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
    icon: Option<webcyclone_core::api::icons::Icon>,
    command: String,
    shortcut: Option<Keys>,
    third_party: bool,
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
    let windows = s.shell.places.windows(slot).iter().filter_map(|window| {
        let entry = project.registry.find::<ToolWindow>(&window.id)?;
        let title = project
            .registry
            .text(entry.plugin.as_str(), &entry.value.title_key, "en");
        let command = entry.value.toggle_command.clone();
        Some(Button {
            id: window.id.clone(),
            title,
            icon: entry.value.icon.clone(),
            shortcut: keymap.shortcuts(&command).first().cloned(),
            command,
            third_party: window.third_party,
        })
    });
    let mut buttons: Vec<Button> = windows.collect();
    buttons.sort_by_key(|button| button.third_party);
    buttons
}

/// The height of a group of buttons with the line after `built_in` of them when there are both kinds, and "…".
fn group_height(buttons: usize, built_in: usize, more: bool) -> f32 {
    let line = buttons > built_in && built_in > 0;
    let items = buttons + usize::from(line) + usize::from(more);
    if items == 0 {
        return 0.;
    }
    let lines = if line { look::STRIPE_SEPARATOR } else { 0. };
    look::STRIPE_BUTTON * (buttons + usize::from(more)) as f32
        + lines
        + look::STRIPE_GAP * (items - 1) as f32
}

/// How many buttons of each group a column of `height` has room for, `top` and `bottom` as (buttons, of them
/// built-in): the last ones of the bottom group go first, then the ones of the top group; "…" stays. Without a height,
/// all of them.
pub fn fitting(
    height: Option<f32>,
    top: (usize, usize),
    bottom: (usize, usize),
    more: bool,
) -> (usize, usize) {
    let (mut shown_top, mut shown_bottom) = (top.0, bottom.0);
    let Some(height) = height else {
        return (shown_top, shown_bottom);
    };
    let needed = |shown_top: usize, shown_bottom: usize| {
        // The ends of the column, and at least a gap between the groups.
        look::STRIPE_GAP * 3.
            + group_height(shown_top, top.1.min(shown_top), more)
            + group_height(shown_bottom, bottom.1.min(shown_bottom), false)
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
pub fn column_height(size: (f32, f32)) -> f32 {
    size.1 - look::TITLE_BAR_HEIGHT - look::STATUS_BAR_HEIGHT
}

fn kinds(buttons: &[Button]) -> (usize, usize) {
    let built_in = buttons.iter().filter(|button| !button.third_party).count();
    (buttons.len(), built_in)
}

/// The ids of the tool windows whose buttons a column of `height` has no room for (UI-19): they are reached from More
/// Tool Windows.
pub fn hidden(s: &State, height: f32) -> Vec<String> {
    let Some(project) = &s.project else {
        return Vec::new();
    };
    let mut hidden = Vec::new();
    for (top, bottom, more) in [
        (Dock::Left, Some(Dock::Bottom), true),
        (Dock::Right, None, false),
    ] {
        let top = buttons(s, project, top);
        let bottom = bottom
            .map(|dock| buttons(s, project, dock))
            .unwrap_or_default();
        let (shown_top, shown_bottom) = fitting(Some(height), kinds(&top), kinds(&bottom), more);
        hidden.extend(top.into_iter().skip(shown_top).map(|button| button.id));
        hidden.extend(
            bottom
                .into_iter()
                .skip(shown_bottom)
                .map(|button| button.id),
        );
    }
    hidden
}

/// The column at the left: the windows of the left side, "…", and the ones of the bottom at its bottom.
pub fn left(s: &State, project: &Project, height: f32) -> El {
    let top = buttons(s, project, Dock::Left);
    let bottom = buttons(s, project, Dock::Bottom);
    let (shown_top, shown_bottom) = fitting(Some(height), kinds(&top), kinds(&bottom), true);
    column(LEFT_KEY)
        .child(group(s, "stripe-top", top, shown_top, true))
        .child(el().grow(1.).min_h(look::STRIPE_GAP))
        .child(group(s, "stripe-bottom", bottom, shown_bottom, false))
}

/// The column at the right: the windows of the right side.
pub fn right(s: &State, project: &Project, height: f32) -> El {
    let top = buttons(s, project, Dock::Right);
    let (shown, _) = fitting(Some(height), kinds(&top), (0, 0), false);
    column(RIGHT_KEY).child(group(s, "stripe-right-top", top, shown, false))
}

fn column(key: &str) -> El {
    col()
        .key(key.to_owned())
        .role("toolbar")
        .w(look::STRIPE_WIDTH)
        .h_full()
        .py(look::STRIPE_GAP)
        .items_center()
        .clip_soft(0.)
        // A button runs the command of its window without taking the focus from where it is: the command toggles by
        // the focus (UI-11), as the buttons of GPUI, which were no stops of Tab.
        .preserve_focus_on_press(true)
}

fn group(s: &State, key: &str, buttons: Vec<Button>, shown: usize, more: bool) -> El {
    let built_in = buttons.iter().filter(|button| !button.third_party).count();
    let mut group = col()
        .key(key.to_owned())
        .gap(look::STRIPE_GAP)
        .items_center();
    for (index, button) in buttons.into_iter().take(shown).enumerate() {
        if index == built_in && built_in > 0 {
            group = group.child(
                el().key(separator_key(key))
                    .w(look::STRIPE_BUTTON - look::STRIPE_GAP * 2.)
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
/// title.
fn button_view(s: &State, button: Button) -> El {
    let look = look_of(s, &button.id);
    let (background, foreground) = look.colors(&s.look);
    let tooltip = tooltip_text(&button.title, button.shortcut.as_ref());
    let content = match &button.icon {
        Some(icon) => icons::picture(icon)
            .element(s.look.dark, look::STRIPE_ICON, foreground)
            .key(format!("stripe-icon-{}", button.id)),
        None => {
            let letter = button.title.chars().next().unwrap_or('?');
            text(letter.to_uppercase().to_string())
                .font(TextStyle::new(13., 600.))
                .color(foreground.unwrap_or_else(|| s.look.muted()))
        }
    };
    let command = button.command;
    let window = button.id.clone();
    el().key(button_key(&button.id))
        .size(look::STRIPE_BUTTON, look::STRIPE_BUTTON)
        .radius(CONTROL_RADIUS)
        .center()
        .fill(background)
        .hover(s.look.button_hover())
        .role("button")
        .label(button.title)
        .says_checked(look != Look::Hidden)
        .help(tooltip)
        .keyboard_focus_only()
        .on_press(move |s: &mut State, _tx: &mut Tx| super::run_command(s, &command))
        .on_secondary_press(move |s: &mut State, at: PointerPress, tx: &mut Tx| {
            moving::open_menu(s, &window, at, tx);
        })
        .child(content)
}

/// "…": More Tool Windows.
fn more_view(s: &State) -> El {
    let title = rust_i18n::t!("commands.more_tool_windows").into_owned();
    let shortcut = s.project.as_ref().and_then(|project| {
        project
            .keymap
            .keymap()
            .shortcuts(MORE_TOOL_WINDOWS)
            .first()
            .cloned()
    });
    el().key(MORE_KEY)
        .size(look::STRIPE_BUTTON, look::STRIPE_BUTTON)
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

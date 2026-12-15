//! The buttons of the tool windows at the edges of the main window (UI-2): on the left the ones of the left
//! side at the top and the ones of the bottom below them, on the right the ones of the right side.
//!
//! In each group the windows of the built-in plugins come first, a thin line, then the windows of third-party
//! plugins; without third-party ones there is no line (UI-19, docs/decisions/0142). The top group of the left column
//! ends with "…", which runs `ui.more-tool-windows`: the list of every tool window of the project. Buttons the
//! column has no height for are not drawn — the last ones of the bottom group first, then of the top group — and are
//! reached from that list, by their commands and their keys.
//!
//! A button runs the command its window names (`tool-window.toggle-command`): the button, a shortcut and
//! Find Action do the same. Its tooltip has the title and the shortcut.
//!
//! The button says how its window is (UI-11, docs/decisions/0138): the one with the focus has the accent of the
//! theme, the one that is shown without the focus the muted background of a selected button, a hidden one
//! none. Assistive technology hears "pressed" for a shown window either way. The shown one has the color of a selected
//! row of the theme, which stands out on the column in both themes (UI-14).

use gpui_kit::{
    Action as _, AnyElement, App, Hsla, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Pixels, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window,
    base::ElementExt as _,
    component::{
        ActiveTheme as _, IconName, Selectable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        kbd::Kbd,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use rust_i18n::t;
use webcyclone_core::{Keys, api::icons::Icon};

use crate::{
    commands::{self, RunCommand},
    icons,
    look::{self, STRIPE_BUTTON, STRIPE_GAP, STRIPE_ICON, STRIPE_SEPARATOR, STRIPE_WIDTH},
    plugin::MORE_TOOL_WINDOWS,
};

/// Element id of the button of a tool window.
pub fn tool_window_button_id(id: &str) -> SharedString {
    format!("tool-window-button:{id}").into()
}

/// Element id of the icon in a button of a tool window.
pub const STRIPE_ICON_ID: &str = "stripe-icon";

/// Element id of the line between the buttons of the built-in plugins and of third-party ones in a group.
pub const STRIPE_SEPARATOR_ID: &str = "stripe-separator";

/// Element id of the button "…" at the end of the top group of the left column (UI-19).
pub const MORE_TOOL_WINDOWS_ID: &str = "more-tool-windows";

/// Element ids of the columns of buttons.
pub const LEFT_STRIPE_ID: &str = "stripe:left";
pub const RIGHT_STRIPE_ID: &str = "stripe:right";

/// How the button of a tool window looks (UI-11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The window is hidden: its place is closed, or another window is in front of it. No background.
    Hidden,
    /// The window is in front of an open place, and the focus is elsewhere: in an editor, in another tool window,
    /// in a palette. The muted background of a selected button.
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
}

/// The background and the color of the icon of the button of the window with the focus: the accent of the theme
/// and its foreground (`accent`, `accent-foreground` of the themes).
pub fn focused_colors(cx: &App) -> (Hsla, Hsla) {
    let theme = cx.theme();
    (theme.primary, theme.primary_foreground)
}

/// What a button shows and does.
pub(crate) struct StripeButton {
    pub(crate) id: String,
    pub(crate) title: SharedString,
    pub(crate) icon: Option<Icon>,
    pub(crate) command: SharedString,
    pub(crate) look: Look,
    pub(crate) shortcut: Option<Keys>,
    /// The window is of a third-party plugin: after the line of its group.
    pub(crate) third_party: bool,
}

/// The text of the tooltip: the title, and the shortcut as the palette shows it.
pub fn tooltip_text(title: &str, shortcut: Option<&Keys>) -> String {
    let Some(keys) = shortcut else {
        return title.to_owned();
    };
    let keys = commands::keystrokes(keys);
    let keys: Vec<String> = keys.iter().map(Kbd::format).collect();
    format!("{title}  {}", keys.join(" "))
}

impl StripeButton {
    /// A square with rounded corners and the icon in its middle (UI-14), sizes from [`look`](crate::look).
    fn render(self, cx: &App) -> AnyElement {
        let tooltip = tooltip_text(&self.title, self.shortcut.as_ref());
        let command = self.command;
        let is_shown = self.look != Look::Hidden;
        let accent = (self.look == Look::Focused).then(|| focused_colors(cx));
        let background = match self.look {
            Look::Focused => accent.map(|(background, _)| background),
            Look::Shown => Some(look::shown_button(cx)),
            Look::Hidden => None,
        };
        let content = match &self.icon {
            // An icon has a color of its own, made for the background of the window: on the accent it takes the
            // foreground of the accent.
            Some(icon) => {
                let icon = icons::icon(icon, cx).with_size(STRIPE_ICON);
                let icon = match accent {
                    Some((_, foreground)) => icon.text_color(foreground),
                    None => icon,
                };
                div()
                    .id(STRIPE_ICON_ID)
                    .test_support()
                    .child(icon)
                    .into_any_element()
            }
            // The contract: without an icon, the title. The column is narrow, so its first letter.
            None => {
                let letter = self.title.chars().next().unwrap_or('?');
                letter.to_uppercase().to_string().into_any_element()
            }
        };
        Button::new(tool_window_button_id(&self.id))
            .ghost()
            .selected(is_shown)
            // A toggle: assistive technology hears whether the window is shown, with the focus in it or not.
            .toggled(is_shown)
            .size(STRIPE_BUTTON)
            .p_0()
            // Over the background of a selected button.
            .when_some(background, |button, background| button.bg(background))
            .when_some(accent, |button, (_, foreground)| {
                button.text_color(foreground)
            })
            .tab_stop(false)
            .accessibility_label(self.title.clone())
            .tooltip(tooltip)
            .on_click(move |_, window, cx| {
                let action = RunCommand::new(command.clone());
                window.dispatch_action(action.boxed_clone(), cx);
            })
            .child(content)
            .into_any_element()
    }
}

/// The button "…": what it shows and does.
pub(crate) struct More {
    pub(crate) shortcut: Option<Keys>,
}

impl More {
    fn render(self) -> AnyElement {
        let title = t!("commands.more_tool_windows");
        let tooltip = tooltip_text(&title, self.shortcut.as_ref());
        Button::new(MORE_TOOL_WINDOWS_ID)
            .ghost()
            .size(STRIPE_BUTTON)
            .p_0()
            .tab_stop(false)
            .icon(IconName::Ellipsis)
            .accessibility_label(SharedString::from(title))
            .tooltip(tooltip)
            .on_click(|_, window, cx| {
                let action = RunCommand::new(MORE_TOOL_WINDOWS);
                window.dispatch_action(action.boxed_clone(), cx);
            })
            .into_any_element()
    }
}

/// A group of a column: the buttons of the built-in plugins, then the ones of third-party plugins.
fn in_order(mut buttons: Vec<StripeButton>) -> Vec<StripeButton> {
    buttons.sort_by_key(|button| button.third_party);
    buttons
}

/// The height of a group of buttons with the line after `built_in` of them when there are both kinds, and "…".
fn group_height(buttons: usize, built_in: usize, more: bool) -> Pixels {
    let line = buttons > built_in && built_in > 0;
    let items = buttons + usize::from(line) + usize::from(more);
    if items == 0 {
        return px(0.);
    }
    let lines = if line { STRIPE_SEPARATOR } else { px(0.) };
    STRIPE_BUTTON * (buttons + usize::from(more)) as f32 + lines + STRIPE_GAP * (items - 1) as f32
}

/// How many buttons of each group a column of `height` has room for: the last ones of the bottom group go first, then
/// the ones of the top group; "…" stays. Without a height yet, all of them.
pub fn fitting(
    height: Option<Pixels>,
    top: (usize, usize),
    bottom: (usize, usize),
    more: bool,
) -> (usize, usize) {
    // (buttons, of them built-in) of each group.
    let (mut shown_top, mut shown_bottom) = (top.0, bottom.0);
    let Some(height) = height else {
        return (shown_top, shown_bottom);
    };
    let needed = |shown_top: usize, shown_bottom: usize| {
        // The ends of the column, and at least a gap between the groups.
        STRIPE_GAP * 3.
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

/// What a column shows of its groups.
fn render_group(
    id: &'static str,
    buttons: Vec<StripeButton>,
    shown: usize,
    more: Option<More>,
    hidden: &mut Vec<String>,
    cx: &App,
) -> AnyElement {
    let built_in = buttons.iter().filter(|button| !button.third_party).count();
    let mut items: Vec<AnyElement> = Vec::new();
    for (index, button) in buttons.into_iter().enumerate() {
        if index >= shown {
            hidden.push(button.id);
            continue;
        }
        if index == built_in && built_in > 0 {
            items.push(separator(cx));
        }
        items.push(button.render(cx));
    }
    items.extend(more.map(More::render));
    v_flex()
        .id(id)
        .gap(STRIPE_GAP)
        .items_center()
        .children(items)
        .into_any_element()
}

/// The thin line between the windows of the built-in plugins and of third-party ones.
fn separator(cx: &App) -> AnyElement {
    div()
        .id(STRIPE_SEPARATOR_ID)
        .test_support()
        .flex_none()
        .w(STRIPE_BUTTON - STRIPE_GAP * 2.)
        .h(STRIPE_SEPARATOR)
        .bg(look::stripe_separator(cx))
        .into_any_element()
}

/// A column of buttons at an edge: `top` from the top, `bottom` from the bottom, "…" at the end of `top` when it is
/// given.
pub(crate) struct Column {
    pub(crate) id: &'static str,
    pub(crate) top: Vec<StripeButton>,
    pub(crate) bottom: Vec<StripeButton>,
    pub(crate) more: Option<More>,
    /// The height the column had in the last frame.
    pub(crate) height: Option<Pixels>,
}

/// Draws a column. One that is drawn at another height than `column.height` tells `measured`, which draws the window
/// again. The ids of the windows whose buttons are not drawn go to `hidden`.
pub(crate) fn stripe(
    column: Column,
    measured: impl Fn(Pixels, &mut Window, &mut App) + 'static,
    hidden: &mut Vec<String>,
    cx: &App,
) -> AnyElement {
    let Column {
        id,
        top,
        bottom,
        more,
        height,
    } = column;
    let (top, bottom) = (in_order(top), in_order(bottom));
    let kinds = |buttons: &[StripeButton]| {
        let built_in = buttons.iter().filter(|button| !button.third_party).count();
        (buttons.len(), built_in)
    };
    let (shown_top, shown_bottom) = fitting(height, kinds(&top), kinds(&bottom), more.is_some());
    let top = render_group("stripe-top", top, shown_top, more, hidden, cx);
    let bottom = render_group("stripe-bottom", bottom, shown_bottom, None, hidden, cx);
    v_flex()
        .id(id)
        .test_support()
        .role(Role::Toolbar)
        .flex_none()
        .h_full()
        .w(STRIPE_WIDTH)
        .py(STRIPE_GAP)
        .items_center()
        .overflow_hidden()
        // On the underlay, as the cards beside it (UI-16).
        .bg(look::underlay(cx))
        .on_prepaint(move |bounds, window, cx| {
            if Some(bounds.size.height) != height {
                measured(bounds.size.height, window, cx);
            }
        })
        .child(top)
        .child(div().flex_1().min_h(STRIPE_GAP))
        .child(bottom)
        .into_any_element()
}

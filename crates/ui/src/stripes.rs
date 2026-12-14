//! The buttons of the tool windows at the edges of the main window (UI-2): on the left the ones of the left
//! side at the top and the ones of the bottom below them, on the right the ones of the right side.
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
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _,
    component::{
        ActiveTheme as _, Selectable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        kbd::Kbd,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
};
use webcyclone_core::{Keys, api::icons::Icon};

use crate::{
    commands::{self, RunCommand},
    icons,
    look::{self, STRIPE_BUTTON, STRIPE_GAP, STRIPE_ICON, STRIPE_WIDTH},
};

/// Element id of the button of a tool window.
pub fn tool_window_button_id(id: &str) -> SharedString {
    format!("tool-window-button:{id}").into()
}

/// Element id of the icon in a button of a tool window.
pub const STRIPE_ICON_ID: &str = "stripe-icon";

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

/// A column of buttons at an edge: `top` from the top, `bottom` from the bottom.
pub(crate) fn stripe(
    id: &'static str,
    top: Vec<StripeButton>,
    bottom: Vec<StripeButton>,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let top: Vec<_> = top.into_iter().map(|button| button.render(cx)).collect();
    let bottom: Vec<_> = bottom.into_iter().map(|button| button.render(cx)).collect();
    v_flex()
        .id(id)
        .test_support()
        .role(Role::Toolbar)
        .flex_none()
        .h_full()
        .w(STRIPE_WIDTH)
        .py(STRIPE_GAP)
        .gap(STRIPE_GAP)
        .items_center()
        .bg(theme.tab_bar)
        .child(v_flex().gap(STRIPE_GAP).children(top))
        .child(div().flex_1())
        .child(v_flex().gap(STRIPE_GAP).children(bottom))
        .into_any_element()
}

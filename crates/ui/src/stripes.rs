//! The buttons of the tool windows at the edges of the main window (UI-2): on the left the ones of the left
//! side at the top and the ones of the bottom below them, on the right the ones of the right side.
//!
//! A button runs the command its window names (`tool-window.toggle-command`): the button, a shortcut and
//! Find Action do the same. Its tooltip has the title and the shortcut.

use gpui_kit::{
    Action as _, AnyElement, App, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    component::{
        ActiveTheme as _, Selectable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        kbd::Kbd,
        v_flex,
    },
    div,
};
use webcyclone_core::{Keys, api::icons::Icon};

use crate::{
    commands::{self, RunCommand},
    icons,
};

/// Element id of the button of a tool window.
pub fn tool_window_button_id(id: &str) -> SharedString {
    format!("tool-window-button:{id}").into()
}

/// Element ids of the columns of buttons.
pub const LEFT_STRIPE_ID: &str = "stripe:left";
pub const RIGHT_STRIPE_ID: &str = "stripe:right";

/// What a button shows and does.
pub(crate) struct StripeButton {
    pub(crate) id: String,
    pub(crate) title: SharedString,
    pub(crate) icon: Option<Icon>,
    pub(crate) command: SharedString,
    /// The window is the tab in front of an open place.
    pub(crate) is_shown: bool,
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
    fn render(self, cx: &App) -> AnyElement {
        let tooltip = tooltip_text(&self.title, self.shortcut.as_ref());
        let command = self.command;
        let button = Button::new(tool_window_button_id(&self.id))
            .ghost()
            .small()
            .selected(self.is_shown)
            // A toggle: assistive technology hears whether the window is shown.
            .toggled(self.is_shown)
            .tab_stop(false)
            .accessibility_label(self.title.clone())
            .tooltip(tooltip)
            .on_click(move |_, window, cx| {
                let action = RunCommand::new(command.clone());
                window.dispatch_action(action.boxed_clone(), cx);
            });
        let button = match &self.icon {
            Some(icon) => button.icon(icons::icon(icon, cx)),
            // The contract: without an icon, the title. The column is narrow, so its first letter.
            None => {
                let letter = self.title.chars().next().unwrap_or('?');
                button.label(letter.to_uppercase().to_string())
            }
        };
        button.into_any_element()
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
        .w_9()
        .py_1()
        .gap_1()
        .items_center()
        .bg(theme.tab_bar)
        .child(v_flex().gap_1().children(top))
        .child(div().flex_1())
        .child(v_flex().gap_1().children(bottom))
        .into_any_element()
}

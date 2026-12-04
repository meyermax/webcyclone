//! The two dialogs of the core for third-party plugins, drawn as the question of the trust of a project is
//! (`crates/app/src/trust.rs`): a dialog of the window, Return and Escape leave things as they are, the button
//! that allows is not the one Return presses.
//!
//! - Permissions (PL-15): who asks, what is new, what can run any code.
//! - Confirmation of what cannot be undone (`dialogs.confirm`, questions 41 and 59 of 0050): the plugin's title
//!   and text, its name under them — the user knows who asks.

use gpui_kit::{
    App, InteractiveElement as _, IntoElement, ParentElement as _, SharedString, Styled as _, Window,
    component::{
        ActiveTheme as _, StyledExt as _, WindowExt as _,
        button::{Button, ButtonVariants as _},
        dialog::DialogFooter,
    },
    div,
};
use rust_i18n::t;

/// One line of the dialog of permissions.
#[derive(Clone, Debug)]
pub struct PermissionLine {
    pub text: String,
    pub new: bool,
    pub dangerous: bool,
}

#[derive(Clone, Debug)]
pub struct PermissionRequest {
    pub name: String,
    pub id: String,
    pub version: String,
    /// `global` or the name of the project.
    pub place: String,
    pub lines: Vec<PermissionLine>,
}

pub const ALLOW_ID: &str = "permissions-allow";
pub const DENY_ID: &str = "permissions-deny";

/// Shows the question; `answer` gets true for Allow, false for Don't Allow, Return, Escape and a click outside.
pub fn ask_permissions(
    request: PermissionRequest,
    answer: impl Fn(bool, &mut Window, &mut App) + Clone + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    window.open_dialog(cx, move |dialog, _, cx| {
        let title = t!("permissions.title", name = request.name).to_string();
        let who = t!("permissions.who", id = request.id, version = request.version, place = request.place).to_string();
        let (on_deny, on_allow, on_close) = (answer.clone(), answer.clone(), answer.clone());
        // Don't Allow first: Tab reaches it first, Return presses it.
        let deny = Button::new(DENY_ID).label(t!("permissions.deny").to_string()).primary().on_click(move |_, window, cx| {
            window.close_dialog(cx);
            on_deny(false, window, cx);
        });
        let allow = Button::new(ALLOW_ID).label(t!("permissions.allow").to_string()).outline().on_click(move |_, window, cx| {
            window.close_dialog(cx);
            on_allow(true, window, cx);
        });
        let muted = cx.theme().muted_foreground;
        let (warning, accent) = (cx.theme().warning, cx.theme().info);
        let lines = request.lines.iter().map(|line| {
            let mark = if line.new { t!("permissions.new").to_string() } else { String::new() };
            div()
                .h_flex()
                .gap_2()
                .child(div().w_10().text_xs().text_color(accent).child(mark))
                .child(div().when_dangerous(line.dangerous, warning).child(line.text.clone()))
        });
        dialog
            .title(div().id("permissions-question").child(SharedString::from(title)))
            .child(div().text_sm().text_color(muted).child(SharedString::from(who)))
            .child(div().v_flex().gap_1().py_2().children(lines))
            .child(div().text_xs().text_color(muted).whitespace_normal().child(t!("permissions.explain").to_string()))
            .footer(DialogFooter::new().child(deny).child(allow))
            .on_close(move |_, window, cx| on_close(false, window, cx))
    });
}

/// Shows the confirmation; `answer` gets true when the user presses the button of the plugin.
pub fn confirm(
    plugin_name: String,
    title: String,
    text: String,
    button: String,
    answer: impl Fn(bool, &mut Window, &mut App) + Clone + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    window.open_dialog(cx, move |dialog, _, cx| {
        let (on_cancel, on_confirm) = (answer.clone(), answer.clone());
        let cancel = Button::new("confirm-cancel").label(t!("confirm.cancel").to_string()).primary().on_click(move |_, window, cx| {
            window.close_dialog(cx);
            on_cancel(false, window, cx);
        });
        let confirm = Button::new("confirm-do").label(button.clone()).danger().on_click(move |_, window, cx| {
            window.close_dialog(cx);
            on_confirm(true, window, cx);
        });
        let muted = cx.theme().muted_foreground;
        dialog
            .title(div().child(SharedString::from(title.clone())))
            .child(div().text_sm().whitespace_normal().child(SharedString::from(text.clone())))
            .child(div().text_xs().text_color(muted).child(t!("confirm.asked_by", name = plugin_name).to_string()))
            .footer(DialogFooter::new().child(cancel).child(confirm))
    });
}

trait WhenDangerous {
    fn when_dangerous(self, dangerous: bool, color: gpui_kit::Hsla) -> Self;
}

impl WhenDangerous for gpui_kit::Div {
    fn when_dangerous(self, dangerous: bool, color: gpui_kit::Hsla) -> Self {
        if dangerous { self.text_color(color) } else { self }
    }
}

/// The lines for the permissions of the probe's example, as the host would write them from `Permission`.
pub fn example_lines() -> Vec<PermissionLine> {
    vec![
        PermissionLine { text: t!("permissions.files_read_project").to_string(), new: false, dangerous: false },
        PermissionLine { text: t!("permissions.network", host = "registry.npmjs.org").to_string(), new: true, dangerous: false },
        PermissionLine { text: t!("permissions.process_any_code", program = "node").to_string(), new: true, dangerous: true },
        PermissionLine { text: t!("permissions.clipboard_write").to_string(), new: true, dangerous: false },
    ]
}

/// "installed for every project".
pub fn global_place() -> String {
    t!("permissions.global").to_string()
}

/// Keeps the element type of a column of the window Plugins for the picture.
pub fn plugins_state_text(state: &str) -> String {
    t!(format!("plugins.{state}")).to_string()
}

#[allow(dead_code)]
fn _unused(_: impl IntoElement) {}

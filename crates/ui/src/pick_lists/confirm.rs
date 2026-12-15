//! A question of a plugin whether to do something that cannot be undone (`dialogs.confirm`, questions 41 and 59
//! of docs/decisions/0050, 0073): the title and the text of the plugin, the name of the plugin when it is not
//! a part of the application, Cancel and the button of the plugin, drawn as dangerous.
//!
//! Drawn as the question of the trust of a project is (`crates/app/src/trust.rs`): a dialog of the window,
//! Cancel first, so the first Tab reaches it and Return presses it; Escape and a click outside are Cancel. Only
//! a click on the button of the plugin, or Tab to it and Space, runs the command of the confirmation, with the
//! arguments of the question. A question of the same window that was shown before closes.

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    App, InteractiveElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, WindowExt as _,
        button::{Button, ButtonVariants as _},
        dialog::DialogFooter,
    },
    div,
};
use rust_i18n::t;
use webcyclone_core::{
    PluginId, TrustLevel,
    api::{
        commands::Argument,
        dialogs::Confirmation,
        texts::{Message, MessageArgument},
    },
};

use super::PickServices;

/// Element id of the title of a confirmation; its label is the title.
pub const CONFIRM_TITLE_ID: &str = "confirm-title";
/// Element id of its text; its label is the text.
pub const CONFIRM_TEXT_ID: &str = "confirm-text";
/// Element id of the line that names the plugin that asks; its label is the line.
pub const ASKED_BY_ID: &str = "asked-by";
/// Element ids of its buttons.
pub const CONFIRM_CANCEL_ID: &str = "confirm-cancel";
pub const CONFIRM_DO_ID: &str = "confirm-do";

/// What a plugin asked.
pub(crate) struct Asked {
    pub(crate) plugin: PluginId,
    pub(crate) confirmation: Confirmation,
    pub(crate) texts: Vec<MessageArgument>,
    pub(crate) arguments: Vec<Argument>,
}

/// "Asked by the plugin …" when the plugin is not a part of the application: a third-party plugin does not
/// pass for it (docs/decisions/0069, question 13).
pub(crate) fn asked_by(services: &PickServices, plugin: &PluginId) -> Option<SharedString> {
    let info = services.registry.plugin(plugin.as_str())?;
    if info.trust != TrustLevel::ThirdParty {
        return None;
    }
    let locale = rust_i18n::locale();
    let name = services.registry.plugin_name(plugin.as_str(), &locale);
    let name = name.unwrap_or_else(|| plugin.to_string());
    Some(
        t!("pick_list.asked_by", name = name, id = plugin)
            .into_owned()
            .into(),
    )
}

/// Shows the question in the window. `open` says whether a question of this window is shown: it gives way to
/// the new one.
pub(crate) fn show(
    asked: Asked,
    services: PickServices,
    open: Rc<Cell<bool>>,
    window: &mut Window,
    cx: &mut App,
) {
    let Asked {
        plugin,
        confirmation,
        texts,
        arguments,
    } = asked;
    if open.get() {
        window.close_dialog(cx);
    }
    let locale = rust_i18n::locale();
    let registry = &services.registry;
    let title =
        SharedString::from(registry.text(plugin.as_str(), &confirmation.title_key, &locale));
    let text = Message {
        key: confirmation.text_key.clone(),
        arguments: texts,
    };
    let text = SharedString::from(registry.message(plugin.as_str(), &text, &locale));
    let button = registry.text(plugin.as_str(), &confirmation.confirm_key, &locale);
    let asked_by = asked_by(&services, &plugin);
    open.set(true);
    window.open_dialog(cx, move |dialog, _, cx| {
        let (closed, answered) = (open.clone(), open.clone());
        let (services, plugin, confirmation) =
            (services.clone(), plugin.clone(), confirmation.clone());
        let arguments = arguments.clone();
        // Cancel first: the first Tab reaches it, Return presses it.
        let cancel = Button::new(CONFIRM_CANCEL_ID)
            .label(t!("confirm.cancel").into_owned())
            .primary()
            .on_click(move |_, window, cx| window.close_dialog(cx));
        let confirm = Button::new(CONFIRM_DO_ID)
            .label(button.clone())
            .danger()
            .on_click(move |_, window, cx| {
                answered.set(false);
                window.close_dialog(cx);
                // The confirmation may have gone with its plugin meanwhile: then nothing is run.
                let entry = services.registry.find::<Confirmation>(&confirmation.id);
                if entry.is_some_and(|entry| entry.plugin == plugin) {
                    // The one way to run the answer of a confirmation (docs/decisions/0084).
                    services
                        .commands
                        .run_confirmed(&confirmation.id, arguments.clone());
                }
            });
        let muted = cx.theme().muted_foreground;
        let asked_by = asked_by.clone().map(|line| {
            div()
                .id(ASKED_BY_ID)
                .aria_label(line.clone())
                .test_support()
                .text_xs()
                .text_color(muted)
                .child(line)
        });
        dialog
            .title(
                div()
                    .id(CONFIRM_TITLE_ID)
                    .aria_label(title.clone())
                    .test_support()
                    .child(title.clone()),
            )
            .child(
                div()
                    .id(CONFIRM_TEXT_ID)
                    .aria_label(text.clone())
                    .test_support()
                    .text_size(crate::look::TEXT_SIZE)
                    .whitespace_normal()
                    .child(text.clone()),
            )
            .children(asked_by)
            .footer(DialogFooter::new().child(cancel).child(confirm))
            // Return, Escape or a click outside: nothing is run.
            .on_close(move |_, _, _| closed.set(false))
    });
}

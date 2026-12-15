//! The notifications of plugins (PL-9, `notifications.wit`) over the corner of the main window, above the
//! status bar: one card each, in the order they were shown, the later ones lower.
//!
//! A button runs its command and hides the notification; the cross only hides it. Both are what the
//! service does for a plugin, so the card goes away the same way. One that only informs hides by itself
//! (`webcyclone_core::HIDES_AFTER`); the main window counts its time while the pointer is not over the card.

use gpui_kit::{
    Action as _, AnyElement, App, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    component::{
        ActiveTheme as _, IconName, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex, v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use rust_i18n::t;
use webcyclone_core::{
    NotificationStore, ShownNotification,
    api::{icons::Icon, notifications::Notifications as _},
};

use crate::{commands::RunCommand, icons};

/// Told when the pointer comes over the card of a notification (`true`) and leaves it.
pub(crate) type Hover = std::rc::Rc<dyn Fn(&str, bool, &mut App)>;

/// Element id of the card of a notification.
pub fn notification_id(id: &str) -> SharedString {
    format!("notification:{id}").into()
}

/// Element id of a button of a notification, the main one is 0.
pub fn notification_action_id(id: &str, index: usize) -> SharedString {
    format!("notification-action:{id}:{index}").into()
}

/// Element id of the line that says which third-party plugin shows a notification (docs/decisions/0084).
pub fn notification_from_id(id: &str) -> SharedString {
    format!("notification-from:{id}").into()
}

/// Element id of the cross that closes a notification.
pub fn notification_close_id(id: &str) -> SharedString {
    format!("notification-close:{id}").into()
}

const WIDTH: f32 = 380.;

/// The cards, or nothing when there is nothing to show.
pub(crate) fn render(
    shown: &[ShownNotification],
    store: &NotificationStore,
    hover: Hover,
    cx: &App,
) -> Option<AnyElement> {
    if shown.is_empty() {
        return None;
    }
    let cards = shown
        .iter()
        .map(|notification| card(notification, store, hover.clone(), cx));
    let cards: Vec<_> = cards.collect();
    let stack = v_flex()
        .absolute()
        .right_3()
        .bottom(px(36.))
        .gap_2()
        .children(cards);
    Some(stack.into_any_element())
}

fn card(
    notification: &ShownNotification,
    store: &NotificationStore,
    hover: Hover,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let id = notification.id.clone();
    let icon = icons::icon(&Icon::Severity(notification.severity), cx).small();
    let closing = (store.clone(), id.clone());
    let close = Button::new(notification_close_id(&id))
        .icon(IconName::Close)
        .xsmall()
        .ghost()
        .tab_stop(false)
        .accessibility_label(t!("notifications.close").into_owned())
        .on_click(move |_, _, _| {
            let (store, id) = &closing;
            // It may be gone already.
            let _ = store.hide(id.clone());
        });
    let actions = notification
        .actions
        .iter()
        .enumerate()
        .map(|(index, action)| {
            let (store, id, command) = (store.clone(), id.clone(), action.command.clone());
            let button = Button::new(notification_action_id(&id, index))
                .label(action.title.clone())
                .small()
                .tab_stop(false)
                .on_click(move |_, window, cx| {
                    let _ = store.hide(id.clone());
                    let action = RunCommand::new(command.clone());
                    window.dispatch_action(action.boxed_clone(), cx);
                });
            match index {
                0 => button.primary(),
                _ => button.outline(),
            }
        });
    let actions: Vec<_> = actions.collect();
    let text = SharedString::from(notification.text.clone());
    let hovered = id.clone();
    v_flex()
        .id(notification_id(&id))
        .on_hover(move |is_hovered, _, cx| hover(&hovered, *is_hovered, cx))
        .test_support()
        .role(Role::Alert)
        .aria_label(text.clone())
        .w(px(WIDTH))
        .p_3()
        .gap_2()
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .bg(theme.popover)
        .text_color(theme.popover_foreground)
        .shadow_md()
        .text_size(crate::look::TEXT_SIZE)
        .child(
            h_flex()
                .items_start()
                .gap_2()
                .child(div().pt_0p5().child(icon))
                .child(div().flex_1().min_w_0().child(text))
                .child(close),
        )
        // A third-party plugin does not speak as WebCyclone: the card says whose it is.
        .when_some(notification.from.clone(), |card, from| {
            card.child(
                div()
                    .id(notification_from_id(&id))
                    .test_support()
                    .aria_label(SharedString::from(from.clone()))
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(from),
            )
        })
        // The buttons in a row under the text.
        .when(!actions.is_empty(), |card| {
            card.child(h_flex().pl_6().gap_2().children(actions))
        })
        .into_any_element()
}

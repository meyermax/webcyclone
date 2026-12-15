//! The status bar of the main window (UI-7): where the caret is in the document of the editor, how the
//! file is written, and what plugins show there (`status-bar.wit`).
//!
//! The items of the core stand among the ones of plugins by their order: 10, 20 and 30 on the right, from
//! the edge. What the document says is asked for whenever the bar is drawn, and it costs as much as the
//! carets: the editor keeps its text in a rope. The indicator of operations (UI-10) is the farthest from the edge
//! on the right, after every item of a plugin: it comes and goes and moves none of them.

use std::rc::Rc;

use gpui_kit::{
    Action as _, Anchor, AnyElement, App, Entity, Focusable as _, InteractiveElement as _,
    IntoElement, ParentElement as _, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Selectable, Sizable as _, h_flex, popover::Popover, tooltip::Tooltip,
    },
    div,
    prelude::FluentBuilder as _,
};
use rust_i18n::t;
use webcyclone_core::{
    ShownStatusItem,
    api::{
        icons::Icon,
        status_bar::{Side, StatusLevel},
    },
};

use crate::{
    commands::RunCommand,
    icons,
    pick_lists::{self, PickListView},
};

/// Element id of the status bar.
pub const STATUS_BAR_ID: &str = "status-bar";
/// Element ids of the items of the core.
pub const CARET_ID: &str = "status:caret";
pub const LINE_BREAKS_ID: &str = "status:line-breaks";
pub const ENCODING_ID: &str = "status:encoding";

/// Element id of the item of a plugin.
pub fn status_item_id(id: &str) -> SharedString {
    format!("status-item:{id}").into()
}

/// Element id of the mark that an item is busy.
pub const BUSY_ID: &str = "status-busy";

/// Element id of the icon of an item.
pub const STATUS_ICON_ID: &str = "status-icon";

/// What closes a list above an item.
pub(crate) type ClosePopup = Rc<dyn Fn(&mut Window, &mut App)>;

/// A list of choices of a plugin above one of its items (GIT-4): the main window has it open.
pub(crate) struct Popup {
    pub(crate) item: String,
    pub(crate) list: Entity<PickListView>,
    /// Closes it: a click elsewhere, or on the item again.
    pub(crate) close: ClosePopup,
}

/// The indicator of operations and, while it is open, the list above it (UI-10).
pub(crate) struct OperationsBar<'a> {
    pub(crate) shown: &'a [webcyclone_core::ShownOperation],
    pub(crate) open: Option<OpenOperations>,
}

/// The list of operations is open: what closes it, what stops an operation, where the focus is.
pub(crate) struct OpenOperations {
    pub(crate) focus: gpui_kit::FocusHandle,
    pub(crate) close: ClosePopup,
    pub(crate) stop: crate::operations::StopOperation,
}

impl OperationsBar<'_> {
    fn render(self, cx: &App) -> Option<AnyElement> {
        let open = self.open.is_some();
        let indicator = crate::operations::indicator(self.shown, open, cx)?;
        let Some(OpenOperations { focus, close, stop }) = self.open else {
            return Some(indicator);
        };
        let shown = self.shown.to_vec();
        let focusing = focus.clone();
        let popover = Popover::new(SharedString::from("status-popup:operations"))
            .anchor(Anchor::BottomRight)
            .trigger(Trigger {
                element: indicator,
                selected: true,
            })
            .open(true)
            .on_open_change(move |open, window, cx| {
                if !*open {
                    close(window, cx);
                }
            })
            .track_focus(&focusing)
            .content(move |_, _, cx| {
                div()
                    .track_focus(&focus)
                    .child(crate::operations::list(&shown, stop.clone(), cx))
            });
        Some(popover.into_any_element())
    }
}

/// The orders of the items of the core, from the edge of the window.
const ENCODING_ORDER: i32 = 10;
const LINE_BREAKS_ORDER: i32 = 20;
const CARET_ORDER: i32 = 30;

/// What the document of the editor with the focus, or that had it last, says about itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentStatus {
    /// Of the caret of the main selection, from 1, the column in UTF-16 units as the contract counts.
    pub line: u32,
    pub column: u32,
    /// How many characters all selections have together.
    pub selected: usize,
    /// How many carets there are.
    pub carets: usize,
    /// The name of the encoding: `UTF-8`, `UTF-8 BOM`, `UTF-16 LE`, `UTF-16 BE`.
    pub encoding: SharedString,
    /// The name of the line breaks: `LF`, `CRLF`, `CR`.
    pub line_breaks: SharedString,
}

/// Says what the current document is; `None` without one.
pub type DocumentStatusSource = Rc<dyn Fn(&App) -> Option<DocumentStatus>>;

impl DocumentStatus {
    /// `12:5`, `12:5 (23 chars)`, `3 carets`, `3 carets (12 chars)`.
    pub fn caret_text(&self) -> String {
        let place = match self.carets {
            0 | 1 => format!("{}:{}", self.line, self.column),
            carets => t!("status_bar.carets", count = carets).into_owned(),
        };
        match self.selected {
            0 => place,
            1 => t!("status_bar.selected_one", place = place).into_owned(),
            count => t!("status_bar.selected", place = place, count = count).into_owned(),
        }
    }
}

/// One item to draw.
struct Item {
    id: SharedString,
    side: Side,
    order: i32,
    text: SharedString,
    tooltip: Option<SharedString>,
    level: StatusLevel,
    command: Option<SharedString>,
    icon: Option<Icon>,
}

impl Item {
    fn of_plugin(item: &ShownStatusItem) -> Self {
        Self {
            id: status_item_id(&item.id),
            side: item.side,
            order: item.order,
            text: item.text.clone().into(),
            tooltip: item.tooltip.clone().map(Into::into),
            level: item.level,
            command: item.command.clone().map(Into::into),
            icon: item.icon.clone(),
        }
    }

    fn of_core(id: &str, order: i32, text: SharedString, tooltip: SharedString) -> Self {
        Self {
            id: SharedString::new(id),
            side: Side::Right,
            order,
            text,
            tooltip: Some(tooltip),
            level: StatusLevel::Normal,
            command: None,
            icon: None,
        }
    }

    fn render(self, popup: Option<Popup>, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let color = match self.level {
            StatusLevel::Normal | StatusLevel::Busy => theme.muted_foreground,
            StatusLevel::Warning => theme.warning,
            StatusLevel::Error => theme.danger,
        };
        let busy = (self.level == StatusLevel::Busy).then(|| {
            div()
                .id(BUSY_ID)
                .test_support()
                .child(icons::busy().element(cx).xsmall())
        });
        let hover = theme.list_hover;
        let tooltip = self.tooltip.clone();
        let icon = self.icon.as_ref().map(|icon| {
            div()
                .id(STATUS_ICON_ID)
                .test_support()
                .child(icons::icon(icon, cx).xsmall().text_color(color))
        });
        // The item a list is open above closes it when it is pressed, as a click elsewhere does.
        let role = match self.command.is_some() {
            true => Role::Button,
            false => Role::Status,
        };
        let command = self.command.filter(|_| popup.is_none());
        let side = self.side;
        let item = h_flex()
            .id(self.id)
            .test_support()
            .role(role)
            .aria_label(self.text.clone())
            .h_full()
            .px_2()
            .gap_1()
            .text_color(color)
            .children(busy)
            .children(icon)
            .child(self.text)
            .when_some(tooltip, |item, tooltip| {
                item.tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
            })
            .when_some(command, |item, command| {
                item.cursor_pointer()
                    .hover(move |item| item.bg(hover))
                    .on_click(move |_, window, cx| {
                        let action = RunCommand::new(command.clone());
                        window.dispatch_action(action.boxed_clone(), cx);
                    })
            })
            .into_any_element();
        let Some(Popup {
            list,
            close,
            item: id,
        }) = popup
        else {
            return item;
        };
        // Above the item, at its edge of the window.
        let anchor = match side {
            Side::Left => Anchor::BottomLeft,
            Side::Right => Anchor::BottomRight,
        };
        let focus = list.focus_handle(cx);
        Popover::new(SharedString::from(format!("status-popup:{id}")))
            .p_0()
            .anchor(anchor)
            .trigger(Trigger {
                element: item,
                selected: true,
            })
            .open(true)
            .on_open_change(move |open, window, cx| {
                if !*open {
                    close(window, cx);
                }
            })
            .track_focus(&focus)
            .content(move |_, _, _| div().w(pick_lists::ANCHORED_WIDTH).child(list.clone()))
            .into_any_element()
    }
}

/// An item as the trigger of the popover of its list.
#[derive(IntoElement)]
struct Trigger {
    element: AnyElement,
    selected: bool,
}

impl Selectable for Trigger {
    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.selected
    }
}

impl RenderOnce for Trigger {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.element
    }
}

/// The bar: the items of plugins (`shown`) and of the core, on their sides and by their orders.
pub(crate) fn render(
    shown: &[ShownStatusItem],
    document: Option<DocumentStatus>,
    mut popup: Option<Popup>,
    operations: OperationsBar<'_>,
    _: &mut Window,
    cx: &App,
) -> AnyElement {
    let mut items: Vec<Item> = shown.iter().map(Item::of_plugin).collect();
    if let Some(document) = document {
        items.extend([
            Item::of_core(
                CARET_ID,
                CARET_ORDER,
                document.caret_text().into(),
                t!("status_bar.caret_tooltip").into(),
            ),
            Item::of_core(
                LINE_BREAKS_ID,
                LINE_BREAKS_ORDER,
                document.line_breaks.clone(),
                t!("status_bar.line_breaks_tooltip").into(),
            ),
            Item::of_core(
                ENCODING_ID,
                ENCODING_ORDER,
                document.encoding.clone(),
                t!("status_bar.encoding_tooltip").into(),
            ),
        ]);
    }
    // From the edge: the left side from the left, the right one from the right.
    items.sort_by_key(|item| (item.side, item.order));
    let (left, right): (Vec<Item>, Vec<Item>) =
        items.into_iter().partition(|item| item.side == Side::Left);
    let mut render = |item: Item| {
        let is_open = popup
            .as_ref()
            .is_some_and(|popup| status_item_id(&popup.item) == item.id);
        let popup = is_open.then(|| popup.take()).flatten();
        item.render(popup, cx)
    };
    let left: Vec<_> = left.into_iter().map(&mut render).collect();
    // The farthest from the edge first: the indicator of operations, then the items from the last order.
    let indicator = operations.render(cx);
    let right: Vec<_> = indicator
        .into_iter()
        .chain(right.into_iter().rev().map(&mut render))
        .collect();
    let theme = cx.theme();
    h_flex()
        .id(STATUS_BAR_ID)
        .test_support()
        .role(Role::Group)
        .aria_label(t!("status_bar.title").into_owned())
        .flex_none()
        .w_full()
        .h_6()
        .px_1()
        .text_size(crate::look::TEXT_SIZE)
        // On the underlay, without a line above it, as the cards above it (UI-16).
        .bg(theme.status_bar)
        .child(h_flex().h_full().children(left))
        .child(div().flex_1())
        .child(h_flex().h_full().children(right))
        .into_any_element()
}

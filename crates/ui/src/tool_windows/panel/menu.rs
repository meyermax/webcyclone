//! The menu of the right button of a tool window (PL-5, UI-23, docs/decisions/0147): the items that plugins add to the
//! menu of the window (`menus.menu-item`, [`Menu::ToolWindow`]), in their groups with a line between two groups, each
//! with the keys that run its command where the focus is, gray where the command is not available. The right button
//! selects the row under the pointer first, so the command gets that row as any command of the window gets the
//! selected one (`menus.wit`): the menu, its keys and Find Action do the same.

use gpui_kit::{
    Action, AnyElement, App, Context, DismissEvent, ElementId, Entity, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Point, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window,
    anchored,
    base::actions::{Cancel, Confirm, SelectDown, SelectUp},
    component::{ActiveTheme as _, kbd::Kbd, menu::PopupMenu},
    deferred, div,
    prelude::FluentBuilder as _,
    px,
};
use webcyclone_core::{CommandCatalog, api::menus::Menu};

use super::{Content, ToolWindowPanel};
use crate::commands::{self, RunCommand};

/// Element id of the menu of the right button of a tool window, while it is open.
pub const TOOL_WINDOW_MENU_ID: &str = "tool-window-menu";

/// Element id of the keys at the right of an item of the menu of a tool window.
pub const MENU_KEYS_ID: &str = "menu-keys";

/// Element id of an item of the menu of a tool window: the id of its command.
pub fn tool_window_menu_item_id(command: &str) -> ElementId {
    ElementId::Name(format!("tool-window-menu-item:{command}").into())
}

/// A line of the menu as it was made: what a person sees in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuLine {
    /// Between two groups of items.
    Separator,
    Item(ShownItem),
}

/// An item of the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownItem {
    pub command: String,
    pub title: String,
    /// The strongest keys of the command, as Find Action shows them (`⌘C`), if it has any.
    pub keys: Option<String>,
    /// Gray and not pressed otherwise.
    pub is_available: bool,
}

/// The focus of the menu of a tool window that is open in a window.
struct OpenMenuFocus(Option<FocusHandle>);

/// The keys of the menu itself while it has the focus: Escape, Enter and the arrows. The menu is drawn inside its
/// tool window, so the bindings of the keymap for the window — Escape goes to the editor — would come first (UI-23).
pub(crate) fn init(cx: &mut App) {
    cx.intercept_keystrokes(|event, window, cx| {
        let here = window.window_handle().window_id();
        let open = crate::per_window::get::<OpenMenuFocus>(here, cx);
        let Some(focus) = open.and_then(|open| open.0.clone()) else {
            return;
        };
        let keystroke = &event.keystroke;
        if !focus.contains_focused(window, cx) || keystroke.modifiers.modified() {
            return;
        }
        let action: Box<dyn Action> = match keystroke.key.as_str() {
            "escape" => Box::new(Cancel),
            "enter" => Box::new(Confirm { secondary: false }),
            "up" => Box::new(SelectUp),
            "down" => Box::new(SelectDown),
            _ => return,
        };
        window.dispatch_action(action, cx);
        cx.stop_propagation();
    })
    .detach();
}

/// The menu while it is open.
pub(super) struct OpenMenu {
    pub(super) menu: Entity<PopupMenu>,
    pub(super) position: Point<Pixels>,
    pub(super) lines: Vec<MenuLine>,
    _dismissed: Subscription,
}

impl ToolWindowPanel {
    /// The right button on a row of a tree or a list, or on the empty place below the rows (`row` is `None`): the row
    /// is selected, the focus comes into the window, and the menu of the window opens at the pointer. On the empty
    /// place the menu is the one of the row of the root of the project, where the tree has it (decision 41 of
    /// docs/plans/stage-6a.md); elsewhere nothing opens. Without items nothing opens either.
    pub(super) fn open_menu(
        &mut self,
        row_id: Option<&str>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Content::Elements(elements) = &self.content else {
            return;
        };
        let row = match row_id {
            Some(id) => elements.row_of(id),
            None => elements.root_row(),
        };
        let Some(row) = row else {
            return;
        };
        self.act(cx, |elements| elements.select(row));
        window.focus(&self.focus, cx);
        let lines = self.menu_lines(window, cx);
        if lines.is_empty() {
            return;
        }
        let menu = popup(lines.clone(), self.focus.clone(), window, cx);
        let here = window.window_handle().window_id();
        let dismissed = cx.subscribe(&menu, move |this, _, _: &DismissEvent, cx| {
            this.menu = None;
            crate::per_window::insert(here, OpenMenuFocus(None), cx);
            cx.notify();
        });
        self.menu = Some(OpenMenu {
            menu,
            position,
            lines,
            _dismissed: dismissed,
        });
        cx.notify();
    }

    /// The items of the menu for the selected element: the ones of [`CommandCatalog::menu`], a line between two
    /// groups. A command that takes the element is inactive without one, as a button of the title is.
    fn menu_lines(&self, window: &Window, cx: &App) -> Vec<MenuLine> {
        let catalog = CommandCatalog::new(self.calls.clone());
        let context = self.context_keys(cx);
        let menu = Menu::ToolWindow(self.entry.value.id.clone());
        let entries = catalog.menu(&menu, &context, &rust_i18n::locale());
        let mut lines = Vec::new();
        let mut group = None;
        for entry in entries {
            if group.is_some_and(|group| group != entry.group) {
                lines.push(MenuLine::Separator);
            }
            group = Some(entry.group);
            let lacks_element = entry.takes_element && context.element().is_none();
            let keys = commands::shortcut_in(&entry.command, window, cx);
            lines.push(MenuLine::Item(ShownItem {
                keys: keys.map(|keys| shown_keys(&keys)),
                command: entry.command,
                title: entry.title,
                is_available: entry.is_available && !lacks_element,
            }));
        }
        lines
    }

    /// The lines of the menu of the right button while it is open.
    pub fn menu(&self) -> Option<Vec<MenuLine>> {
        self.menu.as_ref().map(|open| open.lines.clone())
    }

    /// The open menu, drawn over everything at the place of the pointer.
    pub(super) fn render_menu(&self) -> Option<AnyElement> {
        let open = self.menu.as_ref()?;
        let menu = div()
            .id(TOOL_WINDOW_MENU_ID)
            .test_support()
            .child(open.menu.clone());
        Some(
            deferred(
                anchored()
                    .position(open.position)
                    .snap_to_window_with_margin(px(8.))
                    .child(menu),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}

/// The menu of `lines`, with the focus, its actions run where `focus` is; its keys are its own while it has the focus
/// ([`init`]). For the menu of a tool window of the core, and for the one a view of a plugin opens
/// (`webcyclone_view_api::elements::open_menu`, UI-24, docs/decisions/0149).
pub(crate) fn popup(
    lines: Vec<MenuLine>,
    focus: FocusHandle,
    window: &mut Window,
    cx: &mut App,
) -> Entity<PopupMenu> {
    let menu = PopupMenu::build(window, cx, move |mut menu, _, _| {
        let mut after_separator = false;
        for line in lines {
            menu = match line {
                MenuLine::Separator => {
                    after_separator = true;
                    menu.separator()
                }
                MenuLine::Item(item) => {
                    let action = RunCommand::new(item.command.clone()).boxed_clone();
                    let disabled = !item.is_available;
                    let line_above = std::mem::take(&mut after_separator);
                    menu.menu_element_with_disabled(action, disabled, move |_, cx| {
                        render_item(&item, line_above, cx)
                    })
                }
            };
        }
        menu.action_context(focus)
    });
    let menu_focus = menu.focus_handle(cx);
    menu_focus.focus(window, cx);
    let here = window.window_handle().window_id();
    crate::per_window::insert(here, OpenMenuFocus(Some(menu_focus)), cx);
    menu
}

/// The menu a view of a plugin opens (UI-24, docs/decisions/0149): its lines with the strongest keys of their commands
/// where the focus is, gray where the view says so or the command is not available there; its actions run where
/// `focus` is, and the element of the command is the one the view puts into the key context there.
pub(crate) fn popup_of_a_view(
    lines: Vec<webcyclone_view_api::elements::MenuLine>,
    focus: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) -> Entity<PopupMenu> {
    use webcyclone_view_api::elements::MenuLine as Line;
    let context = commands::context_keys(window);
    let catalog = commands::catalog_of(window, cx);
    let shown = lines
        .into_iter()
        .map(|line| match line {
            Line::Separator => MenuLine::Separator,
            Line::Item {
                command,
                title,
                available,
            } => {
                let runs = catalog
                    .as_ref()
                    .is_some_and(|catalog| catalog.check(&command, &context).is_ok());
                let keys = commands::shortcut_in(&command, window, cx);
                MenuLine::Item(ShownItem {
                    command: command.to_string(),
                    title: title.to_string(),
                    keys: keys.map(|keys| shown_keys(&keys)),
                    is_available: available && runs,
                })
            }
        })
        .collect();
    let menu = popup(shown, focus.clone(), window, cx);
    let here = window.window_handle().window_id();
    cx.subscribe(&menu, move |_, _: &DismissEvent, cx| {
        crate::per_window::insert(here, OpenMenuFocus(None), cx);
    })
    .detach();
    menu
}

/// The keys as Find Action shows them, one keystroke after another.
pub(crate) fn shown_keys(keys: &webcyclone_core::Keys) -> String {
    let keystrokes = commands::keystrokes(keys);
    let shown: Vec<String> = keystrokes.iter().map(Kbd::format).collect();
    shown.join(" ")
}

/// Element id of the line between two groups of the menu (UI-23).
pub const MENU_GROUP_LINE_ID: &str = "menu-group-line";

/// Where the line of a separator of gpui-kit is, from the top of the text of the item below it: the padding of the item
/// (4 px), the margin of the separator (2 px) and its border of 2 px.
const GROUP_LINE_TOP: Pixels = px(-8.);
/// How far the line goes beyond the text on each side: the padding of the item.
const GROUP_LINE_OUTSIDE: Pixels = px(-8.);

/// The title of an item and its keys at the right. The item says its title and its keys to a reader of the screen.
///
/// The first item of a group draws the line over the separator above it: gpui-kit draws it in the color of the borders
/// of the theme, which is the color of the background of the menu in the dark theme of the reference. The line has the
/// color of the borders of the controls (`InputBorder`, `Component.borderColor` of the reference), seen in both
/// themes.
fn render_item(item: &ShownItem, line_above: bool, cx: &App) -> impl IntoElement + use<> {
    let muted = cx.theme().muted_foreground;
    let line = line_above.then(|| {
        div()
            .id(MENU_GROUP_LINE_ID)
            .test_support()
            .absolute()
            .top(GROUP_LINE_TOP)
            .left(GROUP_LINE_OUTSIDE)
            .right(GROUP_LINE_OUTSIDE)
            .h(px(2.))
            .bg(cx.theme().input)
    });
    let keys = item.keys.clone().map(|keys| {
        div()
            .id(MENU_KEYS_ID)
            .test_support()
            .flex_none()
            .ml_6()
            .text_color(muted)
            .child(SharedString::from(keys))
    });
    let title = SharedString::from(item.title.clone());
    div()
        .id(tool_window_menu_item_id(&item.command))
        .test_support()
        .aria_label(title.clone())
        .when_some(item.keys.clone(), |row, keys| {
            row.aria_description(SharedString::from(keys))
        })
        .relative()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .justify_between()
        .text_size(crate::look::TEXT_SIZE)
        .children(line)
        .child(div().min_w_0().truncate().child(title))
        .children(keys)
}

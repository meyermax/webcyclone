//! The panel of one tool window: asks the plugin for the content, draws it and tells the plugin what
//! the user does (AR-5). Nothing here waits for the plugin (AR-4).

use std::{ops::Range, sync::Arc};

use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, ElementId, EventEmitter, FocusHandle,
    Focusable, FontWeight, HighlightStyle, InteractiveElement as _, IntoElement, KeyBinding,
    KeyDownEvent, ListHorizontalSizingBehavior, MouseButton, MouseUpEvent, ParentElement as _,
    Pixels, Render, Role, ScrollStrategy, SharedString, StatefulInteractiveElement as _,
    Styled as _, StyledText, TestSupportExt as _, UniformListScrollHandle, Window, WindowId,
    base::actions::{
        Confirm, SelectDown, SelectFirst, SelectLast, SelectLeft, SelectPageDown, SelectPageUp,
        SelectRight, SelectUp,
    },
    component::{
        ActiveTheme as _, Disableable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        dock::{BasePanel, Panel, PanelEvent},
        h_flex,
        scroll::ScrollableElement as _,
    },
    div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};
use rust_i18n::t;
use webcyclone_core::{
    Call, Calls, CommandCatalog, ContextKeys, Entry, ErrorCode,
    api::{
        commands::Command,
        errors::ApiError,
        texts::Label,
        tool_windows::{ContentKind, NativeContent, ToolWindow, ToolWindowEvent},
    },
    takes_element,
};
use webcyclone_view_api::{ContentTabs, NativeView};

use super::{
    elements::{Element, Elements, KeptTree, Level, Request, RowView, Texts, UNFOLD_LIMIT},
    load::Load,
    service::Refresh,
};

mod form_view;
pub(crate) mod menu;
mod reading;
mod table_view;

pub use form_view::{FIELD_PROBLEM_ID, FORM_SUBMIT_ID, form_field_id};
pub use menu::{
    MENU_GROUP_LINE_ID, MENU_KEYS_ID, MenuLine, ShownItem, TOOL_WINDOW_MENU_ID,
    tool_window_menu_item_id,
};
pub use reading::{
    ReadCell, ReadColumn, ReadContent, ReadElement, ReadField, ReadFieldKind, ReadForm,
    ReadRefusal, ReadRequest, ReadRow, Reading, Shown, empty_text, icon_name,
};
pub use table_view::{TABLE_HEADER_ID, table_cell_id, table_column_id};

use crate::{
    commands,
    file_statuses::Outside,
    icons, key_contexts,
    native_views::{self, Made},
    plugin::HIDE_ACTIVE_TOOL_WINDOW,
    stripes,
};
use form_view::FormView;
use table_view::TableView;

// The sizes of the rows are the ones of every tool window (UI-14).
use crate::look::{
    CHEVRON_PLACE, CHEVRON_SIZE, CONTENT_TAB_GAP, CONTENT_TAB_HEIGHT, CONTENT_TAB_PADDING,
    CONTENT_TABS_MARGIN, ContentTabLook, ICON_GAP, ICON_SIZE, INDENT, PADDING, PLATE_MARGIN,
    PLATE_RADIUS, ROW_HEIGHT, RowLook, TEXT_SIZE, TITLE_BUTTON,
};

/// Element id of the plate of a row of a tree, a list or a table: what has the color of a selected row and of
/// the row under the pointer (UI-14).
pub const PLATE_ID: &str = "plate";

/// Element id of the icon of a row of a tree or a list, and of the one of a cell of a table.
pub const ROW_ICON_ID: &str = "row-icon";

/// The name of the group of a row: the plate is drawn under the pointer wherever on the row it is.
const ROW_GROUP: &str = "tool-window-row";

/// Element id of the panel of a tool window.
pub fn tool_window_element_id(id: &str) -> ElementId {
    ElementId::Name(format!("tool-window:{id}").into())
}

/// Element id of the title of a tool window (UI-11): the name of the window, the buttons of its actions and the
/// button that minimizes it.
pub fn tool_window_title_id(id: &str) -> ElementId {
    ElementId::Name(format!("tool-window-title:{id}").into())
}

/// Element id of the name of a tool window in its title, a heading for assistive technology.
pub fn tool_window_name_id(id: &str) -> ElementId {
    ElementId::Name(format!("tool-window-name:{id}").into())
}

/// Element id of the button at the end of the title of a tool window that minimizes it (UI-11).
pub fn minimize_button_id(id: &str) -> ElementId {
    ElementId::Name(format!("tool-window-minimize:{id}").into())
}

/// Element id of the tabs of the content of a tool window in its title (UI-25), a tab list for assistive technology.
pub fn content_tabs_id(id: &str) -> ElementId {
    ElementId::Name(format!("tool-window-tabs:{id}").into())
}

/// Element id of the tab `tab` of the content of the tool window `id` in its title (UI-25).
pub fn content_tab_id(id: &str, tab: &str) -> ElementId {
    ElementId::Name(format!("tool-window-tab:{id}:{tab}").into())
}

/// How much faster than the tabs the name of a window gives up its width in a narrow place (UI-25): the name is cut
/// first, the tabs after it, the buttons never.
const NAME_SHRINKS_FIRST: f32 = 1000.;

/// The height of the title of a tool window: the one of the bar of tabs that was there, and of the tabs of the
/// editors, so that the titles at the top are in a line with them.
const TITLE_HEIGHT: Pixels = px(32.);

/// Element id of the buttons in the title of a tool window (`tool-window.actions`).
pub const ACTIONS_ID: &str = "tool-window-actions";

/// Element id of the icon in a button of the title of a tool window, Hide too.
pub const TITLE_ICON_ID: &str = "title-icon";

/// Element id of a button in the title of a tool window: the id of its command.
pub fn tool_window_action_id(command: &str) -> ElementId {
    ElementId::Name(format!("tool-window-action:{command}").into())
}

/// A button of the title (UI-11, UI-14, UI-18): a square of [`TITLE_BUTTON`] that does not shrink in a narrow place,
/// with the icon of [`ICON_SIZE`] in its middle, the size of the icon of a row. The icon is a child of the button, not
/// its icon: gpui-kit draws that one at a size of its own for each size of a button.
fn title_button(id: ElementId, icon: icons::PictureElement) -> Button {
    let icon = div()
        .id(TITLE_ICON_ID)
        .test_support()
        .child(icon.with_size(ICON_SIZE));
    Button::new(id)
        .ghost()
        .size(TITLE_BUTTON)
        .p_0()
        .tab_stop(false)
        .child(icon)
}

/// How much of a row that is cut shows (UI-23).
const CUT_OPACITY: f32 = 0.5;

/// Element id of the mark of a node that is busy, in place of its icon (`tree-node.busy`).
pub const BUSY_ID: &str = "busy";

/// How many rows Page Up and Page Down go before the list is laid out.
const PAGE_BEFORE_LAYOUT: usize = 10;

/// The keys that work inside a tool window, also in a native one: a view that has lists handles the same
/// actions (docs/decisions/0052).
pub(crate) fn init(cx: &mut App) {
    menu::init(cx);
    let context = Some(key_contexts::TOOL_WINDOW);
    cx.bind_keys([
        KeyBinding::new("up", SelectUp, context),
        KeyBinding::new("down", SelectDown, context),
        KeyBinding::new("left", SelectLeft, context),
        KeyBinding::new("right", SelectRight, context),
        KeyBinding::new("enter", Confirm { secondary: false }, context),
        KeyBinding::new("pageup", SelectPageUp, context),
        KeyBinding::new("pagedown", SelectPageDown, context),
        KeyBinding::new("home", SelectFirst, context),
        KeyBinding::new("end", SelectLast, context),
    ]);
}

pub struct ToolWindowPanel {
    entry: Arc<Entry<ToolWindow>>,
    title: SharedString,
    calls: Calls,
    focus: FocusHandle,
    /// It is the window in front of an open place. The content is asked for only then.
    is_displayed: bool,
    content: Content,
    scroll: UniformListScrollHandle,
    /// The plugin selected an element that is to be scrolled into sight once it is shown.
    reveal: bool,
    /// How the selected row was drawn in the last frame, if one was in sight (UI-14).
    drawn_selection: std::cell::Cell<Option<RowLook>>,
    /// The menu of the right button while it is open (UI-23).
    menu: Option<menu::OpenMenu>,
    /// The tab of the content to show once the view is made: the one kept from the last run (UI-25).
    kept_tab: Option<SharedString>,
}

enum Content {
    /// A tree or a list.
    Elements(Box<Elements>),
    Text(Load<Text>),
    /// The rows of a table by pages (PL-9).
    Table(Box<TableView>),
    /// The fields of a form (PL-9).
    Form(Box<FormView>),
    /// A window that a built-in plugin draws (docs/decisions/0052).
    Native(Native),
}

/// The view of a native window: made in the main thread when the window is shown the first time.
enum Native {
    NotShown,
    /// The build has no view for it (AR-1), or the factory panicked (REL-1).
    Missing(Made),
    View {
        view: NativeView,
        window: WindowId,
    },
}

#[derive(Clone, Copy)]
enum Page {
    Up,
    Down,
    First,
    Last,
}

/// The text of a window by lines: only the visible ones are drawn.
#[derive(Default)]
struct Text {
    lines: Vec<SharedString>,
    longest: usize,
}

impl Text {
    fn new(text: &str) -> Self {
        let lines: Vec<SharedString> = text.lines().map(SharedString::new).collect();
        let longest = lines.iter().enumerate().max_by_key(|(_, line)| line.len());
        let longest = longest.map_or(0, |(index, _)| index);
        Self { lines, longest }
    }
}

impl ToolWindowPanel {
    pub(crate) fn new(entry: Arc<Entry<ToolWindow>>, calls: Calls, cx: &mut Context<Self>) -> Self {
        let locale = rust_i18n::locale();
        let text = |key: &str| calls.registry().text(entry.plugin.as_str(), key, &locale);
        let title = text(&entry.value.title_key);
        let content = match &entry.value.content {
            ContentKind::Tree | ContentKind::List => Content::Elements(Box::new(Elements::new())),
            ContentKind::Text => Content::Text(Load::default()),
            ContentKind::Table(table) => Content::Table(Box::new(TableView::new(table, text))),
            ContentKind::Form => Content::Form(Box::default()),
            ContentKind::Native(_) => Content::Native(Native::NotShown),
        };
        // Its commands and its keys go with the view.
        cx.on_release(|this, cx| {
            if let Content::Native(Native::View { view, window }) = &this.content {
                native_views::forget(*window, view.view().entity_id(), cx);
            }
        })
        .detach();
        Self {
            entry,
            title: title.into(),
            calls,
            focus: cx.focus_handle(),
            is_displayed: false,
            content,
            scroll: UniformListScrollHandle::new(),
            reveal: false,
            drawn_selection: std::cell::Cell::new(None),
            menu: None,
            kept_tab: None,
        }
    }

    pub(crate) fn tool_window(&self) -> &ToolWindow {
        &self.entry.value
    }

    /// In the language of the interface.
    pub(crate) fn title(&self) -> SharedString {
        self.title.clone()
    }

    /// How many rows the content has, the ones out of view too.
    pub fn row_count(&self) -> usize {
        match &self.content {
            Content::Elements(elements) => elements.row_count(),
            Content::Text(load) => load.ready().map_or(0, |text| text.lines.len()),
            Content::Table(view) => view.table.row_count(),
            Content::Form(view) => view.load.ready().map_or(0, |form| form.fields.len()),
            Content::Native(_) => 0,
        }
    }

    /// There is something of the plugin to show: neither a place for an answer nor an error.
    pub(crate) fn has_content(&self) -> bool {
        match &self.content {
            Content::Elements(elements) => elements.has_content(),
            Content::Text(load) => load.ready().is_some(),
            Content::Table(view) => view.table.has_content(),
            Content::Form(view) => view.load.ready().is_some(),
            Content::Native(native) => matches!(native, Native::View { .. }),
        }
    }

    /// The view a built-in plugin draws in the window, once it is made.
    pub fn native_view(&self) -> Option<&NativeView> {
        match &self.content {
            Content::Native(Native::View { view, .. }) => Some(view),
            _ => None,
        }
    }

    /// The window is about to be shown: a native one makes its view now, in the main thread, unless it has
    /// it (AR-4: the factory does not wait). Whoever gives the window the focus does it after this (`MainWindow`
    /// shows a window so), so the focus goes into the view and its tab (`Focusable`), never to the panel first.
    pub(crate) fn prepare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Content::Native(native) = &self.content else {
            return;
        };
        if matches!(native, Native::View { .. }) {
            return;
        }
        let takes_keys = match &self.entry.value.content {
            ContentKind::Native(NativeContent { key_context }) => key_context.as_deref(),
            _ => None,
        };
        let registry = self.calls.registry();
        let made = native_views::make(
            &self.entry.value.id,
            self.entry.plugin.as_str(),
            "",
            takes_keys,
            registry,
            window,
            cx,
        );
        self.content = Content::Native(match made {
            Made::View(view) => {
                // The tab kept from the last run, before the view is drawn (UI-25).
                if let Some(tab) = self.kept_tab.take() {
                    let _ = view.select_tab(&tab, window, cx);
                }
                let here = window.window_handle().window_id();
                Native::View { view, window: here }
            }
            missing => Native::Missing(missing),
        });
        cx.notify();
    }

    /// The tabs of the content that the view of the window has in the title, and the one it shows (UI-25,
    /// docs/decisions/0150); `None` for a window without them.
    pub fn content_tabs(&self, cx: &App) -> Option<ContentTabs> {
        self.native_view()?.content_tabs(cx)
    }

    /// The id of the tab of the content that is shown: what the conditions of commands see as `tool-window-tab`.
    fn shown_tab(&self, cx: &App) -> Option<SharedString> {
        self.content_tabs(cx).map(|tabs| tabs.selected)
    }

    /// Shows the tab `id` of the content: a click on it, a command, the tab kept from the last run. Before the view
    /// is made the panel keeps it for the view. The view moves the focus into the tab if it was in the window
    /// (`NativeView::tabs`): it knows where in the tab the focus was.
    pub(crate) fn select_tab(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.native_view() else {
            if matches!(self.content, Content::Native(Native::NotShown)) {
                self.kept_tab = Some(SharedString::new(id));
            }
            return;
        };
        // A view that panicked says so as its commands do; the tab it shows stays.
        let _ = view.select_tab(id, window, cx);
        cx.notify();
    }

    /// Shows the next tab of the content, or the previous one, round from the last to the first (UI-25).
    pub(crate) fn step_tab(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tabs) = self.content_tabs(cx) else {
            return;
        };
        let Some(now) = tabs.selected_index() else {
            return;
        };
        let next = step(now, tabs.tabs.len(), by);
        if next != now {
            let id = tabs.tabs[next].id.clone();
            self.select_tab(&id, window, cx);
        }
    }

    /// The tab of the content to keep for the next run (UI-25): `None` when it is the first one, which the window
    /// shows by itself.
    pub(crate) fn kept_tab(&self, cx: &App) -> Option<String> {
        let Some(tabs) = self.content_tabs(cx) else {
            return self.kept_tab.as_ref().map(ToString::to_string);
        };
        let first = tabs.tabs.first().map(|tab| &tab.id);
        (first != Some(&tabs.selected)).then(|| tabs.selected.to_string())
    }

    /// The plugin says that the content changed.
    pub(crate) fn refresh(&mut self, refresh: &Refresh, cx: &mut Context<Self>) {
        match (&mut self.content, refresh) {
            (Content::Elements(elements), Refresh::Window) => elements.refresh(),
            (Content::Elements(elements), Refresh::Nodes(ids)) => elements.refresh_nodes(ids),
            (Content::Text(load), Refresh::Window | Refresh::Nodes(_)) => load.refresh(),
            // Only a tree has parents (`tool-windows.wrong-content`).
            (Content::Table(view), _) => view.table.refresh(),
            (Content::Form(view), _) => view.load.refresh(),
            // The service refuses it (`tool-windows.wrong-content`).
            (Content::Native(_), _) => {}
        }
        self.changed(cx);
    }

    /// Expand Selected of a tree (UI-13, `ui.expand-selected`): the selected node and what is below it, at most
    /// `UNFOLD_LIMIT` elements below it.
    pub(crate) fn unfold_selected(&mut self, cx: &mut Context<Self>) {
        self.act(cx, |elements| elements.unfold_selected(UNFOLD_LIMIT));
    }

    /// Collapse All of a tree (UI-13, `ui.collapse-all`).
    pub(crate) fn collapse_all(&mut self, cx: &mut Context<Self>) {
        self.act(cx, Elements::collapse_all);
    }

    /// How the tree of the window is now, for the next run (REL-3); `None` for a window that is not a tree or a tree
    /// as it starts.
    pub(crate) fn kept_tree(&self) -> Option<KeptTree> {
        let Content::Elements(elements) = &self.content else {
            return None;
        };
        if self.entry.value.content != ContentKind::Tree {
            return None;
        }
        Some(elements.kept(KEPT_NODES)).filter(|kept| !kept.is_empty())
    }

    /// Puts the tree back as it was left (REL-3): its levels expand and its selection comes back as they come.
    pub(crate) fn restore_tree(&mut self, kept: &KeptTree, cx: &mut Context<Self>) {
        let Content::Elements(elements) = &mut self.content else {
            return;
        };
        if self.entry.value.content != ContentKind::Tree {
            return;
        }
        elements.restore(kept);
        // The selected row is scrolled into sight when it comes.
        self.reveal |= kept.selected.is_some();
        self.changed(cx);
        cx.notify();
    }

    /// The plugin selects an element (`tool-windows.select`): now or when it is shown.
    pub(crate) fn select(&mut self, id: &str, cx: &mut Context<Self>) {
        match &mut self.content {
            Content::Elements(elements) => {
                elements.select_id(id);
                self.reveal = true;
            }
            // A row of a table is selected when its page comes.
            Content::Table(view) => view.table.select_id(id),
            Content::Text(_) | Content::Form(_) | Content::Native(_) => {}
        }
        self.changed(cx);
    }

    /// Asks for what has to be shown and is not there.
    fn changed(&mut self, cx: &mut Context<Self>) {
        match &mut self.content {
            Content::Elements(elements) => {
                if self.reveal
                    && let Some(row) = elements.selected_row()
                {
                    self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
                    // The row may move when the levels above come again.
                    self.reveal = !elements.is_selection_fresh();
                }
                if elements.take_unfold_stopped() {
                    cx.emit(UnfoldStopped);
                }
                let garbage = elements.take_garbage();
                if !garbage.is_empty() {
                    cx.background_spawn(async move { drop(garbage) }).detach();
                }
                if self.is_displayed {
                    for request in elements.take_requests() {
                        self.request_level(request, cx);
                    }
                }
            }
            Content::Text(load) => {
                if self.is_displayed && (load.is_missing() || load.is_outdated()) {
                    load.ask();
                    self.request_text(cx);
                }
            }
            Content::Table(view) => {
                if let Some(row) = view.table.take_reveal() {
                    self.scroll
                        .scroll_to_item(row as usize, ScrollStrategy::Nearest);
                }
                self.request_pages(cx);
            }
            Content::Form(view) => {
                if self.is_displayed && (view.load.is_missing() || view.load.is_outdated()) {
                    view.load.ask();
                    self.request_form(cx);
                }
            }
            Content::Native(_) => {}
        }
        cx.notify();
    }

    fn request_level(&self, request: Request, cx: &mut Context<Self>) {
        let window = &self.entry.value.id;
        let texts = self.texts();
        match self.entry.value.content {
            ContentKind::List => {
                let call = self.calls.list_items(window);
                let prepare = move |items| Level::of_items(items, &texts);
                self.receive(call, prepare, cx, move |this, level| {
                    this.level_loaded(request, level);
                });
            }
            ContentKind::Tree
            | ContentKind::Text
            | ContentKind::Native(_)
            | ContentKind::Table(_)
            | ContentKind::Form => {
                let call = self.calls.tree_children(window, request.parent.as_deref());
                let prepare = move |nodes| Level::of_nodes(nodes, &texts);
                self.receive(call, prepare, cx, move |this, level| {
                    this.level_loaded(request, level);
                });
            }
        }
    }

    /// What the labels of the plugin say in the language of the interface (QA-4).
    fn texts(&self) -> Box<Texts> {
        texts_of(self.calls.registry(), self.entry.plugin.as_str())
    }

    fn request_text(&self, cx: &mut Context<Self>) {
        let call = self.calls.text(&self.entry.value.id);
        let prepare = |text: String| Text::new(&text);
        self.receive(call, prepare, cx, |this, text| {
            if let Content::Text(load) = &mut this.content {
                load.answer(text);
            }
        });
    }

    fn level_loaded(&mut self, request: Request, level: Result<Level, SharedString>) {
        if let Content::Elements(elements) = &mut self.content {
            elements.loaded(request, level);
        }
    }

    /// Takes the answer of the plugin when it comes; `prepare` runs off the main thread.
    fn receive<T: Send + 'static, P: Send + 'static>(
        &self,
        call: Result<Call<T>, ApiError>,
        prepare: impl FnOnce(T) -> P + Send + 'static,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Result<P, SharedString>) + 'static,
    ) {
        let answer = cx.background_spawn(async move { call?.await.map(prepare) });
        cx.spawn(async move |this, cx| {
            let answer = answer.await.map_err(|error| failure(&error));
            // The window may be gone.
            let _ = this.update(cx, |this, cx| {
                done(this, answer);
                this.changed(cx);
            });
        })
        .detach();
    }

    /// Does something with the elements and tells the plugin about it.
    fn act(
        &mut self,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Elements) -> Option<ToolWindowEvent>,
    ) {
        let Content::Elements(elements) = &mut self.content else {
            return;
        };
        if let Some(event) = act(elements) {
            if let ToolWindowEvent::Selected(_) = event {
                // The user chose another one.
                self.reveal = false;
            }
            if let ToolWindowEvent::Selected(_) = event
                && let Some(row) = elements.selected_row()
            {
                self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
            }
            self.send(event);
        }
        self.changed(cx);
    }

    /// The error, if there is one, is in the statistics of the plugin.
    fn send(&self, event: ToolWindowEvent) {
        // A selection, Enter, a double click or a check box: a person did it in the window of the plugin, and the
        // plugin may ask them now. What the plugin selects itself (`tool-windows.select`) tells it nothing; an
        // element that opens or closes is not something to answer (docs/decisions/0084, 0087).
        let by_person = matches!(
            event,
            ToolWindowEvent::Activated(_)
                | ToolWindowEvent::Checked(_)
                | ToolWindowEvent::Selected(_)
        );
        let window = &self.entry.value.id;
        let sent = match by_person {
            true => self.calls.tool_window_event_by_person(window, event),
            false => self.calls.tool_window_event(window, event),
        };
        if let Ok(call) = sent {
            call.detach();
        }
    }

    /// Enter or a double click: the plugin decides what it means, an expandable element is expanded or
    /// collapsed too.
    fn activate(&mut self, row: usize, cx: &mut Context<Self>) {
        let Content::Elements(elements) = &self.content else {
            return;
        };
        let Some(element) = elements.element_at(row) else {
            return;
        };
        self.send(ToolWindowEvent::Activated(element.id.to_string()));
        if element.expandable {
            self.act(cx, |elements| elements.toggle(row));
        }
    }

    fn on_confirm(&mut self, _: &Confirm, _: &mut Window, cx: &mut Context<Self>) {
        match &self.content {
            Content::Elements(elements) => {
                if let Some(row) = elements.selected_row() {
                    self.activate(row, cx);
                }
            }
            Content::Table(view) => {
                if let Some(event) = view.table.activate_selected() {
                    self.send(event);
                }
            }
            // Enter in a field of a form is its own (`InputEvent::PressEnter`).
            Content::Text(_) | Content::Form(_) | Content::Native(_) => {}
        }
    }

    /// Space checks or clears the check box of the selected element or row. Whether it did.
    fn toggle_check(&mut self, cx: &mut Context<Self>) -> bool {
        let event = match &mut self.content {
            Content::Elements(elements) => elements.toggle_selected_check(),
            Content::Table(view) => view.table.toggle_selected(),
            Content::Text(_) | Content::Form(_) | Content::Native(_) => None,
        };
        let Some(event) = event else {
            return false;
        };
        self.send(event);
        cx.notify();
        true
    }

    fn on_check_click(&mut self, id: &str, cx: &mut Context<Self>) {
        // A click on a check box selects its element, as a click on the element does.
        self.act(cx, |elements| elements.select(elements.row_of(id)?));
        self.act(cx, |elements| elements.toggle_check(elements.row_of(id)?));
    }

    /// The rows may have changed since they were drawn, so the element is found by its id.
    fn on_click(&mut self, id: &str, event: &ClickEvent, cx: &mut Context<Self>) {
        let Content::Elements(elements) = &self.content else {
            return;
        };
        let Some(row) = elements.row_of(id) else {
            return;
        };
        self.act(cx, |elements| elements.select(row));
        if event.click_count() == 2 {
            self.activate(row, cx);
        }
    }

    fn on_chevron_click(&mut self, id: &str, cx: &mut Context<Self>) {
        self.act(cx, |elements| {
            let row = elements.row_of(id)?;
            elements.toggle(row)
        });
    }

    /// Page Up, Page Down, Home and End: a tree or a list moves its selection by the rows in sight, less one
    /// that stays, or to its first or last element; a text scrolls as much. A native view handles the actions
    /// itself, if it wants them.
    fn page(&mut self, page: Page, cx: &mut Context<Self>) {
        let rows = self.row_count();
        let in_sight = self.rows_in_sight(rows) as isize;
        match &self.content {
            Content::Elements(_) => self.act(cx, |elements| match page {
                Page::Up => elements.select_by(-in_sight),
                Page::Down => elements.select_by(in_sight),
                Page::First => elements.select_first(),
                Page::Last => elements.select_last(),
            }),
            Content::Table(_) => self.act_table(cx, |table| match page {
                Page::Up => table.select_by(-(in_sight as i64)),
                Page::Down => table.select_by(in_sight as i64),
                Page::First => table.select_first(),
                Page::Last => table.select_last(),
            }),
            Content::Text(_) if rows > 0 => {
                let top = self.top_row(rows);
                let (row, strategy) = match page {
                    Page::Up => (top.saturating_sub_signed(in_sight), ScrollStrategy::Top),
                    Page::Down => (top.saturating_add_signed(in_sight), ScrollStrategy::Top),
                    Page::First => (0, ScrollStrategy::Top),
                    Page::Last => (rows, ScrollStrategy::Bottom),
                };
                // Strict: the row goes to the top also when it is in sight already.
                self.scroll
                    .scroll_to_item_strict(row.min(rows - 1), strategy);
                cx.notify();
            }
            Content::Text(_) | Content::Form(_) | Content::Native(_) => {}
        }
    }

    /// The row at the top of the list, or the one it is about to scroll to.
    fn top_row(&self, rows: usize) -> usize {
        let state = self.scroll.0.borrow();
        if let Some(deferred) = &state.deferred_scroll_to_item {
            return deferred.item_index;
        }
        let Some(size) = state.last_item_size.filter(|_| rows > 0) else {
            return 0;
        };
        let row = size.contents.height / rows as f32;
        let scrolled = -state.base_handle.offset().y;
        (scrolled / row).max(0.).floor() as usize
    }

    /// How many rows a page goes: the rows the list shows, less one, at least one.
    fn rows_in_sight(&self, rows: usize) -> usize {
        let size = self.scroll.0.borrow().last_item_size;
        let shown = size.filter(|_| rows > 0).map(|size| {
            let row = size.contents.height / rows as f32;
            (size.item.height / row).floor() as usize
        });
        shown.unwrap_or(PAGE_BEFORE_LAYOUT).saturating_sub(1).max(1)
    }

    /// The id of the selected node or list item that is shown: a command with the parameter `element` gets it,
    /// run by its keys, by a button of the window or from Find Action (`menus.wit`).
    pub fn selected_element(&self) -> Option<SharedString> {
        match &self.content {
            Content::Elements(elements) => elements.selected_element().cloned(),
            Content::Table(view) => view.table.selected_id().cloned(),
            Content::Text(_) | Content::Form(_) | Content::Native(_) => None,
        }
    }

    /// What the selected node is in the project, when it has a path (UI-23, [`key_contexts::PROJECT_ELEMENT`]).
    fn selected_kind(&self) -> Option<key_contexts::ProjectElement> {
        match &self.content {
            Content::Elements(elements) => elements.selected_kind(),
            _ => None,
        }
    }

    /// What the conditions of commands see in the window as if the focus was in it: a button of its title
    /// runs its command so, wherever the focus is.
    pub fn context_keys(&self, cx: &App) -> ContextKeys {
        let element = self.selected_element();
        let window = key_contexts::tool_window_with(
            &self.entry.value,
            element.as_deref(),
            self.selected_kind(),
            self.shown_tab(cx).as_deref(),
        );
        let mut main_window = gpui_kit::KeyContext::default();
        main_window.add(key_contexts::MAIN_WINDOW);
        commands::context_of(&[main_window, window])
    }

    /// The buttons of the title (`tool-window.actions`), drawn by the core (AR-5). A command that is not in the
    /// registry has none; one that is not available in the window, or that takes the selected element when
    /// nothing is selected, is inactive. A click runs it as its keys do there, and the focus goes to the window.
    fn render_actions(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let actions = &self.entry.value.actions;
        if actions.is_empty() {
            return None;
        }
        let registry = self.calls.registry();
        let catalog = CommandCatalog::new(self.calls.clone());
        let context = self.context_keys(cx);
        let locale = rust_i18n::locale();
        let buttons = actions.iter().filter_map(|action| {
            let command = registry.find::<Command>(&action.command)?;
            let title = registry.text(command.plugin.as_str(), &command.value.title_key, &locale);
            let lacks_element = takes_element(&command.value) && context.element().is_none();
            let available = catalog.check(&action.command, &context).is_ok() && !lacks_element;
            let id = action.command.clone();
            // The tooltip has the shortcut too, as the button of the stripe and Hide (UI-13).
            let shortcut = commands::shortcut_in(&id, window, cx);
            let tooltip = stripes::tooltip_text(&title, shortcut.as_ref());
            let panel = cx.entity().downgrade();
            let button = title_button(tool_window_action_id(&id), icons::icon(&action.icon, cx))
                .accessibility_label(title.clone())
                .tooltip(tooltip)
                .disabled(!available)
                .on_click(move |_, window, cx| {
                    let Some(panel) = panel.upgrade() else {
                        return;
                    };
                    let (context, focus) = {
                        let panel = panel.read(cx);
                        (panel.context_keys(cx), panel.focus_handle(cx))
                    };
                    window.focus(&focus, cx);
                    commands::run(&id, &context, window, cx);
                });
            Some(button)
        });
        let buttons: Vec<_> = buttons.collect();
        Some(
            h_flex()
                .id(ACTIONS_ID)
                .test_support()
                .role(Role::Toolbar)
                .aria_label(self.title.clone())
                .flex_none()
                .h_full()
                .px_1()
                .gap_0p5()
                .children(buttons)
                .into_any_element(),
        )
    }

    /// The title of the window above it while it is in front of its place (UI-11): its name, cut when the place is
    /// narrow, the tabs of its content if its view has them (UI-25), the buttons of its actions and last the button
    /// that minimizes it. The other windows of the place are the buttons at the edge of the main window, so there are
    /// no tabs of windows here. In a narrow place the name is cut first, then the tabs are; the buttons stay whole.
    pub(crate) fn render_title(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let id = &self.entry.value.id;
        // The name is not said twice: where the first tab has it, as Commit of the window Commit (UI-27,
        // docs/decisions/0153), the tabs stand alone; their list is named by it for assistive technology.
        let repeated = self.content_tabs(cx).is_some_and(|tabs| {
            tabs.tabs
                .first()
                .is_some_and(|first| first.label == self.title)
        });
        let tabs = self.render_content_tabs(cx);
        let name = (!repeated).then(|| {
            div()
                .id(tool_window_name_id(id))
                .test_support()
                .role(Role::Heading)
                .aria_label(self.title.clone())
                .min_w_0()
                .truncate()
                .text_size(TEXT_SIZE)
                .font_weight(FontWeight::SEMIBOLD)
                .child(self.title.clone())
        });
        // Without tabs the name takes the rest of the title, as before the tabs; with them it gives up its width
        // before the tabs do, and the rest is empty.
        let name = name.map(|name| match tabs.is_some() {
            false => name.flex_1(),
            true => name.flex_initial().map(|mut name| {
                name.style().flex_shrink = Some(NAME_SHRINKS_FIRST);
                name
            }),
        });
        let theme = cx.theme();
        let (background, border) = (theme.tab_bar, theme.border);
        let rest = tabs.is_some().then(|| div().flex_1().min_w_0());
        h_flex()
            .id(tool_window_title_id(id))
            .test_support()
            .flex_none()
            .w_full()
            .h(TITLE_HEIGHT)
            .pl_2()
            .pr_1()
            .gap_1()
            .bg(background)
            .border_b_1()
            .border_color(border)
            .children(name)
            .children(tabs)
            .children(rest)
            .children(self.render_actions(window, cx))
            .child(self.render_minimize(window, cx))
            .into_any_element()
    }

    /// The tabs of the content in the title (UI-25, docs/decisions/0150): a tab list for assistive technology with a tab
    /// for each, the shown one selected. A click shows the tab and gives the focus to the window. Where the place is too
    /// narrow for them, the ones that do not fit are cut, and the buttons after them stay.
    fn render_content_tabs(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tabs = self.content_tabs(cx)?;
        let window_id = &self.entry.value.id;
        let shown = tabs.selected.clone();
        let tabs = tabs.tabs.into_iter().map(|tab| {
            let look = ContentTabLook::of(tab.id == shown);
            let hovered = crate::look::hovered_row(cx);
            let id = tab.id.clone();
            div()
                .id(content_tab_id(window_id, &tab.id))
                .test_support()
                .role(Role::Tab)
                .aria_label(tab.label.clone())
                .aria_selected(look == ContentTabLook::Shown)
                .flex_none()
                .h(CONTENT_TAB_HEIGHT)
                .px(CONTENT_TAB_PADDING)
                .flex()
                .items_center()
                .rounded(PLATE_RADIUS)
                .text_size(TEXT_SIZE)
                .text_color(look.foreground(cx))
                .whitespace_nowrap()
                .map(|tab| match look.background(cx) {
                    Some(plate) => tab.bg(plate),
                    None => tab.hover(move |style| style.bg(hovered)),
                })
                // The press gives the window the focus already (the dock); the tab moves it into itself.
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.select_tab(&id, window, cx);
                }))
                .child(tab.label)
        });
        let tabs: Vec<_> = tabs.collect();
        Some(
            h_flex()
                .id(content_tabs_id(window_id))
                .test_support()
                .role(Role::TabList)
                .aria_label(self.title.clone())
                .flex_initial()
                // Clipped, it may be narrower than its tabs.
                .overflow_hidden()
                .ml(CONTENT_TABS_MARGIN)
                .gap(CONTENT_TAB_GAP)
                .children(tabs)
                .into_any_element(),
        )
    }

    /// The button that minimizes the window: it makes the window the active one and runs
    /// `ui.hide-active-tool-window`, as its keys would there (UI-4). The place closes, and the focus goes to the
    /// editor; the button at the edge shows the window again as it was.
    fn render_minimize(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let label = t!("tool_windows.hide");
        let shortcut = commands::shortcut_in(HIDE_ACTIVE_TOOL_WINDOW, window, cx);
        let tooltip = stripes::tooltip_text(&label, shortcut.as_ref());
        let panel = cx.entity().downgrade();
        let icon = icons::hide().element(cx);
        title_button(minimize_button_id(&self.entry.value.id), icon)
            .flex_none()
            .accessibility_label(SharedString::from(label))
            .tooltip(tooltip)
            .on_click(move |_, window, cx| {
                let Some(panel) = panel.upgrade() else {
                    return;
                };
                let (context, focus) = {
                    let panel = panel.read(cx);
                    (panel.context_keys(cx), panel.focus_handle(cx))
                };
                window.focus(&focus, cx);
                commands::run(HIDE_ACTIVE_TOOL_WINDOW, &context, window, cx);
            })
            .into_any_element()
    }

    fn render_elements(&self, elements: &Elements, cx: &mut Context<Self>) -> AnyElement {
        match (elements.row_count(), elements.row(0)) {
            (1, Some(RowView::Loading { .. })) => return loading(cx),
            (1, Some(RowView::Failed { reason, .. })) => return failed(reason.clone(), cx),
            (1, Some(RowView::Empty)) => return empty(cx),
            _ => {}
        }
        let is_tree = self.entry.value.content == ContentKind::Tree;
        let rows = cx.processor(|this, rows: Range<usize>, window, cx| {
            let Content::Elements(elements) = &this.content else {
                return Vec::new();
            };
            // One snapshot for the rows of a frame (GIT-1).
            let statuses = crate::file_statuses::of_window(window, cx);
            let has_focus = this.focus_handle(cx).contains_focused(window, cx);
            this.drawn_selection.set(None);
            let cut = crate::tool_windows::cut_path(window, cx);
            let rows = rows.filter_map(|row| {
                this.render_row(
                    elements,
                    row,
                    statuses.as_deref(),
                    has_focus,
                    cut.as_deref(),
                    cx,
                )
            });
            rows.collect()
        });
        div()
            .id("elements")
            .size_full()
            .role(if is_tree { Role::Tree } else { Role::List })
            // Below the rows: the menu of the root of the project, if the tree has it (UI-23).
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, event: &MouseUpEvent, window, cx| {
                    this.open_menu(None, event.position, window, cx);
                }),
            )
            .child(
                uniform_list("rows", elements.row_count(), rows)
                    .track_scroll(&self.scroll)
                    .size_full(),
            )
            .vertical_scrollbar(&self.scroll)
            .into_any_element()
    }

    fn render_row(
        &self,
        elements: &Elements,
        row: usize,
        statuses: Option<&webcyclone_core::Statuses>,
        has_focus: bool,
        cut: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let is_tree = self.entry.value.content == ContentKind::Tree;
        let theme = cx.theme();
        // The row across the window, the plate in it with a margin on each side (UI-14).
        let base = || {
            div()
                .id(row)
                .test_support()
                .group(ROW_GROUP)
                .h(ROW_HEIGHT)
                .w_full()
                .flex()
                .px(PLATE_MARGIN)
        };
        let plate = |depth: usize| {
            div()
                .id(PLATE_ID)
                .test_support()
                .size_full()
                .min_w_0()
                .flex()
                .items_center()
                .rounded(PLATE_RADIUS)
                .pl(PADDING + INDENT * depth as f32)
                .pr(PADDING)
        };
        Some(
            match elements.row(row)? {
                RowView::Element {
                    element,
                    depth,
                    expanded,
                    selected,
                } => {
                    let id = element.id.clone();
                    let chevron = element.expandable.then(|| {
                        let id = id.clone();
                        // The arrow of the reference (UI-18).
                        let icon = icons::chevron(expanded).element(cx);
                        div()
                            .id("chevron")
                            .test_support()
                            .child(icon.with_size(CHEVRON_SIZE))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.on_chevron_click(&id, cx);
                            }))
                    });
                    let state = crate::file_statuses::state(statuses, element.path.as_deref());
                    let is_cut = cut.is_some_and(|cut| element.path.as_deref() == Some(cut));
                    // UI-19: what is not of the project itself has a background of its own.
                    let outside = crate::file_statuses::outside(
                        statuses,
                        element.path.as_deref(),
                        element.expandable,
                    );
                    let look = RowLook::of(selected, has_focus);
                    if selected {
                        self.drawn_selection.set(Some(look));
                    }
                    let background = look.background(cx);
                    let hovered = crate::look::hovered_row(cx);
                    let plate = plate(depth)
                        .when_some(background, |plate, background| plate.bg(background))
                        .when(!selected, |plate| {
                            plate.group_hover(ROW_GROUP, move |plate| plate.bg(hovered))
                        })
                        .when(is_tree, |plate| {
                            let place = div()
                                .w(CHEVRON_PLACE)
                                .flex_none()
                                .flex()
                                .items_center()
                                .children(chevron);
                            plate.child(place)
                        })
                        // A check box before the icon (`tree-node.check`).
                        .when_some(element.check, |plate, checked| {
                            let id = id.clone();
                            plate.child(
                                div().flex_none().mr(ICON_GAP).child(
                                    Checkbox::new("check")
                                        .checked(checked)
                                        .small()
                                        .tab_stop(false)
                                        .accessibility_label(element.label.clone())
                                        .on_click(cx.listener(move |this, _: &bool, _, cx| {
                                            this.on_check_click(&id, cx);
                                        })),
                                ),
                            )
                        })
                        // Busy: the mark in place of the icon (`tree-node.busy`).
                        .when(element.busy, |plate| {
                            let mark = icons::busy().element(cx).with_size(ICON_SIZE);
                            plate.child(
                                div()
                                    .id(BUSY_ID)
                                    .test_support()
                                    .flex_none()
                                    .mr(ICON_GAP)
                                    .child(mark),
                            )
                        })
                        .when(!element.busy, |plate| {
                            plate.children(element.icon.as_ref().map(|icon| {
                                let icon = icons::icon(icon, cx).with_size(ICON_SIZE);
                                div()
                                    .id(ROW_ICON_ID)
                                    .test_support()
                                    .flex_none()
                                    .mr(ICON_GAP)
                                    .child(icon)
                            }))
                        })
                        // The label keeps its width up to the whole row, the gray text gets what is left
                        // (the name of a package before its path).
                        .child(
                            div()
                                .flex_shrink_0()
                                .max_w_full()
                                .truncate()
                                // The color of its status in version control (GIT-1).
                                .when_some(state, |label, state| {
                                    label.text_color(crate::vcs_color(state, cx))
                                })
                                // The node of the root of the project (UI-13): its path is the empty one.
                                .when(element.path.as_deref() == Some(""), |label| {
                                    label.font_weight(FontWeight::BOLD)
                                })
                                .child(label(element, cx)),
                        )
                        .when(outside == Some(Outside::LibraryRoot), |plate| {
                            let words = SharedString::from(t!("tool_windows.library_root"));
                            plate.child(
                                div()
                                    .id(LIBRARY_ROOT_ID)
                                    .test_support()
                                    .aria_label(words.clone())
                                    .flex_none()
                                    .ml_2()
                                    .text_color(theme.muted_foreground)
                                    .child(words),
                            )
                        })
                        .children(element.detail.clone().map(|detail| {
                            div()
                                .id(DETAIL_ID)
                                .test_support()
                                .aria_label(detail.clone())
                                .min_w_0()
                                .max_w(px(320.))
                                .ml_2()
                                .truncate()
                                .text_color(theme.muted_foreground)
                                .child(detail)
                        }));
                    base()
                        .role(if is_tree {
                            Role::TreeItem
                        } else {
                            Role::ListItem
                        })
                        .aria_label(element.label.clone())
                        // What the color and the mark say, for whoever does not see them (GIT-1).
                        .when_some(
                            description(state, element.busy, outside, is_cut),
                            |row, description| row.aria_description(description),
                        )
                        // Cut and not pasted yet (UI-23): muted until Paste moves it.
                        .when(is_cut, |row| row.opacity(CUT_OPACITY))
                        .aria_selected(selected)
                        .when(element.expandable, |row| row.aria_expanded(expanded))
                        // Under the plate, across the row (UI-19).
                        .when(outside.is_some(), |row| {
                            let background = crate::file_statuses::outside_background(cx);
                            row.relative().child(
                                div()
                                    .id(OUTSIDE_ID)
                                    .test_support()
                                    .absolute()
                                    .inset_0()
                                    .bg(background),
                            )
                        })
                        .child(plate)
                        // The menu of the window for this row (UI-23).
                        .on_mouse_up(MouseButton::Right, {
                            let id = id.clone();
                            cx.listener(move |this, event: &MouseUpEvent, window, cx| {
                                cx.stop_propagation();
                                this.open_menu(Some(&id), event.position, window, cx);
                            })
                        })
                        .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                            this.on_click(&id, event, cx);
                        }))
                }
                RowView::Loading { depth } => {
                    let text: SharedString = t!("tool_windows.loading").into();
                    base()
                        .role(Role::Status)
                        .aria_label(text.clone())
                        .text_color(theme.muted_foreground)
                        .child(
                            plate(depth)
                                .pl(PADDING + INDENT * depth as f32 + CHEVRON_PLACE)
                                .child(text),
                        )
                }
                RowView::Failed { depth, reason } => base()
                    .role(Role::Alert)
                    .aria_label(reason.clone())
                    .text_color(theme.danger)
                    .child(
                        plate(depth)
                            .pl(PADDING + INDENT * depth as f32 + CHEVRON_PLACE)
                            .child(div().min_w_0().truncate().child(reason.clone())),
                    ),
                RowView::Empty => base(),
            }
            .into_any_element(),
        )
    }

    /// How the selected row was drawn in the last frame: with the focus in the window or without; none when no
    /// selected row of a tree, a list or a table was in sight (UI-14).
    pub fn drawn_selection(&self) -> Option<RowLook> {
        self.drawn_selection.get()
    }

    fn render_text(&self, load: &Load<Text>, cx: &mut Context<Self>) -> AnyElement {
        let text = match load.content() {
            None => return loading(cx),
            Some(Err(reason)) => return failed(reason.clone(), cx),
            Some(Ok(text)) if text.lines.is_empty() => return empty(cx),
            Some(Ok(text)) => text,
        };
        let lines = cx.processor(|this, lines: Range<usize>, _, _| {
            let Content::Text(load) = &this.content else {
                return Vec::new();
            };
            let text = load.ready();
            let lines = lines.filter_map(|index| {
                let line = text?.lines.get(index)?.clone();
                Some(
                    div()
                        .id(index)
                        .test_support()
                        .role(Role::Paragraph)
                        .aria_label(line.clone())
                        .px(PADDING)
                        .whitespace_nowrap()
                        .child(line),
                )
            });
            lines.collect()
        });
        div()
            .id("text")
            .size_full()
            .py(PADDING / 2.)
            .font_family(cx.theme().mono_font_family.clone())
            .child(
                uniform_list("lines", text.lines.len(), lines)
                    .track_scroll(&self.scroll)
                    .with_width_from_item(Some(text.longest))
                    .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                    .size_full(),
            )
            .vertical_scrollbar(&self.scroll)
            .into_any_element()
    }
}

/// What the labels of `plugin` say in the language of the interface (QA-4): the panel and a read of it the same.
fn texts_of(registry: &webcyclone_core::Registry, plugin: &str) -> Box<Texts> {
    let registry = registry.clone();
    let plugin = plugin.to_owned();
    let locale = rust_i18n::locale().to_string();
    Box::new(move |label| match label {
        Label::Data(data) => data,
        Label::Message(message) => registry.message(&plugin, &message, &locale),
    })
}

/// Element id of the gray text after the label of a tree node.
pub const DETAIL_ID: &str = "detail";

/// Element id of the background of a row that is not of the project itself (UI-19).
pub const OUTSIDE_ID: &str = "outside";

/// Element id of the gray words after the name of a directory of libraries (UI-19).
pub const LIBRARY_ROOT_ID: &str = "library-root";

/// What a screen reader says after the label of a row: its status in version control, that it is busy.
fn description(
    state: Option<webcyclone_core::api::vcs::FileState>,
    busy: bool,
    outside: Option<Outside>,
    is_cut: bool,
) -> Option<SharedString> {
    let status = state.map(|state| crate::file_statuses::name(state).to_string());
    let busy = busy.then(|| t!("tool_windows.busy").to_string());
    // The words after the name of a directory of libraries (UI-19).
    let library = (outside == Some(Outside::LibraryRoot))
        .then(|| t!("tool_windows.library_root").to_string());
    // What the muted row says (UI-23).
    let cut = is_cut.then(|| t!("tool_windows.cut").to_string());
    let parts: Vec<String> = status
        .into_iter()
        .chain(library)
        .chain(busy)
        .chain(cut)
        .collect();
    (!parts.is_empty()).then(|| parts.join(", ").into())
}

/// The label of an element with its matches in bold, in the color of links.
fn label(element: &Element, cx: &App) -> StyledText {
    let style = HighlightStyle {
        color: Some(cx.theme().link),
        font_weight: Some(FontWeight::BOLD),
        ..HighlightStyle::default()
    };
    let matches = element.matches.iter().map(|range| (range.clone(), style));
    StyledText::new(element.label.clone()).with_highlights(matches)
}

/// What the user reads when there is no content.
fn failure(error: &ApiError) -> SharedString {
    if error.code == ErrorCode::CallTimeout.as_str() {
        return t!("tool_windows.timeout").into();
    }
    t!("tool_windows.failed", reason = error.message).into()
}

fn loading(cx: &App) -> AnyElement {
    let color = cx.theme().muted_foreground;
    message(Role::Status, t!("tool_windows.loading").into(), color)
}

fn empty(cx: &App) -> AnyElement {
    let color = cx.theme().muted_foreground;
    message(Role::Status, t!("tool_windows.empty").into(), color)
}

pub(crate) fn no_view(cx: &App) -> AnyElement {
    let color = cx.theme().muted_foreground;
    message(Role::Status, t!("tool_windows.no_view").into(), color)
}

pub(crate) fn failed(reason: SharedString, cx: &App) -> AnyElement {
    message(Role::Alert, reason, cx.theme().danger)
}

/// A text instead of the content.
fn message(role: Role, text: SharedString, color: gpui_kit::Hsla) -> AnyElement {
    div()
        .id("message")
        .test_support()
        .role(role)
        .aria_label(text.clone())
        .p(PADDING)
        .text_color(color)
        .child(text)
        .into_any_element()
}

impl EventEmitter<PanelEvent> for ToolWindowPanel {}

/// Expand Selected stopped at its limit: folders below the node stay collapsed (UI-13). The main window tells the
/// person.
#[derive(Clone, Copy, Debug)]
pub(crate) struct UnfoldStopped;

impl EventEmitter<UnfoldStopped> for ToolWindowPanel {}

/// How many expanded elements of a tree, and collapsed ones, are kept for the next run (REL-3): the folders of a
/// project of 100 thousand files do not make the file of the set big.
pub const KEPT_NODES: usize = 200;

/// The focus of a native window is the one of its view, once it is there.
impl Focusable for ToolWindowPanel {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.content {
            // Into the tab of the content that is shown, for a view with tabs (UI-25).
            Content::Native(Native::View { view, .. }) => view.focus_target(cx),
            _ => self.focus.clone(),
        }
    }
}

impl BasePanel for ToolWindowPanel {
    fn panel_name(&self) -> &'static str {
        "ToolWindow"
    }

    fn set_active(&mut self, active: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.is_displayed = active;
        if !active {
            return;
        }
        match &mut self.content {
            Content::Elements(elements) => elements.retry(),
            Content::Text(load) => load.retry(),
            Content::Table(view) => view.table.retry(),
            Content::Form(view) => view.load.retry(),
            Content::Native(_) => self.prepare(window, cx),
        }
        self.changed(cx);
    }
}

impl Panel for ToolWindowPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.title.clone()
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl Render for ToolWindowPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Content::Table(_) = &self.content {
            // What the frame shows asks for the pages of it; the frame does not wait for them (AR-4).
            self.show_rows_in_sight();
            self.request_pages(cx);
        }
        let form = match &self.content {
            Content::Form(_) => Some(self.render_form(window, cx)),
            _ => None,
        };
        let content = match &self.content {
            Content::Elements(elements) => self.render_elements(elements, cx),
            Content::Text(load) => self.render_text(load, cx),
            Content::Table(view) => self.render_table(&view.table, cx),
            Content::Form(_) => form.unwrap_or_else(|| div().into_any_element()),
            Content::Native(Native::View { view, .. }) => view.view().clone().into_any_element(),
            Content::Native(Native::Missing(Made::Failed)) => {
                failed(t!("native_views.failed").into(), cx)
            }
            Content::Native(Native::Missing(_)) => no_view(cx),
            Content::Native(Native::NotShown) => div().into_any_element(),
        };
        div()
            .id(tool_window_element_id(&self.entry.value.id))
            .test_support()
            .role(Role::Region)
            .aria_label(self.title.clone())
            .key_context(key_contexts::tool_window_with(
                &self.entry.value,
                self.selected_element().as_deref(),
                self.selected_kind(),
                self.shown_tab(cx).as_deref(),
            ))
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| {
                this.act(cx, Elements::select_previous);
                this.act_table(cx, |table| table.select_by(-1));
            }))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| {
                this.act(cx, Elements::select_next);
                this.act_table(cx, |table| table.select_by(1));
            }))
            .on_action(cx.listener(|this, _: &SelectLeft, _, cx| {
                this.act(cx, Elements::collapse_selected);
            }))
            .on_action(cx.listener(|this, _: &SelectRight, _, cx| {
                this.act(cx, Elements::expand_selected);
            }))
            .on_action(cx.listener(Self::on_confirm))
            .on_action(cx.listener(|this, _: &SelectPageUp, _, cx| this.page(Page::Up, cx)))
            .on_action(cx.listener(|this, _: &SelectPageDown, _, cx| this.page(Page::Down, cx)))
            .on_action(cx.listener(|this, _: &SelectFirst, _, cx| this.page(Page::First, cx)))
            .on_action(cx.listener(|this, _: &SelectLast, _, cx| this.page(Page::Last, cx)))
            // Without a binding, so that a field of a native view or of a form takes the space (UI-1).
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let keystroke = &event.keystroke;
                if keystroke.key == "space"
                    && !keystroke.modifiers.modified()
                    && this.toggle_check(cx)
                {
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .text_size(TEXT_SIZE)
            .bg(cx.theme().sidebar)
            .text_color(cx.theme().sidebar_foreground)
            .child(content)
            .children(self.render_menu())
    }
}

/// The tab `by` tabs after the one at `now` among `count`, round from the last to the first and back.
fn step(now: usize, count: usize, by: isize) -> usize {
    match count {
        0 => now,
        count => (now as isize + by).rem_euclid(count as isize) as usize,
    }
}

#[cfg(test)]
mod tests {
    use super::step;

    /// UI-25: Next Tab of Tool Window goes to the right and from the last to the first, Previous Tab the other way; one
    /// tab stays.
    #[test]
    fn ui25_the_next_and_the_previous_tab_go_round() {
        assert_eq!(step(0, 3, 1), 1);
        assert_eq!(step(2, 3, 1), 0);
        assert_eq!(step(1, 3, -1), 0);
        assert_eq!(step(0, 3, -1), 2);
        assert_eq!(step(0, 1, 1), 0);
        assert_eq!(step(0, 1, -1), 0);
    }
}

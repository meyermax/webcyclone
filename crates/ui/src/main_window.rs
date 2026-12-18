//! The main window: the editor tabs in splits in the center, tool windows on three sides with their
//! buttons at the edges, the status bar and the notifications of plugins (UI-2, UI-3, UI-7).

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use gpui_kit::{
    AnyView, AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, EntityId, FocusHandle,
    Focusable, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    ParentElement as _, Pixels, Render, Result, Size, Styled as _, Subscription,
    SystemWindowTabController, Task, TestSupportExt as _, Window, WindowBounds, WindowId,
    WindowOptions, canvas,
    component::{
        ActiveTheme as _, Placement, WindowExt as _,
        dialog::{Dialog, DialogEntrance},
        dock::{BasePanel, BasePanelView, DockPlacement, PaneRef, PanelId, panel_handle},
        h_flex,
    },
    div, px, size,
};
use rust_i18n::t;
use webcyclone_core::{
    Calls, Change, Changes, ContributionId, ExtensionPoint, HIDES_AFTER, KeymapStore,
    NotificationStore, Operations, Registry, ShownNotification, ShownOperation, ShownStatusItem,
    StatusItems, TrustLevel, Updates,
    api::{
        commands::Argument,
        notifications::Notifications as _,
        texts::MessageArgument,
        tool_windows::{Dock, ToolWindow},
        values::Value,
    },
};

use crate::{
    commands::{self, CommandRunner, MainThreadRequests, context_keys},
    dock,
    editor_area::{EditorArea, EditorLayout},
    find_action::FindAction,
    key_contexts,
    messages::MessageRequests,
    notification_cards,
    pick_lists::{self, PickListView, TextPromptView},
    plugin::{
        COLLAPSE_ALL, EXPAND_SELECTED, EXPAND_SELECTED_STOPPED, FIND_ACTION, FOCUS_EDITOR,
        HIDE_ACTIVE_TOOL_WINDOW, HIDE_ALL_TOOL_WINDOWS, JUMP_TO_LAST_TOOL_WINDOW,
        MORE_TOOL_WINDOWS, MOVE_TO_NEXT_SPLIT, NEXT_SPLIT, NEXT_TAB, NEXT_TOOL_WINDOW_TAB,
        PREVIOUS_SPLIT, PREVIOUS_TAB, PREVIOUS_TOOL_WINDOW_TAB, SHOW_BACKGROUND_OPERATIONS,
        SHOW_CUT, SHRINK_TOOL_WINDOW, SPLIT_AND_MOVE_DOWN, SPLIT_AND_MOVE_LEFT,
        SPLIT_AND_MOVE_RIGHT, SPLIT_AND_MOVE_UP, STRETCH_TOOL_WINDOW,
    },
    search::{self, SearchServices},
    status_bar::{self, DocumentStatusSource},
    stripes::{self, LEFT_STRIPE_ID, Look, More, RIGHT_STRIPE_ID, StripeButton},
    title_bar,
    tool_window_list::{self, ListedWindow, ToolWindowList},
    tool_windows::{
        Move, Pending, ToolWindowPanel, ToolWindowRequests, UNFOLD_LIMIT, UnfoldStopped,
    },
};

mod places;

pub use places::{ContentTabState, PlaceState, TreeState};

/// Element id of the root view.
pub const MAIN_WINDOW_ID: &str = "main-window";

/// The size of a new window.
const INITIAL_SIZE: Size<Pixels> = size(px(1440.), px(900.));
const SIDE_DOCK_SIZE: Pixels = px(280.);
const BOTTOM_DOCK_SIZE: Pixels = px(200.);
const PALETTE_WIDTH: Pixels = px(640.);
/// How much a place grows or shrinks by one keystroke.
pub const RESIZE_STEP: Pixels = px(24.);
/// What a place leaves to the editors at least when it is stretched by the keys.
const EDITORS_AT_LEAST: Pixels = px(240.);

/// What a main window works with.
pub struct MainWindowServices {
    pub registry: Registry,
    pub calls: Calls,
    /// From [`tool_windows`](crate::tool_windows).
    pub tool_windows: ToolWindowRequests,
    /// Runs the actions of the palette; the keymap has their shortcuts.
    pub runner: CommandRunner,
    pub keymap: KeymapStore,
    /// From [`plugin`](crate::plugin).
    /// The commands that other threads ask the window to do.
    pub main_thread: MainThreadRequests,
    /// From [`messages`](crate::messages).
    pub messages: MessageRequests,
    /// What plugins show in the status bar.
    pub status_items: StatusItems,
    /// The notifications of plugins.
    pub notifications: NotificationStore,
    /// The operations of the process, as the ones of the project of the window (`Operations::of_project`): the
    /// indicator in the status bar shows the project's and the process's (UI-10).
    pub operations: Operations,
}

/// The root view of a project window.
pub struct MainWindow {
    project: PathBuf,
    registry: Registry,
    calls: Calls,
    focus: FocusHandle,
    /// The two docks: the bottom place across the width, the side places and the editors above it (UI-16).
    places: dock::Places,
    editors: Entity<EditorArea>,
    tool_windows: Vec<ShownToolWindow>,
    runner: CommandRunner,
    keymap: KeymapStore,
    /// The palette while it is open: Find Action, Search Everywhere or Find in Files.
    palette: Option<AnyView>,
    /// What the palettes of search of this project work with, once the application connected them.
    search: Option<SearchServices>,
    /// Find in Files of this window, open or not: where it was put, its query and its options stay while the
    /// window is open (UI-21).
    find_in_files: Option<Entity<search::FindInFiles>>,
    status_items: StatusItems,
    /// What plugins show, as it was when they changed it last.
    shown_status: Vec<ShownStatusItem>,
    /// What the document of the editor says about itself; the layer of documents gives it.
    document_status: Option<DocumentStatusSource>,
    notifications: NotificationStore,
    shown_notifications: Vec<ShownNotification>,
    /// The time of each shown notification that hides by itself, by its id: the call of `show` it counts for,
    /// and the timer, which is dropped to stop it.
    notification_timers: HashMap<String, (u64, Task<()>)>,
    /// The card under the pointer: its time does not go.
    hovered_notification: Option<String>,
    /// The id of the tool window that had the focus last.
    last_tool_window: Option<String>,
    /// The tool windows that went while they were shown, and when: a plugin registered again with a changed
    /// manifest gives them back under the same id, shown again (review B, finding 12).
    went_shown: Vec<(String, std::time::Instant)>,
    /// The ids of the tool windows the project has had, the one seen last at the end, at most [`KNOWN_WINDOWS`]:
    /// `open-at-start` shows a window at its first appearance in the project only (docs/decisions/0090). Kept with
    /// the places from run to run (REL-3).
    known_windows: Vec<String>,
    /// What each place without tool windows was when it had them last, or what the places of the last run say of
    /// it: a window that comes into it again — its plugin registered again, turned on, installed again, or
    /// registered after the layout of the last run was put back — finds it as the person left it
    /// (docs/decisions/0090).
    left_places: Vec<PlaceState>,
    /// The places that Hide All Tool Windows hid, to show them again.
    hidden_by_all: Vec<DockPlacement>,
    /// How the buttons of the tool windows looked in the last frame (UI-11).
    stripe_looks: Vec<(String, Look)>,
    /// The heights of the left and the right column of buttons in the last frame: which buttons they have room for
    /// (UI-19).
    stripe_heights: [Rc<std::cell::Cell<Option<Pixels>>>; 2],
    /// The ids of the tool windows whose buttons the columns had no room for in the last frame.
    hidden_buttons: Vec<String>,
    /// What the application shows in the title bar (UI-9): the button of the project.
    title: Option<AnyView>,
    /// The list of choices of a plugin above one of its status items (GIT-4), while it is open; one in the
    /// middle of the window is the palette.
    anchored: Option<Anchored>,
    operations: Operations,
    /// What the indicator of operations shows, as the store told it last (UI-10).
    shown_operations: Vec<ShownOperation>,
    /// The list of operations above the indicator, while it is open.
    operations_open: Option<OpenList>,
    _subscriptions: [Subscription; 2],
}

/// The list of operations is open: its focus, and where the focus was before it.
struct OpenList {
    focus: FocusHandle,
    before: Option<FocusHandle>,
}

/// A list above a status item, and where the focus was before it.
struct Anchored {
    item: String,
    list: Entity<PickListView>,
    before: Option<FocusHandle>,
}

/// A contribution and its panel.
/// How long a tool window that went while shown is waited for to come back under its id.
const WENT_SHOWN_FOR: std::time::Duration = std::time::Duration::from_secs(5);

/// How many ids of the tool windows a project has had it keeps (`MainWindow::known_windows`): the ones seen longest
/// ago are forgotten first.
pub const KNOWN_WINDOWS: usize = 100;

/// The id of the window of a shown tool window, as its plugin names it.
fn entry_id(shown: &ShownToolWindow, cx: &App) -> String {
    shown.panel.read(cx).tool_window().id.clone()
}

struct ShownToolWindow {
    contribution: ContributionId,
    placement: DockPlacement,
    panel: Entity<ToolWindowPanel>,
    /// Of a third-party plugin: after the line of its group on the column (UI-19).
    third_party: bool,
}

impl ShownToolWindow {
    fn panel_id(&self) -> PanelId {
        self.panel.entity_id().into()
    }

    fn focus(&self, cx: &App) -> FocusHandle {
        self.panel.read(cx).focus_handle(cx)
    }
}

impl MainWindow {
    pub fn new(
        project: PathBuf,
        services: MainWindowServices,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let MainWindowServices {
            registry,
            calls,
            tool_windows,
            runner,
            keymap,
            main_thread,
            messages,
            status_items,
            notifications,
            operations,
        } = services;
        let editors = cx.new(|cx| EditorArea::new(runner.clone(), window, cx));
        let this = cx.weak_entity();
        let toggled: dock::Toggled = Rc::new(move |placement, window, cx| {
            let _ = this.update(cx, |this, cx| this.on_dock_dragged(placement, window, cx));
        });
        let places = dock::Places::new(editors.clone(), toggled, window, cx);
        let subscriptions = [
            // Something is always focused, else the key bindings with conditions do not work.
            cx.on_focus_lost(window, |this, window, cx| this.focus_center(window, cx)),
            // The tab bar of the system may have come or gone: the title bar leaves room for it (UI-9).
            cx.observe_global::<SystemWindowTabController>(|_, cx| cx.notify()),
        ];

        // Before the first look at the registry and the stores, so that nothing is missed.
        let changes = registry.subscribe();
        Self::follow_registry(changes, window, cx);
        Self::follow_requests(tool_windows, window, cx);
        Self::follow_updates(
            status_items.subscribe(),
            Self::read_status_items,
            window,
            cx,
        );
        Self::follow_updates(
            notifications.subscribe(),
            Self::read_notifications,
            window,
            cx,
        );
        Self::follow_updates(operations.subscribe(), Self::read_operations, window, cx);
        Self::add_commands(window.window_handle().window_id(), cx);
        commands::serve(main_thread, window, cx);
        Self::follow_messages(messages, window, cx);

        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut this = Self {
            project,
            registry,
            calls,
            focus,
            places,
            editors,
            tool_windows: Vec::new(),
            runner,
            keymap,
            palette: None,
            search: None,
            find_in_files: None,
            status_items,
            shown_status: Vec::new(),
            document_status: None,
            notifications,
            shown_notifications: Vec::new(),
            notification_timers: HashMap::new(),
            hovered_notification: None,
            last_tool_window: None,
            went_shown: Vec::new(),
            known_windows: Vec::new(),
            left_places: Vec::new(),
            hidden_by_all: Vec::new(),
            stripe_looks: Vec::new(),
            stripe_heights: Default::default(),
            hidden_buttons: Vec::new(),
            title: None,
            anchored: None,
            operations,
            shown_operations: Vec::new(),
            operations_open: None,
            _subscriptions: subscriptions,
        };
        this.sync_tool_windows(window, cx);
        this.read_status_items(cx);
        this.read_notifications(cx);
        this.read_operations(cx);
        this
    }

    /// What the title bar of the window shows (UI-9, docs/decisions/0048): the application gives the button of
    /// the project.
    pub fn set_title_content(&mut self, content: AnyView, cx: &mut Context<Self>) {
        self.title = Some(content);
        cx.notify();
    }

    /// The directory of the project shown in this window.
    pub fn project(&self) -> &Path {
        &self.project
    }

    pub fn calls(&self) -> &Calls {
        &self.calls
    }

    pub(crate) fn runner(&self) -> &CommandRunner {
        &self.runner
    }

    pub(crate) fn keymap(&self) -> &KeymapStore {
        &self.keymap
    }

    /// Gives the palettes of search of this window the sources and the texts of its project (NAV-6, NAV-7,
    /// docs/decisions/0028). Without them the palettes show the actions only.
    pub fn connect_search(&mut self, services: SearchServices) {
        self.search = Some(services);
    }

    pub(crate) fn search(&self) -> Option<&SearchServices> {
        self.search.as_ref()
    }

    /// Find in Files of this window, once it was opened.
    pub(crate) fn find_in_files(&self) -> Option<Entity<search::FindInFiles>> {
        self.find_in_files.clone()
    }

    pub(crate) fn keep_find_in_files(&mut self, palette: Entity<search::FindInFiles>) {
        self.find_in_files = Some(palette);
    }

    pub(crate) fn notifications(&self) -> &NotificationStore {
        &self.notifications
    }

    /// The panel of a tool window.
    pub fn tool_window(&self, id: &str, cx: &App) -> Option<&Entity<ToolWindowPanel>> {
        let shown = self.find_tool_window(id, cx)?;
        Some(&shown.panel)
    }

    /// Whether the tool window is open: the window in front of an open place, what the person sees. `None` when the
    /// window has no such tool window.
    pub fn is_tool_window_open(&self, id: &str, cx: &App) -> Option<bool> {
        let shown = self.find_tool_window(id, cx)?;
        Some(self.is_displayed(shown.placement, shown.panel_id(), cx))
    }

    /// The tabs of the editors and their splits.
    pub fn editor_area(&self) -> &Entity<EditorArea> {
        &self.editors
    }

    /// The splits and the tabs, `None` without tabs.
    pub fn editor_layout(&self, cx: &App) -> Option<EditorLayout> {
        self.editors.read(cx).layout(cx)
    }

    /// Says which command closes a tab and the name of its argument that names it: the close button and
    /// the middle button of a tab run it.
    pub fn set_close_tab_command(&self, command: &str, argument: &str, cx: &App) {
        self.editors.read(cx).set_close_command(command, argument);
    }

    /// Says where the status bar learns what the current document is (UI-7).
    pub fn set_document_status(&mut self, source: DocumentStatusSource, cx: &mut Context<Self>) {
        self.document_status = Some(source);
        cx.notify();
    }

    /// Opens an editor tab in front of the others in the current split and moves the focus to it.
    pub fn open_tab(
        &mut self,
        tab: Arc<dyn BasePanelView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_palette(window, cx);
        self.editors
            .update(cx, |editors, cx| editors.open(tab, window, cx));
    }

    /// Brings an editor tab to the front and moves the focus to it. `false` when it was closed.
    pub fn select_tab(
        &mut self,
        view: EntityId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.editors.read(cx).has_tab(view) {
            return false;
        }
        self.close_palette(window, cx);
        self.editors
            .update(cx, |editors, cx| editors.select(view, window, cx))
    }

    /// Closes an editor tab; the focus goes to the one in front of its split, if it was in the editors.
    pub fn close_tab<P: BasePanel>(
        &mut self,
        tab: Entity<P>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let had_focus = self.editors.read(cx).contains_focused(window, cx);
        let view = tab.entity_id();
        self.editors
            .update(cx, |editors, cx| editors.close(view, window, cx));
        if had_focus || self.focus.is_focused(window) {
            self.focus_center(window, cx);
        }
    }

    /// How many editor tabs are open.
    pub fn tab_count(&self, cx: &App) -> usize {
        self.editors.read(cx).tab_count()
    }

    /// Every tool window in sight has its content. A window that cannot get it never has it.
    pub fn shows_content(&self, cx: &App) -> bool {
        let mut in_sight = self
            .tool_windows
            .iter()
            .filter(|shown| self.is_displayed(shown.placement, shown.panel_id(), cx));
        in_sight.all(|shown| shown.panel.read(cx).has_content())
    }

    /// The size of a place around the editors, if it has tool windows.
    pub fn place_size(&self, location: Dock, cx: &App) -> Option<Pixels> {
        let placement = placement(location);
        self.places.of(placement).read(cx).dock_size(placement)
    }

    /// Whether a place around the editors is open.
    pub fn is_place_open(&self, location: Dock, cx: &App) -> bool {
        let placement = placement(location);
        self.places.of(placement).read(cx).is_dock_open(placement)
    }

    /// Whether a panel is the window in front of an open place.
    fn is_displayed(&self, placement: DockPlacement, panel: PanelId, cx: &App) -> bool {
        self.places.of(placement).read(cx).is_dock_open(placement)
            && self.front_panel(placement, cx) == Some(panel)
    }

    fn follow_registry(mut changes: Changes, window: &Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            while let Some(change) = changes.next().await {
                let (Change::Added { point, .. } | Change::Removed { point, .. }) = change else {
                    continue;
                };
                let synced = this.update_in(cx, |this, window, cx| match point {
                    ExtensionPoint::ToolWindows => this.sync_tool_windows(window, cx),
                    ExtensionPoint::StatusItems => this.read_status_items(cx),
                    ExtensionPoint::Notifications => this.read_notifications(cx),
                    _ => {}
                });
                if synced.is_err() {
                    return; // the window is closed
                }
            }
        })
        .detach();
    }

    /// Reads a store again whenever it says that something changed.
    fn follow_updates<K: Ord + 'static>(
        mut updates: Updates<K>,
        read: fn(&mut Self, &mut Context<Self>),
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            while updates.next().await.is_some() {
                if this.update(cx, read).is_err() {
                    return; // the window is closed
                }
            }
        })
        .detach();
    }

    fn read_status_items(&mut self, cx: &mut Context<Self>) {
        self.shown_status = self.status_items.items(&rust_i18n::locale());
        cx.notify();
    }

    /// The operations of this window, as the core says what is shown and for how long (UI-10). The list closes when
    /// nothing runs any more.
    fn read_operations(&mut self, cx: &mut Context<Self>) {
        let locale = rust_i18n::locale();
        self.shown_operations = self.operations.shown(&locale, self.operations.project());
        cx.notify();
    }

    /// What the indicator of operations shows, the one shown longest first (UI-10).
    pub fn shown_operations(&self) -> &[ShownOperation] {
        &self.shown_operations
    }

    /// Opens the list of operations above the indicator, with the focus in it; closes it when it is open. Without an
    /// operation there is no indicator and nothing opens.
    fn toggle_operations(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.operations_open.is_some() {
            self.close_palette(window, cx);
            return;
        }
        self.close_palette(window, cx);
        if self.shown_operations.is_empty() {
            return;
        }
        let before = window.focused(cx);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.operations_open = Some(OpenList { focus, before });
        cx.notify();
    }

    /// Whether the list of operations is open.
    pub fn is_operations_list_open(&self) -> bool {
        self.operations_open.is_some()
    }

    fn read_notifications(&mut self, cx: &mut Context<Self>) {
        self.shown_notifications = self.notifications.shown(&rust_i18n::locale());
        self.time_notifications(cx);
        cx.notify();
    }

    /// Starts the time of each shown notification that hides by itself (the rule of the core, question 19 of
    /// docs/decisions/0050), unless the pointer is over its card; a notification shown again counts it again.
    fn time_notifications(&mut self, cx: &mut Context<Self>) {
        let shown = &self.shown_notifications;
        self.notification_timers.retain(|id, (show, _)| {
            let mut same = shown.iter();
            same.any(|notification| notification.id == *id && notification.show == *show)
        });
        for notification in shown.iter().filter(|shown| shown.hides_by_itself) {
            let id = &notification.id;
            let is_hovered = self.hovered_notification.as_ref() == Some(id);
            if is_hovered || self.notification_timers.contains_key(id) {
                continue;
            }
            let (store, hidden, show) = (self.notifications.clone(), id.clone(), notification.show);
            let timer = cx.background_executor().timer(HIDES_AFTER);
            let task = cx.spawn(async move |_, _| {
                timer.await;
                store.hide_shown(&hidden, show);
            });
            self.notification_timers.insert(id.clone(), (show, task));
        }
    }

    /// The pointer came over the card of a notification or left it: its time stops, and starts again in full.
    fn hover_notification(&mut self, id: &str, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            self.hovered_notification = Some(id.to_owned());
            self.notification_timers.remove(id);
        } else if self.hovered_notification.as_deref() == Some(id) {
            self.hovered_notification = None;
            self.time_notifications(cx);
        }
    }

    fn follow_requests(mut requests: ToolWindowRequests, window: &Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            while let Some(pending) = requests.next().await {
                let done = this.update_in(cx, |this, window, cx| {
                    this.do_requests(&pending, window, cx);
                });
                if done.is_err() {
                    return; // the window is closed
                }
            }
        })
        .detach();
    }

    /// What the window does itself when their keys are pressed: this window, whatever other windows there are
    /// (UI-8).
    fn add_commands(here: WindowId, cx: &mut Context<Self>) {
        type Do = fn(&mut MainWindow, &mut Window, &mut Context<MainWindow>);
        let commands: [(&str, Do); 22] = [
            (FIND_ACTION, |this, window, cx| {
                this.open_find_action(window, cx)
            }),
            (FOCUS_EDITOR, |this, window, cx| {
                this.focus_center(window, cx)
            }),
            (STRETCH_TOOL_WINDOW, |this, window, cx| {
                this.resize_tool_window(RESIZE_STEP, window, cx);
            }),
            (SHRINK_TOOL_WINDOW, |this, window, cx| {
                this.resize_tool_window(-RESIZE_STEP, window, cx);
            }),
            (SPLIT_AND_MOVE_RIGHT, |this, window, cx| {
                this.split_and_move(Placement::Right, window, cx);
            }),
            (SPLIT_AND_MOVE_LEFT, |this, window, cx| {
                this.split_and_move(Placement::Left, window, cx);
            }),
            (SPLIT_AND_MOVE_UP, |this, window, cx| {
                this.split_and_move(Placement::Top, window, cx);
            }),
            (SPLIT_AND_MOVE_DOWN, |this, window, cx| {
                this.split_and_move(Placement::Bottom, window, cx);
            }),
            (MOVE_TO_NEXT_SPLIT, |this, window, cx| {
                this.close_palette(window, cx);
                this.editors
                    .update(cx, |editors, cx| editors.move_to_next_split(window, cx));
            }),
            (NEXT_SPLIT, |this, window, cx| {
                this.close_palette(window, cx);
                this.editors
                    .update(cx, |editors, cx| editors.focus_next_split(window, cx));
            }),
            (PREVIOUS_SPLIT, |this, window, cx| {
                this.close_palette(window, cx);
                this.editors
                    .update(cx, |editors, cx| editors.focus_previous_split(window, cx));
            }),
            (NEXT_TAB, |this, window, cx| {
                this.close_palette(window, cx);
                this.editors
                    .update(cx, |editors, cx| editors.select_neighbour(1, window, cx));
            }),
            (PREVIOUS_TAB, |this, window, cx| {
                this.close_palette(window, cx);
                this.editors
                    .update(cx, |editors, cx| editors.select_neighbour(-1, window, cx));
            }),
            (HIDE_ACTIVE_TOOL_WINDOW, |this, window, cx| {
                this.hide_active_tool_window(window, cx);
            }),
            (HIDE_ALL_TOOL_WINDOWS, |this, window, cx| {
                this.hide_all_tool_windows(window, cx);
            }),
            (JUMP_TO_LAST_TOOL_WINDOW, |this, window, cx| {
                this.jump_to_last_tool_window(window, cx);
            }),
            (SHOW_BACKGROUND_OPERATIONS, |this, window, cx| {
                this.toggle_operations(window, cx);
            }),
            (MORE_TOOL_WINDOWS, |this, window, cx| {
                this.open_tool_window_list(window, cx);
            }),
            (EXPAND_SELECTED, |this, window, cx| {
                this.in_active_tree(window, cx, ToolWindowPanel::unfold_selected);
            }),
            (COLLAPSE_ALL, |this, window, cx| {
                this.in_active_tree(window, cx, ToolWindowPanel::collapse_all);
            }),
            (NEXT_TOOL_WINDOW_TAB, |this, window, cx| {
                this.step_active_tab(1, window, cx);
            }),
            (PREVIOUS_TOOL_WINDOW_TAB, |this, window, cx| {
                this.step_active_tab(-1, window, cx);
            }),
        ];
        for (id, code) in commands {
            let this = cx.weak_entity();
            let command = move |_, window: &mut Window, cx: &mut App| {
                // Without the window there is nothing to do it to.
                let _ = this.update(cx, |this, cx| code(this, window, cx));
                Ok(())
            };
            commands::add_window_command(here, id, command, cx);
        }
        search::add_commands(here, cx);
        // The row that Cut took (UI-23).
        let cut = move |args: Vec<Argument>, window: &mut Window, cx: &mut App| {
            let path = args.into_iter().find_map(|argument| match argument.value {
                Value::Text(path) if argument.name == "path" => Some(path),
                _ => None,
            });
            crate::tool_windows::set_cut_path(&path.unwrap_or_default(), window, cx);
            Ok(())
        };
        commands::add_window_command(here, SHOW_CUT, cut, cx);
    }

    fn split_and_move(
        &mut self,
        placement: Placement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_palette(window, cx);
        self.editors.update(cx, |editors, cx| {
            editors.split_and_move(placement, window, cx);
        });
    }

    /// Makes the place of the tool window with the focus bigger or smaller (UI-2).
    fn resize_tool_window(&mut self, by: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self
            .tool_windows
            .iter()
            .find(|shown| shown.focus(cx).contains_focused(window, cx));
        let Some(placement) = focused.map(|shown| shown.placement) else {
            return;
        };
        let area = self.places.of(placement).read(cx);
        let Some(now) = area.dock_size(placement) else {
            return;
        };
        // The outer dock is the window without the columns of buttons and the status bar, the inner one is as wide.
        let area = area.bounds().size;
        let room = match placement {
            DockPlacement::Bottom => area.height,
            DockPlacement::Left | DockPlacement::Right | DockPlacement::Center => area.width,
        };
        let others = match placement {
            DockPlacement::Left => self.open_size(DockPlacement::Right, cx),
            DockPlacement::Right => self.open_size(DockPlacement::Left, cx),
            DockPlacement::Bottom | DockPlacement::Center => px(0.),
        };
        let most = room - others - EDITORS_AT_LEAST;
        // Not bigger than leaves the editors their room; a place that is bigger already stays.
        let wanted = match by > px(0.) {
            true => (now + by).min(most).max(now),
            false => now + by,
        };
        self.places.of(placement).update(cx, |dock, cx| {
            dock.set_dock_size(placement, wanted, window, cx);
        });
    }

    fn open_size(&self, placement: DockPlacement, cx: &App) -> Pixels {
        let dock = self.places.of(placement).read(cx);
        match dock.is_dock_open(placement) {
            true => dock.dock_size(placement).unwrap_or_default(),
            false => px(0.),
        }
    }

    fn follow_messages(mut messages: MessageRequests, window: &Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |_, cx| {
            let cards = messages.cards();
            while let Some(message) = messages.next().await {
                let shown = cx.update(|window, cx| cards.show(message, window, cx));
                if shown.is_err() {
                    return; // the window is closed
                }
            }
        })
        .detach();
    }

    /// Opens the palette with all actions, unless it is open already.
    fn open_find_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette::<FindAction>().is_some() {
            return;
        }
        self.close_palette(window, cx);
        // Before the palette takes the focus.
        let context = context_keys(window);
        let this = cx.weak_entity();
        let palette = cx.new(|cx| {
            let (runner, keymap) = (self.runner.clone(), self.keymap.clone());
            FindAction::new(this, runner, keymap, context, window, cx)
        });
        self.open_palette(palette, PALETTE_WIDTH, window, cx);
    }

    /// The palette of this kind, if it is the open one.
    pub fn palette<V: 'static>(&self) -> Option<Entity<V>> {
        self.palette.clone()?.downcast::<V>().ok()
    }

    /// Opens a palette over the window and gives it the focus. Close the one that is open first, and look
    /// at where the focus was before.
    pub fn open_palette<V: Render + Focusable>(
        &mut self,
        palette: Entity<V>,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_palette_placed(palette, width, |dialog, _, _| dialog, window, cx);
    }

    /// The same, and `place` puts the dialog where the palette wants it, on every frame (UI-21).
    pub(crate) fn open_palette_placed<V: Render + Focusable>(
        &mut self,
        palette: Entity<V>,
        width: Pixels,
        place: impl Fn(Dialog, &mut Window, &mut App) -> Dialog + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.weak_entity();
        let id = palette.entity_id();
        self.palette = Some(palette.clone().into());
        let content = palette.clone();
        window.open_dialog(cx, move |dialog, window, cx| {
            let this = this.clone();
            let dialog = dialog
                .w(width)
                .p_0()
                .close_button(false)
                // It comes and goes at once.
                .entrance(DialogEntrance::None)
                // A click outside of it: the dialog is closed already.
                .on_close(move |_, _, cx| {
                    let _ = this.update(cx, |this, cx| {
                        let closed = this.palette.take_if(|palette| palette.entity_id() == id);
                        if let Some(closed) = closed {
                            palette_closed(closed, cx);
                        }
                    });
                })
                .child(content.clone());
            place(dialog, window, cx)
        });
        window.focus(&palette.focus_handle(cx), cx);
    }

    /// Closes the palette, if one is open, and gives the focus back. Whatever moves the focus calls it:
    /// the rest of the window cannot be used under the palette. A list above a status item goes too.
    pub fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(palette) = self.palette.take() {
            palette_closed(palette, cx);
            window.close_dialog(cx);
        }
        if let Some(anchored) = self.anchored.take() {
            anchored.list.update(cx, |list, _| list.closed());
            match anchored.before {
                Some(before) => window.focus(&before, cx),
                None => self.focus_center(window, cx),
            }
            cx.notify();
        }
        if let Some(open) = self.operations_open.take() {
            // The focus goes back only from the list: a click elsewhere put it where it is now.
            if open.focus.contains_focused(window, cx) || open.focus.is_focused(window) {
                match open.before {
                    Some(before) => window.focus(&before, cx),
                    None => self.focus_center(window, cx),
                }
            }
            cx.notify();
        }
    }

    /// Closes the list or the prompt `id` if it is the one shown: one that closes late leaves a newer one open.
    pub(crate) fn close_shown(
        &mut self,
        id: EntityId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let in_the_middle = self.palette.as_ref().map(|palette| palette.entity_id());
        let above = self
            .anchored
            .as_ref()
            .map(|anchored| anchored.list.entity_id());
        if in_the_middle == Some(id) || above == Some(id) {
            self.close_palette(window, cx);
        }
    }

    /// Shows a list of choices of a plugin (GIT-4): above its status item while that is shown, else in the
    /// middle of the window at the top. Whatever was shown before closes.
    pub fn show_pick_list(
        &mut self,
        list: Entity<PickListView>,
        anchor: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_palette(window, cx);
        let shown = |item: &String| self.shown_status.iter().any(|shown| shown.id == *item);
        match anchor.filter(shown) {
            Some(item) => {
                let before = window.focused(cx);
                window.focus(&list.focus_handle(cx), cx);
                self.anchored = Some(Anchored { item, list, before });
                cx.notify();
            }
            None => self.open_palette(list, pick_lists::CENTER_WIDTH, window, cx),
        }
    }

    /// Shows a prompt for a line of text of a plugin in the middle of the window at the top.
    pub fn show_text_prompt(
        &mut self,
        prompt: Entity<TextPromptView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_palette(window, cx);
        self.open_palette(prompt, pick_lists::PROMPT_WIDTH, window, cx);
    }

    /// The list of choices of a plugin that is open, above a status item or in the middle.
    pub fn pick_list(&self) -> Option<Entity<PickListView>> {
        match &self.anchored {
            Some(anchored) => Some(anchored.list.clone()),
            None => self.palette::<PickListView>(),
        }
    }

    /// The status item a list is open above.
    pub fn pick_list_anchor(&self) -> Option<&str> {
        self.anchored
            .as_ref()
            .map(|anchored| anchored.item.as_str())
    }

    /// The prompt for a line of text that is open.
    pub fn text_prompt(&self) -> Option<Entity<TextPromptView>> {
        self.palette::<TextPromptView>()
    }

    /// Makes the panels agree with the contributions.
    fn sync_tool_windows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.registry.all::<ToolWindow>();
        let is_contributed =
            |shown: &ShownToolWindow| entries.iter().any(|entry| entry.id == shown.contribution);
        let before = self.place_states(cx);
        let gone = self
            .tool_windows
            .extract_if(.., |shown| !is_contributed(shown));
        for shown in gone.collect::<Vec<_>>() {
            if self.is_displayed(shown.placement, shown.panel_id(), cx) {
                let id = shown.panel.read(cx).tool_window().id.clone();
                self.went_shown.push((id, std::time::Instant::now()));
            }
            self.remove_tool_window(shown, window, cx);
        }
        // A place that has no windows any more keeps what it was for the windows that come into it again
        // (docs/decisions/0090).
        for state in before {
            let placement = placement(state.location);
            if !self.places.of(placement).read(cx).has_dock(placement) {
                self.leave_place(state);
            }
        }
        // A window that comes back under its id soon after it went while shown — its plugin registered again — is
        // shown again; one that does not come back is forgotten.
        self.went_shown
            .retain(|(_, went)| went.elapsed() < WENT_SHOWN_FOR);
        let mut back = Vec::new();
        for entry in entries {
            let is_shown = |shown: &ShownToolWindow| shown.contribution == entry.id;
            if self.tool_windows.iter().any(is_shown) {
                continue;
            }
            let contribution = entry.id;
            let placement = placement(entry.value.location);
            let open_at_start = entry.value.open_at_start;
            let plugin = self.registry.plugin(entry.plugin.as_str());
            let third_party = plugin.is_some_and(|plugin| plugin.trust == TrustLevel::ThirdParty);
            let panel = cx.new(|cx| ToolWindowPanel::new(entry, self.calls.clone(), cx));
            // Expand Selected that stopped at its limit is said as a notification of the core (UI-13).
            cx.subscribe(&panel, |this, _, _: &UnfoldStopped, _| {
                let limit = MessageArgument {
                    name: "limit".into(),
                    value: UNFOLD_LIMIT.to_string(),
                };
                let _ = this
                    .notifications
                    .show(EXPAND_SELECTED_STOPPED.into(), vec![limit]);
            })
            .detach();
            let shown = ShownToolWindow {
                contribution,
                placement,
                panel,
                third_party,
            };
            let id = entry_id(&shown, cx);
            self.add_tool_window(&shown, open_at_start, window, cx);
            self.tool_windows.push(shown);
            if let Some(at) = self.went_shown.iter().position(|(went, _)| *went == id) {
                self.went_shown.remove(at);
                back.push(id);
            }
        }
        for id in back {
            self.show_tool_window(&id, false, window, cx);
        }
        cx.notify();
    }

    /// The panel that is in front stays there. A place that has no other window is shown when its window is open
    /// at the start and appears in the project for the first time; a window the project has had finds the place as
    /// the person left it, hidden when nothing says that (docs/decisions/0090).
    fn add_tool_window(
        &mut self,
        shown: &ShownToolWindow,
        open_at_start: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let placement = shown.placement;
        let id = entry_id(shown, cx);
        let in_front = self.front_panel(placement, cx);
        let had_place = self.places.of(placement).read(cx).has_dock(placement);
        let left = match had_place {
            true => None,
            false => self.take_left_place(placement),
        };
        let first_time = !self.known_windows.contains(&id);
        self.know_window(id);
        let default_size = match placement {
            DockPlacement::Bottom => BOTTOM_DOCK_SIZE,
            DockPlacement::Left | DockPlacement::Right | DockPlacement::Center => SIDE_DOCK_SIZE,
        };
        let left_size = left
            .as_ref()
            .and_then(|left| fitting_size(left.size, placement, window));
        let size = left_size.unwrap_or(default_size);
        // A place keeps being shown or hidden. A new one: `open-at-start` decides at the first appearance of its
        // window in the project, what the person left decides after it.
        let wanted_new = match (first_time, &left) {
            (true, _) => open_at_start,
            (false, Some(left)) => left.is_open,
            (false, None) => false,
        };
        self.places.of(placement).update(cx, |dock, cx| {
            let was_open = had_place && dock.is_dock_open(placement);
            let view = panel_handle(shown.panel.clone());
            dock.add_panel_view(view, placement, Some(size), window, cx);
            if let Some(in_front) = in_front {
                dock.select_panel(in_front, window, cx);
            }
            let wanted = match in_front {
                Some(_) => was_open,
                None => wanted_new,
            };
            if dock.is_dock_open(placement) != wanted {
                dock.toggle_dock(placement, window, cx);
            }
        });
    }

    /// The window is one the project has had, the last one seen.
    fn know_window(&mut self, id: String) {
        self.known_windows.retain(|known| *known != id);
        self.known_windows.push(id);
        let over = self.known_windows.len().saturating_sub(KNOWN_WINDOWS);
        self.known_windows.drain(..over);
    }

    /// What a place without windows was, kept until a window comes into it.
    fn leave_place(&mut self, state: PlaceState) {
        self.left_places
            .retain(|left| left.location != state.location);
        self.left_places.push(state);
    }

    fn take_left_place(&mut self, placement_of: DockPlacement) -> Option<PlaceState> {
        let at = self
            .left_places
            .iter()
            .position(|left| placement(left.location) == placement_of)?;
        Some(self.left_places.remove(at))
    }

    fn remove_tool_window(
        &mut self,
        shown: ShownToolWindow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let had_focus = shown.focus(cx).is_focused(window);
        self.places.of(shown.placement).update(cx, |dock, cx| {
            dock.remove_panel(shown.panel, window, cx);
            if dock.is_empty(shown.placement, cx) {
                dock.remove_dock(shown.placement, window, cx);
            }
        });
        if had_focus {
            self.focus_center(window, cx);
        }
    }

    fn do_requests(&mut self, pending: &Pending, window: &mut Window, cx: &mut Context<Self>) {
        for (id, refresh) in &pending.refreshes {
            // A window that is not there any more has nothing to refresh.
            if let Some(panel) = self.tool_window(id, cx).cloned() {
                panel.update(cx, |panel, cx| panel.refresh(refresh, cx));
            }
        }
        for request in &pending.moves {
            match request {
                Move::Show { window: id, focus } => {
                    self.show_tool_window(id, *focus, window, cx);
                }
                Move::Toggle { window: id, focus } => {
                    self.toggle_tool_window(id, *focus, window, cx)
                }
            }
        }
        // After the refreshes: a node that is asked for again is selected when it comes.
        for (id, node) in &pending.selections {
            if let Some(panel) = self.tool_window(id, cx).cloned() {
                panel.update(cx, |panel, cx| panel.select(node, cx));
            }
        }
    }

    /// Shows a tool window; the focus moves to it only if the plugin wants that.
    fn show_tool_window(
        &mut self,
        id: &str,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if focus {
            self.close_palette(window, cx);
        }
        let Some(shown) = self.find_tool_window(id, cx) else {
            return;
        };
        // A native window makes its view before it takes the focus.
        let panel = shown.panel.clone();
        panel.update(cx, |panel, cx| panel.prepare(window, cx));
        let placement = shown.placement;
        let panel = shown.panel_id();
        let handle = shown.focus(cx);
        self.places.of(placement).update(cx, |dock, cx| {
            dock.select_panel(panel, window, cx);
            if !dock.is_dock_open(placement) {
                dock.toggle_dock(placement, window, cx);
            }
        });
        if focus {
            window.focus(&handle, cx);
            self.last_tool_window = Some(id.to_owned());
        }
        cx.notify();
    }

    /// The tool window with the focus, else the one that had it last, if it is shown: hidden, and the
    /// focus goes to the editor if it was there.
    fn hide_active_tool_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_palette(window, cx);
        self.follow_tool_window_focus(window, cx);
        let Some(id) = self.last_tool_window.clone() else {
            return;
        };
        let Some(shown) = self.find_tool_window(&id, cx) else {
            return;
        };
        let (placement, panel) = (shown.placement, shown.panel_id());
        if !self.is_displayed(placement, panel, cx) {
            return;
        }
        let had_focus = shown.focus(cx).contains_focused(window, cx);
        self.places
            .of(placement)
            .update(cx, |dock, cx| dock.toggle_dock(placement, window, cx));
        if had_focus {
            self.focus_center(window, cx);
        }
        cx.notify();
    }

    /// Expand Selected and Collapse All (UI-13): in the tree of the tool window with the focus, else of the one that had it
    /// last, as Hide Active Tool Window finds it. A button of the title of a tree gives the focus to its window first.
    fn in_active_tree(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        act: fn(&mut ToolWindowPanel, &mut Context<ToolWindowPanel>),
    ) {
        self.close_palette(window, cx);
        self.follow_tool_window_focus(window, cx);
        let Some(id) = self.last_tool_window.clone() else {
            return;
        };
        if let Some(panel) = self.tool_window(&id, cx).cloned() {
            panel.update(cx, act);
        }
    }

    /// Next Tab of Tool Window and Previous Tab of Tool Window (UI-25): in the tabs of the content of the tool window with
    /// the focus, else of the one that had it last, as Hide Active Tool Window finds it. The focus goes into the tab
    /// that is shown if it was in the window.
    fn step_active_tab(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        self.close_palette(window, cx);
        self.follow_tool_window_focus(window, cx);
        let Some(id) = self.last_tool_window.clone() else {
            return;
        };
        if let Some(panel) = self.tool_window(&id, cx).cloned() {
            panel.update(cx, |panel, cx| panel.step_tab(by, window, cx));
        }
    }

    /// Hides the places of the tool windows that are open; when none is, opens the ones it hid.
    fn hide_all_tool_windows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_palette(window, cx);
        let places = [
            DockPlacement::Left,
            DockPlacement::Right,
            DockPlacement::Bottom,
        ];
        let open: Vec<_> = places
            .into_iter()
            .filter(|place| {
                let dock = self.places.of(*place).read(cx);
                dock.has_dock(*place) && dock.is_dock_open(*place)
            })
            .collect();
        let (toggled, hidden) = match open.is_empty() {
            true => (std::mem::take(&mut self.hidden_by_all), Vec::new()),
            false => (open.clone(), open),
        };
        let had_focus = self
            .tool_windows
            .iter()
            .any(|shown| shown.focus(cx).contains_focused(window, cx));
        for place in &toggled {
            self.places.of(*place).update(cx, |dock, cx| {
                if dock.has_dock(*place) {
                    dock.toggle_dock(*place, window, cx);
                }
            });
        }
        if !hidden.is_empty() {
            self.hidden_by_all = hidden;
            if had_focus {
                self.focus_center(window, cx);
            }
        }
        cx.notify();
    }

    /// The tool window that had the focus last gets it again, shown if it was hidden.
    fn jump_to_last_tool_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.follow_tool_window_focus(window, cx);
        if let Some(id) = self.last_tool_window.clone() {
            self.show_tool_window(&id, true, window, cx);
        }
    }

    /// Remembers which tool window has the focus, if one has. GPUI tells about the focus only an active
    /// window, so the window looks itself: when it is drawn and before the commands that ask.
    fn follow_tool_window_focus(&mut self, window: &Window, cx: &App) {
        let mut focused = self.tool_windows.iter();
        let focused = focused.find(|shown| shown.focus(cx).contains_focused(window, cx));
        if let Some(shown) = focused {
            let id = &shown.panel.read(cx).tool_window().id;
            if self.last_tool_window.as_deref() != Some(id.as_str()) {
                self.last_tool_window = Some(id.clone());
            }
        }
    }

    /// Shows a tool window and moves the focus to it; hides it if it has the focus already.
    /// Hides a tool window that has the focus, else shows it; the focus moves into it when `focus`: a third-party
    /// plugin moves it only while a person waits for it (docs/decisions/0087).
    fn toggle_tool_window(
        &mut self,
        id: &str,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if focus {
            self.close_palette(window, cx);
        }
        let Some(shown) = self.find_tool_window(id, cx) else {
            return;
        };
        let placement = shown.placement;
        let panel = shown.panel_id();
        let hide =
            self.is_displayed(placement, panel, cx) && shown.focus(cx).contains_focused(window, cx);
        if !hide {
            // A native window makes its view before it takes the focus.
            let panel = shown.panel.clone();
            panel.update(cx, |panel, cx| panel.prepare(window, cx));
        }
        let Some(shown) = self.find_tool_window(id, cx) else {
            return;
        };
        let handle = shown.focus(cx);
        self.places.of(placement).update(cx, |dock, cx| {
            if !hide {
                dock.select_panel(panel, window, cx);
            }
            if hide == dock.is_dock_open(placement) {
                dock.toggle_dock(placement, window, cx);
            }
        });
        if hide {
            self.focus_center(window, cx);
        } else if focus {
            window.focus(&handle, cx);
            self.last_tool_window = Some(id.to_owned());
        }
        cx.notify();
    }

    /// The user dragged the edge of a place until it closed or opened.
    fn on_dock_dragged(
        &mut self,
        placement: DockPlacement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_hidden_dock(placement, window, cx);
        cx.notify();
    }

    /// The focus does not stay in what is out of sight.
    fn leave_hidden_dock(
        &mut self,
        placement: DockPlacement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let has_focus = |shown: &ShownToolWindow| {
            shown.placement == placement && shown.focus(cx).is_focused(window)
        };
        let is_hidden = !self.places.of(placement).read(cx).is_dock_open(placement);
        if is_hidden && self.tool_windows.iter().any(has_focus) {
            self.focus_center(window, cx);
        }
    }

    /// The current editor, without one the window itself, so that its key bindings work.
    fn focus_center(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self
            .editors
            .update(cx, |editors, cx| editors.focus_current(window, cx));
        if !focused {
            window.focus(&self.focus, cx);
        }
    }

    /// The panel that is in front in a part of the window: the tool window of a place, or the editor area.
    fn front_panel(&self, placement: DockPlacement, cx: &App) -> Option<PanelId> {
        let mut front = None;
        let tree = self.places.of(placement).read(cx).layout(placement)?;
        tree.root().walk(&mut |node| {
            if let PaneRef::Tabs { panels, active_ix } = node.kind() {
                front = front.or(panels.get(active_ix).copied());
            }
        });
        front
    }

    fn find_tool_window(&self, id: &str, cx: &App) -> Option<&ShownToolWindow> {
        let mut shown = self.tool_windows.iter();
        shown.find(|shown| shown.panel.read(cx).tool_window().id == id)
    }

    /// How the buttons of the tool windows looked in the last frame, by the ids of the windows, in the order of
    /// the windows (UI-11).
    pub fn stripe_looks(&self) -> Vec<(String, Look)> {
        self.stripe_looks.clone()
    }

    /// The buttons of the tool windows of some places, in the order the windows were contributed.
    fn buttons(&self, places: &[DockPlacement], window: &Window, cx: &App) -> Vec<StripeButton> {
        let keymap = self.keymap.keymap();
        let windows = self.tool_windows.iter();
        let windows = windows.filter(|shown| places.contains(&shown.placement));
        let buttons = windows.map(|shown| {
            let panel = shown.panel.read(cx);
            let tool_window = panel.tool_window();
            let command = tool_window.toggle_command.clone();
            StripeButton {
                id: tool_window.id.clone(),
                title: panel.title(),
                icon: tool_window.icon.clone(),
                shortcut: keymap.shortcuts(&command).first().cloned(),
                command: command.into(),
                look: Look::of(
                    self.is_displayed(shown.placement, shown.panel_id(), cx),
                    shown.focus(cx).contains_focused(window, cx),
                ),
                third_party: shown.third_party,
            }
        });
        buttons.collect()
    }

    /// The ids of the tool windows whose buttons the columns had no room for in the last frame (UI-19): they are
    /// reached from More Tool Windows.
    pub fn hidden_stripe_buttons(&self) -> Vec<String> {
        self.hidden_buttons.clone()
    }

    /// Shows a tool window and gives it the focus, as `tool-windows.show` of a plugin that asks for the focus.
    pub(crate) fn show_tool_window_with_focus(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_tool_window(id, true, window, cx);
    }

    /// More Tool Windows (UI-19): every tool window of the project in the order of the columns.
    fn open_tool_window_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette::<ToolWindowList>().is_some() {
            return;
        }
        self.close_palette(window, cx);
        let places = [
            DockPlacement::Left,
            DockPlacement::Bottom,
            DockPlacement::Right,
        ];
        let mut windows = Vec::new();
        for place in places {
            let mut buttons = self.buttons(&[place], window, cx);
            buttons.sort_by_key(|button| button.third_party);
            windows.extend(buttons.into_iter().map(|button| {
                ListedWindow {
                    id: button.id,
                    title: button.title,
                    icon: button.icon,
                    keys: button
                        .shortcut
                        .map(|keys| commands::keystrokes(&keys))
                        .unwrap_or_default(),
                }
            }));
        }
        let this = cx.weak_entity();
        let palette = cx.new(|cx| ToolWindowList::new(this, windows, window, cx));
        self.open_palette(palette, tool_window_list::WIDTH, window, cx);
    }
}

/// A size of a place that leaves the editors their room, or none when `size` is not one.
fn fitting_size(size: f32, placement: DockPlacement, window: &Window) -> Option<Pixels> {
    let room = window.viewport_size();
    let most = match placement {
        DockPlacement::Bottom => room.height,
        DockPlacement::Left | DockPlacement::Right | DockPlacement::Center => room.width,
    } - EDITORS_AT_LEAST;
    (size.is_finite() && size > 0.).then(|| px(size).min(most.max(px(0.))))
}

fn placement(location: Dock) -> DockPlacement {
    match location {
        Dock::Left => DockPlacement::Left,
        Dock::Right => DockPlacement::Right,
        Dock::Bottom => DockPlacement::Bottom,
    }
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_tool_window_focus(window, cx);
        // Drawn on every frame: one of the focus too, so the look of a button follows the focus (UI-11).
        let left = self.buttons(&[DockPlacement::Left], window, cx);
        let bottom = self.buttons(&[DockPlacement::Bottom], window, cx);
        let right = self.buttons(&[DockPlacement::Right], window, cx);
        let buttons = left.iter().chain(&bottom).chain(&right);
        self.stripe_looks = buttons
            .map(|button| (button.id.clone(), button.look))
            .collect();
        let more = More {
            shortcut: self
                .keymap
                .keymap()
                .shortcuts(MORE_TOOL_WINDOWS)
                .first()
                .cloned(),
        };
        let measured = |at: usize, cx: &mut Context<Self>| {
            let (heights, this) = (self.stripe_heights[at].clone(), cx.weak_entity());
            move |height: Pixels, _: &mut Window, cx: &mut App| {
                heights.set(Some(height));
                // Drawn again with the buttons the column has room for.
                let this = this.clone();
                cx.defer(move |cx| {
                    let _ = this.update(cx, |_, cx| cx.notify());
                });
            }
        };
        let mut hidden = Vec::new();
        let left = stripes::Column {
            id: LEFT_STRIPE_ID,
            top: left,
            bottom,
            more: Some(more),
            height: self.stripe_heights[0].get(),
        };
        let left = stripes::stripe(left, measured(0, cx), &mut hidden, cx);
        let right = (!right.is_empty()).then(|| {
            let right = stripes::Column {
                id: RIGHT_STRIPE_ID,
                top: right,
                bottom: Vec::new(),
                more: None,
                height: self.stripe_heights[1].get(),
            };
            stripes::stripe(right, measured(1, cx), &mut hidden, cx)
        });
        self.hidden_buttons = hidden;
        let document = self.document_status.as_ref().and_then(|source| source(cx));
        // The item a list was open above is gone: so is the list.
        if let Some(anchored) = &self.anchored
            && !self
                .shown_status
                .iter()
                .any(|shown| shown.id == anchored.item)
        {
            cx.defer_in(window, |this, window, cx| this.close_palette(window, cx));
        }
        let popup = self.anchored.as_ref().map(|anchored| {
            let this = cx.weak_entity();
            status_bar::Popup {
                item: anchored.item.clone(),
                list: anchored.list.clone(),
                close: std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                    let _ = this.update(cx, |this, cx| this.close_palette(window, cx));
                }),
            }
        });
        // Nothing runs any more: the list goes with the indicator.
        if self.operations_open.is_some() && self.shown_operations.is_empty() {
            cx.defer_in(window, |this, window, cx| this.close_palette(window, cx));
        }
        let open = self.operations_open.as_ref().map(|open| {
            let (closing, stopping) = (cx.weak_entity(), self.operations.clone());
            status_bar::OpenOperations {
                focus: open.focus.clone(),
                close: Rc::new(move |window: &mut Window, cx: &mut App| {
                    let _ = closing.update(cx, |this, cx| this.close_palette(window, cx));
                }),
                // A person's: the agent of the control API has no way to it (UI-10, AG-5).
                stop: Rc::new(move |id, _, _| {
                    stopping.stop(id);
                }),
            }
        });
        let operations = status_bar::OperationsBar {
            shown: &self.shown_operations,
            open,
        };
        let status_bar =
            status_bar::render(&self.shown_status, document, popup, operations, window, cx);
        let hover: notification_cards::Hover = {
            let this = cx.entity().downgrade();
            Rc::new(move |id: &str, hovered: bool, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.hover_notification(id, hovered, cx));
            })
        };
        let notifications =
            notification_cards::render(&self.shown_notifications, &self.notifications, hover, cx);
        div()
            .id(MAIN_WINDOW_ID)
            .test_support()
            .key_context(key_contexts::MAIN_WINDOW)
            .track_focus(&self.focus)
            .on_action(commands::run_in_window)
            .capture_key_down(give_up_a_drag)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            // The underlay of the cards (UI-16).
            .bg(crate::look::underlay(cx))
            // The text of the interface (UI-17): what sets no size of its own has this one.
            .text_size(crate::look::TEXT_SIZE)
            .text_color(cx.theme().foreground)
            .child(ignore_right_clicks())
            .child(title_bar::title_bar(
                self.title.clone().map(AnyView::into_any_element),
                window,
                cx,
            ))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(left)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(self.places.outer.clone()),
                    )
                    .children(right),
            )
            .child(status_bar)
            .children(notifications)
    }
}

/// What a palette does when it is closed, by a key, a command or a click outside of it.
fn palette_closed(palette: AnyView, cx: &mut App) {
    if let Ok(list) = palette.clone().downcast::<PickListView>() {
        list.update(cx, |list, _| list.closed());
    }
    if let Ok(prompt) = palette.clone().downcast::<TextPromptView>() {
        prompt.update(cx, |prompt, _| prompt.closed());
    }
    if let Ok(in_files) = palette.downcast::<search::FindInFiles>() {
        in_files.update(cx, |in_files, cx| in_files.closed(cx));
    }
}

/// Escape lets go of a tab that the mouse drags (UI-3): GPUI itself does it only with the button.
fn give_up_a_drag(event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    if event.keystroke.key == "escape" && cx.has_active_drag() {
        cx.stop_active_drag(window);
        cx.stop_propagation();
    }
}

/// The text fields of gpui-kit, also the ones of the palette, answer a right click with a menu of their
/// own. Its items are not in the registry, so there is no such menu (UI-4, docs/decisions/0016). This
/// has to be drawn before everything that could answer.
fn ignore_right_clicks() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |_, (), window, _| {
            window.on_mouse_event(|event: &MouseDownEvent, phase, _, cx| {
                if phase.capture() && event.button == MouseButton::Right {
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// Opens a window for `project` with `options`, such as [`main_window_options`] gives with the title of the
/// project (UI-8). Call after [`init`](crate::init).
pub fn open_main_window(
    project: PathBuf,
    services: MainWindowServices,
    options: WindowOptions,
    cx: &mut App,
) -> Result<(AnyWindowHandle, Entity<MainWindow>)> {
    gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| MainWindow::new(project, services, window, cx))
    })
}

/// Shows the main window of `project` in a window that is open already, in place of what it showed, such as
/// a project that waited for the user to look at it (REL-3). The window keeps its place, its title and its
/// id.
pub fn main_window_in(
    window: AnyWindowHandle,
    project: PathBuf,
    services: MainWindowServices,
    cx: &mut App,
) -> Result<Entity<MainWindow>> {
    window.update(cx, |_, window, cx| {
        let view = cx.new(|cx| MainWindow::new(project, services, window, cx));
        let root = view.clone();
        window.replace_root(cx, |window, cx| gpui_kit::base::Root::new(root, window, cx));
        view
    })
}

/// What a main window opens with: its size in the middle of the screen, the id of the application, the title
/// of the product, the title bar it draws itself where it does (UI-9). The size is the one of what the window
/// shows under the title bar of the system; the window that draws its title bar itself is that much higher.
pub fn main_window_options(cx: &App) -> WindowOptions {
    let mut initial = INITIAL_SIZE;
    initial.height += title_bar::drawn_under_the_title_bar(cx);
    let bounds = Bounds::centered(None, initial, cx);
    let options = WindowOptions {
        app_id: Some(webcyclone_core::APP_ID.into()),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        ..Default::default()
    };
    title_bar::window_options(options, &t!("main_window.title"), cx)
}

#[cfg(test)]
mod tests {
    // Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
    use gpui_kit::{TestAppContext, WindowBounds, px, size};

    use super::main_window_options;
    use crate::title_bar::TITLE_HEIGHT;

    /// QA-4: the title comes from the string resources; the id is the product's one. UI-9: on macOS the window
    /// draws its title bar, and is higher by it, so that what it shows under it has the size it had.
    #[gpui_kit::test]
    fn main_window_options_carry_the_title_the_size_and_the_app_id(cx: &mut TestAppContext) {
        let options = cx.update(|cx| main_window_options(cx));
        let is_mac = cx.update(|cx| cx.platform_info().is_mac());

        let titlebar = options.titlebar.expect("the window has a title bar");
        assert_eq!(titlebar.title.as_deref(), Some("WebCyclone"));
        assert_eq!(titlebar.appears_transparent, is_mac);
        assert_eq!(options.app_owns_titlebar_drag, is_mac);
        assert_eq!(options.app_id.as_deref(), Some("dev.webcyclone.app"));
        let Some(WindowBounds::Windowed(bounds)) = options.window_bounds else {
            panic!("the window opens neither maximized nor fullscreen");
        };
        let title = if is_mac { TITLE_HEIGHT } else { px(0.) };
        assert_eq!(bounds.size, size(px(1440.), px(900.) + title));
    }
}

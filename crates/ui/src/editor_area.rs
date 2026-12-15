//! The editor tabs of a window, in splits (UI-3).
//!
//! As probe B of step 1 found (`docs/plans/stage-2/report-step-1-probes.md`): the area is a dock of its own,
//! not locked and with the center only, and it is the center of the locked dock of the window, which keeps
//! the tool windows. A locked dock takes no drops and a dock ignores the panels of another one, so a tab
//! cannot get among the tool windows, nor a tool window among the tabs.
//!
//! Everything that changes the splits is a method here, and a command of the registry runs it; the mouse
//! does the same by dragging (docs/decisions/0016). The tab bar is ours: nothing in it is not a command.
//!
//! A tab of the area wraps the view it is given ([`AreaTab`]), so the area knows the type of its panels:
//! the dock removes a panel by its type, and a tab that the mouse dropped into another split says so.

use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc};

use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Axis, Context, Div, Entity, EntityId, EventEmitter,
    FocusHandle, Focusable, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    Pixels, Render, ScrollHandle, SharedString, Stateful, StatefulInteractiveElement as _,
    Styled as _, Subscription, TestSupportExt as _, WeakEntity, Window,
    base::{ResizeHandleContext, dock::DragPanel},
    component::{
        ActiveTheme as _, IconName, Placement, Selectable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        dock::{
            BasePanel, BasePanelView, DockArea, DockAreaRenderer, DockContext, DockPlacement,
            DockSkin, DropIndicator, InsertTarget, NodeId, PaneNode, PaneRef, Panel, PanelEvent,
            PanelHandle, PanelId, TabGroupContext, TabGroupRenderer, panel_handle,
        },
        h_flex,
        tab::{Tab, TabBar},
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use rust_i18n::t;
use webcyclone_core::api::commands::{Argument, Commands as _};

use crate::{commands::CommandRunner, icons};

/// Element id of the tab of a file in a tab bar of the editors.
pub fn editor_tab_id(name: &str) -> SharedString {
    format!("tab:{name}").into()
}

/// Element id of the button that closes the tab of a file.
pub fn close_tab_id(name: &str) -> SharedString {
    format!("close-tab:{name}").into()
}

/// Element id of what a tab shows, the editor of a file.
pub fn editor_view_id(name: &str) -> SharedString {
    format!("editor-view:{name}").into()
}

/// The splits and the tabs in them, by the names of what the tabs show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorLayout {
    Split {
        axis: Axis,
        children: Vec<EditorLayout>,
    },
    Tabs {
        names: Vec<String>,
        /// The tab in front.
        active: usize,
    },
}

impl EditorLayout {
    /// For people and tests: `[a b*] | ([c*] / [d*])`. `|` puts splits side by side, `/` one above the
    /// other, `*` marks the tab in front, `!` the one whose split has the focus. No tabs is an empty text.
    pub fn shape(&self, current: Option<&str>) -> String {
        match self {
            Self::Tabs { names, active } => {
                let tabs = names.iter().enumerate().map(|(index, name)| {
                    let in_front = if index == *active { "*" } else { "" };
                    let current = if Some(name.as_str()) == current {
                        "!"
                    } else {
                        ""
                    };
                    format!("{name}{in_front}{current}")
                });
                format!("[{}]", tabs.collect::<Vec<_>>().join(" "))
            }
            Self::Split { axis, children } => {
                let children = children.iter().map(|child| match child {
                    Self::Tabs { .. } => child.shape(current),
                    Self::Split { .. } => format!("({})", child.shape(current)),
                });
                let separator = match axis {
                    Axis::Horizontal => " | ",
                    Axis::Vertical => " / ",
                };
                children.collect::<Vec<_>>().join(separator)
            }
        }
    }
}

/// The command that the close button and the middle button of a tab run, with the name of the tab.
#[derive(Clone)]
struct CloseCommand {
    command: SharedString,
    argument: SharedString,
}

/// What the tab bars need from the area.
#[derive(Clone)]
struct TabActions {
    runner: CommandRunner,
    close: Rc<RefCell<Option<CloseCommand>>>,
    area: WeakEntity<EditorArea>,
}

impl TabActions {
    /// The tab the mouse clicked or dropped is the current one and has the focus.
    fn focus(&self, panel: PanelId, window: &mut Window, cx: &mut App) {
        let _ = self.area.update(cx, |area, cx| {
            area.current = Some(panel);
            area.focus_panel(panel, window, cx);
        });
    }

    fn close(&self, name: &str) {
        let Some(close) = self.close.borrow().clone() else {
            return; // nobody closes tabs: there are none
        };
        let argument = Argument::new(close.argument.to_string(), name);
        // The error is told to the user by the runner.
        let _ = self.runner.execute(close.command.into(), vec![argument]);
    }
}

/// The editor tabs of a window.
pub struct EditorArea {
    dock: Entity<DockArea>,
    /// The tab that had the focus last. Files open in its split, commands are about it.
    current: Option<PanelId>,
    focus: FocusHandle,
    /// By the entity of the view each one shows.
    tabs: HashMap<EntityId, Entity<AreaTab>>,
    subscriptions: HashMap<PanelId, [Subscription; 2]>,
    actions: TabActions,
}

impl EditorArea {
    pub(crate) fn new(runner: CommandRunner, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let actions = TabActions {
            runner,
            close: Rc::default(),
            area: cx.weak_entity(),
        };
        let dock = cx.new(|cx| {
            let renderer = Renderer {
                skin: DockSkin::new(cx),
                actions: actions.clone(),
            };
            DockArea::new("editors", None, window, cx).with_renderer(Rc::new(renderer))
        });
        Self {
            dock,
            current: None,
            focus: cx.focus_handle(),
            tabs: HashMap::new(),
            subscriptions: HashMap::new(),
            actions,
        }
    }

    /// Says which command closes a tab, and the name of its argument that names the tab.
    pub(crate) fn set_close_command(&self, command: &str, argument: &str) {
        *self.actions.close.borrow_mut() = Some(CloseCommand {
            command: SharedString::new(command),
            argument: SharedString::new(argument),
        });
    }

    /// Opens a tab in the split of the current one, in front of the others there, and moves the focus to
    /// it. A view that has a tab already gets it selected.
    pub(crate) fn open(
        &mut self,
        view: Arc<dyn BasePanelView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = view.view().entity_id();
        if self.tabs.contains_key(&key) {
            self.select(key, window, cx);
            return;
        }
        self.follow_focus(window, cx);
        let target = self.current_split(cx);
        let area = cx.weak_entity();
        let tab = cx.new(|_| AreaTab { inner: view, area });
        let id = PanelId::from(tab.entity_id());
        self.watch(&tab, window, cx);
        self.tabs.insert(key, tab.clone());
        self.dock.update(cx, |dock, cx| {
            // The dock adds to its first group only, in front of what is there.
            let first = dock.layout(DockPlacement::Center).and_then(|tree| {
                let first = first_group(tree.root())?;
                let PaneRef::Tabs { panels, active_ix } = tree.find_node(first)?.kind() else {
                    return None;
                };
                Some((first, panels.get(active_ix).copied()))
            });
            dock.add_panel_view(panel_handle(tab), DockPlacement::Center, None, window, cx);
            if let (Some(node), Some((first, in_front))) = (target, first)
                && node != first
            {
                let target = InsertTarget::Tabs {
                    node,
                    ix: None,
                    activate: true,
                };
                dock.move_panel(id, target, window, cx);
                if let Some(in_front) = in_front {
                    dock.select_panel(in_front, window, cx);
                }
            }
        });
        self.current = Some(id);
        self.focus_panel(id, window, cx);
    }

    /// Brings the tab of a view to the front of its split and moves the focus to it. `false` when there
    /// is no such tab.
    pub(crate) fn select(
        &mut self,
        view: EntityId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(tab) = self.tabs.get(&view) else {
            return false;
        };
        let id = PanelId::from(tab.entity_id());
        self.dock
            .update(cx, |dock, cx| dock.select_panel(id, window, cx));
        self.current = Some(id);
        self.focus_panel(id, window, cx);
        true
    }

    /// Closes the tab of a view. A split without tabs goes away. Whether the focus was in the area, the
    /// caller knows.
    pub(crate) fn close(&mut self, view: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.remove(&view) else {
            return;
        };
        let id = PanelId::from(tab.entity_id());
        self.subscriptions.remove(&id);
        // The tab next to it in its split comes to the front there; it is the current one now.
        let split = self.split_of(id, cx);
        self.dock
            .update(cx, |dock, cx| dock.remove_panel(tab, window, cx));
        if self.current == Some(id) {
            let next = split.and_then(|split| self.front_of(split, cx));
            self.current = next.or_else(|| self.first_front(cx));
        }
    }

    /// Whether the view has a tab.
    pub(crate) fn has_tab(&self, view: EntityId) -> bool {
        self.tabs.contains_key(&view)
    }

    /// How many tabs are open.
    pub fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    /// The view of the current tab.
    pub fn current_view(&self, cx: &App) -> Option<AnyView> {
        let tab = self.tab(self.current?, cx)?;
        Some(tab.read(cx).inner.view())
    }

    /// The views of the tabs in the split of the current one, in their order.
    pub fn views_in_current_split(&self, cx: &App) -> Vec<AnyView> {
        let Some(split) = self.current_split(cx) else {
            return Vec::new();
        };
        let tabs = self.tabs_of(split, cx).into_iter();
        tabs.map(|tab| tab.read(cx).inner.view()).collect()
    }

    /// Moves the focus to the current tab. `false` when there is none.
    pub(crate) fn focus_current(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let current = self.current.filter(|id| self.tab(*id, cx).is_some());
        let Some(id) = current.or_else(|| self.first_front(cx)) else {
            return false;
        };
        self.current = Some(id);
        self.focus_panel(id, window, cx);
        true
    }

    /// Whether a tab of the area has the focus.
    pub(crate) fn contains_focused(&self, window: &Window, cx: &App) -> bool {
        self.tabs
            .values()
            .any(|tab| tab.read(cx).focus_handle(cx).contains_focused(window, cx))
    }

    /// Moves the current tab into a new split beside its own one, on the side of `placement`. `false` when
    /// it is the only tab of its split, which stays where it is.
    pub fn split_and_move(
        &mut self,
        placement: Placement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.follow_focus(window, cx);
        let (Some(id), Some(node)) = (self.current, self.current_split(cx)) else {
            return false;
        };
        // The dock would take the only tab of a split out and put it back beside the place it left: the
        // same splits, but their sizes made anew.
        if self.tabs_of(node, cx).len() < 2 {
            return false;
        }
        let target = InsertTarget::Split {
            node,
            placement,
            size: None,
        };
        self.dock
            .update(cx, |dock, cx| dock.move_panel(id, target, window, cx));
        self.focus_panel(id, window, cx);
        true
    }

    /// Moves the current tab into the next split, in the order of the tree. Without another split it
    /// makes one on the right; the only tab there is stays where it is.
    pub fn move_to_next_split(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.follow_focus(window, cx);
        let Some(id) = self.current else {
            return false;
        };
        let Some(node) = self.next_split(cx) else {
            return self.split_and_move(Placement::Right, window, cx);
        };
        let target = InsertTarget::Tabs {
            node,
            ix: None,
            activate: true,
        };
        self.dock
            .update(cx, |dock, cx| dock.move_panel(id, target, window, cx));
        self.focus_panel(id, window, cx);
        true
    }

    /// Moves the focus to the tab in front of the next split. `false` when there is no other split.
    pub fn focus_next_split(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.follow_focus(window, cx);
        let Some(node) = self.next_split(cx) else {
            return false;
        };
        let Some(id) = self.front_of(node, cx) else {
            return false;
        };
        self.current = Some(id);
        self.focus_panel(id, window, cx);
        true
    }

    /// Moves the focus to the tab in front of the split before, in the order of the tree. `false` when
    /// there is no other split.
    pub fn focus_previous_split(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.follow_focus(window, cx);
        let Some(node) = self.split_beside(-1, cx) else {
            return false;
        };
        let Some(id) = self.front_of(node, cx) else {
            return false;
        };
        self.current = Some(id);
        self.focus_panel(id, window, cx);
        true
    }

    /// Brings the tab `step` tabs after the current one in its split to the front, around the end, and
    /// moves the focus to it. `false` when the split has one tab.
    pub fn select_neighbour(
        &mut self,
        step: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.follow_focus(window, cx);
        let (Some(current), Some(split)) = (self.current, self.current_split(cx)) else {
            return false;
        };
        let Some((panels, _)) = self.tree_node(split, cx) else {
            return false;
        };
        let Some(at) = panels.iter().position(|panel| *panel == current) else {
            return false;
        };
        if panels.len() < 2 {
            return false;
        }
        let next = (at as isize + step).rem_euclid(panels.len() as isize) as usize;
        let id = panels[next];
        self.dock
            .update(cx, |dock, cx| dock.select_panel(id, window, cx));
        self.current = Some(id);
        self.focus_panel(id, window, cx);
        true
    }

    /// The splits and the tabs, named by the tab names of their views.
    pub fn layout(&self, cx: &App) -> Option<EditorLayout> {
        let tree = self.dock.read(cx).layout(DockPlacement::Center)?;
        let layout = self.layout_of(tree.root(), cx);
        Some(layout).filter(
            |layout| !matches!(layout, EditorLayout::Tabs { names, .. } if names.is_empty()),
        )
    }

    /// [`EditorLayout::shape`] with the current tab marked.
    pub fn shape(&self, cx: &App) -> String {
        let current = self.current.and_then(|id| self.tab(id, cx));
        let current = current.and_then(|tab| tab.read(cx).name(cx));
        let layout = self.layout(cx);
        layout.map_or_else(String::new, |layout| layout.shape(current.as_deref()))
    }

    fn layout_of(&self, node: &PaneNode, cx: &App) -> EditorLayout {
        match node.kind() {
            PaneRef::Tabs { panels, active_ix } => EditorLayout::Tabs {
                names: panels
                    .iter()
                    .map(|id| {
                        let tab = self.tab(*id, cx);
                        let name = tab.and_then(|tab| tab.read(cx).name(cx));
                        name.map(String::from).unwrap_or_default()
                    })
                    .collect(),
                active: active_ix,
            },
            PaneRef::Split { axis, children, .. } => {
                let mut children: Vec<_> = children
                    .iter()
                    .map(|child| self.layout_of(child, cx))
                    .collect();
                // The root of a dock is always a split: of one thing it is that thing.
                if children.len() == 1 {
                    return children.remove(0);
                }
                EditorLayout::Split { axis, children }
            }
        }
    }

    /// The tab with the focus is the current one. GPUI tells about the focus with the next frame, and only
    /// an active window, so whatever depends on it looks first.
    fn follow_focus(&mut self, window: &Window, cx: &App) {
        let focused = self.tabs.values().find(|tab| {
            let focus = tab.read(cx).focus_handle(cx);
            focus.contains_focused(window, cx)
        });
        if let Some(tab) = focused {
            self.current = Some(PanelId::from(tab.entity_id()));
        }
    }

    fn watch(&mut self, tab: &Entity<AreaTab>, window: &mut Window, cx: &mut Context<Self>) {
        let id = PanelId::from(tab.entity_id());
        let focus = tab.read(cx).focus_handle(cx);
        let subscriptions = [
            cx.on_focus_in(&focus, window, move |this, _, _| this.current = Some(id)),
            // Also when the mouse has dropped it into another split. The dock gives it the focus only when
            // the split was another one.
            cx.subscribe_in(tab, window, move |this, _, _: &Joined, window, cx| {
                this.current = Some(id);
                this.focus_panel(id, window, cx);
            }),
        ];
        self.subscriptions.insert(id, subscriptions);
    }

    fn tab(&self, id: PanelId, cx: &App) -> Option<Entity<AreaTab>> {
        let view = self.dock.read(cx).panel(id)?.view();
        view.downcast().ok()
    }

    /// GPUI tells about the focus only an active window, so the area says itself which tab is current.
    fn focus_panel(&self, id: PanelId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.tab(id, cx) {
            let focus = tab.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            cx.emit(CurrentTab(tab.read(cx).inner.view()));
        }
    }

    /// The split of the current tab, or the first one.
    fn current_split(&self, cx: &App) -> Option<NodeId> {
        let tree = self.dock.read(cx).layout(DockPlacement::Center)?;
        let current = self
            .current
            .and_then(|current| tree.find_panel_node(current));
        current.or_else(|| first_group(tree.root()))
    }

    fn split_of(&self, id: PanelId, cx: &App) -> Option<NodeId> {
        let tree = self.dock.read(cx).layout(DockPlacement::Center)?;
        tree.find_panel_node(id)
    }

    fn splits(&self, cx: &App) -> Vec<NodeId> {
        let mut splits = Vec::new();
        if let Some(tree) = self.dock.read(cx).layout(DockPlacement::Center) {
            tree.root().walk(&mut |node| {
                if let PaneRef::Tabs { panels, .. } = node.kind()
                    && !panels.is_empty()
                {
                    splits.push(node.id());
                }
            });
        }
        splits
    }

    fn next_split(&self, cx: &App) -> Option<NodeId> {
        self.split_beside(1, cx)
    }

    /// The split `step` splits after the current one in the order of the tree, around the end; `None`
    /// when it is the current one.
    fn split_beside(&self, step: isize, cx: &App) -> Option<NodeId> {
        let current = self.current_split(cx)?;
        let splits = self.splits(cx);
        let at = splits.iter().position(|split| *split == current)?;
        let next = (at as isize + step).rem_euclid(splits.len() as isize) as usize;
        let next = splits[next];
        (next != current).then_some(next)
    }

    fn tree_node(&self, node: NodeId, cx: &App) -> Option<(Vec<PanelId>, usize)> {
        let tree = self.dock.read(cx).layout(DockPlacement::Center)?;
        match tree.find_node(node)?.kind() {
            PaneRef::Tabs { panels, active_ix } => Some((panels.to_vec(), active_ix)),
            PaneRef::Split { .. } => None,
        }
    }

    fn front_of(&self, split: NodeId, cx: &App) -> Option<PanelId> {
        let (panels, active) = self.tree_node(split, cx)?;
        panels.get(active).copied()
    }

    fn first_front(&self, cx: &App) -> Option<PanelId> {
        let first = self.splits(cx).first().copied()?;
        self.front_of(first, cx)
    }

    fn tabs_of(&self, split: NodeId, cx: &App) -> Vec<Entity<AreaTab>> {
        let (panels, _) = self.tree_node(split, cx).unwrap_or_default();
        panels
            .into_iter()
            .filter_map(|id| self.tab(id, cx))
            .collect()
    }
}

fn first_group(node: &PaneNode) -> Option<NodeId> {
    match node.kind() {
        PaneRef::Tabs { .. } => Some(node.id()),
        PaneRef::Split { children, .. } => children.iter().find_map(first_group),
    }
}

impl EventEmitter<PanelEvent> for EditorArea {}

/// The focus went to the tab of this view on purpose: a command, the mouse, a file that was opened.
pub struct CurrentTab(pub AnyView);

impl EventEmitter<CurrentTab> for EditorArea {}

impl Focusable for EditorArea {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// In the center of the dock of the window.
impl BasePanel for EditorArea {
    fn panel_name(&self) -> &'static str {
        EDITOR_AREA
    }
}

impl Panel for EditorArea {
    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl Render for EditorArea {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id(EDITOR_AREA_ID)
            .test_support()
            .size_full()
            .track_focus(&self.focus)
            .child(self.dock.clone())
    }
}

pub(crate) const EDITOR_AREA: &str = "EditorArea";
/// Element id of the title in a tab: the name of the file and its marks.
pub const EDITOR_TAB_TITLE_ID: &str = "editor-tab-title";
/// Element id of the area.
pub const EDITOR_AREA_ID: &str = "editor-area";

/// The tab got into a group: it was opened, or dropped there from another one.
struct Joined;

/// A tab of the area: the view it is given, under a type the area knows.
pub(crate) struct AreaTab {
    inner: Arc<dyn BasePanelView>,
    area: WeakEntity<EditorArea>,
}

impl AreaTab {
    /// The name of what it shows: the path of a file.
    fn name(&self, cx: &App) -> Option<SharedString> {
        PanelHandle::of(&self.inner)?.tab_name(cx)
    }
}

impl EventEmitter<PanelEvent> for AreaTab {}
impl EventEmitter<Joined> for AreaTab {}

impl Focusable for AreaTab {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.inner.focus_handle(cx)
    }
}

impl BasePanel for AreaTab {
    fn panel_name(&self) -> &'static str {
        "EditorTab"
    }

    /// The dock tells it a tick after the change. That a tab comes to the front of its split does not make
    /// it the current one of the area, of which there is one: the view hears it only then.
    fn set_active(&mut self, active: bool, window: &mut Window, cx: &mut Context<Self>) {
        let me = PanelId::from(cx.entity_id());
        let current = self.area.upgrade().and_then(|area| area.read(cx).current);
        if !active || current.is_none_or(|current| current == me) {
            self.inner.set_active(active, window, cx);
        }
    }

    fn on_added_to(
        &mut self,
        _: WeakEntity<gpui_kit::base::dock::TabGroup>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.emit(Joined);
    }

    fn on_removed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.inner.on_removed(window, cx);
    }
}

impl Panel for AreaTab {
    fn tab_name(&self, cx: &App) -> Option<SharedString> {
        self.name(cx)
    }

    fn title(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = PanelHandle::of(&self.inner).map(|inner| inner.title(window, cx));
        div().id(EDITOR_TAB_TITLE_ID).test_support().children(title)
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl Render for AreaTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.name(cx).unwrap_or_default();
        div()
            .id(editor_view_id(&name))
            .test_support()
            .size_full()
            .child(self.inner.view())
    }
}

/// The skin of gpui-kit with tab bars of our own.
struct Renderer {
    skin: Rc<DockSkin>,
    actions: TabActions,
}

impl DockAreaRenderer for Renderer {
    fn frame(&self, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        self.skin.frame(window, cx)
    }

    fn split_frame(
        &self,
        node: NodeId,
        axis: Axis,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        self.skin.split_frame(node, axis, window, cx)
    }

    fn center_frame(&self, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        self.skin.center_frame(window, cx)
    }

    fn render_split_handle(
        &self,
        handle: &ResizeHandleContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        self.skin.render_split_handle(handle, window, cx)
    }

    fn closed_dock_extent(&self, placement: DockPlacement) -> Pixels {
        self.skin.closed_dock_extent(placement)
    }

    fn render_dock(
        &self,
        dock: &DockContext,
        content: AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        self.skin.render_dock(dock, content, window, cx)
    }

    fn tab_group_renderer(&self) -> Rc<dyn TabGroupRenderer> {
        Rc::new(Tabs {
            skin: self.skin.tab_group_renderer(),
            actions: self.actions.clone(),
            scroll: ScrollHandle::new(),
            in_front: RefCell::new(None),
        })
    }
}

/// The tab bar of one split: the tabs can be dragged and take drops.
struct Tabs {
    skin: Rc<dyn TabGroupRenderer>,
    actions: TabActions,
    scroll: ScrollHandle,
    /// The tab in front in the last frame: another one is scrolled into view.
    in_front: RefCell<Option<usize>>,
}

/// What follows the pointer.
struct Preview(SharedString);

impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py_1()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().tab_active)
            .text_color(cx.theme().tab_active_foreground)
            .opacity(0.8)
            .child(self.0.clone())
    }
}

/// Where a tab that is dropped on another one goes: before it, as the line at its left edge shows. The
/// dock takes the tab out first, and the tabs after it move by one.
fn slot(dragged: &DragPanel, group: &TabGroupContext, over: usize, cx: &App) -> usize {
    let mut panels = group.panels().iter();
    let from = panels.position(|panel| panel.panel_id(cx) == dragged.panel());
    match from {
        Some(from) if from < over => over - 1,
        _ => over,
    }
}

impl TabGroupRenderer for Tabs {
    /// The frame of the skin handles the actions of its menu, there is no menu here.
    fn frame(&self, _: &TabGroupContext, _: &mut Window, cx: &mut App) -> Stateful<Div> {
        div().id("split").bg(cx.theme().background)
    }

    fn content_frame(
        &self,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        self.skin.content_frame(group, window, cx)
    }

    fn render_tab_bar(
        &self,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let active = group.active_ix();
        if self.in_front.replace(Some(active)) != Some(active) {
            self.scroll.scroll_to_item(active);
        }
        let count = group.panels().len();
        let tabs = group.panels().iter().enumerate().map(|(index, panel)| {
            let handle = PanelHandle::of(panel);
            let name = handle.and_then(|handle| handle.tab_name(cx));
            let name = name.unwrap_or_default();
            let title = handle.map(|handle| handle.title(window, cx));
            let icon = icons::file_picture(&name).element(cx).small();
            // The dock answers for any tab, also for the last one that has nowhere to go.
            let drag = group.is_draggable().then(|| group.drag_panel(index, cx));
            let (on_click, on_drop) = (group.clone(), group.clone());
            let id = panel.panel_id(cx);
            let (clicked, dropped) = (self.actions.clone(), self.actions.clone());
            let (closing, middle) = (self.actions.clone(), self.actions.clone());
            let (close_name, middle_name, preview) = (name.clone(), name.clone(), name.clone());
            let close = Button::new(close_tab_id(&name))
                .icon(IconName::Close)
                .xsmall()
                .ghost()
                .tab_stop(false)
                .tooltip(t!("editor_area.close").into_owned())
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    closing.close(&close_name);
                });
            let content = h_flex()
                .id(editor_tab_id(&name))
                .test_support()
                // The tab of gpui-kit has a size of its own (UI-17).
                .text_size(crate::look::TEXT_SIZE)
                .aria_label(name.clone())
                .gap_1()
                .child(icon)
                .children(title);
            Tab::new()
                .child(content)
                .suffix(close)
                .selected(index == active)
                // The tab itself takes the focus otherwise, and keeps it when nothing comes of the press.
                .capture_any_mouse_down(|_, window, _| window.prevent_default())
                .on_mouse_down(MouseButton::Middle, move |_, _, cx| {
                    cx.stop_propagation();
                    middle.close(&middle_name);
                })
                .on_click(move |_, window, cx| {
                    on_click.select_tab(index, window, cx);
                    // The dock does it only when another tab comes to the front.
                    clicked.focus(id, window, cx);
                })
                .when_some(drag.flatten(), |tab, drag| {
                    tab.on_drag(drag, move |drag, offset, _, cx| {
                        cx.stop_propagation();
                        drag.set_drag_offset(offset);
                        cx.new(|_| Preview(preview.clone()))
                    })
                })
                .drag_over::<DragPanel>(|style, _, _, cx| {
                    style.border_l_2().border_color(cx.theme().drag_border)
                })
                .on_drop(move |drag: &DragPanel, window, cx| {
                    let slot = slot(drag, &on_drop, index, cx);
                    on_drop.drop_panel(drag.clone(), Some(slot), true, window, cx);
                    dropped.focus(drag.panel(), window, cx);
                })
        });
        let tabs: Vec<_> = tabs.collect();
        let (after, dropped) = (group.clone(), self.actions.clone());
        // The first tab keeps off the rounded corner of the card of the editors (UI-16).
        let bar = TabBar::new("tab-bar")
            .track_scroll(&self.scroll)
            .prefix(div().flex_none().w(crate::look::EDITOR_TABS_INSET))
            .children(tabs);
        // `TabBar::last_empty_space` is drawn only when the bar has a suffix, and does not fill it. A drop
        // goes to the innermost element under the pointer that takes it, so this is everything in the bar
        // but the tabs.
        div()
            .id("tabs")
            .test_support()
            .ml(px(-1.))
            .child(bar)
            .drag_over::<DragPanel>(|style, _, _, cx| style.bg(cx.theme().drop_target))
            .on_drop(move |drag: &DragPanel, window, cx| {
                let slot = slot(drag, &after, count, cx);
                after.drop_panel(drag.clone(), Some(slot), true, window, cx);
                dropped.focus(drag.panel(), window, cx);
            })
            .into_any_element()
    }

    fn render_active_panel(
        &self,
        panel: AnyView,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        self.skin.render_active_panel(panel, group, window, cx)
    }

    fn render_drop_indicator(
        &self,
        indicator: DropIndicator,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        self.skin.render_drop_indicator(indicator, window, cx)
    }
}

//! Probe B (UI-3): editor tabs in splits, on the dock of gpui-kit 0.11.0.
//!
//! [`EditorArea`] is a dock of its own that is not locked and has only the center. It stands in the
//! center of the dock of the window, which stays locked and keeps the tool windows, see [`Shell`]. A
//! locked dock takes no drops, and a dock ignores panels of another one, so an editor tab cannot get
//! among the tool windows and the other way round.
//!
//! The tab bar is ours ([`Tabs`]), as in the product: there is nothing in it that is not a command.
//! The drops on the content of a split, on its edges too, are handled by the dock itself.

use std::{collections::HashMap, rc::Rc, sync::Arc};

use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Axis, Context, Div, Empty, Entity, EventEmitter,
    FocusHandle, Focusable, InteractiveElement as _, IntoElement, KeyContext, ParentElement as _,
    Pixels, Render, ScrollHandle, SharedString, Stateful, StatefulInteractiveElement as _,
    Styled as _, Subscription, TestSupportExt as _, WeakEntity, Window,
    base::{ResizeHandleContext, dock::DragPanel},
    component::{
        ActiveTheme as _, Placement, Selectable as _,
        dock::{
            BasePanel, BasePanelView, DockArea, DockAreaRenderer, DockContext, DockLayout,
            DockPlacement, DockSkin, DropIndicator, InsertTarget, NodeId, PaneNode, PaneRef, Panel,
            PanelEvent, PanelHandle, PanelId, PanelInfo, PanelState, TabGroupContext,
            TabGroupRenderer, panel_handle,
        },
        h_flex,
        input::{Editor, EditorState},
        tab::{Tab, TabBar},
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

/// Splits and tabs as data: what is saved and opened again.
#[derive(Clone, Debug, PartialEq)]
pub enum Layout {
    Split {
        axis: Axis,
        children: Vec<(Layout, Option<Pixels>)>,
    },
    Tabs {
        paths: Vec<String>,
        active: usize,
    },
}

/// One file in one split.
pub struct EditorTab {
    path: SharedString,
    editor: Entity<EditorState>,
}

/// The tab got into a group: it was opened, or dragged from another one.
struct Joined;

impl EditorTab {
    pub fn new(path: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let text = format!("// {path}\n");
        Self {
            path: path.to_owned().into(),
            editor: cx.new(|cx| {
                EditorState::new(window, cx)
                    .line_number(true)
                    .default_value(text)
            }),
        }
    }

    pub fn path(&self) -> &str {
        &self.path
    }
}

impl EventEmitter<PanelEvent> for EditorTab {}
impl EventEmitter<Joined> for EditorTab {}

impl Focusable for EditorTab {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.editor.read(cx).focus_handle(cx)
    }
}

impl BasePanel for EditorTab {
    fn panel_name(&self) -> &'static str {
        "Editor"
    }

    fn on_added_to(
        &mut self,
        _: WeakEntity<gpui_kit::base::dock::TabGroup>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.emit(Joined);
    }

    fn dump(&self, _: &App) -> PanelState {
        PanelState {
            info: PanelInfo::panel(self.path.as_ref().into()),
            ..PanelState::new("Editor")
        }
    }
}

impl Panel for EditorTab {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.path.clone()
    }
}

impl Render for EditorTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context("editor")
            .size_full()
            .child(Editor::new(&self.editor).appearance(false).size_full())
    }
}

/// The editor tabs of a window, in splits.
///
/// Everything that changes them is a method here, so that commands of the registry can run it. The
/// mouse does the same by dragging.
pub struct EditorArea {
    dock: Entity<DockArea>,
    /// The tab that had the focus last. Its split is where files open.
    current: Option<PanelId>,
    focus: FocusHandle,
    tabs: HashMap<PanelId, [Subscription; 2]>,
}

impl EditorArea {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let dock = cx.new(|cx| {
            let renderer = Renderer {
                skin: DockSkin::new(cx),
                tabs: |skin| Rc::new(Tabs::new(skin)),
            };
            DockArea::new("editors", None, window, cx).with_renderer(Rc::new(renderer))
        });
        Self {
            dock,
            current: None,
            focus: cx.focus_handle(),
            tabs: HashMap::new(),
        }
    }

    /// Opens a file in the current split, or shows the tab it has there already.
    pub fn open(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.follow_focus(window, cx);
        let target = self.current_split(cx);
        if let Some(target) = target {
            let tabs = self.tabs_of(target, cx);
            if let Some(open) = tabs.into_iter().find(|tab| tab.read(cx).path() == path) {
                self.focus_tab(&open, window, cx);
                return;
            }
        }
        let tab = self.new_tab(path, window, cx);
        let id = PanelId::from(tab.entity_id());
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
    }

    /// Closes the current tab. A split without tabs goes away.
    pub fn close_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.follow_focus(window, cx);
        let Some(tab) = self.current_tab(cx) else {
            return;
        };
        self.tabs.remove(&PanelId::from(tab.entity_id()));
        self.dock
            .update(cx, |dock, cx| dock.remove_panel(tab, window, cx));
        self.follow_focus(window, cx);
    }

    /// Moves the current tab into a new split beside its own one. `false` when it is alone there.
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
        true
    }

    /// Moves the current tab to the next split, in the order of the tree.
    pub fn move_to_next_split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.follow_focus(window, cx);
        let (Some(id), Some(node)) = (self.current, self.next_split(cx)) else {
            return;
        };
        let target = InsertTarget::Tabs {
            node,
            ix: None,
            activate: true,
        };
        self.dock
            .update(cx, |dock, cx| dock.move_panel(id, target, window, cx));
    }

    /// Moves the focus to the tab in front of the next split.
    pub fn focus_next_split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.follow_focus(window, cx);
        let Some(node) = self.next_split(cx) else {
            return;
        };
        let active = match self.tree_node(node, cx) {
            Some((panels, active)) => panels.get(active).copied(),
            None => None,
        };
        if let Some(tab) = active.and_then(|id| self.tab(id, cx)) {
            self.focus_tab(&tab, window, cx);
        }
    }

    pub fn layout(&self, cx: &App) -> Layout {
        layout_of(&self.dock.read(cx).dump(cx).center)
    }

    /// Replaces everything.
    pub fn restore(&mut self, layout: &Layout, window: &mut Window, cx: &mut Context<Self>) {
        self.tabs.clear();
        self.current = None;
        let layout = self.build(layout, window, cx);
        self.dock
            .update(cx, |dock, cx| dock.set_center(layout, window, cx));
    }

    /// The tab commands are about.
    pub fn current_tab(&self, cx: &App) -> Option<Entity<EditorTab>> {
        self.tab(self.current?, cx)
    }

    /// The tab with the focus is the current one. GPUI reports the focus with the next frame, and only
    /// to an active window, so whatever depends on it looks first.
    fn follow_focus(&mut self, window: &Window, cx: &App) {
        let mut tabs = self.tabs.keys().copied();
        let focused = tabs.find(|id| {
            let tab = self.tab(*id, cx);
            tab.is_some_and(|tab| tab.read(cx).focus_handle(cx).is_focused(window))
        });
        self.current = focused.or(self.current);
    }

    fn build(
        &mut self,
        layout: &Layout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> DockLayout {
        match layout {
            Layout::Split { axis, children } => {
                let split = match axis {
                    Axis::Horizontal => DockLayout::h_split(),
                    Axis::Vertical => DockLayout::v_split(),
                };
                children.iter().fold(split, |split, (child, size)| {
                    split.child(self.build(child, window, cx), *size)
                })
            }
            Layout::Tabs { paths, active } => {
                let tabs = paths.iter().fold(DockLayout::tabs(), |tabs, path| {
                    let tab = self.new_tab(path, window, cx);
                    tabs.panel_view(panel_handle(tab), cx)
                });
                tabs.active_index(*active)
            }
        }
    }

    fn new_tab(
        &mut self,
        path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<EditorTab> {
        let tab = cx.new(|cx| EditorTab::new(path, window, cx));
        let id = PanelId::from(tab.entity_id());
        let focus = tab.read(cx).focus_handle(cx);
        let subscriptions = [
            cx.on_focus_in(&focus, window, move |this, _, _| this.current = Some(id)),
            // Also when the mouse has dropped it into another split.
            cx.subscribe_in(&tab, window, move |this, tab, _: &Joined, window, cx| {
                this.current = Some(id);
                let focus = tab.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
            }),
        ];
        self.tabs.insert(id, subscriptions);
        tab
    }

    fn tab(&self, id: PanelId, cx: &App) -> Option<Entity<EditorTab>> {
        let view = self.dock.read(cx).panel(id)?.view();
        view.downcast().ok()
    }

    fn focus_tab(&self, tab: &Entity<EditorTab>, window: &mut Window, cx: &mut Context<Self>) {
        let id = PanelId::from(tab.entity_id());
        self.dock
            .update(cx, |dock, cx| dock.select_panel(id, window, cx));
        let focus = tab.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    }

    /// The split of the current tab, or the first one.
    fn current_split(&self, cx: &App) -> Option<NodeId> {
        let tree = self.dock.read(cx).layout(DockPlacement::Center)?;
        let current = self
            .current
            .and_then(|current| tree.find_panel_node(current));
        current.or_else(|| first_group(tree.root()))
    }

    fn next_split(&self, cx: &App) -> Option<NodeId> {
        let current = self.current_split(cx)?;
        let tree = self.dock.read(cx).layout(DockPlacement::Center)?;
        let mut splits = Vec::new();
        tree.root().walk(&mut |node| {
            if matches!(node.kind(), PaneRef::Tabs { .. }) {
                splits.push(node.id());
            }
        });
        let at = splits.iter().position(|split| *split == current)?;
        Some(splits[(at + 1) % splits.len()])
    }

    fn tree_node(&self, node: NodeId, cx: &App) -> Option<(Vec<PanelId>, usize)> {
        let tree = self.dock.read(cx).layout(DockPlacement::Center)?;
        match tree.find_node(node)?.kind() {
            PaneRef::Tabs { panels, active_ix } => Some((panels.to_vec(), active_ix)),
            PaneRef::Split { .. } => None,
        }
    }

    fn tabs_of(&self, split: NodeId, cx: &App) -> Vec<Entity<EditorTab>> {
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

/// A split of one thing is that thing: the root of the dock is always a split.
fn layout_of(state: &PanelState) -> Layout {
    match &state.info {
        PanelInfo::Stack { sizes, .. } => {
            let sizes = sizes.iter().copied().map(Some);
            let children = state.children.iter().map(layout_of);
            let mut children: Vec<_> = children.zip(sizes).collect();
            if children.len() == 1
                && let Some((only, _)) = children.pop()
            {
                return only;
            }
            let axis = state.info.axis().unwrap_or(Axis::Horizontal);
            Layout::Split { axis, children }
        }
        PanelInfo::Tabs { active_index } => {
            let paths = state.children.iter().map(|tab| match &tab.info {
                PanelInfo::Panel(path) => path.as_str().unwrap_or_default().to_owned(),
                PanelInfo::Stack { .. } | PanelInfo::Tabs { .. } => String::new(),
            });
            Layout::Tabs {
                paths: paths.collect(),
                active: *active_index,
            }
        }
        PanelInfo::Panel(_) => Layout::Tabs {
            paths: Vec::new(),
            active: 0,
        },
    }
}

impl EventEmitter<PanelEvent> for EditorArea {}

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

impl Panel for EditorArea {}

impl Render for EditorArea {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .track_focus(&self.focus)
            .child(self.dock.clone())
    }
}

const EDITOR_AREA: &str = "EditorArea";

/// The skin of gpui-kit with tab bars of our own.
struct Renderer {
    skin: Rc<DockSkin>,
    tabs: fn(Rc<dyn TabGroupRenderer>) -> Rc<dyn TabGroupRenderer>,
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
        (self.tabs)(self.skin.tab_group_renderer())
    }
}

/// The tab bar of one split: the tabs can be dragged and take drops.
struct Tabs {
    skin: Rc<dyn TabGroupRenderer>,
    scroll: ScrollHandle,
}

impl Tabs {
    fn new(skin: Rc<dyn TabGroupRenderer>) -> Self {
        Self {
            skin,
            scroll: ScrollHandle::new(),
        }
    }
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

/// Element id of a tab.
pub fn tab_id(path: &str) -> SharedString {
    format!("tab:{path}").into()
}

fn path_of(panel: &Arc<dyn BasePanelView>, cx: &App) -> SharedString {
    let tab = panel.view().downcast::<EditorTab>();
    tab.map_or_else(|_| SharedString::default(), |tab| tab.read(cx).path.clone())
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

    fn render_tab_bar(&self, group: &TabGroupContext, _: &mut Window, cx: &mut App) -> AnyElement {
        let active = group.active_ix();
        let count = group.panels().len();
        let tabs = group.panels().iter().enumerate().map(|(index, panel)| {
            let path = path_of(panel, cx);
            // The dock answers for any tab, also for the last one that has nowhere to go.
            let drag = group.is_draggable().then(|| group.drag_panel(index, cx));
            let (on_click, on_drop) = (group.clone(), group.clone());
            let (title, focus) = (path.clone(), panel.focus_handle(cx));
            let content = div().id(tab_id(&path)).test_support().child(path.clone());
            Tab::new()
                .child(content)
                .selected(index == active)
                // The tab itself takes the focus otherwise, and keeps it when nothing comes of the press.
                .capture_any_mouse_down(|_, window, _| window.prevent_default())
                .on_click(move |_, window, cx| {
                    on_click.select_tab(index, window, cx);
                    // The dock does it only when another tab comes to the front.
                    window.focus(&focus, cx);
                })
                .when_some(drag.flatten(), |tab, drag| {
                    tab.on_drag(drag, move |drag, offset, _, cx| {
                        cx.stop_propagation();
                        drag.set_drag_offset(offset);
                        cx.new(|_| Preview(title.clone()))
                    })
                })
                .drag_over::<DragPanel>(|style, _, _, cx| {
                    style.border_l_2().border_color(cx.theme().drag_border)
                })
                .on_drop(move |drag: &DragPanel, window, cx| {
                    let slot = slot(drag, &on_drop, index, cx);
                    on_drop.drop_panel(drag.clone(), Some(slot), true, window, cx);
                })
        });
        let tabs: Vec<_> = tabs.collect();
        let after = group.clone();
        let bar = TabBar::new("tab-bar")
            .track_scroll(&self.scroll)
            .children(tabs);
        // `TabBar::last_empty_space` is drawn only when the bar has a suffix, and does not fill it. A
        // drop goes to the innermost element under the pointer that takes it, so this is everything in
        // the bar but the tabs.
        div()
            .id("tabs")
            .test_support()
            .child(bar)
            .drag_over::<DragPanel>(|style, _, _, cx| style.bg(cx.theme().drop_target))
            .on_drop(move |drag: &DragPanel, window, cx| {
                let slot = slot(drag, &after, count, cx);
                after.drop_panel(drag.clone(), Some(slot), true, window, cx);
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

/// The window: tool windows in a locked dock, the editors in its center.
pub struct Shell {
    dock: Entity<DockArea>,
    editors: Entity<EditorArea>,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editors = cx.new(|cx| EditorArea::new(window, cx));
        let dock = cx.new(|cx| {
            let renderer = Renderer {
                skin: DockSkin::new(cx),
                tabs: |skin| Rc::new(Outer { skin }),
            };
            DockArea::new("window", None, window, cx).with_renderer(Rc::new(renderer))
        });
        let tool_window = |title: &'static str, cx: &mut Context<Self>| {
            panel_handle(cx.new(|cx| ToolWindow {
                title,
                focus: cx.focus_handle(),
            }))
        };
        let project = tool_window("Project", cx);
        let problems = tool_window("Problems", cx);
        let center = panel_handle(editors.clone());
        dock.update(cx, |dock, cx| {
            dock.set_locked(true, window, cx);
            dock.add_panel_view(center, DockPlacement::Center, None, window, cx);
            dock.add_panel_view(project, DockPlacement::Left, Some(px(200.)), window, cx);
            dock.add_panel_view(problems, DockPlacement::Bottom, Some(px(120.)), window, cx);
        });
        Self { dock, editors }
    }

    pub fn editors(&self) -> &Entity<EditorArea> {
        &self.editors
    }

    pub fn dock(&self) -> &Entity<DockArea> {
        &self.dock
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .key_context(KeyContext::parse("main-window").unwrap_or_default())
            .text_color(cx.theme().foreground)
            .child(self.dock.clone())
    }
}

struct ToolWindow {
    title: &'static str,
    focus: FocusHandle,
}

impl EventEmitter<PanelEvent> for ToolWindow {}

impl Focusable for ToolWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for ToolWindow {
    fn panel_name(&self) -> &'static str {
        self.title
    }
}

impl Panel for ToolWindow {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.title
    }
}

impl Render for ToolWindow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id(self.title)
            .test_support()
            .track_focus(&self.focus)
            .key_context("tool-window")
            .size_full()
            .p_2()
            .child(format!("{} content", self.title))
    }
}

/// The tab bars of the dock of the window: none over the editors, plain titles over tool windows.
struct Outer {
    skin: Rc<dyn TabGroupRenderer>,
}

impl TabGroupRenderer for Outer {
    fn frame(&self, _: &TabGroupContext, _: &mut Window, cx: &mut App) -> Stateful<Div> {
        div().id("tab-group").bg(cx.theme().background)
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
        let mut panels = group.panels().iter();
        if panels.any(|panel| panel.panel_name(cx) == EDITOR_AREA) {
            return Empty.into_any_element();
        }
        let titles = group.panels().iter().filter_map(|panel| {
            let panel = PanelHandle::of(panel)?;
            Some(panel.title(window, cx))
        });
        let titles: Vec<_> = titles.collect();
        h_flex()
            .px_2()
            .gap_2()
            .h_8()
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().tab_bar)
            .children(titles)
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

    /// Never: the dock is locked. It would be a place where a tab cannot be dropped.
    fn render_drop_indicator(
        &self,
        _: DropIndicator,
        _: &mut Window,
        _: &mut App,
    ) -> Option<AnyElement> {
        let indicator = div().id(TOOL_WINDOW_DROP).test_support();
        Some(indicator.into_any_element())
    }
}

const TOOL_WINDOW_DROP: &str = "tool-window-drop";

#[cfg(test)]
mod tests;

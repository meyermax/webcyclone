//! The main window: editor tabs in the center, tool windows around them.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, Result, Size,
    Styled as _, Subscription, TestSupportExt as _, TitlebarOptions, Window, WindowBounds,
    WindowOptions,
    component::{
        ActiveTheme as _,
        dock::{
            BasePanelView, DockArea, DockPlacement, DockSkin, DockToggleEvent, PaneRef, PanelId,
            PanelStyle, panel_handle,
        },
    },
    div, px, size,
};
use rust_i18n::t;
use webcyclone_core::{
    Calls, Change, Changes, ContributionId, ExtensionPoint, Registry,
    api::tool_windows::{Location, ToolWindow},
};

use crate::{
    key_contexts,
    tool_windows::{Pending, ToolWindowPanel, ToolWindowRequests},
};

/// Element id of the root view.
pub const MAIN_WINDOW_ID: &str = "main-window";

const INITIAL_SIZE: Size<Pixels> = size(px(1440.), px(900.));
const SIDE_DOCK_SIZE: Pixels = px(280.);
const BOTTOM_DOCK_SIZE: Pixels = px(200.);

/// What a main window works with.
pub struct MainWindowServices {
    pub registry: Registry,
    pub calls: Calls,
    /// From [`tool_windows`](crate::tool_windows).
    pub tool_windows: ToolWindowRequests,
}

/// The root view of a project window.
pub struct MainWindow {
    project: PathBuf,
    registry: Registry,
    calls: Calls,
    focus: FocusHandle,
    dock: Entity<DockArea>,
    tool_windows: Vec<ShownToolWindow>,
    _subscription: Subscription,
}

/// A contribution and its panel.
struct ShownToolWindow {
    contribution: ContributionId,
    placement: DockPlacement,
    panel: Entity<ToolWindowPanel>,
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
        } = services;
        let (dock, skin) = DockSkin::dock_area("main", None, window, cx);
        skin.set_panel_style(PanelStyle::TabBar, cx);
        dock.update(cx, |dock, cx| dock.set_locked(true, window, cx));
        let subscription = cx.subscribe_in(&dock, window, Self::on_dock_toggled);

        // Before the first look at the registry, so that nothing is missed.
        let changes = registry.subscribe();
        Self::follow_registry(changes, window, cx);
        Self::follow_requests(tool_windows, window, cx);

        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut this = Self {
            project,
            registry,
            calls,
            focus,
            dock,
            tool_windows: Vec::new(),
            _subscription: subscription,
        };
        this.sync_tool_windows(window, cx);
        this
    }

    /// The directory of the project shown in this window.
    pub fn project(&self) -> &Path {
        &self.project
    }

    pub fn calls(&self) -> &Calls {
        &self.calls
    }

    /// The panel of a tool window.
    pub fn tool_window(&self, id: &str, cx: &App) -> Option<&Entity<ToolWindowPanel>> {
        let shown = self.find_tool_window(id, cx)?;
        Some(&shown.panel)
    }

    /// Opens an editor tab in front of the others and moves the focus to it.
    pub fn open_tab(
        &mut self,
        tab: Arc<dyn BasePanelView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = tab.focus_handle(cx);
        self.dock.update(cx, |dock, cx| {
            dock.set_zoomed_out(window, cx);
            dock.add_panel_view(tab, DockPlacement::Center, None, window, cx);
        });
        window.focus(&focus, cx);
    }

    /// Brings an editor tab to the front and moves the focus to it. `false` when it was closed.
    pub fn select_tab(
        &mut self,
        tab: PanelId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(view) = self.dock.read(cx).panel(tab).cloned() else {
            return false;
        };
        self.dock.update(cx, |dock, cx| {
            dock.set_zoomed_out(window, cx);
            dock.select_panel(tab, window, cx);
        });
        window.focus(&view.focus_handle(cx), cx);
        true
    }

    /// How many editor tabs are open.
    pub fn tab_count(&self, cx: &App) -> usize {
        let mut count = 0;
        if let Some(tree) = self.dock.read(cx).layout(DockPlacement::Center) {
            tree.root().walk(&mut |node| {
                if let PaneRef::Tabs { panels, .. } = node.kind() {
                    count += panels.len();
                }
            });
        }
        count
    }

    fn follow_registry(mut changes: Changes, window: &Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            while let Some(change) = changes.next().await {
                let (Change::Added { point, .. } | Change::Removed { point, .. }) = change else {
                    continue;
                };
                if point != ExtensionPoint::ToolWindows {
                    continue;
                }
                let synced = this.update_in(cx, |this, window, cx| {
                    this.sync_tool_windows(window, cx);
                });
                if synced.is_err() {
                    return; // the window is closed
                }
            }
        })
        .detach();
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

    /// Makes the panels agree with the contributions.
    fn sync_tool_windows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.registry.all::<ToolWindow>();
        let is_contributed =
            |shown: &ShownToolWindow| entries.iter().any(|entry| entry.id == shown.contribution);
        let gone = self
            .tool_windows
            .extract_if(.., |shown| !is_contributed(shown));
        for shown in gone.collect::<Vec<_>>() {
            self.remove_tool_window(shown, window, cx);
        }
        for entry in entries {
            let is_shown = |shown: &ShownToolWindow| shown.contribution == entry.id;
            if self.tool_windows.iter().any(is_shown) {
                continue;
            }
            let contribution = entry.id;
            let placement = placement(entry.value.location);
            let panel = cx.new(|cx| ToolWindowPanel::new(entry, self.calls.clone(), cx));
            let shown = ShownToolWindow {
                contribution,
                placement,
                panel,
            };
            self.add_tool_window(&shown, window, cx);
            self.tool_windows.push(shown);
        }
        cx.notify();
    }

    /// The panel that is in front stays there.
    fn add_tool_window(
        &mut self,
        shown: &ShownToolWindow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let placement = shown.placement;
        let in_front = self.front_panel(placement, cx);
        let size = match placement {
            DockPlacement::Bottom => BOTTOM_DOCK_SIZE,
            DockPlacement::Left | DockPlacement::Right | DockPlacement::Center => SIDE_DOCK_SIZE,
        };
        self.dock.update(cx, |dock, cx| {
            let view = panel_handle(shown.panel.clone());
            dock.add_panel_view(view, placement, Some(size), window, cx);
            if let Some(in_front) = in_front {
                dock.select_panel(in_front, window, cx);
            }
        });
    }

    fn remove_tool_window(
        &mut self,
        shown: ShownToolWindow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let had_focus = shown.focus(cx).is_focused(window);
        self.dock.update(cx, |dock, cx| {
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
        for id in &pending.toggles {
            self.toggle_tool_window(id, window, cx);
        }
    }

    /// Shows a tool window and moves the focus to it; hides it if it has the focus already.
    fn toggle_tool_window(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shown) = self.find_tool_window(id, cx) else {
            return;
        };
        let placement = shown.placement;
        let panel = shown.panel_id();
        let focus = shown.focus(cx);
        let is_displayed = self.dock.read(cx).is_dock_open(placement)
            && self.front_panel(placement, cx) == Some(panel);
        let hide = is_displayed && focus.contains_focused(window, cx);
        self.dock.update(cx, |dock, cx| {
            dock.set_zoomed_out(window, cx);
            if !hide {
                dock.select_panel(panel, window, cx);
            }
            if hide == dock.is_dock_open(placement) {
                dock.toggle_dock(placement, window, cx);
            }
        });
        if hide {
            self.focus_center(window, cx);
        } else {
            window.focus(&focus, cx);
        }
    }

    /// The user closed a dock with the mouse: the focus does not stay in what is out of sight.
    fn on_dock_toggled(
        &mut self,
        _: &Entity<DockArea>,
        event: &DockToggleEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let has_focus = |shown: &ShownToolWindow| {
            shown.placement == event.placement() && shown.focus(cx).is_focused(window)
        };
        if !event.is_open() && self.tool_windows.iter().any(has_focus) {
            self.focus_center(window, cx);
        }
    }

    /// The editor in front, without one the window itself, so that its key bindings work.
    fn focus_center(&self, window: &mut Window, cx: &mut Context<Self>) {
        let panel = self.front_panel(DockPlacement::Center, cx);
        let panel = panel.and_then(|panel| self.dock.read(cx).panel(panel).cloned());
        let focus = panel.map_or_else(|| self.focus.clone(), |panel| panel.focus_handle(cx));
        window.focus(&focus, cx);
    }

    /// The tab that is in front in a part of the window.
    fn front_panel(&self, placement: DockPlacement, cx: &App) -> Option<PanelId> {
        let mut front = None;
        let tree = self.dock.read(cx).layout(placement)?;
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
}

fn placement(location: Location) -> DockPlacement {
    match location {
        Location::Left => DockPlacement::Left,
        Location::Right => DockPlacement::Right,
        Location::Bottom => DockPlacement::Bottom,
    }
}

impl Render for MainWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id(MAIN_WINDOW_ID)
            .test_support()
            .key_context(key_contexts::MAIN_WINDOW)
            .track_focus(&self.focus)
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.dock.clone())
    }
}

/// Opens a window for `project`. Call after [`init`](crate::init).
pub fn open_main_window(
    project: PathBuf,
    services: MainWindowServices,
    cx: &mut App,
) -> Result<(AnyWindowHandle, Entity<MainWindow>)> {
    gpui_kit::open_window(window_options(cx), cx, |window, cx| {
        cx.new(|cx| MainWindow::new(project, services, window, cx))
    })
}

fn window_options(cx: &App) -> WindowOptions {
    let bounds = Bounds::centered(None, INITIAL_SIZE, cx);
    WindowOptions {
        app_id: Some(webcyclone_core::APP_ID.into()),
        titlebar: Some(TitlebarOptions {
            title: Some(t!("main_window.title").into()),
            ..Default::default()
        }),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    // Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
    use gpui_kit::{TestAppContext, WindowBounds, px, size};

    use super::window_options;

    /// QA-4: the title comes from the string resources; the id is the product's one.
    #[gpui_kit::test]
    fn main_window_options_carry_the_title_the_size_and_the_app_id(cx: &mut TestAppContext) {
        let options = cx.update(|cx| window_options(cx));

        let titlebar = options.titlebar.expect("the window has a title bar");
        assert_eq!(titlebar.title.as_deref(), Some("WebCyclone"));
        assert_eq!(options.app_id.as_deref(), Some("dev.webcyclone.app"));
        let Some(WindowBounds::Windowed(bounds)) = options.window_bounds else {
            panic!("the window opens neither maximized nor fullscreen");
        };
        assert_eq!(bounds.size, size(px(1440.), px(900.)));
    }
}

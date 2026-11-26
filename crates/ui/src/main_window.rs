//! The main window: editor tabs in the center, tool windows around them.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui_kit::{
    AnyView, AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, FocusHandle,
    Focusable, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
    ParentElement as _, Pixels, Render, Result, Size, Styled as _, Subscription,
    TestSupportExt as _, TitlebarOptions, Window, WindowBounds, WindowOptions, canvas,
    component::{
        ActiveTheme as _, WindowExt as _,
        dialog::DialogEntrance,
        dock::{
            BasePanel, BasePanelView, DockArea, DockPlacement, DockToggleEvent, PaneRef, PanelId,
            panel_handle,
        },
    },
    div, px, size,
};
use rust_i18n::t;
use webcyclone_core::{
    Calls, Change, Changes, ContributionId, ExtensionPoint, KeymapStore, Registry,
    api::tool_windows::{Location, ToolWindow},
};

use crate::{
    commands::{self, CommandRunner, MainThreadRequests, context_keys},
    dock,
    find_action::FindAction,
    key_contexts,
    messages::{MessageCards, MessageRequests},
    plugin::FIND_ACTION,
    search,
    tool_windows::{Move, Pending, ToolWindowPanel, ToolWindowRequests},
};

/// Element id of the root view.
pub const MAIN_WINDOW_ID: &str = "main-window";

const INITIAL_SIZE: Size<Pixels> = size(px(1440.), px(900.));
const SIDE_DOCK_SIZE: Pixels = px(280.);
const BOTTOM_DOCK_SIZE: Pixels = px(200.);
const PALETTE_WIDTH: Pixels = px(640.);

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
}

/// The root view of a project window.
pub struct MainWindow {
    project: PathBuf,
    registry: Registry,
    calls: Calls,
    focus: FocusHandle,
    dock: Entity<DockArea>,
    tool_windows: Vec<ShownToolWindow>,
    runner: CommandRunner,
    keymap: KeymapStore,
    /// The palette while it is open: Find Action, Search Everywhere or Find in Files.
    palette: Option<AnyView>,
    _subscriptions: [Subscription; 2],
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
            runner,
            keymap,
            main_thread,
            messages,
        } = services;
        let dock = dock::dock_area(cx.weak_entity(), window, cx);
        dock.update(cx, |dock, cx| dock.set_locked(true, window, cx));
        let subscriptions = [
            cx.subscribe_in(&dock, window, Self::on_dock_dragged),
            // Something is always focused, else the key bindings with conditions do not work.
            cx.on_focus_lost(window, |this, window, cx| this.focus_center(window, cx)),
        ];

        // Before the first look at the registry, so that nothing is missed.
        let changes = registry.subscribe();
        Self::follow_registry(changes, window, cx);
        Self::follow_requests(tool_windows, window, cx);
        Self::add_commands(cx);
        commands::serve(main_thread, window, cx);
        Self::follow_messages(messages, window, cx);

        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut this = Self {
            project,
            registry,
            calls,
            focus,
            dock,
            tool_windows: Vec::new(),
            runner,
            keymap,
            palette: None,
            _subscriptions: subscriptions,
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

    pub(crate) fn runner(&self) -> &CommandRunner {
        &self.runner
    }

    pub(crate) fn keymap(&self) -> &KeymapStore {
        &self.keymap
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
        self.close_palette(window, cx);
        let focus = tab.focus_handle(cx);
        self.dock.update(cx, |dock, cx| {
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
        self.close_palette(window, cx);
        self.dock.update(cx, |dock, cx| {
            dock.select_panel(tab, window, cx);
        });
        window.focus(&view.focus_handle(cx), cx);
        true
    }

    /// Closes an editor tab; the focus goes to the one in front.
    pub fn close_tab<P: BasePanel>(
        &mut self,
        tab: Entity<P>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dock
            .update(cx, |dock, cx| dock.remove_panel(tab, window, cx));
        self.focus_center(window, cx);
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

    /// Every tool window in sight has its content. A window that cannot get it never has it.
    pub fn shows_content(&self, cx: &App) -> bool {
        let mut in_sight = self
            .tool_windows
            .iter()
            .filter(|shown| self.is_displayed(shown.placement, shown.panel_id(), cx));
        in_sight.all(|shown| shown.panel.read(cx).has_content())
    }

    /// Whether a panel is the tab in front of an open place.
    fn is_displayed(&self, placement: DockPlacement, panel: PanelId, cx: &App) -> bool {
        self.dock.read(cx).is_dock_open(placement) && self.front_panel(placement, cx) == Some(panel)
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

    /// What the window does itself when their keys are pressed.
    fn add_commands(cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let find_action = move |_, window: &mut Window, cx: &mut App| {
            // Without the window there is nobody to ask.
            let _ = this.update(cx, |this, cx| this.open_find_action(window, cx));
            Ok(())
        };
        commands::add_main_thread_command(FIND_ACTION, find_action, cx);
        search::add_commands(cx);
    }

    fn follow_messages(mut messages: MessageRequests, window: &Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |_, cx| {
            let cards = MessageCards::default();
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
    pub(crate) fn palette<V: 'static>(&self) -> Option<Entity<V>> {
        self.palette.clone()?.downcast::<V>().ok()
    }

    /// Opens a palette over the window and gives it the focus. Close the one that is open first, and look
    /// at where the focus was before.
    pub(crate) fn open_palette<V: Render + Focusable>(
        &mut self,
        palette: Entity<V>,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.weak_entity();
        let id = palette.entity_id();
        self.palette = Some(palette.clone().into());
        let content = palette.clone();
        window.open_dialog(cx, move |dialog, _, _| {
            let this = this.clone();
            dialog
                .w(width)
                .p_0()
                .close_button(false)
                // It comes and goes at once.
                .entrance(DialogEntrance::None)
                // A click outside of it: the dialog is closed already.
                .on_close(move |_, _, cx| {
                    let _ = this.update(cx, |this, _| {
                        this.palette.take_if(|palette| palette.entity_id() == id);
                    });
                })
                .child(content.clone())
        });
        window.focus(&palette.focus_handle(cx), cx);
    }

    /// Closes the palette, if one is open, and gives the focus back. Whatever moves the focus calls it:
    /// the rest of the window cannot be used under the palette.
    pub(crate) fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.take().is_some() {
            window.close_dialog(cx);
        }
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
        for request in &pending.moves {
            match request {
                Move::Show { window: id, focus } => {
                    self.show_tool_window(id, *focus, window, cx);
                }
                Move::Toggle(id) => self.toggle_tool_window(id, window, cx),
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
        let placement = shown.placement;
        let panel = shown.panel_id();
        let handle = shown.focus(cx);
        self.dock.update(cx, |dock, cx| {
            dock.select_panel(panel, window, cx);
            if !dock.is_dock_open(placement) {
                dock.toggle_dock(placement, window, cx);
            }
        });
        if focus {
            window.focus(&handle, cx);
        }
    }

    /// Shows a tool window and moves the focus to it; hides it if it has the focus already.
    fn toggle_tool_window(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_palette(window, cx);
        let Some(shown) = self.find_tool_window(id, cx) else {
            return;
        };
        let placement = shown.placement;
        let panel = shown.panel_id();
        let focus = shown.focus(cx);
        let hide = self.is_displayed(placement, panel, cx) && focus.contains_focused(window, cx);
        self.dock.update(cx, |dock, cx| {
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

    /// The user hides or shows a place with the mouse.
    pub(crate) fn toggle_dock(
        &mut self,
        placement: DockPlacement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dock
            .update(cx, |dock, cx| dock.toggle_dock(placement, window, cx));
        self.leave_hidden_dock(placement, window, cx);
    }

    /// The user dragged the edge of a place until it closed or opened.
    fn on_dock_dragged(
        &mut self,
        _: &Entity<DockArea>,
        event: &DockToggleEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_hidden_dock(event.placement(), window, cx);
    }

    /// The focus does not stay in what is out of sight.
    fn leave_hidden_dock(
        &self,
        placement: DockPlacement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let has_focus = |shown: &ShownToolWindow| {
            shown.placement == placement && shown.focus(cx).is_focused(window)
        };
        let is_hidden = !self.dock.read(cx).is_dock_open(placement);
        if is_hidden && self.tool_windows.iter().any(has_focus) {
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
            .on_action(commands::run_in_window)
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(ignore_right_clicks())
            .child(self.dock.clone())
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

//! The core side of native views, as the probe imitates it: what would be a part of `webcyclone-ui`.
//!
//! - [`NativePanel`]: the panel of a tool window whose content is `native`. It sets the key context of a
//!   tool window (`tool-window == <id>`, `tool-window-content == native`), so the conditions and the keys
//!   that work in a declarative tool window work here, and creates the view the first time it is shown.
//! - [`NativeTab`]: an editor tab with a native view, key context `view == <id>`. It is a dock panel, the
//!   kind `MainWindow::open_tab` takes already.
//! - [`ViewCommands`]: the commands of the views are commands of the window (`add_window_command`, 0022):
//!   done in the main thread with the instance where the focus is; the runner checks the condition and
//!   counts the call as for any command.
//! - [`Shell`]: a small main window: a locked dock with Commit at the left, Git at the bottom, editor tabs
//!   in the center. The product's `MainWindow` would host the same panels.

use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, KeyBinding, KeyContext, ParentElement as _, Render,
    SharedString, Styled as _, WeakEntity, Window, WindowId, WindowOptions,
    base::actions::{SelectFirst, SelectLast, SelectPageDown, SelectPageUp},
    component::{
        ActiveTheme as _,
        dock::{BasePanel, DockArea, DockPlacement, DockSkin, Panel, PanelEvent, panel_handle},
        h_flex, v_flex,
    },
    div, px,
};
use rust_i18n::t;
use webcyclone_core::{
    Calls, KeymapStore, Registry, Runtime, TrustLevel,
    api::{Plugin, errors::ApiError},
    current_platform,
};
use webcyclone_ui::{
    GpuiRuntime, MessageRequests, Messages,
    commands::{self, CommandRunner, MainThreadRequests},
};

use crate::{
    git,
    view_api::{Factory, NativeView, NativeViews, ViewCommand, ViewHost},
};

/// The key a native editor tab sets: `view == git.diff`. The proposal adds it to the list of keys a plugin
/// may rely on (`keymap.wit`).
pub const VIEW: &str = "view";

/// The height of the place at the bottom, for the measurements of the log.
pub static LOG_HEIGHT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(380);

/// The keys of lists that the core binds for every tool window, the native ones too. Up, down, left, right
/// and Enter the core binds already (`webcyclone_ui::init`); these four it would add.
pub fn init(cx: &mut App) {
    webcyclone_ui::init(cx);
    let context = Some("tool-window");
    cx.bind_keys([
        KeyBinding::new("pageup", SelectPageUp, context),
        KeyBinding::new("pagedown", SelectPageDown, context),
        KeyBinding::new("home", SelectFirst, context),
        KeyBinding::new("end", SelectLast, context),
    ]);
}

pub fn view_context(id: &str) -> KeyContext {
    let mut context = KeyContext::default();
    context.set(VIEW, id.to_owned());
    context
}

fn tool_window_context(id: &str) -> KeyContext {
    let mut context = KeyContext::default();
    context.set("tool-window", id.to_owned());
    context.set("tool-window-content", "native");
    context
}

/// The commands of the views of one window, by id: each instance with its focus.
#[derive(Default)]
pub struct ViewCommands {
    commands: HashMap<SharedString, Vec<(FocusHandle, ViewCommand)>>,
}

impl ViewCommands {
    /// Adds the commands of a new view; the first instance of a command makes it a command of the window.
    fn add(this: &Rc<RefCell<Self>>, window: WindowId, view: &NativeView, cx: &mut App) {
        for (id, command) in &view.commands {
            let new = {
                let mut table = this.borrow_mut();
                let instances = table.commands.entry(id.clone()).or_default();
                instances.push((view.focus.clone(), command.clone()));
                instances.len() == 1
            };
            if new {
                let table = this.clone();
                let id = id.clone();
                commands::add_window_command(
                    window,
                    id.clone(),
                    move |args, window, cx| {
                        // The instance with the focus; a call from another plugin has none: the last one.
                        let found = {
                            let table = table.borrow();
                            let instances =
                                table.commands.get(&id).map(Vec::as_slice).unwrap_or(&[]);
                            let focused = instances
                                .iter()
                                .find(|(focus, _)| focus.contains_focused(window, cx));
                            focused
                                .or(instances.last())
                                .map(|(_, command)| command.clone())
                        };
                        match found {
                            Some(command) => command(args, window, cx),
                            None => Err(no_view(&id)),
                        }
                    },
                    cx,
                );
            }
        }
    }
}

fn no_view(command: &str) -> ApiError {
    ApiError {
        code: "native-views.no-view".into(),
        place: format!("command {command}"),
        message: "no view of the command is open in this window".into(),
        expected: "an open view".into(),
        fix: "open the tool window or the tab first".into(),
    }
}

/// The panel of a tool window with native content.
pub struct NativePanel {
    id: SharedString,
    title: SharedString,
    /// The focus of the whole panel: the view and whatever it has inside.
    focus: FocusHandle,
    view: Option<NativeView>,
    maker: ViewMaker,
}

/// What a panel or a tab needs to make its view: the factory of its contribution, the host the view talks
/// to, and the commands of the window.
#[derive(Clone)]
struct ViewMaker {
    factory: Option<Factory>,
    host: Rc<dyn ViewHost>,
    commands: Rc<RefCell<ViewCommands>>,
    window: WindowId,
}

impl ViewMaker {
    fn make(&self, key: &str, window: &mut Window, cx: &mut App) -> Option<NativeView> {
        let factory = self.factory.as_ref()?;
        let view = factory(key, &self.host, window, cx);
        ViewCommands::add(&self.commands, self.window, &view, cx);
        Some(view)
    }
}

impl NativePanel {
    pub fn view(&self) -> Option<&NativeView> {
        self.view.as_ref()
    }

    /// Whether the focus is anywhere in the panel.
    pub fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.focus.contains_focused(window, cx)
    }

    /// The view is made the first time the panel is shown, as a declarative window asks for its content
    /// only then (0011).
    fn ensure_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.view.is_some() {
            return;
        }
        self.view = self.maker.make("", window, cx);
        cx.notify();
    }
}

impl EventEmitter<PanelEvent> for NativePanel {}

impl Focusable for NativePanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        match &self.view {
            Some(view) => view.focus.clone(),
            None => self.focus.clone(),
        }
    }
}

impl BasePanel for NativePanel {
    fn panel_name(&self) -> &'static str {
        "NativeToolWindow"
    }

    fn set_active(&mut self, active: bool, window: &mut Window, cx: &mut Context<Self>) {
        if active {
            self.ensure_view(window, cx);
        }
    }
}

impl Panel for NativePanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.title.clone()
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl Render for NativePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match &self.view {
            Some(view) => view.view.clone().into_any_element(),
            None => div()
                .p_2()
                .text_color(cx.theme().muted_foreground)
                .child(t!("shell.no_view", id = self.id.as_ref()).to_string())
                .into_any_element(),
        };
        div()
            .id(SharedString::from(format!("tool-window:{}", self.id)))
            .key_context(tool_window_context(&self.id))
            .track_focus(&self.focus)
            .size_full()
            .child(content)
    }
}

/// An editor tab with a native view.
pub struct NativeTab {
    id: SharedString,
    pub key: SharedString,
    view: NativeView,
}

impl NativeTab {
    pub fn view(&self) -> &NativeView {
        &self.view
    }
}

impl EventEmitter<PanelEvent> for NativeTab {}

impl Focusable for NativeTab {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.view.focus.clone()
    }
}

impl BasePanel for NativeTab {
    fn panel_name(&self) -> &'static str {
        "NativeTab"
    }
}

impl Panel for NativeTab {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.view.title.clone()
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl Render for NativeTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id(SharedString::from(format!("view:{}", self.id)))
            .key_context(view_context(&self.id))
            .size_full()
            .child(self.view.view.clone())
    }
}

/// A plain tab, the stand-in of an editor.
pub struct PlainTab {
    focus: FocusHandle,
}

impl EventEmitter<PanelEvent> for PlainTab {}

impl Focusable for PlainTab {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for PlainTab {
    fn panel_name(&self) -> &'static str {
        "PlainTab"
    }
}

impl Panel for PlainTab {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        t!("shell.editor").to_string()
    }
}

impl Render for PlainTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("plain-tab")
            .key_context("editor")
            .track_focus(&self.focus)
            .size_full()
            .p_2()
            .bg(cx.theme().background)
            .child(t!("shell.editor_text").to_string())
    }
}

/// What the views ask of the shell.
struct ShellHost(WeakEntity<Shell>);

impl ViewHost for ShellHost {
    fn open_tab(&self, view: &str, key: &str, window: &mut Window, cx: &mut App) {
        let (shell, view, key) = (self.0.clone(), view.to_owned(), key.to_owned());
        // After what is being done now: the view that asks may be in an update.
        window.defer(cx, move |window, cx| {
            let _ = shell.update(cx, |shell, cx| shell.open_tab(&view, &key, window, cx));
        });
    }
}

/// The parts of the core the shell works with: the real registry, keymap and runner of commands.
pub struct Core {
    pub registry: Registry,
    pub calls: Calls,
    pub runner: CommandRunner,
    pub keymap: KeymapStore,
    pub messages: Messages,
    pub message_requests: Option<MessageRequests>,
}

impl Core {
    pub fn new(cx: &mut App) -> Self {
        let registry = Registry::new();
        let runtime: Arc<dyn Runtime> =
            Arc::new(GpuiRuntime::new(cx.background_executor().clone()));
        let calls = Calls::new(registry.clone(), runtime.clone());
        let (messages, message_requests) = webcyclone_ui::messages();
        let runner = CommandRunner::new(calls.clone(), runtime.clone(), messages.clone());
        let keymap = KeymapStore::new(registry.clone(), runtime, current_platform(), None);
        Self {
            registry,
            calls,
            runner,
            keymap,
            messages,
            message_requests: Some(message_requests),
        }
    }

    pub fn register(&self, plugin: Plugin) -> Result<(), ApiError> {
        self.registry
            .register(plugin, TrustLevel::BuiltIn)
            .map(drop)
    }
}

/// The main window of the probe.
pub struct Shell {
    window: WindowId,
    dock: Entity<DockArea>,
    panels: HashMap<SharedString, Entity<NativePanel>>,
    tabs: Vec<Entity<NativeTab>>,
    views: NativeViews,
    commands: Rc<RefCell<ViewCommands>>,
    host: Rc<dyn ViewHost>,
    focus: FocusHandle,
}

impl Shell {
    pub fn new(views: NativeViews, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let here = window.window_handle().window_id();
        let dock =
            cx.new(|cx| DockArea::new("probe", None, window, cx).with_renderer(DockSkin::new(cx)));
        let host: Rc<dyn ViewHost> = Rc::new(ShellHost(cx.weak_entity()));
        let mut this = Self {
            window: here,
            dock: dock.clone(),
            panels: HashMap::new(),
            tabs: Vec::new(),
            views,
            commands: Rc::default(),
            host,
            focus: cx.focus_handle(),
        };
        let plain = cx.new(|cx| PlainTab {
            focus: cx.focus_handle(),
        });
        let panels = [
            (git::COMMIT, "commit.title", DockPlacement::Left, px(320.)),
            (
                git::LOG,
                "log.title",
                DockPlacement::Bottom,
                px(LOG_HEIGHT.load(std::sync::atomic::Ordering::Relaxed) as f32),
            ),
        ];
        dock.update(cx, |dock, cx| {
            dock.set_locked(true, window, cx);
            dock.add_panel_view(panel_handle(plain), DockPlacement::Center, None, window, cx);
        });
        for (id, title, placement, size) in panels {
            let maker = this.maker(id);
            let panel = cx.new(|cx| NativePanel {
                id: id.into(),
                title: t!(title).into(),
                focus: cx.focus_handle(),
                view: None,
                maker,
            });
            dock.update(cx, |dock, cx| {
                dock.add_panel_view(
                    panel_handle(panel.clone()),
                    placement,
                    Some(size),
                    window,
                    cx,
                );
            });
            this.panels.insert(id.into(), panel);
        }
        // The toggle commands: in the product the plugin calls `tool-windows.toggle`.
        for (command, id) in [
            (git::TOGGLE_LOG, git::LOG),
            (git::TOGGLE_COMMIT, git::COMMIT),
        ] {
            let shell = cx.weak_entity();
            commands::add_window_command(
                here,
                command,
                move |_, window, cx| {
                    let _ = shell.update(cx, |shell, cx| shell.toggle(id, window, cx));
                    Ok(())
                },
                cx,
            );
        }
        this
    }

    pub fn panel(&self, id: &str) -> Option<&Entity<NativePanel>> {
        self.panels.get(id)
    }

    pub fn tabs(&self) -> &[Entity<NativeTab>] {
        &self.tabs
    }

    fn maker(&self, id: &str) -> ViewMaker {
        ViewMaker {
            factory: self.views.factory(id).cloned(),
            host: self.host.clone(),
            commands: self.commands.clone(),
            window: self.window,
        }
    }

    /// Shows a tool window and moves the focus into it; hides it if it has the focus.
    pub fn toggle(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = self.panels.get(id).cloned() else {
            return;
        };
        let placement = if id == git::LOG {
            DockPlacement::Bottom
        } else {
            DockPlacement::Left
        };
        let focused = panel.read(cx).has_focus(window, cx);
        let open = self.dock.read(cx).is_dock_open(placement);
        if focused && open {
            self.dock
                .update(cx, |dock, cx| dock.toggle_dock(placement, window, cx));
            window.focus(&self.focus, cx);
            return;
        }
        let panel_id = panel.entity_id().into();
        self.dock.update(cx, |dock, cx| {
            dock.select_panel(panel_id, window, cx);
            if !open {
                dock.toggle_dock(placement, window, cx);
            }
        });
        panel.update(cx, |panel, cx| panel.ensure_view(window, cx));
        let focus = panel.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    }

    /// Opens a native tab, or brings the one for the same view and key to the front.
    pub fn open_tab(&mut self, id: &str, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let existing = self.tabs.iter().find(|tab| {
            let tab = tab.read(cx);
            tab.id == id && tab.key == key
        });
        let tab = match existing {
            Some(tab) => tab.clone(),
            None => {
                let Some(view) = self.maker(id).make(key, window, cx) else {
                    return;
                };
                let tab = cx.new(|_| NativeTab {
                    id: id.to_owned().into(),
                    key: key.to_owned().into(),
                    view,
                });
                self.dock.update(cx, |dock, cx| {
                    dock.add_panel_view(
                        panel_handle(tab.clone()),
                        DockPlacement::Center,
                        None,
                        window,
                        cx,
                    );
                });
                self.tabs.push(tab.clone());
                tab
            }
        };
        let panel_id = tab.entity_id().into();
        self.dock
            .update(cx, |dock, cx| dock.select_panel(panel_id, window, cx));
        let focus = tab.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        v_flex()
            .id("probe-shell")
            .key_context("main-window")
            .track_focus(&self.focus)
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(div().flex_1().min_h_0().w_full().child(self.dock.clone()))
            .child(
                h_flex()
                    .h_6()
                    .px_2()
                    .text_xs()
                    .border_t_1()
                    .border_color(theme.border)
                    .bg(theme.tab_bar)
                    .text_color(theme.muted_foreground)
                    .child("main"),
            )
    }
}

/// Opens the shell for the plugin `git` with the real registry, keymap and runner. Returns the window, the
/// shell and the core.
pub fn open_shell(
    state: Arc<git::GitState>,
    options: WindowOptions,
    cx: &mut App,
) -> anyhow_free::Result<(AnyWindowHandle, Entity<Shell>, Core)> {
    let core = Core::new(cx);
    let (plugin, views, requests): (Plugin, NativeViews, MainThreadRequests) = git::native(state);
    core.register(plugin).map_err(|error| error.message)?;
    let shell_slot: Rc<RefCell<Option<Entity<Shell>>>> = Rc::default();
    let slot = shell_slot.clone();
    let (window, _) = gpui_kit::open_window(options, cx, move |window, cx| {
        let shell = cx.new(|cx| Shell::new(views, window, cx));
        *slot.borrow_mut() = Some(shell.clone());
        shell
    })
    .map_err(|error| error.to_string())?;
    let shell = shell_slot.borrow_mut().take().ok_or("no shell")?;
    let here = window.window_id();
    commands::connect_window(here, core.runner.clone(), core.keymap.clone(), cx);
    window
        .update(cx, |_, window, cx| commands::serve(requests, window, cx))
        .map_err(|error| error.to_string())?;
    Ok((window, shell, core))
}

/// Errors of the probe as text: no `anyhow` in the graph of the probe.
pub mod anyhow_free {
    pub type Result<T> = std::result::Result<T, String>;
}

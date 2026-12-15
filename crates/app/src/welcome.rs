//! The window without a project (UI-8, docs/decisions/0040): when no project is open — the application
//! started without a directory and without projects to restore, or the last project closed — this window is
//! there with two actions, Open Project… and Recent Projects, by a click and by the keyboard.
//!
//! Without a project there are no plugins of a project. The window has its own small registry for the
//! process: the plugin `app` with what can be done there (quitting, opening a project, the recent ones), the
//! settings of the plugin `ui` for the theme, and the themes of the built-in plugins. Its keys are the keymap
//! of the user and the default one for these commands. The parts are made once for the process.

use std::{rc::Rc, sync::Arc};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, TitlebarOptions, Window,
    WindowBounds, WindowOptions,
    component::{
        ActiveTheme as _, Disableable as _, WindowExt as _,
        button::{Button, ButtonVariants as _},
        dialog::DialogEntrance,
        kbd::Kbd,
    },
    div, px, size,
};
use rust_i18n::t;
use webcyclone_core::{
    Calls, KeymapStore, Registry, Runtime, SettingsFiles, SettingsStore, TrustLevel,
    api::{errors::ApiError, manifest::Contribution},
    current_platform,
};
use webcyclone_ui::{
    GpuiRuntime, MessageKind, MessageRequests, Messages,
    commands::{self, CommandRunner, RunCommand},
    follow_theme_in, show_messages,
};

use crate::{
    builtin,
    plugin::{self, OPEN_PROJECT, RECENT_PROJECTS, Scope},
    projects,
    switcher::Close,
};

/// Element id of the window without a project.
pub const WELCOME_ID: &str = "welcome";
/// Its buttons.
pub const WELCOME_OPEN_ID: &str = "welcome-open-project";
pub const WELCOME_RECENT_ID: &str = "welcome-recent-projects";

const SIZE: gpui_kit::Size<gpui_kit::Pixels> = size(px(760.), px(480.));
/// Where the title and the buttons begin: they end before the cards of the messages, which the window has on
/// the right, about 380 pixels wide.
const CONTENT_LEFT: gpui_kit::Pixels = px(64.);

/// What the windows without a project share in the process, and the one that is open.
struct WithoutProject {
    registry: Registry,
    runner: CommandRunner,
    keymap: KeymapStore,
    settings: SettingsStore,
    messages: Messages,
    requests: MessageRequests,
    window: Option<AnyWindowHandle>,
}

impl gpui_kit::Global for WithoutProject {}

/// The parts of the process for the window without a project, once.
fn parts(cx: &mut App) -> &mut WithoutProject {
    if !cx.has_global::<WithoutProject>() {
        let user = projects::process(cx).user;
        let registry = Registry::new();
        let runtime: Arc<dyn Runtime> =
            Arc::new(GpuiRuntime::new(cx.background_executor().clone()));
        let calls = Calls::new(registry.clone(), runtime.clone());
        let files = SettingsFiles {
            user: user.as_ref().map(webcyclone_core::Paths::settings),
            project: None,
        };
        let settings = SettingsStore::new(calls.clone(), runtime.clone(), files);
        let (messages, requests) = webcyclone_ui::messages();
        let runner = CommandRunner::new(calls, runtime.clone(), messages.clone());
        let mut problems: Vec<ApiError> = Vec::new();
        // Only what can be done without a project: the settings of `ui` (the theme), not its commands.
        let (mut ui, _) = webcyclone_ui::plugin(registry.clone(), settings.clone());
        let is_setting =
            |contribution: &Contribution| matches!(contribution, Contribution::Setting(_));
        ui.manifest.contributions.retain(is_setting);
        let (app, _) = plugin::plugin(Scope::Process);
        for plugin in [ui, app] {
            problems.extend(registry.register(plugin, TrustLevel::BuiltIn).err());
        }
        problems.extend(builtin::register_themes(&registry));
        let keymap_file = user.as_ref().map(webcyclone_core::Paths::keymap);
        let keymap = KeymapStore::new(registry.clone(), runtime, current_platform(), keymap_file);
        // The keys and the commands of every window that is not the window of a project.
        commands::init(runner.clone(), keymap.clone(), cx);
        messages.not_used(problems);
        cx.set_global(WithoutProject {
            registry,
            runner,
            keymap,
            settings,
            messages,
            requests,
            window: None,
        });
    }
    cx.global_mut::<WithoutProject>()
}

/// Makes the parts of the process for the windows that are not the window of a project, without a window: the
/// menu of the application runs its commands with them when no window is there (UI-8).
pub(crate) fn prepare(cx: &mut App) {
    if projects::is_started(cx) {
        parts(cx);
    }
}

/// Opens the window without a project, or brings it to the front if it is open; nothing while the process
/// is not started. The files of the user are read in the background, as for a project (AR-4).
pub fn open_without_project(cx: &mut App) -> Option<AnyWindowHandle> {
    if !projects::is_started(cx) {
        return None;
    }
    if let Some(window) = welcome_window(cx) {
        let _ = window.update(cx, |_, window, _| window.activate_window());
        return Some(window);
    }
    let parts = parts(cx);
    let (registry, settings, keymap, runner) = (
        parts.registry.clone(),
        parts.settings.clone(),
        parts.keymap.clone(),
        parts.runner.clone(),
    );
    let requests = parts.requests.clone();
    // A refusal while no window without a project was there was a refusal in another window, such as the one
    // of a project that waits: it is not told here later. What is not used as set up is (docs/decisions/0044).
    let (mut stale, mut kept) = (requests.clone(), Vec::new());
    while let Some(message) = stale.try_next() {
        match message.kind {
            MessageKind::NotUsed => kept.extend(message.errors),
            // Not true any more (review B of stage 5, B3).
            MessageKind::NotTrue => kept.retain(|error| !message.errors.contains(error)),
            _ => {}
        }
    }
    parts.messages.not_used(kept);
    settings.reload().detach();
    keymap.reload().detach();
    // Before the window: its first frame has the theme (UI-5).
    let set_appearance = |appearance, cx: &App| cx.set_window_appearance(Some(appearance));
    let theme = follow_theme_in(registry, settings, set_appearance, cx);
    let options = WindowOptions {
        app_id: Some(webcyclone_core::APP_ID.into()),
        titlebar: Some(TitlebarOptions {
            title: Some(t!("application.name").into()),
            ..Default::default()
        }),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, SIZE, cx))),
        // A group of its own: never a tab of a project. Without one GPUI would turn the tabs of the system off
        // for every window (docs/decisions/0043).
        tabbing_identifier: Some(crate::tabs::WITHOUT_PROJECT.to_owned()),
        ..Default::default()
    };
    let opened = gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| Welcome::new(runner, keymap, window, cx))
    });
    let (window, _) = match opened {
        Ok(opened) => opened,
        Err(_) => {
            theme.stop(cx);
            return None;
        }
    };
    theme.in_window(window.window_id(), cx);
    let _ = window.update(cx, |_, window, cx| show_messages(requests, window, cx));
    cx.global_mut::<WithoutProject>().window = Some(window);
    Some(window)
}

/// The window without a project, if it is open.
pub fn welcome_window(cx: &mut App) -> Option<AnyWindowHandle> {
    let parts = cx.try_global::<WithoutProject>()?;
    let window = parts.window?;
    // Closed by its button, or by the system. Also while it is being updated, which `update` would refuse.
    let is_open = cx.windows().contains(&window);
    if !is_open {
        cx.global_mut::<WithoutProject>().window = None;
    }
    is_open.then_some(window)
}

/// A project is open: the window without one goes.
pub(crate) fn close(cx: &mut App) {
    if let Some(window) = welcome_window(cx) {
        cx.global_mut::<WithoutProject>().window = None;
        let _ = window.update(cx, |_, window, _| window.remove_window());
    }
}

/// Tells the user something in the window without a project: what the start found, under the title of what
/// is not used as it is set up, not as an action that cannot be run (docs/decisions/0044).
pub(crate) fn tell(error: ApiError, cx: &mut App) {
    if let Some(parts) = cx.try_global::<WithoutProject>() {
        parts.messages.not_used(vec![error]);
    }
}

/// Opens a palette over the window without a project, if `window` is it, as the main window opens its own.
pub(crate) fn open_palette<V: Render + Focusable>(
    window: &mut Window,
    cx: &mut App,
    make: impl FnOnce(Close, &mut Window, &mut App) -> (Entity<V>, gpui_kit::Pixels),
) {
    let here = window.window_handle();
    // Over the window of a project that waits too: it is a project for Recent Projects (docs/decisions/0044).
    let waits = projects::is_waiting_window(here.window_id(), cx);
    if (welcome_window(cx) != Some(here) && !waits) || window.has_active_dialog(cx) {
        return;
    }
    let close: Close = Rc::new(|window, cx| window.close_dialog(cx));
    let (palette, width) = make(close, window, cx);
    let content = palette.clone();
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .w(width)
            .p_0()
            .close_button(false)
            .entrance(DialogEntrance::None)
            .child(content.clone())
    });
    window.focus(&palette.focus_handle(cx), cx);
}

/// What the window shows.
pub struct Welcome {
    runner: CommandRunner,
    keymap: KeymapStore,
    focus: FocusHandle,
}

impl Welcome {
    fn new(
        runner: CommandRunner,
        keymap: KeymapStore,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // The shortcuts next to the buttons follow the keymap.
        let mut changes = keymap.subscribe();
        cx.spawn(async move |this, cx| {
            while changes.next().await.is_some() {
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        })
        .detach();
        Self {
            runner,
            keymap,
            focus,
        }
    }

    fn action(&self, id: &'static str, label: String, primary: bool) -> impl IntoElement {
        let keymap = self.keymap.keymap();
        let keys = keymap.shortcuts(id).first().map(commands::keystrokes);
        let available = self
            .runner
            .catalog()
            .registry()
            .find::<webcyclone_core::api::commands::Command>(id);
        let button = Button::new(match id {
            OPEN_PROJECT => WELCOME_OPEN_ID,
            _ => WELCOME_RECENT_ID,
        })
        .label(label)
        .disabled(available.is_none())
        .on_click(move |_, window, cx| {
            window.dispatch_action(Box::new(RunCommand::new(id)), cx);
        });
        let button = match primary {
            true => button.primary(),
            false => button.outline(),
        };
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(button)
            .children(keys.map(|keys| {
                div()
                    .flex()
                    .gap_1()
                    .children(keys.into_iter().map(Kbd::new))
            }))
    }
}

impl Focusable for Welcome {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Welcome {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (background, foreground, muted) =
            (theme.background, theme.foreground, theme.muted_foreground);
        div()
            .id(WELCOME_ID)
            .test_support()
            .aria_label(SharedString::from(t!("welcome.title")))
            .track_focus(&self.focus)
            .size_full()
            // The text of the interface (UI-17).
            .text_size(webcyclone_ui::look::TEXT_SIZE)
            .flex()
            .flex_col()
            // On the left: the cards of the messages come on the right and do not cover the buttons
            // (docs/decisions/0044).
            .items_start()
            .justify_center()
            .pl(CONTENT_LEFT)
            .gap_6()
            .bg(background)
            .text_color(foreground)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_2()
                    .child(
                        div()
                            .text_2xl()
                            .child(SharedString::from(t!("application.name"))),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(muted)
                            .child(SharedString::from(t!("welcome.title"))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_3()
                    .child(self.action(OPEN_PROJECT, t!("commands.open_project").into(), true))
                    .child(self.action(
                        RECENT_PROJECTS,
                        t!("commands.recent_projects").into(),
                        false,
                    )),
            )
    }
}

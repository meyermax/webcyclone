//! The core side of the native views (docs/decisions/0051, 0052): the views that a built-in plugin draws
//! itself, in a tool window whose content is `native` and in a tab of the editor area (`editor-view`).
//!
//! The plugin gives its factories with its record (`webcyclone_view_api::NativeViews`); the application
//! connects them to the window of the project ([`connect`]), so they live and go with it (UI-8). A view is
//! made in the main thread when its window or its tab is shown the first time ([`make`]): the panel of a
//! tool window does it (`tool_windows::panel`), the service `native-views` does it for a tab ([`service`]).
//! What a view does for a command is a command of the window ([`commands::add_window_command`]): the runner
//! checks its condition and counts it, as for any command of the core (docs/decisions/0022). A tool window
//! that takes the keys gets them before the key bindings ([`keys`]).

use std::{
    collections::HashMap,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
};

use gpui_kit::{
    App, AppContext as _, Context, Entity, EntityId, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Window, WindowId, div,
};
use rust_i18n::t;
use webcyclone_core::{
    ErrorCode, Registry,
    api::{
        errors::ApiError,
        native_views::EditorView,
        texts::Message,
        tool_windows::{ContentKind, ToolWindow},
    },
};
use webcyclone_view_api::{Factory, KeyHandler, NativeView, NativeViews, ViewCommand, ViewHost};

use crate::{
    MainWindow,
    commands::{self, context_keys},
    per_window, tool_windows,
};

mod keys;
mod service;
mod tab;

pub(crate) use keys::install as install_keys;

/// Once for the process: the error of a listener of a view that panicked (`webcyclone_view_api::guarded`, review C of
/// stage 3, finding 12) is shown in the window of the view as a command that failed.
pub(crate) fn install_failures(cx: &mut App) {
    cx.set_global(webcyclone_view_api::ViewFailures::new(
        |error, window, cx| {
            let here = window.window_handle().window_id();
            let messages =
                per_window::get::<WindowViews>(here, cx).and_then(|views| views.messages.clone());
            if let Some(messages) = messages {
                messages.command_failed(error);
            }
        },
    ));
}
/// Once for the process: what a view of a plugin draws as the windows of the core do — the icons of the contract, the
/// arrow of a node, the menu of the right button (UI-24, docs/decisions/0149, `webcyclone_view_api::elements`).
pub(crate) fn install_elements(cx: &mut App) {
    use gpui_kit::{Styled as _, component::Sizable as _};
    cx.set_global(
        webcyclone_view_api::elements::CoreElements::new(
            |icon, size, color, cx| {
                let element = crate::icons::icon(icon, cx).with_size(size);
                match color {
                    Some(color) => element.text_color(color).into_any_element(),
                    None => element.into_any_element(),
                }
            },
            |expanded, size, cx| {
                crate::icons::chevron(expanded)
                    .element(cx)
                    .with_size(size)
                    .into_any_element()
            },
            |lines, focus, window, cx| {
                Some(crate::tool_windows::panel::menu::popup_of_a_view(
                    lines, focus, window, cx,
                ))
            },
            |command, window, cx| {
                let keys = crate::commands::shortcut_in(command, window, cx)?;
                Some(crate::tool_windows::panel::menu::shown_keys(&keys).into())
            },
        )
        // The rows of a difference are as high as the lines of the editor (UI-28, docs/decisions/0154).
        .with_line_height(crate::code_line_height),
    );
}

pub use service::{NativeViewRequests, close, close_named, native_views, tabs};
pub use tab::{NativeTab, native_tab_id};

/// Connects the native views of the plugins of a project to its window, as long as the window is there:
/// their factories, the commands their handlers pass to the window, and the requests of the service
/// `native-views` ([`native_views`]). Call it once, after the window of the project opened.
pub fn connect(
    main_window: &Entity<MainWindow>,
    views: Vec<NativeViews>,
    requests: NativeViewRequests,
    messages: crate::messages::Messages,
    window: &mut Window,
    cx: &mut App,
) {
    let here = window.window_handle().window_id();
    let mut factories = HashMap::new();
    for views in views {
        let (own, main_thread) = views.into_parts();
        factories.extend(own);
        if let Some(main_thread) = main_thread {
            commands::serve(main_thread, window, cx);
        }
    }
    let state = WindowViews {
        factories,
        messages: Some(messages),
        ..WindowViews::default()
    };
    per_window::insert(here, state, cx);
    service::serve(requests, main_window.downgrade(), window, cx);
}

/// What does not fit between the factories a plugin gives and the views its manifest contributes: a factory
/// of nothing, a window or a tab of the plugin without a factory (it says so when it is shown). For the
/// errors of the start of a project.
pub fn check(registry: &Registry, plugin: &str, views: &NativeViews) -> Vec<ApiError> {
    let windows = registry.all::<ToolWindow>().into_iter();
    let windows = windows.filter(|entry| matches!(entry.value.content, ContentKind::Native(_)));
    let windows = windows.map(|entry| (entry.plugin.to_string(), entry.value.id.clone()));
    let tabs = registry.all::<EditorView>().into_iter();
    let tabs = tabs.map(|entry| (entry.plugin.to_string(), entry.value.id.clone()));
    let contributed: Vec<_> = windows.chain(tabs).collect();
    let own = contributed.iter().filter(|(owner, _)| owner == plugin);
    let own: Vec<&str> = own.map(|(_, id)| id.as_str()).collect();
    let mut errors = Vec::new();
    for id in views.ids() {
        if !own.contains(&id.as_ref()) {
            errors.push(ErrorCode::NativeViewsUnknown.error(
                format!("plugin {plugin}, native view {id}"),
                "the plugin gives a view for something it does not contribute",
                "a tool window of the plugin whose content is Native, or its editor view",
                "contribute the window or the editor view, or correct the id of the view",
            ));
        }
    }
    for id in own {
        if views.factory(id).is_none() {
            errors.push(ErrorCode::NativeViewsUnknown.error(
                format!("plugin {plugin}, native view {id}"),
                "the plugin draws it itself but gives no view for it",
                "a factory of the view among the native views of the plugin",
                "add the factory with the id of the contribution",
            ));
        }
    }
    errors
}

/// The native views of one window of a project.
#[derive(Default)]
struct WindowViews {
    /// The factories of all its plugins, by the ids of the contributions.
    factories: HashMap<SharedString, Factory>,
    /// Where the error of a listener of a view that panicked is shown ([`install_failures`]).
    messages: Option<crate::messages::Messages>,
    /// What the views that are made do for each command.
    commands: HashMap<SharedString, Vec<Instance>>,
    /// The views of the tool windows that take the keys.
    takers: Vec<Taker>,
    /// The tabs of the editor area, in the order they were opened.
    tabs: Vec<Entity<NativeTab>>,
}

/// One view that does a command.
struct Instance {
    view: EntityId,
    focus: FocusHandle,
    command: ViewCommand,
}

/// A view that takes the keys while the focus is in it.
struct Taker {
    view: EntityId,
    /// The key of the window (`native-content.key-context`): the bindings with it come first.
    key: SharedString,
    focus: FocusHandle,
    keys: KeyHandler,
}

/// What became of a view the core tried to make.
pub(crate) enum Made {
    View(NativeView),
    /// The build has no factory for the contribution (AR-1).
    NoFactory,
    /// The factory panicked (REL-1).
    Failed,
}

/// Makes the view of a contribution of `plugin` in this window: its commands become commands of the window,
/// and a view of a window with a key (`takes_keys`) takes the keys. A tab gives its key, a tool window none.
pub(crate) fn make(
    contribution: &str,
    plugin: &str,
    key: &str,
    takes_keys: Option<&str>,
    registry: &Registry,
    window: &mut Window,
    cx: &mut App,
) -> Made {
    let here = window.window_handle().window_id();
    let factory = per_window::get::<WindowViews>(here, cx)
        .and_then(|views| views.factories.get(contribution).cloned());
    let Some(factory) = factory else {
        return Made::NoFactory;
    };
    let host: Rc<dyn ViewHost> = Rc::new(Host {
        registry: registry.clone(),
        plugin: plugin.into(),
    });
    // A panic of a plugin does not end the application (REL-1).
    let made = catch_unwind(AssertUnwindSafe(|| factory(key, &host, window, cx)));
    let Ok(view) = made else {
        return Made::Failed;
    };
    add_commands(here, &view, cx);
    if let (Some(key), Some(keys)) = (takes_keys, view.key_handler()) {
        let taker = Taker {
            view: view.view().entity_id(),
            key: SharedString::new(key),
            focus: view.focus_handle().clone(),
            keys: keys.clone(),
        };
        if let Some(views) = per_window::get_mut::<WindowViews>(here, cx) {
            views.takers.push(taker);
        }
    }
    Made::View(view)
}

/// The view is gone: its commands and its keys go with it.
pub(crate) fn forget(window: WindowId, view: EntityId, cx: &mut App) {
    let Some(views) = per_window::get_mut::<WindowViews>(window, cx) else {
        return;
    };
    for instances in views.commands.values_mut() {
        instances.retain(|instance| instance.view != view);
    }
    views.takers.retain(|taker| taker.view != view);
}

/// The first view that does a command makes it a command of the window; the window runs the view with the
/// focus, else the one made last. A command without a view says so (`native-views.not-open`).
fn add_commands(here: WindowId, view: &NativeView, cx: &mut App) {
    for (id, command) in view.commands() {
        let instance = Instance {
            view: view.view().entity_id(),
            focus: view.focus_handle().clone(),
            command: command.clone(),
        };
        let Some(views) = per_window::get_mut::<WindowViews>(here, cx) else {
            return;
        };
        let instances = views.commands.entry(id.clone()).or_default();
        instances.push(instance);
        if instances.len() > 1 {
            continue;
        }
        let (id, name) = (id.clone(), id.clone());
        let run = move |args, window: &mut Window, cx: &mut App| {
            let found = per_window::get::<WindowViews>(here, cx).and_then(|views| {
                let instances = views.commands.get(&id)?;
                let focused = instances
                    .iter()
                    .find(|instance| instance.focus.contains_focused(window, cx));
                focused
                    .or(instances.last())
                    .map(|instance| instance.command.clone())
            });
            match found {
                Some(command) => command(args, window, cx),
                None => Err(not_open(&id)),
            }
        };
        commands::add_window_command(here, name, run, cx);
    }
}

fn not_open(command: &str) -> ApiError {
    ErrorCode::NativeViewsNotOpen.error(
        format!("command {command}"),
        "no view of the command is open in this window",
        "an open view of the command",
        "open the tool window or the tab of the view first",
    )
}

/// What a view of a plugin asks of the core: the texts of its plugin, the commands of the registry.
struct Host {
    registry: Registry,
    plugin: String,
}

impl ViewHost for Host {
    fn text(&self, key: &str) -> SharedString {
        let locale = rust_i18n::locale();
        self.registry.text(&self.plugin, key, &locale).into()
    }

    fn message(&self, message: &Message) -> SharedString {
        let locale = rust_i18n::locale();
        self.registry.message(&self.plugin, message, &locale).into()
    }

    fn run(&self, command: &str, window: &mut Window, cx: &mut App) {
        let command = command.to_owned();
        window.defer(cx, move |window, cx| {
            commands::run(&command, &context_keys(window), window, cx);
        });
    }
}

/// What a tab shows instead of a view it does not have.
pub(crate) struct NoView {
    focus: FocusHandle,
    failed: bool,
}

impl Focusable for NoView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for NoView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let message = match self.failed {
            true => tool_windows::failed(t!("native_views.failed").into(), cx),
            false => tool_windows::no_view(cx),
        };
        div().size_full().track_focus(&self.focus).child(message)
    }
}

/// The view of a tab that has none, as a view: the tab is shown, selected and closed as any other.
pub(crate) fn no_view(made: &Made, title: SharedString, cx: &mut App) -> NativeView {
    let failed = matches!(made, Made::Failed);
    let view = cx.new(|cx| NoView {
        focus: cx.focus_handle(),
        failed,
    });
    NativeView::new(&view, cx).title(title)
}

#[cfg(test)]
mod tests {
    use webcyclone_core::ErrorCode;

    /// AG-6: the crate of the plugins, which does not see the core, writes the code of the core.
    #[test]
    fn ag6_the_view_api_and_the_core_agree_on_the_codes() {
        let code = ErrorCode::NativeViewsNotOpen.as_str();
        assert_eq!(webcyclone_view_api::NOT_OPEN, code);
        assert_eq!(super::not_open("pad.clear").code, code);
    }

    /// UI-24: a view of a plugin puts the selected element where the core reads it for a command with `element`.
    #[test]
    fn ui24_the_view_api_and_the_core_agree_on_the_key_of_the_element() {
        assert_eq!(
            webcyclone_view_api::elements::ELEMENT,
            crate::key_contexts::ELEMENT
        );
    }
}

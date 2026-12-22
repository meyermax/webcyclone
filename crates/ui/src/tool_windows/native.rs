//! The host of the native views (docs/decisions/0051, 0052, 0157): the views that a built-in plugin draws itself in a
//! tool window whose content is `native`. The plugin gives its factories with its record
//! (`webcyclone_view_api::NativeViews`); the window makes a view on the main thread when the window is shown the first
//! time, gives it the waker of the window, asks it whether it changed every frame, draws it in the place of the window,
//! and does the commands the handler of the plugin passes to its views (`MainThreadCommands`).
//!
//! The same as `crates/ui/src/native_views` of `main` without GPUI, for the tool windows: the tabs of native views in
//! the editor area (`editor-view`, the service `native-views`) are the editor's (R3) and of the next stage.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
};

use webcyclone_core::{
    ErrorCode, Registry,
    api::{
        errors::ApiError,
        native_views::EditorView,
        tool_windows::{ContentKind, ToolWindow},
    },
};
use webcyclone_view_api::{Look, MainThreadRequest, MainThreadRequests, NativeViews, not_open};

use super::{
    ToolWindows,
    panel::{Content, Native},
};
use crate::{
    bell::{Bell, Inbox, forward},
    project::Project,
};

/// The views of the built-in plugins that this branch does not draw yet (stage R, docs/decisions/0161): the window
/// Commit and the tab of a difference are of the next stage. The place of such a view says that it is not there.
const WITHOUT_A_VIEW_YET: [&str; 2] = ["git.commit-window", "git.diff"];

/// What does not fit between the factories a plugin gives and the views its manifest contributes: a factory of nothing,
/// a window or a tab of the plugin without a factory (it says so when it is shown). For the errors of the start of a
/// project; the same check as `native_views::check` of `main`, but for the views of [`WITHOUT_A_VIEW_YET`].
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
        if !own.contains(&id.as_str()) {
            errors.push(ErrorCode::NativeViewsUnknown.error(
                format!("plugin {plugin}, native view {id}"),
                "the plugin gives a view for something it does not contribute",
                "a tool window of the plugin whose content is Native, or its editor view",
                "contribute the window or the editor view, or correct the id of the view",
            ));
        }
    }
    for id in own {
        if views.factory(id).is_none() && !WITHOUT_A_VIEW_YET.contains(&id) {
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

/// The commands the handler of one plugin passes to its views: the plugin is the one of `views[index]`.
pub(crate) struct ViewRequests {
    index: usize,
    inbox: Inbox<MainThreadRequest>,
}

/// Takes the commands of the views of every plugin into inboxes of the window; the factories stay with the plugins.
pub(crate) fn requests(
    views: &mut [NativeViews],
    project: &Project,
    bell: &Bell,
) -> Vec<ViewRequests> {
    let taken = views.iter_mut().enumerate().filter_map(|(index, views)| {
        let requests = views.take_requests()?;
        let inbox = forward(&*project.runtime, bell, requests, next_request);
        Some(ViewRequests { index, inbox })
    });
    taken.collect()
}

fn next_request(
    requests: &mut MainThreadRequests,
) -> webcyclone_core::api::BoxFuture<'_, Option<MainThreadRequest>> {
    Box::pin(requests.next())
}

/// Makes the view of a contribution: none when the build has no factory for it (AR-1), none either when the factory
/// panics — the panic stops here (REL-1). The view gets the waker of the window.
pub(crate) fn make(
    views: &[NativeViews],
    bell: &Bell,
    registry: &Registry,
    id: &str,
    _look: &Look,
) -> Native {
    let Some(factory) = views.iter().find_map(|views| views.factory(id)) else {
        return Native::NoFactory;
    };
    let made = catch_unwind(AssertUnwindSafe(|| factory("")));
    let Ok(view) = made else {
        return Native::Failed;
    };
    let bell = bell.clone();
    view.connect(Arc::new(move || bell.ring()));
    // The texts of the plugin of the window, in the language of the interface (QA-4).
    if let Some(entry) = registry.find::<ToolWindow>(id) {
        let (registry, plugin) = (registry.clone(), entry.plugin.to_string());
        let locale = rust_i18n::locale().to_string();
        view.texts(Arc::new(move |key: &str| {
            registry.text(&plugin, key, &locale)
        }));
    }
    Native::View(view)
}

/// The commands the handlers of the plugins passed to their views since the last frame, and whether a view changed on
/// its own threads. `last`: the tool window that has the focus or had it last. Returns whether the window has to be built
/// again.
pub(crate) fn poll(tool_windows: &mut ToolWindows, last: Option<&str>, now: f64) -> bool {
    let mut changed = false;
    let mut requests = Vec::new();
    for taken in &tool_windows.view_requests {
        let ids: Vec<String> = tool_windows
            .native_views
            .get(taken.index)
            .map(|views| views.ids().cloned().collect())
            .unwrap_or_default();
        requests.extend(
            taken
                .inbox
                .drain()
                .into_iter()
                .map(|request| (ids.clone(), request)),
        );
    }
    for (ids, request) in requests {
        run_among(tool_windows, last, &ids, request);
        changed = true;
    }
    for panel in tool_windows.panels.values_mut() {
        if let Content::Native(Native::View(view)) = &panel.content {
            let polled = catch_unwind(AssertUnwindSafe(|| view.poll(now)));
            if polled.unwrap_or(false) {
                panel.version = panel.version.wrapping_add(1);
                changed = true;
            }
        }
    }
    changed
}

/// Does a command of a plugin in one of the views of its windows `ids` that are made: the one with the focus first,
/// then the others in order; a view that does not have it says so and the next is asked. Without one the command is
/// refused as the command of a view that is not open. `last`: the tool window that has the focus or had it last.
fn run_among(
    tool_windows: &mut ToolWindows,
    last: Option<&str>,
    ids: &[String],
    request: MainThreadRequest,
) {
    let (command, args, answer) = request.into_parts();
    let mut order: Vec<&String> = ids.iter().collect();
    order.sort_by_key(|id| Some(id.as_str()) != last);
    let mut result = Err(not_open(&command));
    for id in order {
        let Some(panel) = tool_windows.panels.get_mut(id) else {
            continue;
        };
        let Content::Native(Native::View(view)) = &panel.content else {
            continue;
        };
        let ran = catch_unwind(AssertUnwindSafe(|| view.run(&command, args.clone())));
        let ran = ran.unwrap_or_else(|_| Err(failed(&command)));
        panel.version = panel.version.wrapping_add(1);
        let not_here = matches!(&ran, Err(error) if error.code == webcyclone_view_api::NOT_OPEN);
        result = ran;
        if !not_here {
            break;
        }
    }
    answer.send(result);
}

/// The error of a command of a view that panicked: the panic stops in the view (REL-1).
fn failed(command: &str) -> webcyclone_core::api::errors::ApiError {
    webcyclone_core::api::errors::ApiError {
        code: webcyclone_view_api::FAILED.into(),
        place: format!("command {command}"),
        message: "the view of the command failed".into(),
        expected: "a view that does the command".into(),
        fix: "show the window of the view again".into(),
        source: None,
    }
}

//! The host of the native views (docs/decisions/0051, 0052, 0157): the views that a built-in plugin draws itself in a
//! tool window whose content is `native`. The plugin gives its factories with its record
//! (`webcyclone_view_api::NativeViews`); the window makes a view on the main thread when the window is shown the first
//! time, gives it the waker of the window, asks it whether it changed every frame, draws it in the place of the window,
//! and does the commands the handler of the plugin passes to its views (`MainThreadCommands`).
//!
//! The same as `crates/ui/src/native_views` of `main` without GPUI. The tabs of native views in the editors
//! (`editor-view`, the service `native-views`) are the editors' (`crate::editor::views`, docs/decisions/0163); their
//! views are made here ([`ViewMaker`]) and take their commands here ([`poll`]).

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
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
use webcyclone_view_api::{
    MainThreadRequest, MainThreadRequests, NativeView, NativeViews, not_open,
};

use super::{
    ToolWindows,
    host::Host,
    panel::{Content, Native},
};
use crate::{
    bell::{Bell, Inbox, forward},
    editor::Editor,
    project::Project,
    shell::Focus,
    window::State,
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

/// What a view of a plugin is made with: for the tool windows and for the tabs of the editors.
pub(crate) struct ViewMaker<'a> {
    pub(crate) views: &'a [NativeViews],
    pub(crate) host: Rc<Host>,
    pub(crate) bell: &'a Bell,
    pub(crate) registry: &'a Registry,
}

impl<'a> ViewMaker<'a> {
    /// `None`: the window has no project.
    pub(crate) fn of(s: &'a State) -> Option<Self> {
        Some(Self {
            views: &s.tool_windows.native_views,
            host: s.tool_windows.host.clone()?,
            bell: &s.bell,
            registry: &s.project.as_ref()?.registry,
        })
    }

    /// Makes the view of a contribution of `plugin`: none when the build has no factory for it (AR-1), none either when
    /// the factory panics — the panic stops here (REL-1). `key` is empty for a tool window. The view gets the texts of
    /// its plugin in the language of the interface (QA-4), the host, and last the waker of the window, with which it
    /// starts what it reads on its threads.
    pub(crate) fn make(&self, id: &str, key: &str, plugin: &str) -> Native {
        let Some(factory) = self.views.iter().find_map(|views| views.factory(id)) else {
            return Native::NoFactory;
        };
        let made = catch_unwind(AssertUnwindSafe(|| {
            let view = factory(key);
            let (registry, plugin) = (self.registry.clone(), plugin.to_owned());
            let locale = rust_i18n::locale().to_string();
            view.texts(Arc::new(move |key: &str| {
                registry.text(&plugin, key, &locale)
            }));
            view.host(self.host.clone());
            let bell = self.bell.clone();
            view.connect(Arc::new(move || bell.ring()));
            view
        }));
        match made {
            Ok(view) => Native::View(view),
            Err(_) => Native::Failed,
        }
    }
}

/// The commands the handlers of the plugins passed to their views since the last frame, and whether a view changed on
/// its own threads. `focus` is where the focus is, `last` the tool window that has it or had it last. Returns whether
/// the window has to be built again.
pub(crate) fn poll(
    tool_windows: &mut ToolWindows,
    editor: &Editor,
    focus: &Focus,
    last: Option<&str>,
    now: f64,
) -> bool {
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
        run_among(tool_windows, editor, focus, last, &ids, request);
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

/// Does a command of a plugin in one of the views of its contributions `ids` that are made: the one with the focus first,
/// then the tab of a view in front of the editors, the window that had the focus last, the other windows in order and
/// the other tabs, the newest first; a view that does not have the command says so and the next is asked. Without one
/// the command is refused as the command of a view that is not open.
fn run_among(
    tool_windows: &mut ToolWindows,
    editor: &Editor,
    focus: &Focus,
    last: Option<&str>,
    ids: &[String],
    request: MainThreadRequest,
) {
    let (command, args, answer) = request.into_parts();
    let run = |view: &dyn NativeView| {
        let ran = catch_unwind(AssertUnwindSafe(|| view.run(&command, args.clone())));
        ran.unwrap_or_else(|_| Err(failed(&command)))
    };
    let is_done = |ran: &Result<(), ApiError>| !matches!(ran, Err(error) if error.code == webcyclone_view_api::NOT_OPEN);
    let mut result = Err(not_open(&command));
    let in_a_window = matches!(focus, Focus::ToolWindow(_));
    let mut windows: Vec<&String> = ids.iter().collect();
    windows.sort_by_key(|id| Some(id.as_str()) != last);
    let mut tabs: Vec<_> = editor.views.iter().rev().collect();
    tabs.sort_by_key(|tab| editor.front != Some(tab.id));
    let in_tabs = |result: &mut Result<(), ApiError>| {
        for tab in &tabs {
            if let Native::View(view) = &tab.native
                && ids.contains(&tab.view)
                && !is_done(result)
            {
                *result = run(view.as_ref());
            }
        }
    };
    if !in_a_window {
        in_tabs(&mut result);
    }
    for id in windows {
        if is_done(&result) {
            break;
        }
        if let Some(panel) = tool_windows.panels.get_mut(id)
            && let Content::Native(Native::View(view)) = &panel.content
        {
            result = run(view.as_ref());
            panel.version = panel.version.wrapping_add(1);
        }
    }
    in_tabs(&mut result);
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

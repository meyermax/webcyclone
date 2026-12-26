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

use rune::Tx;
use webcyclone_core::{
    ContextKeys, ErrorCode, Registry,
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
    ToolWindows, content_key,
    host::{Host, WantedCommand, WantedMenu},
    panel::{Content, Native},
};
use crate::{
    bell::{Bell, Inbox, forward},
    editor::{Editor, runs},
    key_contexts,
    project::Project,
    shell::{Focus, away, frame::slot_key},
    window::State,
};

/// What does not fit between the factories a plugin gives and the views its manifest contributes: a factory of nothing,
/// a window or a tab of the plugin without a factory (it says so when it is shown). For the errors of the start of a
/// project; the same check as `native_views::check` of `main`. The window Run comes with the first run
/// (docs/decisions/0201), its factory is there from the start.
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
        if !own.contains(&id.as_str()) && id != runs::WINDOW {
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

/// Takes what the plugins say of the buttons of their windows into inboxes of the window.
pub(crate) fn button_changes(
    views: &mut [NativeViews],
    project: &Project,
    bell: &Bell,
) -> Vec<Inbox<()>> {
    let taken = views
        .iter_mut()
        .filter_map(NativeViews::take_button_changes);
    let forwarded = taken.map(|changes| {
        forward(&*project.runtime, bell, changes, |changes| {
            Box::pin(changes.next())
        })
    });
    forwarded.collect()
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
            view.host(self.host.of_view(id, key));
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

/// The view of the contribution `view`: of a tool window, or of the tab of an editor view that was opened with `key`.
pub(super) fn view_of<'a>(
    s: &'a mut State,
    view: &str,
    key: &str,
) -> Option<&'a mut Box<dyn NativeView>> {
    let native = if s.tool_windows.panels.contains_key(view) {
        match &mut s.tool_windows.panels.get_mut(view)?.content {
            Content::Native(native) => native,
            _ => return None,
        }
    } else {
        let mut tabs = s.editor.views.iter_mut();
        &mut tabs.find(|tab| tab.view == view && tab.key == key)?.native
    };
    match native {
        Native::View(view) => Some(view),
        _ => None,
    }
}

/// How many frames the command of a view waits for the focus to come into the view: it takes one, and one more for the
/// conditions of the keys to follow it.
const FRAMES_TO_FOCUS: u8 = 5;

/// Runs the command of a button of a view as the person does in the view, with its conditions and its element: a button
/// can be pressed while the focus is elsewhere, and then the focus comes into the view first.
pub(super) fn run_wanted(s: &mut State, host: &Host, wanted: WantedCommand, tx: &mut Tx) {
    let context = crate::palettes::place_keys(s, tx);
    let id = &wanted.view;
    if is_inside(id, &context, tx) || wanted.waited == FRAMES_TO_FOCUS {
        return crate::palettes::run_bound(s, &wanted.command, &context, tx);
    }
    let focus = view_of(s, id, &wanted.key).and_then(|view| view.focus_key());
    focus_view(s, id, focus, tx);
    host.wait(wanted);
}

/// Opens the menu that a view asked for once the focus is in the view: the conditions of its commands are the ones of the
/// place the menu is of, which the menu takes the focus from (docs/decisions/0167).
pub(super) fn open_wanted_menu(s: &mut State, host: &Host, wanted: WantedMenu, tx: &mut Tx) {
    let context = crate::palettes::place_keys(s, tx);
    if is_inside(&wanted.window, &context, tx) || wanted.waited == FRAMES_TO_FOCUS {
        let place = tx.active_key_context();
        return super::menu::open_of_view(s, wanted, &place, tx);
    }
    let focus = view_of(s, &wanted.window, &wanted.key).and_then(|view| view.focus_key());
    focus_view(s, &wanted.window, focus, tx);
    host.wait_with_menu(wanted);
}

/// The focus goes to the element a view takes it with, or to the content of its window.
fn focus_view(s: &mut State, id: &str, key: Option<String>, tx: &mut Tx) {
    away::focus(s, id, key.unwrap_or_else(|| content_key(id)), tx);
}

/// Whether the focus is within the view `id`. The place of a view gives the focus on to the view ([`focus_inside`]), where
/// the rest of its conditions are.
fn is_inside(id: &str, context: &ContextKeys, tx: &Tx) -> bool {
    context.has_value(key_contexts::TOOL_WINDOW, id) && tx.focused() != Some(&content_key(id))
        || context.has_value(key_contexts::VIEW, id)
}

/// The focus that came to a tool window goes on to the element its native view takes it with (`NativeView::focus_key`):
/// the shell gives it to the place of the window, a tab and a menu to its content.
pub(super) fn focus_inside(s: &State, shown: &[String], tx: &mut Tx) {
    let Some(id) = shown.iter().find(|id| s.shell.places.has_focus(id)) else {
        return;
    };
    let Some(slot) = s.shell.places.slot_of(id) else {
        return;
    };
    let content = content_key(id);
    let outside = tx
        .focused()
        .is_some_and(|key| key == content || key == slot_key(slot) || key == away::CARD_KEY);
    // A menu of the window has its keys while it is open.
    if !outside || s.tool_windows.menu(id).is_some() {
        return;
    }
    let view = s
        .tool_windows
        .panel(id)
        .and_then(|panel| panel.native_view());
    if let Some(key) = view.and_then(|view| view.focus_key()) {
        tx.focus_when_shown_in(content, key, false);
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

/// The project closes: the views of the tool windows give what they keep, before the stores of the plugins are written.
pub(crate) fn closes(tool_windows: &ToolWindows) {
    for panel in tool_windows.panels.values() {
        if let Content::Native(Native::View(view)) = &panel.content {
            // The end goes on without what a view that panics keeps (REL-1).
            let _ = catch_unwind(AssertUnwindSafe(|| view.closes()));
        }
    }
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

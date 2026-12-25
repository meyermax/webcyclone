//! The tabs of the native views in the editors (docs/decisions/0051, 0052, 0163): a built-in plugin opens a tab of its
//! `editor-view` for a key of its own (`native-views.open`), such as the difference of a file; one tab for a view and a
//! key. The factory of the view makes it when the tab opens, the view says the title of its tab and draws its content
//! (`webcyclone_view_api::NativeView`); the tab is shown, selected and closed as the tab of a document, and is not
//! opened again when the application starts.
//!
//! The tabs of documents and of views have their numbers from one count, and the splits have the order of all of them
//! ([`super::splits`]).

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
};

use async_channel::{Receiver, Sender};
use rune::{El, KeyEvent, TextStyle, Tx, col, text};
use rust_i18n::t;
use webcyclone_core::{
    ErrorCode, Registry,
    api::{
        commands::Argument,
        errors::ApiError,
        native_views::{EditorView, NativeViews},
        themes::ColorRole,
    },
};

use super::Editor;
use crate::{
    shell::Focus,
    tool_windows::{self, MENUS, Native, ViewMaker},
    window::State,
};

/// What a plugin asked for, in the order it asked.
#[derive(Debug, PartialEq, Eq)]
pub enum ViewRequest {
    Open {
        view: String,
        key: String,
        focus: bool,
    },
    Close {
        view: String,
        key: String,
    },
}

/// The requests of the plugins, for the window.
pub type ViewRequests = Receiver<ViewRequest>;

/// The service `native-views` and the requests it passes to the window.
pub fn native_views(registry: Registry) -> (Arc<dyn NativeViews>, ViewRequests) {
    let (requests, receiver) = async_channel::unbounded();
    (Arc::new(Service { registry, requests }), receiver)
}

struct Service {
    registry: Registry,
    requests: Sender<ViewRequest>,
}

impl Service {
    fn request(&self, view: &str, request: ViewRequest) -> Result<(), ApiError> {
        if self.registry.find::<EditorView>(view).is_none() {
            return Err(ErrorCode::NativeViewsUnknown.error(
                format!("native view {view}"),
                "there is no such editor view",
                "the id of a registered `editor-view`",
                "correct the id or contribute the editor view",
            ));
        }
        // Without a window nobody takes the request, and it is dropped (REL-1).
        let _ = self.requests.try_send(request);
        Ok(())
    }
}

impl NativeViews for Service {
    fn open(&self, view: String, key: String, focus: bool) -> Result<(), ApiError> {
        self.request(&view.clone(), ViewRequest::Open { view, key, focus })
    }

    fn close(&self, view: String, key: String) -> Result<(), ApiError> {
        self.request(&view.clone(), ViewRequest::Close { view, key })
    }
}

/// A tab of a native view.
pub struct ViewTab {
    /// From the count of the tabs of documents.
    pub id: u64,
    /// The id of the `editor-view`.
    pub view: String,
    /// What the plugin opened it with.
    pub key: String,
    pub(crate) native: Native,
    /// Which request of a plugin for a tab was the last one for this tab.
    pub(super) asked: u64,
    /// Who waits until the tab closes (U49).
    pub(super) visits: Vec<super::visits::Visit>,
}

impl ViewTab {
    /// The name of the tab, as `editor.close-tab` takes it.
    pub fn name(&self) -> String {
        format!("{}:{}", self.view, self.key)
    }

    /// What the bar of the tabs shows: the title the view says, the key without a view.
    pub fn title(&self) -> String {
        let said = match &self.native {
            Native::View(view) => catch_unwind(AssertUnwindSafe(|| view.title())).ok(),
            _ => None,
        };
        said.unwrap_or_else(|| self.key.clone())
    }
}

/// The key of the content of a tab of a view: the keys of the elements of the view are in it.
pub fn content_key(id: u64) -> String {
    format!("native-tab-{id}")
}

impl Editor {
    /// The tab of a view in front.
    pub fn front_view(&self) -> Option<&ViewTab> {
        let id = self.front?;
        self.views.iter().find(|tab| tab.id == id)
    }

    /// The view in front gets the focus in the next frame, such as after its menu.
    pub(crate) fn give_the_view_the_focus(&mut self) {
        self.focus_the_view = self.front_view().is_some();
    }
}

/// Does what the plugins asked for since the last frame, asks the views whether they changed and lets the one in front
/// settle. Returns whether the window has to be built again.
pub(super) fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let requests = match &s.editor.view_requests {
        Some(inbox) => inbox.drain(),
        None => Vec::new(),
    };
    let mut changed = false;
    for request in requests {
        match request {
            ViewRequest::Open { view, key, focus } => open(s, &view, &key, focus),
            ViewRequest::Close { view, key } => {
                if let Some(id) = find(&s.editor, &view, &key) {
                    close(&mut s.editor, id);
                }
            }
        }
        changed = true;
    }
    for tab in &s.editor.views {
        if let Native::View(view) = &tab.native {
            changed |= catch_unwind(AssertUnwindSafe(|| view.poll(now))).unwrap_or(false);
        }
    }
    if std::mem::take(&mut s.editor.focus_the_view) && s.editor.front_view().is_some() {
        focus(s, tx);
        changed = true;
    }
    let front = s.editor.front;
    let came = std::mem::replace(&mut s.editor.settled, front) != front;
    if let Some(ViewTab {
        native: Native::View(view),
        ..
    }) = s.editor.front_view()
    {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            if came {
                view.shown();
            }
            view.settle(tx);
        }));
    }
    changed
}

/// The focus goes to the view in front; `false` when no view is.
pub fn focus(s: &mut State, tx: &mut Tx) -> bool {
    let Some(tab) = s.editor.front_view() else {
        return false;
    };
    let content = content_key(tab.id);
    let inside = match &tab.native {
        Native::View(view) => view.focus_key(),
        _ => None,
    };
    s.shell.places.focus_moved(Focus::Editors);
    match inside {
        Some(key) => tx.focus_when_shown_in(content, key, false),
        None => tx.focus_when_shown(content, false),
    }
    true
}

/// Opens the tab of a view for a key, or brings the one there is to the front. Without `focus` the focus stays where it
/// was, unless it was in the tab that is covered now.
fn open(s: &mut State, view: &str, key: &str, focus: bool) {
    let id = match find(&s.editor, view, key) {
        Some(id) => id,
        None => {
            let Some(maker) = ViewMaker::of(s) else {
                return;
            };
            // The plugin may be gone meanwhile.
            let Some(entry) = maker.registry.find::<EditorView>(view) else {
                return;
            };
            let native = maker.make(view, key, entry.plugin.as_str());
            add(&mut s.editor, view, key, native)
        }
    };
    s.editor.asked_for_views += 1;
    let asked = s.editor.asked_for_views;
    if let Some(tab) = s.editor.views.iter_mut().find(|tab| tab.id == id) {
        tab.asked = asked;
    }
    let was_in_the_editors = *s.shell.places.focus() == Focus::Editors;
    super::bring_to_front(&mut s.editor, id);
    s.editor.focus_the_view = focus || was_in_the_editors;
}

/// The tab of a view that was opened with `key`.
pub(crate) fn find(editor: &Editor, view: &str, key: &str) -> Option<u64> {
    let mut tabs = editor.views.iter();
    let found = tabs.find(|tab| tab.view == view && tab.key == key);
    found.map(|tab| tab.id)
}

/// A tab for a view that was made; it is not in front yet.
pub(super) fn add(editor: &mut Editor, view: &str, key: &str, native: Native) -> u64 {
    editor.next_id += 1;
    let id = editor.next_id;
    editor.views.push(ViewTab {
        id,
        view: view.to_owned(),
        key: key.to_owned(),
        native,
        asked: 0,
        visits: Vec::new(),
    });
    id
}

/// Whether the view lets the person close its tab; one that panics does.
pub(super) fn may_close(editor: &Editor, id: u64) -> bool {
    let tab = editor.views.iter().find(|tab| tab.id == id);
    match tab.map(|tab| &tab.native) {
        Some(Native::View(view)) => {
            catch_unwind(AssertUnwindSafe(|| view.may_close())).unwrap_or(true)
        }
        _ => true,
    }
}

/// The tab of a view goes, and its view with it.
pub(super) fn close(editor: &mut Editor, id: u64) {
    let next = super::splits::tabs::left(editor, id);
    editor.views.retain(|tab| tab.id != id);
    if editor.front == Some(id) {
        editor.front = None;
        editor.dirty = true;
        if let Some(next) = next {
            super::bring_to_front(editor, next);
        }
    }
}

/// The scenes of the station S2 (docs/decisions/0163): the difference of `src/main.ts` of the project, which is in a
/// repository of git (`scripts/benchmark.sh` makes one), in both themes.
pub const SCENES: &[crate::window::Scene] = &[
    ("s2-diff", |s| scene_diff(s, false)),
    ("s2-diff-dark", |s| scene_diff(s, true)),
    ("s2-marks", |s| scene_marks(s, false)),
    ("s2-marks-dark", |s| scene_marks(s, true)),
];

fn scene_diff(s: &mut State, dark: bool) {
    crate::window::set_dark(s, dark);
    if let Some(project) = &s.project {
        let file = Argument::new("path", "src/main.ts");
        project.runner.run_with("git.show-diff", vec![file]);
    }
}

/// The file of [`scene_diff`] in the editor: its changes are marked before the numbers of the lines.
fn scene_marks(s: &mut State, dark: bool) {
    crate::window::set_dark(s, dark);
    if let Some(project) = &s.project {
        let file = Argument::new("path", "src/main.ts");
        project
            .runner
            .run_with(super::plugin::OPEN_FILE, vec![file]);
    }
}

/// The content of the tab of a view: what the view draws, or why there is nothing. The window of the system is `height`
/// high, its menu does not go below it.
pub(super) fn content(s: &State, tab: &ViewTab, height: f32) -> El {
    // The fonts of the window measure the line of the code while the view is built.
    let mut look = s.look.clone();
    look.code_line = s.code_font.style().line_px();
    let look = &look;
    let message = |words: String, color, role: &'static str| {
        text(words)
            .role(role)
            .font(TextStyle::new(crate::theme::TEXT_SIZE, 400.))
            .color(color)
            .padding(12.)
    };
    let failed = || {
        message(
            t!("native_views.failed").into_owned(),
            look.color(ColorRole::Error),
            "alert",
        )
    };
    let body = match &tab.native {
        Native::View(view) => {
            catch_unwind(AssertUnwindSafe(|| view.view(look))).unwrap_or_else(|_| failed())
        }
        Native::Failed => failed(),
        Native::NoFactory | Native::NotShown => message(
            t!("tool_windows.no_view").into_owned(),
            look.muted(),
            "status",
        ),
    };
    let key = content_key(tab.id);
    let mut content = col();
    for menu in tool_windows::menus_of_a_view(s, &key, height) {
        content = content.portal(MENUS, menu);
    }
    content
        .key(key.clone())
        .role("region")
        .label(tab.title())
        .focusable(true)
        .no_focus_ring()
        .on_key(move |s: &mut State, event: &KeyEvent, tx: &mut Tx| {
            tool_windows::key_of_the_menu(s, &key, event, tx)
        })
        .w_full()
        .h_full()
        .min_h(0.)
        .child(body.grow(1.).min_h(0.))
}

#[cfg(test)]
mod tests;

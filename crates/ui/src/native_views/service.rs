//! The service `native-views`: a plugin opens and closes the tabs of its views from any thread, the window
//! does it in the main thread.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_channel::{Receiver, Sender};
use gpui_kit::{App, AppContext as _, Entity, SharedString, WeakEntity, Window};
use webcyclone_core::{
    ErrorCode, Registry,
    api::{
        errors::ApiError,
        native_views::{EditorView, NativeViews},
    },
};

use super::{Made, NativeTab, WindowViews, forget, make, no_view};
use crate::{MainWindow, per_window};

/// The service and the requests it collects, for [`connect`](super::connect).
pub fn native_views(registry: Registry) -> (Arc<dyn NativeViews>, NativeViewRequests) {
    // One signal is enough: whoever takes it takes everything that is pending.
    let (signal, signals) = async_channel::bounded(1);
    let pending = Arc::<Mutex<Vec<Request>>>::default();
    let service = Service {
        registry,
        pending: pending.clone(),
        signal,
    };
    (Arc::new(service), NativeViewRequests { pending, signals })
}

struct Service {
    registry: Registry,
    pending: Arc<Mutex<Vec<Request>>>,
    signal: Sender<()>,
}

/// What a plugin asked for, in the order it asked.
#[derive(Debug, PartialEq, Eq)]
enum Request {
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

impl Service {
    fn check(&self, view: &str) -> Result<(), ApiError> {
        if self.registry.find::<EditorView>(view).is_some() {
            return Ok(());
        }
        Err(ErrorCode::NativeViewsUnknown.error(
            format!("native view {view}"),
            "there is no such editor view",
            "the id of a registered `editor-view`",
            "correct the id or contribute the editor view",
        ))
    }

    fn request(&self, request: Request) {
        if self.signal.is_closed() {
            return; // together with the window: nobody will take the request
        }
        lock(&self.pending).push(request);
        // The channel is full when a signal is there already.
        let _ = self.signal.try_send(());
    }
}

impl NativeViews for Service {
    fn open(&self, view: String, key: String, focus: bool) -> Result<(), ApiError> {
        self.check(&view)?;
        self.request(Request::Open { view, key, focus });
        Ok(())
    }

    fn close(&self, view: String, key: String) -> Result<(), ApiError> {
        self.check(&view)?;
        self.request(Request::Close { view, key });
        Ok(())
    }
}

/// What plugins asked for and the window has not done yet.
pub struct NativeViewRequests {
    pending: Arc<Mutex<Vec<Request>>>,
    signals: Receiver<()>,
}

fn lock(pending: &Mutex<Vec<Request>>) -> MutexGuard<'_, Vec<Request>> {
    pending.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Does the requests in the window, as long as it is there.
pub(super) fn serve(
    requests: NativeViewRequests,
    main_window: WeakEntity<MainWindow>,
    window: &Window,
    cx: &App,
) {
    window
        .spawn(cx, async move |cx| {
            while requests.signals.recv().await.is_ok() {
                let pending = std::mem::take(&mut *lock(&requests.pending));
                let done = cx.update(|window, cx| {
                    let Some(main_window) = main_window.upgrade() else {
                        return;
                    };
                    for request in pending {
                        match request {
                            Request::Open { view, key, focus } => {
                                open(&main_window, &view, &key, focus, window, cx);
                            }
                            Request::Close { view, key } => {
                                if let Some(tab) = find(&view, &key, window, cx) {
                                    close(&main_window, &tab, window, cx);
                                }
                            }
                        }
                    }
                });
                if done.is_err() {
                    return; // the window is closed
                }
            }
        })
        .detach();
}

/// The tab of a view for a key in this window.
fn find(view: &str, key: &str, window: &Window, cx: &App) -> Option<Entity<NativeTab>> {
    let here = window.window_handle().window_id();
    let tabs = &per_window::get::<WindowViews>(here, cx)?.tabs;
    let mut tabs = tabs.iter();
    tabs.find(|tab| tab.read(cx).is(view, key)).cloned()
}

/// Opens the tab of a view for a key, or brings the one there is to the front: one tab for a view and a key.
/// Without `focus` the focus stays where it was.
pub(super) fn open(
    main_window: &Entity<MainWindow>,
    view: &str,
    key: &str,
    focus: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let before = window.focused(cx);
    match find(view, key, window, cx) {
        Some(tab) => {
            main_window.update(cx, |main_window, cx| {
                main_window.select_tab(tab.entity_id(), window, cx);
            });
        }
        None => {
            let registry = main_window.read(cx).calls().registry().clone();
            // The plugin may be gone meanwhile.
            let Some(entry) = registry.find::<EditorView>(view) else {
                return;
            };
            let made = make(
                view,
                entry.plugin.as_str(),
                key,
                None,
                &registry,
                window,
                cx,
            );
            let native = match made {
                Made::View(native) => native,
                other => no_view(&other, SharedString::new(key), cx),
            };
            let tab = cx.new(|_| NativeTab::new(view, key, native));
            let here = window.window_handle().window_id();
            if let Some(views) = per_window::get_mut::<WindowViews>(here, cx) {
                views.tabs.push(tab.clone());
            }
            let panel = gpui_kit::component::dock::panel_handle(tab);
            main_window.update(cx, |main_window, cx| {
                main_window.open_tab(panel, window, cx);
            });
        }
    }
    // After the area has heard that the tab joined its split, which gives the tab the focus.
    if !focus && let Some(before) = before {
        window.defer(cx, move |window, cx| window.focus(&before, cx));
    }
}

/// Closes a tab of a view; its view goes with it.
pub fn close(
    main_window: &Entity<MainWindow>,
    tab: &Entity<NativeTab>,
    window: &mut Window,
    cx: &mut App,
) {
    let here = window.window_handle().window_id();
    if let Some(views) = per_window::get_mut::<WindowViews>(here, cx) {
        views.tabs.retain(|open| open != tab);
    }
    let view = tab.read(cx).view().view().entity_id();
    forget(here, view, cx);
    main_window.update(cx, |main_window, cx| {
        main_window.close_tab(tab.clone(), window, cx);
    });
}

/// Closes the tab of a view by the name of the tab, as its close button names it (UI-3); `false` when no tab
/// of a view has the name.
pub fn close_named(
    main_window: &Entity<MainWindow>,
    name: &str,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let here = window.window_handle().window_id();
    let tab = per_window::get::<WindowViews>(here, cx).and_then(|views| {
        let mut tabs = views.tabs.iter();
        tabs.find(|tab| tab.read(cx).name() == name).cloned()
    });
    let Some(tab) = tab else {
        return false;
    };
    close(main_window, &tab, window, cx);
    true
}

/// The tabs of the views in this window, in the order they were opened.
pub fn tabs(window: &Window, cx: &App) -> Vec<Entity<NativeTab>> {
    let here = window.window_handle().window_id();
    let views = per_window::get::<WindowViews>(here, cx);
    views.map(|views| views.tabs.clone()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// REL-1: a plugin outlives the window: its requests are not kept for ever.
    #[test]
    fn rel1_nothing_is_collected_without_a_window() {
        let (signal, signals) = async_channel::bounded(1);
        let pending = Arc::<Mutex<Vec<Request>>>::default();
        let service = Service {
            registry: Registry::new(),
            pending: pending.clone(),
            signal,
        };
        let close = || Request::Close {
            view: "a.b".into(),
            key: "k".into(),
        };
        service.request(close());
        assert_eq!(lock(&pending).len(), 1);
        drop(signals);
        service.request(close());
        assert_eq!(lock(&pending).len(), 1);
    }

    /// AG-6: a view nobody contributed is an error that names it, also for a close.
    #[test]
    fn ag6_an_unknown_view_is_an_error_of_its_area() {
        let (service, _requests) = native_views(Registry::new());
        for result in [
            service.open("git.diff".into(), "a.ts".into(), true),
            service.close("git.diff".into(), "a.ts".into()),
        ] {
            let error = result.unwrap_err();
            assert_eq!(error.code, "native-views.unknown");
            assert_eq!(error.place, "native view git.diff");
        }
    }
}

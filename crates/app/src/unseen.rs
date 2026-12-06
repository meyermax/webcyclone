//! A window the screen does not draw does not keep the plugins of its project waiting (review B of stage 5, finding
//! A1, docs/decisions/0104). No code of a third-party plugin runs before the first frame of the window of its project
//! (PL-3): so that the first frame does not wait for it. A window that the screen does not show — covered by others,
//! on another Space, the display asleep, a tab behind another tab, a project of the last run put together behind the
//! window in front (REL-3) — gets no frames at all, and there is no frame to delay: its plugins run once the window is
//! hidden for [`UNSEEN_AFTER`] without a frame.
//!
//! Whether the screen shows the window is what GPUI says of it (`Window::visibility`, the occlusion state of AppKit);
//! nothing of the copy of GPUI is changed. One timer when the window opens and one each time it is hidden before its
//! first frame: nothing polls, and after the gate opens nothing is left (AR-4).

use std::time::Duration;

use gpui_kit::{AnyWindowHandle, App};
use webcyclone_plugin_host::lifecycle::{ProjectPlugins, WeakProjectPlugins};

/// How long a window that the screen does not show waits for its first frame before the plugins of its project may
/// run: four times the first frame of a cold start in a release build (214–239 ms, stage 4), so that a window
/// that is shown a moment after it opens — the occlusion of AppKit is known one turn of its loop later — still opens
/// the gate by its frame.
pub const UNSEEN_AFTER: Duration = Duration::from_secs(1);

/// The plugins of the project of `window` run [`UNSEEN_AFTER`] after it opens, or after it is hidden, if it is hidden
/// then and no frame came: the first frame opens the gate as before (`on_next_frame` of `open_now`).
pub(crate) fn follow(window: AnyWindowHandle, plugins: &ProjectPlugins, cx: &mut App) {
    // Weak: the window does not keep the plugins of a closed project.
    let plugins = plugins.downgrade();
    look_later(window, plugins.clone(), cx);
    let _ = window.update(cx, |_, window, _| {
        window
            .observe_window_visibility(move |visibility, window, cx| {
                let waits = plugins
                    .upgrade()
                    .is_some_and(|plugins| !plugins.gate_is_open());
                if !visibility.is_visible() && waits {
                    look_later(window.window_handle(), plugins.clone(), cx);
                }
            })
            .detach();
    });
}

/// One timer: when it ends, a window still hidden and without its first frame lets its plugins run.
fn look_later(window: AnyWindowHandle, plugins: WeakProjectPlugins, cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(UNSEEN_AFTER).await;
        let Some(plugins) = plugins.upgrade().filter(|plugins| !plugins.gate_is_open()) else {
            return;
        };
        // The window, and the application, may be gone: then nothing is to be done.
        let hidden = window.update(cx, |_, window, _| !window.is_visible());
        let hidden = hidden.unwrap_or(false);
        if hidden {
            // No frame is drawn: none is delayed by the code of plugins.
            plugins.first_frame();
        }
    })
    .detach();
}

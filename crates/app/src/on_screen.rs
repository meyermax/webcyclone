//! Whether a project is on the screen, for the turns of the starts of its language servers (NAV-1, REL-1,
//! docs/decisions/0119): a server starts only for a project on the screen, one at a time in the process.
//!
//! On the screen means: the system draws at least a part of its window — not a tab behind another tab of the window,
//! not minimized, not wholly covered by other windows, not on another Space nor on a display asleep (`Window::is_visible`,
//! the occlusion state of AppKit as GPUI 0.3.14 tells it) —, or the window is the active one, whose occlusion AppKit may
//! tell a turn of its loop later. Two windows side by side are both on the screen; the active one goes first. Nothing
//! polls: GPUI calls back when the visibility or the activation of the window changes.

use gpui_kit::{AnyWindowHandle, App, Entity, Window};
use webcyclone_core::ProjectTurns;

/// The turns of the project of `window` hear whether it is on the screen and active, now and whenever that changes;
/// `view` is an entity of the window that lives as long as it.
pub(crate) fn follow<T: 'static>(
    view: &Entity<T>,
    window: AnyWindowHandle,
    turns: ProjectTurns,
    cx: &mut App,
) {
    let _ = window.update(cx, |_, window, cx| {
        tell(&turns, window);
        view.update(cx, |_, cx| {
            let shown = turns.clone();
            cx.observe_window_visibility(window, move |_, _, window, _| tell(&shown, window))
                .detach();
            cx.observe_window_activation(window, move |_, window, _| tell(&turns, window))
                .detach();
        });
    });
}

fn tell(turns: &ProjectTurns, window: &Window) {
    let active = window.is_window_active();
    turns.set_active(active);
    turns.set_shown(active || window.is_visible());
}

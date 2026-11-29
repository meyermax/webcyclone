//! What the core keeps for each window of a project: found by the window where a key, an action, a palette,
//! a notification or a question comes from, never by "the last one" (UI-8, docs/decisions/0038). A value
//! goes when its window closes, and with it what it holds: the closures of commands, tasks, entities.

use std::collections::HashMap;

use gpui_kit::{App, Global, WindowId};

/// The values of one kind, by window.
struct PerWindow<T>(HashMap<WindowId, T>);

impl<T: 'static> Global for PerWindow<T> {}

/// Keeps `value` for `window` until it closes; replaces the one it had.
pub(crate) fn insert<T: 'static>(window: WindowId, value: T, cx: &mut App) {
    if !cx.has_global::<PerWindow<T>>() {
        cx.set_global(PerWindow::<T>(HashMap::new()));
        cx.on_window_closed(|cx, window| {
            // Dropped after the global is let go: what it holds may look at globals.
            let gone = cx.global_mut::<PerWindow<T>>().0.remove(&window);
            drop(gone);
        })
        .detach();
    }
    let replaced = cx.global_mut::<PerWindow<T>>().0.insert(window, value);
    drop(replaced);
}

/// The value of `window`, if it has one.
pub(crate) fn get<T: 'static>(window: WindowId, cx: &App) -> Option<&T> {
    cx.try_global::<PerWindow<T>>()?.0.get(&window)
}

pub(crate) fn get_mut<T: 'static>(window: WindowId, cx: &mut App) -> Option<&mut T> {
    if !cx.has_global::<PerWindow<T>>() {
        return None;
    }
    cx.global_mut::<PerWindow<T>>().0.get_mut(&window)
}

/// The windows that have a value of this kind, with it.
pub(crate) fn all<T: 'static>(cx: &App) -> impl Iterator<Item = (WindowId, &T)> {
    let values = cx
        .try_global::<PerWindow<T>>()
        .map(|values| values.0.iter());
    values
        .into_iter()
        .flatten()
        .map(|(window, value)| (*window, value))
}

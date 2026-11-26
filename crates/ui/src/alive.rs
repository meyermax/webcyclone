//! Whether the application of a task is still there.
//!
//! A task that the application spawned outlives it: it waits for a store or a plugin, which may wake it
//! after the application was released. `AsyncApp` of GPUI 0.3.14 panics then ("app was released before
//! async operation completed"); the context of a window and an entity answer an error instead. So a task
//! that is woken by something else than the application looks first, and ends quietly.

use gpui_kit::{App, AppContext as _, Entity, Global, WeakEntity};

/// An entity of the application that lives as long as it does.
struct Anchor;

struct Anchors(Entity<Anchor>);

impl Global for Anchors {}

/// Answers whether the application it was taken from is still there. A clone answers the same.
#[derive(Clone)]
pub struct Alive(WeakEntity<Anchor>);

impl Alive {
    pub fn of(cx: &mut App) -> Self {
        if !cx.has_global::<Anchors>() {
            let anchor = cx.new(|_| Anchor);
            cx.set_global(Anchors(anchor));
        }
        Self(cx.global::<Anchors>().0.downgrade())
    }

    /// `false` when the application was released: its entities are gone with it.
    pub fn is_alive(&self) -> bool {
        self.0.upgrade().is_some()
    }
}

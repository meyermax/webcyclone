//! How a native view that works on threads of its own wakes the window it is in (docs/decisions/0160).
//!
//! A window of Rune at rest draws no frames, and its `poll` runs only when something wakes it. The window asks every
//! native view whether it changed ([`crate::NativeView::poll`]) when it polls; a view whose change comes from another
//! thread — the output of a program in the terminal, the answer of the core to a question — rings its [`Wake`], and
//! the window polls once. The plugin takes the wake of its views when it makes them ([`crate::NativeViews::wake`]);
//! the window that hosts the views connects it to its own waker ([`Wake::connect`]) when it takes them.

use std::sync::{Arc, Mutex, PoisonError};

/// What wakes the window: Rune's waker of the window, or what rings it.
pub type Ring = Arc<dyn Fn() + Send + Sync>;

/// Wakes the window of the views of a plugin, from any thread. A clone wakes the same window; nothing happens before
/// the window connected it.
#[derive(Clone, Default)]
pub struct Wake(Arc<Mutex<Option<Ring>>>);

impl Wake {
    /// For the window: from now on a [`Wake::wake`] calls `ring`, such as `move || bell.ring()`.
    pub fn connect(&self, ring: Ring) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(ring);
    }

    /// For the view: the window polls soon and asks the views whether they changed.
    pub fn wake(&self) {
        let ring = self.0.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(ring) = ring {
            ring();
        }
    }

    /// Whether a window connected it.
    pub fn is_connected(&self) -> bool {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).is_some()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// RU-7: a view wakes the window it is in once the window connected its wake, from another thread too; before
    /// that a wake does nothing.
    #[test]
    fn ru7_a_view_wakes_its_window_once_the_window_connected_it() {
        let wake = Wake::default();
        wake.wake();
        assert!(!wake.is_connected());
        let rings = Arc::new(AtomicUsize::new(0));
        let counted = rings.clone();
        wake.clone().connect(Arc::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
        }));
        assert!(wake.is_connected());
        let other = wake.clone();
        std::thread::spawn(move || other.wake()).join().unwrap();
        wake.wake();
        assert_eq!(rings.load(Ordering::SeqCst), 2);
    }
}

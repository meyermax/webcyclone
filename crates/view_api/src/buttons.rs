//! Which tool windows of a built-in plugin have a button at the edge of the window now. The contract has no word for it: a
//! window that its plugin contributes has a button. A window that says nothing to a person before they set something up,
//! such as SonarQube without a server (docs/decisions/0209), takes no place there; Find Action, the menu View and More
//! Tool Windows have it all the same.

use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use async_channel::{Receiver, Sender};

/// Says it, from any thread. A clone is about the same windows.
#[derive(Clone)]
pub struct WindowButtons {
    /// The ids of the windows without a button: every other one has it.
    without: Arc<Mutex<BTreeSet<String>>>,
    changed: Sender<()>,
}

/// The news of [`WindowButtons`]: the window of the project takes them and draws the buttons again.
pub struct ButtonChanges(Receiver<()>);

pub(crate) fn window_buttons() -> (WindowButtons, ButtonChanges) {
    let (changed, changes) = async_channel::unbounded();
    let without = Arc::default();
    (WindowButtons { without, changed }, ButtonChanges(changes))
}

impl WindowButtons {
    fn without(&self) -> MutexGuard<'_, BTreeSet<String>> {
        self.without.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the tool window `id` has its button from now on.
    pub fn set(&self, id: &str, has_button: bool) {
        let is_new = match has_button {
            true => self.without().remove(id),
            false => self.without().insert(id.to_owned()),
        };
        if is_new {
            // The window of the project may be gone.
            let _ = self.changed.try_send(());
        }
    }

    pub fn has(&self, id: &str) -> bool {
        !self.without().contains(id)
    }
}

impl ButtonChanges {
    /// The next change; `None` when nobody can say any more.
    pub async fn next(&self) -> Option<()> {
        self.0.recv().await.ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UI-2: a window has a button until its plugin says otherwise, and only a change is told.
    #[test]
    fn ui2_a_window_has_a_button_unless_its_plugin_takes_it() {
        let (buttons, changes) = window_buttons();
        assert!(buttons.has("a.window"));
        buttons.set("a.window", true);
        assert!(changes.0.try_recv().is_err(), "nothing changed");
        buttons.clone().set("a.window", false);
        assert!(!buttons.has("a.window") && buttons.has("a.other"));
        assert!(changes.0.try_recv().is_ok());
        buttons.set("a.window", false);
        assert!(changes.0.try_recv().is_err(), "nothing changed");
        buttons.set("a.window", true);
        assert!(buttons.has("a.window") && changes.0.try_recv().is_ok());
    }
}

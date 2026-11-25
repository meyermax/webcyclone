//! Whether the project is trusted (SEC-2).

use std::sync::{Arc, Mutex};

use crate::{
    api::project::ProjectEvent,
    call::Calls,
    lock,
    updates::{Subscribers, Updates},
};

/// The mark "the project is trusted". A project is not until the user says so. A clone is the same mark.
///
/// Whoever asks the user sets it and keeps it between the runs of the application; plugins read it
/// with `project.is-trusted`.
#[derive(Clone)]
pub struct ProjectTrust {
    calls: Calls,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    is_trusted: bool,
    subscribers: Subscribers<()>,
}

impl ProjectTrust {
    pub fn new(calls: Calls) -> Self {
        Self {
            calls,
            state: Arc::default(),
        }
    }

    pub fn is_trusted(&self) -> bool {
        lock(&self.state).is_trusted
    }

    /// Tells the plugins that listen to the project and the subscribers when it changes.
    pub fn set(&self, is_trusted: bool) {
        // The events are in the order of the changes, so they are sent under the lock: that only puts
        // them into the queues of the plugins.
        let mut state = lock(&self.state);
        if state.is_trusted == is_trusted {
            return;
        }
        state.is_trusted = is_trusted;
        state.subscribers.notify([()]);
        self.calls
            .project_event(ProjectEvent::TrustChanged(is_trusted));
    }

    /// Whenever the mark changes from now on.
    pub fn subscribe(&self) -> Updates<()> {
        lock(&self.state).subscribers.add()
    }
}

#[cfg(test)]
mod tests {
    use std::{
        path::Path,
        sync::{Arc, Mutex},
    };

    use super::*;
    use crate::{
        api::{Plugin, listeners::ProjectListener, project::Project as _},
        point::TrustLevel,
        project::LocalProject,
        registry::Registry,
        testing::{ManualRuntime, handlers, plugin},
    };

    #[test]
    fn sec2_a_project_is_not_trusted_until_the_user_says_so() {
        let runtime = ManualRuntime::new();
        let registry = Registry::new();
        let trust = ProjectTrust::new(Calls::new(registry.clone(), runtime.clone()));
        let log = Arc::new(Mutex::new(Vec::new()));
        let heard = log.clone();
        let listener = Plugin {
            handlers: handlers(move |call| {
                heard.lock().unwrap().push(call);
                std::future::ready(Ok(()))
            }),
            ..plugin(
                "a",
                vec![
                    ProjectListener {
                        file_changes: false,
                    }
                    .into(),
                ],
            )
        };
        registry.register(listener, TrustLevel::BuiltIn).unwrap();
        let project = LocalProject::new(Path::new("/project"), runtime.clone()).unwrap();
        assert!(!project.is_trusted());
        let project = project.with_trust(trust.clone());
        assert!(!project.is_trusted());

        let mut updates = trust.subscribe();
        trust.set(false);
        assert!(updates.try_next().is_empty());
        trust.set(true);
        runtime.run();
        assert!(project.is_trusted());
        trust.set(true);
        trust.set(false);
        runtime.run();
        assert!(!project.is_trusted());
        assert_eq!(updates.try_next().len(), 1);
        assert_eq!(*log.lock().unwrap(), ["trusted true", "trusted false"]);
    }
}

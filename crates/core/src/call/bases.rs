//! Questions to the provider of version control (`vcs-handler`): the base of a file and its annotations
//! (GIT-1, GIT-6). Whoever shows them asks: the editor, for the documents it has open.

use std::time::Duration;

use super::{Calls, Request, running::Handle};
use crate::{
    api::{
        Handlers,
        vcs::{Annotation, FileBase, VcsProvider},
    },
    registry::Found,
};

/// `vcs-handler.base`: the provider reads one blob.
pub const BASE_LIMIT: Duration = Duration::from_secs(5);
/// `vcs-handler.annotations`: blame of a big file takes a second or two (docs/decisions/0051).
pub const ANNOTATIONS_LIMIT: Duration = Duration::from_secs(30);

impl Calls {
    /// The base of a file of the project, or none when there is no provider. Dropping the request cancels
    /// it. The question does not wait for the events of the plugin: the base is of the repository, not of
    /// the document.
    pub fn vcs_base(&self, path: &str) -> Option<Request<Option<FileBase>>> {
        let provider = self.vcs_provider()?;
        let (id, path) = (provider.entry.value.id.clone(), path.to_owned());
        let handle: Handle<Option<FileBase>> = Box::new(move |handlers: &Handlers| {
            Some(handlers.vcs_handler.as_ref()?.base(id, path))
        });
        Some(self.ask_provider(provider, BASE_LIMIT, "base", handle))
    }

    /// Who last changed the lines of the base of a file, or none when there is no provider.
    pub fn vcs_annotations(&self, path: &str) -> Option<Request<Vec<Annotation>>> {
        let provider = self.vcs_provider()?;
        let (id, path) = (provider.entry.value.id.clone(), path.to_owned());
        let handle: Handle<Vec<Annotation>> = Box::new(move |handlers: &Handlers| {
            Some(handlers.vcs_handler.as_ref()?.annotations(id, path))
        });
        Some(self.ask_provider(provider, ANNOTATIONS_LIMIT, "annotations", handle))
    }

    fn vcs_provider(&self) -> Option<Found<VcsProvider>> {
        self.registry
            .look_up_all::<VcsProvider>()
            .into_iter()
            .next()
    }

    fn ask_provider<T: Send + 'static>(
        &self,
        provider: Found<VcsProvider>,
        limit: Duration,
        what: &str,
        handle: Handle<T>,
    ) -> Request<T> {
        let Found { entry, record } = provider;
        let place = format!(
            "plugin {}, version control {}, {what}",
            entry.plugin, entry.value.id
        );
        self.started(record, place, Some(limit), handle).request()
    }
}

#[cfg(test)]
mod tests {
    use std::{future::pending, sync::Arc};

    use super::*;
    use crate::{
        api::{Plugin, errors::ApiError},
        point::TrustLevel,
        registry::Registry,
        testing::{ManualRuntime, handlers, plugin, vcs_provider},
    };

    fn calls(answers: bool) -> (Calls, Arc<ManualRuntime>) {
        let runtime = ManualRuntime::new();
        let registry = Registry::new();
        let plugin = Plugin {
            handlers: handlers(move |_| async move {
                if !answers {
                    pending::<()>().await;
                }
                Ok::<(), ApiError>(())
            }),
            ..plugin("a", vec![vcs_provider("a.git").into()])
        };
        registry.register(plugin, TrustLevel::BuiltIn).unwrap();
        (Calls::new(registry, runtime.clone()), runtime)
    }

    /// GIT-1, GIT-6: the provider is asked for the base and the annotations of a file.
    #[test]
    fn git1_git6_the_provider_is_asked_for_the_base_and_the_annotations() {
        let (calls, runtime) = calls(true);
        let mut base = calls.vcs_base("src/a.ts").unwrap();
        runtime.run();
        let base = runtime.result(&mut base).unwrap().unwrap().unwrap();
        assert_eq!(base.content, b"base of src/a.ts");
        assert_eq!(base.revision, "a.git");
        let mut annotations = calls.vcs_annotations("src/a.ts").unwrap();
        runtime.run();
        assert_eq!(runtime.result(&mut annotations), Some(Ok(Vec::new())));
        let stats = calls.registry().stats("a").unwrap();
        assert_eq!(stats.calls, 2);
    }

    /// AR-4: a provider that does not answer is left at the limit of the contract: 5 s for a base, 30 s for
    /// the annotations.
    #[test]
    fn ar4_git1_the_questions_end_at_their_limits() {
        let (calls, runtime) = calls(false);
        let mut base = calls.vcs_base("a.ts").unwrap();
        let mut annotations = calls.vcs_annotations("a.ts").unwrap();
        runtime.advance(BASE_LIMIT - Duration::from_millis(1));
        assert_eq!(runtime.result(&mut base), None);
        runtime.advance(Duration::from_millis(1));
        let ended = runtime.result(&mut base);
        let error = ended
            .expect("the question of the base ends at 5 s")
            .unwrap_err();
        assert_eq!(error.code, "call.timeout");
        assert_eq!(error.place, "plugin a, version control a.git, base");
        runtime.advance(ANNOTATIONS_LIMIT - BASE_LIMIT - Duration::from_millis(1));
        assert_eq!(runtime.result(&mut annotations), None);
        runtime.advance(Duration::from_millis(1));
        let ended = runtime.result(&mut annotations);
        let error = ended
            .expect("the question of the annotations ends at 30 s")
            .unwrap_err();
        assert_eq!(error.code, "call.timeout");
    }

    /// AR-1: without a provider nothing is asked.
    #[test]
    fn ar1_without_a_provider_there_is_no_question() {
        let calls = Calls::new(Registry::new(), ManualRuntime::new());
        assert!(calls.vcs_base("a.ts").is_none());
        assert!(calls.vcs_annotations("a.ts").is_none());
    }
}

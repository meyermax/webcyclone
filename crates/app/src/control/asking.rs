//! The question to the person before an agent changes the code or runs a program (L13, docs/decisions/0212, section 10).
//! Every such method goes through [`Asking::allowed`], and only its `Ok` is a consent: for this call and for nothing else.
//! The card is `webcyclone_ui::agent_questions`; the words of the refusals are `webcyclone_control_api::question`.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use webcyclone_control_api::{Call, project, question};
use webcyclone_core::{Runtime, api::errors::ApiError};
use webcyclone_ui::{
    State,
    agent_questions::{Difference, Question},
    jobs::MainThread,
};

use super::project::with_documents;
use crate::projects::Application;

/// Who asks, and in which window.
#[derive(Clone)]
pub(super) struct Asking {
    method: &'static str,
    who: String,
    root: PathBuf,
    pub(super) main: MainThread,
    runtime: Arc<dyn Runtime>,
}

/// The project of a call that wants to change or to run something of it: one that the person trusts.
pub(super) fn trusted(
    cx: &mut State,
    call: &Call,
    method: &'static str,
) -> Result<(Application, Asking), ApiError> {
    let app = with_documents(cx, call)?;
    let root = call.project().unwrap_or(Path::new(""));
    if !app.trust.is_trusted() {
        return Err(question::untrusted(method, root));
    }
    let asking = Asking {
        method,
        who: call.agent().name().to_owned(),
        root: app.root.clone(),
        main: cx.main_thread(),
        runtime: app.runtime.clone(),
    };
    Ok((app, asking))
}

impl Asking {
    /// The root of the project, as it was opened.
    pub(super) fn root(&self) -> &Path {
        &self.root
    }

    /// Asks and waits: `what` is a sentence, `lines` are the files or the whole command. The question goes with this future,
    /// so an agent that gave up leaves none.
    pub(super) async fn allowed(
        &self,
        what: &str,
        lines: Vec<String>,
        difference: Option<Difference>,
    ) -> Result<(), ApiError> {
        let asked = Question::new(&self.who, what, lines);
        let asked = asked.map_err(|_| question::too_long(self.method))?;
        let asked = match difference {
            Some(difference) => asked.with(difference),
            None => asked,
        };
        let root = self.root.clone();
        let shown = self.main.update(move |s, _| {
            let project = s.project.as_ref();
            let project = project.filter(|project| project.root == root)?;
            project.signals.an_agent_asks(asked.who());
            Some(project.agent_questions.ask(asked, s.bell.clone()))
        });
        let closed = || project::closed(&self.root);
        let waiting = shown.await.ok().flatten().ok_or_else(closed)?;
        let answered = async { Some(waiting.answer().await) };
        let silent = async {
            self.runtime.timer(question::ANSWERED_WITHIN).await;
            None
        };
        match futures_lite::future::or(answered, silent).await {
            Some(Some(true)) => Ok(()),
            Some(Some(false)) => Err(question::refused(self.method)),
            Some(None) => Err(closed()),
            None => Err(question::silent(self.method)),
        }
    }
}

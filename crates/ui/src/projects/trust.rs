//! The question whether the person trusts the project (SEC-2, docs/decisions/0025). The mark is kept outside of the
//! project, by the real path of its root (`TrustedProjects`); until then nothing of the project runs: the service
//! `processes` refuses its programs.
//!
//! No key that the person types while the question appears trusts: Return and Escape close it, also when the button that
//! trusts has the focus, Space and typing do nothing. Only a click on that button, or Tab to it and Space, trusts. One
//! question at a time: a second command while it is open does nothing.

use rune::{El, Tx};
use rust_i18n::t;

use super::titles::name_of;
use crate::{
    dialog::{self, Words, button},
    project::Project,
    window::State,
};

/// The question, for the tests and the screen reader: its label is the question.
pub const TRUST_QUESTION_ID: &str = "trust-question";
/// The button that trusts the project.
pub const TRUST_ID: &str = "trust-question-trust";
/// The button that leaves the project as it is.
pub const KEEP_UNTRUSTED_ID: &str = "trust-question-cancel";

/// The question while it is asked.
#[derive(Debug, PartialEq)]
pub(crate) struct Question {
    question: String,
    detail: String,
}

/// The command `app.trust-project`: it only shows the question.
pub(super) fn ask(s: &mut State, tx: &mut Tx) {
    let Some(project) = &s.project else {
        return;
    };
    if project.trust.is_trusted() || s.projects.trust.is_some() {
        return;
    }
    let root = project.paths.real_root().unwrap_or(project.paths.root());
    s.projects.trust = Some(Question {
        question: t!("trust.question", project = name_of(root)).into_owned(),
        detail: t!("trust.detail", path = root.display()).into_owned(),
    });
    crate::palettes::close(s, tx);
}

fn close(s: &mut State) {
    s.projects.trust = None;
}

/// The person answered "Trust Project": trusted at once, whatever the disk says, and written in the background. A write
/// the system refused is done again (docs/decisions/0114); the person hears of it only when its tries end.
fn trust_now(project: &Project) {
    let project = project.clone();
    project.runtime.clone().spawn(Box::pin(async move {
        project.paths.find_real_root();
        project.trust.set(true);
        let root = project.paths.real_root().unwrap_or(project.paths.root());
        if let Err(error) = project.trusting.add(root).await {
            project.messages.command_failed(error);
        }
    }));
}

pub(super) fn overlay(s: &State) -> Option<El> {
    let Question { question, detail } = s.projects.trust.as_ref()?;
    let look = &s.look;
    let words = Words {
        key: "trust-dialog",
        title_key: TRUST_QUESTION_ID,
        title: question,
        detail_key: "trust-question-detail",
        detail,
        is_private: false,
    };
    let (cancel, trust) = (t!("trust.cancel"), t!("trust.trust"));
    let buttons = [
        // Cancel first: Tab reaches it before the other one.
        button(
            look,
            KEEP_UNTRUSTED_ID,
            cancel.into_owned(),
            true,
            |s, _| close(s),
        ),
        button(look, TRUST_ID, trust.into_owned(), false, |s, _| {
            close(s);
            if let Some(project) = &s.project {
                trust_now(project);
            }
        })
        .no_press_on_return(),
    ];
    let card = dialog::card(look, words, close, buttons);
    let card = dialog::return_closes(card, close);
    Some(dialog::layer("trust-layer", look, card))
}

/// The scene of the question.
pub(super) fn scene(s: &mut State) {
    s.projects.trust = Some(Question {
        question: t!("trust.question", project = "sample").into_owned(),
        detail: t!("trust.detail", path = "/work/sample").into_owned(),
    });
}

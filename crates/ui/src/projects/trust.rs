//! The question whether the person trusts the project (SEC-2, docs/decisions/0025). The mark is kept outside of the
//! project, by the real path of its root (`TrustedProjects`); until then nothing of the project runs: the service
//! `processes` refuses its programs.
//!
//! No key that the person types while the question appears trusts: Return and Escape close it, also when the button that
//! trusts has the focus, Space and typing do nothing. Only a click on that button, or Tab to it and Space, trusts. One
//! question at a time: a second command while it is open does nothing.

use rune::{Color, El, Key, KeyEvent, TextStyle, Transition, Tx, col, el, row, text};
use rust_i18n::t;

use super::{titles::name_of, welcome::button};
use crate::{project::Project, window::State};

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
    let buttons = row()
        .justify_end()
        .gap(8.)
        // Cancel first: Tab reaches it before the other one.
        .child(button(
            s,
            KEEP_UNTRUSTED_ID,
            t!("trust.cancel").into_owned(),
            true,
            |s: &mut State, _tx: &mut Tx| close(s),
        ))
        .child(
            button(
                s,
                TRUST_ID,
                t!("trust.trust").into_owned(),
                false,
                |s: &mut State, _tx: &mut Tx| {
                    close(s);
                    if let Some(project) = &s.project {
                        trust_now(project);
                    }
                },
            )
            .no_press_on_return(),
        );
    let card = col()
        .key("trust-dialog")
        .role("alertdialog")
        .label(question.clone())
        .w(460.)
        .padding(20.)
        .gap(12.)
        .radius(12.)
        .continuous_corners()
        .backdrop_blur(30.)
        .fill(look.popup().alpha(if look.dark { 0.86 } else { 0.92 }))
        .border(1., look.border())
        .shadow(22., 60., Color::BLACK.alpha(0.35))
        .transition(Transition::scale(0.94).combined(Transition::opacity()))
        .modal(true, close)
        // Return closes the question, whatever has the focus.
        .key_layer(|s: &mut State, event: &KeyEvent, _tx: &mut Tx| {
            let is_return = matches!(event.key, Key::Enter);
            if is_return {
                close(s);
            }
            is_return
        })
        .child(
            text(question.as_str())
                .key(TRUST_QUESTION_ID)
                .role("heading")
                // The focus comes here first: Space and Return of somebody who typed on press no button.
                .focusable(true)
                .autofocus()
                .wrap()
                .font(TextStyle::new(15., 600.))
                .color(look.text()),
        )
        .child(
            text(detail.as_str())
                .wrap()
                .font(TextStyle::new(13., 420.))
                .color(look.muted()),
        )
        .child(buttons);
    Some(
        el().key("trust-layer")
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .center()
            .fill(Color::BLACK.alpha(0.2))
            .child(card),
    )
}

/// The scene of the question.
pub(super) fn scene(s: &mut State) {
    s.projects.trust = Some(Question {
        question: t!("trust.question", project = "sample").into_owned(),
        detail: t!("trust.detail", path = "/work/sample").into_owned(),
    });
}

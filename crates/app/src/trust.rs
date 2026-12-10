//! Whether the user trusts the project (SEC-2). The mark is kept outside of the project, by the real path
//! of its root (`TrustedProjects`); the command `app.trust-project` asks the user first. Until then nothing
//! of the project runs: the service `processes` refuses its programs. Why this way: `docs/decisions/0025`.
//!
//! The question is a dialog of the window, not the dialog of the system: the system makes its first
//! button the one Return presses, and GPUI puts the keyboard focus on the other one, so either Return or
//! Space would trust. Here neither does: Return and Escape close the question, also when "Trust Project"
//! has the focus, Space and typing do nothing; only a click on "Trust Project", or Tab to it and Space,
//! trusts. One question at a time: a second command while it is open does nothing (step 13 of stage 2).

use std::{
    cell::Cell,
    rc::Rc,
    sync::{Arc, Mutex, PoisonError},
};

use gpui_kit::{
    App, InteractiveElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, WindowId,
    component::{
        WindowExt as _,
        button::{Button, ButtonVariants as _},
        dialog::DialogFooter,
    },
    div,
};
use rust_i18n::t;
use webcyclone_core::{ProjectPaths, ProjectTrust, Runtime, TrustedProjects};
use webcyclone_ui::{Messages, commands};

/// The command that asks the user whether the project is trusted.
pub const TRUST_PROJECT: &str = "app.trust-project";

/// The question, for the tests and the screen reader: its label is the question.
pub const TRUST_QUESTION_ID: &str = "trust-question";

/// The button that trusts the project.
pub const TRUST_ID: &str = "trust-question-trust";

/// The button that leaves the project as it is.
pub const KEEP_UNTRUSTED_ID: &str = "trust-question-cancel";

/// What the mark needs. The mark and the question are the project's own; the list of trusted projects is
/// one file for the process (UI-8).
#[derive(Clone)]
pub(crate) struct Trust {
    pub trust: ProjectTrust,
    pub paths: Arc<ProjectPaths>,
    pub trusted: TrustedProjects,
    /// Held while the list is written: the file is read, a root is added and it is written whole, so two
    /// projects trusted at the same time would lose one of them.
    pub writing: Arc<Mutex<()>>,
    pub messages: Messages,
    pub runtime: Arc<dyn Runtime>,
}

impl Trust {
    /// Trusts the project in the background if the user trusted it before: the disk is not read in the
    /// thread that draws (AR-4).
    pub(crate) fn remember(&self) {
        let this = self.clone();
        self.runtime.spawn(Box::pin(async move {
            this.paths.find_real_root();
            let root = this.paths.real_root().unwrap_or(this.paths.root());
            match this.trusted.contains(root) {
                Ok(true) => this.trust.set(true),
                Ok(false) => {}
                Err(error) => this.messages.not_used(vec![error]),
            }
        }));
    }

    /// The user answered "Trust Project": trusted at once, written in the background. A write the system refused is
    /// done again (docs/decisions/0114); the user hears of it only when its tries end.
    fn trust_now(&self) {
        let this = self.clone();
        self.runtime.spawn(Box::pin(async move {
            this.paths.find_real_root();
            // Trusted in this run whatever the disk says.
            this.trust.set(true);
            let root = this.paths.real_root().unwrap_or(this.paths.root());
            let writing = this.writing.lock().unwrap_or_else(PoisonError::into_inner);
            // The writes of the file come in this order; the end may come later.
            let added = this.trusted.add(root);
            drop(writing);
            if let Err(error) = added.await {
                this.messages.command_failed(error);
            }
        }));
    }

    /// The command `app.trust-project` in the window of the project. It only shows the question; the answer
    /// comes later and is written in the background.
    pub(crate) fn add_command(self, here: WindowId, cx: &mut App) {
        let asking = Rc::new(Cell::new(false));
        let command = move |_, window: &mut Window, cx: &mut App| {
            if self.trust.is_trusted() || asking.get() {
                return Ok(());
            }
            asking.set(true);
            let root = self.paths.real_root().unwrap_or(self.paths.root());
            let name = root.file_name().unwrap_or(root.as_os_str());
            let question = SharedString::from(
                t!("trust.question", project = name.to_string_lossy()).into_owned(),
            );
            let detail = SharedString::from(t!("trust.detail", path = root.display()).into_owned());
            let (this, asking) = (self.clone(), asking.clone());
            window.open_dialog(cx, move |dialog, _, _| {
                let (trusting, kept, closed) = (asking.clone(), asking.clone(), asking.clone());
                let this = this.clone();
                // Cancel first: the first Tab reaches it, not "Trust Project".
                let keep = Button::new(KEEP_UNTRUSTED_ID)
                    .label(t!("trust.cancel").into_owned())
                    .primary()
                    .on_click(move |_, window, cx| {
                        kept.set(false);
                        window.close_dialog(cx);
                    });
                let trust = Button::new(TRUST_ID)
                    .label(t!("trust.trust").into_owned())
                    .outline()
                    .on_click(move |_, window, cx| {
                        trusting.set(false);
                        window.close_dialog(cx);
                        this.trust_now();
                    });
                dialog
                    .title(
                        div()
                            .id(TRUST_QUESTION_ID)
                            .aria_label(question.clone())
                            .test_support()
                            .child(question.clone()),
                    )
                    .child(div().text_sm().whitespace_normal().child(detail.clone()))
                    .footer(DialogFooter::new().child(keep).child(trust))
                    // Return, Escape or a click outside: the project stays as it is.
                    .on_close(move |_, _, _| closed.set(false))
            });
            Ok(())
        };
        commands::add_window_command(here, TRUST_PROJECT, command, cx);
    }
}

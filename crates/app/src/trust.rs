//! Whether the user trusts the project (SEC-2). The mark is kept outside of the project, by the real path
//! of its root (`TrustedProjects`); the command `app.trust-project` asks the user first. Until then nothing
//! of the project runs: the service `processes` refuses its programs. Why this way: `docs/decisions/0025`.

use std::sync::Arc;

use gpui_kit::{App, PromptButton, PromptLevel, Window};
use rust_i18n::t;
use webcyclone_core::{ProjectPaths, ProjectTrust, Runtime, TrustedProjects};
use webcyclone_ui::{Messages, commands};

/// The command that asks the user whether the project is trusted.
pub const TRUST_PROJECT: &str = "app.trust-project";

/// What the mark needs.
#[derive(Clone)]
pub(crate) struct Trust {
    pub trust: ProjectTrust,
    pub paths: Arc<ProjectPaths>,
    pub trusted: TrustedProjects,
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

    /// The command `app.trust-project`. It only shows the question; the answer comes later and is
    /// written in the background.
    pub(crate) fn add_command(self, cx: &mut App) {
        let command = move |_, window: &mut Window, cx: &mut App| {
            if self.trust.is_trusted() {
                return Ok(());
            }
            let root = self.paths.real_root().unwrap_or(self.paths.root());
            let name = root.file_name().unwrap_or(root.as_os_str());
            let question = t!("trust.question", project = name.to_string_lossy());
            let detail = t!("trust.detail", path = root.display());
            let answers = [
                PromptButton::Ok(t!("trust.trust").into_owned().into()),
                PromptButton::Cancel(t!("trust.cancel").into_owned().into()),
            ];
            let answer =
                window.prompt(PromptLevel::Warning, &question, Some(&detail), &answers, cx);
            let this = self.clone();
            self.runtime.spawn(Box::pin(async move {
                if answer.await != Ok(0) {
                    return;
                }
                this.paths.find_real_root();
                // Trusted in this run whatever the disk says.
                this.trust.set(true);
                let root = this.paths.real_root().unwrap_or(this.paths.root());
                if let Err(error) = this.trusted.add(root) {
                    this.messages.command_failed(error);
                }
            }));
            Ok(())
        };
        commands::add_main_thread_command(TRUST_PROJECT, command, cx);
    }
}

//! The commands of Jira (G55, docs/decisions/0200): the tab where the person logs in, and the way out. An agent runs neither.

use webcyclone_plugin_api::{
    commands::Command, errors::ApiError, manifest::Contribution, native_views::EditorView,
};

use crate::Git;

/// The tab of the login: the `editor-view` and its factory; its only tab has an empty key.
pub const LOGIN: &str = "git.jira-login";
pub const LOG_IN: &str = "git.jira-log-in";
pub const LOG_OUT: &str = "git.jira-log-out";

pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into()
    };
    vec![
        EditorView { id: LOGIN.into() }.into(),
        command(LOG_IN, "commands.jira-log-in"),
        command(LOG_OUT, "commands.jira-log-out"),
    ]
}

impl Git {
    /// Runs a command of Jira; `None` when it is not one.
    pub(crate) async fn jira_command(&self, command: &str) -> Option<Result<(), ApiError>> {
        Some(match command {
            LOG_IN => self
                .host
                .native_views
                .open(LOGIN.into(), String::new(), true),
            LOG_OUT => self.jira().log_out().await,
            _ => return None,
        })
    }

    pub(super) fn leave_the_login_of_jira(&self) {
        let views = &self.host.native_views;
        // A tab that is not there is closed already.
        let _ = views.close(LOGIN.into(), String::new());
    }
}

//! What the user is told: the item of the status bar and the notifications (UI-7, PL-9). The core draws
//! them (step 10), the plugin says what they show.

use webcyclone_plugin_api::{
    errors::ApiError,
    status_bar::{Status, StatusLevel},
    texts::{Message, MessageArgument},
};

use crate::{
    CRASHED, DOWNLOAD, DOWNLOAD_FAILED, Lsp, MESSAGE_ERROR, MESSAGE_INFO, MESSAGE_WARNING, MISSING,
    PINNED, RESTART, STATUS, UNTRUSTED,
};

/// What the item shows now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Shown {
    #[default]
    Nothing,
    Starting,
    Ready,
    /// The server says it is working on something.
    Busy(String),
    NotResponding,
    Restarting,
    Stopped,
    Missing,
    Downloading,
}

/// The longest reason of a failure the user reads.
const LONGEST_REASON: usize = 300;

impl Lsp {
    /// Changes the item unless it shows that already.
    pub(crate) fn show(&self, shown: Shown) -> Result<(), ApiError> {
        let (version, path) = {
            let mut state = self.state();
            if state.shown == shown && shown != Shown::Ready {
                return Ok(());
            }
            state.shown = shown.clone();
            let ready = state.ready.as_ref();
            let version = ready.map(|ready| ready.version.clone()).unwrap_or_default();
            let origin = ready.map(|ready| ready.origin.clone());
            (version, origin)
        };
        let message = |key: &str| Message::new(key);
        let (text, tooltip, level, command) = match shown {
            Shown::Nothing => return self.host.status_bar.update(STATUS.into(), None),
            Shown::Starting => (message("status.starting"), None, StatusLevel::Busy, None),
            Shown::Ready => {
                let tooltip = path.map(|origin| match origin {
                    crate::locate::Origin::Project(path) => {
                        message("status.from-project").with("path", path)
                    }
                    crate::locate::Origin::Downloaded(path) => {
                        message("status.downloaded").with("path", path)
                    }
                });
                let text = message("status.ready").with("version", version);
                (text, tooltip, StatusLevel::Normal, Some(RESTART))
            }
            Shown::Busy(title) => {
                let text = message("status.busy").with("title", title);
                (text, None, StatusLevel::Busy, None)
            }
            Shown::NotResponding => {
                let tooltip = Some(message("status.not-responding-tooltip"));
                (
                    message("status.not-responding"),
                    tooltip,
                    StatusLevel::Warning,
                    Some(RESTART),
                )
            }
            Shown::Restarting => {
                let tooltip =
                    Some(message("status.restarting-tooltip").with("reason", self.reason()));
                (
                    message("status.restarting"),
                    tooltip,
                    StatusLevel::Warning,
                    None,
                )
            }
            Shown::Stopped => {
                let tooltip = Some(message("status.stopped-tooltip").with("reason", self.reason()));
                (
                    message("status.stopped"),
                    tooltip,
                    StatusLevel::Error,
                    Some(RESTART),
                )
            }
            Shown::Missing => (
                message("status.missing"),
                None,
                StatusLevel::Warning,
                Some(DOWNLOAD),
            ),
            Shown::Downloading => {
                let text = message("status.downloading").with("version", PINNED);
                (text, None, StatusLevel::Busy, None)
            }
        };
        let status = Status {
            text,
            tooltip,
            level,
            command: command.map(str::to_owned),
            icon: None,
        };
        self.host.status_bar.update(STATUS.into(), Some(status))
    }

    /// The project has no server it may run, and none is downloaded.
    pub(crate) fn tell_missing(&self, of_project: Option<&str>) -> Result<(), ApiError> {
        self.show(Shown::Missing)?;
        let pinned = argument("pinned", PINNED);
        match of_project {
            Some(version) => {
                self.host.notifications.hide(MISSING.into())?;
                let version = argument("version", version);
                self.host
                    .notifications
                    .show(UNTRUSTED.into(), vec![version, pinned])
            }
            None => {
                self.host.notifications.hide(UNTRUSTED.into())?;
                let version = argument("version", PINNED);
                self.host.notifications.show(MISSING.into(), vec![version])
            }
        }
    }

    /// A server runs: what asked for one is not needed any more.
    pub(crate) fn hide_missing(&self) -> Result<(), ApiError> {
        for notification in [MISSING, UNTRUSTED, CRASHED, DOWNLOAD_FAILED] {
            self.host.notifications.hide(notification.into())?;
        }
        Ok(())
    }

    pub(crate) fn tell_stopped(&self, failures: u32) -> Result<(), ApiError> {
        self.show(Shown::Stopped)?;
        let arguments = vec![
            argument("count", &failures.to_string()),
            argument("reason", &self.reason()),
        ];
        self.host.notifications.show(CRASHED.into(), arguments)
    }

    pub(crate) fn tell_download_failed(&self, error: &ApiError) -> Result<(), ApiError> {
        let arguments = vec![
            argument("version", PINNED),
            argument("reason", &shorten(&error.message)),
        ];
        self.host
            .notifications
            .show(DOWNLOAD_FAILED.into(), arguments)
    }

    /// `window/showMessage`: the text of the server, in its language, goes in as it is.
    pub(crate) fn tell_message(&self, kind: u64, message: &str) -> Result<(), ApiError> {
        let notification = match kind {
            1 => MESSAGE_ERROR,
            2 => MESSAGE_WARNING,
            3 => MESSAGE_INFO,
            // A log line.
            _ => return Ok(()),
        };
        let arguments = vec![argument("message", &shorten(message))];
        self.host.notifications.show(notification.into(), arguments)
    }

    /// Why the server stopped, as far as it is known: the last lines it wrote.
    pub(crate) fn reason(&self) -> String {
        let state = self.state();
        let lines: Vec<&str> = state.log.iter().rev().take(3).map(String::as_str).collect();
        let lines: Vec<&str> = lines.into_iter().rev().collect();
        shorten(&lines.join(" / "))
    }
}

fn argument(name: &str, value: &str) -> MessageArgument {
    MessageArgument {
        name: name.into(),
        value: value.into(),
    }
}

fn shorten(text: &str) -> String {
    let text = text.trim();
    match text.char_indices().nth(LONGEST_REASON) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

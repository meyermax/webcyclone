//! What the user is told: the item of the status bar and the notifications (UI-7, PL-9). The core draws
//! them (step 10), the plugin says what they show.

use webcyclone_plugin_api::{
    errors::ApiError,
    status_bar::{Status, StatusLevel},
    texts::{Message, MessageArgument},
};

use crate::{Lsp, NO_NODE, NO_PACKAGE, PINNED, services};

/// What the item shows now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Shown {
    #[default]
    Nothing,
    /// It waits for its turn: the project is not on the screen, or another server starts (docs/decisions/0119).
    Waiting,
    Starting,
    Ready,
    /// The server says it is working on something.
    Busy(String),
    NotResponding,
    Restarting,
    Stopped,
    Missing,
    /// Of a server of a plugin: the person has not allowed its program, or does not trust the project (docs/decisions/0215).
    Refused {
        reason: String,
        is_untrusted: bool,
    },
    Downloading,
    /// The person turned the server off in the settings (docs/decisions/0120).
    Off,
    /// Nobody asked it anything for a while, and it gave its memory back (docs/decisions/0217).
    Asleep,
    /// Of a server of a plugin: the person chose another one for the files that are open (docs/decisions/0215).
    LeftOut,
}

/// The list of who answers for TypeScript, a command of the window.
pub(crate) const CHOOSE_A_SERVER: &str = "editor.choose-typescript-server";

/// The longest reason of a failure the user reads.
const LONGEST_REASON: usize = 300;

impl Lsp {
    /// Changes the item unless it shows that already.
    pub(crate) fn show(&self, shown: Shown) -> Result<(), ApiError> {
        {
            let mut state = self.state();
            if state.shown == shown && shown != Shown::Ready {
                return Ok(());
            }
            state.shown = shown;
        }
        self.draw_the_status()
    }

    /// The item as it is now, also when only ESLint or Prettier is another one (L17).
    pub(crate) fn draw_the_status(&self) -> Result<(), ApiError> {
        let (shown, version, path, instead_of, timing, trouble, has_tools) = {
            let state = self.state();
            let ready = state.ready.as_ref();
            let version = ready.map(|ready| ready.version.clone()).unwrap_or_default();
            let origin = ready.map(|ready| ready.origin.clone());
            let instead_of = ready.and_then(|ready| ready.instead_of.clone());
            let trouble = state.tools.trouble();
            let trouble = trouble.map(|(name, why)| (name.title(), shorten(why)));
            let shown = state.shown.clone();
            (
                shown,
                version,
                origin,
                instead_of,
                state.timing,
                trouble,
                state.tools.is_any(),
            )
        };
        let message = |key: &str| Message::new(key);
        let ids = &self.ids;
        let (restart, download) = (ids.restart.as_str(), ids.download.as_str());
        let (text, tooltip, level, command) = match shown {
            Shown::Nothing if !has_tools => {
                return self.host.status_bar.update(ids.status.clone(), None);
            }
            // There is no TypeScript here, only the tools.
            Shown::Nothing => (message("services.title"), None, StatusLevel::Normal, None),
            // Nothing goes on: the item says why nothing does, the indicator of operations shows nothing (UI-10).
            Shown::Waiting => {
                let tooltip = Some(message("status.waiting-tooltip"));
                (
                    message("status.waiting"),
                    tooltip,
                    StatusLevel::Normal,
                    None,
                )
            }
            Shown::Starting => (message("status.starting"), None, StatusLevel::Busy, None),
            // Nothing runs and nothing will: the item says which setting says so.
            Shown::Off => {
                let tooltip = Some(message("status.off-tooltip"));
                (message("status.off"), tooltip, StatusLevel::Normal, None)
            }
            Shown::Asleep => {
                let tooltip = Some(message("status.asleep-tooltip"));
                (message("status.asleep"), tooltip, StatusLevel::Normal, None)
            }
            Shown::LeftOut => {
                let tooltip = Some(message("status.left-out-tooltip"));
                (
                    message("status.left-out"),
                    tooltip,
                    StatusLevel::Normal,
                    None,
                )
            }
            Shown::Ready => {
                // Where the server is from and how long the steps of its start took (NAV-1).
                let seconds = |time: std::time::Duration| format!("{:.1}", time.as_secs_f64());
                let steps = match (timing.process, timing.answer, timing.diagnostics) {
                    (Some(process), Some(answer), diagnostics) => {
                        Some((process, answer, diagnostics))
                    }
                    _ => None,
                };
                let tooltip = path.map(|origin| {
                    use crate::locate::Origin;
                    let (key, path) = match (origin, steps) {
                        (Origin::Project(path), None) => ("status.from-project", path),
                        (Origin::Project(path), Some((_, _, None))) => {
                            ("status.from-project-answered", path)
                        }
                        (Origin::Project(path), Some(_)) => ("status.from-project-loaded", path),
                        (Origin::Downloaded(path), None) => ("status.downloaded", path),
                        (Origin::Downloaded(path), Some((_, _, None))) => {
                            ("status.downloaded-answered", path)
                        }
                        (Origin::Downloaded(path), Some(_)) => ("status.downloaded-loaded", path),
                        (Origin::System(path), None) => ("status.system", path),
                        (Origin::System(path), Some((_, _, None))) => {
                            ("status.system-answered", path)
                        }
                        (Origin::System(path), Some(_)) => ("status.system-loaded", path),
                    };
                    let mut tooltip = message(key).with("path", path);
                    if let Some((process, answer, diagnostics)) = steps {
                        tooltip = tooltip
                            .with("process", seconds(process))
                            .with("answer", seconds(answer));
                        if let Some(diagnostics) = diagnostics {
                            tooltip = tooltip.with("diagnostics", seconds(diagnostics));
                        }
                    }
                    tooltip
                });
                // A described server may not say its version.
                let (text, tooltip) = match (version.is_empty(), instead_of) {
                    (true, _) => (message("status.running"), tooltip),
                    (false, None) => (message("status.ready").with("version", version), tooltip),
                    // The version of the project is another one: its compiler may say something else.
                    (false, Some(wanted)) => {
                        let words = |key| {
                            let words = message(key).with("version", version.clone());
                            words.with("wanted", wanted.clone())
                        };
                        let tooltip = words("status.instead-tooltip");
                        (words("status.ready-instead"), Some(tooltip))
                    }
                };
                (text, tooltip, StatusLevel::Normal, Some(restart))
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
                    Some(restart),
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
                    Some(restart),
                )
            }
            // A described server without a download has nothing to download: the user starts it again.
            Shown::Missing => (
                message("status.missing"),
                None,
                StatusLevel::Warning,
                Some(match self.has_download() {
                    true => download,
                    false => restart,
                }),
            ),
            Shown::Refused { reason, .. } => {
                let tooltip = message("status.refused-tooltip").with("reason", reason);
                (
                    message("status.refused"),
                    Some(tooltip),
                    StatusLevel::Warning,
                    Some(restart),
                )
            }
            Shown::Downloading => {
                let text = message("status.downloading").with("version", PINNED);
                (text, None, StatusLevel::Busy, None)
            }
        };
        // The list has the restart too; what is missing is downloaded at once.
        let command = match self.described() {
            _ if command == Some(download) => command,
            // Who answers is chosen at the item; one that stopped is started there, as every other one.
            Some(server) if server.is_a_choice() && level == StatusLevel::Normal => {
                Some(CHOOSE_A_SERVER)
            }
            Some(_) => command,
            None => Some(services::SERVICES),
        };
        let (tooltip, level) = match (trouble, level) {
            (Some((tool, why)), StatusLevel::Normal) => {
                let words = message("services.trouble").with("tool", tool);
                (Some(words.with("reason", why)), StatusLevel::Warning)
            }
            _ => (tooltip, level),
        };
        let status = Status {
            text,
            tooltip,
            level,
            command: command.map(str::to_owned),
            icon: None,
        };
        self.host
            .status_bar
            .update(ids.status.clone(), Some(status))
    }

    /// Whether the server comes from a download: TypeScript, or a described one with `download`.
    pub(crate) fn has_download(&self) -> bool {
        self.described()
            .is_none_or(crate::described::Server::is_downloaded)
    }

    /// The project has no server it may run, and none is downloaded.
    pub(crate) fn tell_missing(&self, of_project: Option<&str>) -> Result<(), ApiError> {
        self.show(Shown::Missing)?;
        let pinned = argument("pinned", PINNED);
        let ids = &self.ids;
        match of_project {
            Some(version) => {
                self.host.notifications.hide(ids.missing.clone())?;
                let version = argument("version", version);
                self.host
                    .notifications
                    .show(ids.untrusted.clone(), vec![version, pinned])
            }
            None => {
                self.host.notifications.hide(ids.untrusted.clone())?;
                let version = argument("version", PINNED);
                self.host
                    .notifications
                    .show(ids.missing.clone(), vec![version])
            }
        }
    }

    /// The folder that the person named has no TypeScript that can answer.
    pub(crate) fn tell_no_package(&self, folder: &str) -> Result<(), ApiError> {
        let arguments = vec![argument("folder", folder), argument("version", PINNED)];
        self.host.notifications.show(NO_PACKAGE.into(), arguments)
    }

    /// TypeScript of the project needs Node.js, and the one that the settings name is not there.
    pub(crate) fn tell_no_node(&self, version: &str) -> Result<(), ApiError> {
        let node = self.node_of_the_project();
        let arguments = vec![
            argument("version", version),
            argument("node", &node),
            argument("pinned", PINNED),
        ];
        self.host.notifications.show(NO_NODE.into(), arguments)
    }

    /// A server runs: what asked for one is not needed any more.
    pub(crate) fn hide_missing(&self) -> Result<(), ApiError> {
        for notification in self.notifications_of_missing() {
            self.host.notifications.hide(notification)?;
        }
        Ok(())
    }

    pub(crate) fn tell_stopped(&self, failures: u32) -> Result<(), ApiError> {
        self.show(Shown::Stopped)?;
        let arguments = vec![
            argument("count", &failures.to_string()),
            argument("reason", &self.reason()),
        ];
        self.host
            .notifications
            .show(self.ids.crashed.clone(), arguments)
    }

    pub(crate) fn tell_download_failed(&self, error: &ApiError) -> Result<(), ApiError> {
        let arguments = vec![
            argument("version", PINNED),
            argument("reason", &shorten(&error.message)),
        ];
        self.host
            .notifications
            .show(self.ids.download_failed.clone(), arguments)
    }

    /// `window/showMessage`: the text of the server, in its language, goes in as it is.
    pub(crate) fn tell_message(&self, kind: u64, message: &str) -> Result<(), ApiError> {
        let ids = &self.ids;
        let notification = match kind {
            1 => &ids.message_error,
            2 => &ids.message_warning,
            3 => &ids.message_info,
            // A log line.
            _ => return Ok(()),
        };
        let arguments = vec![argument("message", &shorten(message))];
        self.host
            .notifications
            .show(notification.clone(), arguments)
    }

    /// Why the server stopped, as far as it is known: the last lines it wrote.
    pub(crate) fn reason(&self) -> String {
        let state = self.state();
        let lines: Vec<&str> = state.log.iter().rev().take(3).map(String::as_str).collect();
        let lines: Vec<&str> = lines.into_iter().rev().collect();
        shorten(&lines.join(" / "))
    }
}

pub(crate) fn argument(name: &str, value: &str) -> MessageArgument {
    MessageArgument {
        name: name.into(),
        value: value.into(),
    }
}

pub(crate) fn shorten(text: &str) -> String {
    let text = text.trim();
    match text.char_indices().nth(LONGEST_REASON) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

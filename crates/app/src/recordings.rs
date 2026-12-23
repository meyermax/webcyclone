//! The person sees that a plugin of the project is recorded (AG-9, docs/decisions/0095): while a recording runs —
//! a person or an agent started it — a notification says so, with Stop; when one ends, on its own too, a
//! notification names its file. What a recording keeps is what the plugin read by its permissions, put where an
//! agent reads it: the notification says that too.

use std::{path::Path, sync::Arc};

use rust_i18n::t;
use webcyclone_core::{
    NotificationStore, Runtime,
    api::{notifications::Notifications as _, texts::MessageArgument},
};
use webcyclone_plugin_host::{
    lifecycle::ProjectPlugins,
    recording::{Ended, RecordingEnd},
};
use webcyclone_ui::messages::Messages;

/// The notification while plugins of the project are recorded: its button is Stop.
pub const RECORDING: &str = "app.recording";
/// A recording ended and is kept: its file.
pub const RECORDING_KEPT: &str = "app.recording-kept";
/// A recording ended and could not be written.
pub const RECORDING_LOST: &str = "app.recording-lost";
/// What the button Stop runs: the action of the window Plugins, which stops the one recording, or asks which.
pub const STOP_RECORDING: &str = "plugins.stop-recording";

pub(crate) struct PluginRecordings {
    pub plugins: ProjectPlugins,
    pub messages: Messages,
    pub runtime: Arc<dyn Runtime>,
    pub notifications: NotificationStore,
    /// The root of the project, whose name the notification says.
    pub root: std::path::PathBuf,
}

impl PluginRecordings {
    /// Shows the notification while a plugin of the project is recorded, hides it when none is, and tells the end
    /// of each recording.
    pub(crate) fn follow(self) {
        let this = Arc::new(self);
        let following = this.clone();
        let changes = this.plugins.subscribe();
        this.runtime.spawn(Box::pin(async move {
            loop {
                following.tell_who_is_recorded();
                if changes.recv().await.is_err() {
                    return;
                }
            }
        }));
        let ends = this.plugins.recording_ends();
        let telling = this.clone();
        this.runtime.spawn(Box::pin(async move {
            while let Ok(end) = ends.recv().await {
                telling.tell_end(&end);
            }
        }));
    }

    fn tell_who_is_recorded(&self) {
        let statuses = self.plugins.statuses();
        let recorded: Vec<String> = statuses
            .iter()
            .filter(|status| status.recording.is_some())
            .map(|status| status.name.clone().unwrap_or_else(|| status.id.clone()))
            .collect();
        let told = match recorded.is_empty() {
            true => self.notifications.hide(RECORDING.into()),
            false => {
                let arguments = vec![
                    argument("plugins", recorded.join(", ")),
                    argument("project", project_name(&self.root)),
                ];
                self.notifications.show(RECORDING.into(), arguments)
            }
        };
        if let Err(error) = told {
            self.messages.not_used(vec![error]);
        }
    }

    fn tell_end(&self, end: &RecordingEnd) {
        // The window of a project that closes is gone: the recording is kept, and nobody is told.
        if end.why == Ended::Closed {
            return;
        }
        let name = self
            .plugins
            .statuses()
            .into_iter()
            .find(|status| status.id == end.plugin)
            .and_then(|status| status.name)
            .unwrap_or_else(|| end.plugin.clone());
        let told = match &end.kept {
            Ok(kept) => {
                let arguments = vec![
                    argument("plugin", name),
                    argument("recording", kept.name.clone()),
                    argument("file", kept.file.display().to_string()),
                    argument("why", why(end.why)),
                ];
                self.notifications.show(RECORDING_KEPT.into(), arguments)
            }
            Err(error) => {
                let arguments = vec![
                    argument("plugin", name),
                    argument("message", error.message.clone()),
                ];
                self.notifications.show(RECORDING_LOST.into(), arguments)
            }
        };
        if let Err(error) = told {
            self.messages.not_used(vec![error]);
        }
    }
}

fn argument(name: &str, value: String) -> MessageArgument {
    MessageArgument {
        name: name.into(),
        value,
    }
}

fn project_name(root: &Path) -> String {
    root.file_name().map_or_else(
        || root.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Why a recording ended, as the notification says it after the file.
fn why(ended: Ended) -> String {
    match ended {
        Ended::Stopped | Ended::Closed => String::new(),
        Ended::CodeChanged => t!("recording.ended_code_changed").into_owned(),
        Ended::PermissionsChanged => t!("recording.ended_permissions_changed").into_owned(),
        Ended::Full => t!("recording.ended_full").into_owned(),
        Ended::Removed => t!("recording.ended_removed").into_owned(),
    }
}

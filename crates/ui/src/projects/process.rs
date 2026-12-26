//! What the windows that are not the window of a project put together work with (docs/decisions/0044): the window without
//! a project and the ones of the projects that wait. The registry has only what can be done there — the commands of the
//! plugin `app` —, the settings of `ui` for the theme and the themes of the build; the settings and the keys are the ones
//! of the person.

use std::sync::Arc;

use webcyclone_core::{
    Calls, KeymapStore, Paths, Registry, Runtime, SettingsFiles, SettingsStore, TrustLevel,
    api::{errors::ApiError, manifest::Contribution},
    current_platform,
};

use super::plugin::{Scope, plugin};
use crate::{
    commands::CommandRunner,
    messages::{MessageRequests, messages},
};

pub(crate) struct Process {
    pub registry: Registry,
    pub settings: SettingsStore,
    pub keymap: KeymapStore,
    pub runner: CommandRunner,
    pub runtime: Arc<dyn Runtime>,
    /// What the runner says about a command that cannot run: the window that ran it takes it at once.
    pub messages: MessageRequests,
}

impl Process {
    pub(crate) fn new(
        user: Option<&Paths>,
        runtime: Arc<dyn Runtime>,
        register_themes: fn(&Registry) -> Vec<ApiError>,
    ) -> Self {
        let registry = Registry::new();
        let calls = Calls::new(registry.clone(), runtime.clone());
        let files = SettingsFiles {
            user: user.map(Paths::settings),
            project: None,
        };
        let settings = SettingsStore::new(calls.clone(), runtime.clone(), files);
        let (said, messages) = messages();
        let runner = CommandRunner::new(calls, runtime.clone(), said.clone());
        // Only what can be done without a project: the settings of `ui` (the theme), not its commands.
        let (nobody, _) = webcyclone_view_api::main_thread_commands();
        let mut ui = crate::plugin::plugin(registry.clone(), settings.clone(), nobody);
        let is_setting =
            |contribution: &Contribution| matches!(contribution, Contribution::Setting(_));
        ui.manifest.contributions.retain(is_setting);
        let (app, _) = plugin(Scope::Process);
        let mut problems: Vec<ApiError> = Vec::new();
        for plugin in [ui, app] {
            problems.extend(registry.register(plugin, TrustLevel::BuiltIn).err());
        }
        problems.extend(register_themes(&registry));
        said.not_used(problems);
        let keymap = KeymapStore::new(
            registry.clone(),
            runtime.clone(),
            current_platform(),
            user.map(Paths::keymap),
        );
        crate::keymap::follow(&settings, &keymap, runtime.as_ref());
        Self {
            registry,
            settings,
            keymap,
            runner,
            runtime,
            messages,
        }
    }

    /// Reads the files of the person again, in the background (AR-4).
    pub(crate) fn reload(&self) {
        let (settings, keymap) = (self.settings.reload(), self.keymap.reload());
        self.runtime.spawn(Box::pin(async move {
            // What is wrong with them is said in the window of a project.
            let _ = settings.await;
            let _ = keymap.await;
        }));
    }
}

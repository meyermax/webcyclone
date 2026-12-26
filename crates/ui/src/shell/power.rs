//! Power Save Mode (U57, UI-85, docs/decisions/0192): what the editor does by itself while a person types waits until they ask
//! for it. The list of completion opens by its key, no hints and no usages are asked for, no words are spelled, and a
//! linter looks at a file when it is saved. What the language server finds comes as before: it reads every change
//! anyway. The status bar says that the mode is on.

use webcyclone_core::{
    SettingsStore,
    api::{
        commands::Command,
        manifest::Contribution,
        settings::Setting,
        values::{Value, ValueKind},
    },
};

use crate::{editor::code_view::settings, window::State};

/// Whether the mode is on; the plugin of the linters reads it too.
pub const SETTING: &str = "ui.power-save";
pub const TOGGLE: &str = "ui.toggle-power-save";

/// The setting and the command, for the plugin `ui`.
pub fn contributions() -> impl Iterator<Item = Contribution> {
    let setting = Setting {
        key: SETTING.into(),
        kind: ValueKind::Boolean,
        default: Value::Boolean(false),
        description_key: "settings.power_save".into(),
        choices: Vec::new(),
        program: false,
    };
    let toggle = Command {
        id: TOGGLE.into(),
        title_key: "commands.toggle_power_save".into(),
        condition: None,
        parameters: Vec::new(),
    };
    [setting.into(), toggle.into()].into_iter()
}

pub(crate) fn is_saved(settings: &SettingsStore) -> bool {
    settings::is_on(settings, SETTING)
}

/// Whether something that works by itself is wanted, by its setting, and may work now.
pub(crate) fn may(settings: &SettingsStore, setting: &str) -> bool {
    settings::is_on(settings, setting) && !is_saved(settings)
}

/// Runs the command; `false`: it is another one.
pub(super) fn run(s: &mut State, command: &str) -> bool {
    if command != TOGGLE {
        return false;
    }
    let project = s.project.as_ref();
    let is_on = project.is_some_and(|project| is_saved(&project.settings));
    settings::set(s, SETTING, Value::Boolean(!is_on));
    true
}

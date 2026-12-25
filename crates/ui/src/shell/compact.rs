//! Compact Mode (U14, UI-101, docs/decisions/0188): lower rows and bars, smaller buttons and gaps. It is one setting of the
//! person; what it changes are the measures of the look (`webcyclone_view_api::Measures`), all in one place.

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

pub const SETTING: &str = "ui.compact-mode";
/// Turns it on and off.
pub const TOGGLE: &str = "ui.toggle-compact-mode";

/// The setting and the command, for the plugin `ui`.
pub(crate) fn contributions() -> [Contribution; 2] {
    let setting = Setting {
        key: SETTING.into(),
        kind: ValueKind::Boolean,
        default: Value::Boolean(false),
        description_key: "settings.compact_mode".into(),
        choices: Vec::new(),
        program: false,
    };
    let command = Command {
        id: TOGGLE.into(),
        title_key: "commands.toggle_compact_mode".into(),
        condition: None,
        parameters: Vec::new(),
    };
    [setting.into(), command.into()]
}

pub fn is_on(of: &SettingsStore) -> bool {
    settings::is_on(of, SETTING)
}

pub(super) fn toggle(s: &mut State) {
    let is_compact = s
        .project
        .as_ref()
        .is_some_and(|project| is_on(&project.settings));
    settings::set(s, SETTING, Value::Boolean(!is_compact));
}

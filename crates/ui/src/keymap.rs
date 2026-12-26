//! The ready keymap that the person chose (U59, UI-134, docs/decisions/0191): the setting, and what keeps the keymap of a
//! window in step with it.

use webcyclone_core::{
    KEYMAP_SETTING, KeymapScheme, KeymapStore, Runtime, SettingsStore,
    api::{
        settings::{Setting, SettingChoice},
        values::ValueKind,
    },
};

use crate::editor::code_view::settings::choice;

pub(crate) fn setting() -> Setting {
    let choice = |scheme: KeymapScheme| SettingChoice {
        value: scheme.id().into(),
        title_key: match scheme {
            KeymapScheme::Default => "keymaps.default".into(),
            KeymapScheme::VsCode => "keymaps.vscode".into(),
            KeymapScheme::Sublime => "keymaps.sublime".into(),
        },
    };
    Setting {
        key: KEYMAP_SETTING.into(),
        kind: ValueKind::Text,
        default: KeymapScheme::default().id().into(),
        description_key: "settings.keymap".into(),
        choices: KeymapScheme::ALL.map(choice).into(),
        program: false,
    }
}

/// The keymap is the one of the setting, now and whenever it changes.
pub(crate) fn follow(settings: &SettingsStore, keymap: &KeymapStore, runtime: &dyn Runtime) {
    let mut changes = settings.subscribe();
    let (settings, keymap) = (settings.clone(), keymap.clone());
    let chosen = move || keymap.choose(KeymapScheme::of(&choice(&settings, KEYMAP_SETTING)));
    runtime.spawn(Box::pin(async move {
        chosen();
        while let Some(change) = changes.next().await {
            if change.key == KEYMAP_SETTING {
                chosen();
            }
        }
    }));
}

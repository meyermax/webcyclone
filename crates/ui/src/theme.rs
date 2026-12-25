//! The theme of the window (UI-5, docs/decisions/0155): the one the setting `ui.theme` names among the themes of the
//! registry, followed when the setting or the themes change. The colors are [`Look`] of `webcyclone-view-api`, which the
//! views of plugins read too.

use webcyclone_core::{
    Change, Changes, ExtensionPoint, Registry, Runtime, SettingChange, SettingChanges,
    SettingsStore,
    api::{settings::Settings as _, themes::Theme, values::Value},
};
pub use webcyclone_view_api::Look;
use webcyclone_view_api::theme::UI_TEXT_SIZE;

use crate::{
    bell::{Bell, Inbox, forward},
    color_schemes,
    shell::compact,
    window::State,
};

/// Key of the setting: the id of the current theme, empty for the standard look.
pub const THEME_SETTING: &str = "ui.theme";

/// The themes of an empty setting while the built-in themes are there: the one of the appearance of the system (the word
/// of the owner on question 1 of R0, docs/decisions/0161). Without them, the standard look of [`Look::standard`].
pub const LIGHT_THEME: &str = "themes.light";
pub const DARK_THEME: &str = "themes.dark";

/// The size of the text of the interface (UI-17).
pub const TEXT_SIZE: f32 = UI_TEXT_SIZE;

/// The look the registry and the settings of a project give now, with the system dark or light: the theme the person
/// chose, or the one of the appearance of the system when they chose none. A theme nobody gives is the standard look of
/// that appearance.
pub fn current(registry: &Registry, settings: &SettingsStore, system_dark: bool) -> Look {
    let chosen = match settings.get(THEME_SETTING.into()) {
        Ok(Value::Text(id)) => id,
        _ => String::new(),
    };
    let mut look = named(registry, &chosen, system_dark);
    look.is_compact = compact::is_on(settings);
    look
}

/// The look of the theme with this id; of an empty one, the theme of the appearance of the system.
pub fn named(registry: &Registry, chosen: &str, system_dark: bool) -> Look {
    let id = match (chosen, system_dark) {
        ("", true) => DARK_THEME,
        ("", false) => LIGHT_THEME,
        (chosen, _) => chosen,
    };
    match registry.find::<Theme>(id) {
        Some(entry) => Look::of(&entry.value),
        None => Look::standard(system_dark),
    }
}

/// The look the settings give a window now, with the color scheme of the code (U44).
pub(crate) fn of_window(s: &State) -> Look {
    color_schemes::put_on(s, without_scheme(s), &color_schemes::chosen(s))
}

/// The look of the theme alone: by the settings of the project of the window, else by the ones of the person.
pub(crate) fn without_scheme(s: &State) -> Look {
    let system_dark = s.system_dark.get().unwrap_or_default();
    match (&s.project, s.projects.of_the_person()) {
        (Some(project), _) => current(&project.registry, &project.settings, system_dark),
        (None, Some((registry, settings))) => current(registry, settings, system_dark),
        (None, None) => Look::standard(system_dark),
    }
}

/// Hears of the changes that may change the look: the setting and the themes of the registry.
pub struct ThemeChanges {
    settings: Inbox<SettingChange>,
    registry: Inbox<Change>,
}

impl ThemeChanges {
    /// Subscribes before the first look, so that nothing is missed.
    pub fn follow(
        registry: &Registry,
        settings: &SettingsStore,
        runtime: &dyn Runtime,
        bell: &Bell,
    ) -> Self {
        let setting_changes: SettingChanges = settings.subscribe();
        let registry_changes: Changes = registry.subscribe();
        Self {
            settings: forward(runtime, bell, setting_changes, |changes| {
                Box::pin(changes.next())
            }),
            registry: forward(runtime, bell, registry_changes, |changes| {
                Box::pin(changes.next())
            }),
        }
    }

    /// Whether something came since the last call that may change the look.
    pub fn changed(&self) -> bool {
        let setting = self.settings.drain().iter().any(|change| {
            {
                [THEME_SETTING, color_schemes::SETTING, compact::SETTING]
                    .contains(&change.key.as_str())
            }
        });
        let themes = self.registry.drain().iter().any(|change| {
            matches!(
                change,
                Change::Added { point, .. } | Change::Removed { point, .. }
                    if *point == ExtensionPoint::Themes
            )
        });
        setting || themes
    }
}

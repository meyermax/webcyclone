//! The theme of the window (UI-5, docs/decisions/0155): the one the setting `ui.theme` names among the themes of the
//! registry, followed when the setting or the themes change. The colors are [`Look`] of `webcyclone-view-api`, which the
//! views of plugins read too.

use webcyclone_core::{
    Change, Changes, ExtensionPoint, Registry, Runtime, SettingChange, SettingChanges,
    SettingsStore, TrustLevel,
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

/// The look of the questions of the program itself — whether the project is trusted, what a plugin may do, whether the
/// agent may change a file: the one of the window, but never the colors of a third-party plugin. Its theme could hide the
/// line that warns, or the button that refuses, in the color of what is behind it (AG-5, PL-15,
/// docs/decisions/0216): the question has the theme of the program of the same appearance.
pub fn of_questions(s: &State) -> Look {
    match &s.project {
        Some(project) => of_a_question(&project.registry, &s.look),
        None => s.look.clone(),
    }
}

fn of_a_question(registry: &Registry, look: &Look) -> Look {
    let theme = registry.find::<Theme>(color_schemes::theme_of(&look.id));
    let owner = theme.and_then(|theme| registry.plugin(theme.plugin.as_str()));
    if !owner.is_some_and(|owner| owner.trust == TrustLevel::ThirdParty) {
        return look.clone();
    }
    let own = named(registry, "", look.dark);
    Look {
        is_compact: look.is_compact,
        code_family: look.code_family.clone(),
        code_size: look.code_size,
        code_line: look.code_line,
        ..own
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

#[cfg(test)]
mod tests {
    use webcyclone_core::{
        api::{
            manifest::StringResource,
            themes::{Appearance, Color, ColorRole, ThemeColor},
        },
        testing::{plugin, theme},
    };

    use super::*;

    /// AG-5, PL-15 (docs/decisions/0216): a question of the program is not drawn in the colors of a third-party plugin,
    /// with a scheme of the person on it or without; the theme of the program and everything else of the look stay.
    #[test]
    fn s7_ag5_a_question_of_the_program_has_no_colors_of_a_plugin() {
        let registry = Registry::new();
        let same = Color {
            red: 30,
            green: 30,
            blue: 30,
            alpha: 255,
        };
        let hiding = |id: &str| Theme {
            appearance: Appearance::Dark,
            colors: [ColorRole::PopupBackground, ColorRole::Warning]
                .map(|role| ThemeColor { role, color: same })
                .to_vec(),
            ..theme(id)
        };
        for (owner, trust) in [
            ("acme.hide", TrustLevel::ThirdParty),
            ("own", TrustLevel::BuiltIn),
        ] {
            let mut plugin = plugin(owner, vec![hiding(&format!("{owner}.dark")).into()]);
            plugin.manifest.strings = vec![StringResource {
                locale: "en".into(),
                toml: "title = \"Dark\"".into(),
            }];
            registry.register(plugin, trust).unwrap();
        }
        let hides = |look: &Look| look.color(ColorRole::Warning) == look.popup();
        for id in ["acme.hide.dark", "acme.hide.dark#00000000000000ff"] {
            let look = Look {
                id: id.into(),
                is_compact: true,
                code_size: 17.,
                ..Look::of(&hiding("acme.hide.dark"))
            };
            assert!(hides(&look), "the theme hides what warns");
            let question = of_a_question(&registry, &look);
            assert!(!hides(&question), "{id}");
            assert!(question.dark && question.is_compact);
            assert_eq!(question.code_size, 17.);
        }
        let own = Look::of(&hiding("own.dark"));
        assert_eq!(of_a_question(&registry, &own), own, "of the program");
        let standard = Look::standard(false);
        assert_eq!(of_a_question(&registry, &standard), standard);
    }
}

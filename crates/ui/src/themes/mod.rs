//! Color themes (UI-5): the setting `ui.theme` says which one, the registry has its colors, the theme
//! of gpui-kit is what the windows draw with.

mod apply;

use std::{cell::RefCell, rc::Rc};

use gpui_kit::App;
use webcyclone_core::{
    Change, ExtensionPoint, Registry, SettingsStore,
    api::{settings::Settings as _, themes::Theme, values::Value},
};

/// Key of the setting: the id of the current theme, empty for the standard look.
pub const THEME_SETTING: &str = "ui.theme";

/// Applies the current theme and keeps it applied: when the setting changes, whoever changed it, when
/// the theme it names appears and when the theme is gone. Without the theme the look is the standard
/// one.
pub fn follow_theme(registry: Registry, settings: SettingsStore, cx: &mut App) {
    // Before the first look at them, so that nothing is missed.
    let mut registry_changes = registry.subscribe();
    let mut setting_changes = settings.subscribe();
    let follower = Rc::new(Follower {
        registry,
        settings,
        applied: RefCell::default(),
    });
    follower.update(cx);

    cx.spawn({
        let follower = follower.clone();
        async move |cx| {
            while let Some(change) = setting_changes.next().await {
                if change.key == THEME_SETTING {
                    cx.update(|cx| follower.update(cx));
                }
            }
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        while let Some(change) = registry_changes.next().await {
            let (Change::Added { point, .. } | Change::Removed { point, .. }) = change else {
                continue;
            };
            if point == ExtensionPoint::Themes {
                cx.update(|cx| follower.update(cx));
            }
        }
    })
    .detach();
}

struct Follower {
    registry: Registry,
    settings: SettingsStore,
    applied: RefCell<Option<Theme>>,
}

impl Follower {
    fn update(&self, cx: &mut App) {
        // Without the plugin of the setting there is no value.
        let current = match self.settings.get(THEME_SETTING.into()) {
            Ok(Value::Text(current)) => current,
            _ => String::new(),
        };
        let theme = self.registry.find::<Theme>(&current);
        let theme = theme.map(|entry| entry.value.clone());
        if *self.applied.borrow() == theme {
            return;
        }
        match &theme {
            Some(theme) => apply::apply(theme, cx),
            None => apply::apply_default(cx),
        }
        self.applied.replace(theme);
    }
}

//! Color themes (UI-5): the setting `ui.theme` says which one, the registry has its colors, the theme
//! of gpui-kit is what the windows draw with.

mod apply;

use std::{cell::RefCell, rc::Rc};

use gpui_kit::{App, WindowAppearance};
use webcyclone_core::{
    Change, ExtensionPoint, Registry, SettingsStore,
    api::{
        settings::Settings as _,
        themes::{Appearance, Theme},
        values::Value,
    },
};

use crate::alive::Alive;

/// Key of the setting: the id of the current theme, empty for the standard look.
pub const THEME_SETTING: &str = "ui.theme";

/// Applies the current theme and keeps it applied: when the setting changes, whoever changed it, when
/// the theme it names appears and when the theme is gone. Without the theme the look is the standard
/// one.
///
/// `set_appearance` is told whether what the system draws, such as the title bar, has to be light or
/// dark: the application passes [`App::set_window_appearance`], tests observe the call, because the test
/// platform ignores it.
pub fn follow_theme(
    registry: Registry,
    settings: SettingsStore,
    set_appearance: impl Fn(WindowAppearance, &App) + 'static,
    cx: &mut App,
) {
    // Before the first look at them, so that nothing is missed.
    let mut registry_changes = registry.subscribe();
    let mut setting_changes = settings.subscribe();
    let follower = Rc::new(Follower {
        registry,
        settings,
        set_appearance: Box::new(set_appearance),
        applied: RefCell::default(),
    });
    follower.apply(None, cx);
    follower.update(cx);

    // The settings and the registry may change after the application is gone: the tasks end then.
    let alive = Alive::of(cx);
    cx.spawn({
        let (follower, alive) = (follower.clone(), alive.clone());
        async move |cx| {
            while let Some(change) = setting_changes.next().await {
                if !alive.is_alive() {
                    return;
                }
                if change.key == THEME_SETTING {
                    cx.update(|cx| follower.update(cx));
                }
            }
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        while let Some(change) = registry_changes.next().await {
            if !alive.is_alive() {
                return;
            }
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

type SetAppearance = dyn Fn(WindowAppearance, &App);

struct Follower {
    registry: Registry,
    settings: SettingsStore,
    set_appearance: Box<SetAppearance>,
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
        if *self.applied.borrow() != theme {
            self.apply(theme, cx);
        }
    }

    fn apply(&self, theme: Option<Theme>, cx: &mut App) {
        match &theme {
            Some(theme) => apply::apply(theme, cx),
            None => apply::apply_default(cx),
        }
        let appearance = match theme.as_ref().map(|theme| theme.appearance) {
            Some(Appearance::Dark) => WindowAppearance::Dark,
            Some(Appearance::Light) | None => WindowAppearance::Light,
        };
        (self.set_appearance)(appearance, cx);
        self.applied.replace(theme);
    }
}

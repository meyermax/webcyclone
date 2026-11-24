//! Color themes (UI-4): the setting `ui.theme` says which one, the registry has its colors, the theme
//! of gpui-kit is what the windows draw with.

mod apply;
mod setting;

use std::{cell::RefCell, rc::Rc, sync::Arc};

use async_channel::Receiver;
use gpui_kit::App;
use webcyclone_core::{Change, ExtensionPoint, Registry, api::themes::Theme};

pub use setting::{MemoryThemeSetting, THEME_SETTING, ThemeSetting};

/// Says that the value of the setting `ui.theme` changed.
pub struct ThemeChanges(pub(crate) Receiver<()>);

/// Applies the current theme and keeps it applied: when the setting changes, when the theme it names
/// appears and when the theme is gone. Without the theme the look is the standard one.
pub fn follow_theme(
    registry: Registry,
    setting: Arc<dyn ThemeSetting>,
    changes: ThemeChanges,
    cx: &mut App,
) {
    // Before the first look at the registry, so that nothing is missed.
    let mut registry_changes = registry.subscribe();
    let follower = Rc::new(Follower {
        registry,
        setting,
        applied: RefCell::default(),
    });
    follower.update(cx);

    cx.spawn({
        let follower = follower.clone();
        async move |cx| {
            while changes.0.recv().await.is_ok() {
                cx.update(|cx| follower.update(cx));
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
    setting: Arc<dyn ThemeSetting>,
    applied: RefCell<Option<Theme>>,
}

impl Follower {
    fn update(&self, cx: &mut App) {
        let theme = self.registry.find::<Theme>(&self.setting.get());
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

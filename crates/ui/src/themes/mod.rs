//! Color themes (UI-5): the setting `ui.theme` says which one, the registry has its colors, the theme
//! of gpui-kit is what the windows draw with.

mod apply;
mod font;
mod roles;
mod syntax;

use std::rc::Rc;

use gpui_kit::{App, Global, Task, WindowAppearance, WindowId};
use webcyclone_core::{
    Change, ExtensionPoint, Registry, SettingsLayer, SettingsStore,
    api::{
        settings::Settings as _,
        themes::{Appearance, Theme},
        values::Value,
    },
};

use crate::alive::Alive;

pub use apply::CARET_LINE_OPACITY;
pub use font::{
    CodeFont, FONT_FAMILY_SETTING, FONT_SETTINGS, FONT_SIZE_SETTING, FONT_SIZE_STANDARD,
    FONT_SIZES, InstalledFonts, LINE_SPACING_SETTING, LINE_SPACING_STANDARD, LINE_SPACINGS,
    code_line_height,
};
pub use roles::{TerminalColors, ThemeRoles, VcsColors, role_color, vcs_color};

/// Key of the setting: the id of the current theme, empty for the standard look.
pub const THEME_SETTING: &str = "ui.theme";

/// Applies the current theme and keeps it applied: when the setting changes, whoever changed it, when
/// the theme it names appears and when the theme is gone. Without the theme the look is the standard
/// one.
///
/// `set_appearance` is told whether what the system draws, such as the title bar, has to be light or
/// dark: the application passes [`App::set_window_appearance`], tests observe the call, because the test
/// platform ignores it.
///
/// The registry and the settings are the ones of every window that is not the window of a project, for as
/// long as the process runs.
pub fn follow_theme(
    registry: Registry,
    settings: SettingsStore,
    set_appearance: impl Fn(WindowAppearance, &App) + 'static,
    cx: &mut App,
) {
    // Never stopped: the source of the windows that are not the window of a project.
    let _ = add_source(registry, settings, Rc::new(set_appearance), cx);
}

/// The same for a project (UI-8), before its window opens, so that its first frame has the theme: give the
/// window to the source with [`ThemeSource::in_window`], and the source goes when the window closes. The
/// theme is one for the application, as the theme of gpui-kit is: the one the user chose in the settings of
/// the user. It is read in the settings of the first project that does not set its own; when every project
/// sets one, the first one's counts. `set_appearance` of the first call counts.
pub fn follow_theme_in(
    registry: Registry,
    settings: SettingsStore,
    set_appearance: impl Fn(WindowAppearance, &App) + 'static,
    cx: &mut App,
) -> ThemeSource {
    ThemeSource(add_source(registry, settings, Rc::new(set_appearance), cx))
}

/// The settings and the registry of a project, which the theme of the application may come from.
#[must_use = "a source without a window stays until it is stopped"]
pub struct ThemeSource(u64);

impl ThemeSource {
    /// The source goes when the window closes.
    pub fn in_window(self, window: WindowId, cx: &mut App) {
        let themes = cx.global_mut::<Themes>();
        let source = themes.sources.iter_mut().find(|source| source.id == self.0);
        if let Some(source) = source {
            source.window = Some(window);
        }
    }

    /// The source goes now: its project has no window.
    pub fn stop(self, cx: &mut App) {
        let themes = cx.global_mut::<Themes>();
        let gone: Vec<_> = themes
            .sources
            .extract_if(.., |source| source.id == self.0)
            .collect();
        drop(gone);
        update(cx);
        update_font(cx);
    }
}

type SetAppearance = dyn Fn(WindowAppearance, &App);

/// Where the theme may come from, the one applied and who is told about it.
struct Themes {
    sources: Vec<Source>,
    set_appearance: Rc<SetAppearance>,
    applied: Option<Theme>,
    last_source: u64,
    /// The families of the fonts of the computer, for the check of the font of the code (UI-15).
    installed_fonts: InstalledFonts,
}

impl Global for Themes {}

/// The settings and the registry of the window of a project, or of every other window (`window: None`).
struct Source {
    id: u64,
    window: Option<WindowId>,
    registry: Registry,
    settings: SettingsStore,
    /// Tell when the setting or the themes change; they go with the source.
    _following: [Task<()>; 2],
}

fn add_source(
    registry: Registry,
    settings: SettingsStore,
    set_appearance: Rc<SetAppearance>,
    cx: &mut App,
) -> u64 {
    // Before the first look at them, so that nothing is missed.
    let mut registry_changes = registry.subscribe();
    let mut setting_changes = settings.subscribe();
    // The settings and the registry may change after the application is gone: the tasks end then.
    let alive = Alive::of(cx);
    let settings_task = cx.spawn({
        let alive = alive.clone();
        async move |cx| {
            while let Some(change) = setting_changes.next().await {
                if !alive.is_alive() {
                    return;
                }
                if change.key == THEME_SETTING {
                    cx.update(update);
                } else if FONT_SETTINGS.contains(&change.key.as_str()) {
                    cx.update(update_font);
                }
            }
        }
    });
    let registry_task = cx.spawn(async move |cx| {
        while let Some(change) = registry_changes.next().await {
            if !alive.is_alive() {
                return;
            }
            let (Change::Added { point, .. } | Change::Removed { point, .. }) = change else {
                continue;
            };
            if point == ExtensionPoint::Themes {
                cx.update(update);
            }
        }
    });
    if !cx.has_global::<Themes>() {
        cx.set_global(Themes {
            sources: Vec::new(),
            set_appearance,
            applied: None,
            last_source: 0,
            installed_fonts: font::installed_fonts(cx),
        });
        // The standard look first, the theme of the setting when there is one.
        apply(None, cx);
        cx.on_window_closed(|cx, window| {
            let themes = cx.global_mut::<Themes>();
            let gone: Vec<_> = themes
                .sources
                .extract_if(.., |source| source.window == Some(window))
                .collect();
            if !gone.is_empty() {
                drop(gone);
                update(cx);
                update_font(cx);
            }
        })
        .detach();
    }
    let shipped = crate::fonts::shipped(cx);
    let themes = cx.global_mut::<Themes>();
    // Before its values are read: a value a check refuses is never used.
    font::check_values(&settings, themes.installed_fonts.clone(), shipped);
    themes.last_source += 1;
    let id = themes.last_source;
    themes.sources.push(Source {
        id,
        window: None,
        registry,
        settings,
        _following: [settings_task, registry_task],
    });
    update(cx);
    update_font(cx);
    id
}

/// The fonts of the computer are these from now on (UI-15): the test platform of GPUI has none, and a test of a family
/// needs some. The settings that are followed already are checked again.
pub fn with_installed_fonts(families: Vec<String>, cx: &mut App) {
    let installed: InstalledFonts = std::sync::Arc::new(move || families.clone());
    let shipped = crate::fonts::shipped(cx);
    cx.set_global(font::GivenFonts(installed.clone()));
    if !cx.has_global::<Themes>() {
        return;
    }
    let themes = cx.global_mut::<Themes>();
    themes.installed_fonts = installed.clone();
    for source in &themes.sources {
        font::check_values(&source.settings, installed.clone(), shipped);
    }
    update_font(cx);
}

/// Applies the font of the code of the source that counts (UI-15): the first one that has the settings of the editor
/// and does not take them from the file of its project, else the first one that has them.
fn update_font(cx: &mut App) {
    let themes = cx.global::<Themes>();
    let sources = &themes.sources;
    let of_user = sources
        .iter()
        .find(|source| CodeFont::is_of_user(&source.settings));
    let registered = |source: &&Source| source.settings.origin(FONT_SIZE_SETTING).is_ok();
    let source = of_user.or_else(|| sources.iter().find(registered));
    let shipped = crate::fonts::shipped(cx);
    let code_font =
        source.map(|source| CodeFont::read(&source.settings, &themes.installed_fonts, shipped));
    font::apply(code_font.unwrap_or_default(), cx);
}

/// Applies the theme of the source that counts, if it is not the one applied.
fn update(cx: &mut App) {
    let themes = cx.global::<Themes>();
    let sources = &themes.sources;
    // The value of the user: a source whose own project does not set the theme.
    let of_user = sources.iter().find(|source| {
        let origin = source.settings.origin(THEME_SETTING);
        !matches!(origin, Ok(Some(SettingsLayer::Project)))
    });
    let Some(source) = of_user.or(sources.first()) else {
        return;
    };
    // Without the plugin of the setting there is no value.
    let current = match source.settings.get(THEME_SETTING.into()) {
        Ok(Value::Text(current)) => current,
        _ => String::new(),
    };
    let theme = source.registry.find::<Theme>(&current);
    let theme = theme.map(|entry| entry.value.clone());
    if themes.applied != theme {
        apply(theme, cx);
    }
}

fn apply(theme: Option<Theme>, cx: &mut App) {
    match &theme {
        Some(theme) => apply::apply(theme, cx),
        None => apply::apply_default(cx),
    }
    let appearance = match theme.as_ref().map(|theme| theme.appearance) {
        Some(Appearance::Dark) => WindowAppearance::Dark,
        Some(Appearance::Light) | None => WindowAppearance::Light,
    };
    let set_appearance = cx.global::<Themes>().set_appearance.clone();
    set_appearance(appearance, cx);
    cx.global_mut::<Themes>().applied = theme;
}

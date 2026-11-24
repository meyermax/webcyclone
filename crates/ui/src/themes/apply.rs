//! Colors of a theme as the theme of gpui-kit.

use std::sync::Arc;

use gpui_kit::{
    App, Hsla, Rgba,
    component::{Theme as KitTheme, ThemeMode},
};
use webcyclone_core::api::themes::{Appearance, Color, ColorRole, Theme};

/// The look without a theme: the colors of gpui-kit for the light appearance.
pub(super) fn apply_default(cx: &mut App) {
    KitTheme::change(ThemeMode::Light, None, cx);
}

/// A role the theme does not list keeps the color of gpui-kit for the appearance of the theme.
pub(super) fn apply(theme: &Theme, cx: &mut App) {
    let mode = match theme.appearance {
        Appearance::Light => ThemeMode::Light,
        Appearance::Dark => ThemeMode::Dark,
    };
    KitTheme::change(mode, None, cx);
    KitTheme::update(cx, |kit| {
        for color in &theme.colors {
            set_color(kit, color.role, hsla(&color.color));
        }
        // gpui-kit has its own color for the line of the caret, made for its own background.
        let colors = &mut theme.colors.iter();
        if colors.any(|color| color.role == ColorRole::Background) {
            let line = kit.foreground.opacity(0.06);
            let highlight = Arc::make_mut(&mut kit.highlight_theme);
            highlight.style.editor_active_line = Some(line);
        }
    });
}

fn hsla(color: &Color) -> Hsla {
    let channel = |value: u8| f32::from(value) / 255.;
    Hsla::from(Rgba {
        r: channel(color.red),
        g: channel(color.green),
        b: channel(color.blue),
        a: channel(color.alpha),
    })
}

/// Where a role is seen. Every role has its own fields, so the order of the colors in a theme does not
/// matter. The match is exhaustive on purpose: a new role does not compile until it is placed here.
fn set_color(theme: &mut KitTheme, role: ColorRole, color: Hsla) {
    // gpui-kit derives them from the color in the same way.
    let hover = color.opacity(0.9);
    let active = color.opacity(0.8);
    match role {
        ColorRole::Background => {
            theme.background = color;
            theme.colors.list = color;
            theme.table = color;
            // The editor takes its background from the highlight theme.
            let highlight = Arc::make_mut(&mut theme.highlight_theme);
            highlight.style.editor_background = Some(color);
        }
        ColorRole::Foreground => {
            theme.foreground = color;
            theme.secondary_foreground = color;
            theme.button_foreground = color;
            theme.tab_foreground = color;
            let highlight = Arc::make_mut(&mut theme.highlight_theme);
            highlight.style.editor_foreground = Some(color);
        }
        ColorRole::MutedForeground => theme.muted_foreground = color,
        ColorRole::Border => {
            theme.border = color;
            theme.sidebar_border = color;
            theme.title_bar_border = color;
            theme.status_bar_border = color;
            theme.table_row_border = color;
            theme.window_border = color;
        }
        ColorRole::Accent => {
            theme.primary = color;
            theme.primary_hover = hover;
            theme.primary_active = active;
            theme.button_primary = color;
            theme.button_primary_hover = hover;
            theme.button_primary_active = active;
            theme.sidebar_primary = color;
            theme.progress_bar = color;
            theme.slider_bar = color;
            theme.drag_border = color;
            theme.list_highlight_foreground = color;
        }
        ColorRole::AccentForeground => {
            theme.primary_foreground = color;
            theme.button_primary_foreground = color;
            theme.sidebar_primary_foreground = color;
        }
        ColorRole::FocusBorder => theme.ring = color,
        ColorRole::Selection => theme.selection = color,
        ColorRole::Caret => theme.caret = color,
        ColorRole::Link => {
            theme.link = color;
            theme.link_hover = hover;
            theme.link_active = active;
        }
        ColorRole::PanelBackground => theme.sidebar = color,
        ColorRole::PanelForeground => theme.sidebar_foreground = color,
        ColorRole::TitleBarBackground => theme.title_bar = color,
        ColorRole::StatusBarBackground => theme.status_bar = color,
        ColorRole::TabBarBackground => {
            theme.tab_bar = color;
            theme.tab = color;
        }
        ColorRole::TabActiveBackground => theme.tab_active = color,
        ColorRole::TabActiveForeground => theme.tab_active_foreground = color,
        ColorRole::RowHoverBackground => {
            theme.list_hover = color;
            theme.table_hover = color;
        }
        ColorRole::RowSelectedBackground => {
            // The highlighted row of a palette or a menu.
            theme.accent = color;
            theme.list_active = color;
            theme.list_active_border = color;
            theme.table_active = color;
            theme.table_active_border = color;
        }
        ColorRole::PopupBackground => theme.popover = color,
        ColorRole::PopupForeground => {
            theme.popover_foreground = color;
            theme.accent_foreground = color;
        }
        ColorRole::InputBorder => theme.input = color,
        ColorRole::Scrollbar => {
            theme.scrollbar_thumb = color;
            theme.scrollbar_thumb_hover = color;
        }
        ColorRole::Error => {
            theme.danger = color;
            theme.danger_hover = hover;
            theme.danger_active = active;
        }
        ColorRole::Warning => {
            theme.warning = color;
            theme.warning_hover = hover;
            theme.warning_active = active;
        }
        ColorRole::Success => {
            theme.success = color;
            theme.success_hover = hover;
            theme.success_active = active;
        }
        ColorRole::Info => {
            theme.info = color;
            theme.info_hover = hover;
            theme.info_active = active;
        }
    }
}

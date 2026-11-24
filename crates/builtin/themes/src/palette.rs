//! The colors of the themes.
//!
//! Both palettes are our own: the neutral colors share one hue and the accent another one (218 and 178
//! degrees in OKLCH), the lightness is chosen for the contrast that
//! `crates/app/tests/builtin/themes.rs` requires.

use webcyclone_plugin_api::themes::{Color, ColorRole, ThemeColor};

/// A color for each role of the API, `0xrrggbb`. The fields make the compiler check that a theme
/// misses none.
pub(crate) struct Palette {
    background: u32,
    foreground: u32,
    muted_foreground: u32,
    border: u32,
    accent: u32,
    accent_foreground: u32,
    focus_border: u32,
    selection: u32,
    caret: u32,
    link: u32,
    panel_background: u32,
    panel_foreground: u32,
    title_bar_background: u32,
    status_bar_background: u32,
    tab_bar_background: u32,
    tab_active_background: u32,
    tab_active_foreground: u32,
    row_hover_background: u32,
    row_selected_background: u32,
    popup_background: u32,
    popup_foreground: u32,
    input_border: u32,
    scrollbar: u32,
    error: u32,
    warning: u32,
    success: u32,
    info: u32,
}

impl Palette {
    pub(crate) fn colors(&self) -> Vec<ThemeColor> {
        let colors = [
            (ColorRole::Background, self.background),
            (ColorRole::Foreground, self.foreground),
            (ColorRole::MutedForeground, self.muted_foreground),
            (ColorRole::Border, self.border),
            (ColorRole::Accent, self.accent),
            (ColorRole::AccentForeground, self.accent_foreground),
            (ColorRole::FocusBorder, self.focus_border),
            (ColorRole::Selection, self.selection),
            (ColorRole::Caret, self.caret),
            (ColorRole::Link, self.link),
            (ColorRole::PanelBackground, self.panel_background),
            (ColorRole::PanelForeground, self.panel_foreground),
            (ColorRole::TitleBarBackground, self.title_bar_background),
            (ColorRole::StatusBarBackground, self.status_bar_background),
            (ColorRole::TabBarBackground, self.tab_bar_background),
            (ColorRole::TabActiveBackground, self.tab_active_background),
            (ColorRole::TabActiveForeground, self.tab_active_foreground),
            (ColorRole::RowHoverBackground, self.row_hover_background),
            (
                ColorRole::RowSelectedBackground,
                self.row_selected_background,
            ),
            (ColorRole::PopupBackground, self.popup_background),
            (ColorRole::PopupForeground, self.popup_foreground),
            (ColorRole::InputBorder, self.input_border),
            (ColorRole::Scrollbar, self.scrollbar),
            (ColorRole::Error, self.error),
            (ColorRole::Warning, self.warning),
            (ColorRole::Success, self.success),
            (ColorRole::Info, self.info),
        ];
        let colors = colors.into_iter().map(|(role, color)| ThemeColor {
            role,
            color: Color::rgb(color),
        });
        colors.collect()
    }
}

pub(crate) const LIGHT: Palette = Palette {
    background: 0xf8fcfd,
    foreground: 0x1a262a,
    muted_foreground: 0x506166,
    border: 0xd1d9dc,
    accent: 0x107363,
    accent_foreground: 0xf9fdfc,
    focus_border: 0x269380,
    selection: 0xb6e1e2,
    caret: 0x045a4d,
    link: 0x05649e,
    panel_background: 0xeef3f5,
    panel_foreground: 0x202c30,
    title_bar_background: 0xe6edef,
    status_bar_background: 0xe6edef,
    tab_bar_background: 0xeaf0f2,
    tab_active_background: 0xf8fcfd,
    tab_active_foreground: 0x121e21,
    row_hover_background: 0xe1e9eb,
    row_selected_background: 0xc0e0e1,
    popup_background: 0xf5f9fb,
    popup_foreground: 0x1a262a,
    input_border: 0xaebabd,
    scrollbar: 0x828f93,
    error: 0xb32322,
    warning: 0x8a560c,
    success: 0x246f36,
    info: 0x2460a8,
};

pub(crate) const DARK: Palette = Palette {
    background: 0x10191b,
    foreground: 0xd4dee2,
    muted_foreground: 0x9badb3,
    border: 0x2a363a,
    accent: 0x4bc0a9,
    accent_foreground: 0x021713,
    focus_border: 0x37a08c,
    selection: 0x18494b,
    caret: 0x64e4ca,
    link: 0x70b9e3,
    panel_background: 0x162023,
    panel_foreground: 0xccd6d9,
    title_bar_background: 0x1a2528,
    status_bar_background: 0x1a2528,
    tab_bar_background: 0x162023,
    tab_active_background: 0x10191b,
    tab_active_foreground: 0xe3ebee,
    row_hover_background: 0x212e31,
    row_selected_background: 0x1d4142,
    popup_background: 0x1e282c,
    popup_foreground: 0xd6e0e3,
    input_border: 0x445357,
    scrollbar: 0x5e6c70,
    error: 0xf18079,
    warning: 0xe3b662,
    success: 0x6fc884,
    info: 0x7bb1e9,
};

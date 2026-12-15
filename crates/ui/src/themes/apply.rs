//! Colors of a theme as the theme of gpui-kit.

use std::sync::Arc;

use gpui_kit::{
    App, Hsla, Rgba,
    component::{Theme as KitTheme, ThemeMode},
};
use webcyclone_core::api::themes::{Appearance, Color, ColorRole, Theme};

use super::{roles::ThemeRoles, syntax};

/// How much of the foreground of a theme is over its background on the line of the caret in the editor: the line
/// stands out a little whatever the background is. The marks before the line numbers are seen on it too (NAV-8).
pub const CARET_LINE_OPACITY: f32 = 0.06;

/// The look without a theme: the colors of gpui-kit for the light appearance.
pub(super) fn apply_default(cx: &mut App) {
    KitTheme::change(ThemeMode::Light, None, cx);
    let roles = ThemeRoles::of(KitTheme::global(cx), false);
    cx.set_global(roles);
}

/// A role the theme does not list keeps the color of gpui-kit for the appearance of the theme, or of the
/// core for the roles gpui-kit has no place for ([`ThemeRoles`]). The code has the colors of gpui-kit in the
/// light appearance and those of the core in the dark one ([`syntax`]).
pub(super) fn apply(theme: &Theme, cx: &mut App) {
    let mode = match theme.appearance {
        Appearance::Light => ThemeMode::Light,
        Appearance::Dark => ThemeMode::Dark,
    };
    KitTheme::change(mode, None, cx);
    let mut own = Vec::new();
    KitTheme::update(cx, |kit| {
        for color in &theme.colors {
            if !set_color(kit, color.role, hsla(&color.color)) {
                own.push(color);
            }
        }
        // The contract has no roles for the code: in the dark appearance it has the colors of the core (UI-12).
        if theme.appearance == Appearance::Dark {
            let highlight = Arc::make_mut(&mut kit.highlight_theme);
            highlight.style.syntax = syntax::dark();
        }
        // gpui-kit has its own color for the line of the caret, made for its own background.
        let colors = &mut theme.colors.iter();
        if colors.any(|color| color.role == ColorRole::Background) {
            let line = kit.foreground.opacity(CARET_LINE_OPACITY);
            let highlight = Arc::make_mut(&mut kit.highlight_theme);
            highlight.style.editor_active_line = Some(line);
        }
    });
    // After the roles of gpui-kit: some of these take their colors when the theme has none.
    let mut roles = ThemeRoles::of(KitTheme::global(cx), theme.appearance == Appearance::Dark);
    for color in own {
        set_role(&mut roles, color.role, hsla(&color.color));
    }
    cx.set_global(roles);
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

/// Where a role is seen in the theme of gpui-kit; `false` for the roles it has no place for, which
/// [`set_role`] places. Every role has its own fields, so the order of the colors in a theme does not
/// matter. The match is exhaustive on purpose: a new role does not compile until it is placed here.
fn set_color(theme: &mut KitTheme, role: ColorRole, color: Hsla) -> bool {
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
        // The folded lines and the empty cells of a difference.
        ColorRole::MutedBackground => theme.muted = color,
        ColorRole::VcsAdded
        | ColorRole::VcsModified
        | ColorRole::VcsDeleted
        | ColorRole::VcsRenamed
        | ColorRole::VcsUntracked
        | ColorRole::VcsIgnored
        | ColorRole::VcsConflicted
        | ColorRole::Graph1
        | ColorRole::Graph2
        | ColorRole::Graph3
        | ColorRole::Graph4
        | ColorRole::Graph5
        | ColorRole::Graph6
        | ColorRole::Graph7
        | ColorRole::Graph8
        | ColorRole::TerminalForeground
        | ColorRole::TerminalBackground
        | ColorRole::TerminalCursor
        | ColorRole::TerminalSelection
        | ColorRole::AnsiBlack
        | ColorRole::AnsiRed
        | ColorRole::AnsiGreen
        | ColorRole::AnsiYellow
        | ColorRole::AnsiBlue
        | ColorRole::AnsiMagenta
        | ColorRole::AnsiCyan
        | ColorRole::AnsiWhite
        | ColorRole::AnsiBrightBlack
        | ColorRole::AnsiBrightRed
        | ColorRole::AnsiBrightGreen
        | ColorRole::AnsiBrightYellow
        | ColorRole::AnsiBrightBlue
        | ColorRole::AnsiBrightMagenta
        | ColorRole::AnsiBrightCyan
        | ColorRole::AnsiBrightWhite => return false,
    }
    true
}

/// Where a role that gpui-kit has no place for is seen.
fn set_role(roles: &mut ThemeRoles, role: ColorRole, color: Hsla) {
    let place = match role {
        ColorRole::VcsAdded => &mut roles.vcs.added,
        ColorRole::VcsModified => &mut roles.vcs.modified,
        ColorRole::VcsDeleted => &mut roles.vcs.deleted,
        ColorRole::VcsRenamed => &mut roles.vcs.renamed,
        ColorRole::VcsUntracked => &mut roles.vcs.untracked,
        ColorRole::VcsIgnored => &mut roles.vcs.ignored,
        ColorRole::VcsConflicted => &mut roles.vcs.conflicted,
        ColorRole::Graph1 => &mut roles.graph[0],
        ColorRole::Graph2 => &mut roles.graph[1],
        ColorRole::Graph3 => &mut roles.graph[2],
        ColorRole::Graph4 => &mut roles.graph[3],
        ColorRole::Graph5 => &mut roles.graph[4],
        ColorRole::Graph6 => &mut roles.graph[5],
        ColorRole::Graph7 => &mut roles.graph[6],
        ColorRole::Graph8 => &mut roles.graph[7],
        ColorRole::TerminalForeground => &mut roles.terminal.foreground,
        ColorRole::TerminalBackground => &mut roles.terminal.background,
        ColorRole::TerminalCursor => &mut roles.terminal.cursor,
        ColorRole::TerminalSelection => &mut roles.terminal.selection,
        ColorRole::AnsiBlack => &mut roles.terminal.ansi[0],
        ColorRole::AnsiRed => &mut roles.terminal.ansi[1],
        ColorRole::AnsiGreen => &mut roles.terminal.ansi[2],
        ColorRole::AnsiYellow => &mut roles.terminal.ansi[3],
        ColorRole::AnsiBlue => &mut roles.terminal.ansi[4],
        ColorRole::AnsiMagenta => &mut roles.terminal.ansi[5],
        ColorRole::AnsiCyan => &mut roles.terminal.ansi[6],
        ColorRole::AnsiWhite => &mut roles.terminal.ansi[7],
        ColorRole::AnsiBrightBlack => &mut roles.terminal.ansi[8],
        ColorRole::AnsiBrightRed => &mut roles.terminal.ansi[9],
        ColorRole::AnsiBrightGreen => &mut roles.terminal.ansi[10],
        ColorRole::AnsiBrightYellow => &mut roles.terminal.ansi[11],
        ColorRole::AnsiBrightBlue => &mut roles.terminal.ansi[12],
        ColorRole::AnsiBrightMagenta => &mut roles.terminal.ansi[13],
        ColorRole::AnsiBrightCyan => &mut roles.terminal.ansi[14],
        ColorRole::AnsiBrightWhite => &mut roles.terminal.ansi[15],
        // Placed by `set_color`.
        _ => return,
    };
    *place = color;
}

#[cfg(test)]
mod tests {
    use gpui_kit::hsla;

    use super::*;
    use crate::themes::role_color;

    /// UI-5, PL-8: what a plugin colors by role (the decorations of the editor) has the color the theme gives
    /// the role, wherever `apply` put it: each role of a theme with a color of its own comes back.
    #[test]
    fn ui5_pl8_a_role_has_the_color_that_the_theme_gives_it() {
        let all = [
            ColorRole::Background,
            ColorRole::Foreground,
            ColorRole::MutedForeground,
            ColorRole::Border,
            ColorRole::Accent,
            ColorRole::AccentForeground,
            ColorRole::FocusBorder,
            ColorRole::Selection,
            ColorRole::Caret,
            ColorRole::Link,
            ColorRole::PanelBackground,
            ColorRole::PanelForeground,
            ColorRole::TitleBarBackground,
            ColorRole::StatusBarBackground,
            ColorRole::TabBarBackground,
            ColorRole::TabActiveBackground,
            ColorRole::TabActiveForeground,
            ColorRole::RowHoverBackground,
            ColorRole::RowSelectedBackground,
            ColorRole::PopupBackground,
            ColorRole::PopupForeground,
            ColorRole::InputBorder,
            ColorRole::Scrollbar,
            ColorRole::Error,
            ColorRole::Warning,
            ColorRole::Success,
            ColorRole::Info,
            ColorRole::MutedBackground,
            ColorRole::VcsAdded,
            ColorRole::VcsModified,
            ColorRole::VcsDeleted,
            ColorRole::VcsRenamed,
            ColorRole::VcsUntracked,
            ColorRole::VcsIgnored,
            ColorRole::VcsConflicted,
            ColorRole::Graph1,
            ColorRole::Graph2,
            ColorRole::Graph3,
            ColorRole::Graph4,
            ColorRole::Graph5,
            ColorRole::Graph6,
            ColorRole::Graph7,
            ColorRole::Graph8,
            ColorRole::TerminalForeground,
            ColorRole::TerminalBackground,
            ColorRole::TerminalCursor,
            ColorRole::TerminalSelection,
            ColorRole::AnsiBlack,
            ColorRole::AnsiRed,
            ColorRole::AnsiGreen,
            ColorRole::AnsiYellow,
            ColorRole::AnsiBlue,
            ColorRole::AnsiMagenta,
            ColorRole::AnsiCyan,
            ColorRole::AnsiWhite,
            ColorRole::AnsiBrightBlack,
            ColorRole::AnsiBrightRed,
            ColorRole::AnsiBrightGreen,
            ColorRole::AnsiBrightYellow,
            ColorRole::AnsiBrightBlue,
            ColorRole::AnsiBrightMagenta,
            ColorRole::AnsiBrightCyan,
            ColorRole::AnsiBrightWhite,
        ];
        let color = |index: usize| hsla(index as f32 / all.len() as f32, 0.5, 0.5, 1.);
        let mut kit = KitTheme::default();
        let mut own = Vec::new();
        for (index, role) in all.iter().enumerate() {
            if !set_color(&mut kit, *role, color(index)) {
                own.push((*role, color(index)));
            }
        }
        let mut roles = ThemeRoles::of(&kit, false);
        for (role, given) in own {
            set_role(&mut roles, role, given);
        }
        for (index, role) in all.iter().enumerate() {
            assert_eq!(role_color(*role, &kit, &roles), color(index), "{role:?}");
        }
    }
}

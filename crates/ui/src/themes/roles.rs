//! The colors of the roles that the theme of gpui-kit has no place for (stage 3, docs/decisions/0051). They
//! live in `webcyclone-view-api`, so that the native views of the built-in plugins read them without the
//! crates of the core (docs/decisions/0052); the core sets them with the theme (`apply`).

pub use webcyclone_view_api::theme::{TerminalColors, ThemeRoles, VcsColors};

use gpui_kit::{App, Hsla};
use webcyclone_core::api::vcs::FileState;

/// The color of the name of a file or a directory in this state, in the current theme (GIT-1, UI-5).
pub fn vcs_color(state: FileState, cx: &App) -> Hsla {
    let colors = ThemeRoles::global(cx).vcs;
    match state {
        FileState::Added => colors.added,
        FileState::Modified => colors.modified,
        FileState::Deleted => colors.deleted,
        FileState::Renamed => colors.renamed,
        FileState::Untracked => colors.untracked,
        FileState::Ignored => colors.ignored,
        FileState::Conflicted => colors.conflicted,
    }
}

/// The color of a role in the current theme: where `apply` put it (`set_color`, `set_role`). For what plugins
/// color by role, such as the decorations of the editor (PL-8): the core keeps the contrast in both themes.
/// The match is exhaustive on purpose, as the one of `apply`.
pub fn role_color(
    role: webcyclone_core::api::themes::ColorRole,
    kit: &gpui_kit::component::Theme,
    roles: &ThemeRoles,
) -> Hsla {
    use webcyclone_core::api::themes::ColorRole;
    let highlight = &kit.highlight_theme.style;
    match role {
        ColorRole::Background => highlight.editor_background.unwrap_or(kit.background),
        ColorRole::Foreground => highlight.editor_foreground.unwrap_or(kit.foreground),
        ColorRole::MutedForeground => kit.muted_foreground,
        ColorRole::Border => kit.border,
        ColorRole::Accent => kit.primary,
        ColorRole::AccentForeground => kit.primary_foreground,
        ColorRole::FocusBorder => kit.ring,
        ColorRole::Selection => kit.selection,
        ColorRole::Caret => kit.caret,
        ColorRole::Link => kit.link,
        ColorRole::PanelBackground => kit.sidebar,
        ColorRole::PanelForeground => kit.sidebar_foreground,
        ColorRole::TitleBarBackground => kit.title_bar,
        ColorRole::StatusBarBackground => kit.status_bar,
        ColorRole::TabBarBackground => kit.tab_bar,
        ColorRole::TabActiveBackground => kit.tab_active,
        ColorRole::TabActiveForeground => kit.tab_active_foreground,
        ColorRole::RowHoverBackground => kit.list_hover,
        ColorRole::RowSelectedBackground => kit.list_active,
        ColorRole::PopupBackground => kit.popover,
        ColorRole::PopupForeground => kit.popover_foreground,
        ColorRole::InputBorder => kit.input,
        ColorRole::Scrollbar => kit.scrollbar_thumb,
        ColorRole::Error => kit.danger,
        ColorRole::Warning => kit.warning,
        ColorRole::Success => kit.success,
        ColorRole::Info => kit.info,
        ColorRole::MutedBackground => kit.muted,
        ColorRole::VcsAdded => roles.vcs.added,
        ColorRole::VcsModified => roles.vcs.modified,
        ColorRole::VcsDeleted => roles.vcs.deleted,
        ColorRole::VcsRenamed => roles.vcs.renamed,
        ColorRole::VcsUntracked => roles.vcs.untracked,
        ColorRole::VcsIgnored => roles.vcs.ignored,
        ColorRole::VcsConflicted => roles.vcs.conflicted,
        ColorRole::Graph1 => roles.graph[0],
        ColorRole::Graph2 => roles.graph[1],
        ColorRole::Graph3 => roles.graph[2],
        ColorRole::Graph4 => roles.graph[3],
        ColorRole::Graph5 => roles.graph[4],
        ColorRole::Graph6 => roles.graph[5],
        ColorRole::Graph7 => roles.graph[6],
        ColorRole::Graph8 => roles.graph[7],
        ColorRole::TerminalForeground => roles.terminal.foreground,
        ColorRole::TerminalBackground => roles.terminal.background,
        ColorRole::TerminalCursor => roles.terminal.cursor,
        ColorRole::TerminalSelection => roles.terminal.selection,
        ColorRole::AnsiBlack => roles.terminal.ansi[0],
        ColorRole::AnsiRed => roles.terminal.ansi[1],
        ColorRole::AnsiGreen => roles.terminal.ansi[2],
        ColorRole::AnsiYellow => roles.terminal.ansi[3],
        ColorRole::AnsiBlue => roles.terminal.ansi[4],
        ColorRole::AnsiMagenta => roles.terminal.ansi[5],
        ColorRole::AnsiCyan => roles.terminal.ansi[6],
        ColorRole::AnsiWhite => roles.terminal.ansi[7],
        ColorRole::AnsiBrightBlack => roles.terminal.ansi[8],
        ColorRole::AnsiBrightRed => roles.terminal.ansi[9],
        ColorRole::AnsiBrightGreen => roles.terminal.ansi[10],
        ColorRole::AnsiBrightYellow => roles.terminal.ansi[11],
        ColorRole::AnsiBrightBlue => roles.terminal.ansi[12],
        ColorRole::AnsiBrightMagenta => roles.terminal.ansi[13],
        ColorRole::AnsiBrightCyan => roles.terminal.ansi[14],
        ColorRole::AnsiBrightWhite => roles.terminal.ansi[15],
    }
}

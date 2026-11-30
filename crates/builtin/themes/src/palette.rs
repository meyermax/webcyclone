//! The colors of the themes.
//!
//! Both palettes are our own: the neutral colors share one hue and the accent another one (218 and 178
//! degrees in OKLCH), the lightness is chosen for the contrast that
//! `crates/app/tests/builtin/themes.rs` requires. The colors of the version control system, of the graph
//! of the log and of the terminal (stage 3) follow the error, warning, success and info of each palette.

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
    muted_background: u32,
    vcs: Vcs,
    graph: [u32; 8],
    terminal: Terminal,
}

/// The states of files (`vcs.file-state`), on the tree and on the tabs.
pub(crate) struct Vcs {
    added: u32,
    modified: u32,
    deleted: u32,
    renamed: u32,
    untracked: u32,
    ignored: u32,
    conflicted: u32,
}

pub(crate) struct Terminal {
    foreground: u32,
    background: u32,
    cursor: u32,
    selection: u32,
    /// Black, red, green, yellow, blue, magenta, cyan, white, then the bright ones.
    ansi: [u32; 16],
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
            (ColorRole::MutedBackground, self.muted_background),
            (ColorRole::VcsAdded, self.vcs.added),
            (ColorRole::VcsModified, self.vcs.modified),
            (ColorRole::VcsDeleted, self.vcs.deleted),
            (ColorRole::VcsRenamed, self.vcs.renamed),
            (ColorRole::VcsUntracked, self.vcs.untracked),
            (ColorRole::VcsIgnored, self.vcs.ignored),
            (ColorRole::VcsConflicted, self.vcs.conflicted),
            (ColorRole::TerminalForeground, self.terminal.foreground),
            (ColorRole::TerminalBackground, self.terminal.background),
            (ColorRole::TerminalCursor, self.terminal.cursor),
            (ColorRole::TerminalSelection, self.terminal.selection),
        ];
        let graph = [
            ColorRole::Graph1,
            ColorRole::Graph2,
            ColorRole::Graph3,
            ColorRole::Graph4,
            ColorRole::Graph5,
            ColorRole::Graph6,
            ColorRole::Graph7,
            ColorRole::Graph8,
        ]
        .into_iter()
        .zip(self.graph);
        let ansi = [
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
        ]
        .into_iter()
        .zip(self.terminal.ansi);
        let colors = colors.into_iter().chain(graph).chain(ansi);
        let colors = colors.map(|(role, color)| ThemeColor {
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
    muted_background: 0xe4ebed,
    vcs: Vcs {
        added: 0x1f6b33,
        modified: 0x1d5aa3,
        deleted: 0x4f5d62,
        renamed: 0x166a6e,
        untracked: 0x9a3b1c,
        ignored: 0x625b1a,
        conflicted: 0xb0222c,
    },
    graph: [
        0x1f6fb5, 0x2f8a3b, 0xb8541a, 0x8a4fb8, 0x0d817d, 0xb53a6c, 0x7a6a12, 0x5b6770,
    ],
    terminal: Terminal {
        foreground: 0x1a262a,
        background: 0xf8fcfd,
        cursor: 0x045a4d,
        selection: 0xb6e1e2,
        ansi: [
            0x1a262a, 0xb32322, 0x246f36, 0x7f5a0a, 0x2460a8, 0x8e3a9c, 0x0c6f73, 0xd5dde0,
            0x5b6a6f, 0xc8322a, 0x2c7d3f, 0x8f6510, 0x2d6fc0, 0x9e47ad, 0x11797d, 0xf8fcfd,
        ],
    },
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
    muted_background: 0x1c272a,
    vcs: Vcs {
        added: 0x74c987,
        modified: 0x7fb4ec,
        deleted: 0x9aabb0,
        renamed: 0x6cc9c4,
        untracked: 0xe7967a,
        ignored: 0xc4b86a,
        conflicted: 0xf68a8d,
    },
    graph: [
        0x6fb1ea, 0x74c784, 0xe89a5c, 0xb994e6, 0x5fcbc5, 0xe57fa8, 0xd2c25e, 0x9fb0b8,
    ],
    terminal: Terminal {
        foreground: 0xd4dee2,
        background: 0x10191b,
        cursor: 0x64e4ca,
        selection: 0x18494b,
        ansi: [
            0x2a363a, 0xf18079, 0x6fc884, 0xe3b662, 0x7bb1e9, 0xd394e0, 0x63c6c3, 0xccd6d9,
            0x6e7f84, 0xff9c94, 0x8fdca1, 0xf0cb80, 0x9cc6f2, 0xe2b0ec, 0x86d8d5, 0xf3f7f8,
        ],
    },
};

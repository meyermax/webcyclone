//! The colors of the themes.
//!
//! The light palette is our own: the neutral colors share one hue and the accent another one (218 and 178
//! degrees in OKLCH), the lightness is chosen for the contrast that `crates/app/tests/builtin/themes.rs`
//! requires; its colors of the version control system, of the graph of the log and of the terminal (stage 3)
//! follow its error, warning, success and info.
//!
//! The dark palette has the colors of the color scheme of the reference (UI-12, docs/decisions/0139, the
//! source is in NOTICE): the editor scheme, the scheme it inherits from and the theme of the interface. The
//! comments name each color the way the source does; five of them are the nearest step of the same scale that
//! passes the contrast the tests require, marked "instead of". `ui12_the_dark_theme_has_the_colors_of_the_scheme`
//! keeps the palette and the table of the decision together.
//!
//! The palette of high contrast is our own (U58, docs/decisions/0192): white and light colors on black, 7 to 1 for every
//! text and 4.5 to 1 for the borders, the caret and what else is seen but not read (WCAG 2.2, AAA).
//!
//! Two more are our own (U58, UI-109): the gray one is a dark theme that is not almost black, the paper one is a light
//! theme without a shade of color, white where the code is. Both pass the rules of the first two.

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
    // Scheme: TEXT, background.
    background: 0x1e1f22,
    // Theme: gray-120, instead of TEXT, foreground 0xbcbec4 (the words that changed in a difference).
    foreground: 0xc3c5cb,
    // Theme: text-muted = gray-100.
    muted_foreground: 0x9fa2a8,
    // Theme: Borders.color = dialog-border = gray-30.
    border: 0x26282c,
    // Theme: accent-brand-bg = blue-80, the buttons and what is chosen.
    accent: 0x3871e1,
    // Theme: text-over-accent = white.
    accent_foreground: 0xffffff,
    // Theme: focusColor = control-brand-border = blue-80.
    focus_border: 0x3871e1,
    // Parent scheme: SELECTION_BACKGROUND.
    selection: 0x214283,
    // Scheme: CARET_COLOR.
    caret: 0xced0d6,
    // Theme: text-link = blue-100.
    link: 0x71a1fe,
    // Theme: ToolWindow.background = tool-window-bg = gray-10.
    panel_background: 0x191a1c,
    // Theme: foreground = text-default = gray-130.
    panel_foreground: 0xd1d3d9,
    // Theme: MainToolbar.background = main-window-bg = gray-30.
    title_bar_background: 0x26282c,
    // Theme: StatusBar.background = main-window-bg = gray-30.
    status_bar_background: 0x26282c,
    // Theme: EditorTabs.background = editor-bg = gray-10.
    tab_bar_background: 0x191a1c,
    // Theme: EditorTabs.underlinedTabBackground = tab-selected-bg-active = blue-40.
    tab_active_background: 0x233558,
    // Theme: foreground = text-default = gray-130.
    tab_active_foreground: 0xd1d3d9,
    // Theme: List.hoverBackground = selection-bg-hovered = #FFFFFF10 over tool-window-bg.
    row_hover_background: 0x27282a,
    // Theme: blue-40 (= selection-bg-active-muted), instead of selectionBackground = selection-bg-active =
    // blue-50 0x2a4371 (muted text and the states of files on the selected row).
    row_selected_background: 0x233558,
    // Theme: Popup.background = popup-bg = gray-30.
    popup_background: 0x26282c,
    // Theme: foreground = text-default = gray-130.
    popup_foreground: 0xd1d3d9,
    // Theme: Component.borderColor = control-border = gray-50.
    input_border: 0x40434a,
    // Scheme: ScrollBar.Mac.thumbColor #FFFFFF26 over TEXT, background.
    scrollbar: 0x404043,
    // Theme: text-error = red-100.
    error: 0xf57e84,
    // Theme: text-warning = yellow-100.
    warning: 0xd59637,
    // Theme: text-success = green-100.
    success: 0x6db083,
    // Theme: blue-100, the step of text-link, text-error, text-warning and text-success.
    info: 0x71a1fe,
    // Scheme: DIFF_SEPARATORS_BACKGROUND, the folded lines of a difference.
    muted_background: 0x2b2d30,
    // Scheme: FILESTATUS_*.
    vcs: Vcs {
        // FILESTATUS_ADDED.
        added: 0x73bd79,
        // FILESTATUS_MODIFIED.
        modified: 0x70aeff,
        // Theme: gray-100, instead of FILESTATUS_DELETED 0x6f737a (on the panel, the tabs and the rows).
        deleted: 0x9fa2a8,
        // FILESTATUS_RENAMED.
        renamed: 0x70aeff,
        // FILESTATUS_UNKNOWN.
        untracked: 0xe88f89,
        // FILESTATUS_IDEA_FILESTATUS_IGNORED.
        ignored: 0xd69a6b,
        // Theme: red-100, instead of FILESTATUS_IDEA_FILESTATUS_MERGED_WITH_CONFLICTS 0xde6a66 (on the active
        // tab and the rows).
        conflicted: 0xf57e84,
    },
    // The source computes the colors of the graph from an id, and the ones it gives at its saturation and
    // brightness (0.6) do not stand out from the panel: the theme's scales blue, green, orange, purple, teal,
    // red, yellow and gray at the step of its text colors, 100.
    graph: [
        0x71a1fe, 0x6db083, 0xe18c71, 0xa894f6, 0x6aaea6, 0xf57e84, 0xd59637, 0x9fa2a8,
    ],
    terminal: Terminal {
        // Scheme: CONSOLE_NORMAL_OUTPUT.
        foreground: 0xbcbec4,
        // Scheme: CONSOLE_BACKGROUND_KEY.
        background: 0x1e1f22,
        // Scheme: CARET_COLOR.
        cursor: 0xced0d6,
        // Parent scheme: SELECTION_BACKGROUND.
        selection: 0x214283,
        // Parent scheme: BLOCK_TERMINAL_*, the foreground; bright black is gray-80 of the theme instead of
        // BLOCK_TERMINAL_BLACK_BRIGHT 0x4e5157 (what programs dim, 3 to 1 on the background).
        ansi: [
            0x000000, 0xf27481, 0x6bcc62, 0xe0ce70, 0x5594fa, 0xc092fa, 0x47ccbd, 0xced0d6,
            0x73767c, 0xff6b7a, 0x67ff59, 0xffec1a, 0x3399ff, 0xd970ff, 0x40ffe9, 0xffffff,
        ],
    },
};

pub(crate) const HIGH_CONTRAST: Palette = Palette {
    background: 0x000000,
    foreground: 0xffffff,
    muted_foreground: 0xdadada,
    border: 0x8c8c8c,
    accent: 0x66ccff,
    accent_foreground: 0x000000,
    focus_border: 0xffd24d,
    selection: 0x003566,
    caret: 0xffffff,
    link: 0x8fd3ff,
    panel_background: 0x000000,
    panel_foreground: 0xffffff,
    title_bar_background: 0x1a1a1a,
    status_bar_background: 0x1a1a1a,
    tab_bar_background: 0x000000,
    tab_active_background: 0x003566,
    tab_active_foreground: 0xffffff,
    row_hover_background: 0x2b2b2b,
    row_selected_background: 0x003566,
    popup_background: 0x0d0d0d,
    popup_foreground: 0xffffff,
    input_border: 0xbfbfbf,
    scrollbar: 0x9a9a9a,
    error: 0xffb0b0,
    warning: 0xffd27a,
    success: 0x8df09a,
    info: 0x9fd8ff,
    muted_background: 0x262626,
    vcs: Vcs {
        added: 0x8df09a,
        modified: 0x9fd8ff,
        deleted: 0xd2d2d2,
        renamed: 0x8ff0ee,
        untracked: 0xffb8a8,
        ignored: 0xe8d68a,
        conflicted: 0xffb0b0,
    },
    graph: [
        0x7cc4ff, 0x7ee787, 0xffb27a, 0xd2a8ff, 0x76e8e0, 0xff9ec4, 0xf0dc6a, 0xd0d0d0,
    ],
    terminal: Terminal {
        foreground: 0xffffff,
        background: 0x000000,
        cursor: 0xffffff,
        selection: 0x003566,
        ansi: [
            0x000000, 0xff9a9a, 0x7ee787, 0xffe066, 0x8ab8ff, 0xe3b0ff, 0x76e8e0, 0xe6e6e6,
            0xa6a6a6, 0xffb8b8, 0xa6f5ae, 0xfff099, 0xb0d0ff, 0xf0ccff, 0xa4f5f0, 0xffffff,
        ],
    },
};

pub(crate) const GRAY: Palette = Palette {
    background: 0x2b2b2b,
    foreground: 0xd6dce4,
    muted_foreground: 0xb2b6bb,
    border: 0x3f4244,
    accent: 0x3b77c6,
    accent_foreground: 0xffffff,
    focus_border: 0x5796d8,
    selection: 0x214283,
    caret: 0xd0d0d0,
    link: 0x7ab0f0,
    panel_background: 0x292b2d,
    panel_foreground: 0xd2d4d6,
    title_bar_background: 0x242628,
    status_bar_background: 0x242628,
    tab_bar_background: 0x292b2d,
    tab_active_background: 0x2c4660,
    tab_active_foreground: 0xe2e4e6,
    row_hover_background: 0x3b3e41,
    row_selected_background: 0x2c435c,
    popup_background: 0x2b2d2f,
    popup_foreground: 0xd2d4d6,
    input_border: 0x5c6063,
    scrollbar: 0x5e6265,
    error: 0xff9a94,
    warning: 0xe5b45a,
    success: 0x86c48a,
    info: 0x8ab8f0,
    muted_background: 0x343638,
    vcs: Vcs {
        added: 0x8cc98a,
        modified: 0x8bbcf5,
        deleted: 0xb8bcc0,
        renamed: 0x74c6c2,
        untracked: 0xf0a58e,
        ignored: 0xd0bc64,
        conflicted: 0xffa09a,
    },
    graph: [
        0x7ab0f0, 0x86c48a, 0xe59a6c, 0xb9a0ec, 0x70bdb6, 0xf08aa8, 0xd8b04a, 0xaeb2b7,
    ],
    terminal: Terminal {
        foreground: 0xc4c8cc,
        background: 0x2b2b2b,
        cursor: 0xd0d0d0,
        selection: 0x214283,
        ansi: [
            0x000000, 0xff8078, 0x86c46c, 0xd6b24a, 0x7aa8f0, 0xc89ae0, 0x5cc0c0, 0xc4c8cc,
            0x85898d, 0xffa09a, 0xa2dc8a, 0xf0d060, 0x9cc2ff, 0xdcb4f2, 0x7cdcdc, 0xffffff,
        ],
    },
};

pub(crate) const PAPER: Palette = Palette {
    background: 0xffffff,
    foreground: 0x1c1d20,
    muted_foreground: 0x55585f,
    border: 0xdcdee3,
    accent: 0x2f62c8,
    accent_foreground: 0xffffff,
    focus_border: 0x4a7de0,
    selection: 0xb9d3fb,
    caret: 0x1c1d20,
    link: 0x2257b8,
    panel_background: 0xf5f6f8,
    panel_foreground: 0x26282c,
    title_bar_background: 0xf0f1f4,
    status_bar_background: 0xf0f1f4,
    tab_bar_background: 0xf5f6f8,
    tab_active_background: 0xffffff,
    tab_active_foreground: 0x141518,
    row_hover_background: 0xe8eaee,
    row_selected_background: 0xd3e0f8,
    popup_background: 0xffffff,
    popup_foreground: 0x26282c,
    input_border: 0xb4b8c0,
    scrollbar: 0x8a8e96,
    error: 0xb3261e,
    warning: 0x84540a,
    success: 0x22692f,
    info: 0x2257b8,
    muted_background: 0xeceef1,
    vcs: Vcs {
        added: 0x1f6b2d,
        modified: 0x2355ae,
        deleted: 0x545860,
        renamed: 0x146468,
        untracked: 0x94391a,
        ignored: 0x5e5714,
        conflicted: 0xa82420,
    },
    graph: [
        0x2f66c8, 0x2a8240, 0xb35418, 0x7f4fc0, 0x127a7a, 0xb83a6a, 0x7a6812, 0x5c616a,
    ],
    terminal: Terminal {
        foreground: 0x1c1d20,
        background: 0xffffff,
        cursor: 0x1c1d20,
        selection: 0xb9d3fb,
        ansi: [
            0x1c1d20, 0xb3261e, 0x22692f, 0x7c5a06, 0x2257b8, 0x8a36a0, 0x0c6a70, 0xd6d8dd,
            0x666a72, 0xc8382e, 0x2a7a3a, 0x8c6208, 0x2f68cc, 0x9c46b2, 0x10767c, 0xffffff,
        ],
    },
};

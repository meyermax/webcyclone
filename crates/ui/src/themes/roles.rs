//! The colors of the roles that the theme of gpui-kit has no place for (stage 3, docs/decisions/0051): the
//! states of files in the version control system, the lines of the graph of the log, the terminal. What
//! draws them, such as the tree, the tabs and the native views of the built-in plugins, reads them here.

use gpui_kit::{App, Global, Hsla, Rgba, component::Theme as KitTheme};
use webcyclone_core::api::vcs::FileState;

/// The colors for the current theme: a global of the application, set together with the theme of
/// gpui-kit.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeRoles {
    pub vcs: VcsColors,
    /// The lines of the graph of the log, one for each branch, round.
    pub graph: [Hsla; 8],
    pub terminal: TerminalColors,
}

/// A file by its state (`vcs.file-state`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VcsColors {
    pub added: Hsla,
    pub modified: Hsla,
    pub deleted: Hsla,
    pub renamed: Hsla,
    pub untracked: Hsla,
    pub ignored: Hsla,
    pub conflicted: Hsla,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerminalColors {
    pub foreground: Hsla,
    pub background: Hsla,
    pub cursor: Hsla,
    pub selection: Hsla,
    /// The colors that programs name by number, 0 to 15.
    pub ansi: [Hsla; 16],
}

impl Global for ThemeRoles {}

impl VcsColors {
    /// The color of a file in this state (`vcs.file-state`).
    pub fn of(&self, state: FileState) -> Hsla {
        match state {
            FileState::Added => self.added,
            FileState::Modified => self.modified,
            FileState::Deleted => self.deleted,
            FileState::Renamed => self.renamed,
            FileState::Untracked => self.untracked,
            FileState::Ignored => self.ignored,
            FileState::Conflicted => self.conflicted,
        }
    }
}

/// The color of the name of a file or a directory in this state, in the current theme (GIT-1, UI-5).
pub fn vcs_color(state: FileState, cx: &App) -> Hsla {
    ThemeRoles::global(cx).vcs.of(state)
}

impl ThemeRoles {
    /// What a theme without these roles has: the colors of other roles of the same theme where the contract
    /// says so (`themes.wit`), the colors of the core for its appearance otherwise.
    pub(super) fn of(kit: &KitTheme, is_dark: bool) -> Self {
        let palette = match is_dark {
            true => &DARK,
            false => &LIGHT,
        };
        Self {
            vcs: VcsColors {
                added: kit.success,
                modified: kit.info,
                deleted: kit.muted_foreground,
                renamed: kit.info,
                untracked: kit.danger,
                ignored: kit.warning,
                conflicted: kit.danger,
            },
            graph: palette.graph.map(hsla),
            terminal: TerminalColors {
                foreground: kit.foreground,
                background: kit.background,
                cursor: kit.caret,
                selection: kit.selection,
                ansi: palette.ansi.map(hsla),
            },
        }
    }

    /// The current ones; before any theme, the ones of the standard look.
    pub fn global(cx: &App) -> Self {
        match cx.try_global::<Self>() {
            Some(roles) => roles.clone(),
            None => Self::of(KitTheme::global(cx), false),
        }
    }
}

/// The colors of the core for an appearance, `0xrrggbb`.
struct Palette {
    graph: [u32; 8],
    ansi: [u32; 16],
}

/// Our own: lines that tell branches apart on the light panel, and the 16 colors of a terminal on the
/// light background (`crates/app/tests/builtin/themes.rs` checks the contrast of the built-in themes,
/// which have the same).
const LIGHT: Palette = Palette {
    graph: [
        0x1f6fb5, 0x2f8a3b, 0xb8541a, 0x8a4fb8, 0x0d817d, 0xb53a6c, 0x7a6a12, 0x5b6770,
    ],
    ansi: [
        0x1a262a, 0xb32322, 0x246f36, 0x7f5a0a, 0x2460a8, 0x8e3a9c, 0x0c6f73, 0xd5dde0, 0x5b6a6f,
        0xc8322a, 0x2c7d3f, 0x8f6510, 0x2d6fc0, 0x9e47ad, 0x11797d, 0xf8fcfd,
    ],
};

const DARK: Palette = Palette {
    graph: [
        0x6fb1ea, 0x74c784, 0xe89a5c, 0xb994e6, 0x5fcbc5, 0xe57fa8, 0xd2c25e, 0x9fb0b8,
    ],
    ansi: [
        0x2a363a, 0xf18079, 0x6fc884, 0xe3b662, 0x7bb1e9, 0xd394e0, 0x63c6c3, 0xccd6d9, 0x6e7f84,
        0xff9c94, 0x8fdca1, 0xf0cb80, 0x9cc6f2, 0xe2b0ec, 0x86d8d5, 0xf3f7f8,
    ],
};

fn hsla(color: u32) -> Hsla {
    let channel = |shift: u32| ((color >> shift) & 0xff) as f32 / 255.;
    Hsla::from(Rgba {
        r: channel(16),
        g: channel(8),
        b: channel(0),
        a: 1.,
    })
}

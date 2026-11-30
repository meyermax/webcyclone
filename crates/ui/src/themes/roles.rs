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

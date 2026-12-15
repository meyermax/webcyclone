//! The colors of the files and the directories of version control in the trees of the window of a project
//! (GIT-1, UI-5): a node that names its file (`tree-node.path`) in any tool window has the color of its status,
//! in the roles of the theme `vcs-*`. The statuses are the ones the provider gave the core last
//! (`webcyclone_core::VcsStore`); looking one up is a few lookups of a map, whatever their number.

use std::sync::Arc;

use gpui_kit::{AnyWindowHandle, App, AppContext as _, SharedString, Window};
use rust_i18n::t;
use webcyclone_core::{Statuses, VcsStore, VcsUpdate, api::vcs::FileState};

use crate::per_window;

/// The store of the project of a window.
struct Shown(VcsStore);

/// The trees of the window show the statuses of `store` from now on, and the window is drawn again when
/// they change or the provider comes or goes. The editor tabs read the same store themselves.
pub fn show_file_statuses(window: AnyWindowHandle, store: VcsStore, cx: &mut App) {
    let mut updates = store.subscribe();
    per_window::insert(window.window_id(), Shown(store), cx);
    cx.spawn(async move |cx| {
        while let Some(updates) = updates.next().await {
            let seen = updates
                .iter()
                .any(|update| matches!(update, VcsUpdate::Statuses | VcsUpdate::Provider));
            if seen
                && cx
                    .update_window(window, |_, window, _| window.refresh())
                    .is_err()
            {
                return; // the window is closed
            }
        }
    })
    .detach();
}

/// The statuses that the trees of this window show; none without a store.
pub(crate) fn of_window(window: &Window, cx: &App) -> Option<Arc<Statuses>> {
    let shown = per_window::get::<Shown>(window.window_handle().window_id(), cx)?;
    Some(shown.0.statuses())
}

/// The state of a node's path.
pub(crate) fn state(statuses: Option<&Statuses>, path: Option<&str>) -> Option<FileState> {
    statuses?.of(path?)
}

/// What a state is called, for the readers of the screen.
pub(crate) fn name(state: FileState) -> SharedString {
    let name = match state {
        FileState::Added => t!("vcs.added"),
        FileState::Modified => t!("vcs.modified"),
        FileState::Deleted => t!("vcs.deleted"),
        FileState::Renamed => t!("vcs.renamed"),
        FileState::Untracked => t!("vcs.untracked"),
        FileState::Ignored => t!("vcs.ignored"),
        FileState::Conflicted => t!("vcs.conflicted"),
    };
    name.into_owned().into()
}

/// A row of a tree or a list that stands for what is not of the project itself (UI-19, docs/decisions/0143). As the
/// reference colors the files that are not of the project — the ones it excludes and the libraries — the row has a
/// background of its own across the window, under the plate of a selected row and of the row under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outside {
    /// A directory that version control ignores, or what is in one: known as the color of the name is (`vcs`).
    Ignored,
    /// What is in a library: below a directory `node_modules`.
    Library,
    /// A directory `node_modules`: it says so after its name, as the reference does.
    LibraryRoot,
}

/// The directory of the libraries of a project of JavaScript and TypeScript.
pub const LIBRARIES: &str = "node_modules";

/// How much of the yellow of the theme (`warning`) the background of a row outside of the project has over a tool
/// window: as the reference, which gives these files its yellow, faint; seen apart from the window, from the plate of
/// the row under the pointer and from the one of a selected row in both themes (a test of the themes checks it).
pub const OUTSIDE_OPACITY: f32 = 0.09;

/// What a node that names its path is: a directory (`is_directory`) or a file. Without a path, none.
pub(crate) fn outside(
    statuses: Option<&Statuses>,
    path: Option<&str>,
    is_directory: bool,
) -> Option<Outside> {
    outside_by(path, is_directory, |path| statuses?.of(path))
}

/// [`outside`] with the state of a path from `state_of`.
fn outside_by(
    path: Option<&str>,
    is_directory: bool,
    state_of: impl Fn(&str) -> Option<FileState>,
) -> Option<Outside> {
    let path = path.filter(|path| !path.is_empty())?;
    let mut names = path.split('/');
    if let Some(last) = names.next_back() {
        if names.any(|name| name == LIBRARIES) {
            return Some(Outside::Library);
        }
        if last == LIBRARIES {
            return Some(if is_directory {
                Outside::LibraryRoot
            } else {
                Outside::Library
            });
        }
    }
    let own = is_directory && state_of(path) == Some(FileState::Ignored);
    let parent = path.rsplit_once('/').map(|(parent, _)| parent);
    let inside = parent.is_some_and(|parent| state_of(parent) == Some(FileState::Ignored));
    (own || inside).then_some(Outside::Ignored)
}

/// The role of the themes whose color, faint, is the background of a row outside of the project: the yellow of the
/// theme, as the reference gives these files its yellow. The themes have no role of their own for it
/// (docs/decisions/0143, a question to the owner).
pub const OUTSIDE_ROLE: webcyclone_core::api::themes::ColorRole =
    webcyclone_core::api::themes::ColorRole::Warning;

/// The background of a row outside of the project: [`OUTSIDE_ROLE`] at [`OUTSIDE_OPACITY`].
pub fn outside_background(cx: &App) -> gpui_kit::Hsla {
    use gpui_kit::component::ActiveTheme as _;
    let roles = crate::ThemeRoles::global(cx);
    crate::role_color(OUTSIDE_ROLE, cx.theme(), &roles).opacity(OUTSIDE_OPACITY)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use webcyclone_core::api::vcs::FileState;

    use super::{Outside, outside_by};

    /// UI-19: a directory that version control ignores and what is in it — whatever the depth: the state of a
    /// directory is the one of the nearest one above it that has one, as the color of the name — and a library,
    /// `node_modules` at any depth and what is in it, are not of the project; an ignored file in a directory that is
    /// not ignored is (the reference colors what it does not take as the files of the project); a node without a
    /// path and the root are not.
    #[test]
    fn ui19_what_version_control_ignores_and_the_libraries_are_outside_of_the_project() {
        let states = HashMap::from([
            ("dist", FileState::Ignored),
            ("dist/a.js", FileState::Ignored),
            ("dist/deep", FileState::Ignored),
            ("dist/deep/b.js", FileState::Ignored),
            (".env", FileState::Ignored),
            ("src", FileState::Modified),
            ("src/new.ts", FileState::Untracked),
        ]);
        let state_of = |path: &str| states.get(path).copied();
        let cases: [(Option<&str>, bool, Option<Outside>); 16] = [
            (Some("dist"), true, Some(Outside::Ignored)),
            (Some("dist/a.js"), false, Some(Outside::Ignored)),
            (Some("dist/deep"), true, Some(Outside::Ignored)),
            (Some("dist/deep/b.js"), false, Some(Outside::Ignored)),
            (Some(".env"), false, None),
            (Some("src"), true, None),
            (Some("src/new.ts"), false, None),
            (Some("src/main.ts"), false, None),
            (Some("node_modules"), true, Some(Outside::LibraryRoot)),
            (Some("node_modules"), false, Some(Outside::Library)),
            (Some("node_modules/react"), true, Some(Outside::Library)),
            (
                Some("node_modules/react/index.js"),
                false,
                Some(Outside::Library),
            ),
            (Some("web/node_modules"), true, Some(Outside::LibraryRoot)),
            (
                Some("web/node_modules/a/b.js"),
                false,
                Some(Outside::Library),
            ),
            (Some(""), true, None),
            (None, true, None),
        ];
        for (path, is_directory, expected) in cases {
            assert_eq!(
                outside_by(path, is_directory, state_of),
                expected,
                "{path:?}"
            );
        }
        // Without statuses: the libraries only.
        assert_eq!(outside_by(Some("dist"), true, |_| None), None);
        assert_eq!(
            outside_by(Some("node_modules"), true, |_| None),
            Some(Outside::LibraryRoot)
        );
    }
}

//! The colors of the files and the directories of version control in the trees of the tool windows (GIT-1, UI-5): a
//! node that names its file (`tree-node.path`) has the color of its status, in the roles of the theme `vcs-*`; what is
//! not of the project itself — an ignored directory, the libraries — has a background of its own (UI-19). The statuses
//! are the ones the provider gave the core last (`webcyclone_core::VcsStore`): a few lookups of a map for a row,
//! whatever their number. The same as `crates/ui/src/file_statuses.rs` of `main` for the trees; the editor tabs are R3's.

use rune::Color;
use rust_i18n::t;
use webcyclone_core::{
    Statuses,
    api::{themes::ColorRole, vcs::FileState},
};
use webcyclone_view_api::Look;

/// A row of a tree that stands for what is not of the project itself (UI-19, docs/decisions/0143).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outside {
    /// A directory that version control ignores, or what is in one.
    Ignored,
    /// What the person leaves out of the search (U36).
    Excluded,
    /// What is in a library: below a directory `node_modules`.
    Library,
    /// A directory `node_modules`: it says so after its name, as the reference does.
    LibraryRoot,
}

/// The directory of the libraries of a project of JavaScript and TypeScript.
const LIBRARIES: &str = "node_modules";

/// How much of the yellow of the theme (`warning`) the background of a row outside of the project has.
const OUTSIDE_OPACITY: f32 = 0.09;

/// The state of a node's path.
pub(crate) fn state(statuses: Option<&Statuses>, path: Option<&str>) -> Option<FileState> {
    statuses?.of(path?)
}

/// The color of the name of a file in a state (`vcs-*` roles of the theme).
pub(crate) fn color(state: FileState, look: &Look) -> Color {
    look.color(match state {
        FileState::Added => ColorRole::VcsAdded,
        FileState::Modified => ColorRole::VcsModified,
        FileState::Deleted => ColorRole::VcsDeleted,
        FileState::Renamed => ColorRole::VcsRenamed,
        FileState::Untracked => ColorRole::VcsUntracked,
        FileState::Ignored => ColorRole::VcsIgnored,
        FileState::Conflicted => ColorRole::VcsConflicted,
    })
}

/// What a state is called, for the readers of the screen.
pub(crate) fn name(state: FileState) -> String {
    let name = match state {
        FileState::Added => t!("tool_windows.vcs.added"),
        FileState::Modified => t!("tool_windows.vcs.modified"),
        FileState::Deleted => t!("tool_windows.vcs.deleted"),
        FileState::Renamed => t!("tool_windows.vcs.renamed"),
        FileState::Untracked => t!("tool_windows.vcs.untracked"),
        FileState::Ignored => t!("tool_windows.vcs.ignored"),
        FileState::Conflicted => t!("tool_windows.vcs.conflicted"),
    };
    name.into_owned()
}

/// What a node that names its path is: a directory (`is_directory`) or a file. Without a path, none.
pub(crate) fn outside(
    statuses: Option<&Statuses>,
    path: Option<&str>,
    is_directory: bool,
) -> Option<Outside> {
    outside_by(path, is_directory, |path| statuses?.of(path))
}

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

/// The background of a row outside of the project: the yellow of the theme, faint.
pub(crate) fn outside_background(look: &Look) -> Color {
    look.color(ColorRole::Warning).alpha(OUTSIDE_OPACITY)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    /// RU-4, UI-19: a directory of libraries, what is in it and what an ignored directory holds are outside of the
    /// project; the files of the project are not.
    #[test]
    fn ru4_ui19_what_is_not_of_the_project_is_found_by_its_path() {
        let states = HashMap::from([("dist", FileState::Ignored)]);
        let state_of = |path: &str| states.get(path).copied();
        let outside = |path: &str, is_directory| outside_by(Some(path), is_directory, state_of);
        assert_eq!(outside("node_modules", true), Some(Outside::LibraryRoot));
        assert_eq!(
            outside("node_modules/a/b.js", false),
            Some(Outside::Library)
        );
        assert_eq!(outside("dist", true), Some(Outside::Ignored));
        assert_eq!(outside("dist/a.js", false), Some(Outside::Ignored));
        assert_eq!(outside("src/a.ts", false), None);
        assert_eq!(
            outside_by(Some(""), true, state_of),
            None,
            "the root is the project"
        );
    }
}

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

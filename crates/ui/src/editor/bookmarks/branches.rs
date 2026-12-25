//! A set of bookmarks for each branch of git (N54, NV-96, docs/decisions/0186), while the setting is on: when the branch
//! changes, its bookmarks come back, and the ones of the branch before it wait for it. A branch that has none yet goes on
//! with the ones that are there.
//!
//! The set that is shown stays where it was without the setting ([`kept::KEY`]); the store has the name of its branch and
//! the sets of the other ones beside it. While no branch is checked out — a rebase, a commit — nothing changes.

use std::{collections::BTreeSet, time::Instant};

use webcyclone_core::{
    VcsUpdate,
    api::{
        errors::ApiError,
        storage::{Storage, Store},
    },
};

use super::{
    kept::{self, Kept},
    model::Bookmarks,
    newer,
};
use crate::{
    bell::{Bell, Inbox, forward},
    project::Project,
    projects,
    switcher::branch::{self, Branch},
};

/// The setting.
pub const BY_BRANCH: &str = "bookmarks.by-branch";
/// The key of the name of the branch whose bookmarks are shown.
const SHOWN: &str = "branch";
/// What the keys of the sets of the other branches begin with.
const OF_A_BRANCH: &str = "bookmarks@";

/// What the window knows of the branches.
#[derive(Default)]
pub struct Branches {
    is_on: Option<bool>,
    /// The news of version control: a switch of the branch is among them.
    news: Option<Inbox<BTreeSet<VcsUpdate>>>,
    /// The branch, as a thread reads it; `None` in it: none is checked out.
    asked: Option<async_channel::Receiver<Option<String>>>,
}

/// The start of a frame, once the bookmarks of the last run are there.
pub(super) fn poll(
    own: &mut Branches,
    project: &Project,
    bell: &Bell,
    bookmarks: &mut Bookmarks,
    is_on: bool,
) -> Result<(), ApiError> {
    let storage = &*project.bookmarks.host.storage;
    let was_on = own.is_on.replace(is_on);
    if !is_on {
        if was_on != Some(false) {
            (own.news, own.asked) = (None, None);
            // From now on the bookmarks are of no branch.
            if storage.get(Store::Project, SHOWN.into())?.is_some() {
                storage.set(Store::Project, SHOWN.into(), None)?;
            }
        }
        return Ok(());
    }
    let is_new = own.news.is_none();
    let news = own.news.get_or_insert_with(|| {
        let updates = project.services.vcs.subscribe();
        forward(&*project.runtime, bell, updates, |updates| {
            Box::pin(updates.next())
        })
    });
    if !news.drain().is_empty() || is_new {
        own.asked = Some(ask(project, bell));
    }
    let answer = own.asked.as_ref().and_then(|asked| asked.try_recv().ok());
    if answer.is_some() {
        own.asked = None;
    }
    match answer.flatten() {
        Some(branch) => switched(storage, bookmarks, &branch, Instant::now()),
        None => Ok(()),
    }
}

/// Reads which branch is checked out, on a thread of its own.
fn ask(project: &Project, bell: &Bell) -> async_channel::Receiver<Option<String>> {
    let (sender, answer) = async_channel::bounded(1);
    let (root, bell) = (project.paths.root().to_owned(), bell.clone());
    projects::aside(move || {
        let name = match branch::read(&root) {
            Some(Branch::Named(name)) => Some(name),
            Some(Branch::Detached(_)) | None => None,
        };
        let _ = sender.try_send(name);
        bell.ring();
    });
    answer
}

/// This branch is checked out.
fn switched(
    storage: &dyn Storage,
    bookmarks: &mut Bookmarks,
    branch: &str,
    now: Instant,
) -> Result<(), ApiError> {
    let shown = storage.get(Store::Project, SHOWN.into())?;
    if shown.as_deref() == Some(branch) {
        return Ok(());
    }
    storage.set(Store::Project, SHOWN.into(), Some(branch.to_owned()))?;
    let Some(before) = shown else {
        return Ok(());
    };
    let of = |branch: &str| format!("{OF_A_BRANCH}{branch}");
    let own = kept::written(&bookmarks.before_the_switch(now));
    storage.set(Store::Project, of(&before), Some(own))?;
    bookmarks.is_switched();
    let others = storage.get(Store::Project, of(branch))?;
    match kept::read(others.as_deref()) {
        Kept::Read(others) => bookmarks.switched_to(others),
        Kept::Nothing => {}
        Kept::Newer => return Err(newer()),
    }
    Ok(())
}

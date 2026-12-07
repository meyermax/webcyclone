//! The one place that decides whether the code of a plugin may be loaded, and with what it was granted (PL-14,
//! PL-15, docs/decisions/0068, 0076, 0078).
//!
//! The product decides by what a person answered ([`Answers`]): the file of the answers in the data directory,
//! read once by the first decision and changed by each answer. A plugin that a person was never asked about is
//! not loaded until they answer; one that asks for more than it was allowed runs with what it was allowed, and a
//! call that needs the new ones ends with `permissions.not-granted`; asking for less is no question; a refused
//! request is not asked again until it changes. Editing `plugin.toml` gives nothing.

use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use webcyclone_core::{
    AGENT_MARKS_FILE, AgentMark, AgentMarksFile, Grant, GrantPlace, GrantsFile, Permission,
    PermissionAnswer,
    api::{
        errors::ApiError,
        manifest::{Manifest, Permissions},
    },
    decide_permissions,
};

use crate::lock;

/// Whether a plugin may be registered and loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// With what a person granted, which may be less than it asks for. Nothing to ask.
    Load(Permissions),
    /// A person is asked (PL-15). Meanwhile the plugin runs with what it was granted, or, asked about for the
    /// first time, nothing of it is registered or run.
    Ask(Asking),
}

/// What a person is asked about a plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asking {
    /// Everything its manifest asks for.
    pub requested: Permissions,
    /// Of it, what a person has not allowed yet.
    pub new: BTreeSet<Permission>,
    /// What it runs with until the answer; `None`: a person never answered for it, and it is not loaded.
    pub meanwhile: Option<Permissions>,
}

/// Asked before a plugin is registered, again when its manifest changes and when the answers do. Answers at
/// once from memory, after a first reading on the task of the project (AR-4).
pub trait LoadDecision: Send + Sync + 'static {
    /// `place`: where the answers for the plugin are kept — a plugin of a project is asked about per project.
    fn decide(&self, manifest: &Manifest, place: &GrantPlace) -> Decision;

    /// A signal each time the answers change: the plugins are decided again.
    fn subscribe(&self) -> Option<async_channel::Receiver<()>> {
        None
    }

    /// Why the answers could not be read, once: the user is told.
    fn problem(&self) -> Option<ApiError> {
        None
    }
}

/// For tests whose subject is not the permissions: a plugin gets what it asks for, as if a person had allowed it.
pub struct GrantAsked;

impl LoadDecision for GrantAsked {
    fn decide(&self, manifest: &Manifest, _: &GrantPlace) -> Decision {
        Decision::Load(manifest.permissions.clone().unwrap_or_default())
    }
}

/// What a person answered for the third-party plugins of the process: the product's decision. A clone is the
/// same.
#[derive(Clone)]
pub struct Answers(Arc<AnswersState>);

struct AnswersState {
    /// `<data directory>/plugin-permissions.toml`; none without the files of the user — then the answers hold
    /// until the application quits.
    file: Option<GrantsFile>,
    known: Mutex<Known>,
    subscribers: Mutex<Vec<async_channel::Sender<()>>>,
    /// Who wants to know that a person turned a plugin off or on (docs/decisions/0081).
    switched: Mutex<Vec<async_channel::Sender<()>>>,
    /// What agents did to the plugins, next to the answers (docs/decisions/0102).
    marks_file: Option<AgentMarksFile>,
    /// `None` until the file is read.
    marks: Mutex<Option<Vec<AgentMark>>>,
}

#[derive(Default)]
struct Known {
    /// `None` until the file is read.
    grants: Option<Vec<Grant>>,
    /// Why the file could not be read: nothing in it is granted, and it is not written over.
    broken: Option<ApiError>,
    /// Whether `broken` was told.
    told: bool,
}

impl Answers {
    /// The answers kept in `file`; nothing is read until the first decision.
    pub fn new(file: Option<PathBuf>) -> Self {
        let marks_file = file
            .as_ref()
            .map(|file| AgentMarksFile::new(file.with_file_name(AGENT_MARKS_FILE)));
        Self(Arc::new(AnswersState {
            file: file.map(GrantsFile::new),
            known: Mutex::default(),
            subscribers: Mutex::default(),
            switched: Mutex::default(),
            marks_file,
            marks: Mutex::default(),
        }))
    }

    /// What agents did to the plugin `id` in `place`, read from the file the first time: on a task that may wait for
    /// the disk; then from memory.
    pub fn agent_mark(&self, id: &str, place: &GrantPlace) -> Option<AgentMark> {
        let mut marks = lock(&self.0.marks);
        let marks = marks.get_or_insert_with(|| {
            self.0
                .marks_file
                .as_ref()
                .map(AgentMarksFile::read)
                .unwrap_or_default()
        });
        marks
            .iter()
            .find(|mark| mark.id == id && mark.place == *place)
            .cloned()
    }

    /// An agent of the control API made the plugin (`plugins.create`): the questions about its permissions say so
    /// (PL-15, AG-5, docs/decisions/0102). Writes the file: not on the thread that draws. Holds in this run also when
    /// the file is not written.
    pub fn note_created_by_agent(&self, id: &str, place: &GrantPlace) -> Result<(), ApiError> {
        self.mark(id, place, |mark| mark.created = true)
    }

    fn mark(
        &self,
        id: &str,
        place: &GrantPlace,
        change: impl Fn(&mut AgentMark),
    ) -> Result<(), ApiError> {
        self.agent_mark(id, place);
        let written = match &self.0.marks_file {
            Some(file) => file.change(id, place, &change).map(Some),
            None => Ok(None),
        };
        let mut held = lock(&self.0.marks);
        let marks = held.get_or_insert_with(Vec::new);
        match &written {
            // What another process wrote comes with it.
            Ok(Some(all)) => marks.clone_from(all),
            _ => {
                let index = marks
                    .iter()
                    .position(|mark| mark.id == id && mark.place == *place);
                let mut mark = match index {
                    Some(index) => marks.remove(index),
                    None => AgentMark::new(id, place.clone()),
                };
                change(&mut mark);
                marks.push(mark);
            }
        }
        drop(held);
        notify(&self.0.subscribers);
        written.map(|_| ())
    }

    /// The answers, read from the file the first time: on a task that may wait for the disk.
    fn grants(&self) -> Vec<Grant> {
        let mut known = lock(&self.0.known);
        if known.grants.is_none() {
            let read = self
                .0
                .file
                .as_ref()
                .map_or(Ok(Vec::new()), GrantsFile::read);
            let (grants, broken) = match read {
                Ok(grants) => (grants, None),
                Err(error) => (Vec::new(), Some(error)),
            };
            known.grants = Some(grants);
            known.broken = broken;
        }
        known.grants.clone().unwrap_or_default()
    }

    /// The answer kept for a plugin in a place.
    pub fn grant(&self, id: &str, place: &GrantPlace) -> Option<Grant> {
        let grants = self.grants();
        grants
            .into_iter()
            .find(|grant| grant.id == id && grant.place == *place)
    }

    /// A person allowed what the plugin asks for (PL-15). Writes the file: not on the thread that draws. The
    /// answer holds in this run also when the file is not written; the error says why it is not.
    pub fn allow(
        &self,
        id: &str,
        place: &GrantPlace,
        requested: &Permissions,
    ) -> Result<(), ApiError> {
        self.answered(id, place);
        self.change(id, place, |grant| grant.allow(requested))
    }

    /// A person said no to this request: it is not asked again until it changes.
    pub fn refuse(
        &self,
        id: &str,
        place: &GrantPlace,
        requested: &Permissions,
    ) -> Result<(), ApiError> {
        self.answered(id, place);
        self.change(id, place, |grant| grant.refuse(requested))
    }

    /// A person took back everything the plugin was allowed: from its next call on it may do nothing, and it is
    /// not asked again for this request.
    pub fn revoke(
        &self,
        id: &str,
        place: &GrantPlace,
        requested: &Permissions,
    ) -> Result<(), ApiError> {
        self.answered(id, place);
        self.change(id, place, |grant| grant.revoke(requested))
    }

    /// An agent of the control API changed the code of the plugin — created it, committed its files, rolled them back
    /// to its own (part 2 of finding 1 of review A, docs/decisions/0102): the clipboard and the secrets the person
    /// allowed it are taken back until they answer again, and the question says that an agent changed its code. A
    /// plugin whose code only the person changed keeps what it was allowed. Writes the files: not on the thread that
    /// draws.
    pub fn code_changed_by_agent(&self, id: &str, place: &GrantPlace) -> Result<(), ApiError> {
        let marked = self.mark(id, place, |mark| mark.code_changed = true);
        // The file of the answers is written only when there is something to take back.
        let reads_yours = self.grant(id, place).is_some_and(|grant| {
            grant.granted.iter().any(|permission| {
                matches!(
                    permission,
                    Permission::ReadClipboard | Permission::WriteClipboard | Permission::Secrets
                )
            })
        });
        if reads_yours {
            self.change(id, place, Grant::forget_for_agent)?;
        }
        marked
    }

    /// The person answered for the plugin: what an agent did to its code is said no more.
    fn answered(&self, id: &str, place: &GrantPlace) {
        let changed = self
            .agent_mark(id, place)
            .is_some_and(|mark| mark.code_changed);
        if changed {
            let _ = self.mark(id, place, |mark| mark.code_changed = false);
        }
    }

    /// A person wants to be asked again about a request they refused.
    pub fn ask_again(&self, id: &str, place: &GrantPlace) -> Result<(), ApiError> {
        self.change(id, place, Grant::ask_again)
    }

    /// Whether a person turned the plugin off (PL-18, docs/decisions/0081): it is not registered or run. Kept with
    /// the answers about permissions: a choice of a person, which neither the folder of the plugin nor the
    /// settings that an agent edits have. Reads the file the first time: on a task that may wait for the disk.
    pub fn is_disabled(&self, id: &str, place: &GrantPlace) -> bool {
        self.grant(id, place).is_some_and(|grant| grant.disabled)
    }

    /// A person turned the plugin off or on, in every project where it is from `place`. Writes the file: not on
    /// the thread that draws. Holds in this run also when the file is not written; the error says why.
    pub fn set_enabled(&self, id: &str, place: &GrantPlace, enabled: bool) -> Result<(), ApiError> {
        let written = self.write(id, place, |grant| grant.disabled = !enabled);
        notify(&self.0.switched);
        written
    }

    /// A signal each time a person turns a plugin off or on.
    pub fn subscribe_switched(&self) -> async_channel::Receiver<()> {
        let (sender, receiver) = async_channel::bounded(1);
        lock(&self.0.switched).push(sender);
        receiver
    }

    fn change(
        &self,
        id: &str,
        place: &GrantPlace,
        change: impl Fn(&mut Grant),
    ) -> Result<(), ApiError> {
        let written = self.write(id, place, change);
        notify(&self.0.subscribers);
        written
    }

    fn write(
        &self,
        id: &str,
        place: &GrantPlace,
        change: impl Fn(&mut Grant),
    ) -> Result<(), ApiError> {
        let mut grants = self.grants();
        let broken = lock(&self.0.known).broken.clone();
        let written = match (&self.0.file, broken) {
            (Some(file), None) => file.change(id, place, &change).map(Some),
            (Some(_), Some(broken)) => Err(broken),
            (None, _) => Ok(None),
        };
        match &written {
            // What another process wrote comes with it.
            Ok(Some(all)) => grants.clone_from(all),
            _ => {
                let index = grants
                    .iter()
                    .position(|grant| grant.id == id && grant.place == *place);
                let mut grant = match index {
                    Some(index) => grants.remove(index),
                    None => Grant::new(id, place.clone()),
                };
                change(&mut grant);
                grants.push(grant);
            }
        }
        lock(&self.0.known).grants = Some(grants);
        written.map(|_| ())
    }
}

fn notify(subscribers: &Mutex<Vec<async_channel::Sender<()>>>) {
    lock(subscribers).retain(|subscriber| {
        // Full: a signal waits already.
        !matches!(
            subscriber.try_send(()),
            Err(async_channel::TrySendError::Closed(_))
        )
    });
}

impl LoadDecision for Answers {
    fn decide(&self, manifest: &Manifest, place: &GrantPlace) -> Decision {
        let requested = manifest.permissions.clone().unwrap_or_default();
        let grant = self.grant(&manifest.id, place);
        match decide_permissions(grant.as_ref(), &requested) {
            PermissionAnswer::Load(granted) => Decision::Load(granted),
            PermissionAnswer::Ask { new, meanwhile } => Decision::Ask(Asking {
                requested,
                new,
                meanwhile,
            }),
        }
    }

    fn subscribe(&self) -> Option<async_channel::Receiver<()>> {
        let (sender, receiver) = async_channel::bounded(1);
        lock(&self.0.subscribers).push(sender);
        Some(receiver)
    }

    fn problem(&self) -> Option<ApiError> {
        let mut known = lock(&self.0.known);
        if known.told {
            return None;
        }
        let broken = known.broken.clone()?;
        known.told = true;
        Some(broken)
    }
}

#[cfg(test)]
mod tests;

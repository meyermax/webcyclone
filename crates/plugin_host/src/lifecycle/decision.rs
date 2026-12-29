//! The one place that decides whether the code of a plugin may be loaded, and with what it was granted (PL-14,
//! PL-15, docs/decisions/0068, 0076, 0078).
//!
//! The product decides by what a person answered ([`Answers`]): the file of the answers in the data directory,
//! read once — when the process starts, or by the first decision — and changed by each answer. A plugin that a
//! person was never asked about is not loaded until they answer; one that asks for more than it was allowed runs with
//! what it was allowed, and a call that needs the new ones ends with `permissions.not-granted`; asking for less is no
//! question; a refused request is not asked again until it changes. Editing `plugin.toml` gives nothing. An answer is for
//! the content of the folder of the plugin that the person answered about ([`super::content`], docs/decisions/0214):
//! other code gets nothing of it and is asked about again.
//!
//! After that first reading the process takes from the file only what gives less (docs/decisions/0108): a line it did
//! not write by an answer of the person in its window — another program's, or another process's of WebCyclone —
//! grants, refuses, turns on or off nothing in it; a permission taken out of the file is taken back at its next
//! answer. Its answers keep the lines of the others in the file, which the next start of a process believes.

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
    /// Of it, what a person allowed the code before this one; not empty: its code is another one than they answered
    /// about, and it has none of these until they answer.
    pub before: BTreeSet<Permission>,
    /// What it runs with until the answer; `None`: a person never answered for it, and it is not loaded.
    pub meanwhile: Option<Permissions>,
}

/// Asked before a plugin is registered, again when its manifest changes and when the answers do. Answers at
/// once from memory, after a first reading when the process starts or on the task of the project (AR-4).
pub trait LoadDecision: Send + Sync + 'static {
    /// `place`: where the answers for the plugin are kept — a plugin of a project is asked about per project. `code`: the
    /// content of its folder, which an answer is for.
    fn decide(&self, manifest: &Manifest, place: &GrantPlace, code: &str) -> Decision;

    /// Whether what it may do is for the content it was decided about and for no other: then the code that is loaded is
    /// compared with it once more.
    fn is_bound(&self, _id: &str, _place: &GrantPlace) -> bool {
        false
    }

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
    fn decide(&self, manifest: &Manifest, _: &GrantPlace, _: &str) -> Decision {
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
    /// Held by a write of the answers of this process from the reading of what it holds to the change of it: two
    /// answers at once would lose one, or narrow one by a file older than it.
    writing: Mutex<()>,
    /// The same for the marks of agents.
    writing_marks: Mutex<()>,
    subscribers: Mutex<Vec<async_channel::Sender<()>>>,
    /// Who wants to know that a person turned a plugin off or on (docs/decisions/0081).
    switched: Mutex<Vec<async_channel::Sender<()>>>,
    /// What agents did to the plugins, next to the answers (docs/decisions/0102).
    marks_file: Option<AgentMarksFile>,
    /// Who tells the person that a write whose tries ended later, when the call that wrote has returned, was not
    /// written (docs/decisions/0114).
    tell: Mutex<Option<TellUnwritten>>,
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
            writing: Mutex::default(),
            writing_marks: Mutex::default(),
            subscribers: Mutex::default(),
            switched: Mutex::default(),
            marks_file,
            marks: Mutex::default(),
            tell: Mutex::default(),
        }))
    }

    /// `tell` hears of a write of the answers or of the marks that the system refused this process and whose tries
    /// ended after the call that wrote returned (docs/decisions/0114): the answer holds in this run, the file does not
    /// have it. Without it nobody hears of it but the message of the window about the refusal (docs/decisions/0047).
    pub fn tell_unwritten(&self, tell: impl Fn(ApiError) + Send + Sync + 'static) {
        *lock(&self.0.tell) = Some(Arc::new(tell));
    }

    /// Tells the end of a write that waits for its next try, when it comes and is a failure.
    fn tell_later<T: Send + 'static, U>(
        &self,
        written: webcyclone_core::writes::Written<T>,
        ended: impl FnOnce(std::io::Result<T>) -> Result<U, ApiError> + Send + 'static,
    ) {
        let state = Arc::downgrade(&self.0);
        written.then(move |result| {
            let Err(error) = ended(result) else {
                return;
            };
            let tell = state.upgrade().and_then(|state| lock(&state.tell).clone());
            if let Some(tell) = tell {
                tell(error);
            }
        });
    }

    /// Where the answers are kept; `None` without the files of the user.
    pub fn file(&self) -> Option<&std::path::Path> {
        self.0.file.as_ref().map(GrantsFile::path)
    }

    /// Reads the file of the answers and the one of the marks of agents now, unless they were read: the process
    /// believes them as they are when it starts (docs/decisions/0089, 0108), and from then on only what gives less is
    /// taken from them. The product calls it when the process starts. Reads the disk: not on the thread that draws.
    pub fn read_now(&self) {
        drop(self.grants());
        drop(self.marks());
    }

    /// Every mark, read from the file the first time.
    fn marks(&self) -> std::sync::MutexGuard<'_, Option<Vec<AgentMark>>> {
        let mut marks = lock(&self.0.marks);
        if marks.is_none() {
            *marks = Some(
                self.0
                    .marks_file
                    .as_ref()
                    .map(AgentMarksFile::read)
                    .unwrap_or_default(),
            );
        }
        marks
    }

    /// What agents did to the plugin `id` in `place`, read from the file the first time: on a task that may wait for
    /// the disk; then from memory.
    pub fn agent_mark(&self, id: &str, place: &GrantPlace) -> Option<AgentMark> {
        let marks = self.marks();
        marks
            .iter()
            .flatten()
            .find(|mark| mark.id == id && mark.place == *place)
            .cloned()
    }

    /// An agent of the control API made the plugin (`plugins.create`): the questions about its permissions say so
    /// (PL-15, AG-5, docs/decisions/0102). Writes the file: not on the thread that draws. Holds in this run also when
    /// the file is not written.
    pub fn note_created_by_agent(&self, id: &str, place: &GrantPlace) -> Result<(), ApiError> {
        self.mark(id, place, |mark| mark.created = true)
    }

    /// Writes a mark of this process: the file has it at once, or after the tries of a write the system refused
    /// (docs/decisions/0114) — then the error, if any, is told later and this returns `Ok`.
    fn mark(
        &self,
        id: &str,
        place: &GrantPlace,
        change: impl Fn(&mut AgentMark) + Send + Sync + 'static,
    ) -> Result<(), ApiError> {
        drop(self.marks());
        let writing = lock(&self.0.writing_marks);
        let change = Arc::new(change);
        let written = match &self.0.marks_file {
            Some(file) => {
                let mut written = file.change(id, place, change.clone());
                match written.now() {
                    Some(ended) => file.ended(ended).map(Some),
                    None => {
                        let file = file.clone();
                        self.tell_later(written, move |ended| file.ended(ended));
                        Ok(None)
                    }
                }
            }
            None => Ok(None),
        };
        let mut held = self.marks();
        let marks = held.get_or_insert_with(Vec::new);
        // A mark another process or program added warns from now on; one it took out is still said
        // (docs/decisions/0108).
        if let Ok(Some(all)) = &written {
            warn_more(marks, all);
        }
        let index = marks
            .iter()
            .position(|mark| mark.id == id && mark.place == *place);
        let mut mark = match index {
            Some(index) => marks.remove(index),
            None => AgentMark::new(id, place.clone()),
        };
        change(&mut mark);
        marks.push(mark);
        drop(held);
        drop(writing);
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

    /// A person answered about what the plugin whose folder has the content `code` asks for (PL-15): `allowed` of it is
    /// allowed, the rest is not. `follows_edits`: also for every later content (docs/decisions/0214). Writes the file: not
    /// on the thread that draws. The answer holds in this run also when the file is not written; the error says why it is
    /// not.
    pub fn answer(
        &self,
        id: &str,
        place: &GrantPlace,
        requested: &Permissions,
        allowed: &BTreeSet<Permission>,
        code: &str,
        follows_edits: bool,
    ) -> Result<(), ApiError> {
        self.answered(id, place);
        let (requested, allowed) = (requested.clone(), allowed.clone());
        let code = code.to_owned();
        self.change(id, place, move |grant| {
            // First the answer: whether the one before was for this code is what it said before.
            grant.answer(&requested, &allowed, &code);
            grant.follows_edits = follows_edits;
        })
    }

    /// A person allowed all the plugin asks for.
    pub fn allow(
        &self,
        id: &str,
        place: &GrantPlace,
        requested: &Permissions,
        code: &str,
    ) -> Result<(), ApiError> {
        self.answered(id, place);
        let (requested, code) = (requested.clone(), code.to_owned());
        self.change(id, place, move |grant| grant.allow(&requested, &code))
    }

    /// A person said no to this request: it is not asked again until it changes.
    pub fn refuse(
        &self,
        id: &str,
        place: &GrantPlace,
        requested: &Permissions,
        code: &str,
    ) -> Result<(), ApiError> {
        self.answered(id, place);
        let (requested, code) = (requested.clone(), code.to_owned());
        self.change(id, place, move |grant| grant.refuse(&requested, &code))
    }

    /// A person took back everything the plugin was allowed: from its next call on it may do nothing, and it is
    /// not asked again for this request.
    pub fn revoke(
        &self,
        id: &str,
        place: &GrantPlace,
        requested: &Permissions,
        code: &str,
    ) -> Result<(), ApiError> {
        self.answered(id, place);
        let (requested, code) = (requested.clone(), code.to_owned());
        self.change(id, place, move |grant| grant.revoke(&requested, &code))
    }

    /// The code that a person answered about has another content now and is the same code: the plugin was frozen, and
    /// runs from a snapshot of what its folder had. The answer is for both.
    pub(crate) fn is_the_same_code(
        &self,
        id: &str,
        place: &GrantPlace,
        before: &str,
        now: &str,
    ) -> Result<(), ApiError> {
        let is_for = |code: &str| {
            let grant = self.grant(id, place);
            grant.is_some_and(|grant| grant.is_for(code))
        };
        if !is_for(before) || is_for(now) {
            return Ok(());
        }
        let now = now.to_owned();
        self.write(
            id,
            place,
            move |grant| grant.is_also_for(&now),
            Kept::Answered,
        )
    }

    /// The folder of the plugin is gone, not by the button of the window, or a person installs another one in its place. The
    /// answer stays for the code it had last, which may come back with a branch; that it holds for every later code ends:
    /// what comes under the name next is another plugin, as far as anybody knows.
    pub fn went(&self, id: &str, place: &GrantPlace, code: Option<String>) {
        let follows = self.grant(id, place).is_some_and(|it| it.follows_edits);
        if !follows {
            return;
        }
        let change = move |grant: &mut Grant| {
            grant.follows_edits = false;
            if let Some(code) = &code {
                grant.is_also_for(code);
            }
        };
        // An answer that is not written holds in this run.
        let _ = self.write(id, place, change, Kept::Answered);
    }

    /// The plugin is removed: what a person answered about it goes with it. One that comes with its id is another one.
    pub fn forget(&self, id: &str, place: &GrantPlace) -> Result<(), ApiError> {
        let written = self.write(id, place, Grant::forget, Kept::Answered);
        // Nor what an agent did to it.
        if self.agent_mark(id, place).is_some() {
            let forget =
                |mark: &mut AgentMark| *mark = AgentMark::new(&mark.id, mark.place.clone());
            self.mark(id, place, forget)?;
        }
        notify(&self.0.subscribers);
        written
    }

    /// An agent of the control API changed the code of the plugin — created it, committed its files, rolled them back
    /// to its own (part 2 of finding 1 of review A, docs/decisions/0102): the clipboard and the secrets the person
    /// allowed it are taken back until they answer again, and the question says that an agent changed its code. A
    /// plugin whose code only the person changed keeps what it was allowed. Writes the files: not on the thread that
    /// draws.
    pub fn code_changed_by_agent(&self, id: &str, place: &GrantPlace) -> Result<(), ApiError> {
        let marked = self.mark(id, place, |mark| mark.code_changed = true);
        // The file of the answers is written only when there is something to take back: in this process, or in the
        // line of the file that another process wrote, which the next start would believe (docs/decisions/0108).
        let reads_yours = |grant: Option<Grant>| {
            grant.is_some_and(|grant| {
                grant.granted.iter().any(|permission| {
                    matches!(
                        permission,
                        Permission::ReadClipboard
                            | Permission::WriteClipboard
                            | Permission::Secrets
                    )
                })
            })
        };
        let in_the_file = || {
            let file = self.0.file.as_ref()?;
            file.find(id, place).ok().flatten()
        };
        if reads_yours(self.grant(id, place)) || reads_yours(in_the_file()) {
            let written = self.write(id, place, Grant::forget_for_agent, Kept::Answered);
            notify(&self.0.subscribers);
            written?;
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
        let written = self.write(
            id,
            place,
            move |grant| grant.disabled = !enabled,
            Kept::Every,
        );
        notify(&self.0.switched);
        written
    }

    /// A signal each time a person turns a plugin off or on.
    pub fn subscribe_switched(&self) -> async_channel::Receiver<()> {
        subscribed(&self.0.switched)
    }

    fn change(
        &self,
        id: &str,
        place: &GrantPlace,
        change: impl Fn(&mut Grant) + Send + Sync + 'static,
    ) -> Result<(), ApiError> {
        let written = self.write(id, place, change, Kept::Every);
        notify(&self.0.subscribers);
        written
    }

    /// Writes an answer of this process: the file gets it over what the file has for the plugin, so the lines of the
    /// others stay; what this process holds gets it over what this process held — the answer gives what the question
    /// showed, never a line another program put under it (docs/decisions/0108).
    ///
    /// The file has it at once, or after the tries of a write the system refused (docs/decisions/0114): then the error,
    /// if any, is told later, this returns `Ok`, and what the file has is not taken until the next write.
    fn write(
        &self,
        id: &str,
        place: &GrantPlace,
        change: impl Fn(&mut Grant) + Send + Sync + 'static,
        kept: Kept,
    ) -> Result<(), ApiError> {
        let writing = lock(&self.0.writing);
        let mut grants = self.grants();
        let broken = lock(&self.0.known).broken.clone();
        let change = Arc::new(change);
        let written = match (&self.0.file, broken) {
            (Some(file), None) => {
                let mut written = file.change(id, place, change.clone());
                match written.now() {
                    Some(ended) => file.ended(ended).map(Some),
                    None => {
                        let file = file.clone();
                        self.tell_later(written, move |ended| file.ended(ended));
                        Ok(None)
                    }
                }
            }
            (Some(_), Some(broken)) => Err(broken),
            (None, _) => Ok(None),
        };
        // A permission another process or program took out of the file is taken back; nothing it put in is taken.
        if let Ok(Some(all)) = &written {
            narrow(&mut grants, all);
        }
        let index = grants
            .iter()
            .position(|grant| grant.id == id && grant.place == *place);
        let grant = match (index, kept) {
            (Some(index), _) => Some(grants.remove(index)),
            (None, Kept::Every) => Some(Grant::new(id, place.clone())),
            // A plugin the person never answered for stays one: taking back gives it no answer of "nothing".
            (None, Kept::Answered) => None,
        };
        if let Some(mut grant) = grant {
            change(&mut grant);
            grants.push(grant);
        }
        lock(&self.0.known).grants = Some(grants);
        drop(writing);
        written.map(|_| ())
    }
}

/// Who hears of a write whose tries ended after the call that wrote returned.
type TellUnwritten = Arc<dyn Fn(ApiError) + Send + Sync>;

/// Which plugins a write changes in what this process holds.
#[derive(Clone, Copy)]
enum Kept {
    /// Every one: an answer of the person, or what they turned off or on.
    Every,
    /// Only one the person answered for in this process.
    Answered,
}

/// What this process holds, less the permissions the file has no more: a person who took one back in another process,
/// or a program that took a line out, gives less from the next answer of this process on, as before
/// (docs/decisions/0078, section 7). A refusal, a plugin turned off and a line the file has more stay as this process
/// has them: taking them would ask again what the person refused, turn on what they turned off, or grant.
fn narrow(grants: &mut [Grant], file: &[Grant]) {
    let none = BTreeSet::new();
    for grant in grants {
        let kept = file
            .iter()
            .find(|kept| kept.id == grant.id && kept.place == grant.place)
            .map_or(&none, |kept| &kept.granted);
        grant.granted.retain(|permission| permission.is_in(kept));
    }
}

/// The marks of agents that the file has more: they warn the person more, which another program may do; one it took
/// out is still said.
fn warn_more(marks: &mut Vec<AgentMark>, file: &[AgentMark]) {
    for found in file {
        match marks
            .iter_mut()
            .find(|mark| mark.id == found.id && mark.place == found.place)
        {
            Some(mark) => {
                mark.created |= found.created;
                mark.code_changed |= found.code_changed;
            }
            None if found.created || found.code_changed => marks.push(found.clone()),
            None => {}
        }
    }
}

/// One more who hears; the ones that are gone — the answers live as long as the process, a project does not — leave.
fn subscribed(subscribers: &Mutex<Vec<async_channel::Sender<()>>>) -> async_channel::Receiver<()> {
    let (sender, receiver) = async_channel::bounded(1);
    let mut subscribers = lock(subscribers);
    subscribers.retain(|subscriber| !subscriber.is_closed());
    subscribers.push(sender);
    receiver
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
    fn decide(&self, manifest: &Manifest, place: &GrantPlace, code: &str) -> Decision {
        let requested = manifest.permissions.clone().unwrap_or_default();
        let grant = self.grant(&manifest.id, place);
        match decide_permissions(grant.as_ref(), &requested, code) {
            PermissionAnswer::Load(granted) => Decision::Load(granted),
            PermissionAnswer::Ask {
                new,
                before,
                meanwhile,
            } => Decision::Ask(Asking {
                requested,
                new,
                before,
                meanwhile,
            }),
        }
    }

    fn is_bound(&self, id: &str, place: &GrantPlace) -> bool {
        self.grant(id, place)
            .is_none_or(|grant| !grant.follows_edits)
    }

    fn subscribe(&self) -> Option<async_channel::Receiver<()>> {
        Some(subscribed(&self.0.subscribers))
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

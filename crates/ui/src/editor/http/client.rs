//! What is sent and what came back. The requests of one press go one after another on a thread of their own, which reads the
//! environments first; the window hears of each answer when it is there.

use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Instant, SystemTime},
};

use async_channel::{Receiver, Sender};
use rune::Tx;
use rust_i18n::t;
use webcyclone_core::{
    api::storage::{Storage as _, Store},
    http::{self, Answer, Request, Test},
};

use super::{
    LANGUAGE, file_of, window,
    work::{self, Work, environments},
};
use crate::{
    editor::{language::tools::say, plugin::PLUGIN},
    projects,
    window::State,
};

/// How many answers the window keeps.
const KEPT: usize = 50;

/// One request that was sent.
#[derive(Clone, Debug)]
pub struct Entry {
    pub id: u64,
    pub title: String,
    pub outcome: Outcome,
    pub at: SystemTime,
    /// What the scripts before and after it left; `None`: it has none.
    pub checked: Option<Arc<Checked>>,
}

/// What the scripts of a request found and wrote (R28).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checked {
    pub tests: Vec<Test>,
    pub log: Vec<String>,
    /// Why a script did not come to its end.
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Outcome {
    /// It waits for its turn or for the server.
    Waiting,
    Answered(Arc<Answer>),
    /// It was not sent, or nobody answered: why.
    Failed(String),
}

/// What a thread says of its requests.
pub(super) struct Said {
    pub id: u64,
    pub outcome: Outcome,
    pub checked: Option<Checked>,
}

/// What the requests of a window leave for the ones after them, in memory: the values of `client.global` and the tokens.
#[derive(Default)]
pub(super) struct Remembered {
    pub globals: BTreeMap<String, String>,
    /// By the environment and the sign-in, with when they end.
    pub tokens: BTreeMap<(Option<String>, String), (String, Option<Instant>)>,
}

/// The requests of one press.
struct Running {
    said: Receiver<Said>,
    is_cancelled: Arc<AtomicBool>,
    left: usize,
}

/// What the window keeps of the requests.
#[derive(Default)]
pub struct Client {
    /// The one a person chose for the project.
    pub environment: Option<String>,
    /// The choice of an earlier run was asked for, and is on its way.
    is_asked: bool,
    choice: Option<Receiver<Option<String>>>,
    running: Vec<Running>,
    last: u64,
    /// The names of the environments are on their way for the list.
    environments: Option<Receiver<Vec<String>>>,
    /// What the threads have to say to the person.
    notes: Option<(Sender<String>, Receiver<String>)>,
    /// A request as a command of curl, on its way to the clipboard.
    command: Option<Receiver<Result<String, String>>>,
    remembered: Arc<Mutex<Remembered>>,
    /// The file with the cookies; it goes with the window.
    cookies: Option<PathBuf>,
    pub window: window::Kept,
}

impl Client {
    /// The file with the cookies of the window: another window has other ones.
    fn cookies(&mut self, directory: &Path) -> PathBuf {
        let own = self.cookies.get_or_insert_with(|| {
            let number = (http::Chance::default().next)();
            directory.join(format!("cookies-{number:x}"))
        });
        own.clone()
    }

    /// Where a thread says something to the person; the bell rings then.
    pub(super) fn says(&mut self) -> Sender<String> {
        let notes = self.notes.get_or_insert_with(async_channel::unbounded);
        notes.0.clone()
    }

    pub(super) fn take_the_environments(&mut self) -> Option<Vec<String>> {
        let names = self.environments.as_ref()?.try_recv().ok()?;
        self.environments = None;
        Some(names)
    }
}

/// Sends the request at a place of the text in front, or all of them.
pub fn send(s: &mut State, at: Option<usize>) {
    let Some(project) = s.project.clone() else {
        return;
    };
    let front = s.editor.front().filter(|tab| tab.language == LANGUAGE);
    let found = front.and_then(|tab| {
        let file = file_of(tab)?.clone();
        Some((file, tab.file.clone(), tab.snapshot.to_string()))
    });
    let Some((file, path, text)) = found else {
        return say(&mut s.editor, t!("editor.http.no_file").into_owned());
    };
    if !project.trust.is_trusted() {
        return say(&mut s.editor, t!("editor.http.not_trusted").into_owned());
    }
    let requests: Vec<Request> = match at {
        Some(at) => file.at(at).cloned().into_iter().collect(),
        None => file.requests.clone(),
    };
    if requests.is_empty() {
        return say(&mut s.editor, t!("editor.http.no_request").into_owned());
    }
    if !window::add(s) {
        return;
    }
    let client = &mut s.editor.parts.http.client;
    let numbers = client.last + 1..;
    client.last += requests.len() as u64;
    let requests: Vec<(u64, Request)> = numbers.zip(requests).collect();
    {
        let mut answers = client.window.answers.borrow_mut();
        for (id, request) in &requests {
            answers.put(Entry {
                id: *id,
                title: request.title(),
                outcome: Outcome::Waiting,
                at: SystemTime::now(),
                checked: None,
            });
        }
        answers.keep(KEPT);
        answers.select(requests[0].0);
    }
    let (says, said) = async_channel::unbounded();
    let is_cancelled = Arc::new(AtomicBool::new(false));
    client.running.push(Running {
        said,
        is_cancelled: is_cancelled.clone(),
        left: requests.len(),
    });
    let directory = window::directory_of(&project);
    let work = Work {
        requests,
        file,
        text,
        directory: path.parent().unwrap_or(&project.root).to_owned(),
        root: project.root.clone(),
        environment: client.environment.clone(),
        cookies: client.cookies(&directory),
        aside: directory,
        remembered: client.remembered.clone(),
        processes: Arc::new(project.processes.clone()),
        user_path: project.processes.user_path(),
        system: project.host.system.clone(),
        runtime: project.runtime.clone(),
        node: work::node_of(&project.settings),
        is_cancelled,
        says,
        bell: s.bell.clone(),
    };
    projects::aside(move || work.run());
    let _ = project.host.tool_windows.show(window::WINDOW.into(), false);
}

/// The request at a place of the text as a command of `curl`: with its values, so with its secrets too, as the person asked.
pub fn copy_as_curl(s: &mut State, at: usize) {
    let front = s.editor.front().and_then(|tab| {
        let file = file_of(tab)?.clone();
        Some((file, tab.file.parent()?.to_owned()))
    });
    let request = front.and_then(|(file, directory)| {
        let request = file.at(at)?.clone();
        Some((file, directory, request))
    });
    let (Some((file, directory, request)), Some(project)) = (request, &s.project) else {
        return say(&mut s.editor, t!("editor.http.no_request").into_owned());
    };
    let (says, command) = async_channel::bounded(1);
    let (root, bell) = (project.root.clone(), s.bell.clone());
    let client = &mut s.editor.parts.http.client;
    client.command = Some(command);
    let environment = client.environment.clone();
    projects::aside(move || {
        let read = environments(&root, &directory);
        let command = read.and_then(|read| {
            let values = read.of(environment.as_deref());
            work::command_of(&file, &request, &values, &directory)
        });
        let _ = says.try_send(command);
        bell.ring();
    });
}

/// Puts a command that came into the clipboard. Whether there was one.
pub fn take_the_command(s: &mut State, tx: &mut Tx) -> bool {
    let command = s.editor.parts.http.client.command.as_ref();
    let Some(command) = command.and_then(|command| command.try_recv().ok()) else {
        return false;
    };
    s.editor.parts.http.client.command = None;
    let words = match command {
        Ok(command) => {
            tx.copy(command);
            t!("editor.http.copied").into_owned()
        }
        Err(reason) => reason,
    };
    say(&mut s.editor, words);
    true
}

/// The list of the environments: they are read first.
pub fn ask_for_the_environments(s: &mut State) {
    let front = s.editor.front().and_then(|tab| tab.file.parent());
    let (Some(project), Some(directory)) = (&s.project, front.map(Path::to_owned)) else {
        return;
    };
    let (says, names) = async_channel::bounded(1);
    let (root, bell) = (project.root.clone(), s.bell.clone());
    s.editor.parts.http.client.environments = Some(names);
    projects::aside(move || {
        // What is wrong in them is said when a request is sent.
        let read = environments(&root, &directory).unwrap_or_default();
        let _ = says.try_send(read.names().map(str::to_owned).collect());
        bell.ring();
    });
}

pub fn choose(s: &mut State, environment: Option<String>) {
    if let Some(project) = &s.project {
        let storage = project.own.storage.of(PLUGIN);
        let _ = storage.set(Store::Project, KEPT_ENVIRONMENT.into(), environment.clone());
    }
    let client = &mut s.editor.parts.http.client;
    (client.environment, client.choice) = (environment, None);
}

/// Where the project remembers the environment.
const KEPT_ENVIRONMENT: &str = "http-environment";

/// Asks for the choice of an earlier run as soon as there is a file of requests in front. Whether it came.
fn follow_the_choice(s: &mut State) -> bool {
    let is_wanted = s.editor.front().is_some_and(|tab| tab.language == LANGUAGE);
    let client = &mut s.editor.parts.http.client;
    if let Some(choice) = &client.choice
        && let Ok(choice) = choice.try_recv()
    {
        (client.environment, client.choice) = (choice, None);
        return true;
    }
    let Some(project) = s.project.as_ref().filter(|_| is_wanted && !client.is_asked) else {
        return false;
    };
    client.is_asked = true;
    let (says, choice) = async_channel::bounded(1);
    client.choice = Some(choice);
    let (storage, bell) = (project.own.storage.of(PLUGIN), s.bell.clone());
    project.runtime.spawn(Box::pin(async move {
        storage.read().await;
        let kept = storage.get(Store::Project, KEPT_ENVIRONMENT.into());
        let _ = says.try_send(kept.ok().flatten());
        bell.ring();
    }));
    false
}

/// Ends the requests that wait.
pub fn cancel(s: &mut State) {
    for running in &s.editor.parts.http.client.running {
        running.is_cancelled.store(true, Ordering::SeqCst);
    }
}

/// What the threads said. Whether something changed.
pub fn poll(s: &mut State) -> bool {
    let mut is_changed = follow_the_choice(s);
    let notes = s.editor.parts.http.client.notes.as_ref();
    if let Some(note) = notes.and_then(|(_, notes)| notes.try_recv().ok()) {
        say(&mut s.editor, note);
        is_changed = true;
    }
    let client = &mut s.editor.parts.http.client;
    if client.running.is_empty() {
        return is_changed;
    }
    let mut answers = client.window.answers.borrow_mut();
    for running in &mut client.running {
        while let Ok(said) = running.said.try_recv() {
            running.left -= 1;
            answers.ends(said.id, said.outcome, said.checked);
            is_changed = true;
        }
    }
    client.running.retain(|running| running.left > 0);
    is_changed
}

impl Drop for Client {
    /// The window goes: nobody waits for the servers any more.
    fn drop(&mut self) {
        for running in &self.running {
            running.is_cancelled.store(true, Ordering::SeqCst);
        }
        if let Some(cookies) = &self.cookies {
            let _ = fs::remove_file(cookies);
        }
    }
}

/// The sides of an answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    Body,
    Headers,
    /// What its scripts found.
    Tests,
}

/// The answers of the window, the latest first.
#[derive(Debug, Default)]
pub struct Answers {
    entries: VecDeque<Entry>,
    selected: Option<u64>,
    /// What is shown of the answer.
    pub side: Side,
    /// Grows with every change.
    pub version: u64,
}

impl Answers {
    fn put(&mut self, entry: Entry) {
        self.entries.push_front(entry);
        self.version += 1;
    }

    /// The oldest ones go; one that still waits stays.
    fn keep(&mut self, most: usize) {
        while self.entries.len() > most
            && let Some(at) = self
                .entries
                .iter()
                .rposition(|entry| !matches!(entry.outcome, Outcome::Waiting))
        {
            self.entries.remove(at);
        }
    }

    fn ends(&mut self, id: u64, outcome: Outcome, checked: Option<Checked>) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) {
            entry.outcome = outcome;
            entry.checked = checked.map(Arc::new);
            self.version += 1;
        }
    }

    pub fn select(&mut self, id: u64) {
        self.selected = Some(id);
        self.version += 1;
    }

    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter()
    }

    pub fn shown(&self) -> Option<&Entry> {
        let selected = self.selected?;
        self.entries.iter().find(|entry| entry.id == selected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// R27, RN-97: the latest answers stay, and the ones that are waited for.
    #[test]
    fn r27_rn97_the_answers_that_are_kept() {
        let mut answers = Answers::default();
        for id in 1..=4 {
            answers.put(Entry {
                id,
                title: String::new(),
                outcome: Outcome::Waiting,
                at: SystemTime::now(),
                checked: None,
            });
        }
        for id in [2, 3] {
            answers.ends(id, Outcome::Failed("no".into()), None);
        }
        answers.keep(2);
        let left = answers.entries().map(|entry| entry.id);
        assert_eq!(left.collect::<Vec<_>>(), [4, 1]);
        answers.select(1);
        assert_eq!(answers.shown().map(|entry| entry.id), Some(1));
    }
}

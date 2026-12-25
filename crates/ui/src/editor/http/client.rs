//! What is sent and what came back. The requests of one press go one after another on a thread of their own, which reads the
//! environments first; the window hears of each answer when it is there.

use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::SystemTime,
};

use async_channel::{Receiver, Sender};
use rust_i18n::t;
use webcyclone_core::{
    api::storage::{Storage as _, Store},
    http::{self, Answer, Chance, Environments, Fill, HttpFile, Refusal, Request},
    write_whole,
};

use super::{LANGUAGE, file_of, window};
use crate::{
    bell::Bell,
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
    /// It has scripts `{% … %}`, and nothing here runs them.
    pub has_scripts: bool,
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
struct Said {
    id: u64,
    outcome: Outcome,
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
    pub window: window::Kept,
}

impl Client {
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

/// What a thread needs to send requests.
struct Work {
    requests: Vec<(u64, Request)>,
    file: Arc<HttpFile>,
    /// The directory of the file, and the root of the project.
    directory: PathBuf,
    root: PathBuf,
    environment: Option<String>,
    /// Where what cannot go through a pipe waits.
    aside: PathBuf,
    is_cancelled: Arc<AtomicBool>,
    says: Sender<Said>,
    bell: Bell,
}

/// Sends the request at a place of the text in front, or all of them.
pub fn send(s: &mut State, at: Option<usize>) {
    let Some(project) = s.project.clone() else {
        return;
    };
    let front = s.editor.front().filter(|tab| tab.language == LANGUAGE);
    let Some((file, path)) = front.and_then(|tab| Some((file_of(tab)?.clone(), tab.file.clone())))
    else {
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
                has_scripts: request.before.is_some() || request.after.is_some(),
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
    let work = Work {
        requests,
        file,
        directory: path.parent().unwrap_or(&project.root).to_owned(),
        root: project.root.clone(),
        environment: client.environment.clone(),
        aside: window::directory_of(&project),
        is_cancelled,
        says,
        bell: s.bell.clone(),
    };
    projects::aside(move || work.run());
    let _ = project.host.tool_windows.show(window::WINDOW.into(), false);
}

impl Work {
    fn run(self) {
        let environments = environments(&self.root, &self.directory);
        let values = environments.map(|it| it.of(self.environment.as_deref()));
        let curl = http::curl(Some(&self.root));
        for (id, request) in &self.requests {
            let is_cancelled = || self.is_cancelled.load(Ordering::SeqCst);
            let answer = if is_cancelled() {
                Err(t!("editor.http.cancelled").into_owned())
            } else {
                let values = values.clone();
                values.and_then(|values| {
                    let mut fill = Fill {
                        file: &self.file.variables,
                        environment: &values,
                        chance: Chance::default(),
                    };
                    let outgoing = http::outgoing(request, &mut fill, &self.directory);
                    let outgoing = outgoing.map_err(|refusal| words_of(&refusal))?;
                    let curl = curl.as_ref().map_err(Clone::clone)?;
                    http::send(curl, &outgoing, &self.aside, &is_cancelled)
                })
            };
            let answer = answer.and_then(|answer| match &request.saves_to {
                Some((path, is_over)) => {
                    let path = self.directory.join(&path.text);
                    let saved = save(&path, *is_over, &answer.body);
                    let why = |error: std::io::Error| {
                        let path = path.display().to_string();
                        t!("editor.http.not_saved", path = path, reason = error).into_owned()
                    };
                    saved.map(|()| answer).map_err(why)
                }
                None => Ok(answer),
            });
            let outcome = match answer {
                Ok(answer) => Outcome::Answered(Arc::new(answer)),
                Err(reason) => Outcome::Failed(reason),
            };
            if self.says.try_send(Said { id: *id, outcome }).is_err() {
                return; // the window is gone
            }
            self.bell.ring();
        }
    }
}

/// `>> path` keeps a file that is there and takes the next name; `>>! path` writes over it.
fn save(path: &Path, is_over: bool, body: &[u8]) -> std::io::Result<()> {
    let mut free = path.to_owned();
    let mut number = 1;
    while !is_over && free.exists() {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let ending = path
            .extension()
            .map(|it| format!(".{}", it.to_string_lossy()));
        free.set_file_name(format!("{name}-{number}{}", ending.unwrap_or_default()));
        number += 1;
    }
    if let Some(directory) = free.parent() {
        fs::create_dir_all(directory)?;
    }
    let mut partial = free.clone().into_os_string();
    partial.push(".partial");
    write_whole(&free, Path::new(&partial), body)
}

/// Why a request is not sent, for the person.
fn words_of(refusal: &Refusal) -> String {
    match refusal {
        Refusal::Unknown(names) => {
            let names: Vec<String> = names.iter().map(|name| format!("{{{{{name}}}}}")).collect();
            t!("editor.http.unknown", names = names.join(", "))
        }
        Refusal::File(path, reason) => {
            t!(
                "editor.http.no_body",
                path = path.display(),
                reason = reason
            )
        }
        Refusal::NoAddress => t!("editor.http.no_address"),
        Refusal::Header(name) => t!("editor.http.wrong_header", name = name),
    }
    .into_owned()
}

/// The environments of the directories from the root of the project to the one of the file: the nearer one counts first. A
/// file outside of the project has the ones of its root.
pub(super) fn environments(root: &Path, directory: &Path) -> Result<Environments, String> {
    let above = directory.ancestors().take_while(|it| it.starts_with(root));
    let mut directories: Vec<&Path> = above.collect();
    directories.reverse();
    if directories.is_empty() {
        directories.push(root);
    }
    let mut environments = Environments::default();
    for directory in directories {
        for name in http::FILES {
            let path = directory.join(name);
            // A file that is not there says nothing.
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            environments.read(&text, directory).map_err(|reason| {
                let path = path.display();
                t!(
                    "editor.http.wrong_environments",
                    path = path,
                    reason = reason
                )
                .into_owned()
            })?;
        }
    }
    Ok(environments)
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
            answers.ends(said.id, said.outcome);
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
    }
}

/// The answers of the window, the latest first.
#[derive(Debug, Default)]
pub struct Answers {
    entries: VecDeque<Entry>,
    selected: Option<u64>,
    /// The headers are shown instead of the body.
    pub shows_headers: bool,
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

    fn ends(&mut self, id: u64, outcome: Outcome) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) {
            entry.outcome = outcome;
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

    /// R27, RN-98: the nearer file with environments counts before the ones above it, and the private one before the other;
    /// what is over the project is not read.
    #[test]
    fn r27_rn98_the_nearest_environment_counts() {
        let top = tempfile::tempdir().unwrap();
        let root = top.path().join("shop");
        let inside = root.join("api");
        fs::create_dir_all(&inside).unwrap();
        let write = |path: PathBuf, text: &str| fs::write(path, text).unwrap();
        write(top.path().join(http::FILES[0]), r#"{"over": {}}"#);
        write(
            root.join(http::FILES[0]),
            r#"{"dev": {"a": 1, "b": 1, "c": 1}}"#,
        );
        write(root.join(http::FILES[1]), r#"{"dev": {"b": 2, "c": 2}}"#);
        write(
            inside.join(http::FILES[0]),
            r#"{"dev": {"c": 3}, "own": {}}"#,
        );
        let read = environments(&root, &inside).unwrap();
        assert_eq!(read.names().collect::<Vec<_>>(), ["dev", "own"]);
        let values: Vec<String> = read.of(Some("dev")).into_values().collect();
        assert_eq!(values, ["1", "2", "3"]);
        write(inside.join(http::FILES[1]), "{");
        let error = environments(&root, &inside).unwrap_err();
        assert!(error.contains(http::FILES[1]), "{error}");
        // A file of requests that is in no project has the ones of the project of the window.
        let read = environments(&root, top.path()).unwrap();
        assert_eq!(read.names().collect::<Vec<_>>(), ["dev"]);
    }

    /// R27, RN-97: `>>` takes the next name, `>>!` writes over the file.
    #[test]
    fn r27_rn97_an_answer_is_saved() {
        let top = tempfile::tempdir().unwrap();
        let path = top.path().join("out/a.json");
        for body in ["1", "2"] {
            save(&path, false, body.as_bytes()).unwrap();
        }
        save(&path, true, b"3").unwrap();
        let read = |name: &str| fs::read_to_string(top.path().join("out").join(name)).unwrap();
        assert_eq!(
            (read("a.json"), read("a-1.json")),
            ("3".to_owned(), "2".to_owned())
        );
        assert_eq!(fs::read_dir(top.path().join("out")).unwrap().count(), 2);
    }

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
                has_scripts: false,
            });
        }
        for id in [2, 3] {
            answers.ends(id, Outcome::Failed("no".into()));
        }
        answers.keep(2);
        let left = answers.entries().map(|entry| entry.id);
        assert_eq!(left.collect::<Vec<_>>(), [4, 1]);
        answers.select(1);
        assert_eq!(answers.shown().map(|entry| entry.id), Some(1));
    }
}

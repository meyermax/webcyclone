//! The sessions of Claude Code that WebCyclone started in this project (L38, LG-138, docs/decisions/0212): who works, who asks
//! the person something, who waits for a message, and the ones that are over, which go on with `--resume`.
//!
//! The hooks of the folder of a session tell of them (`webcyclone_control_api::hook`), each with the number that its tab got
//! in the environment ([`VARIABLE`]). What is over is remembered in the storage of the project: the id, and how the first
//! message begins. The files that Claude Code keeps of its sessions are not read.

use std::{
    collections::BTreeMap,
    sync::{Mutex, MutexGuard, PoisonError},
};

/// The variable of the environment of a tab with its number, which the hooks give back.
pub const VARIABLE: &str = "WEBCYCLONE_AGENT_TAB";

/// So many sessions are remembered; the oldest ones go.
const MOST: usize = 50;
/// The key of a session in the storage: this and its id.
pub const KEPT: &str = "session.";

/// What a hook says of a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// It is there, begun or gone on with.
    Started,
    /// The person sent a message.
    Works,
    /// It asks whether it may do something.
    Asks,
    /// It did something: a question before that is answered. No session is in this state, it works then.
    GoesOn,
    /// It is done with the message.
    Waits,
    Ended,
}

impl Event {
    pub fn of(name: &str) -> Option<Self> {
        Some(match name {
            "session-start" => Self::Started,
            "user-prompt" => Self::Works,
            "asks" => Self::Asks,
            "goes-on" => Self::GoesOn,
            "stop" => Self::Waits,
            "session-end" => Self::Ended,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    /// How the first message begins; empty before it.
    pub title: String,
    pub state: Event,
    /// The run of the terminal that it is in; `None`: nobody can go to it.
    pub run: Option<u32>,
    tab: Option<u32>,
    /// The order of what was heard: the last one first in the list.
    at: u64,
}

impl Session {
    /// What the storage has of it.
    fn written(&self) -> String {
        format!("{}\n{}", self.at, self.title)
    }

    fn read(key: &str, written: &str) -> Option<Self> {
        let id = key.strip_prefix(KEPT)?;
        let (at, title) = written.split_once('\n')?;
        Some(Self {
            id: is_an_id(id).then(|| id.to_owned())?,
            title: title.to_owned(),
            state: Event::Ended,
            run: None,
            tab: None,
            at: at.parse().ok()?,
        })
    }
}

/// Claude Code names its sessions by a UUID. What is not one never goes to its command line.
pub fn is_an_id(id: &str) -> bool {
    let sizes = id.split('-').map(str::len);
    let is_hex = |sign: char| sign == '-' || sign.is_ascii_hexdigit();
    sizes.eq([8, 4, 4, 4, 12]) && id.chars().all(is_hex)
}

/// A key of the storage and its value; `None`: it goes.
pub type Change = (String, Option<String>);

#[derive(Default)]
pub struct Sessions(Mutex<Inner>);

#[derive(Default)]
struct Inner {
    /// Read from the storage.
    is_read: bool,
    all: Vec<Session>,
    /// The tabs by the numbers in their environment, with the run when the terminal has said it.
    tabs: BTreeMap<u32, Option<u32>>,
    last_tab: u32,
}

impl Inner {
    /// The number of the newest thing.
    fn next(&self) -> u64 {
        self.all.iter().map(|one| one.at).max().unwrap_or_default() + 1
    }

    fn with_its_run(&self, session: &Session) -> Session {
        let run = session.tab.and_then(|tab| *self.tabs.get(&tab)?);
        Session {
            run,
            ..session.clone()
        }
    }
}

impl Sessions {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the storage is to be read: once.
    pub fn is_new(&self) -> bool {
        !std::mem::replace(&mut self.lock().is_read, true)
    }

    /// What the storage has. A session that said something of itself meanwhile is newer.
    pub fn remember(&self, kept: impl IntoIterator<Item = (String, String)>) {
        let mut inner = self.lock();
        for (key, written) in kept {
            if let Some(session) = Session::read(&key, &written)
                && !inner.all.iter().any(|one| one.id == session.id)
            {
                inner.all.push(session);
            }
        }
    }

    /// The number for the environment of a tab that starts now.
    pub fn new_tab(&self) -> u32 {
        let mut inner = self.lock();
        inner.last_tab += 1;
        let tab = inner.last_tab;
        inner.tabs.insert(tab, None);
        tab
    }

    /// The terminal has the program of the tab.
    pub fn runs(&self, tab: u32, run: u32) {
        self.lock().tabs.insert(tab, Some(run));
    }

    /// The program of a run is over, and so are its sessions, whatever their last hook said; whether there was one.
    pub fn is_over(&self, run: u32) -> bool {
        let mut inner = self.lock();
        let tab = inner.tabs.iter().find(|(_, of)| **of == Some(run));
        let Some(tab) = tab.map(|(tab, _)| *tab) else {
            return false;
        };
        inner.tabs.remove(&tab);
        let sessions = inner.all.iter_mut();
        let sessions = sessions.filter(|one| one.tab == Some(tab));
        let mut had_one = false;
        for session in sessions {
            (session.tab, session.state) = (None, Event::Ended);
            had_one = true;
        }
        had_one
    }

    /// A hook of the session `id` in a tab; what the storage has to change.
    pub fn heard(&self, event: Event, id: &str, tab: Option<u32>, words: &str) -> Vec<Change> {
        if !is_an_id(id) {
            return Vec::new();
        }
        let mut inner = self.lock();
        if event == Event::GoesOn {
            // It comes many times in the work on a message, and mostly says nothing new.
            let asks = |one: &&mut Session| one.id == id && one.state == Event::Asks;
            if let Some(session) = inner.all.iter_mut().find(asks) {
                session.state = Event::Works;
            }
            return Vec::new();
        }
        let at = inner.next();
        let tab = tab.filter(|tab| event != Event::Ended && inner.tabs.contains_key(tab));
        let found = inner.all.iter().position(|one| one.id == id);
        let index = found.unwrap_or_else(|| {
            inner.all.push(Session {
                id: id.to_owned(),
                title: String::new(),
                state: event,
                run: None,
                tab,
                at,
            });
            inner.all.len() - 1
        });
        let session = &mut inner.all[index];
        (session.state, session.tab, session.at) = (event, tab, at);
        if session.title.is_empty() {
            session.title = first_line(words);
        }
        // Without a message there is nothing to go on with.
        let mut changes = Vec::new();
        if !session.title.is_empty() {
            changes.push((format!("{KEPT}{id}"), Some(session.written())));
        } else if event == Event::Ended {
            inner.all.remove(index);
        }
        while inner.all.len() > MOST {
            let ended = |one: &&Session| one.tab.is_none();
            let Some(oldest) = inner.all.iter().filter(ended).min_by_key(|one| one.at) else {
                break;
            };
            let id = oldest.id.clone();
            inner.all.retain(|one| one.id != id);
            changes.push((format!("{KEPT}{id}"), None));
        }
        changes
    }

    /// The person does not want to see it.
    pub fn forget(&self, id: &str) -> Vec<Change> {
        let mut inner = self.lock();
        inner.all.retain(|one| one.id != id || one.tab.is_some());
        match inner.all.iter().any(|one| one.id == id) {
            true => Vec::new(),
            false => vec![(format!("{KEPT}{id}"), None)],
        }
    }

    pub fn get(&self, id: &str) -> Option<Session> {
        let inner = self.lock();
        let found = inner.all.iter().find(|one| one.id == id)?;
        Some(inner.with_its_run(found))
    }

    /// The ones that ask first, then by what was heard last.
    pub fn list(&self) -> Vec<Session> {
        let inner = self.lock();
        let all = inner.all.iter().map(|one| inner.with_its_run(one));
        let mut all: Vec<Session> = all.collect();
        all.sort_by_key(|one| (one.state != Event::Asks, std::cmp::Reverse(one.at)));
        all
    }
}

/// Of a longer message the beginning is shown.
const LONGEST: usize = 80;

fn first_line(words: &str) -> String {
    let mut lines = words.lines().map(str::trim);
    let line = lines.find(|line| !line.is_empty()).unwrap_or_default();
    let line = line.replace(char::is_control, " ");
    match line.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: &str = "11111111-aaaa-4aaa-8aaa-111111111111";
    const TWO: &str = "22222222-aaaa-4aaa-8aaa-222222222222";

    fn listed(sessions: &Sessions) -> Vec<(String, Event, Option<u32>)> {
        let list = sessions.list().into_iter();
        list.map(|one| (one.title, one.state, one.run)).collect()
    }

    /// LG-138: what the hooks say makes the list: who asks is first, then the last one heard; the end of the tab is the end
    /// of its session.
    #[test]
    fn l38_lg138_the_sessions_by_their_hooks() {
        let sessions = Sessions::default();
        let (first, second) = (sessions.new_tab(), sessions.new_tab());
        assert_eq!(
            sessions.heard(Event::Started, ONE, Some(first), ""),
            [],
            "nothing to go on with yet"
        );
        sessions.runs(first, 7);
        sessions.runs(second, 9);
        let kept = sessions.heard(Event::Works, ONE, Some(first), "\n Fix the sum\nplease");
        assert_eq!(
            kept,
            [(format!("{KEPT}{ONE}"), Some("2\nFix the sum".to_owned()))]
        );
        sessions.heard(Event::Works, TWO, Some(second), "Write tests");
        let fix = |state, run| ("Fix the sum".to_owned(), state, run);
        let tests = |state, run| ("Write tests".to_owned(), state, run);
        assert_eq!(
            listed(&sessions),
            [tests(Event::Works, Some(9)), fix(Event::Works, Some(7))]
        );
        sessions.heard(Event::Waits, TWO, Some(second), "");
        sessions.heard(Event::Asks, ONE, Some(first), "");
        sessions.heard(Event::Waits, TWO, Some(second), "Another message");
        assert_eq!(
            listed(&sessions),
            [fix(Event::Asks, Some(7)), tests(Event::Waits, Some(9))]
        );
        assert!(sessions.is_over(7) && !sessions.is_over(7));
        assert_eq!(
            listed(&sessions),
            [tests(Event::Waits, Some(9)), fix(Event::Ended, None)]
        );
        assert_eq!(sessions.forget(TWO), [], "it is still there");
        assert_eq!(sessions.forget(ONE), [(format!("{KEPT}{ONE}"), None)]);
        assert_eq!(sessions.get(ONE), None);
    }

    /// LG-138: a session that has got its answer works again; what it does on its own changes nothing.
    #[test]
    fn l38_lg138_an_answered_question() {
        let sessions = Sessions::default();
        let tab = sessions.new_tab();
        let state = || sessions.get(ONE).map(|one| (one.state, one.at));
        assert_eq!(sessions.heard(Event::GoesOn, ONE, Some(tab), ""), []);
        assert_eq!(state(), None, "nobody has heard of it");
        sessions.heard(Event::Works, ONE, Some(tab), "Fix the sum");
        sessions.heard(Event::Asks, TWO, None, "Write tests");
        sessions.heard(Event::Asks, ONE, Some(tab), "");
        let (_, at) = state().unwrap();
        assert_eq!(sessions.heard(Event::GoesOn, ONE, Some(tab), ""), []);
        assert_eq!(state(), Some((Event::Works, at)));
        assert_eq!(sessions.get(TWO).unwrap().state, Event::Asks);
        for (event, stays) in [(Event::Waits, Event::Waits), (Event::Ended, Event::Ended)] {
            sessions.heard(event, ONE, Some(tab), "");
            sessions.heard(Event::GoesOn, ONE, Some(tab), "");
            assert_eq!(state().unwrap().0, stays);
        }
    }

    /// A session without a message leaves no trace; the command `/clear` ends one session and begins another in the same tab.
    #[test]
    fn l38_a_session_without_a_message() {
        let sessions = Sessions::default();
        let tab = sessions.new_tab();
        sessions.runs(tab, 7);
        sessions.heard(Event::Started, ONE, Some(tab), "");
        assert_eq!(sessions.list().len(), 1);
        assert_eq!(sessions.heard(Event::Ended, ONE, Some(tab), ""), []);
        sessions.heard(Event::Started, TWO, Some(tab), "");
        assert_eq!(
            listed(&sessions),
            [(String::new(), Event::Started, Some(7))]
        );
        // Of a tab that nobody knows there is no way to it.
        sessions.heard(Event::Works, ONE, Some(99), "Elsewhere");
        assert_eq!(sessions.get(ONE).unwrap().run, None);
    }

    /// The next run of the program knows the old sessions; what is no id of a session is nothing, as it goes to a command
    /// line.
    #[test]
    fn l38_the_sessions_are_remembered() {
        let sessions = Sessions::default();
        assert!(sessions.is_new() && !sessions.is_new());
        let kept = |id: &str, written: &str| (format!("{KEPT}{id}"), written.to_owned());
        sessions.remember([
            kept(ONE, "3\nFix the sum"),
            kept(TWO, "5\nWrite tests"),
            kept("--dangerously-skip-permissions", "9\nBad"),
            kept("33333333-aaaa-4aaa-8aaa-333333333333", "no number\nBad"),
        ]);
        let titles = |sessions: &Sessions| {
            let list = sessions.list().into_iter();
            list.map(|one| one.title).collect::<Vec<_>>()
        };
        assert_eq!(titles(&sessions), ["Write tests", "Fix the sum"]);
        assert!(sessions.heard(Event::Works, "x y", None, "Bad").is_empty());

        let id = |number: usize| format!("{number:08}-aaaa-4aaa-8aaa-000000000000");
        for number in 0..MOST {
            sessions.heard(Event::Ended, &id(number), None, "One more");
        }
        assert_eq!(sessions.list().len(), MOST);
        assert_eq!(sessions.get(ONE), None, "the oldest ones are gone");
        let long = "д".repeat(LONGEST + 1);
        assert_eq!(first_line(&long).chars().count(), LONGEST + 1);
    }
}

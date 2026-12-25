//! A source of the reviews for the tests of the window and of the page of one (G27, G28): what the server answers is set by
//! the test, what the person did is kept.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

use webcyclone_plugin_api::{BoxFuture, hosting::Kind};

use crate::{
    jira::Card,
    log::LogState,
    review::{
        Place, Project, ReviewSource, ReviewState,
        accounts::Account,
        create::{Beginning, NewReview},
        detail::{Act, Detail, Entry, ReviewCommit, ReviewFile, Revisions},
        model::{Filter, Page, Person, Review, Time},
        server::Trouble,
        viewed::Viewed,
    },
};

pub(super) const ADDRESS: &str = "http://localhost:8080";

pub(super) fn person(login: &str, name: &str) -> Person {
    Person {
        id: 7,
        login: login.into(),
        name: name.into(),
    }
}

pub(super) fn logged_in() -> Place {
    Place::LoggedIn(Project {
        account: Account {
            kind: Kind::GitLab,
            address: ADDRESS.into(),
            person: person("ivanova", "Анна Иванова"),
        },
        path: "shop/site".into(),
    })
}

pub(super) fn logged_out() -> Place {
    Place::LoggedOut {
        kind: Kind::GitLab,
        address: ADDRESS.into(),
    }
}

pub(super) fn review(number: u64, title: &str) -> Review {
    Review {
        number,
        title: title.into(),
        author: Person {
            id: 8,
            ..person("petrov", "Пётр Петров")
        },
        source: format!("feature-{number}"),
        target: "main".into(),
        updated: 1_700_000_000,
        address: format!("{ADDRESS}/shop/site/-/merge_requests/{number}"),
        ..Review::default()
    }
}

pub(super) type Asked = (Filter, u32);

pub(super) struct Fake {
    pub(super) place: Mutex<Result<Place, String>>,
    /// What the server answers a login.
    pub(super) login: Mutex<Result<(), Trouble>>,
    pub(super) tokens: Mutex<Vec<(String, String)>>,
    /// The pages of the list; one that is not there is an error of the server.
    pub(super) pages: Mutex<Vec<Page>>,
    pub(super) trouble: Mutex<Option<Trouble>>,
    pub(super) asked: Mutex<Vec<Asked>>,
    /// The readings wait for the news of `gate`.
    pub(super) is_held: AtomicBool,
    pub(super) gate: Arc<LogState>,
    pub(super) state: Arc<ReviewState>,
    // One review.
    pub(super) detail: Mutex<Result<Detail, Trouble>>,
    pub(super) files: Mutex<Vec<ReviewFile>>,
    /// The files of one commit, by its id.
    pub(super) of_a_commit: Mutex<Vec<(String, Vec<ReviewFile>)>>,
    pub(super) commits: Mutex<Vec<ReviewCommit>>,
    pub(super) timeline: Mutex<Vec<Entry>>,
    /// What the person did, and what the server answers.
    pub(super) acts: Mutex<Vec<Act>>,
    pub(super) refusal: Mutex<Option<Trouble>>,
    /// The differences that were opened: the two commits, the files that the tab goes through and the shown one.
    pub(super) diffs: Mutex<Vec<(String, Vec<String>, usize)>>,
    pub(super) opened: Mutex<Vec<(u64, Time)>>,
    pub(super) viewed: Mutex<Viewed>,
    pub(super) people: Mutex<Vec<Person>>,
    /// The issues that Jira has.
    pub(super) cards: Mutex<Vec<Card>>,
    // A new one.
    pub(super) beginning: Mutex<Beginning>,
    pub(super) created: Mutex<Vec<NewReview>>,
    pub(super) left: AtomicUsize,
}

impl Fake {
    pub(super) fn new(place: Place) -> Self {
        Self {
            place: Mutex::new(Ok(place)),
            login: Mutex::new(Ok(())),
            tokens: Mutex::default(),
            pages: Mutex::default(),
            trouble: Mutex::default(),
            asked: Mutex::default(),
            is_held: AtomicBool::new(false),
            gate: LogState::new(),
            state: Arc::default(),
            detail: Mutex::new(Err(Trouble::NotFound)),
            files: Mutex::default(),
            of_a_commit: Mutex::default(),
            commits: Mutex::default(),
            timeline: Mutex::default(),
            acts: Mutex::default(),
            refusal: Mutex::default(),
            diffs: Mutex::default(),
            opened: Mutex::default(),
            viewed: Mutex::default(),
            people: Mutex::default(),
            cards: Mutex::default(),
            beginning: Mutex::default(),
            created: Mutex::default(),
            left: AtomicUsize::new(0),
        }
    }

    /// The answer comes at once, or with the next news of the gate while it is held.
    fn answered<T: Send + 'static>(&self, answer: T) -> BoxFuture<'static, T> {
        let gate = self.is_held.load(Ordering::SeqCst);
        let gate = gate.then(|| (self.gate.clone(), self.gate.seen()));
        Box::pin(async move {
            if let Some((gate, seen)) = gate {
                gate.after(seen).await;
            }
            answer
        })
    }
}

impl ReviewSource for Fake {
    fn place(&self) -> BoxFuture<'static, Result<Place, String>> {
        let place = self.place.lock().unwrap().clone();
        Box::pin(async move { place })
    }

    fn log_in(
        &self,
        _kind: Kind,
        address: String,
        token: String,
    ) -> BoxFuture<'static, Result<(), Trouble>> {
        self.tokens.lock().unwrap().push((address, token));
        let answer = self.login.lock().unwrap().clone();
        if answer.is_ok() {
            *self.place.lock().unwrap() = Ok(logged_in());
            *self.trouble.lock().unwrap() = None;
        }
        Box::pin(async move { answer })
    }

    fn reviews(
        &self,
        _project: &Project,
        filter: &Filter,
        page: u32,
    ) -> BoxFuture<'static, Result<Page, Trouble>> {
        self.asked.lock().unwrap().push((filter.clone(), page));
        let pages = self.pages.lock().unwrap();
        let page = pages.get(page as usize - 1).cloned().unwrap_or_default();
        let answer = match self.trouble.lock().unwrap().clone() {
            Some(trouble) => Err(trouble),
            None => Ok(page),
        };
        self.answered(answer)
    }

    fn detail(
        &self,
        _project: &Project,
        _number: u64,
    ) -> BoxFuture<'static, Result<Detail, Trouble>> {
        self.answered(self.detail.lock().unwrap().clone())
    }

    fn files(
        &self,
        _project: &Project,
        _number: u64,
        commit: Option<&str>,
    ) -> BoxFuture<'static, Result<Vec<ReviewFile>, Trouble>> {
        let files = match commit {
            None => self.files.lock().unwrap().clone(),
            Some(commit) => {
                let all = self.of_a_commit.lock().unwrap();
                let own = all.iter().find(|(id, _)| id == commit);
                own.map(|(_, files)| files.clone()).unwrap_or_default()
            }
        };
        self.answered(Ok(files))
    }

    fn commits(
        &self,
        _project: &Project,
        _number: u64,
    ) -> BoxFuture<'static, Result<Vec<ReviewCommit>, Trouble>> {
        self.answered(Ok(self.commits.lock().unwrap().clone()))
    }

    fn timeline(
        &self,
        _project: &Project,
        _number: u64,
    ) -> BoxFuture<'static, Result<Vec<Entry>, Trouble>> {
        self.answered(Ok(self.timeline.lock().unwrap().clone()))
    }

    fn act(
        &self,
        _project: &Project,
        number: u64,
        act: Act,
    ) -> BoxFuture<'static, Result<(), Trouble>> {
        self.acts.lock().unwrap().push(act);
        let refusal = self.refusal.lock().unwrap().take();
        if refusal.is_none() {
            self.state.changed(number);
        }
        self.answered(refusal.map_or(Ok(()), Err))
    }

    fn people(&self, _project: &Project) -> BoxFuture<'static, Result<Vec<Person>, Trouble>> {
        self.answered(Ok(self.people.lock().unwrap().clone()))
    }

    fn beginning(
        &self,
        _project: &Project,
        source: Option<String>,
        target: Option<String>,
    ) -> BoxFuture<'static, Result<Beginning, Trouble>> {
        let mut beginning = self.beginning.lock().unwrap().clone();
        let new = &mut beginning.new;
        if let Some(source) = source.filter(|source| *source != new.source) {
            new.title = format!("Of {source}");
            new.source = source;
        }
        new.target = target.unwrap_or(std::mem::take(&mut new.target));
        self.answered(Ok(beginning))
    }

    fn template(
        &self,
        _project: &Project,
        name: &str,
    ) -> BoxFuture<'static, Result<String, Trouble>> {
        self.answered(Ok(format!("The text of {name}")))
    }

    fn create(
        &self,
        _project: &Project,
        new: NewReview,
    ) -> BoxFuture<'static, Result<u64, Trouble>> {
        self.created.lock().unwrap().push(new);
        let refusal = self.refusal.lock().unwrap().take();
        self.answered(refusal.map_or(Ok(31), Err))
    }

    fn cards(&self, text: &str) -> BoxFuture<'static, Vec<Card>> {
        let cards = self.cards.lock().unwrap();
        let cards = cards.iter().filter(|card| text.contains(&card.key));
        self.answered(cards.cloned().collect())
    }

    fn open(&self, number: u64) {
        self.opened.lock().unwrap().push((number, 0));
    }

    fn leave_the_new_one(&self) {
        self.left.fetch_add(1, Ordering::SeqCst);
    }

    fn upload(
        &self,
        _project: &Project,
        file: &str,
    ) -> BoxFuture<'static, Result<String, Trouble>> {
        let refusal = self.refusal.lock().unwrap().take();
        let markdown = format!("![{file}](/uploads/{file})");
        self.answered(refusal.map_or(Ok(markdown), Err))
    }

    fn open_diff(&self, revisions: &Revisions, files: &[ReviewFile], at: usize) {
        let between = format!("{}..{}", revisions.base, revisions.head);
        let paths = files.iter().map(|file| file.changed.path.clone());
        let mut diffs = self.diffs.lock().unwrap();
        diffs.push((between, paths.collect(), at));
    }

    fn has_opened(&self, _project: &Project, number: u64, updated: Time) {
        self.opened.lock().unwrap().push((number, updated));
    }

    fn viewed(&self, _project: &Project, number: u64, files: &[ReviewFile]) -> Vec<bool> {
        let viewed = self.viewed.lock().unwrap();
        files.iter().map(|file| viewed.has(number, file)).collect()
    }

    fn set_viewed(&self, _project: &Project, number: u64, files: &[ReviewFile], is_viewed: bool) {
        let mut viewed = self.viewed.lock().unwrap();
        viewed.set(number, files, is_viewed);
    }

    fn state(&self) -> &Arc<ReviewState> {
        &self.state
    }
}

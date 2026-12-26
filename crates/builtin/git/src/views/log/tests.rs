//! The tab Log on Rune (RS-5, GIT-6, UI-24, UI-26) with a source of the test instead of git: what `main` checks of the view
//! of GPUI (`crates/app/tests/builtin/git/log_view.rs`), and what the rows, the bar and the panels of this one draw. The
//! test gives the parts of a reading itself, so it sees what the view does while the rest is not read yet (AR-4).

use std::{
    collections::{BTreeSet, HashMap},
    ops::Range,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use rune::{Color, ElementInfo, Key, KeyEvent, Mods, PhysicalInput, Runtime};
use webcyclone_plugin_api::{BoxFuture, themes::ColorRole};

use super::{
    list::{root_key, signature_key},
    *,
};
use crate::{
    actions::FETCH,
    branch_actions as actions,
    branch_tree::{Current, HEAD, Listing},
    branches::{Local, Remote},
    console::Console,
    history::{self, rewrite},
    jira::Card,
    log::{
        ChangeKind, ChangedFile, Combined, Commit, Date, DateFilter, Details, Fed, Feed, Filter,
        Label, LabelKind, LogState, ObjectId, Part, Reading, References, RootOf, Timestamp,
        TreeRequest,
        about::{Containing, Signature},
        commands::{
            self, CHOOSE_BRANCH, CHOOSE_DATE, CHOOSE_PATHS, CHOOSE_ROOT, CHOOSE_USER,
            FILE_SELECTED, REFRESH, RESET_BRANCH, RESET_DATE, RESET_PATHS, RESET_USER,
            TOGGLE_MATCH_CASE, TOGGLE_REGEX,
        },
        graph::Layout,
        issues::Issues,
    },
    signatures::{self, Signatures, Standing},
    views::{
        GitWindow,
        testing::{
            FakeHost, Stage, a_while, click, double_click, element, focus, found, is_checked,
            is_off, is_selected, label, pictures_in, press, right_click, rows_of, run, settle,
            stage_of, words_of,
        },
    },
};

mod history_of_a_file;
mod look;
mod message;
mod plan;
mod repository_at;

fn id(number: u32) -> ObjectId {
    let mut bytes = [0u8; 20];
    bytes[..4].copy_from_slice(&number.to_be_bytes());
    bytes[19] = 1;
    ObjectId::from_bytes_or_panic(&bytes)
}

/// A reading of the test: the view's end of it is dropped when the view stops reading.
struct Given {
    filter: Filter,
    feed: Arc<Feed>,
    stopped: Arc<AtomicBool>,
}

struct Stops(Arc<AtomicBool>);

impl Drop for Stops {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// What an answer waits for while the test holds it.
#[derive(Default)]
struct Held {
    is_held: AtomicBool,
    waiting: Mutex<Vec<std::task::Waker>>,
}

impl Held {
    fn hold(&self) {
        self.is_held.store(true, Ordering::SeqCst);
    }

    fn let_go(&self) {
        self.is_held.store(false, Ordering::SeqCst);
        let waiting = std::mem::take(&mut *self.waiting.lock().unwrap());
        waiting.into_iter().for_each(std::task::Waker::wake);
    }

    async fn gone(&self) {
        std::future::poll_fn(|context| match self.is_held.load(Ordering::SeqCst) {
            true => {
                self.waiting.lock().unwrap().push(context.waker().clone());
                std::task::Poll::Pending
            }
            false => std::task::Poll::Ready(()),
        })
        .await;
    }
}

/// The hashes in a message, with their places.
type Hashes = Vec<(Range<usize>, ObjectId)>;

/// The source of the test: the readings the view started, the references the test sets, the details of any commit at
/// once, what the view opened and what it keeps for the next start.
struct Fake {
    state: Arc<LogState>,
    readings: Mutex<Vec<Given>>,
    refs: Mutex<Arc<References>>,
    /// While it is held, the references that are asked for do not come.
    held: Arc<Held>,
    /// The commits have a file that is deleted, the last of its folder.
    deleted: AtomicBool,
    branches: Mutex<Option<Result<Listing, String>>>,
    opened: Mutex<Vec<String>>,
    jumped: Mutex<Vec<String>>,
    kept: Mutex<HashMap<String, String>>,
    parents: Mutex<usize>,
    signatures: Mutex<Signatures>,
    /// The commits whose signatures were asked for, each time.
    checked: Mutex<Vec<Vec<ObjectId>>>,
    /// The commits that have a message and files of their own, by their numbers.
    own: Mutex<HashMap<u32, (String, Vec<ChangedFile>)>>,
    /// The commits whose details were read, one after the other.
    read: Mutex<Vec<u32>>,
    /// The numbers of tasks, and the addresses that were opened (G13).
    issues: Mutex<Arc<Issues>>,
    urls: Mutex<Vec<String>>,
    /// The hashes in the messages of commits.
    hashes: Mutex<HashMap<u32, Hashes>>,
    /// What is known of any commit; with a signature all of them are signed.
    containing: Mutex<Option<Containing>>,
    signature: Mutex<Option<Signature>>,
    /// The issues of Jira that are known (G55): a message has the ones it names.
    cards: Mutex<Vec<Card>>,
    /// What was asked: `containing 1`.
    looked_up: Mutex<Vec<String>>,
    /// The commands of files (G14): `git.log-file-get 1..2 src/a.ts`.
    ran_on_files: Mutex<Vec<String>>,
    /// The file whose history this is (G15), and the source of the history that is asked for next.
    file: OnceLock<AskedFile>,
    history: Mutex<Option<Arc<Fake>>>,
    /// The commits that the history of a file shows in the log.
    shown_in_log: Mutex<Vec<String>>,
    /// The files of a merge against each of its parents, the same ones when nothing is given (G43).
    against_parents: Mutex<Vec<Vec<ChangedFile>>>,
    /// The files that a command was run with: `git.log-files-revert 1: a.ts b.ts`.
    changed: Mutex<Vec<String>>,
    /// What the folders of the project have at any commit (G43), and the ones that were read.
    folders: Mutex<HashMap<String, Vec<(String, bool)>>>,
    read_folders: Mutex<Vec<String>>,
    /// The plans that were started (G11).
    rewritten: Mutex<Vec<Rewrite>>,
    /// A press on a branch goes to its commit (G44).
    goes_to_branches: AtomicBool,
    /// The name of the person (G45).
    me: Mutex<Option<String>>,
}

/// The number of a commit of the test.
fn number(id: &ObjectId) -> u32 {
    let bytes = id.as_bytes();
    u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

impl Fake {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: LogState::new(),
            readings: Mutex::default(),
            refs: Mutex::default(),
            held: Arc::default(),
            deleted: AtomicBool::new(false),
            branches: Mutex::default(),
            opened: Mutex::default(),
            jumped: Mutex::default(),
            kept: Mutex::default(),
            parents: Mutex::new(1),
            own: Mutex::default(),
            read: Mutex::default(),
            issues: Mutex::default(),
            urls: Mutex::default(),
            hashes: Mutex::default(),
            containing: Mutex::default(),
            signature: Mutex::default(),
            cards: Mutex::default(),
            looked_up: Mutex::default(),
            ran_on_files: Mutex::default(),
            file: OnceLock::new(),
            history: Mutex::default(),
            shown_in_log: Mutex::default(),
            against_parents: Mutex::default(),
            changed: Mutex::default(),
            folders: Mutex::default(),
            read_folders: Mutex::default(),
            rewritten: Mutex::default(),
            goes_to_branches: AtomicBool::new(false),
            me: Mutex::default(),
            signatures: Mutex::default(),
            checked: Mutex::default(),
        })
    }

    /// The commit has this message and changes these files.
    fn commit_has(&self, commit: u32, message: &str, files: &[(ChangeKind, &str)]) {
        let files = files.iter().map(|(kind, path)| ChangedFile {
            kind: *kind,
            path: (*path).to_owned(),
            old_path: None,
        });
        let own = (message.to_owned(), files.collect());
        self.own.lock().unwrap().insert(commit, own);
    }

    fn readings(&self) -> usize {
        self.readings.lock().unwrap().len()
    }

    fn filter(&self, reading: usize) -> Filter {
        self.readings.lock().unwrap()[reading].filter.clone()
    }

    fn is_stopped(&self, reading: usize) -> bool {
        let readings = self.readings.lock().unwrap();
        readings[reading].stopped.load(Ordering::SeqCst)
    }

    /// Gives something to the reading the view started last.
    fn give(&self, fed: Fed) {
        let feed = self.readings.lock().unwrap().last().unwrap().feed.clone();
        feed.send(fed);
    }

    /// The reading the view started last begins, with the references `refs`.
    fn start(&self, refs: Arc<References>) {
        let tips = refs.tips(self.state.filter().branch.as_deref());
        let zone = Zone::UTC;
        self.give(Fed::Start { refs, tips, zone });
    }

    fn give_parts(&self, parts: impl IntoIterator<Item = Part>) {
        for part in parts {
            self.give(Fed::Part(part));
        }
    }

    fn done(&self) {
        let took = Duration::ZERO;
        self.give(Fed::Done { took });
        let feed = self.readings.lock().unwrap().last().unwrap().feed.clone();
        feed.close();
    }

    /// The whole of a linear history `from..to`, whose first commit is the one of `main`.
    fn give_all(&self, from: u32, to: u32) {
        self.start(refs(from));
        self.give_parts(parts(from, to, 1_000));
        self.done();
    }

    fn kept(&self, key: &str) -> Option<String> {
        self.kept.lock().unwrap().get(key).cloned()
    }
}

impl LogSource for Fake {
    fn read(&self, filter: &Filter) -> Reading {
        let feed = Arc::new(Feed::default());
        let stopped = Arc::new(AtomicBool::new(false));
        self.readings.lock().unwrap().push(Given {
            filter: filter.clone(),
            feed: feed.clone(),
            stopped: stopped.clone(),
        });
        Reading::new(feed, Box::new(Stops(stopped)))
    }

    fn refs(&self) -> BoxFuture<'static, Option<Arc<References>>> {
        let refs = self.refs.lock().unwrap().clone();
        let held = self.held.clone();
        Box::pin(async move {
            held.gone().await;
            Some(refs)
        })
    }

    fn details(&self, commit: ObjectId) -> BoxFuture<'static, Result<Details, String>> {
        let file = |kind, path: &str, old_path: Option<&str>| ChangedFile {
            kind,
            path: path.into(),
            old_path: old_path.map(str::to_owned),
        };
        let parents = *self.parents.lock().unwrap();
        let mut files = vec![
            file(ChangeKind::Modified, "src/a.ts", None),
            file(ChangeKind::Added, "src/views/b.ts", None),
            file(ChangeKind::Renamed, "c.ts", Some("old/c.ts")),
        ];
        if self.deleted.load(Ordering::SeqCst) {
            files.push(file(ChangeKind::Deleted, "gone.ts", None));
        }
        let mut message = format!("Message of {}\n\nMore", commit.to_hex_with_len(6));
        let own = self.own.lock().unwrap().get(&number(&commit)).cloned();
        if let Some(own) = own {
            (message, files) = own;
        }
        self.read.lock().unwrap().push(number(&commit));
        let hashes = self.hashes.lock().unwrap().get(&number(&commit)).cloned();
        let is_signed = self.signature.lock().unwrap().is_some();
        let of_a_merge = self.against_parents.lock().unwrap().clone();
        let against_parents = match parents {
            0 | 1 => Vec::new(),
            _ if of_a_merge.is_empty() => vec![files.clone(); parents],
            _ => of_a_merge,
        };
        Box::pin(async move {
            Ok(Details {
                id: commit,
                parents: (0..parents as u32).map(id).collect(),
                author: "Анна".into(),
                email: "anna@example.org".into(),
                time: 1_700_000_000,
                committer: None,
                message,
                hashes: hashes.unwrap_or_default(),
                is_signed,
                files,
                against_parents,
            })
        })
    }

    fn signatures(&self, commits: Vec<ObjectId>) -> BoxFuture<'static, Signatures> {
        self.checked.lock().unwrap().push(commits);
        let signatures = self.signatures.lock().unwrap().clone();
        Box::pin(async move { signatures })
    }

    fn issues(&self) -> Arc<Issues> {
        self.issues.lock().unwrap().clone()
    }

    fn open_url(&self, url: &str) -> BoxFuture<'static, ()> {
        self.urls.lock().unwrap().push(url.to_owned());
        Box::pin(async {})
    }

    fn rewrite(&self, planned: Rewrite) {
        self.rewritten.lock().unwrap().push(planned);
    }

    fn files_at(
        &self,
        commit: ObjectId,
        folder: &str,
    ) -> BoxFuture<'static, Result<Vec<(String, bool)>, String>> {
        let read = format!("{}:{folder}", number(&commit));
        self.read_folders.lock().unwrap().push(read);
        let entries = self.folders.lock().unwrap().get(folder).cloned();
        Box::pin(async move { entries.ok_or_else(|| "no such folder".to_owned()) })
    }

    fn change_files(&self, command: &str, files: &[Combined]) -> BoxFuture<'static, ()> {
        let commits: BTreeSet<u32> = files.iter().map(|file| number(&file.newest)).collect();
        let paths = files.iter().map(|file| match &file.parent {
            Some(parent) => format!("{}@{}", file.file.path, number(parent)),
            None => file.file.path.clone(),
        });
        let paths: Vec<String> = paths.collect();
        let ran = format!("{command} {commits:?}: {}", paths.join(" "));
        self.changed.lock().unwrap().push(ran);
        Box::pin(async {})
    }

    fn me(&self) -> BoxFuture<'static, Option<String>> {
        let me = self.me.lock().unwrap().clone();
        Box::pin(async move { me })
    }

    fn goes_to_branches(&self) -> bool {
        self.goes_to_branches.load(Ordering::SeqCst)
    }

    fn file(&self) -> Option<&AskedFile> {
        self.file.get()
    }

    fn history_of(&self, asked: &AskedFile) -> Option<Arc<dyn LogSource>> {
        let history = self.history.lock().unwrap().clone()?;
        history.file.set(asked.clone()).unwrap();
        Some(history)
    }

    fn show_commit(&self, commit: String) {
        match self.file() {
            Some(_) => self.shown_in_log.lock().unwrap().push(commit),
            None => self.state.select(commit),
        }
    }

    fn run_on_file(&self, command: &str, combined: &Combined) -> BoxFuture<'static, ()> {
        let (oldest, newest) = (number(&combined.oldest), number(&combined.newest));
        let ran = format!("{command} {oldest}..{newest} {}", combined.file.path);
        self.ran_on_files.lock().unwrap().push(ran);
        Box::pin(async {})
    }

    fn containing(&self, commit: ObjectId) -> BoxFuture<'static, Option<Containing>> {
        let asked = format!("containing {}", number(&commit));
        self.looked_up.lock().unwrap().push(asked);
        let containing = self.containing.lock().unwrap().clone();
        Box::pin(async move { containing })
    }

    fn signature(&self, commit: ObjectId) -> BoxFuture<'static, Option<Signature>> {
        let asked = format!("signature {}", number(&commit));
        self.looked_up.lock().unwrap().push(asked);
        let signature = self.signature.lock().unwrap().clone();
        Box::pin(async move { signature })
    }

    fn cards(&self, message: &str) -> BoxFuture<'static, Option<Vec<Card>>> {
        let mut cards = self.cards.lock().unwrap().clone();
        cards.retain(|card| message.contains(&card.key));
        Box::pin(async move { Some(cards) })
    }

    fn state(&self) -> &Arc<LogState> {
        &self.state
    }

    fn open_diff(&self, files: &[Combined], at: usize) {
        let Combined {
            file,
            oldest,
            newest,
            ..
        } = &files[at];
        let mut opened = format!("{} {}", newest.to_hex_with_len(6), file.path);
        if oldest != newest {
            opened = format!("{}..{} {}", number(oldest), number(newest), file.path);
        }
        self.opened.lock().unwrap().push(opened);
    }

    fn jump_to_source(&self, _: u8, path: &str) {
        self.jumped.lock().unwrap().push(path.to_owned());
    }

    fn absolute_path(&self, _: u8, path: &str) -> Option<String> {
        Some(format!("/work/{path}"))
    }

    fn root_name(&self, root: u8) -> Option<String> {
        Some(match root {
            0 => "work".into(),
            root => format!("inner {root}"),
        })
    }

    fn branches(&self) -> BoxFuture<'static, Option<Result<Listing, String>>> {
        let branches = self.branches.lock().unwrap().clone();
        Box::pin(async move { branches })
    }

    fn remembered(&self, key: &str) -> Option<String> {
        self.kept(key)
    }

    fn remember(&self, key: &str, value: Option<String>) {
        let mut kept = self.kept.lock().unwrap();
        match value {
            Some(value) => kept.insert(key.to_owned(), value),
            None => kept.remove(key),
        };
    }
}

fn branch_label(kind: LabelKind, name: &str) -> Label {
    Label {
        kind,
        name: name.into(),
    }
}

/// The references of the test: `main` on the first commit.
fn refs(first: u32) -> Arc<References> {
    let current = vec![branch_label(LabelKind::Current, "main")];
    Arc::new(References {
        labels: HashMap::from([(id(first), current)]),
        names: vec![("refs/heads/main".into(), id(first))],
        head: Some(id(first)),
        roots: Vec::new(),
    })
}

/// Commits `from..to` of a linear history by parts of `size`, with their graph; commit `n` is `id(n)`, its parent
/// `id(n + 1)`.
fn parts(from: u32, to: u32, size: usize) -> Vec<Part> {
    let mut layout = Layout::default();
    let mut parts = Vec::new();
    let mut commits = Vec::new();
    for number in from..to {
        let parents: Vec<u32> = (number + 1 < to)
            .then_some(number + 1)
            .into_iter()
            .collect();
        layout.push(number, &parents);
        commits.push(Commit {
            id: id(number),
            subject: format!("commit {number}").into(),
            author: 0,
            time: 1_700_000_000 + i64::from(number),
            merge: false,
            signed: false,
            root: 0,
            is_current: false,
        });
        if commits.len() == size || number + 1 == to {
            let authors = match parts.is_empty() {
                true => vec!["Анна".to_owned()],
                false => Vec::new(),
            };
            parts.push(Part {
                commits: std::mem::take(&mut commits),
                graph: Some(layout.take()),
                authors,
            });
        }
    }
    parts
}

/// The commits of [`parts`] as a filter gives them: flat.
fn flat(from: u32, to: u32) -> Part {
    let mut part = parts(from, to, 1_000).remove(0);
    part.graph = None;
    part
}

/// The branches of the test: `main` with its upstream, `feature/login`, two branches of `origin` and a tag.
fn listing() -> Listing {
    let local = |name: &str, upstream: Option<&str>, ahead_behind| Local {
        name: name.into(),
        upstream: upstream.map(str::to_owned),
        ahead_behind,
    };
    let remote = |branch: &str| Remote {
        name: format!("origin/{branch}"),
        remote: "origin".into(),
        branch: branch.into(),
    };
    Listing {
        current: Current::Branch("main".into()),
        local: vec![
            local("feature/login", None, None),
            local("main", Some("origin/main"), Some((3, 2))),
        ],
        remote: vec![remote("fix"), remote("main")],
        remotes: vec!["origin".into()],
        tags: vec!["v1.0".into()],
        ..Listing::default()
    }
}

const MAIN: &str = "refs/heads/main";
const LOGIN: &str = "refs/heads/feature/login";
const FOLDER: &str = "folder:local:feature";

struct Opened {
    rt: Runtime<Stage>,
    host: Rc<FakeHost>,
    source: Arc<Fake>,
}

/// The window Git with the focus in the commits.
fn open(source: &Arc<Fake>) -> Opened {
    open_of(source, (1200., 500.), false)
}

fn open_of(source: &Arc<Fake>, size: (f32, f32), dark: bool) -> Opened {
    let view = Rc::new(GitWindow::new(source.clone(), Console::new()));
    let (mut rt, host) = stage_of(view, size, dark);
    focus(&mut rt, LIST);
    let source = source.clone();
    Opened { rt, host, source }
}

/// The window with `count` commits, all read, and the branches of the test.
fn open_with(count: u32, size: (f32, f32), dark: bool) -> Opened {
    let source = Fake::new();
    *source.branches.lock().unwrap() = Some(Ok(listing()));
    let mut window = open_of(&source, size, dark);
    source.give_all(0, count);
    window.settle();
    window
}

impl Opened {
    /// What the test gave is drawn, and what a button asked for after the focus came is done.
    fn settle(&mut self) {
        settle(&mut self.rt, 2 + usize::from(FRAMES_TO_FOCUS));
    }

    fn press(&mut self, keys: &[Key]) {
        for key in keys {
            press(&mut self.rt, key.clone());
        }
        self.settle();
    }

    fn click(&mut self, key: &str) {
        click(&mut self.rt, key);
        self.settle();
    }

    fn status(&self) -> String {
        element(&self.rt, STATUS).text.unwrap_or_default()
    }

    /// The row of the selected commit, among the ones that are drawn.
    fn selected(&self) -> Option<usize> {
        let rows = rows_of(&self.rt, LIST).into_iter();
        let mut selected = rows.filter_map(|row| {
            let key = row.key?;
            let index = key.strip_prefix("git-log-commit-")?.parse().ok()?;
            is_selected(&self.rt, &key).then_some(index)
        });
        let row = selected.next();
        assert!(selected.next().is_none(), "one row is selected");
        row
    }

    fn element(&self) -> Option<String> {
        self.rt.state.view.element()
    }

    /// The rows of the selected commits that are drawn (G10).
    fn all_selected(&self) -> Vec<usize> {
        let keys = rows_of(&self.rt, LIST)
            .into_iter()
            .filter_map(|row| row.key);
        let selected = keys.filter(|key| is_selected(&self.rt, key));
        let rows = selected.filter_map(|key| key.strip_prefix("git-log-commit-")?.parse().ok());
        rows.collect()
    }

    /// The commit that a command of one gets, and the ones that a command of several gets, by their numbers.
    fn chosen(&self) -> (Option<u32>, Vec<u32>) {
        let several = self.rt.state.view.elements().into_iter();
        let several = several.map(|id| number(&ObjectId::from_hex(id.as_bytes()).unwrap()));
        let one = self.selected_commit();
        (one.map(|id| number(&id)), several.collect())
    }

    /// A press on a commit with modifiers held.
    fn press_with(&mut self, mods: Mods, row: usize) {
        self.rt.physical_input(PhysicalInput::Modifiers(mods));
        self.click(&commit_key(row));
        let none = PhysicalInput::Modifiers(Mods::default());
        self.rt.physical_input(none);
    }

    fn press_shift(&mut self, key: Key) {
        self.rt.key(KeyEvent { key, mods: SHIFT });
        self.settle();
    }

    fn selected_commit(&self) -> Option<ObjectId> {
        let id = self.element()?;
        ObjectId::from_hex(id.as_bytes()).ok()
    }

    /// The row of a commit as it reads: the subject, the labels in brackets, the author.
    fn row(&self, index: usize) -> String {
        let words = |key: String| words_of(&self.rt, &element(&self.rt, &key)).join("] [");
        let labels = match found(&self.rt, &labels_key(index)) {
            Some(_) => format!(" [{}]", words(labels_key(index))),
            None => String::new(),
        };
        let author = words(author_key(index));
        format!("{}{labels} — {author}", words(subject_key(index)))
    }

    /// The rows of a tree as they read: two spaces for each level, the arrow, the texts from the left.
    fn tree(&self, list: &str) -> Vec<String> {
        let rows = rows_of(&self.rt, list).into_iter();
        let rows = rows.map(|row| {
            let arrow = match row.expanded {
                Some(true) => "v ",
                Some(false) => "> ",
                None => "",
            };
            let indent = "  ".repeat(row.level.unwrap_or(1) as usize - 1);
            format!("{indent}{arrow}{}", words_of(&self.rt, &row).join(" "))
        });
        rows.collect()
    }

    /// The key of the element with the focus.
    fn focused(&self) -> Option<String> {
        let mut elements = self.rt.elements().into_iter();
        elements.find(|element| element.focused)?.key
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        element(&self.rt, key).rect
    }

    fn copied(&mut self) -> Option<String> {
        self.rt.take_copy_request().as_deref().map(str::to_owned)
    }

    fn type_text(&mut self, text: &str) {
        for sign in text.chars() {
            press(&mut self.rt, Key::Text(sign.to_string()));
        }
    }

    fn drag(&mut self, key: &str, by: f32) {
        let (x, y) = self.rt.find(key).expect("the edge");
        self.rt.pointer_down(x, y);
        for step in 1..=5 {
            self.rt.pointer_move(x + by * step as f32 / 5., y);
            self.rt.frame(1. / 60.);
        }
        self.rt.pointer_up(x + by, y);
        self.settle();
    }
}

fn right(rect: [f32; 4]) -> f32 {
    rect[0] + rect[2]
}

fn bottom(rect: [f32; 4]) -> f32 {
    rect[1] + rect[3]
}

/// AR-4, GIT-6: the window is there at once and draws frames while nothing is read; the first part shows with the first row
/// selected and its commit in the panel while the rest is read; the status says how far it is.
#[test]
fn rs5_ar4_git6_the_first_rows_show_while_the_rest_is_read() {
    let source = Fake::new();
    let mut window = open(&source);
    assert_eq!(source.readings(), 1, "reading at once");
    window.settle();
    assert_eq!(window.status(), "0 commits, reading…");
    assert!(found(&window.rt, &commit_key(0)).is_none());
    let mut given = parts(0, 2_100, 100).into_iter();
    source.start(refs(0));
    source.give(Fed::Part(given.next().unwrap()));
    window.settle();
    assert_eq!(window.status(), "100 commits, reading…");
    assert_eq!(window.selected(), Some(0));
    assert_eq!(window.row(0), "commit 0 [main] — Анна");
    assert_eq!(window.row(1), "commit 1 — Анна");
    let panel = words_of(&window.rt, &element(&window.rt, PANEL)).join("\n");
    assert!(panel.contains("Message of 000000"), "{panel}");
    assert!(
        panel.contains("Анна <anna@example.org>, 2023-11-14 22:13"),
        "{panel}"
    );
    source.give_parts(given);
    source.done();
    window.settle();
    window.settle();
    assert_eq!(window.status(), "2100 commits");
    assert!(
        rows_of(&window.rt, LIST).len() < 60,
        "the rows in sight only"
    );
}

/// GIT-6: the keys move in the log and in the files of the commit: the arrows, Page Up and Page Down, End, Home; Enter goes
/// to the files, Enter on a file opens its difference against the first parent, Left goes back.
#[test]
fn rs5_git6_the_keys_move_in_the_log_and_in_the_files() {
    let mut window = open_with(500, (1200., 500.), false);
    let in_sight = |window: &Opened, row: usize| {
        let (list, row) = (window.rect(LIST), window.rect(&commit_key(row)));
        assert!(
            row[1] >= list[1] - 0.5 && bottom(row) <= bottom(list) + 0.5,
            "{row:?} in {list:?}"
        );
    };
    window.press(&[Key::Down, Key::Down, Key::Down]);
    assert_eq!(window.selected(), Some(3));
    window.press(&[Key::Up]);
    assert_eq!(window.selected(), Some(2));
    let page = (window.rect(LIST)[3] / COMMIT_ROW) as usize - 1;
    window.press(&[Key::PageDown]);
    assert_eq!(window.selected(), Some(2 + page));
    in_sight(&window, 2 + page);
    window.press(&[Key::PageDown, Key::PageUp]);
    assert_eq!(window.selected(), Some(2 + page));
    window.press(&[Key::End]);
    assert_eq!(window.selected(), Some(499));
    in_sight(&window, 499);
    window.press(&[Key::Home]);
    assert_eq!(window.selected(), Some(0));
    in_sight(&window, 0);
    // The files are a tree: the root, `src` with `views/b.ts` and `a.ts`, then `c.ts`; the first file is selected.
    window.press(&[Key::Enter]);
    assert_eq!(window.focused().as_deref(), Some(FILES));
    window.press(&[Key::Down, Key::Enter]);
    assert_eq!(*window.source.opened.lock().unwrap(), ["000000 src/a.ts"]);
    window.press(&[Key::Left]);
    assert_eq!(window.focused().as_deref(), Some(LIST));
    window.press(&[Key::Enter]);
    assert_eq!(window.focused().as_deref(), Some(FILES));
    window.press(&[Key::End, Key::Enter]);
    let opened = window.source.opened.lock().unwrap().last().cloned();
    assert_eq!(opened.as_deref(), Some("000000 c.ts"));
    // The mouse: a press selects a commit, two go on to its files.
    click(&mut window.rt, &commit_key(3));
    assert_eq!(window.selected(), Some(3));
    assert_eq!(window.focused().as_deref(), Some(LIST));
    double_click(&mut window.rt, &commit_key(1));
    assert_eq!(window.selected(), Some(1));
    assert_eq!(window.focused().as_deref(), Some(FILES));
}

/// GIT-6, AR-4: when the references move, the log is read again into the side: no frame is without the rows, they stay until
/// the new reading has the selected commit and the one at the top, then the selection and the place are the same commits;
/// the older reading is stopped. A label that moves without a new commit is taken without a reading.
#[test]
fn rs5_git6_a_new_reading_keeps_the_place_and_the_selection() {
    let source = Fake::new();
    *source.refs.lock().unwrap() = refs(1);
    let mut window = open(&source);
    source.start(refs(1));
    source.give_parts(parts(1, 3_001, 1_000));
    source.done();
    window.settle();
    for _ in 0..80 {
        window.press(&[Key::PageDown]);
    }
    let selected = window.selected_commit().unwrap();
    let row = window.selected().expect("in sight");
    // The person scrolls on by some points: the selected row is not at an edge.
    let list = window.rect(LIST);
    window.rt.wheel_xy(list[0] + 40., list[1] + 40., 0., 29.);
    window.settle();
    let place = window.rect(&commit_key(row))[1];

    // A label only: no reading, the row has it.
    let mut moved = (*refs(1)).clone();
    let topic = branch_label(LabelKind::Local, "topic");
    moved.labels.insert(selected, vec![topic]);
    *source.refs.lock().unwrap() = Arc::new(moved);
    source.state.repository_changed();
    window.settle();
    assert_eq!(source.readings(), 1);
    assert_eq!(
        window.row(row),
        format!("commit {} [topic] — Анна", row + 1)
    );

    // A new commit on top.
    *source.refs.lock().unwrap() = refs(0);
    source.state.repository_changed();
    let frames = |window: &mut Opened, count: usize| {
        for _ in 0..8 {
            window.rt.frame(1. / 60.);
            assert_eq!(window.selected_commit(), Some(selected));
            assert!(
                rows_of(&window.rt, LIST).len() > 10,
                "no frame without the rows"
            );
            assert!(
                window.status().starts_with(&count.to_string()),
                "{}",
                window.status()
            );
        }
    };
    frames(&mut window, 3_000);
    assert_eq!(source.readings(), 2, "read again");
    source.start(refs(0));
    let mut given = parts(0, 3_001, 100).into_iter();
    source.give(Fed::Part(given.next().unwrap()));
    frames(&mut window, 3_000);
    source.give_parts(given.by_ref().take(20));
    window.settle();
    window.settle();
    assert_eq!(window.status(), "2100 commits, reading…");
    assert_eq!(window.selected_commit(), Some(selected));
    assert_eq!(window.selected(), Some(row + 1), "one row lower");
    let now = window.rect(&commit_key(row + 1))[1];
    assert!((now - place).abs() < 0.5, "{place} → {now}");

    // Another change while it reads: the reading is stopped, a newer one starts.
    source.state.reload();
    window.settle();
    assert_eq!(source.readings(), 3);
    assert!(source.is_stopped(1) && !source.is_stopped(2));
    assert_eq!(
        window.selected_commit(),
        Some(selected),
        "Refresh keeps it too"
    );
}

/// GIT-6, AR-4: a reading that starts after the look of a frame — the references moved, the filters went — is heard when
/// its first part comes later, with nothing else to wake the window.
#[test]
fn rs5_ar4_a_reading_that_starts_late_is_heard() {
    let source = Fake::new();
    *source.refs.lock().unwrap() = refs(0);
    let mut window = open(&source);
    source.give_all(0, 20);
    window.settle();
    // The references come when nothing else wakes the window: the reading starts at the end of that look.
    *source.refs.lock().unwrap() = refs(100);
    source.held.hold();
    source.state.repository_changed();
    window.settle();
    a_while(&mut window.rt);
    assert_eq!(source.readings(), 1, "the references are not there yet");
    source.held.let_go();
    window.settle();
    assert_eq!(source.readings(), 2, "the log starts elsewhere");
    a_while(&mut window.rt);
    source.give_all(100, 130);
    window.settle();
    assert_eq!(window.status(), "30 commits");
    // A commit that the filter leaves out: the filters go at the end of the look.
    source.state.set_author(Some("Анна".into()));
    window.settle();
    source.start(refs(100));
    source.give(Fed::Part(flat(100, 103)));
    source.done();
    window.settle();
    source.state.select(id(120).to_string());
    window.settle();
    assert_eq!(source.readings(), 4, "without the filters");
    a_while(&mut window.rt);
    source.give_all(100, 130);
    window.settle();
    assert_eq!(window.selected_commit(), Some(id(120)));
}

/// GIT-6: while the log is read again the person goes on in it: the place they have when the new rows come is the one that
/// is kept, not the one they had when the reading began.
#[test]
fn rs5_git6_the_person_moves_while_the_log_is_read_again() {
    let mut window = open_with(400, (1200., 500.), false);
    window.source.state.reload();
    window.settle();
    window.press(&[Key::Down, Key::Down, Key::Down, Key::Down]);
    assert_eq!(window.selected_commit(), Some(id(4)));
    window.source.give_all(0, 400);
    window.settle();
    assert_eq!(window.selected_commit(), Some(id(4)));
    assert_eq!(window.status(), "400 commits");
}

/// GIT-6: the filters come from the commands of the lists: another branch is read with its filter and shown from its first
/// row; the commits of an author are a flat list without the graph; the buttons run the commands that show the lists of the
/// core (UI-4, UI-26).
#[test]
fn rs5_git6_the_filters_come_from_the_commands() {
    let source = Fake::new();
    let mut window = open(&source);
    source.start(refs(0));
    source.give_parts(parts(0, 50, 50));
    window.settle();
    let with_graph = window.rect(&subject_key(0))[0];
    source.state.set_branch(Some("refs/heads/topic".into()));
    window.settle();
    assert_eq!(source.readings(), 2);
    assert_eq!(source.filter(1).branch.as_deref(), Some("refs/heads/topic"));
    assert!(source.is_stopped(0));
    assert_eq!(window.status(), "0 commits, reading…", "another list");
    source.state.set_author(Some("Анна".into()));
    window.settle();
    source.start(refs(0));
    source.give(Fed::Part(flat(10, 20)));
    window.settle();
    assert_eq!(source.filter(2).author.as_deref(), Some("Анна"));
    assert_eq!(window.row(0), "commit 10 — Анна");
    assert_eq!(window.selected(), Some(0));
    let flat = window.rect(&subject_key(0))[0];
    assert!(flat < with_graph, "no graph: {flat} of {with_graph}");
    assert_eq!(window.status(), "10 commits found, searching…");
    window.host.take_ran();
    for command in [CHOOSE_BRANCH, CHOOSE_USER, CHOOSE_DATE, CHOOSE_PATHS] {
        window.click(&filter_key(command));
        assert_eq!(window.host.take_ran(), [command]);
    }
}

/// G51, GT-179: of several repositories each commit has a stripe with the color and the name of its own, its menu names the
/// branch of that one, and the bar has their filter, also while the log is read; of the only one there is none of it.
#[test]
fn g51_gt179_the_rows_say_their_repository() {
    let source = Fake::new();
    let mut window = open_of(&source, (1400., 500.), false);
    let filter = |window: &Opened| label(&window.rt, &filter_key(CHOOSE_ROOT));
    let read = |window: &mut Opened, roots: Vec<RootOf>| {
        let mut refs = (*refs(0)).clone();
        refs.roots = roots;
        source.start(Arc::new(refs));
        let mut part = parts(0, 4, 4).remove(0);
        part.commits[1].root = 1;
        source.give(Fed::Part(part));
        source.done();
        window.settle();
    };
    let root = |name: &str, head: u32| RootOf {
        name: name.into(),
        place: name.into(),
        head: Some(id(head)),
        current: Some(format!("of-{name}")),
    };
    read(&mut window, vec![root("shop", 0), root("ui", 1)]);
    let names = |window: &Opened| [0, 1, 2].map(|row| label(&window.rt, &root_key(row)));
    let expected = ["shop", "ui", "shop"].map(|name| Some(name.to_owned()));
    assert_eq!(names(&window), expected);
    let color = |row: usize| element(&window.rt, &root_key(row)).fill;
    assert_ne!(color(0), color(1));
    assert_eq!(color(0), color(2));
    let spoken = label(&window.rt, &commit_key(1)).unwrap();
    assert!(spoken.starts_with("ui: commit 1"), "{spoken}");
    right_click(&mut window.rt, &commit_key(1));
    let menu = format!("{:?}", window.host.take_menu_lines());
    assert!(
        menu.contains("of-ui") && !menu.contains("of-shop"),
        "{menu}"
    );

    assert_eq!(filter(&window).as_deref(), Some("Repository"));
    source.state.set_root(Some("ui".into()));
    window.settle();
    assert_eq!(filter(&window).as_deref(), Some("Repository: ui"));
    source.state.set_root(None);
    window.settle();
    assert_eq!(filter(&window).as_deref(), Some("Repository"));
    read(&mut window, Vec::new());
    assert_eq!(names(&window), [None, None, None]);
    assert_eq!(filter(&window), None);
}

/// UI-26: a filter that is chosen is written on its button, with a "×" that resets it by its command; without one there is
/// the name of the filter with an arrow and no "×".
#[test]
fn rs5_ui26_a_chosen_filter_is_on_its_button_and_has_its_reset() {
    let mut window = open_with(20, (1400., 500.), false);
    let all = [
        (CHOOSE_BRANCH, RESET_BRANCH, "Branch"),
        (CHOOSE_USER, RESET_USER, "User"),
        (CHOOSE_DATE, RESET_DATE, "Date"),
        (CHOOSE_PATHS, RESET_PATHS, "Paths"),
    ];
    for (choose, reset, name) in all {
        assert_eq!(
            label(&window.rt, &filter_key(choose)).as_deref(),
            Some(name)
        );
        assert!(found(&window.rt, &reset_key(reset)).is_none(), "{name}");
    }
    let day = |day: i8| Some(Date::constant(2026, 12, day));
    let date = |since, until| Some(DateFilter::Between { since, until });
    let state = window.source.state.clone();
    state.set_branch(Some("refs/remotes/origin/fix".into()));
    state.set_author(Some("Анна".into()));
    state.set_date(date(day(1), day(15)));
    state.set_path(Some("src/views".into()));
    window.settle();
    let chosen = [
        "Branch: origin/fix",
        "User: Анна",
        "Date: 2026-12-01 – 2026-12-15",
        "Paths: src/views",
    ];
    for ((choose, reset, name), chosen) in all.into_iter().zip(chosen) {
        assert_eq!(
            label(&window.rt, &filter_key(choose)).as_deref(),
            Some(chosen)
        );
        let cross = label(&window.rt, &reset_key(reset));
        assert_eq!(cross, Some(format!("Reset {name}")));
        window.host.take_ran();
        window.click(&reset_key(reset));
        assert_eq!(window.host.take_ran(), [reset]);
    }
    let dates = [
        (date(day(1), None), "Date: since 2026-12-01"),
        (date(None, day(2)), "Date: until 2026-12-02"),
        (date(day(3), day(3)), "Date: 2026-12-03"),
        (Some(DateFilter::Last7Days), "Date: Last 7 Days"),
    ];
    for (date, words) in dates {
        state.set_date(date);
        window.settle();
        let button = label(&window.rt, &filter_key(CHOOSE_DATE));
        assert_eq!(button.as_deref(), Some(words));
    }
}

/// GIT-6: an annotation of the editor asks for a commit that is not read yet: it is selected and in the middle when it
/// comes; one that the filter does not have makes the log show every branch.
#[test]
fn rs5_git6_an_annotation_selects_its_commit_once_it_is_read() {
    let source = Fake::new();
    let mut window = open(&source);
    source.start(refs(0));
    let mut given = parts(0, 3_000, 1_000).into_iter();
    source.give(Fed::Part(given.next().unwrap()));
    window.settle();
    source.state.select(id(2_500).to_string());
    window.settle();
    assert_eq!(window.selected(), Some(0));
    source.give_parts(given);
    window.settle();
    assert_eq!(window.selected_commit(), Some(id(2_500)));
    let (list, row) = (window.rect(LIST), window.rect(&commit_key(2_500)));
    let middle = |rect: [f32; 4]| rect[1] + rect[3] / 2.;
    assert!(
        (middle(list) - middle(row)).abs() < 13.,
        "{row:?} in {list:?}"
    );

    // Not in the commits of the branch shown: every branch is read.
    source.state.set_branch(Some("refs/heads/topic".into()));
    window.settle();
    source.give_all(0, 10);
    window.settle();
    source.state.select(id(2_000).to_string());
    window.settle();
    assert_eq!(source.state.filter(), Filter::default(), "every branch");
    source.give_all(0, 3_000);
    window.settle();
    assert_eq!(window.selected_commit(), Some(id(2_000)));
    // One that no branch has is said.
    source.state.select(id(9_000).to_string());
    window.settle();
    let missing = id(9_000);
    let short = missing.to_hex_with_len(8);
    let words = format!("The commit {short} is not in the log of any branch");
    assert_eq!(window.status(), words);
}

/// GIT-6, UI-26: the id of the commit is copied by its button, which is the command Copy Revision Number (UI-4); Copy Path
/// copies the whole path of the selected file.
#[test]
fn rs5_git6_the_id_of_the_commit_is_copied() {
    let mut window = open_with(3, (1200., 500.), false);
    window.host.take_ran();
    window.click(COPY_ID);
    assert_eq!(window.host.take_ran(), [COPY_REVISION]);
    assert_eq!(window.focused().as_deref(), Some(LIST), "the focus stays");
    // What the command does in the view.
    let copied = run_and_take(&mut window, COPY_REVISION);
    assert_eq!(copied, Some(id(0).to_string()));
    let copied = run_and_take(&mut window, COPY_PATH);
    assert_eq!(copied.as_deref(), Some("/work/src/views/b.ts"));
}

/// Runs a command of the view and takes what it copied.
fn run_and_take(window: &mut Opened, command: &str) -> Option<String> {
    let ran = window.rt.state.view.run(command, Vec::new());
    ran.unwrap_or_else(|error| panic!("{command}: {error}"));
    for _ in 0..3 {
        window.rt.frame(1. / 60.);
        if let Some(copied) = window.copied() {
            return Some(copied);
        }
    }
    None
}

/// UI-26: the list writes the dates of today and of yesterday in words in the time zone of the reading, the others as
/// before; a reader of the screen hears the words.
#[test]
fn rs5_ui26_today_and_yesterday_are_words() {
    let source = Fake::new();
    let mut window = open(&source);
    let today: Date = Timestamp::now().to_zoned_datetime(Zone::UTC).date();
    let midnight = |date: Date| {
        let start = date.to_zoned_datetime(Zone::UTC).unwrap();
        start.timestamp().as_second()
    };
    let yesterday = today.yesterday().unwrap();
    let before = yesterday.yesterday().unwrap();
    let times = [
        midnight(today) + 60,
        midnight(yesterday) + (14 * 60 + 30) * 60,
        midnight(today) - 1 - 24 * 60 * 60,
    ];
    source.start(refs(0));
    let mut part = parts(0, 3, 3).remove(0);
    for (commit, time) in part.commits.iter_mut().zip(times) {
        commit.time = time;
    }
    source.give(Fed::Part(part));
    window.settle();
    let dates = (0..3).map(|row| element(&window.rt, &date_key(row)).text.unwrap());
    let expected = [
        "Today 00:01".to_owned(),
        "Yesterday 14:30".into(),
        format!("{before} 23:59"),
    ];
    assert_eq!(dates.collect::<Vec<_>>(), expected);
    let spoken = label(&window.rt, &commit_key(1));
    assert_eq!(spoken.as_deref(), Some("commit 1, Анна, Yesterday 14:30"));
}

/// A window of a width whose first commit has a long subject and long labels, after the row of the branches is hidden.
/// G56, GT-174: a commit with a signature has the sign of what it is worth, which says whose it is; one without
/// is not asked about, one that git says nothing of is asked about once.
#[test]
fn g56_gt174_a_commit_says_what_its_signature_is_worth() {
    let source = Fake::new();
    let signature = |standing, signer: &str| signatures::Signature {
        standing,
        signer: signer.into(),
        key: "AAAA1111".into(),
    };
    *source.signatures.lock().unwrap() = HashMap::from([
        (id(0), signature(Standing::Verified, "Ann")),
        (id(1), signature(Standing::Unverified, "")),
        (id(2), signature(Standing::Bad, "Ann")),
    ]);
    let mut window = open(&source);
    source.start(refs(0));
    let mut part = parts(0, 5, 5).remove(0);
    for commit in &mut part.commits[..4] {
        commit.signed = true;
    }
    source.give(Fed::Part(part));
    source.done();
    window.settle();
    window.settle();
    let sign = |window: &Opened, index: usize| {
        let found = found(&window.rt, &signature_key(index))?;
        Some((found.text?, found.label?))
    };
    let shown = |sign: &str, words: &str| Some((sign.to_owned(), words.to_owned()));
    assert_eq!(sign(&window, 0), shown("✓", "Verified"));
    assert_eq!(sign(&window, 1), shown("?", "Unverified"));
    assert_eq!(sign(&window, 2), shown("✕", "Bad"));
    assert_eq!(sign(&window, 3), None);
    assert_eq!(sign(&window, 4), None);
    let asked = source.checked.lock().unwrap().concat();
    assert_eq!(asked.len(), 4, "{asked:?}");
    assert!(!asked.contains(&id(4)));
    let signer = element(&window.rt, &signature_key(0)).description;
    assert_eq!(signer.unwrap(), "Verified: signed by Ann, AAAA1111");
}

fn with_long_labels(width: f32) -> Opened {
    let source = Fake::new();
    source.remember(branch_state::HIDDEN_KEY, Some("true".into()));
    let mut window = open_of(&source, (width, 500.), false);
    let mut long = (*refs(0)).clone();
    long.labels.entry(id(0)).or_default().extend([
        branch_label(LabelKind::Remote, "origin/a-long-name-of-a-branch"),
        branch_label(LabelKind::Tag, "v1.0.0-a-long-tag"),
    ]);
    source.start(Arc::new(long));
    let mut part = parts(0, 2, 2).remove(0);
    part.commits[0].subject = "A subject long enough to see where it ends".into();
    source.give(Fed::Part(part));
    source.done();
    window.settle();
    window
}

/// UI-26: the labels of the references are after the subject; when the room is short they are cut first, and the subject
/// keeps its width until they are gone; the author and the date stay in their columns.
#[test]
fn rs5_ui26_the_labels_give_their_room_before_the_subject() {
    let widths = |window: &Opened| {
        let (subject, labels) = (window.rect(&subject_key(0)), window.rect(&labels_key(0)));
        assert!(
            right(subject) <= labels[0] + 0.5,
            "the labels are after the subject"
        );
        let author = window.rect(&author_key(0));
        assert!(
            right(labels) <= author[0] + 0.5,
            "{labels:?} before {author:?}"
        );
        (subject[2], labels[2])
    };
    let wide = 1_800.;
    let (subject, labels) = widths(&with_long_labels(wide));
    assert!(labels > 200., "{labels}");
    // Narrower by what is free and by most of the labels: they shrink, the subject keeps its width.
    let window = with_long_labels(wide);
    let free = window.rect(&author_key(0))[0] - right(window.rect(&labels_key(0)));
    let narrow = wide - free - (labels - 40.);
    let (kept, cut) = widths(&with_long_labels(narrow));
    assert!(cut < labels - 100., "{cut} of {labels}");
    assert!((kept - subject).abs() < 1., "{kept} of {subject}");
    // Narrower still: the labels are gone and the subject is cut.
    let window = with_long_labels(narrow - 260.);
    let (short, gone) = widths(&window);
    assert!(gone < 1., "{gone}");
    assert!(short < subject, "{short} of {subject}");
    assert!(element(&window.rt, &subject_key(0)).text_cut);
}

/// UI-26: the label of a reference has the color of its kind: the current branch the accent, a local one, a tag, and a remote
/// one muted.
#[test]
fn rs5_ui26_a_label_has_the_color_of_its_kind() {
    let kinds = [
        (LabelKind::Current, "main"),
        (LabelKind::Local, "topic"),
        (LabelKind::Remote, "origin/main"),
        (LabelKind::Tag, "v1.0"),
    ];
    for dark in [false, true] {
        let source = Fake::new();
        let mut window = open_of(&source, (1_600., 500.), dark);
        let mut with_kinds = (*refs(0)).clone();
        let labels = kinds.map(|(kind, name)| branch_label(kind, name)).to_vec();
        with_kinds.labels.insert(id(0), labels);
        source.start(Arc::new(with_kinds));
        source.give_parts(parts(0, 3, 3));
        source.done();
        window.settle();
        let look = Look::standard(dark);
        let place = element(&window.rt, &labels_key(0));
        let inside = window.rt.elements().into_iter();
        let inside = inside.filter(|element| element.path.starts_with(&place.path));
        let shown: Vec<(String, Option<Color>)> = inside
            .filter_map(|element| Some((element.text?.to_string(), element.text_color)))
            .collect();
        let colors = [
            look.accent(),
            look.color(ColorRole::Success),
            look.muted(),
            look.color(ColorRole::Warning),
        ];
        let expected = kinds.iter().zip(colors);
        let expected: Vec<(String, Option<Color>)> = expected
            .map(|((_, name), color)| ((*name).to_owned(), Some(color)))
            .collect();
        assert_eq!(shown, expected, "dark: {dark}");
    }
}

/// UI-26: the subject of a merge is muted, and its panel says what its files are compared with.
#[test]
fn rs5_ui26_a_merge_is_muted() {
    let source = Fake::new();
    *source.parents.lock().unwrap() = 2;
    let mut window = open(&source);
    source.start(refs(0));
    let mut part = parts(0, 2, 2).remove(0);
    part.commits[0].merge = true;
    source.give(Fed::Part(part));
    window.settle();
    let look = Look::standard(false);
    let color = |row| element(&window.rt, &subject_key(row)).text_color;
    assert_eq!(color(0), Some(look.muted()));
    assert_eq!(color(1), Some(look.text()));
    let panel = words_of(&window.rt, &element(&window.rt, PANEL));
    let merge = "A merge of 2 parents: the files are the ones that no parent has so";
    assert!(panel.iter().any(|words| words == merge), "{panel:?}");
}

const ALL_FILES: [&str; 6] = [
    "v work 3 files",
    "  v src 2 files",
    "    v views 1 file",
    "      b.ts",
    "    a.ts",
    "  c.ts from old/c.ts",
];

/// UI-26: the files of the commit are under its root by folders with their counts, each in the color of its change; Left
/// closes an open folder (on the root it goes back to the log), Right opens a closed one, Enter opens or closes it;
/// Collapse All leaves the root open; a press on the arrow and a double click do the same.
#[test]
fn rs5_ui26_the_folders_of_the_files_open_and_close() {
    let mut window = open_with(5, (1200., 700.), false);
    assert_eq!(window.tree(FILES), ALL_FILES);
    let look = Look::standard(false);
    let color = |row: usize, name: &str| {
        let row = element(&window.rt, &file_key(row));
        let mut elements = window.rt.elements().into_iter();
        let inside = |element: &ElementInfo| element.path.starts_with(&row.path);
        let text =
            elements.find(|element| inside(element) && element.text.as_deref() == Some(name));
        text.and_then(|text| text.text_color)
    };
    assert_eq!(color(3, "b.ts"), Some(look.color(ColorRole::VcsAdded)));
    assert_eq!(color(4, "a.ts"), Some(look.color(ColorRole::VcsModified)));
    assert_eq!(color(5, "c.ts"), Some(look.color(ColorRole::VcsRenamed)));
    let spoken = |window: &Opened, row| label(&window.rt, &file_key(row)).unwrap();
    assert_eq!(spoken(&window, 1), "src, folder, 2 files");
    assert_eq!(spoken(&window, 3), "b.ts, added");
    // Into the files: the first file is selected; up to its folder, Left closes it and stays on it.
    let closed = [
        "v work 3 files",
        "  v src 2 files",
        "    > views 1 file",
        "    a.ts",
        "  c.ts from old/c.ts",
    ];
    window.press(&[Key::Enter]);
    assert!(is_selected(&window.rt, &file_key(3)));
    window.press(&[Key::Up, Key::Left]);
    assert_eq!(window.tree(FILES), closed);
    assert!(is_selected(&window.rt, &file_key(2)));
    window.press(&[Key::Right]);
    assert_eq!(window.tree(FILES), ALL_FILES);
    window.press(&[Key::Enter]);
    assert_eq!(window.tree(FILES), closed);
    window.press(&[Key::Enter]);
    assert_eq!(window.tree(FILES), ALL_FILES);
    // On the root Left goes back to the log.
    window.press(&[Key::Up, Key::Up, Key::Left]);
    assert_eq!(window.focused().as_deref(), Some(LIST));
    // Collapse All and Expand All, as their commands do.
    run(&mut window.rt, COLLAPSE_ALL);
    window.settle();
    assert_eq!(
        window.tree(FILES),
        ["v work 3 files", "  > src 2 files", "  c.ts from old/c.ts"]
    );
    run(&mut window.rt, EXPAND_ALL);
    window.settle();
    assert_eq!(window.tree(FILES), ALL_FILES);
    window.click(&format!("{}-arrow", file_key(2)));
    assert_eq!(window.tree(FILES), closed);
    double_click(&mut window.rt, &file_key(2));
    window.settle();
    assert_eq!(window.tree(FILES), ALL_FILES);
    double_click(&mut window.rt, &file_key(4));
    assert_eq!(*window.source.opened.lock().unwrap(), ["000000 src/a.ts"]);
}

/// UI-26: the buttons of the bar of the panel run their commands with the focus in the files; Show Diff is off on a folder.
#[test]
fn rs5_ui26_the_buttons_of_the_panel_run_their_commands_in_the_files() {
    let mut window = open_with(5, (1200., 700.), false);
    for command in [SHOW_DIFF, EXPAND_ALL, COLLAPSE_ALL] {
        focus(&mut window.rt, LIST);
        window.host.take_ran();
        window.click(&panel_button_key(command));
        assert_eq!(window.host.take_ran(), [command]);
        assert_eq!(window.focused().as_deref(), Some(FILES));
    }
    run(&mut window.rt, SHOW_DIFF);
    assert_eq!(
        *window.source.opened.lock().unwrap(),
        ["000000 src/views/b.ts"]
    );
    window.click(&file_key(1));
    assert!(is_off(&window.rt, &panel_button_key(SHOW_DIFF)), "a folder");
    run(&mut window.rt, JUMP_TO_SOURCE);
    assert!(window.source.jumped.lock().unwrap().is_empty());
    window.click(&file_key(4));
    assert!(!is_off(&window.rt, &panel_button_key(SHOW_DIFF)));
    run(&mut window.rt, JUMP_TO_SOURCE);
    assert_eq!(*window.source.jumped.lock().unwrap(), ["src/a.ts"]);
}

/// UI-24, UI-26: the right button on a commit, on a file and on a branch selects its row, brings the focus to its place and
/// opens the menu of it; on a folder of the files and on a group of the branches there is none.
#[test]
fn rs5_ui24_ui26_the_menus_of_the_right_button() {
    let mut window = open_with(5, (1200., 700.), false);
    let menu = |window: &mut Opened, key: &str| {
        right_click(&mut window.rt, key);
        window.settle();
        window.host.take_menu()
    };
    let on = |commands: &[&str]| -> Vec<(String, bool)> {
        let commands = commands.iter();
        commands
            .map(|command| ((*command).to_owned(), true))
            .collect()
    };
    assert_eq!(
        menu(&mut window, &file_key(4)),
        on(&[
            SHOW_DIFF,
            file::COMPARE_WITH_LOCAL,
            file::COMPARE_BEFORE,
            JUMP_TO_SOURCE,
            file::OPEN_REVISION,
            part::REVERT_FILES,
            part::TAKE_FILES,
            file::GET,
            file::HISTORY,
            COPY_PATH,
        ])
    );
    assert!(is_selected(&window.rt, &file_key(4)));
    assert_eq!(window.focused().as_deref(), Some(FILES));
    // Of a folder the changes of the files in it (G43).
    assert_eq!(
        menu(&mut window, &file_key(1)),
        on(&[part::REVERT_FILES, part::TAKE_FILES])
    );
    let of_a_commit = [
        COPY_REVISION,
        crate::patch::CREATE_OF_COMMIT,
        crate::patch::COPY_OF_COMMIT,
        history::pick::CHERRY_PICK,
        history::CHECKOUT,
        history::show::SHOW_REPOSITORY,
        history::compare::COMPARE_LOCAL,
        history::reset::RESET_TO_HERE,
        history::pick::REVERT,
        rewrite::EDIT_MESSAGE,
        rewrite::FIXUP,
        rewrite::SQUASH_INTO,
        rewrite::DROP,
        rewrite::INTERACTIVE,
        history::REBASE_ONTO,
        history::PUSH_UP_TO,
        history::NEW_BRANCH,
        history::NEW_TAG,
        crate::hosting::COPY_COMMIT,
        crate::hosting::OPEN_COMMIT,
    ];
    assert_eq!(menu(&mut window, &commit_key(2)), on(&of_a_commit));
    assert_eq!(window.selected(), Some(2));
    assert_eq!(window.focused().as_deref(), Some(LIST));
    let of_main: Vec<String> = menu(&mut window, &branch_key(MAIN))
        .into_iter()
        .map(|(command, _)| command)
        .collect();
    assert!(of_main.contains(&actions::RENAME.to_owned()), "{of_main:?}");
    assert_eq!(window.focused().as_deref(), Some(BRANCHES));
    assert_eq!(window.element().as_deref(), Some(MAIN));
    assert_eq!(menu(&mut window, &branch_key("group:local")), []);
}

/// GT-72: the row of a remote has a menu, whose commands get the remote; the group Remote leads to all of them.
#[test]
fn g50_gt72_the_row_of_a_remote_has_a_menu() {
    let mut window = open_with(5, (1200., 700.), false);
    let mut menu = |id: &str| -> (Vec<String>, Option<String>) {
        right_click(&mut window.rt, &branch_key(id));
        window.settle();
        let lines = window.host.take_menu().into_iter();
        let commands = lines.map(|(command, is_available)| {
            assert!(is_available, "{command}");
            command
        });
        (commands.collect(), window.element())
    };
    let (of_the_remote, element) = menu("remote:origin");
    assert_eq!(
        of_the_remote,
        [
            "git.remote-edit",
            "git.remote-rename",
            "git.remote-remove",
            "git.remote-add",
            "git.manage-remotes"
        ]
    );
    assert_eq!(element.as_deref(), Some("remote:origin"));
    let (of_the_group, element) = menu("group:remote");
    assert_eq!(of_the_group, ["git.remote-add", "git.manage-remotes"]);
    assert_eq!(element, None);
}

/// UI-26: a file the commit deleted is not in the working tree: its menu has Jump to Source off, and the command does
/// nothing there; its difference opens.
#[test]
fn rs5_ui26_a_deleted_file_has_no_source() {
    let source = Fake::new();
    source.deleted.store(true, Ordering::SeqCst);
    let mut window = open(&source);
    source.give_all(0, 3);
    window.settle();
    let deleted = file_key(6);
    assert!(label(&window.rt, &deleted).is_some_and(|label| label.contains("gone.ts")));
    right_click(&mut window.rt, &deleted);
    window.settle();
    let items: HashMap<String, bool> = window.host.take_menu().into_iter().collect();
    assert_eq!(items.get(JUMP_TO_SOURCE), Some(&false), "{items:?}");
    assert_eq!(items.get(SHOW_DIFF), Some(&true), "{items:?}");
    // G14: nor is it in the commit; it was there before.
    let is_there = |command: &str| items.get(command).copied();
    let of_the_file = file::OF_A_FILE.map(is_there);
    assert_eq!(of_the_file, [false, true, false, false, true].map(Some));
    run(&mut window.rt, JUMP_TO_SOURCE);
    assert!(source.jumped.lock().unwrap().is_empty());
    run(&mut window.rt, SHOW_DIFF);
    assert_eq!(source.opened.lock().unwrap().len(), 1);
}

/// UI-24, UI-26: a button acts in its place: the command runs once the focus is there and the conditions of the commands
/// know it, not in the frame of the press, when they still have the place the focus comes from.
#[test]
fn rs5_ui24_a_button_waits_for_the_focus() {
    let mut window = open_with(5, (1200., 700.), false);
    window.click(&branch_key(FOLDER));
    focus(&mut window.rt, LIST);
    window.host.take_ran();
    let (x, y) = window.rt.find(&strip_key(FETCH)).unwrap();
    window.rt.pointer_down(x, y);
    window.rt.pointer_up(x, y);
    let mut frames = 0;
    while window.host.ran().is_empty() {
        assert!(frames < 6, "waited in vain");
        window.rt.frame(1. / 60.);
        frames += 1;
    }
    assert_eq!(window.host.take_ran(), [FETCH]);
    assert_eq!(
        window.focused().as_deref(),
        Some(BRANCHES),
        "the focus was there first"
    );
    assert!(
        frames >= 2,
        "{frames}: the conditions of the commands know the place once it is drawn"
    );
    assert!(
        frames < usize::from(FRAMES_TO_FOCUS),
        "{frames}: no longer than it takes"
    );
}

/// UI-26, AR-4: typing in the field "Text or hash" never waits for the log: every key is a new reading in the background
/// that stops the one before; the status says that it searches; a query that is not a regular expression is said. Down
/// goes from the field into the log.
#[test]
fn rs5_ar4_ui26_typing_does_not_wait_for_the_reading() {
    let source = Fake::new();
    let mut window = open(&source);
    source.start(refs(0));
    source.give_parts(parts(0, 50, 50));
    window.settle();
    run(&mut window.rt, FOCUS_SEARCH);
    window.settle();
    assert_eq!(window.focused().as_deref(), Some(SEARCH));
    for (typed, key) in ["l", "lo", "log"].into_iter().zip(["l", "o", "g"]) {
        let before = source.readings();
        window.type_text(key);
        assert_eq!(
            source.readings(),
            before + 1,
            "{typed}: a new reading at once"
        );
        assert!(source.is_stopped(before - 1), "{typed}");
        let text = source.filter(before).text.unwrap();
        assert_eq!(text.query, typed);
    }
    // Nothing came yet: the window is there and says that it searches.
    source.start(refs(0));
    source.give(Fed::Part(flat(3, 5)));
    window.settle();
    assert_eq!(window.status(), "2 commits found, searching…");
    window.press(&[Key::Down]);
    assert_eq!(window.focused().as_deref(), Some(LIST));
    // Find puts the focus back with the whole text selected: typing replaces it.
    run(&mut window.rt, FOCUS_SEARCH);
    window.settle();
    window.type_text("(");
    assert_eq!(source.state.query().0, "(");
    // `.*` with a query that is not a regular expression.
    window.host.take_ran();
    window.click(TOGGLE_REGEX);
    assert_eq!(window.host.take_ran(), [TOGGLE_REGEX]);
    assert_eq!(window.focused().as_deref(), Some(SEARCH), "the focus stays");
    source.state.toggle_regex();
    window.settle();
    source.give(Fed::WrongPattern(
        "regex parse error: unclosed group".into(),
    ));
    window.settle();
    let words = "This is not a regular expression: regex parse error: unclosed group";
    assert_eq!(window.status(), words);
    let list = words_of(&window.rt, &element(&window.rt, LIST));
    assert_eq!(list, [words], "in the place of the rows");
    assert!(window.selected_commit().is_none());
}

/// UI-26: `.*` and `Cc` are on or off as the plugin has them; the "×" of the field empties it and keeps the focus there.
#[test]
fn rs5_ui26_the_buttons_of_the_field() {
    const CLEAR: &str = "git-log-search-clear";
    let mut window = open_with(20, (1200., 500.), false);
    let states = |window: &Opened| {
        [TOGGLE_REGEX, TOGGLE_MATCH_CASE].map(|command| is_checked(&window.rt, command).unwrap())
    };
    assert_eq!(states(&window), ["unchecked", "unchecked"]);
    window.source.state.toggle_match_case();
    window.settle();
    assert_eq!(states(&window), ["unchecked", "checked"]);
    assert!(found(&window.rt, CLEAR).is_none(), "nothing to clear");
    run(&mut window.rt, FOCUS_SEARCH);
    window.settle();
    window.type_text("fix");
    window.settle();
    window.click(CLEAR);
    assert_eq!(window.source.state.query().0, "");
    assert_eq!(window.focused().as_deref(), Some(SEARCH));
    assert!(found(&window.rt, CLEAR).is_none());
    window.type_text("a");
    assert_eq!(
        window.source.state.query().0,
        "a",
        "the field is empty before it"
    );
}

/// UI-26: the list comes back to the commit that was selected before a search, however many letters were typed.
#[test]
fn rs5_ui26_the_commit_before_a_search_is_selected_again() {
    let mut window = open_with(200, (1200., 500.), false);
    window.press(&[Key::Down, Key::Down, Key::Down, Key::Down, Key::Down]);
    let source = window.source.clone();
    for query in ["x", "xy"] {
        source.state.set_query(query);
        window.settle();
        source.start(refs(0));
        source.done();
        window.settle();
        assert_eq!(window.selected_commit(), None, "nothing is found");
        let panel = words_of(&window.rt, &element(&window.rt, PANEL));
        assert!(
            !panel.iter().any(|words| words.starts_with("Message of")),
            "{panel:?}"
        );
    }
    source.state.set_query("");
    window.settle();
    source.give_all(0, 200);
    window.settle();
    assert_eq!(window.selected_commit(), Some(id(5)));
}

/// UI-26, GIT-6: Show Commit of an annotation asks for a commit that the filters leave out: every filter goes, the field
/// "Text or hash" is emptied, and the commit is selected once the log of every branch has it.
#[test]
fn rs5_ui26_show_commit_clears_every_filter() {
    let source = Fake::new();
    let mut window = open(&source);
    source.state.set_query("nothing");
    source.state.set_path(Some("src".into()));
    window.settle();
    source.start(refs(0));
    source.give(Fed::Part(flat(0, 2)));
    source.done();
    window.settle();
    let typed = |window: &Opened| element(&window.rt, SEARCH).text.unwrap_or_default();
    assert_eq!(
        typed(&window),
        "nothing",
        "the field shows the query of the state"
    );
    source.state.select(id(40).to_string());
    window.settle();
    assert!(
        source.state.filter().is_empty(),
        "{:?}",
        source.state.filter()
    );
    assert!(!typed(&window).contains("nothing"));
    source.give_all(0, 50);
    window.settle();
    assert_eq!(window.selected_commit(), Some(id(40)));
}

/// GIT-6: without a repository, and when the log or the branches cannot be read, the words are in their place.
#[test]
fn rs5_git6_what_cannot_be_read_is_said() {
    let source = Fake::new();
    *source.branches.lock().unwrap() = Some(Err("the pack is broken".into()));
    let mut window = open(&source);
    source.give(Fed::NoRepository);
    window.settle();
    assert_eq!(window.status(), "The project is not in a Git repository");
    let branches = words_of(&window.rt, &element(&window.rt, BRANCHES));
    assert_eq!(branches, ["The branches are not read: the pack is broken"]);
    source.state.reload();
    window.settle();
    source.give(Fed::Failed("no object".into()));
    window.settle();
    assert_eq!(window.status(), "The log could not be read: no object");
    window.click(REFRESH_BUTTON);
    assert_eq!(window.host.take_ran(), [REFRESH]);
    // A repository without a commit, and filters that leave every commit out.
    for (author, words) in [
        (None, "There are no commits yet"),
        (Some("Анна"), "No commit matches the filters"),
    ] {
        source.state.set_author(author.map(str::to_owned));
        source.state.reload();
        window.settle();
        source.start(Arc::default());
        source.done();
        window.settle();
        assert_eq!(window.status(), "0 commits");
        let list = words_of(&window.rt, &element(&window.rt, LIST));
        assert_eq!(list, [words]);
    }
}

/// UI-24: the tree of the branches: HEAD, the groups, a folder of a name with `/`, the numbers behind and ahead of the
/// upstream; a reader of the screen hears the whole name.
#[test]
fn rs5_ui24_the_tree_has_the_branches_with_their_numbers() {
    let window = open_with(5, (1200., 700.), false);
    let tree = [
        "HEAD (Current Branch)",
        "v Local",
        "  > feature",
        "  main ↓2 ↑3",
        "v Remote",
        "  v origin",
        "    fix",
        "    main",
        "> Tags",
    ];
    assert_eq!(window.tree(BRANCHES), tree);
    let spoken = label(&window.rt, &branch_key(MAIN));
    let words = "main, the current branch, 2 commits behind and 3 ahead of origin/main";
    assert_eq!(spoken.as_deref(), Some(words));
    // A branch that was made elsewhere comes with the news of the repository.
    let mut window = window;
    let mut more = listing();
    more.local[0].name = "a-new-one".into();
    *window.source.branches.lock().unwrap() = Some(Ok(more));
    window.source.state.repository_changed();
    window.settle();
    assert!(found(&window.rt, &branch_key("refs/heads/a-new-one")).is_some());
}

/// UI-24: a press on a branch and the arrows select it, and the log shows its commits; a press on a folder only selects it
/// and shows every branch, its arrow, Enter, Right and a double click open it; Left closes it and goes up; a press with Cmd
/// on the selected branch shows every branch.
#[test]
fn rs5_ui24_the_tree_filters_the_log_and_opens_its_folders() {
    let mut window = open_with(5, (1200., 700.), false);
    let state = window.source.state.clone();
    let branch = || state.filter().branch;
    window.click(&branch_key(MAIN));
    assert_eq!(branch().as_deref(), Some(MAIN));
    assert!(is_selected(&window.rt, &branch_key(MAIN)));
    assert_eq!(window.element().as_deref(), Some(MAIN));
    window.press(&[Key::Up]);
    assert_eq!(branch(), None, "a folder");
    assert!(is_selected(&window.rt, &branch_key(FOLDER)));
    assert!(
        found(&window.rt, &branch_key(LOGIN)).is_none(),
        "it is closed"
    );
    window.press(&[Key::Right]);
    assert!(found(&window.rt, &branch_key(LOGIN)).is_some());
    window.press(&[Key::Right]);
    assert_eq!(branch().as_deref(), Some(LOGIN));
    window.press(&[Key::Left]);
    assert!(is_selected(&window.rt, &branch_key(FOLDER)));
    window.press(&[Key::Left]);
    assert!(
        found(&window.rt, &branch_key(LOGIN)).is_none(),
        "closed again"
    );
    window.press(&[Key::Enter]);
    assert!(found(&window.rt, &branch_key(LOGIN)).is_some());
    window.click(&arrow_key(FOLDER, true));
    assert!(found(&window.rt, &branch_key(LOGIN)).is_none());
    window.click(&branch_key(FOLDER));
    assert!(
        found(&window.rt, &branch_key(LOGIN)).is_none(),
        "one press selects it"
    );
    double_click(&mut window.rt, &branch_key(FOLDER));
    window.settle();
    assert!(found(&window.rt, &branch_key(LOGIN)).is_some());
    window.press(&[Key::Home]);
    assert_eq!(branch().as_deref(), Some(HEAD));
    window.click(&branch_key(MAIN));
    window.click(&branch_key(MAIN));
    assert_eq!(branch().as_deref(), Some(MAIN), "a second press keeps it");
    let (x, y) = window.rt.find(&branch_key(MAIN)).unwrap();
    let cmd = Mods {
        cmd: true,
        logo: cfg!(target_os = "macos"),
        ctrl: cfg!(not(target_os = "macos")),
        ..Mods::NONE
    };
    window.rt.physical_input(PhysicalInput::Modifiers(cmd));
    window.rt.pointer_down(x, y);
    window.rt.pointer_up(x, y);
    window
        .rt
        .physical_input(PhysicalInput::Modifiers(Mods::NONE));
    window.settle();
    assert_eq!(branch(), None);
    assert!(!is_selected(&window.rt, &branch_key(MAIN)));
}

/// G32, GT-17: Cmd selects one more branch or leaves it out, Shift the ones between and goes over folders; the log shows the
/// commits of all of them, and the menu is about all of them. A press selects one again.
#[test]
fn g32_gt17_several_branches_are_selected() {
    const FIX: &str = "refs/remotes/origin/fix";
    const THEIRS: &str = "refs/remotes/origin/main";
    let mut window = open_with(5, (1200., 700.), false);
    let state = window.source.state.clone();
    let branch = || state.filter().branch;
    let press = |window: &mut Opened, mods: Mods, id: &str| {
        window.rt.physical_input(PhysicalInput::Modifiers(mods));
        window.click(&branch_key(id));
        let none = PhysicalInput::Modifiers(Mods::default());
        window.rt.physical_input(none);
    };
    let selected = |window: &Opened| {
        let all = [MAIN, FIX, THEIRS].into_iter();
        all.filter(|id| is_selected(&window.rt, &branch_key(id)))
            .collect::<Vec<_>>()
    };
    window.click(&branch_key(MAIN));
    press(&mut window, also(), THEIRS);
    assert_eq!(selected(&window), [MAIN, THEIRS]);
    assert_eq!(branch(), Some(format!("{MAIN} {THEIRS}")));
    press(&mut window, also(), THEIRS);
    assert_eq!(selected(&window), [MAIN]);
    assert_eq!(branch().as_deref(), Some(MAIN));
    press(&mut window, SHIFT, THEIRS);
    assert_eq!(selected(&window), [MAIN, FIX, THEIRS]);
    let (x, y) = window.rt.find(&branch_key(FIX)).unwrap();
    window.rt.secondary_down(x, y);
    window.rt.secondary_up(x, y);
    window.settle();
    assert_eq!(selected(&window).len(), 3, "the menu keeps them");
    let menu = format!("{:?}", window.host.take_menu_lines());
    assert!(
        menu.contains("Delete 3") && menu.contains("Copy Names"),
        "{menu}"
    );
    window.click(&branch_key(MAIN));
    assert_eq!(selected(&window), [MAIN]);
    // The group Remote and the node of the remote are between them.
    window.press_shift(Key::Down);
    assert_eq!(selected(&window), [MAIN, FIX]);
    window.press_shift(Key::Up);
    assert_eq!(selected(&window), [MAIN]);
}

/// UI-24: a branch that is chosen in the list of the filter is selected in the tree and in sight, in a closed folder too; a
/// folder that the person closes over it afterwards stays closed.
#[test]
fn rs5_ui24_the_tree_follows_the_filter_once() {
    let mut window = open_with(5, (1200., 700.), false);
    window.source.state.set_branch(Some(LOGIN.into()));
    window.settle();
    assert!(is_selected(&window.rt, &branch_key(LOGIN)));
    window.click(&arrow_key(FOLDER, true));
    window.source.state.repository_changed();
    window.settle();
    assert!(found(&window.rt, &branch_key(LOGIN)).is_none());
    window.source.state.clear_filters();
    window.settle();
    window.source.state.set_branch(Some(LOGIN.into()));
    window.settle();
    assert!(is_selected(&window.rt, &branch_key(LOGIN)));
    // A group shows every branch: with news of the references it stays selected.
    let group = branch_key("group:local");
    window.click(&group);
    assert_eq!(window.source.state.filter().branch, None);
    assert!(is_selected(&window.rt, &group));
    window.source.state.repository_changed();
    window.settle();
    assert!(is_selected(&window.rt, &group));
}

/// UI-24: the log was filtered by a branch before the references were read: its folder opens and its row is selected once
/// they are.
#[test]
fn rs5_ui24_a_filter_from_before_the_tree_opens_the_folder_of_its_branch() {
    let source = Fake::new();
    *source.branches.lock().unwrap() = Some(Ok(listing()));
    source.state.set_branch(Some(LOGIN.into()));
    let mut window = open(&source);
    source.give_all(0, 3);
    window.settle();
    assert!(is_selected(&window.rt, &branch_key(LOGIN)));
}

/// UI-24: the field of the branches keeps what has its text, with the text marked; Down goes to the first branch it found;
/// the "×" brings them all back.
#[test]
fn rs5_ui24_the_search_in_the_branches() {
    let mut window = open_with(5, (1200., 700.), false);
    let all = window.tree(BRANCHES);
    window.click(BRANCH_SEARCH);
    assert_eq!(window.focused().as_deref(), Some(BRANCH_SEARCH));
    window.type_text("LOG");
    window.settle();
    assert_eq!(
        window.tree(BRANCHES),
        ["v Local", "  v feature", "    login"]
    );
    window.press(&[Key::Down]);
    assert_eq!(window.focused().as_deref(), Some(BRANCHES));
    assert_eq!(window.source.state.filter().branch.as_deref(), Some(LOGIN));
    window.click(BRANCH_SEARCH);
    window.type_text("zz");
    window.settle();
    let words = words_of(&window.rt, &element(&window.rt, BRANCHES));
    assert_eq!(words, ["Nothing matches"]);
    window.click("git-log-branches-search-clear");
    assert_eq!(window.focused().as_deref(), Some(BRANCH_SEARCH));
    // What was open before the search is, and the log keeps the branch that was chosen meanwhile.
    assert_eq!(window.tree(BRANCHES), all);
    assert_eq!(window.source.state.filter().branch.as_deref(), Some(LOGIN));
}

/// UI-24: the buttons of the strip run their commands with the focus in the tree; the ones that need a branch are off
/// without one, Delete and Compare on the current branch, and Update on a branch of a remote.
#[test]
fn rs5_ui24_the_strip_of_the_branches() {
    let mut window = open_with(5, (1200., 700.), false);
    let of_a_branch = [actions::UPDATE, actions::DELETE, actions::COMPARE];
    let off = |window: &Opened| of_a_branch.map(|command| is_off(&window.rt, &strip_key(command)));
    assert_eq!(off(&window), [true, true, true], "nothing is selected");
    window.click(&branch_key(MAIN));
    assert_eq!(off(&window), [false, true, true], "the current one");
    window.source.state.set_branch(Some(LOGIN.into()));
    window.settle();
    assert_eq!(off(&window), [false, false, false]);
    window.click(&branch_key("refs/remotes/origin/fix"));
    assert_eq!(off(&window), [true, false, false], "deleted on the server");
    window.source.state.set_branch(Some(LOGIN.into()));
    window.settle();
    let commands = [
        actions::NEW,
        actions::UPDATE,
        actions::DELETE,
        actions::COMPARE,
        FETCH,
        actions::EXPAND_ALL,
        actions::COLLAPSE_ALL,
    ];
    for command in commands {
        focus(&mut window.rt, LIST);
        window.host.take_ran();
        window.click(&strip_key(command));
        assert_eq!(window.host.take_ran(), [command]);
        assert_eq!(window.focused().as_deref(), Some(BRANCHES));
        assert_eq!(
            window.element().as_deref(),
            Some(LOGIN),
            "{command} gets the branch"
        );
    }
    window.source.state.tree(TreeRequest::CollapseAll);
    window.settle();
    assert_eq!(
        window.tree(BRANCHES),
        ["HEAD (Current Branch)", "> Local", "> Remote", "> Tags"]
    );
    assert_eq!(window.source.state.filter().branch, None);
    window.source.state.tree(TreeRequest::ExpandAll);
    window.settle();
    assert_eq!(window.tree(BRANCHES).len(), 11);
}

/// UI-24: Hide Branches leaves the strip with its first button, gives the focus of the tree to the commits, and is kept for
/// the next start.
#[test]
fn rs5_ui24_the_tree_hides_and_stays_hidden() {
    let mut window = open_with(5, (1200., 700.), false);
    window.click(&branch_key(MAIN));
    let title = |window: &Opened| label(&window.rt, &strip_key(actions::TOGGLE)).unwrap();
    assert_eq!(title(&window), "Hide Branches");
    window.source.state.tree(TreeRequest::Toggle);
    window.settle();
    assert_eq!(title(&window), "Show Branches");
    for gone in [BRANCHES, BRANCH_SEARCH, BRANCHES_EDGE] {
        assert!(found(&window.rt, gone).is_none(), "{gone}");
    }
    assert!(found(&window.rt, &strip_key(FETCH)).is_none());
    assert_eq!(window.focused().as_deref(), Some(LIST));
    let next = open(&window.source);
    assert!(found(&next.rt, BRANCHES).is_none(), "the next start");
    window.source.state.tree(TreeRequest::Toggle);
    window.settle();
    assert!(found(&window.rt, BRANCHES).is_some());
    assert!(found(&open(&window.source).rt, BRANCHES).is_some());
}

/// UI-24, RS-5: the edges of the branches and of the panel of the commit are dragged; the widths stay in their bounds and
/// are kept for the next start.
#[test]
fn rs5_ui24_the_widths_are_dragged_and_kept() {
    const TREE: &str = "git-log-branches-panel";
    let mut window = open_with(5, (1400., 700.), false);
    let width = |window: &Opened, key: &str| window.rect(key)[2];
    assert_eq!((width(&window, TREE), width(&window, PANEL)), (240., 360.));
    window.drag(BRANCHES_EDGE, 60.);
    window.drag(PANEL_EDGE, -40.);
    assert_eq!((width(&window, TREE), width(&window, PANEL)), (300., 400.));
    let next = open_of(&window.source, (1400., 700.), false);
    assert_eq!((width(&next, TREE), width(&next, PANEL)), (300., 400.));
    window.drag(BRANCHES_EDGE, -400.);
    window.drag(PANEL_EDGE, 600.);
    assert_eq!((width(&window, TREE), width(&window, PANEL)), (120., 200.));
    // Escape while it is dragged: the width from before.
    let (x, y) = window.rt.find(BRANCHES_EDGE).unwrap();
    window.rt.pointer_down(x, y);
    window.rt.pointer_move(x + 50., y);
    window.settle();
    assert_eq!(width(&window, TREE), 170.);
    window.press(&[Key::Escape]);
    window.rt.pointer_up(x + 50., y);
    window.settle();
    assert_eq!(width(&window, TREE), 120.);
    assert_eq!(
        window.source.kept(branch_state::WIDTH_KEY).as_deref(),
        Some("120")
    );
    // Back at the width it has without the person: nothing is kept.
    window.drag(BRANCHES_EDGE, 120.);
    assert_eq!(window.source.kept(branch_state::WIDTH_KEY), None);
    assert_eq!(window.source.kept(PANEL_WIDTH_KEY).as_deref(), Some("200"));
}

/// The parts of the window from the left: the strip, the branches, the commits, the panel of the commit.
fn columns(window: &Opened) -> [[f32; 4]; 4] {
    [STRIP, "git-log-branches-panel", "git-log-commits", PANEL].map(|key| window.rect(key))
}

/// UI-26: as on the picture of the reference, the branches are at the left the whole height of the window, their field in one
/// row with the bar of the filters at their right; the log and the panel of the commit are under the bar.
#[test]
fn rs5_ui26_the_bar_is_right_of_the_branches_in_a_row_with_their_field() {
    let mut window = open_with(5, (1200., 500.), false);
    let bar = window.rect("git-log-bar");
    let [strip, tree, list, panel] = columns(&window);
    assert!(
        right(strip) <= tree[0] + 0.5 && right(tree) <= bar[0],
        "{tree:?} {bar:?}"
    );
    let field = window.rect("git-log-branches-search-place");
    let search = window.rect("git-log-search-place");
    assert!((field[1] - search[1]).abs() < 0.5 && (field[3] - search[3]).abs() < 0.5);
    assert!(
        (bottom(tree) - 500.).abs() < 0.5,
        "the branches go down the window"
    );
    assert!(
        (list[1] - bottom(bar)).abs() < 0.5,
        "the log is under the bar"
    );
    assert!((panel[1] - bottom(bar)).abs() < 0.5);
    assert!((list[0] - bar[0]).abs() < 0.5 && (right(panel) - 1200.).abs() < 0.5);
    // Hidden: the bar starts after the column of buttons.
    window.source.state.tree(TreeRequest::Toggle);
    window.settle();
    let (strip, bar) = (window.rect(STRIP), window.rect("git-log-bar"));
    assert!(
        strip[2] < 40. && (right(strip) - bar[0]).abs() < 0.5,
        "{strip:?} {bar:?}"
    );
}

/// RS-5: in a low and wide window, as on the picture of the owner, and in a narrow one, in both themes: the parts of the window
/// are beside each other and in it, the ones of a row too, long names of branches and authors are cut, and the buttons of
/// the bar stay.
#[test]
fn rs5_ui26_nothing_is_over_another_in_a_low_and_in_a_narrow_window() {
    let long = "a-very-long-name-of-a-branch-that-does-not-fit-anywhere-at-all-in-a-narrow-window";
    let low = 34. + 6. * COMMIT_ROW;
    for (size, dark) in [
        ((1240., low), false),
        ((1240., low), true),
        ((800., 500.), false),
        ((800., low), true),
    ] {
        let source = Fake::new();
        let mut branches = listing();
        branches.local[0].name = long.into();
        branches.local[0].ahead_behind = Some((12, 345));
        *source.branches.lock().unwrap() = Some(Ok(branches));
        let mut window = open_of(&source, size, dark);
        let mut with_long = (*refs(0)).clone();
        let label = branch_label(LabelKind::Local, long);
        with_long.labels.entry(id(0)).or_default().push(label);
        source.start(Arc::new(with_long));
        let mut part = parts(0, 30, 30).remove(0);
        part.authors[0] = "Константин Константинопольский-Задунайский".into();
        part.commits[0].subject = "A subject that a person reads".into();
        source.give(Fed::Part(part));
        source.done();
        window.settle();
        window.settle();
        let of = format!("{size:?}, dark: {dark}");
        let columns = columns(&window);
        for pair in columns.windows(2) {
            assert!(right(pair[0]) <= pair[1][0] + 0.5, "{of}: {pair:?}");
        }
        assert!(right(columns[3]) <= size.0 + 0.5, "{of}: {:?}", columns[3]);
        assert!(
            columns
                .iter()
                .all(|column| column[2] >= 32. && bottom(*column) <= size.1 + 0.5),
            "{of}"
        );
        // The first row: the subject, the labels, the author, each before the next.
        let row = window.rect(&commit_key(0));
        let mut parts = vec![
            window.rect(&subject_key(0)),
            window.rect(&labels_key(0)),
            window.rect(&author_key(0)),
        ];
        if found(&window.rt, &date_key(0)).is_some() {
            parts.push(window.rect(&date_key(0)));
        }
        for pair in parts.windows(2) {
            assert!(right(pair[0]) <= pair[1][0] + 0.5, "{of}: {pair:?}");
        }
        assert!(right(*parts.last().unwrap()) <= right(row) + 0.5, "{of}");
        assert!(
            parts[0][2] >= 60.,
            "{of}: the subject has room: {:?}",
            parts[0]
        );
        assert!(
            element(&window.rt, &author_key(0)).text_cut,
            "{of}: the author is cut"
        );
        // A long name in the tree is cut, its numbers are whole.
        let row = element(&window.rt, &branch_key(&format!("refs/heads/{long}")));
        let inside = window.rt.elements().into_iter();
        let inside = inside.filter(|element| element.path.starts_with(&row.path));
        let texts: Vec<ElementInfo> = inside.filter(|element| element.text.is_some()).collect();
        assert!(texts[0].text_cut && !texts[1].text_cut, "{of}: {texts:?}");
        assert!(right(texts[1].rect) <= right(row.rect), "{of}");
        // The bar: every button in it, one after the other.
        let bar = window.rect("git-log-bar");
        let mut left = bar[0];
        let buttons = [CHOOSE_BRANCH, CHOOSE_USER, CHOOSE_DATE, CHOOSE_PATHS].map(filter_key);
        let place = "git-log-search-place".to_owned();
        for key in [place]
            .into_iter()
            .chain(buttons)
            .chain([REFRESH_BUTTON.to_owned()])
        {
            let button = window.rect(&key);
            assert!(
                button[0] >= left - 0.5 && button[2] >= 20.,
                "{of}: {key} {button:?}"
            );
            left = right(button);
        }
        assert!(left <= right(bar) + 0.5, "{of}");
        // The field gives its room up first: the names of the filters are whole.
        for command in [CHOOSE_BRANCH, CHOOSE_USER, CHOOSE_DATE, CHOOSE_PATHS] {
            let button = element(&window.rt, &filter_key(command));
            let inside = window.rt.elements().into_iter();
            let mut words = inside.filter(|element| element.path.starts_with(&button.path));
            let words = words.find(|element| element.text.is_some()).unwrap();
            assert!(!words.text_cut, "{of}: {command}: {words:?}");
        }
        // The panel of the commit: Copy stays in sight, the id gives way.
        let (panel, copy) = (window.rect(PANEL), window.rect(COPY_ID));
        assert!(
            right(copy) <= right(panel) + 0.5,
            "{of}: {copy:?} in {panel:?}"
        );
    }
}

/// UI-26, G22: in a narrow bar the field gives its room first, then the filter with a long value, the names of the others
/// last: Update Info opens the log with a range of commits.
#[test]
fn g22_ui26_a_long_filter_gives_way_to_the_names_of_the_others() {
    let mut only_the_value = 0;
    for width in [1100., 1000., 920., 860., 800.] {
        let mut window = open_with(20, (width, 500.), false);
        let branch = "refs/remotes/origin/some-branch";
        window.source.state.set_branch(Some(branch.into()));
        window.settle();
        let is_cut = |command: &str| {
            let button = element(&window.rt, &filter_key(command));
            let inside = window.rt.elements().into_iter();
            let mut words = inside.filter(|element| element.path.starts_with(&button.path));
            words
                .find(|element| element.text.is_some())
                .unwrap()
                .text_cut
        };
        let field = window.rect("git-log-search-place")[2];
        let value = window.rect(&filter_key(CHOOSE_BRANCH))[2];
        let value_is_cut = is_cut(CHOOSE_BRANCH);
        let name_is_cut = [CHOOSE_USER, CHOOSE_DATE, CHOOSE_PATHS]
            .into_iter()
            .any(is_cut);
        let of = format!("{width}: the field {field}, the value {value}");
        assert!(!value_is_cut || field <= 120.5, "{of}");
        assert!(!name_is_cut || value <= 19., "{of}");
        only_the_value += usize::from(value_is_cut && !name_is_cut);
    }
    assert!(only_the_value > 0);
}

/// RS-5, UI-24, UI-26: the look of the window as in the reference: the ground of the editor under both tabs; the commits and
/// the files are lines of 22 and 20 points over the whole width, the selected one a rectangle that stays as it is when the
/// focus goes elsewhere; the branches are plates of 24 points with their icons, HEAD and the groups bold; the files are
/// above the message; the number of the commits is at the right of the bar.
#[test]
fn rs5_ui24_ui26_the_look_of_the_reference() {
    for dark in [false, true] {
        let mut window = open_with(30, (1200., 500.), dark);
        let look = Look::standard(dark);
        assert_eq!(element(&window.rt, LOG).fill, look.editor_card());
        let list = window.rect(LIST);
        let line = |window: &Opened, key: &str, place: [f32; 4], height: f32| {
            let row = element(&window.rt, key);
            assert_eq!(row.rect[3], height, "{key}");
            assert!(
                (row.rect[0] - place[0]).abs() < 0.5,
                "{key}: {:?}",
                row.rect
            );
            assert!(
                (row.rect[2] - place[2]).abs() < 0.5,
                "{key}: {:?}",
                row.rect
            );
            assert_eq!(row.radius, 0., "{key}");
            row.fill
        };
        assert_eq!(
            line(&window, &commit_key(0), list, 22.),
            look.selected_row()
        );
        assert_ne!(
            line(&window, &commit_key(1), list, 22.),
            look.selected_row()
        );
        let step = window.rect(&commit_key(1))[1] - window.rect(&commit_key(0))[1];
        assert_eq!(step, 22.);
        // The focus goes to the files: the commit stays as it was.
        window.press(&[Key::Enter]);
        assert_eq!(window.focused().as_deref(), Some(FILES));
        assert_eq!(
            line(&window, &commit_key(0), list, 22.),
            look.selected_row()
        );
        let files = window.rect(FILES);
        let rows = rows_of(&window.rt, FILES);
        let chosen = rows.iter().filter(|row| {
            let ground = window.rt.elements().into_iter();
            let mut ground = ground.filter(|part| part.path.starts_with(&format!("{}/", row.path)));
            ground.any(|part| {
                part.fill == look.selected_row()
                    && part.radius == 0.
                    && (part.rect[2] - files[2]).abs() < 0.5
            })
        });
        assert_eq!(chosen.count(), 1, "one file is selected");
        assert!(rows.iter().all(|row| row.rect[3] == 20.), "{rows:?}");

        // The branches: the icon and the weight of the name of a row.
        let of_a_branch = |key: &str| {
            let row = element(&window.rt, &branch_key(key));
            assert_eq!(row.rect[3], 24., "{key}");
            let parts = window.rt.elements().into_iter();
            let parts = parts.filter(|part| part.path.starts_with(&format!("{}/", row.path)));
            let (mut icon, mut weight) = (None, 0.);
            for part in parts {
                let picture = part.test_id.filter(|name| {
                    ["Tag", "Branch", "Directory"]
                        .iter()
                        .any(|kind| name.contains(kind))
                });
                icon = icon.or(picture);
                if part.text.is_some() && weight == 0. {
                    weight = part.text_style.map_or(0., |style| style.weight);
                }
            }
            (icon.unwrap_or_default(), weight)
        };
        for (key, icon, weight) in [
            (HEAD, "Tag", 600.),
            ("group:local", "", 600.),
            (MAIN, "Tag", 400.),
            (FOLDER, "Directory", 400.),
            ("refs/remotes/origin/fix", "Branch", 400.),
        ] {
            let (drawn, bold) = of_a_branch(key);
            assert!(
                drawn.contains(icon) && drawn.is_empty() == icon.is_empty(),
                "{key}: {drawn}"
            );
            assert_eq!(bold, weight, "{key}");
        }

        let (files, words) = (window.rect(FILES), window.rect("git-log-words"));
        assert!(
            bottom(files) <= words[1] + 0.5,
            "the message is under the files"
        );
        let (bar, status) = (window.rect("git-log-bar"), window.rect(STATUS));
        assert!(right(bar) - right(status) <= 8.5, "{status:?} in {bar:?}");
        assert!(status[1] >= bar[1] && bottom(status) <= bottom(bar));
        window.rt.state.view.select_tab("console").expect("a tab");
        window.rt.invalidate();
        window.settle();
        let console = element(&window.rt, crate::views::CONSOLE);
        assert_eq!(console.fill, look.editor_card());
    }
}

/// RS-12: Compare with Current and Show Diff have the picture of `main`, as the window Commit does; the buttons over the files
/// of a commit are the low ones of `main`: 20 high, an icon of the contract in its own gray in a wider one.
#[test]
fn rs12_the_comparison_and_the_buttons_over_the_files_are_the_ones_of_main() {
    for dark in [false, true] {
        let mut window = open_with(3, (1200., 700.), dark);
        let look = Look::standard(dark);
        let (none, pale) = (Color::TRANSPARENT, look.muted().alpha(0.5));
        let compare = strip_key(actions::COMPARE);
        let drawn = pictures_in(&window.rt, &compare);
        assert_eq!(drawn, [("Compare".to_owned(), 14., pale)], "dark: {dark}");
        window.click(&branch_key("refs/remotes/origin/fix"));
        // The color comes little by little.
        a_while(&mut window.rt);
        let drawn = pictures_in(&window.rt, &compare);
        assert_eq!(drawn[0].2, look.text(), "dark: {dark}");

        let bar = "git-log-panel-bar";
        let icon = |name: &str| (format!("Action({name})"), 14., none);
        let expected = [
            ("Compare".to_owned(), 12., look.text()),
            icon("ExpandAll"),
            icon("CollapseAll"),
        ];
        assert_eq!(pictures_in(&window.rt, bar), expected, "dark: {dark}");
        let place = window.rect(bar);
        let of = |command| window.rect(&panel_button_key(command));
        let buttons = [SHOW_DIFF, commands::EXPAND_ALL, commands::COLLAPSE_ALL].map(of);
        let sizes = buttons.map(|button| [button[2], button[3]]);
        assert_eq!(sizes, [[20., 20.], [22., 20.], [22., 20.]]);
        let at = buttons.map(|button| button[0] - place[0]);
        assert_eq!(at, [4., 26., 50.]);
    }
}

/// RS-5: the panel of the commit in a low window: its bar and some files are there, the message under them scrolls.
#[test]
fn rs5_ui26_the_panel_of_a_low_window_has_files_and_words() {
    let window = open_with(5, (1240., 34. + 6. * COMMIT_ROW), false);
    let (files, words, panel) = (
        window.rect(FILES),
        window.rect("git-log-words"),
        window.rect(PANEL),
    );
    assert!(files[3] >= FILE_ROW * 2., "{files:?}");
    assert!(words[3] >= FILE_ROW, "{words:?}");
    assert!(bottom(files) <= words[1] + 0.5 && bottom(words) <= bottom(panel) + 0.5);
}

/// GIT-6, AR-4: a log of 50 thousand commits: the rows in sight only are built, wherever the list is, and the frame after a
/// key does not grow with the log.
#[test]
fn rs5_ar4_fifty_thousand_commits() {
    let source = Fake::new();
    let mut window = open(&source);
    source.give_all(0, 50_000);
    let mut frames = 0;
    while window.status() != "50000 commits" {
        assert!(frames < 60, "{}", window.status());
        window.rt.frame(1. / 60.);
        frames += 1;
    }
    // Fifty parts, four in a frame: no frame has them all.
    assert!(frames >= 50 / 4, "{frames}");
    window.settle();
    for keys in [[Key::End], [Key::PageUp], [Key::Home], [Key::PageDown]] {
        window.press(&keys);
        let rows = rows_of(&window.rt, LIST).len();
        assert!((10..60).contains(&rows), "{rows} rows");
        assert!(window.selected().is_some(), "in sight");
    }
}

/// U14: in Compact Mode a page of the branches is the lower rows in sight but one, and the row the keys come to under the
/// edge stands at it.
#[test]
fn u14_the_branches_scroll_by_the_rows_of_compact_mode() {
    let source = Fake::new();
    let mut branches = listing();
    let more = (0..80).map(|number| Local {
        name: format!("b{number:02}"),
        upstream: None,
        ahead_behind: None,
    });
    branches.local.extend(more);
    *source.branches.lock().unwrap() = Some(Ok(branches));
    let mut window = open_of(&source, (1200., 500.), false);
    window.rt.state.look.is_compact = true;
    source.give_all(0, 5);
    focus(&mut window.rt, BRANCHES);
    window.press(&[Key::Home]);
    let selected = |window: &Opened| {
        let rows = rows_of(&window.rt, BRANCHES).into_iter();
        let keys = rows.filter_map(|row| row.key);
        let mut selected = keys.filter(|key| is_selected(&window.rt, key));
        window.rect(&selected.next().expect("a selected row in sight"))
    };
    let (first, list) = (selected(&window), window.rect(BRANCHES));
    assert_eq!(first[3], 20., "the rows of Compact Mode");
    let page = (list[3] / 20.) as usize - 1;
    window.press(&[Key::PageDown]);
    let went = (selected(&window)[1] - first[1]) / 20.;
    assert!((went - page as f32).abs() < 0.1, "{went} rows, not {page}");
    for _ in 0..2 {
        window.press(&[Key::PageDown]);
        let row = selected(&window);
        assert!(
            (bottom(row) - bottom(list)).abs() < 1.,
            "{row:?} at the end of {list:?}"
        );
    }
}

/// UI-25: the console and the log are the tabs of the window; back on the log its list is scrolled where it was.
#[test]
fn rs5_ui25_the_log_keeps_its_place_behind_the_console() {
    let mut window = open_with(500, (1200., 500.), false);
    window.press(&[Key::PageDown, Key::PageDown, Key::PageDown]);
    let selected = window.selected().unwrap();
    let place = window.rect(&commit_key(selected));
    window
        .rt
        .state
        .view
        .select_tab(crate::console::CONSOLE_TAB)
        .unwrap();
    window.rt.invalidate();
    window.settle();
    assert!(found(&window.rt, LIST).is_none());
    window
        .rt
        .state
        .view
        .select_tab(crate::console::LOG_TAB)
        .unwrap();
    window.rt.invalidate();
    window.settle();
    assert_eq!(window.rect(&commit_key(selected)), place);
}

/// GIT-6: a key with Cmd, Ctrl or Alt is not the list's: the keymap of the application has it.
#[test]
fn rs5_git6_the_list_leaves_the_keys_of_the_keymap() {
    let mut window = open_with(20, (1200., 500.), false);
    for mods in [
        Mods {
            cmd: true,
            ..Mods::default()
        },
        Mods {
            ctrl: true,
            ..Mods::default()
        },
        Mods {
            alt: true,
            ..Mods::default()
        },
    ] {
        window.rt.key(KeyEvent {
            key: Key::Down,
            mods,
        });
        window.settle();
        assert_eq!(window.selected(), Some(0), "{mods:?}");
    }
}

const SHIFT: Mods = Mods {
    shift: true,
    ..Mods::NONE
};

/// Cmd, or Ctrl on Windows and Linux.
fn also() -> Mods {
    match cfg!(target_os = "macos") {
        true => Mods {
            cmd: true,
            ..Mods::NONE
        },
        false => Mods {
            ctrl: true,
            ..Mods::NONE
        },
    }
}

/// G10, GT-73: a press with Cmd adds a commit or takes it out, with Shift everything from the last one that was chosen
/// without it; Shift with an arrow goes on by a row. A press and an arrow alone select one again. The commands of one
/// commit get the one that leads, the others get all of them from the top down.
#[test]
fn g10_gt73_the_pointer_and_the_keys_select_several_commits() {
    let mut window = open_with(20, (1200., 700.), false);
    window.click(&commit_key(2));
    assert_eq!(window.chosen(), (Some(2), Vec::new()));
    window.press_with(also(), 5);
    assert_eq!(window.all_selected(), [2, 5]);
    assert_eq!(window.chosen(), (Some(5), vec![2, 5]));
    window.press_with(also(), 3);
    assert_eq!(window.chosen(), (Some(3), vec![2, 3, 5]));
    assert_eq!(window.focused().as_deref(), Some(LIST), "not a double one");
    window.press_with(also(), 5);
    assert_eq!(window.chosen(), (Some(3), vec![2, 3]), "the lead stays");
    window.press_with(also(), 3);
    assert_eq!(window.all_selected(), [2]);
    assert_eq!(window.chosen(), (Some(2), Vec::new()));
    window.press_with(also(), 2);
    assert_eq!(window.all_selected(), [2], "the only one stays");

    window.click(&commit_key(4));
    window.press_with(SHIFT, 7);
    assert_eq!(window.chosen(), (Some(7), vec![4, 5, 6, 7]));
    window.press_with(SHIFT, 2);
    assert_eq!(window.chosen(), (Some(2), vec![2, 3, 4]));
    window.press_shift(Key::Down);
    assert_eq!(window.chosen(), (Some(3), vec![3, 4]));
    window.press_shift(Key::End);
    assert_eq!(window.chosen(), (Some(19), (4..20).collect()));
    window.press_shift(Key::Home);
    assert_eq!(window.chosen(), (Some(0), (0..5).collect()));
    window.press_shift(Key::Enter);
    assert_eq!(window.focused().as_deref(), Some(LIST));
    window.press(&[Key::Down]);
    assert_eq!(window.all_selected(), [1]);

    // In the tree the commands get a branch, which is one.
    window.press_shift(Key::Down);
    focus(&mut window.rt, BRANCHES);
    window.settle();
    assert!(window.rt.state.view.elements().is_empty());
    assert_eq!(window.all_selected(), [1, 2], "they stay selected");
}

/// G10, GT-73: the panel has the files of all the selected commits as one tree and the message of each; a file opens its
/// difference from the first of them that changed it to the last. One more commit reads only itself.
#[test]
fn g10_gt73_the_panel_of_several_commits() {
    use ChangeKind::{Added, Deleted, Modified};
    let mut window = open_with(20, (1200., 700.), false);
    let source = window.source.clone();
    source.commit_has(
        2,
        "The second",
        &[(Added, "new.ts"), (Modified, "src/a.ts")],
    );
    source.commit_has(
        5,
        "The fifth",
        &[(Modified, "b.ts"), (Modified, "src/a.ts")],
    );
    source.commit_has(6, "The sixth", &[(Added, "b.ts"), (Deleted, "gone.ts")]);
    window.click(&commit_key(2));
    source.read.lock().unwrap().clear();
    window.press_with(also(), 5);
    let files = [
        "v work 3 files",
        "  v src 1 file",
        "    a.ts",
        "  b.ts",
        "  new.ts",
    ];
    assert_eq!(window.tree(FILES), files);
    let message = |window: &Opened, index| element(&window.rt, &message_key(index)).text;
    assert_eq!(message(&window, 0).as_deref(), Some("The second"));
    assert_eq!(message(&window, 1).as_deref(), Some("The fifth"));
    assert!(found(&window.rt, COPY_ID).is_none(), "the menu has it");
    assert!(found(&window.rt, MORE_SELECTED).is_none());
    run(&mut window.rt, SHOW_DIFF);
    double_click(&mut window.rt, &file_key(3));
    let opened = std::mem::take(&mut *source.opened.lock().unwrap());
    assert_eq!(opened.len(), 2, "{opened:?}");
    assert_eq!(opened[0], "5..2 src/a.ts");
    assert!(
        opened[1].ends_with(" b.ts") && !opened[1].contains(".."),
        "{opened:?}"
    );

    window.press_with(SHIFT, 6);
    assert_eq!(window.chosen(), (Some(6), vec![5, 6]));
    let files = [
        "v work 3 files",
        "  v src 1 file",
        "    a.ts",
        "  b.ts",
        "  gone.ts",
    ];
    assert_eq!(window.tree(FILES), files);
    let spoken = |row| label(&window.rt, &file_key(row)).unwrap();
    assert_eq!(spoken(3), "b.ts, added", "added first, then changed");
    assert_eq!(*source.read.lock().unwrap(), [5, 6], "each of them once");
}

/// G10, GT-73: of many selected commits the panel reads the newest ones and says so.
#[test]
fn g10_gt73_the_panel_of_too_many_commits() {
    let mut window = open_with(80, (1200., 700.), false);
    window.source.read.lock().unwrap().clear();
    window.press_shift(Key::End);
    assert_eq!(window.chosen().1.len(), 80);
    let words = element(&window.rt, MORE_SELECTED).text;
    let expected = "The last 50 of 80 selected commits are here";
    assert_eq!(words.as_deref(), Some(expected));
    let read = window.source.read.lock().unwrap().clone();
    assert_eq!(read, (1..50).collect::<Vec<_>>());
    // Fewer of them, the same commits in the panel: nothing is read, and the words follow.
    window.press_shift(Key::Up);
    let words = element(&window.rt, MORE_SELECTED).text;
    let expected = "The last 50 of 79 selected commits are here";
    assert_eq!(words.as_deref(), Some(expected));
    assert_eq!(window.source.read.lock().unwrap().len(), read.len());
}

/// G10, GT-73: the log that is read again has the same commits selected, once all of them came; another filter selects
/// one.
#[test]
fn g10_gt73_the_selected_commits_stay_when_the_log_is_read_again() {
    let source = Fake::new();
    *source.refs.lock().unwrap() = refs(1);
    let mut window = open(&source);
    source.give_all(1, 31);
    window.settle();
    window.click(&commit_key(1));
    window.press_with(also(), 9);
    window.press_with(also(), 3);
    assert_eq!(window.chosen(), (Some(4), vec![2, 4, 10]));
    // A new commit on top.
    *source.refs.lock().unwrap() = refs(0);
    source.state.repository_changed();
    window.settle();
    source.start(refs(0));
    let mut given = parts(0, 31, 6).into_iter();
    source.give(Fed::Part(given.next().unwrap()));
    window.settle();
    assert_eq!(
        window.all_selected(),
        [1, 3, 9],
        "one of them did not come yet"
    );
    source.give_parts(given);
    source.done();
    window.settle();
    assert_eq!(window.all_selected(), [2, 4, 10]);
    assert_eq!(window.chosen(), (Some(4), vec![2, 4, 10]));
    window.press_shift(Key::Down);
    assert_eq!(
        window.chosen(),
        (Some(5), vec![4, 5]),
        "from the one that leads"
    );

    source.state.set_author(Some("Анна".into()));
    window.settle();
    source.start(refs(0));
    source.give(Fed::Part(flat(0, 20)));
    source.done();
    window.settle();
    assert_eq!(window.chosen(), (Some(5), Vec::new()));
}

/// G10, GT-73, GT-100: the right button on one of the selected commits opens the menu of all of them, on another commit
/// the menu of that one; Copy Revision Numbers copies them the oldest first.
#[test]
fn g10_the_menu_and_the_numbers_of_several_commits() {
    let mut window = open_with(20, (1200., 700.), false);
    let menu = |window: &mut Opened, row: usize| {
        right_click(&mut window.rt, &commit_key(row));
        window.settle();
        let items = window.host.take_menu().into_iter();
        items.collect::<Vec<(String, bool)>>()
    };
    let several = |compares: bool| {
        [
            (COPY_REVISION.to_owned(), true),
            (history::pick::CHERRY_PICK.to_owned(), true),
            (history::compare::COMPARE_VERSIONS.to_owned(), compares),
            (history::pick::REVERT.to_owned(), true),
            (rewrite::SQUASH.to_owned(), true),
            (rewrite::DROP.to_owned(), true),
        ]
    };
    window.click(&commit_key(2));
    window.press_with(also(), 5);
    assert_eq!(menu(&mut window, 2), several(true));
    assert_eq!(window.chosen(), (Some(5), vec![2, 5]));
    let copied = run_and_take(&mut window, COPY_REVISION);
    assert_eq!(copied, Some(format!("{} {}", id(5), id(2))));
    window.press_with(also(), 8);
    assert_eq!(menu(&mut window, 5), several(false));
    assert!(menu(&mut window, 6).len() > 4);
    assert_eq!(window.all_selected(), [6]);
}

/// G14: the commands of a file get the selected file with the first and the last of the selected commits that changed it;
/// on a folder they do nothing.
#[test]
fn g14_the_commands_of_a_file_get_the_selected_one() {
    let mut window = open_with(20, (1200., 700.), false);
    let source = window.source.clone();
    let modified = ChangeKind::Modified;
    source.commit_has(2, "The second", &[(modified, "src/a.ts")]);
    source.commit_has(
        5,
        "The fifth",
        &[(modified, "b.ts"), (modified, "src/a.ts")],
    );
    window.click(&commit_key(2));
    window.press_with(also(), 5);
    let ran = |window: &mut Opened| {
        for command in file::OF_A_FILE {
            run(&mut window.rt, command);
        }
        std::mem::take(&mut *source.ran_on_files.lock().unwrap())
    };
    window.click(&file_key(2));
    let expected = file::OF_A_FILE.map(|command| format!("{command} 5..2 src/a.ts"));
    assert_eq!(ran(&mut window), expected);
    window.click(&file_key(3));
    let expected = file::OF_A_FILE.map(|command| format!("{command} 5..5 b.ts"));
    assert_eq!(ran(&mut window), expected);
    window.click(&file_key(1));
    assert!(ran(&mut window).is_empty(), "a folder");
}

/// G44, GT-69: when the setting says so, a press on a branch goes to its last commit, and the log stays as it is; else it
/// filters the log.
#[test]
fn g44_gt69_a_press_on_a_branch_goes_to_its_commit() {
    let mut window = open_with(20, (1200., 700.), false);
    let source = window.source.clone();
    source.goes_to_branches.store(true, Ordering::SeqCst);
    window.click(&commit_key(4));
    window.click(&branch_key(MAIN));
    assert_eq!(source.filter(source.readings() - 1), Filter::default());
    assert_eq!(source.state.filter(), Filter::default());
    assert_eq!(window.selected(), Some(0));
    assert_eq!(
        window.element().as_deref(),
        Some(MAIN),
        "the tree has it selected"
    );
    source.goes_to_branches.store(false, Ordering::SeqCst);
    window.click(&branch_key(HEAD));
    assert_eq!(source.state.filter().branch.as_deref(), Some(HEAD));
}

/// G44: the row of the tree is the first of several branches; the buttons say several values with commas.
#[test]
fn g44_the_bar_and_the_tree_with_several_values() {
    let mut window = open_with(5, (1600., 700.), false);
    let state = window.source.state.clone();
    state.set_branch(Some(format!("{MAIN} -refs/tags/v1")));
    state.set_author(Some("Анна\nBoris".into()));
    state.set_path(Some("docs\nsrc".into()));
    window.settle();
    let label_of = |command: &str| label(&window.rt, &filter_key(command)).unwrap();
    let labels = [CHOOSE_BRANCH, CHOOSE_USER, CHOOSE_PATHS].map(label_of);
    let expected = ["Branch: main, -v1", "User: Анна, Boris", "Paths: docs, src"];
    assert_eq!(labels, expected);
    assert!(is_selected(&window.rt, &branch_key(MAIN)));
}

/// G43, GT-114: the changes of the selected file, or of every file in the selected folder, are taken or reverted; with
/// several commits the items are off.
#[test]
fn g43_gt114_the_changes_of_the_selected_files() {
    let mut window = open_with(20, (1200., 700.), false);
    window.click(&commit_key(3));
    let ran = |window: &mut Opened, row: usize, command: &str| {
        window.click(&file_key(row));
        run(&mut window.rt, command);
        let ran = std::mem::take(&mut *window.source.changed.lock().unwrap());
        ran.join(", ")
    };
    // src/a.ts, src, and the root.
    let one = ran(&mut window, 4, part::REVERT_FILES);
    assert_eq!(one, "git.log-files-revert {3}: src/a.ts");
    let folder = ran(&mut window, 1, part::TAKE_FILES);
    let expected = "git.log-files-cherry-pick {3}: src/views/b.ts src/a.ts";
    assert_eq!(folder, expected);
    let root = ran(&mut window, 0, part::REVERT_FILES);
    assert_eq!(root.split(' ').count(), 5, "all three: {root}");
    window.press_with(also(), 5);
    right_click(&mut window.rt, &file_key(4));
    window.settle();
    let items: HashMap<String, bool> = window.host.take_menu().into_iter().collect();
    let of_the_files = part::OF_FILES.map(|command| items.get(command).copied());
    assert_eq!(of_the_files, [Some(false); 2]);
}

/// G43, GT-110: of a merge the panel has the files that no parent has so, and with the button the files against each parent,
/// one tree under the other; the choice stays for the next merge and for the next start. A commit that is no merge has no
/// button.
#[test]
fn g43_gt110_the_files_of_a_merge() {
    let source = Fake::new();
    *source.parents.lock().unwrap() = 2;
    let file = |kind, path: &str| ChangedFile {
        kind,
        path: path.into(),
        old_path: None,
    };
    use ChangeKind::{Added, Modified};
    let first = vec![file(Added, "docs/x.md"), file(Modified, "src/a.ts")];
    let second = vec![file(Modified, "src/a.ts"), file(Modified, "src/b.ts")];
    *source.against_parents.lock().unwrap() = vec![first, second];
    let mut window = open(&source);
    source.give_all(0, 6);
    window.settle();
    let button = panel_button_key(commands::TO_PARENTS);
    let state = |window: &Opened| is_checked(&window.rt, &button);
    assert_eq!(state(&window).as_deref(), Some("unchecked"));
    let own = ["v work 1 file", "  v src 1 file", "    a.ts"];
    assert_eq!(window.tree(FILES), own);
    run(&mut window.rt, SHOW_DIFF);
    window.host.take_ran();
    window.click(&button);
    assert_eq!(window.host.take_ran(), [commands::TO_PARENTS]);
    run(&mut window.rt, commands::TO_PARENTS);
    window.settle();
    let short = |commit: u32| id(commit).to_hex_with_len(8).to_string();
    let to = |commit: u32| format!("v Changes to {} commit {commit} 2 files", short(commit));
    let folder = |line: &str| line.to_owned();
    let to_parents = [
        to(0),
        folder("  v docs 1 file"),
        folder("    x.md"),
        folder("  v src 1 file"),
        folder("    a.ts"),
        to(1),
        folder("  v src 2 files"),
        folder("    a.ts"),
        folder("    b.ts"),
    ];
    assert_eq!(window.tree(FILES), to_parents);
    assert_eq!(state(&window).as_deref(), Some("checked"));
    // A folder of one of them closes alone, and its files are against this parent.
    window.click(&file_key(6));
    run(&mut window.rt, part::TAKE_FILES);
    let changed = std::mem::take(&mut *source.changed.lock().unwrap());
    let expected = "git.log-files-cherry-pick {0}: src/a.ts@1 src/b.ts@1";
    assert_eq!(changed, [expected]);
    window.press(&[Key::Left]);
    assert_eq!(window.tree(FILES).len(), 7);
    run(&mut window.rt, COLLAPSE_ALL);
    window.settle();
    let closed = [
        to(0),
        folder("  > docs 1 file"),
        folder("  > src 1 file"),
        to(1),
    ];
    assert_eq!(window.tree(FILES)[..4], closed);
    window.click(&commit_key(2));
    assert_eq!(window.tree(FILES).len(), 9, "the next merge");
    assert_eq!(
        source.kept("log.changes-to-parents").as_deref(),
        Some("true")
    );

    *source.parents.lock().unwrap() = 1;
    window.click(&commit_key(3));
    assert!(found(&window.rt, &button).is_none());
    let mut again = open(&source);
    source.give_all(0, 6);
    again.settle();
    assert!(found(&again.rt, &button).is_none());
    *source.parents.lock().unwrap() = 2;
    again.click(&commit_key(4));
    assert_eq!(state(&again).as_deref(), Some("checked"), "kept");
}

/// G43, GT-110: a merge that put nothing together by itself says so.
#[test]
fn g43_gt110_a_merge_without_changes_of_its_own() {
    let source = Fake::new();
    *source.parents.lock().unwrap() = 2;
    let of_one = vec![ChangedFile {
        kind: ChangeKind::Added,
        path: "x.md".into(),
        old_path: None,
    }];
    *source.against_parents.lock().unwrap() = vec![of_one, Vec::new()];
    let mut window = open(&source);
    source.give_all(0, 3);
    window.settle();
    assert_eq!(window.tree(FILES), ["v work 0 files"]);
    let words = words_of(&window.rt, &element(&window.rt, PANEL));
    let expected = "A merge of 2 parents: every file is as one of them has it";
    assert!(words.iter().any(|words| words == expected), "{words:?}");
}

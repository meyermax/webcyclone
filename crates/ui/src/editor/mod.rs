//! The editors — the station R3 of stage R (RU-5, docs/decisions/0158): the tabs in the central island, the text of a
//! document of the layer of documents of the core (`docs/decisions/0024`), its colors, the numbers of its lines, the
//! line of the caret, the selection, the input methods and undo of Rune.
//!
//! The text of a tab is Rune's `TextEdit` under the code editor of rune-kit ([`view`]); the layer of documents of the
//! core has a snapshot of each of its versions ([`tab`]), the plugins hear what changed. The core reaches the tabs
//! through the plugin `editor` ([`plugin`]): its commands — Open File first, the seam of the other stations — and the
//! side of the editor of the layer of documents ask the window through a channel ([`requests`]) that `poll` drains.
//! Writes and reads of the disk run on the threads of the core and come back the same way (AR-4).

use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use async_channel::Sender;
use rune::{KeyEvent, Tx};
use webcyclone_core::{
    Calls, ErrorCode, ProjectChanges, ProjectPaths, Runtime, SettingsStore, VcsStore, VcsUpdate,
    api::{
        commands::Argument, documents::DocumentEvent, errors::ApiError, settings::Settings as _,
        text::Range, values::Value, vcs::FileState,
    },
    documents::{DocumentStore, Now, Stamp, Unreadable, busy, changed_meanwhile, disk, not_saved},
    for_agent, is_for_agent, with_command_order,
    writes::{Failure, Patience},
};

use crate::{
    bell::{Bell, Inbox, forward},
    messages::Messages,
    navigation::{BACK, FORWARD, REOPEN_CLOSED_TAB},
    program::Joined,
    project::Project,
    shell::status_bar::DocumentStatus,
    window::{Done, Scene, State},
};

mod autosave;
pub mod background;
pub(crate) mod beside;
pub mod blame;
pub mod carets;
pub mod changes;
pub mod changes_view;
pub mod clicks;
pub mod code;
pub mod code_style;
pub mod find;
mod flash;
pub mod go_to_line;
mod groups;
pub mod guides;
pub mod history;
pub mod language;
mod on_disk;
pub(crate) mod own_files;
pub mod plugin;
pub mod requests;
pub mod sample;
pub mod shell;
mod sight;
pub mod tab;
pub mod tabs;
pub mod text;
pub mod typing;
pub(crate) mod view;
pub mod views;
pub mod visits;
pub(crate) mod words;

// What the editors are put together from, and the parts that add to them (docs/decisions/0175).
mod bar;
mod body;
mod closing;
pub mod edits;
pub mod files;
mod front;
pub mod parts;

// The directories of the parts: a line goes below the name of its part, with an empty line around the block, so that two
// themes do not write at one place.

// --- The part `completion`.
pub mod completion;
pub mod templates;

// --- The part `find`.

// --- The part `carets`.

// --- The part `typing`.

// --- The part `code_view`.

pub mod code_view;
/// Dockerfiles and the containers (R31, R30).
pub mod data;
pub mod docker;
/// The routes of the servers of the project (R29).
pub mod endpoints;
/// The files of requests to servers (R27).
pub mod http;
pub mod run_marks;
pub mod structure;

// --- The part `kinds`.

pub mod kinds;
pub mod refactor;
pub mod syntax;

// --- The part `menu`.

pub mod menu;

// --- The part `problems`.

pub mod problems;

// --- The part `splits`.

pub mod splits;
pub mod status;

// --- The part `grey`.

pub mod grammars;
pub mod grey;

// --- The part `meaning`.

pub mod meaning;

// --- The part `spelling`.

pub mod spelling;

// --- The part `regexp`.

pub mod regexp;

// --- The part `injected`.

pub mod injected;

// --- The part `runs`.

pub mod runs;
pub mod services;

// --- The part `tabs`.

// --- The part `source`.

pub mod source;

// --- The part `bookmarks`.

pub mod bookmarks;

// --- The part `debugger`.

pub mod debugger;

// --- The part `todo`.

pub mod todo;

// --- The plugin `tests`.

pub mod test_runs;

// --- The plugin `packages`.

pub mod packages;

// What plugins mark in the text (PL-8, S7).
pub mod plugin_marks;

// --- The plugin `styles`.

pub mod styles;

// --- The part `markdown`.

pub mod markdown;

#[cfg(test)]
mod tests;

pub(crate) use closing::stay;
pub use closing::{Unsaved, answer_close, ask_to_close, close, unsaved};
pub use front::{bring_to_front, take_focus};
pub(crate) use plugin::read;
pub use plugin::{EditorPlugin, plugin};
pub(crate) use requests::Opened;
pub use requests::Requests;
#[cfg(test)]
pub(crate) use view::scroll_key;
pub use view::view;

use closing::Leaving;
use history::Direction;
use language::windows::LanguageWindows;
use requests::{Answer, Asked, Request};
use tab::{Conflict, OnDisk, Tab};

/// The state of the editors of the window.
#[derive(Default)]
pub struct Editor {
    /// The documents, each by the tab that has it; the splits have the other tabs of the same documents
    /// ([`splits::tabs`]) and the order of all of them.
    pub tabs: Vec<Tab>,
    /// The tabs of the native views of plugins, such as the difference of a file ([`views`], S2).
    pub views: Vec<views::ViewTab>,
    /// How many tabs of views the plugins asked for.
    asked_for_views: u64,
    /// Who waits for tabs that have just opened (U49).
    visits: Vec<(visits::Visited, visits::Visit)>,
    /// The id of the tab in front: of a document or of a view.
    pub front: Option<u64>,
    /// What the parts of the editors keep for the window ([`parts`]).
    pub parts: parts::OfWindow,
    /// The tab whose close waits for the person's answer: save the changes or not (ED-5).
    pub closing: Option<u64>,
    /// The tabs that close when their writes end.
    pub closing_after_save: Vec<u64>,
    /// What the window did about each tab with changes since it was asked to leave them ([`unsaved`]).
    leaving: Leaving,
    next_id: u64,
    /// The field said that its text or its selection changed: `poll` tells the core.
    dirty: bool,
    /// The tab that was in front in the last `poll`: a view hears that it came to the front.
    settled: Option<u64>,
    /// The view in front takes the focus in the next `poll`.
    focus_the_view: bool,
    /// What the plugins asked of the tabs of their views.
    view_requests: Option<Inbox<views::ViewRequest>>,
    /// How high the place of the texts is.
    height: sight::Height,
    /// What the status bar has of the document in front (UI-7).
    status: Option<DocumentStatus>,
    /// Where the person was: Back and Forward, Recent Files, the closed tabs (`history`).
    pub history: Rc<RefCell<history::History>>,
    /// The line a jump landed on, while it is lit (`flash`).
    pub flash: Option<flash::Flash>,
    /// The tab whose caret a command moved, until the window scrolls to it (`sight`).
    wanted_in_sight: Option<u64>,
    /// The tab whose caret the frame on its way scrolls to.
    brought_in_sight: Option<u64>,
    /// How many times the window scrolled to a caret.
    jumps: u64,
    /// The tab that the last frame showed.
    seen: Option<u64>,
    /// The bar Go to Line over the text of a tab, when it is open.
    pub go_to_line: Option<go_to_line::GoToLine>,
    /// What is shown at the caret with the help of the providers of languages (`language`).
    pub language: language::Language,
    /// The changes of several files that Undo in one of them takes back in all (RS-13).
    groups: groups::Groups,
    /// What the person is asked about before it goes to the Trash (`files::question`).
    deleting: Vec<files::Found>,
    link: Option<Link>,
}

/// What the editors work with in the project of the window.
struct Link {
    store: DocumentStore,
    calls: Calls,
    /// Says what happens to the documents to the plugins and to the history.
    told: history::Told,
    paths: Arc<ProjectPaths>,
    settings: SettingsStore,
    runtime: Arc<dyn Runtime>,
    messages: Messages,
    requests: Inbox<Asked>,
    /// What the threads of the core found for the tabs: written files, files that changed.
    news: Inbox<News>,
    send: Sender<News>,
    disk: Inbox<Arc<ProjectChanges>>,
    /// The documents whose diagnostics changed.
    diagnosed: Inbox<BTreeSet<String>>,
    /// The windows Find and Problems, and what the tools of the language work with.
    windows: LanguageWindows,
    /// Who waits for the write of a tab, by the id of the tab.
    waiting: HashMap<u64, Vec<Answer<()>>>,
    /// The tabs to write again when the write that runs ends: their text changed meanwhile; whether a call of an agent
    /// asked for it.
    again: Vec<(u64, bool)>,
    /// The provider of version control and the statuses it gave (GIT-1), and its news.
    vcs: VcsStore,
    vcs_news: Inbox<BTreeSet<VcsUpdate>>,
    /// The program hears of every file written for the person (docs/decisions/0094).
    program: Option<Arc<dyn Joined>>,
}

/// How a write of a tab ended: the stamp of the file written, what the disk had instead of the file the tab knew, or why
/// the disk refused.
type Written = Result<Result<Stamp, Box<Now>>, Box<disk::Unwritten>>;

/// What a thread of the core found for a tab.
enum News {
    /// Whether the disk lets the file of a document be written (E57).
    Locked { name: String, is_locked: bool },
    /// The end of a write of the text `text`, whose bytes have the hash `hash`; `None`: a newer write took its place.
    Written {
        tab: u64,
        /// The file it wrote: the one of the tab may have moved since.
        file: PathBuf,
        text: Arc<str>,
        hash: u64,
        written: Option<Written>,
        /// A call of an agent began the write: the event of its end is the agent's too (docs/decisions/0165).
        by_agent: bool,
    },
    /// What the file of a tab is now, next to what the tab knew when it asked.
    Disk {
        tab: u64,
        file: PathBuf,
        known: Option<(Stamp, u64)>,
        now: Box<Now>,
    },
    /// What the person agreed to delete went to the Trash, or did not.
    Trashed {
        name: String,
        trashed: Result<(), Option<ApiError>>,
    },
    /// What went to the Trash together, for the undo (U34).
    Deleted(Vec<files::deleted::Deleted>),
    /// What was copied into the project from other places (U33).
    Made(Vec<String>),
    /// A closed document of the history did not open again.
    NotOpened {
        target: history::places::Place,
        before: Box<history::Before>,
        error: ApiError,
    },
    /// Closed files of Recent Files that are not on the disk any more.
    Gone(Vec<String>),
    /// Whether the disk lets the files of a dialog go to `to` (N17); the error is what the dialog says.
    MayGo {
        to: String,
        result: Result<(), String>,
    },
    /// The directories that go on from what is typed in the dialog Move (N17).
    Directories { typed: String, found: Vec<String> },
    /// What the disk says of the answer of a dialog of the refactorings (N50).
    Looked {
        question: u64,
        result: Result<(), String>,
    },
    /// The types that a refactoring asked for (N47).
    Types {
        question: u64,
        types: refactor::server_types::Types,
    },
    /// An undo took a move of a file back: what was `from` is `to` again (N17).
    MovedBack { from: String, to: String },
    /// The base of a document, the answer to a question of the tab ([`changes`]).
    Base {
        tab: u64,
        question: u64,
        base: Option<Arc<webcyclone_core::line_changes::Base>>,
    },
    /// What somebody waits for is open (U49).
    Visited(visits::Visited, visits::Visit),
    /// The time of a pause in the typing passed.
    Paused { tab: u64, question: u64 },
    /// The groups of changed lines of a version of the text.
    Compared {
        tab: u64,
        question: u64,
        version: u64,
        groups: Vec<webcyclone_core::line_changes::Group>,
        /// The lines of the base of the ones that have other spaces only.
        of_spaces: std::collections::BTreeSet<(usize, usize)>,
    },
}

impl News {
    /// The number of the tab it is about.
    fn tab_mut(&mut self) -> Option<&mut u64> {
        match self {
            Self::Written { tab, .. }
            | Self::Disk { tab, .. }
            | Self::Base { tab, .. }
            | Self::Paused { tab, .. }
            | Self::Compared { tab, .. } => Some(tab),
            Self::Locked { .. }
            | Self::Trashed { .. }
            | Self::Deleted(_)
            | Self::Made(_)
            | Self::NotOpened { .. }
            | Self::Gone(_)
            | Self::MayGo { .. }
            | Self::Directories { .. }
            | Self::Looked { .. }
            | Self::Types { .. }
            | Self::Visited(..)
            | Self::MovedBack { .. } => None,
        }
    }
}

impl Editor {
    pub fn of(project: &Project, view_tabs: views::ViewRequests, bell: &Bell) -> Self {
        let runtime = project.runtime.clone();
        let (send, news) = async_channel::unbounded::<News>();
        let bookmarks = project.bookmarks.bookmarks.clone();
        let breakpoints = project.debugger.breakpoints.clone();
        let history = history::History::with(bookmarks, breakpoints);
        let history = Rc::new(RefCell::new(history));
        let link = Link {
            store: project.documents.store().clone(),
            calls: project.calls.clone(),
            told: history::Told {
                calls: project.calls.clone(),
                decorations: project.services.decorations.clone(),
                history: history.clone(),
            },
            paths: project.paths.clone(),
            settings: project.settings.clone(),
            messages: project.messages.clone(),
            requests: forward(&*runtime, bell, project.editor.clone(), |requests| {
                Box::pin(requests.next())
            }),
            news: forward(&*runtime, bell, news, |news| {
                Box::pin(async move { news.recv().await.ok() })
            }),
            send,
            disk: forward(&*runtime, bell, project.watcher.subscribe(), |changes| {
                Box::pin(changes.next())
            }),
            diagnosed: forward(
                &*runtime,
                bell,
                project.services.diagnostics.subscribe(),
                |paths| Box::pin(paths.next()),
            ),
            windows: project.language.clone(),
            waiting: HashMap::new(),
            again: Vec::new(),
            vcs: project.services.vcs.clone(),
            vcs_news: forward(
                &*runtime,
                bell,
                project.services.vcs.subscribe(),
                |updates| Box::pin(updates.next()),
            ),
            program: project.program.clone(),
            runtime,
        };
        let view_requests = forward(&*project.runtime, bell, view_tabs, |requests| {
            Box::pin(async move { requests.recv().await.ok() })
        });
        let mut editor = Self {
            language: language::Language::new(link.runtime.clone(), bell),
            history,
            link: Some(link),
            view_requests: Some(view_requests),
            height: sight::Height::of(bell),
            ..Self::default()
        };
        editor.parts.kinds.open_outside = project.open_file.clone();
        crate::scratches::are_own(&mut editor, project.user.as_ref());
        crate::file_templates::are_own(&mut editor, project.user.as_ref());
        editor
    }

    /// The document in front; `None` when a view is ([`Editor::front_view`]) or no tab is open.
    pub fn front(&self) -> Option<&Tab> {
        let id = self.front?;
        self.tabs.iter().find(|tab| tab.id == id)
    }

    /// The document the person is in: the one in front, or the last one that was when a view is.
    pub fn current(&self) -> Option<&Tab> {
        self.front().or_else(|| {
            let active = self.link.as_ref()?.store.active()?;
            self.named(&active.path)
        })
    }

    /// A tab by its number: the one that has its document, or another one of it (E26).
    pub fn tab(&self, id: u64) -> Option<&Tab> {
        let document = self.tabs.iter().find(|tab| tab.id == id);
        document.or_else(|| self.parts.splits.twin(id))
    }

    pub fn tab_mut(&mut self, id: u64) -> Option<&mut Tab> {
        let document = self.tabs.iter_mut().find(|tab| tab.id == id);
        document.or_else(|| self.parts.splits.twin_mut(id))
    }

    fn front_mut(&mut self) -> Option<&mut Tab> {
        let id = self.front?;
        self.tab_mut(id)
    }

    /// A tab with what the editors work with.
    fn tab_and_link(&mut self, id: u64) -> Option<(&mut Tab, &Link)> {
        let tab = self.tabs.iter_mut().find(|tab| tab.id == id)?;
        Some((tab, self.link.as_ref()?))
    }

    /// What version control says of the file of a tab (GIT-1): the color of its name.
    pub fn status_of(&self, tab: &Tab) -> Option<FileState> {
        self.link.as_ref()?.vcs.statuses().of(&tab.name)
    }

    /// The tab of a document by its name.
    pub fn named(&self, name: &str) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.name == name)
    }

    /// The field of a tab said its text or its selection changed.
    pub(crate) fn touched(&mut self) {
        self.dirty = true;
    }
}

/// The scenes of the editors, for `--scene` (`sample`): a TypeScript file in both themes, and the long files of the
/// benchmark.
pub const SCENES: &[Scene] = &[
    ("r3-editor", |s| sample::open_sample(s, false)),
    ("r3-editor-dark", |s| sample::open_sample(s, true)),
    ("r3-10k", |s| sample::open_generated(s, 10_000)),
    ("r3-200k", |s| sample::open_generated(s, 200_000)),
    ("s1-language", |s| language::scenes::open(s, false)),
    ("s1-language-dark", |s| language::scenes::open(s, true)),
    ("s1-10k", language::scenes::open_long),
];

/// The start of a frame: what the core asked, what its threads found, what the person typed.
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let Some(link) = &s.editor.link else {
        return false;
    };
    let requests = link.requests.drain();
    let news = link.news.drain();
    let changes = link.disk.drain();
    let diagnosed = link.diagnosed.drain();
    let vcs_news = link.vcs_news.drain();
    let mut changed = false;
    for asked in requests {
        changed |= take(s, asked, tx);
    }
    for news in news {
        changed |= heard(s, news);
    }
    for changes in changes {
        look_at_the_disk(&mut s.editor, &changes);
        status::indents::look_at_the_disk(&mut s.editor, &changes, &s.bell);
    }
    for (id, said) in s.editor.language.answers() {
        changed |= language::heard(&mut s.editor, id, said);
    }
    let front = s.editor.front().map(|tab| tab.name.clone());
    if front.is_some_and(|name| diagnosed.iter().any(|paths| paths.contains(&name))) {
        changed |= language::problems::mark(&mut s.editor);
    }
    if !diagnosed.is_empty() {
        let is_about = |name: &str| diagnosed.iter().any(|paths| paths.contains(name));
        splits::tabs::diagnosed(&mut s.editor, is_about);
    }
    changed |= language::tick(&mut s.editor, now);
    changed |= views::poll(s, now, tx);
    visits::settle(&mut s.editor);
    changed |= parts::poll(s, now, tx);
    let touched = std::mem::take(&mut s.editor.dirty);
    if touched {
        let was_shown = s.editor.language.is_shown();
        changed |= follow_the_front(&mut s.editor);
        changed |= was_shown || s.editor.language.is_shown();
    }
    changed |= changes::poll(&mut s.editor, vcs_news);
    autosave::tick(&mut s.editor, now, tx);
    changed |= flash::tick(&mut s.editor, now, tx);
    changed |= markdown::tick(s, now, tx);
    changed |= sight::tick(&mut s.editor, tx);
    changed |= splits::view::tick(&mut s.editor, tx);
    changed |= s.editor.height.take_moved();
    if touched || changed {
        history::look(&s.editor);
        // Beside a tab that a plugin draws, the document that was in front last (UI-7).
        let status = s.editor.current().map(|tab| DocumentStatus {
            is_locked: s.editor.parts.kinds.locked.has(&tab.name),
            ..tab.status()
        });
        if status != s.editor.status {
            s.shell.status.document = status.clone();
            s.editor.status = status;
            changed = true;
        }
    }
    changed
}

/// The keys of the editors that the field does not take. The keymap of the core (R4) comes first; the field of Rune
/// does typing, the caret, the selection, the clipboard and undo itself.
pub fn on_key(_s: &mut State, _event: &KeyEvent, _tx: &mut Tx) -> bool {
    false
}

/// The commands of the editors that the window does in the keystroke that runs them: the commands of the language, whose
/// question is about the text of that moment, the ones of the parts ([`parts`]) and the ones of the plugin `ui` that they
/// do, such as the next and the previous tab.
pub fn run(s: &mut State, command: &str, args: Vec<Argument>, tx: &mut Tx) -> Done {
    // The keys typed into the bar of Go to Line are not about the text behind it (ED-3).
    let bar = s.editor.go_to_line.as_ref();
    if bar.is_some_and(|bar| bar.field.focused) && language::is_command(command) {
        return Done::Did(Ok(()));
    }
    if language::link::run(s, command, tx)
        || language::documentation::window::run(s, command)
        || packages::registry::run(s, command)
        || s.editor.front().is_some() && language::run(&mut s.editor, command)
    {
        return Done::Did(Ok(()));
    }
    let editor = &mut s.editor;
    match command {
        plugin::GO_TO_LINE if go_to_line::open(editor) => return Done::Did(Ok(())),
        BACK => return Done::Did(history::go(editor, Direction::Back)),
        FORWARD => return Done::Did(history::go(editor, Direction::Forward)),
        REOPEN_CLOSED_TAB => return Done::Did(history::reopen_closed_tab(editor)),
        _ => {}
    }
    match parts::run(s, command, &args, tx) {
        Some(result) => Done::Did(result),
        // Ours, and there is no text to do it in: a plugin that runs one hears that, and not that nobody knows it.
        None if language::is_command(command) || command == plugin::GO_TO_LINE => {
            Done::Did(Err(no_editor(command)))
        }
        None => Done::NotMine(args),
    }
}

/// Does a request of the core as a part of the command that asked. Whether something changed.
fn take(s: &mut State, asked: requests::Asked, tx: &mut Tx) -> bool {
    with_command_order(asked.order, || match asked.by_agent {
        true => answer_an_agent(s, asked.request, tx),
        false => {
            answer(s, asked.request, tx);
            true
        }
    })
}

/// Answers a request a call of an agent made: the plugins hear of what it changed as of a part of that call
/// (docs/decisions/0102), and of what the person did before it as of the person's.
fn answer_an_agent(s: &mut State, request: Request, tx: &mut Tx) -> bool {
    if s.editor.dirty {
        follow_the_front(&mut s.editor);
    }
    for_agent(|| {
        answer(s, request, tx);
        follow_the_front(&mut s.editor);
    });
    true
}

/// Answers a request of the core.
fn answer(s: &mut State, request: Request, tx: &mut Tx) {
    let editor = &mut s.editor;
    match request {
        Request::Select {
            name,
            place,
            to,
            answer,
        } => {
            let found = editor.named(&name).map(|tab| tab.id);
            if let Some(id) = found {
                let id = splits::tabs::place(editor, id, to, false);
                bring_to_front(editor, id);
                select(editor, id, place);
            }
            let _ = answer.try_send(Ok(found.is_some()));
        }
        Request::Open {
            opened,
            place,
            to,
            answer,
        } => {
            let is_new = editor.named(&opened.name).is_none();
            let id = open(editor, *opened);
            let id = splits::tabs::place(editor, id, to, is_new);
            bring_to_front(editor, id);
            select(editor, id, place);
            let _ = answer.try_send(Ok(()));
        }
        Request::InWhichEncoding { name, answer } => {
            let _ = answer.try_send(code_view::encodings::ask(s, &name));
        }
        Request::Picture { opened, to, answer } => {
            kinds::viewer::open(s, *opened, to);
            let _ = answer.try_send(Ok(()));
        }
        Request::Edit {
            edits,
            on_disk,
            answer,
        } => {
            let _ = answer.try_send(edit(editor, edits, on_disk));
        }
        Request::Save { names, answer } => save_named(editor, names, answer),
        Request::IsOpen { name, answer } => {
            let mut names = editor.tabs.iter().map(|tab| &tab.name);
            let _ = answer.try_send(Ok(names.any(|open| files::tabs::is_in(open, &name))));
        }
        Request::Moved { from, to, answer } => {
            files::tabs::follow_the_move(editor, &from, &to);
            let _ = answer.try_send(Ok(()));
        }
        Request::Refactor { asked, answer } => {
            refactor::asked::open(editor, asked);
            let _ = answer.try_send(Ok(()));
        }
        Request::Moving { answer } => {
            let _ = answer.try_send(Ok(editor.groups.moving()));
        }
        Request::Refactored {
            change,
            done,
            joins,
            answer,
        } => {
            let refactor::plan::Done {
                on_disk,
                in_editors,
            } = done;
            let groups = &mut editor.groups;
            groups.moved(&change.from, &change.to, on_disk, in_editors, joins);
            let _ = answer.try_send(Ok(()));
        }
        Request::Made { name, answer } => {
            editor.groups.made(vec![name.clone()]);
            let _ = answer.try_send(Ok(()));
            files::to_git::made(s, vec![name]);
        }
        Request::AskToDelete { found, answer } => {
            editor.deleting = found;
            editor.groups.keeps_what_was_made();
            let _ = answer.try_send(Ok(()));
        }
        Request::Command {
            command,
            args,
            answer,
        } => command_of_the_plugin(s, &command, args, answer, tx),
    }
}

/// A tab for a file read in the background; the one it has if it has one already.
pub fn open(editor: &mut Editor, mut opened: requests::Opened) -> u64 {
    if let Some(tab) = editor.named(&opened.name) {
        return tab.id;
    }
    editor.next_id += 1;
    let id = editor.next_id;
    let language = kinds::types::language_of_text(editor, &opened.name, &opened.read.file.text);
    let link = editor.link.as_ref();
    let version = link.map_or(1, |link| link.store.next_version());
    let properties = source::saving::opened(editor, &mut opened);
    let indentation = kinds::settings::indentation_of(editor, opened.indents);
    let mut tab = Tab::new(id, opened, language, indentation, version);
    source::saving::remember(&mut tab, properties);
    if let Some(link) = &editor.link {
        tab.publish(&link.store);
        link.told
            .document_event(&tab.language, DocumentEvent::Opened(tab.record()));
    }
    editor.tabs.push(tab);
    parts::opened(editor, id);
    id
}

/// The tab of a file that somebody opened is in front: the parts hear of it, and the place that came with the file
/// (`editor.open-file` with a line) is selected. That is a jump, however short (NAV-7).
fn select(editor: &mut Editor, id: u64, place: Option<Range>) {
    parts::asked_for(editor, id);
    if let Some(place) = place {
        editor.history.borrow_mut().mark_jump();
        place_the_caret(editor, id, place);
    }
}

/// Selects a place of the text of a tab; its line is lit for a moment.
fn place_the_caret(editor: &mut Editor, id: u64, place: Range) {
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    let start = text::offset(&tab.edit.text, place.start);
    let end = text::offset(&tab.edit.text, place.end);
    // The caret is where the place starts: at the name a jump goes to, not after it.
    tab.select(end.max(start), start);
    flash::start(editor, id, start);
    sight::want(editor, id);
    editor.dirty = true;
}

/// The text of the tab in front changed or its caret moved: a new version for the store and the plugins, where the
/// person is for `documents.active`.
fn follow_the_front(editor: &mut Editor) -> bool {
    let Some(link) = &editor.link else {
        return false;
    };
    let (store, told) = (link.store.clone(), link.told.clone());
    let Some(id) = editor.front else {
        return false;
    };
    let Some(tab) = editor.tab_mut(id) else {
        return false;
    };
    let was_modified = tab.is_modified();
    let changed = tab.follow(&store);
    let mut typed = None;
    let is_new = changed.is_some();
    if let Some(event) = changed {
        if let DocumentEvent::Changed(change) = &event {
            typed = tab.typed(change);
        }
        told.document_event(&tab.language, event);
        // A text that is as the disk has it was read again, not changed by the person.
        if tab.is_modified() {
            let place = history::places::Place::new(tab.name.as_str(), caret_of(tab));
            told.history.borrow_mut().changed(place);
        }
    }
    if let Some(active) = tab.selection(&store) {
        told.document_event(&tab.language, DocumentEvent::SelectionChanged(active));
    }
    let title_changed = tab.is_modified() != was_modified;
    // The questions come after the plugins heard of the change they are about.
    if is_new {
        language::text_changed(editor, typed.as_deref());
        parts::text_changed(editor, id, typed.as_deref());
    } else {
        language::caret_moved(editor);
        parts::caret_moved(editor, id);
    }
    title_changed
}

/// `documents.apply` on open documents: all of them or none, as one step of undo each, which takes back the files that
/// the same change wrote to the disk too ([`groups`]).
fn edit(
    editor: &mut Editor,
    edits: Vec<webcyclone_core::documents::EditorEdits>,
    on_disk: Vec<webcyclone_core::documents::DiskChange>,
) -> Result<(), ApiError> {
    // Whatever the person typed since the last frame is a version first.
    follow_the_front(editor);
    for edits in &edits {
        let Some(tab) = editor.named(&edits.path) else {
            return Err(changed_meanwhile(&edits.path));
        };
        if tab.version != edits.version {
            return Err(changed_meanwhile(&edits.path));
        }
        if tab.is_composing() {
            return Err(busy(&edits.path));
        }
    }
    let Some(link) = &editor.link else {
        return Ok(());
    };
    let (store, told) = (link.store.clone(), link.told.clone());
    let mut members = Vec::with_capacity(edits.len());
    for edits in edits {
        let Some(id) = editor.named(&edits.path).map(|tab| tab.id) else {
            continue;
        };
        let Some(tab) = editor.tab_mut(id) else {
            continue;
        };
        let before = tab.snapshot.clone();
        tab::apply(&mut tab.edit, &edits.edits);
        if let Some(event) = tab.commit(&store, edits.in_sequence) {
            told.document_event(&tab.language, event);
        }
        members.push(groups::Member {
            tab: id,
            name: edits.path,
            back: groups::back(&before, &edits.edits),
            before,
            after: tab.snapshot.clone(),
        });
    }
    editor.groups.keep(members, on_disk);
    Ok(())
}

/// Whether the person wants the documents saved by themselves (ED-5): the setting `editor.autosave`, on by default.
fn autosaves(editor: &Editor) -> bool {
    let Some(link) = &editor.link else {
        return false;
    };
    !matches!(
        link.settings.get(plugin::AUTOSAVE.into()),
        Ok(Value::Boolean(false))
    )
}

/// Writes the text of a tab in the background, if it has changes; `answer` hears when it is on the disk.
pub fn save(editor: &mut Editor, id: u64, answer: Option<Answer<()>>) {
    source::saving::clean(editor, id);
    let Some(tab) = editor.tabs.iter_mut().find(|tab| tab.id == id) else {
        if let Some(answer) = answer {
            let _ = answer.try_send(Ok(()));
        }
        return;
    };
    let Some(link) = &mut editor.link else {
        return;
    };
    // What was typed since the last frame goes too.
    if let Some(event) = tab.follow(&link.store) {
        link.told.document_event(&tab.language, event);
    }
    if !tab.is_modified() || tab.conflict.is_some() {
        if let Some(answer) = answer {
            let result = match &tab.conflict {
                Some(_) => Err(not_saved(&tab.name, "the file changed on the disk")),
                None => Ok(()),
            };
            let _ = answer.try_send(result);
        }
        return;
    }
    if let Some(answer) = answer {
        link.waiting.entry(id).or_default().push(answer);
    }
    let by_agent = is_for_agent();
    if tab.saving {
        match link.again.iter_mut().find(|(again, _)| *again == id) {
            Some((_, of_agent)) => *of_agent |= by_agent,
            None => link.again.push((id, by_agent)),
        }
        return;
    }
    tab.saving = true;
    let text = tab.snapshot.clone();
    let bytes = tab.bytes();
    tab.format.goes_to_the_disk();
    let hash = disk::hash(bytes.as_deref().unwrap_or_default());
    tab.writing = Some(hash);
    let known = tab.on_disk.known();
    let (file, name) = (tab.file.clone(), tab.name.clone());
    let wanted = tab.wanted(&link.paths);
    let still = {
        let name = name.clone();
        move |target: &Path| match disk::now(target, &name, known, wanted) {
            Now::Same | Now::SameBytes(_) => Ok(()),
            // A file the tab knows is gone is written again.
            Now::Missing if known.is_none() => Ok(()),
            now => Err(Box::new(now)),
        }
    };
    // A letter that the encoding has no byte for is not written as another one (U57).
    let written = bytes
        .map(|bytes| disk::write_again(&file, bytes, &name, Patience::Again, None, still))
        .map_err(|missing| disk::Unwritten {
            error: disk::no_letter(&name, tab.format.encoding, &text, missing),
            failure: Failure::Other,
        });
    let send = link.send.clone();
    link.runtime.spawn(Box::pin(async move {
        let written = match written {
            Ok(written) => written.await,
            Err(unwritten) => Some(Err(Box::new(unwritten))),
        };
        let _ = send
            .send(News::Written {
                tab: id,
                file,
                text,
                hash,
                written,
                by_agent,
            })
            .await;
    }));
}

/// `documents.save`: the tabs of the names, together.
fn save_named(editor: &mut Editor, names: Vec<String>, answer: Answer<()>) {
    let mut answers = Vec::new();
    for name in names {
        let Some(id) = editor.named(&name).map(|tab| tab.id) else {
            continue;
        };
        let (one, answered) = async_channel::bounded(1);
        save(editor, id, Some(one));
        answers.push(answered);
    }
    all_answers(editor, answers, answer);
}

/// Answers `answer` when every one of `answers` came: the first error, else done.
fn all_answers(
    editor: &Editor,
    answers: Vec<async_channel::Receiver<Result<(), ApiError>>>,
    answer: Answer<()>,
) {
    let Some(link) = &editor.link else {
        let _ = answer.try_send(Ok(()));
        return;
    };
    link.runtime.spawn(Box::pin(async move {
        let mut result = Ok(());
        for answered in answers {
            let one = answered.recv().await.unwrap_or(Ok(()));
            if result.is_ok() {
                result = one;
            }
        }
        let _ = answer.send(result).await;
    }));
}

/// What a thread of the core found. Returns whether the tabs look another way now.
fn heard(s: &mut State, news: News) -> bool {
    match &news {
        News::Written { by_agent: true, .. } => for_agent(|| take_news(s, news)),
        _ => take_news(s, news),
    }
}

fn take_news(s: &mut State, mut news: News) -> bool {
    let editor = &mut s.editor;
    if let Some(tab) = news.tab_mut() {
        // The person may have gone over to another tab of the document since.
        *tab = editor.parts.splits.document_of(*tab);
    }
    match news {
        News::Written {
            tab: id,
            file,
            text,
            hash,
            written,
            ..
        } => {
            let Some(written) = written else {
                return false; // a newer write took its place
            };
            let is_elsewhere =
                !matches!(written, Ok(Ok(_))) && files::tabs::has_moved(editor, id, &file);
            let result = match is_elsewhere {
                // The file moved before it was written: the text goes where the file is now.
                true => {
                    if let Some(tab) = editor.tab_mut(id) {
                        tab.saving = false;
                        tab.writing = None;
                    }
                    save(editor, id, None);
                    if editor.tab(id).is_some_and(|tab| tab.saving) {
                        return true;
                    }
                    Ok(())
                }
                false => written_tab(editor, id, text, hash, written),
            };
            let Some(link) = &mut editor.link else {
                return true;
            };
            for answer in link.waiting.remove(&id).unwrap_or_default() {
                let _ = answer.try_send(result.clone());
            }
            if let Some(at) = link.again.iter().position(|(again, _)| *again == id) {
                match link.again.remove(at) {
                    (id, true) => for_agent(|| save(editor, id, None)),
                    (id, false) => save(editor, id, None),
                }
            }
            let closes = editor.closing_after_save.contains(&id);
            if closes && result.is_ok() {
                close(editor, id);
            } else {
                // The write failed: the tab stays, also when a later write does not.
                editor.closing_after_save.retain(|closing| *closing != id);
            }
            true
        }
        // The file is somewhere else since: the tab looked at it there.
        News::Disk { tab, file, .. } if files::tabs::has_moved(editor, tab, &file) => false,
        News::Disk {
            tab, known, now, ..
        } => disk_news(editor, tab, known, *now),
        News::Trashed { name, trashed } => {
            match trashed {
                Ok(()) => files::tabs::close_the_deleted(editor, &name),
                Err(error) => {
                    if let (Some(error), Some(link)) = (error, &editor.link) {
                        link.messages.command_failed(error);
                    }
                }
            }
            true
        }
        News::Made(names) => {
            editor.groups.made(names.clone());
            files::to_git::made(s, names);
            false
        }
        News::Deleted(all) => {
            let names = all.iter().map(|it| it.name.clone()).collect();
            editor.groups.deleted(all);
            files::to_git::deleted(s, names);
            false
        }
        News::NotOpened {
            target,
            before,
            error,
        } => {
            history::not_opened(editor, &target, *before, error);
            false
        }
        News::Gone(paths) => {
            for path in &paths {
                editor.history.borrow_mut().forget(path);
            }
            crate::palettes::forget_files(s, &paths)
        }
        News::MayGo { to, result } => {
            refactor::asked::heard(editor, &to, result);
            true
        }
        News::Directories { typed, found } => {
            refactor::asked::offer(editor, &typed, found);
            true
        }
        News::Looked { question, result } => {
            refactor::form::looked(editor, question, result);
            true
        }
        News::Types { question, types } => {
            refactor::server_types::heard(editor, question, &types);
            true
        }
        News::Visited(visited, visit) => {
            editor.visits.push((visited, visit));
            false
        }
        News::MovedBack { from, to } => {
            files::tabs::follow_the_move(editor, &from, &to);
            true
        }
        News::Base {
            tab,
            question,
            base,
        } => changes::based(editor, tab, question, base),
        News::Paused { tab, question } => {
            changes::paused(editor, tab, question);
            false
        }
        News::Locked { name, is_locked } => kinds::lock::heard(editor, name, is_locked),
        News::Compared {
            tab,
            question,
            version,
            groups,
            of_spaces,
        } => changes::compared(editor, tab, question, version, (groups, of_spaces)),
    }
}

/// The end of a write of a tab: what the tab knows of its file now.
fn written_tab(
    editor: &mut Editor,
    id: u64,
    text: Arc<str>,
    hash: u64,
    written: Written,
) -> Result<(), ApiError> {
    let Some(link) = &editor.link else {
        return Ok(());
    };
    let (store, told, messages) = (link.store.clone(), link.told.clone(), link.messages.clone());
    let program = link.program.clone();
    let Some(tab) = editor.tab_mut(id) else {
        return Ok(());
    };
    tab.saving = false;
    tab.writing = None;
    match written {
        Ok(Ok(stamp)) => {
            tab.written(text, stamp, hash);
            tab.publish(&store);
            if let Some(program) = program {
                program.saved(&tab.file);
            }
            told.document_event(&tab.language, DocumentEvent::Saved(tab.record()));
            Ok(())
        }
        Ok(Err(now)) => {
            learn(tab, *now);
            tab.publish(&store);
            Err(not_saved(&tab.name, "the file changed on the disk"))
        }
        Err(unwritten) => {
            let disk::Unwritten { error, .. } = *unwritten;
            let why = error.message.clone();
            tab.unwritten = Some(why.clone());
            messages.command_failed(error);
            Err(not_saved(&tab.name, &why))
        }
    }
}

/// What a tab learns of its file from a look at the disk.
fn learn(tab: &mut Tab, now: Now) {
    match now {
        // The disk has again what the tab knew: there is nothing to choose any more.
        Now::Same => tab.conflict = None,
        Now::SameBytes(stamp) => {
            tab.conflict = None;
            if let OnDisk::File { hash, .. } = tab.on_disk {
                tab.on_disk = OnDisk::File { stamp, hash };
            }
        }
        Now::Changed(read) => tab.conflict = Some(Conflict::Changed(read)),
        Now::NotText(Unreadable { error, .. }) => {
            tab.conflict = Some(Conflict::NotText {
                reason: error.message,
            });
        }
        Now::Missing => tab.on_disk = tab.on_disk.gone(),
    }
}

/// The watcher of the project saw files change: the tabs of those files look at them, on a thread of the core.
fn look_at_the_disk(editor: &mut Editor, changes: &ProjectChanges) {
    let Some(link) = &editor.link else {
        return;
    };
    let is_touched = |name: &str| {
        let is_named = changes.files.iter().any(|file| file.path == name);
        let in_rescan = changes
            .rescan
            .iter()
            .any(|dir| dir.is_empty() || name.starts_with(&format!("{dir}/")));
        changes.everything || changes.begins.is_some() || is_named || in_rescan
    };
    for tab in &editor.tabs {
        if is_touched(&tab.name) {
            look_at_the_file(link, tab);
            kinds::lock::look(link, tab.name.clone());
        }
    }
    kinds::viewer::look_again(editor, is_touched);
    markdown::look_again(editor, is_touched);
}

/// A tab looks at its file, on a thread of the core ([`News::Disk`]).
fn look_at_the_file(link: &Link, tab: &Tab) {
    let (id, known) = (tab.id, tab.on_disk.known());
    let (file, name) = (tab.file.clone(), tab.name.clone());
    let wanted = tab.wanted(&link.paths);
    let send = link.send.clone();
    link.runtime.spawn(Box::pin(async move {
        let now = Box::new(on_disk::look(&file, &name, known, wanted));
        let _ = send
            .send(News::Disk {
                tab: id,
                file,
                known,
                now,
            })
            .await;
    }));
}

/// What the file of a tab is now (ED-5): a tab without changes takes the text of the disk, as one step of undo; a tab
/// with changes asks what to do; a file that is gone makes the tab one with changes.
fn disk_news(editor: &mut Editor, id: u64, known: Option<(Stamp, u64)>, now: Now) -> bool {
    let Some(link) = &editor.link else {
        return false;
    };
    let (store, told) = (link.store.clone(), link.told.clone());
    let Some(tab) = editor.tab_mut(id) else {
        return false;
    };
    // The tab wrote or read the file since it asked: its answer is about another file.
    if tab.on_disk.known() != known {
        return false;
    }
    // Its own write: the watcher may see it before the window hears that it ended.
    if let Now::Changed(read) = &now
        && (tab.writing == Some(read.hash))
    {
        return false;
    }
    match now {
        Now::Changed(read) if !tab.is_modified() && tab.conflict.is_none() => {
            told.history.borrow().from_the_disk(&tab.name);
            tab.take_from_disk(read);
            if let Some(event) = tab.follow(&store) {
                told.document_event(&tab.language, event);
            }
        }
        now => {
            learn(tab, now);
            tab.publish(&store);
        }
    }
    true
}

/// A command of the plugin `editor` that the window does.
fn command_of_the_plugin(
    s: &mut State,
    command: &str,
    args: Vec<Argument>,
    answer: Answer<()>,
    tx: &mut Tx,
) {
    if let Some(result) = parts::run(s, command, &args, tx) {
        let _ = answer.try_send(result);
        return;
    }
    let editor = &mut s.editor;
    let front = editor.front;
    let result = match command {
        plugin::SAVE => match front {
            Some(id) => return source::saving::save_as_asked(editor, id, Some(answer)),
            None => Err(no_editor(command)),
        },
        plugin::SAVE_ALL => {
            let ids: Vec<u64> = editor.tabs.iter().map(|tab| tab.id).collect();
            let mut answers = Vec::new();
            for id in ids {
                let (one, answered) = async_channel::bounded(1);
                source::saving::save_as_asked(editor, id, Some(one));
                answers.push(answered);
            }
            return all_answers(editor, answers, answer);
        }
        plugin::KEEP_CHANGES => match front {
            Some(id) => {
                keep_changes(editor, id);
                Ok(())
            }
            None => Err(no_editor(command)),
        },
        plugin::RELOAD_FROM_DISK => match front {
            Some(id) => {
                reload(editor, id);
                Ok(())
            }
            None => Err(no_editor(command)),
        },
        plugin::NEXT_CHANGE | plugin::PREVIOUS_CHANGE | plugin::REVERT_CHANGE
            if editor.front().is_none() =>
        {
            Err(no_editor(command))
        }
        plugin::NEXT_CHANGE | plugin::PREVIOUS_CHANGE => {
            changes::go_to_change(editor, command == plugin::NEXT_CHANGE);
            Ok(())
        }
        plugin::REVERT_CHANGE => {
            changes::revert_selected(editor);
            Ok(())
        }
        asked if editor.front().is_some() && language::run(editor, asked) => Ok(()),
        plugin::GO_TO_LINE => match go_to_line::open(editor) {
            true => Ok(()),
            false => Err(no_editor(command)),
        },
        action => match front.and_then(|id| editor.tab_mut(id)) {
            Some(tab) => {
                let id = tab.id;
                text_action(tab, action, tx);
                editor.dirty = true;
                if action == plugin::UNDO {
                    groups::undone(editor, id);
                }
                Ok(())
            }
            None => Err(no_editor(command)),
        },
    };
    let _ = answer.try_send(result);
}

/// Undo, Redo, Select All and the clipboard on the field of a tab, as its keys do them.
fn text_action(tab: &mut Tab, action: &str, tx: &mut Tx) {
    let edit = &mut tab.edit;
    match action {
        plugin::UNDO => edit.undo(),
        plugin::REDO => edit.redo(),
        plugin::SELECT_ALL => edit.set_selection(0, edit.text.len()),
        plugin::COPY | plugin::CUT => {
            let selected = edit.selected().to_owned();
            if !selected.is_empty() {
                tx.copy(selected);
                if action == plugin::CUT {
                    edit.insert("");
                }
            }
        }
        plugin::PASTE => {
            let id = tab.id;
            tx.read_clipboard(move |s: &mut State, content, _tx| {
                let text = content.text();
                if text.is_empty() {
                    return;
                }
                if let Some(tab) = s.editor.tab_mut(id) {
                    tab.edit.insert(&text.replace("\r\n", "\n"));
                    s.editor.dirty = true;
                }
            });
        }
        _ => {}
    }
}

/// The error of a command of the tab in front when no tab is open.
fn no_editor(command: &str) -> ApiError {
    ErrorCode::DocumentsNotOpen.error(
        format!("command {command}"),
        "no document is open in an editor",
        "an open document",
        "open a file with the command `editor.open-file` first",
    )
}

/// Keep Mine: the text of the tab stays, and the next save writes it over the file of the disk.
fn keep_changes(editor: &mut Editor, id: u64) {
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    match tab.conflict.take() {
        Some(Conflict::Changed(read)) => {
            tab.on_disk = OnDisk::File {
                stamp: read.stamp,
                hash: read.hash,
            };
            // Whether the text has to be saved is about what is on the disk now: it may be what the tab saved before.
            tab.saved = Arc::from(read.file.text);
            tab.is_it_the_saved_one();
        }
        // The file cannot be read: the save writes the text over whatever it is.
        Some(Conflict::NotText { .. }) => tab.on_disk = OnDisk::Deleted { was: None },
        None => {}
    }
    if let Some((tab, link)) = editor.tab_and_link(id) {
        tab.publish(&link.store);
    }
    editor.dirty = true;
}

/// Take from the Disk: the text of the file replaces the one of the tab, which undo takes back.
fn reload(editor: &mut Editor, id: u64) {
    let Some(link) = &editor.link else {
        return;
    };
    let (store, told) = (link.store.clone(), link.told.clone());
    let paths = link.paths.clone();
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    let read = match tab.conflict.take() {
        Some(Conflict::Changed(read)) => read,
        other => {
            tab.conflict = other;
            match disk::read(&tab.file, &tab.name, tab.wanted(&paths)) {
                Ok(read) => read,
                Err(_) => return,
            }
        }
    };
    tab.take_from_disk(read);
    tab.conflict = None;
    if let Some(event) = tab.follow(&store) {
        told.document_event(&tab.language, event);
    }
    tab.publish(&store);
}

/// Saves the documents with changes, if the person wants it: the window lost the focus, or the terminal got it (ED-5).
pub fn save_all_by_itself(editor: &mut Editor) {
    if autosaves(editor) && autosave::on_switch(editor) {
        let ids: Vec<u64> = editor.tabs.iter().map(|tab| tab.id).collect();
        for id in ids {
            save(editor, id, None);
        }
    }
}

/// Where the caret of a tab is, for the next run of the program (REL-3).
pub(crate) fn caret_of(tab: &Tab) -> webcyclone_core::api::text::Position {
    text::position(&tab.edit.text, tab.edit.focus)
}

/// The caret of a tab that opened again goes where it was.
pub(crate) fn put_caret(editor: &mut Editor, id: u64, caret: webcyclone_core::api::text::Position) {
    if let Some(tab) = editor.tab_mut(id) {
        let at = text::offset(&tab.edit.text, caret);
        tab.select(at, at);
        editor.touched();
    }
}

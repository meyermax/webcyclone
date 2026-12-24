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
    for_agent, is_for_agent,
    writes::Patience,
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

pub mod changes;
pub mod changes_view;
pub mod code;
pub mod files;
mod flash;
pub mod go_to_line;
mod groups;
pub mod guides;
pub mod history;
pub mod language;
mod on_disk;
pub mod plugin;
pub mod requests;
pub mod sample;
mod sight;
pub mod tab;
pub mod text;
pub(crate) mod view;
pub mod views;
mod words;

#[cfg(test)]
mod tests;

pub(crate) use plugin::read;
pub use plugin::{EditorPlugin, plugin};
pub(crate) use requests::Opened;
pub use requests::Requests;
#[cfg(test)]
pub(crate) use view::scroll_key;
pub use view::view;

use history::Direction;
use language::windows::LanguageWindows;
use requests::{Answer, Asked, Request};
use tab::{Conflict, OnDisk, Tab};

/// The state of the editors of the window.
#[derive(Default)]
pub struct Editor {
    /// In the order of the tab bar.
    pub tabs: Vec<Tab>,
    /// The tabs of the native views of plugins, such as the difference of a file ([`views`], S2).
    pub views: Vec<views::ViewTab>,
    /// The id of the tab in front: of a document or of a view.
    pub front: Option<u64>,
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
    deleting: Option<files::Found>,
    link: Option<Link>,
}

/// What was done about the tabs with changes before the window leaves its documents.
#[derive(Default)]
struct Leaving {
    /// The ones whose writes began.
    written: Vec<u64>,
    /// The one the person is asked about.
    asked: Option<u64>,
    /// The ones whose changes the person lets go, at their versions: what is typed since is asked about.
    let_go: Vec<(u64, u32)>,
}

/// Whether the window may leave its documents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsaved {
    /// Every document is on the disk, or the person gave its changes up.
    Nothing,
    /// The disk writes, or the person is asked.
    Waits,
    /// The person answered Cancel, or Save did not work: the document stays.
    Kept,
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
    /// A closed document of the history did not open again.
    NotOpened {
        target: history::places::Place,
        before: Box<history::Before>,
        error: ApiError,
    },
    /// Closed files of Recent Files that are not on the disk any more.
    Gone(Vec<String>),
    /// The base of a document, the answer to a question of the tab ([`changes`]).
    Base {
        tab: u64,
        question: u64,
        base: Option<Arc<webcyclone_core::line_changes::Base>>,
    },
    /// The time of a pause in the typing passed.
    Paused { tab: u64, question: u64 },
    /// The groups of changed lines of a version of the text.
    Compared {
        tab: u64,
        question: u64,
        version: u64,
        groups: Vec<webcyclone_core::line_changes::Group>,
    },
}

impl Editor {
    pub fn of(project: &Project, view_tabs: views::ViewRequests, bell: &Bell) -> Self {
        let runtime = project.runtime.clone();
        let (send, news) = async_channel::unbounded::<News>();
        let history = Rc::<RefCell<history::History>>::default();
        let link = Link {
            store: project.documents.store().clone(),
            calls: project.calls.clone(),
            told: history::Told {
                calls: project.calls.clone(),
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
        Self {
            language: language::Language::new(link.runtime.clone(), bell),
            history,
            link: Some(link),
            view_requests: Some(view_requests),
            height: sight::Height::of(bell),
            ..Self::default()
        }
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

    pub fn tab(&self, id: u64) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.id == id)
    }

    pub fn tab_mut(&mut self, id: u64) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| tab.id == id)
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
        changed |= match asked.by_agent {
            true => answer_an_agent(s, asked.request, tx),
            false => {
                answer(s, asked.request, tx);
                true
            }
        };
    }
    for news in news {
        changed |= heard(s, news);
    }
    for changes in changes {
        look_at_the_disk(&mut s.editor, &changes);
    }
    for (id, said) in s.editor.language.answers() {
        changed |= language::heard(&mut s.editor, id, said);
    }
    let front = s.editor.front().map(|tab| tab.name.clone());
    if front.is_some_and(|name| diagnosed.iter().any(|paths| paths.contains(&name))) {
        changed |= language::problems::mark(&mut s.editor);
    }
    changed |= language::tick(&mut s.editor, now);
    changed |= views::poll(s, now, tx);
    let touched = std::mem::take(&mut s.editor.dirty);
    if touched {
        let was_shown = s.editor.language.is_shown();
        changed |= follow_the_front(&mut s.editor);
        changed |= was_shown || s.editor.language.is_shown();
    }
    changed |= changes::poll(&mut s.editor, vcs_news);
    changed |= flash::tick(&mut s.editor, now, tx);
    changed |= sight::tick(&mut s.editor, tx);
    changed |= s.editor.height.take_moved();
    if touched || changed {
        history::look(&s.editor);
        // Beside a tab that a plugin draws, the document that was in front last (UI-7).
        let status = s.editor.current().map(Tab::status);
        if status != s.editor.status {
            s.shell.status.document = status.clone();
            s.editor.status = status;
            changed = true;
        }
    }
    changed
}

/// The focus goes to the text of the document in front; whether there is one.
pub fn take_focus(editor: &mut Editor) -> bool {
    let tab = editor.front.and_then(|id| editor.tab_mut(id));
    match tab {
        Some(tab) => {
            tab.edit.focused = true;
            true
        }
        None => false,
    }
}

/// The keys of the editors that the field does not take. The keymap of the core (R4) comes first; the field of Rune
/// does typing, the caret, the selection, the clipboard and undo itself.
pub fn on_key(_s: &mut State, _event: &KeyEvent, _tx: &mut Tx) -> bool {
    false
}

/// The commands of the editors that the window does in the keystroke that runs them: the next and the previous tab of the
/// plugin `ui`, the commands of the language, whose question is about the text of that moment. The splits are the next
/// stage's.
pub fn run(s: &mut State, command: &str, args: Vec<Argument>, _tx: &mut Tx) -> Done {
    // The keys typed into the bar of Go to Line are not about the text behind it (ED-3).
    let bar = s.editor.go_to_line.as_ref();
    if bar.is_some_and(|bar| bar.field.focused) && language::is_command(command) {
        return Done::Did(Ok(()));
    }
    if s.editor.front().is_some() && language::run(&mut s.editor, command) {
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
    let step: isize = match command {
        crate::plugin::NEXT_TAB => 1,
        crate::plugin::PREVIOUS_TAB => -1,
        _ => return Done::NotMine(args),
    };
    let editor = &mut s.editor;
    let order = editor.order();
    let at = editor
        .front
        .and_then(|front| order.iter().position(|id| *id == front));
    if let Some(at) = at {
        let next = (at as isize + step).rem_euclid(order.len() as isize) as usize;
        bring_to_front(editor, order[next]);
    }
    Done::Did(Ok(()))
}

/// The tab of `id` in front, its field with the focus; the tab it covers is saved if the person wants it (ED-5).
pub fn bring_to_front(editor: &mut Editor, id: u64) {
    editor.dirty = true;
    let previous = editor.front.replace(id);
    if previous != Some(id) {
        // What is at the caret is about the document that was in front.
        editor.language.close();
        language::tools::close(editor);
        language::problems::mark(editor);
        editor.go_to_line = None;
    }
    if previous != Some(id)
        && let Some(previous) = previous
    {
        if let Some(tab) = editor.tab_mut(previous) {
            tab.edit.focused = false;
            tab.changes.close_panel();
        }
        if autosaves(editor) {
            save(editor, previous, None);
        }
    }
    let Some(link) = &editor.link else {
        return;
    };
    let store = link.store.clone();
    let told = link.told.clone();
    editor.focus_the_view = editor.front_view().is_some();
    if let Some(tab) = editor.tab_mut(id) {
        match previous == Some(id) {
            true => tab.edit.focused = true,
            false => tab.comes_to_the_front(),
        }
        if let Some(active) = tab.selection(&store) {
            told.document_event(&tab.language, DocumentEvent::SelectionChanged(active));
        }
    }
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
            answer,
        } => {
            let found = editor.named(&name).map(|tab| tab.id);
            if let Some(id) = found {
                bring_to_front(editor, id);
                select(editor, id, place);
            }
            let _ = answer.try_send(Ok(found.is_some()));
        }
        Request::Open {
            opened,
            place,
            answer,
        } => {
            let id = open(editor, *opened);
            bring_to_front(editor, id);
            select(editor, id, place);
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
        Request::AskToDelete { found, answer } => {
            editor.deleting = Some(found);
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
pub fn open(editor: &mut Editor, opened: requests::Opened) -> u64 {
    if let Some(tab) = editor.named(&opened.name) {
        return tab.id;
    }
    editor.next_id += 1;
    let id = editor.next_id;
    let (language, version) = match &editor.link {
        Some(link) => (
            link.calls.registry().language_of(&opened.name),
            link.store.next_version(),
        ),
        None => (webcyclone_core::language_of(&opened.name).to_owned(), 1),
    };
    let tab = Tab::new(id, opened, language, version);
    if let Some(link) = &editor.link {
        tab.publish(&link.store);
        link.told
            .document_event(&tab.language, DocumentEvent::Opened(tab.record()));
    }
    editor.tabs.push(tab);
    id
}

/// Selects a place of the text of a tab the person asked for (`editor.open-file` with a line): a jump, however short
/// (NAV-7).
fn select(editor: &mut Editor, id: u64, place: Option<Range>) {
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
    tab.edit.set_selection(end.max(start), start);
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
    }
    if let Some(active) = tab.selection(&store) {
        told.document_event(&tab.language, DocumentEvent::SelectionChanged(active));
    }
    let title_changed = tab.is_modified() != was_modified;
    // The questions come after the plugins heard of the change they are about.
    if is_new {
        language::text_changed(editor, typed);
    } else {
        language::caret_moved(editor);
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
    let hash = disk::hash(&bytes);
    tab.writing = Some(hash);
    let known = tab.on_disk.known();
    let (file, name) = (tab.file.clone(), tab.name.clone());
    let still = {
        let name = name.clone();
        move |target: &Path| match disk::now(target, &name, known) {
            Now::Same | Now::SameBytes(_) => Ok(()),
            // A file the tab knows is gone is written again.
            Now::Missing if known.is_none() => Ok(()),
            now => Err(Box::new(now)),
        }
    };
    let written = disk::write_again(&file, bytes, &name, Patience::Again, None, still);
    let send = link.send.clone();
    link.runtime.spawn(Box::pin(async move {
        let written = written.await;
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

fn take_news(s: &mut State, news: News) -> bool {
    let editor = &mut s.editor;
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
        News::Base {
            tab,
            question,
            base,
        } => changes::based(editor, tab, question, base),
        News::Paused { tab, question } => {
            changes::paused(editor, tab, question);
            false
        }
        News::Compared {
            tab,
            question,
            version,
            groups,
        } => changes::compared(editor, tab, question, version, groups),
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
        Now::Same => {}
        Now::SameBytes(stamp) => {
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
    for tab in &editor.tabs {
        let is_named = changes.files.iter().any(|file| file.path == tab.name);
        let in_rescan = changes
            .rescan
            .iter()
            .any(|dir| dir.is_empty() || tab.name.starts_with(&format!("{dir}/")));
        if !(changes.everything || changes.begins || is_named || in_rescan) {
            continue;
        }
        look_at_the_file(link, tab);
    }
}

/// A tab looks at its file, on a thread of the core ([`News::Disk`]).
fn look_at_the_file(link: &Link, tab: &Tab) {
    let (id, known) = (tab.id, tab.on_disk.known());
    let (file, name) = (tab.file.clone(), tab.name.clone());
    let send = link.send.clone();
    link.runtime.spawn(Box::pin(async move {
        let now = Box::new(on_disk::look(&file, &name, known));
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
    let editor = &mut s.editor;
    let front = editor.front;
    let result = match command {
        plugin::SAVE => match front {
            Some(id) => return save_as_asked(editor, id, Some(answer)),
            None => Err(no_editor(command)),
        },
        plugin::SAVE_ALL => {
            let ids: Vec<u64> = editor.tabs.iter().map(|tab| tab.id).collect();
            let mut answers = Vec::new();
            for id in ids {
                let (one, answered) = async_channel::bounded(1);
                save_as_asked(editor, id, Some(one));
                answers.push(answered);
            }
            return all_answers(editor, answers, answer);
        }
        plugin::CLOSE_TAB => {
            let named = args
                .iter()
                .find_map(|argument| match (&*argument.name, &argument.value) {
                    (plugin::PATH, Value::Text(path)) => Some(path.clone()),
                    _ => None,
                });
            let id = match named {
                Some(path) => {
                    let document = editor
                        .tabs
                        .iter()
                        .find(|tab| tab.name == path || tab.file == Path::new(&path))
                        .map(|tab| tab.id);
                    let mut views = editor.views.iter();
                    document.or_else(|| views.find(|tab| tab.name() == path).map(|tab| tab.id))
                }
                None => front,
            };
            match id {
                Some(id) => {
                    ask_to_close(editor, id);
                    Ok(())
                }
                None => Err(no_editor(command)),
            }
        }
        plugin::CLOSE_OTHER_TABS => {
            let mut others = editor.order();
            others.retain(|id| Some(*id) != front);
            for id in others {
                ask_to_close(editor, id);
            }
            Ok(())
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

/// Save and Save All: with the setting `editor.format-on-save` the document is formatted first (ED-6).
fn save_as_asked(editor: &mut Editor, id: u64, answer: Option<Answer<()>>) {
    let formats = editor.link.as_ref().is_some_and(|link| {
        let value = link.settings.get(language::FORMAT_ON_SAVE.into());
        matches!(value, Ok(Value::Boolean(true)))
    });
    let has_changes = editor.tab(id).is_some_and(Tab::is_modified);
    match formats && has_changes {
        true => language::tools::format_and_save(editor, id, answer),
        false => save(editor, id, answer),
    }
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
        }
        // The file cannot be read: the save writes the text over whatever it is.
        Some(Conflict::NotText { .. }) => tab.on_disk = OnDisk::Deleted { was: None },
        None => {}
    }
    editor.dirty = true;
}

/// Take from the Disk: the text of the file replaces the one of the tab, which undo takes back.
fn reload(editor: &mut Editor, id: u64) {
    let Some(link) = &editor.link else {
        return;
    };
    let (store, told) = (link.store.clone(), link.told.clone());
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    let read = match tab.conflict.take() {
        Some(Conflict::Changed(read)) => read,
        other => {
            tab.conflict = other;
            match disk::read(&tab.file, &tab.name) {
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

/// Saves the documents with changes, if the person wants it: the window lost the focus (ED-5).
pub fn save_all_by_itself(editor: &mut Editor) {
    if autosaves(editor) {
        let ids: Vec<u64> = editor.tabs.iter().map(|tab| tab.id).collect();
        for id in ids {
            save(editor, id, None);
        }
    }
}

/// Goes on with leaving the documents: writes the ones with changes when the person wants the documents saved by
/// themselves, and asks about the others one by one, in their tabs. `first`: the window was asked to leave just now.
pub fn unsaved(editor: &mut Editor, first: bool) -> Unsaved {
    if first {
        editor.leaving = Leaving::default();
    }
    if editor.closing.is_some() {
        return Unsaved::Waits;
    }
    let by_itself = autosaves(editor);
    let mut waits = false;
    let mut ask = None;
    for tab in editor.tabs.iter().map(|tab| tab.id).collect::<Vec<_>>() {
        let Some(found) = editor.tab(tab) else {
            continue;
        };
        if found.saving {
            waits = true;
            continue;
        }
        if !found.is_modified() || editor.leaving.let_go.contains(&(tab, found.version)) {
            continue;
        }
        if editor.leaving.asked == Some(tab) {
            stay(editor);
            return Unsaved::Kept;
        }
        let can_be_written = found.conflict.is_none() && !found.is_deleted();
        // What was typed while the disk wrote is written after it; what the disk refused is asked about.
        let refused = found.unwritten.is_some() && editor.leaving.written.contains(&tab);
        if by_itself && can_be_written && !refused {
            editor.leaving.written.push(tab);
            save(editor, tab, None);
            waits = true;
        } else if ask.is_none() {
            ask = Some(tab);
        }
    }
    match ask {
        _ if waits => Unsaved::Waits,
        Some(tab) => {
            editor.leaving.asked = Some(tab);
            bring_to_front(editor, tab);
            // The question stands even if covering another tab saved something.
            editor.closing = Some(tab);
            Unsaved::Waits
        }
        None => Unsaved::Nothing,
    }
}

/// The window does not leave its documents after all: its tabs close as they did.
pub(crate) fn stay(editor: &mut Editor) {
    editor.leaving = Leaving::default();
}

/// Closes a tab, as its button does: a tab with changes is saved first when the person wants the documents saved by
/// themselves, otherwise asked about (ED-5).
pub fn ask_to_close(editor: &mut Editor, id: u64) {
    let Some(tab) = editor.tab(id) else {
        views::close(editor, id);
        return;
    };
    if !tab.is_modified() {
        close(editor, id);
        return;
    }
    if autosaves(editor) && tab.conflict.is_none() && !tab.is_deleted() {
        save_and_close(editor, id);
        return;
    }
    editor.closing = Some(id);
    bring_to_front(editor, id);
}

/// The tab goes; the next one comes to the front.
pub fn close(editor: &mut Editor, id: u64) {
    let Some(at) = editor.tabs.iter().position(|tab| tab.id == id) else {
        return;
    };
    let next = editor.neighbor_of(id);
    let tab = editor.tabs.remove(at);
    if editor.closing == Some(id) {
        editor.closing = None;
    }
    editor.closing_after_save.retain(|closing| *closing != id);
    if let Some(link) = &mut editor.link {
        link.store.remove(&tab.name);
        link.waiting.remove(&id);
        link.told
            .document_event(&tab.language, DocumentEvent::Closed(tab.name.clone()));
    }
    if editor.front == Some(id) {
        editor.front = next;
        editor.dirty = true;
        editor.language.close();
        language::tools::close(editor);
        language::problems::mark(editor);
        editor.go_to_line = None;
        editor.focus_the_view = editor.front_view().is_some();
        if let Some(front) = editor.front
            && let Some(tab) = editor.tab_mut(front)
        {
            tab.comes_to_the_front();
        }
    }
}

/// Writes a tab and closes it when that worked; a tab in conflict with the disk stays, its bar says why.
fn save_and_close(editor: &mut Editor, id: u64) {
    save(editor, id, None);
    if editor.tab(id).is_some_and(|tab| tab.saving) {
        editor.closing_after_save.push(id);
    }
}

/// The answer to the question before a tab with changes closes: `save` — written, then closed; not — closed with the
/// changes lost; `None` — the person keeps working.
pub fn answer_close(editor: &mut Editor, save_it: Option<bool>) {
    let Some(id) = editor.closing.take() else {
        return;
    };
    if editor.leaving.asked == Some(id) {
        // The window leaves, not the tab: it stays for the next run (REL-3), or for the person when another document or
        // another window keeps the program.
        match save_it {
            Some(true) => save(editor, id, None),
            Some(false) => {
                let version = editor.tab(id).map(|tab| tab.version);
                editor
                    .leaving
                    .let_go
                    .extend(version.map(|version| (id, version)));
            }
            None => {}
        }
        // The button that was pressed goes with the question.
        take_focus(editor);
        return;
    }
    match save_it {
        Some(true) => {
            save_and_close(editor, id);
        }
        Some(false) => close(editor, id),
        None => {}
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
        tab.edit.set_selection(at, at);
        editor.touched();
    }
}

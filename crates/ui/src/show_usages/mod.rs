//! Show Usages (N5, docs/decisions/0182): the usages of the name at the caret in a list there. At its top how many there
//! are and where, the choice of the scope, the way to the tool window Find; the letters that are typed leave the rows
//! that have them; the keys of the command again show a wider scope. One usage opens at once.

use std::{
    collections::HashMap,
    ops::Range,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use rune::{Cx, El, Key, KeyEvent, Mods, Tx};
use rust_i18n::t;
use webcyclone_core::{Runtime, api::documents::Documents as _, documents::DocumentService};

pub mod rows;
#[cfg(test)]
mod tests;
mod view;

pub use view::{LIST, SCOPE, SETTINGS, STATUS, TO_FIND_WINDOW, row_key};

use crate::{
    editor::{
        find::history::{Step, step},
        language::{
            self,
            ask::{Question, Questions},
            completion::is_part_of_a_name,
            tools,
        },
        text,
    },
    find_window::{self, Found, dialog, usages},
    palettes::keys::chord,
    window::State,
};
use rows::{Row, Scope};

/// The key context of the list.
pub const CONTEXT: &str = "show-usages";
/// The list opens without its usages after so long: a server that starts needs a while.
const OPENS_AFTER: f64 = 0.3;
/// So long the rows wait for the lines of their files; then they come without the ones that are not read.
const LINES_LIMIT: Duration = Duration::from_millis(300);
/// So many rows Page Up and Page Down go.
const PAGE: isize = 10;

/// What the question says.
struct Answer {
    found: Arc<Found>,
    rows: Vec<Row>,
    /// Nothing comes after it.
    is_last: bool,
}

/// The usages of a name, awaited or shown.
pub struct ShowUsages {
    name: String,
    /// The document with the name, its version and the name in it: the list hangs there.
    tab: u64,
    version: u32,
    pub(super) range: Range<usize>,
    path: String,
    scope: Scope,
    questions: Questions<Answer>,
    asking: Option<Question>,
    asked_at: Option<f64>,
    is_open: bool,
    found: Option<Arc<Found>>,
    rows: Vec<Row>,
    /// The numbers of the rows that the scope and the letters leave.
    shown: Vec<usize>,
    typed: String,
    selected: usize,
    /// The row of the open list of scopes.
    choosing: Option<usize>,
    /// Grows with every change of the rows.
    drawn: u64,
    reveal: bool,
}

impl ShowUsages {
    pub fn is_open(&self) -> bool {
        self.is_open
    }

    pub fn is_asking(&self) -> bool {
        self.asking.is_some()
    }

    pub fn scope(&self) -> Scope {
        self.scope
    }

    pub fn typed(&self) -> &str {
        &self.typed
    }

    /// The rows that are shown.
    pub fn shown(&self) -> impl Iterator<Item = &Row> {
        self.shown.iter().filter_map(|row| self.rows.get(*row))
    }

    pub fn selected(&self) -> Option<&Row> {
        self.rows.get(*self.shown.get(self.selected)?)
    }

    fn select(&mut self, row: usize) {
        self.selected = row.min(self.shown.len().saturating_sub(1));
        self.reveal = true;
        self.drawn += 1;
    }
}

/// The files of the tabs.
fn open_files(s: &State) -> Vec<String> {
    s.editor.tabs.iter().map(|tab| tab.name.clone()).collect()
}

/// The command: asks for the usages of the name at the caret, or shows a wider scope in the open list. Whether there is
/// a name to ask about.
pub fn run(s: &mut State, tx: &mut Tx) -> bool {
    if s.find_window
        .show_usages
        .as_ref()
        .is_some_and(|it| it.is_open)
    {
        let wider = s
            .find_window
            .show_usages
            .as_ref()
            .map(|it| it.scope.wider());
        look_in(s, wider.unwrap_or_default());
        return true;
    }
    let (Some(project), Some(tab)) = (&s.project, s.editor.front()) else {
        return false;
    };
    let content = &tab.snapshot;
    let caret = content.floor_char_boundary(tab.edit.focus);
    let range = language::word_start(content, caret)..language::word_end(content, caret);
    let name = content[range.clone()].to_owned();
    if !name.chars().any(is_part_of_a_name) {
        return false;
    }
    let record = tab.record();
    let position = text::position(content, range.start);
    let question = usages::Question::new(&project.calls, &record, position, &name);
    let mut questions = Questions::new(project.runtime.clone(), &s.bell);
    let (documents, runtime) = (project.documents.clone(), project.runtime.clone());
    let current = tab.name.clone();
    let asking = questions.ask(move |say| async move {
        let found = Arc::new(question.found().await);
        let texts = Mutex::default();
        let answer = |texts: &Texts, is_last: bool| Answer {
            found: found.clone(),
            rows: rows::rows(&found.locations(), &lock(texts), &current),
            is_last,
        };
        if !read_within(&found, &documents, &*runtime, &texts).await {
            say.say(answer(&texts, false));
            read(&found, &documents, &texts).await;
        }
        answer(&texts, true)
    });
    s.find_window.show_usages = Some(ShowUsages {
        name,
        tab: tab.id,
        version: tab.version,
        range,
        path: tab.name.clone(),
        scope: Scope::default(),
        questions,
        asking: Some(asking),
        asked_at: None,
        is_open: false,
        found: None,
        rows: Vec::new(),
        shown: Vec::new(),
        typed: String::new(),
        selected: 0,
        choosing: None,
        drawn: 0,
        reveal: false,
    });
    tx.animated();
    true
}

type Texts = Mutex<HashMap<String, Arc<str>>>;

fn lock(texts: &Texts) -> std::sync::MutexGuard<'_, HashMap<String, Arc<str>>> {
    texts.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Reads the files of the usages that are not read yet: the open ones as they are now, the others from the disk.
async fn read(found: &Found, documents: &DocumentService, texts: &Texts) {
    for place in &found.places {
        let path = &place.location.path;
        if lock(texts).contains_key(path) {
            continue;
        }
        let text = match documents.text(path.clone()) {
            Some(open) => Some(open.text),
            None => documents.read(path.clone()).await.ok(),
        };
        lock(texts).insert(path.clone(), text.unwrap_or_default().into());
    }
}

/// The same for [`LINES_LIMIT`] at most. Whether all of them are read.
async fn read_within(
    found: &Found,
    documents: &DocumentService,
    runtime: &dyn Runtime,
    texts: &Texts,
) -> bool {
    let reading = async {
        read(found, documents, texts).await;
        true
    };
    let over = async {
        runtime.timer(LINES_LIMIT).await;
        false
    };
    futures_lite::future::or(reading, over).await
}

/// The start of a frame: the answer of the question. Whether the list changed.
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let Some(list) = &mut s.find_window.show_usages else {
        return false;
    };
    // Another text or another document: what is asked is not what the person sees any more.
    let front = s.editor.front().map(|tab| (tab.id, tab.version));
    if front != Some((list.tab, list.version)) {
        close(s, tx);
        return true;
    }
    let mut changed = false;
    for (id, answer) in list.questions.drain() {
        if list.asking.as_ref().is_some_and(|asking| asking.is(id)) {
            changed = true;
            if answer.is_last {
                list.asking = None;
            }
            list.rows = answer.rows;
            list.found = Some(answer.found);
        }
    }
    if changed {
        return heard(s, tx);
    }
    let asked_at = *list.asked_at.get_or_insert(now);
    if !list.is_open {
        list.is_open = now >= asked_at + OPENS_AFTER;
        if !list.is_open {
            tx.wake_at(asked_at + OPENS_AFTER);
        }
        changed = list.is_open;
    }
    if std::mem::take(&mut list.reveal) {
        tx.scroll_into_view(row_key(list.selected));
    }
    changed
}

/// The usages are there: none is said at the caret, one opens, more are the list.
fn heard(s: &mut State, tx: &mut Tx) -> bool {
    let Some(list) = &mut s.find_window.show_usages else {
        return false;
    };
    let Some(found) = list.found.clone() else {
        return false;
    };
    let is_first = !list.is_open || list.shown.is_empty();
    match (&found.error, found.places.as_slice()) {
        (Some(error), _) => {
            let title = t!("editor.commands.show_usages");
            let text = format!("{title}: {error}");
            close(s, tx);
            tools::say(&mut s.editor, text);
        }
        (None, []) => {
            let text = t!("editor.tools.no_usages", name = list.name).into_owned();
            close(s, tx);
            tools::say(&mut s.editor, text);
        }
        (None, [_]) if is_first => open_row(s, 0, tx),
        _ => {
            list.is_open = true;
            sift(s);
        }
    }
    true
}

/// Chooses the rows again; the selected one stays if it is still there.
fn sift(s: &mut State) {
    let open = open_files(s);
    let Some(list) = &mut s.find_window.show_usages else {
        return;
    };
    let was = list.selected().map(|row| row.place);
    list.shown = rows::shown(&list.rows, list.scope, &list.path, &open, &list.typed);
    let is_it = |row: &usize| Some(list.rows[*row].place) == was;
    let selected = list.shown.iter().position(is_it).unwrap_or(0);
    list.select(selected);
}

/// Shows the usages of another scope.
fn look_in(s: &mut State, scope: Scope) {
    if let Some(list) = &mut s.find_window.show_usages {
        list.scope = scope;
        list.choosing = None;
        sift(s);
    }
}

/// Opens the list of the scopes, or closes it.
fn choose_the_scope(s: &mut State) {
    if let Some(list) = &mut s.find_window.show_usages {
        let at = Scope::ALL.iter().position(|scope| *scope == list.scope);
        list.choosing = match list.choosing {
            None => at,
            Some(_) => None,
        };
    }
}

/// Closes the list and drops its question; the focus is in the text again.
pub fn close(s: &mut State, tx: &mut Tx) {
    if s.find_window
        .show_usages
        .take()
        .is_some_and(|list| list.is_open)
    {
        crate::shell::focus_editors(s, tx);
    }
}

/// Opens the usage of a row, by its number among the ones that are shown.
fn open_row(s: &mut State, row: usize, tx: &mut Tx) {
    let Some(list) = &s.find_window.show_usages else {
        return;
    };
    // The one usage that opens at once was not sifted.
    let row = list.shown.get(row).copied().unwrap_or(row);
    let (Some(row), Some(found)) = (list.rows.get(row), &list.found) else {
        return;
    };
    let place = found.places.get(row.place).map(|it| it.location.clone());
    close(s, tx);
    let shared = s.project.as_ref().and_then(|it| it.language.shared());
    if let (Some(place), Some(shared)) = (place, shared) {
        shared.open(&place);
    }
}

/// Open in Find Tool Window: all the usages, as Find Usages shows them.
fn to_find_window(s: &mut State, tx: &mut Tx) {
    let found = s
        .find_window
        .show_usages
        .as_ref()
        .and_then(|list| list.found.clone());
    let shared = s.project.as_ref().and_then(|it| it.language.shared());
    if let (Some(found), Some(shared)) = (found, shared) {
        close(s, tx);
        shared.find.show(Arc::unwrap_or_clone(found));
    }
}

/// Find Usages Settings for the same name (N32), in the place of the list.
fn open_settings(s: &mut State, tx: &mut Tx) {
    let Some(list) = &s.find_window.show_usages else {
        return;
    };
    let front = s.editor.front().filter(|tab| tab.id == list.tab);
    let Some(tab) = front else {
        return;
    };
    let name = list.name.clone();
    let at = find_window::caret(&tab.name, text::position(&tab.snapshot, list.range.start));
    close(s, tx);
    // The text gets the focus back.
    dialog::open_for(s, name, at, None, None);
}

/// Whether the event is one of the keys of a command.
fn is_of(s: &State, command: &str, event: &KeyEvent, tx: &Tx) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let keymap = project.keymap.keymap();
    let shortcuts = keymap.shortcuts(command);
    shortcuts.iter().any(|keys| match keys.keystrokes() {
        [one] => chord(one).is_some_and(|chord| chord.matches_tx(event, tx)),
        _ => false,
    })
}

/// A key in the list.
fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if is_of(s, language::SHOW_USAGES, event, tx) {
        return run(s, tx);
    }
    if is_of(s, language::FIND_USAGES, event, tx) {
        to_find_window(s, tx);
        return true;
    }
    if is_of(s, find_window::USAGES_SETTINGS, event, tx) {
        open_settings(s, tx);
        return true;
    }
    let Some(list) = &mut s.find_window.show_usages else {
        return false;
    };
    if let Some(at) = list.choosing.take() {
        match step(event, at, Scope::ALL.len()) {
            Step::To(at) => list.choosing = Some(at),
            Step::Take => look_in(s, Scope::ALL[at]),
            Step::Close | Step::Other => {}
        }
        return true;
    }
    let is_plain = event.mods == Mods::NONE;
    let last = list.shown.len().saturating_sub(1);
    let by = |by: isize| list.selected.saturating_add_signed(by).min(last);
    let to = match &event.key {
        Key::Down if is_plain => by(1),
        Key::Up if is_plain => by(-1),
        Key::PageDown if is_plain => by(PAGE),
        Key::PageUp if is_plain => by(-PAGE),
        Key::Home if is_plain => 0,
        Key::End if is_plain => last,
        Key::Enter if is_plain => {
            let row = list.selected;
            if !list.shown.is_empty() {
                open_row(s, row, tx);
            }
            return true;
        }
        Key::Escape if list.typed.is_empty() => {
            close(s, tx);
            return true;
        }
        Key::Escape => {
            list.typed.clear();
            sift(s);
            return true;
        }
        Key::Backspace => {
            list.typed.pop();
            sift(s);
            return true;
        }
        Key::Text(letters) if !event.mods.cmd && !event.mods.ctrl => {
            list.typed.push_str(letters);
            sift(s);
            return true;
        }
        _ => return false,
    };
    list.select(to);
    true
}

/// The list at the name whose usages it has.
pub fn overlay(s: &State, cx: &mut Cx<State>) -> Option<El> {
    let list = s.find_window.show_usages.as_ref()?;
    list.is_open.then(|| view::view(s, list, cx))
}

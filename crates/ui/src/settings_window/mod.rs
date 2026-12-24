//! The settings window (UI-6, RS-3, docs/decisions/0164) with the keymap in it (UI-1), as in `main`
//! (docs/decisions/0026).
//!
//! The settings come from the registry: a page per plugin that has settings, named by its `name-key`, a field per setting
//! by its kind and choices; the family of the font of the code is a list ([`crate::fonts::code_families`]). A change is
//! written into the settings file as text, with its comments and order (`SettingsStore::set` and `reset`), after the same
//! checks as a value of the file. The page of the keymap lists the bindings in force with their conflicts and clashes;
//! the keymap is edited as a text file, the window opens it.
//!
//! The window is a dialog over the window of the project, like Find Action: it opens and closes with the keyboard and
//! gives the focus back. It does not wait for the disk (AR-4): the stores answer from memory, the files are read and
//! written by their tasks. What it shows is read from the stores when it opens and when they change ([`Model`]), not at
//! every frame.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use async_channel::{Receiver, Sender};
use rune::{Cx, El, Key, KeyEvent, TextEdit, Tx};
use rune_kit::SelectState;
use rust_i18n::t;
use webcyclone_core::{
    Call, ErrorCode,
    api::{commands::Argument, errors::ApiError, values::Value},
};

mod fields;
mod files;
mod keymap_page;
mod model;
#[cfg(test)]
mod tests;
mod view;

use crate::{
    bell::{Bell, Inbox, forward},
    fonts,
    plugin::{OPEN_KEYMAP_FILE, OPEN_SETTINGS, OPEN_SETTINGS_FILE},
    project::Project,
    projects,
    window::{Done, Scene, State},
};
use fields::{text_of, value_of};
pub use files::UserFile;
pub use model::Page;
use model::{Model, SettingRow, concerns_window};

/// The settings window, its fields of search, the list of its pages, the part with the page.
pub const SETTINGS_WINDOW_ID: &str = "settings-window";
/// Its cross.
pub const SETTINGS_CLOSE_ID: &str = "settings-close";
pub const SETTINGS_SEARCH_ID: &str = "settings-search";
pub const KEYMAP_SEARCH_ID: &str = "keymap-search";
pub const SETTINGS_PAGES_ID: &str = "settings-pages";
/// The entry of the list of pages with this number, from 0.
pub fn page_key(index: usize) -> String {
    format!("settings-page-{index}")
}
/// What the entry of the keymap says is wrong with it.
pub const KEYMAP_CONFLICTS_ID: &str = "keymap-conflicts";
pub const PROBLEMS_ONLY_ID: &str = "keymap-problems-only";
/// What is wrong with a file of the person, by its number.
pub fn problem_key(index: usize) -> String {
    format!("settings-problem-{index}")
}
/// The row of a setting; the control in it; the button that resets it; why its last change did not work.
pub fn setting_key(key: &str) -> String {
    format!("setting-{key}")
}
pub fn field_key(key: &str) -> String {
    format!("setting-field-{key}")
}
pub fn reset_key(key: &str) -> String {
    format!("setting-reset-{key}")
}
pub fn error_key(key: &str) -> String {
    format!("setting-error-{key}")
}
/// The row of a binding, by its number among the ones that are shown.
pub fn keymap_row_key(index: usize) -> String {
    format!("keymap-row-{index}")
}

/// Opens a file of the person for editing; `project` is the directory whose programs it never runs. Called on a thread
/// that may wait.
pub type OpenFile = Arc<dyn Fn(&Path, Option<&Path>) + Send + Sync>;

/// The settings window of the window of a project, open or not.
pub struct SettingsWindow {
    open: Option<Open>,
    /// The lists that choose a value, by the key of the setting: Rune reaches the state of a list also when the window has
    /// just been closed.
    pickers: HashMap<String, SelectState>,
    changes: Option<Changes>,
    news: (Sender<News>, Receiver<News>),
    /// The families the font of the code is chosen from, once the system named them.
    families: Vec<String>,
    /// The editor of the system; the tests put another one here.
    pub open_file: OpenFile,
}

impl Default for SettingsWindow {
    fn default() -> Self {
        Self {
            open: None,
            pickers: HashMap::new(),
            changes: None,
            news: async_channel::unbounded(),
            families: fonts::CARRIED.map(str::to_owned).to_vec(),
            open_file: Arc::new(|file, project| {
                // What the system says goes nowhere: the person sees that nothing opened.
                let _ = webcyclone_core::open_with_the_system(file, project);
            }),
        }
    }
}

/// What changed in the stores the window shows.
struct Changes {
    registry: Inbox<bool>,
    settings: Inbox<()>,
    files: Inbox<()>,
    keymap: Inbox<()>,
}

/// What a task or a thread of the window has to say.
enum News {
    /// The value of the setting was not written.
    NotWritten(String, ApiError),
    /// A file of the person is there.
    Made(Result<PathBuf, ApiError>),
    Families(Vec<String>),
}

struct Open {
    model: Model,
    page: Page,
    search: TextEdit,
    keymap_search: TextEdit,
    /// The keymap page shows only the bindings with something wrong.
    problems_only: bool,
    /// The texts of the fields, by the key of the setting.
    fields: HashMap<String, TextEdit>,
    /// The setting whose field has the focus: a change from elsewhere leaves its text alone.
    editing: Option<String>,
    /// Why the last change of a setting did not work, by its key.
    errors: HashMap<String, String>,
}

impl SettingsWindow {
    /// The settings window of a project: it hears of the changes of its stores.
    pub fn of(project: &Project, bell: &Bell) -> Self {
        let runtime = &*project.runtime;
        let changes = Changes {
            registry: forward(runtime, bell, project.registry.subscribe(), |changes| {
                Box::pin(async move { Some(concerns_window(&changes.next().await?)) })
            }),
            settings: forward(runtime, bell, project.settings.subscribe(), |changes| {
                Box::pin(async move { changes.next().await.map(|_| ()) })
            }),
            files: forward(
                runtime,
                bell,
                project.settings.subscribe_files(),
                |changes| Box::pin(changes.next()),
            ),
            keymap: forward(runtime, bell, project.keymap.subscribe(), |changes| {
                Box::pin(changes.next())
            }),
        };
        Self {
            changes: Some(changes),
            ..Self::default()
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The names of the pages, in order: for the tests.
    pub fn pages(&self) -> Vec<String> {
        let pages = self.open.iter().flat_map(|open| &open.model.pages);
        pages.map(|(_, name)| name.clone()).collect()
    }

    /// The page that is shown.
    pub fn page(&self) -> Option<&Page> {
        self.open.as_ref().map(|open| &open.page)
    }

    /// The keys of the settings the page or the search shows, in order.
    pub fn shown(&self) -> Vec<String> {
        let rows = self.open.iter().flat_map(Open::settings);
        rows.map(|row| row.key.clone()).collect()
    }

    /// The bindings the page or the search shows: the title, the keys, where they come from, what is wrong.
    pub fn bindings(&self) -> Vec<[String; 4]> {
        let Some(open) = &self.open else {
            return Vec::new();
        };
        let rows = open.bindings().into_iter().map(|at| &open.model.keymap[at]);
        rows.map(|row| {
            let (title, source) = (row.title.clone(), row.source_text.clone());
            [title, row.keys_text(), source, row.issue_text()]
        })
        .collect()
    }

    /// What is wrong with the files, as the page says it.
    pub fn problems(&self) -> Vec<String> {
        let problems = self.open.iter().flat_map(|open| match open.shows_keymap() {
            true => &open.model.keymap_problems,
            false => &open.model.problems,
        });
        problems.map(view::problem_text).collect()
    }

    /// Why the last change of a setting did not work.
    pub fn error(&self, key: &str) -> Option<&str> {
        self.open.as_ref()?.errors.get(key).map(String::as_str)
    }

    /// The text of the field of a setting.
    pub fn field(&self, key: &str) -> Option<&str> {
        let field = self.open.as_ref()?.fields.get(key)?;
        Some(field.text.as_str())
    }
}

impl Open {
    fn query(&self) -> &str {
        self.search.text.trim()
    }

    /// The page of the keymap, not what a search found.
    fn shows_keymap(&self) -> bool {
        self.page == Page::Keymap && self.query().is_empty()
    }

    /// The settings that are shown: the ones a search found, else the ones of the page.
    fn settings(&self) -> Vec<&SettingRow> {
        let query = self.query();
        let rows = self.model.rows.iter();
        rows.filter(|row| match (&self.page, query.is_empty()) {
            (_, false) => row.matches(query),
            (Page::Plugin(plugin), true) => row.plugin == *plugin,
            (Page::Keymap, true) => false,
        })
        .collect()
    }

    /// The numbers of the bindings that are shown: UI-1, UI-6: a search of the window finds the keys too.
    fn bindings(&self) -> Vec<usize> {
        let rows = self.model.keymap.iter().enumerate();
        let query = self.query();
        let shown = rows.filter(|(_, row)| match (&self.page, query.is_empty()) {
            (_, false) => row.keys.is_some() && row.matches(query),
            (Page::Keymap, true) => {
                row.matches(&self.keymap_search.text) && (!self.problems_only || row.has_issues())
            }
            (Page::Plugin(_), true) => false,
        });
        shown.map(|(at, _)| at).collect()
    }

    /// The stores changed: the fields nobody edits show the values again.
    fn follow(&mut self, model: Model) {
        self.model = model;
        for row in &self.model.rows {
            if !row.has_text() {
                continue;
            }
            let text = text_of(&row.value);
            let is_edited = self.editing.as_ref() == Some(&row.key);
            match self.fields.get(&row.key) {
                Some(field) if is_edited || field.text == text => {}
                _ => {
                    let field = TextEdit::new(&text);
                    self.fields.insert(row.key.clone(), field);
                }
            }
        }
        let rows = &self.model.rows;
        self.fields
            .retain(|key, _| rows.iter().any(|row| row.key == *key && row.has_text()));
        let pages = &self.model.pages;
        if !pages.iter().any(|(page, _)| *page == self.page) {
            self.page = Page::Keymap;
        }
    }
}

/// Opens the settings window over the window of a project, or brings the focus back to it.
pub fn open(s: &mut State, tx: &mut Tx) {
    if s.settings_window.open.is_some() {
        tx.focus(SETTINGS_SEARCH_ID, false);
        return;
    }
    if s.project.is_none() {
        return;
    }
    crate::palettes::close(s, tx);
    crate::switcher::close(s, tx);
    show(s);
    // The system names its fonts in some milliseconds, the first time: not here (AR-4).
    let (news, bell) = (s.settings_window.news.0.clone(), s.bell.clone());
    projects::aside(move || {
        if news
            .try_send(News::Families(fonts::code_families()))
            .is_ok()
        {
            bell.ring();
        }
    });
    tx.animated();
}

/// Puts the window together from the stores, with the page of the first plugin, else the keymap.
fn show(s: &mut State) {
    let Some(project) = &s.project else { return };
    let model = Model::read(project, &s.settings_window.families);
    let mut pages = model.pages.iter().map(|(page, _)| page);
    let page = pages.find(|page| **page != Page::Keymap).cloned();
    let mut open = Open {
        model: Model::default(),
        page: Page::Keymap,
        search: TextEdit::new(""),
        keymap_search: TextEdit::new(""),
        problems_only: false,
        fields: HashMap::new(),
        editing: None,
        errors: HashMap::new(),
    };
    open.follow(model);
    open.page = page.unwrap_or(Page::Keymap);
    s.settings_window.open = Some(open);
}

/// Opens the window with what `query` finds: a menu of another place leads to its settings.
pub fn open_at(s: &mut State, query: &str, tx: &mut Tx) {
    open(s, tx);
    if let Some(open) = &mut s.settings_window.open {
        open.search = TextEdit::new(query);
    }
}

/// Closes the window; Rune gives the focus back to what had it before (`El::modal`). The text of a field that was not
/// committed is left.
pub fn close(s: &mut State, tx: &mut Tx) {
    if s.settings_window.open.take().is_none() {
        return;
    }
    s.settings_window.pickers.clear();
    tx.animated();
}

/// What the stores, the tasks and the threads of the window said since the last frame.
pub fn poll(s: &mut State, _now: f64, _tx: &mut Tx) -> bool {
    let mut heard = false;
    if let Some(changes) = &s.settings_window.changes {
        // A plugin comes with many contributions: all of them are one look at the stores.
        heard |= changes.registry.drain().contains(&true);
        heard |= !changes.settings.drain().is_empty();
        heard |= !changes.files.drain().is_empty();
        heard |= !changes.keymap.drain().is_empty();
    }
    let mut changed = false;
    while let Ok(news) = s.settings_window.news.1.try_recv() {
        match news {
            News::Families(families) => {
                heard |= s.settings_window.families != families;
                s.settings_window.families = families;
            }
            News::NotWritten(key, error) => {
                if let Some(open) = &mut s.settings_window.open {
                    open.errors.insert(key, row_error(error));
                    changed = true;
                }
            }
            News::Made(Ok(path)) => {
                let open = s.settings_window.open_file.clone();
                let project = s.project.as_ref().map(|project| project.root.clone());
                projects::aside(move || open(&path, project.as_deref()));
            }
            News::Made(Err(error)) => {
                if let Some(project) = &s.project {
                    project.messages.command_failed(error);
                }
            }
        }
    }
    if heard && let (Some(project), Some(open)) = (&s.project, &mut s.settings_window.open) {
        open.follow(Model::read(project, &s.settings_window.families));
        changed = true;
    }
    changed
}

/// The commands of the settings window (UI-6, UI-1).
pub fn run(s: &mut State, command: &str, args: Vec<Argument>, tx: &mut Tx) -> Done {
    let file = match command {
        OPEN_SETTINGS => {
            open(s, tx);
            return Done::Did(Ok(()));
        }
        OPEN_KEYMAP_FILE => UserFile::Keymap,
        OPEN_SETTINGS_FILE => UserFile::Settings,
        _ => return Done::NotMine(args),
    };
    Done::Did(open_file(s, file))
}

/// Opens the keymap file or the settings file of the person; one that is not there yet is made first, by a task.
fn open_file(s: &State, file: UserFile) -> Result<(), ApiError> {
    let Some(project) = &s.project else {
        return Ok(());
    };
    let made = files::make(project, file)?;
    let (news, bell) = (s.settings_window.news.0.clone(), s.bell.clone());
    project.runtime.spawn(Box::pin(async move {
        if news.send(News::Made(made.await)).await.is_ok() {
            bell.ring();
        }
    }));
    Ok(())
}

/// Shows a page.
fn show_page(s: &mut State, page: Page) {
    if let Some(open) = &mut s.settings_window.open {
        open.page = page;
    }
}

/// The page before or after the one that is shown (`step` -1 or 1), at the ends the same one.
fn show_beside(open: &mut Open, step: isize) {
    let pages = &open.model.pages;
    let at = pages.iter().position(|(page, _)| *page == open.page);
    let at = at.unwrap_or(0).saturating_add_signed(step);
    if let Some((page, _)) = pages.get(at) {
        open.page = page.clone();
    }
}

/// The keys of the list of pages (UI-6): the arrows go through it, Enter goes into the page.
fn pages_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(open) = &mut s.settings_window.open else {
        return false;
    };
    match event.key {
        Key::Up => show_beside(open, -1),
        Key::Down => show_beside(open, 1),
        Key::Enter => {
            let first = open.settings().first().map(|row| view::control_key(row));
            let into = match open.shows_keymap() {
                true => Some(KEYMAP_SEARCH_ID.to_owned()),
                false => first,
            };
            if let Some(key) = into {
                tx.focus(key, true);
            }
        }
        _ => return false,
    }
    true
}

fn row_of<'a>(s: &'a State, key: &str) -> Option<&'a SettingRow> {
    let open = s.settings_window.open.as_ref()?;
    open.model.rows.iter().find(|row| row.key == key)
}

/// Writes a value the person gave, into the layer that gives the value now, so that the change is seen. The value has an
/// effect at once; one that does not fit or is not written is named in the row.
fn change(s: &mut State, key: &str, value: Value) {
    let Some(layer) = row_of(s, key).map(SettingRow::layer) else {
        return;
    };
    let call = |project: &Project| project.settings.set(layer, key, value);
    let call = s.project.as_ref().map(call);
    finish(s, key, call);
}

fn reset(s: &mut State, key: &str) {
    let Some(layer) = row_of(s, key).and_then(|row| row.origin) else {
        return;
    };
    let call = |project: &Project| project.settings.reset(layer, key);
    let call = s.project.as_ref().map(call);
    finish(s, key, call);
}

fn finish(s: &mut State, key: &str, call: Option<Result<Call<()>, ApiError>>) {
    let Some(open) = &mut s.settings_window.open else {
        return;
    };
    open.errors.remove(key);
    let (Some(call), Some(project)) = (call, &s.project) else {
        return;
    };
    let call = match call {
        Ok(call) => call,
        Err(error) => {
            open.errors.insert(key.to_owned(), error.message);
            return;
        }
    };
    let (news, bell, key) = (
        s.settings_window.news.0.clone(),
        s.bell.clone(),
        key.to_owned(),
    );
    project.runtime.spawn(Box::pin(async move {
        if let Err(error) = call.await
            && news.send(News::NotWritten(key, error)).await.is_ok()
        {
            bell.ring();
        }
    }));
}

/// The text of a field has been edited: Enter, or the focus went elsewhere.
fn commit(s: &mut State, key: &str) {
    let Some(open) = &mut s.settings_window.open else {
        return;
    };
    let Some(row) = open.model.rows.iter().find(|row| row.key == key) else {
        return;
    };
    let Some(field) = open.fields.get(key) else {
        return;
    };
    if field.text == text_of(&row.value) {
        open.errors.remove(key);
        return;
    }
    match value_of(row.kind, &field.text) {
        Ok(value) => change(s, key, value),
        Err(error) => {
            open.errors.insert(key.to_owned(), error);
        }
    }
}

/// A field got the focus or lost it.
fn field_focused(s: &mut State, key: &str, has_focus: bool) {
    if let Some(open) = &mut s.settings_window.open {
        open.editing = has_focus.then(|| key.to_owned());
    }
    if !has_focus {
        commit(s, key);
    }
}

/// A choice was picked from the list of a setting.
fn choose(s: &mut State, key: &str, choice: &str) {
    let choice = choice.parse::<usize>().ok();
    let value = row_of(s, key).and_then(|row| Some(row.choices.get(choice?)?.0.clone()));
    if let Some(value) = value {
        change(s, key, value);
    }
}

/// What the row of a setting says when its value was not written: the value is taken back, and what to do follows from why
/// (docs/decisions/0047).
fn row_error(error: ApiError) -> String {
    match error.code == ErrorCode::SettingsUnwritableFile.as_str() {
        true => t!(
            "settings_window.unwritable",
            reason = error.message,
            fix = error.fix
        )
        .into_owned(),
        false => error.message,
    }
}

/// The window over the window of the project while it is open.
pub fn overlay(s: &State, _cx: &mut Cx<State>) -> Option<El> {
    let open = s.settings_window.open.as_ref()?;
    Some(view::layer(s, open))
}

/// The scenes: the page of the first plugin, the keymap, a search, in both themes.
pub const SCENES: &[Scene] = &[
    ("s3-settings", |s| show(s)),
    ("s3-settings-dark", |s| {
        show(s);
        crate::window::set_dark(s, true);
    }),
    ("s3-settings-keymap", |s| {
        show(s);
        show_page(s, Page::Keymap);
    }),
    ("s3-settings-found", |s| {
        show(s);
        if let Some(open) = &mut s.settings_window.open {
            open.search = TextEdit::new("font");
        }
    }),
];

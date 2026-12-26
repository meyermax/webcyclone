//! The settings window (UI-6, RS-3, docs/decisions/0164) with the keymap in it (UI-1), as in `main`
//! (docs/decisions/0026).
//!
//! The settings come from the registry; the pages are a tree, as in the reference (U45, docs/decisions/0192): the
//! settings of the program have their places in it ([`pages`]), the ones of any other plugin are on its own page, named by
//! its `name-key`. A field per setting by its kind and choices; the family of the font of the code is a list ([`crate::fonts::code_families`]). A change is
//! written into the settings file as text, with its comments and order (`SettingsStore::set` and `reset`), after the same
//! checks as a value of the file. The page of the keymap lists the bindings in force with their conflicts and clashes;
//! the keymap is edited as a text file, the window opens it.
//!
//! The window is a dialog over the window of the project, like Find Action: it opens and closes with the keyboard and
//! gives the focus back. It does not wait for the disk (AR-4): the stores answer from memory, the files are read and
//! written by their tasks. What it shows is read from the stores when it opens and when they change ([`Model`]), not at
//! every frame.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
};

use async_channel::{Receiver, Sender};
use rune::{Cx, El, FileDialogOptions, FileDialogResult, Key, KeyEvent, TextEdit, Tx};
use rune_kit::SelectState;
use rust_i18n::t;
use webcyclone_core::{
    Call, ErrorCode, SettingsLayer,
    api::{commands::Argument, errors::ApiError, values::Value},
};

pub(crate) mod exchange;
mod fields;
mod files;
mod keymap_page;
pub(crate) mod listed;
pub(crate) use keymap_page::system as system_shortcut;
mod model;
mod names;
pub mod pages;
mod sheet;
pub mod tested;
#[cfg(test)]
mod tests;
mod view;

use crate::{
    bell::{Bell, Inbox, forward},
    color_schemes, fonts,
    plugin::{
        CHANGED_SETTINGS, KEYMAP_SHEET, OPEN_KEYMAP_FILE, OPEN_SETTINGS, OPEN_SETTINGS_FILE,
        SETTINGS_PAGE,
    },
    project::Project,
    projects::{self, trust},
    window::{Done, Scene, State},
};
use fields::{text_of, value_of};
pub use files::UserFile;
use model::{CHANGED, Model, PageRow, SettingRow, concerns_window};
pub use pages::Page;

/// The settings window, its fields of search, the list of its pages, the part with the page.
pub const SETTINGS_WINDOW_ID: &str = "settings-window";
/// Its cross.
pub const SETTINGS_CLOSE_ID: &str = "settings-close";
pub const SETTINGS_SEARCH_ID: &str = "settings-search";
pub const KEYMAP_SEARCH_ID: &str = "keymap-search";
pub const SETTINGS_PAGES_ID: &str = "settings-pages";
/// The buttons that go through the pages that were shown.
pub const SETTINGS_BACK_ID: &str = "settings-back";
pub const SETTINGS_FORWARD_ID: &str = "settings-forward";
/// The list that says whose settings the window changes: the ones of the person, or of the project (UI-125).
pub const SETTINGS_SCOPE_ID: &str = "settings-scope";
/// The entry of a page in the tree, by [`Page::id`].
pub fn page_key(id: &str) -> String {
    format!("settings-page-{id}")
}
/// The part with the page, which scrolls.
pub fn content_key(id: &str) -> String {
    format!("settings-content-{id}")
}
/// The mark that shows and hides the pages inside of a page.
pub fn chevron_key(id: &str) -> String {
    format!("settings-chevron-{id}")
}
/// A link of a page to a page inside of it, or in the path over the page to one around it.
pub fn link_key(id: &str) -> String {
    format!("settings-link-{id}")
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
/// The button that finds the program of a setting in a dialog of the system.
pub fn browse_key(key: &str) -> String {
    format!("setting-browse-{key}")
}
pub fn error_key(key: &str) -> String {
    format!("setting-error-{key}")
}
/// The row of a binding, by its number among the ones that are shown.
pub fn keymap_row_key(index: usize) -> String {
    format!("keymap-row-{index}")
}

/// The heading of a section of the keymap, by its number among the ones that are shown (UI-135).
pub fn keymap_section_key(index: usize) -> String {
    format!("keymap-section-{index}")
}
/// Shows the actions by the menus they are in, or all in one list.
pub const KEYMAP_SECTIONS_ID: &str = "keymap-sections";

/// Opens a file of the person for editing; `project` is the directory whose programs it never runs. Called on a thread
/// that may wait.
pub type OpenFile = Arc<dyn Fn(&Path, Option<&Path>) + Send + Sync>;

/// The settings window of the window of a project, open or not.
pub struct SettingsWindow {
    /// In a box: the states of the windows are in one value, which the tests keep on the stack.
    open: Option<Box<Open>>,
    /// The page and the tree as they were when the window closed: it opens so again (UI-121).
    kept: Option<Pages>,
    /// The lists that choose a value, by the key of the setting: Rune reaches the state of a list also when the window has
    /// just been closed.
    pickers: HashMap<String, SelectState>,
    changes: Option<Changes>,
    news: (Sender<News>, Receiver<News>),
    /// The families the fonts are chosen from, once the system named them.
    families: fonts::Families,
    /// The page Backup (U59).
    exchange: exchange::Exchange,
    /// The one of the project ([`crate::project::Startup::open_file`]): without a project there is no file to open.
    pub open_file: OpenFile,
}

impl Default for SettingsWindow {
    fn default() -> Self {
        Self {
            open: None,
            kept: None,
            pickers: HashMap::new(),
            changes: None,
            news: async_channel::unbounded(),
            families: fonts::Families::carried(),
            exchange: exchange::Exchange::default(),
            open_file: Arc::new(|_, _| {}),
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
    Families(fonts::Families),
}

/// The page that is shown and the way to it.
#[derive(Clone)]
struct Pages {
    page: Page,
    /// The pages whose inner ones are shown.
    expanded: HashSet<Page>,
    /// The pages shown before, the last one at the end, and the ones a person went back from.
    past: Vec<Page>,
    next: Vec<Page>,
    /// How far each page was scrolled, and whether the one that is shown has yet to come back to its place.
    scrolled: HashMap<Page, f32>,
    comes_back: bool,
}

impl Pages {
    fn at(page: Page) -> Self {
        let expanded = page.parents().into_iter().collect();
        Self {
            page,
            expanded,
            past: Vec::new(),
            next: Vec::new(),
            scrolled: HashMap::new(),
            comes_back: false,
        }
    }

    /// The page says how far it is scrolled: where it was before (UI-121), if it is another place, for a page that has just
    /// come.
    fn scrolled_to(&mut self, page: &Page, y: f32) -> Option<f32> {
        if *page != self.page {
            return None;
        }
        if std::mem::take(&mut self.comes_back) {
            let before = self.scrolled.get(page).copied();
            return before.filter(|before| *before != y);
        }
        self.scrolled.insert(page.clone(), y);
        None
    }

    /// Goes to a page; the one that was shown stays behind it.
    fn show(&mut self, page: Page) {
        if page == self.page {
            return;
        }
        self.past.push(self.page.clone());
        self.next.clear();
        self.turn_to(page);
    }

    fn turn_to(&mut self, page: Page) {
        self.expanded.extend(page.parents());
        self.page = page;
        self.comes_back = true;
    }

    /// Back or forward through the pages that were shown and are still there. Whether there was one.
    fn go(&mut self, forward: bool, is_there: impl Fn(&Page) -> bool) -> bool {
        let (from, to) = match forward {
            false => (&mut self.past, &mut self.next),
            true => (&mut self.next, &mut self.past),
        };
        while let Some(page) = from.pop() {
            if is_there(&page) && page != self.page {
                to.push(self.page.clone());
                self.turn_to(page);
                return true;
            }
        }
        false
    }
}

struct Open {
    model: Model,
    pages: Pages,
    search: TextEdit,
    /// The query the page was last chosen for.
    looked_for: String,
    /// Whose settings the person changes. The window opens with their own.
    scope: SettingsLayer,
    keymap_search: TextEdit,
    /// The keymap page shows only the bindings with something wrong.
    problems_only: bool,
    /// The keymap page is one list, not the sections of the menus (UI-135), and the sections that are folded.
    is_one_list: bool,
    folded: HashSet<String>,
    /// The texts of the fields, by the key of the setting.
    fields: HashMap<String, TextEdit>,
    /// The setting whose field has the focus: a change from elsewhere leaves its text alone.
    editing: Option<String>,
    /// Why the last change of a setting did not work, by its key.
    errors: HashMap<String, String>,
    /// What the programs of the settings are (G56).
    tests: tested::Tests,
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
            open_file: project.open_file.clone(),
            ..Self::default()
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// All the pages with their names, in the order of the tree, shown in it or not: for the tests.
    pub fn pages(&self) -> Vec<(Page, String)> {
        let pages = self.open.iter().flat_map(|open| &open.model.pages);
        pages
            .map(|row| (row.page.clone(), row.name.clone()))
            .collect()
    }

    /// The names of the pages the tree shows now, with their depths.
    pub fn tree(&self) -> Vec<(usize, String)> {
        let pages = self.open.as_deref().into_iter().flat_map(Open::tree);
        pages.map(|row| (row.depth, row.name.clone())).collect()
    }

    /// The page that is shown.
    pub fn page(&self) -> Option<&Page> {
        self.open.as_ref().map(|open| &open.pages.page)
    }

    /// The keys of the settings of the page, in order.
    pub fn shown(&self) -> Vec<String> {
        let rows = self.open.as_deref().into_iter().flat_map(Open::settings);
        rows.map(|row| row.key.clone()).collect()
    }

    /// The keys of the settings the search found on all the pages.
    pub fn found(&self) -> Vec<String> {
        let rows = self.open.as_deref().into_iter().flat_map(Open::found);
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

/// A line of the page of the keymap, by its number among the ones of its kind.
#[derive(Clone, Debug, PartialEq, Eq)]
enum KeymapLine {
    Section {
        number: usize,
        title: String,
        is_folded: bool,
    },
    /// `at`: its place in the model.
    Binding { number: usize, at: usize },
}

impl Open {
    fn query(&self) -> &str {
        self.search.text.trim()
    }

    fn shows_keymap(&self) -> bool {
        self.pages.page == Page::KEYMAP
    }

    /// The settings of the page.
    fn settings(&self) -> Vec<&SettingRow> {
        let rows = self.model.rows.iter();
        let rows = rows.filter(|row| row.page == self.pages.page);
        // The ones that are not changed say nothing to who looks for the others.
        let query = self.query();
        let wants_the_changed = query.contains(CHANGED);
        rows.filter(|row| !wants_the_changed || row.matches(query))
            .collect()
    }

    /// The settings the search found, on all the pages; without a query none.
    fn found(&self) -> Vec<&SettingRow> {
        let query = self.query();
        let rows = self.model.rows.iter();
        rows.filter(|row| !query.is_empty() && row.matches(query))
            .collect()
    }

    /// How many the search found on a page itself. UI-1, UI-6: it finds the keys too.
    fn count(&self, page: &Page) -> usize {
        let query = self.query();
        if *page == Page::KEYMAP {
            let rows = self.model.keymap.iter();
            let found = rows.filter(|row| row.keys.is_some() && row.matches(query));
            let own = self.found().into_iter().filter(|row| row.page == *page);
            return found.count() + own.count();
        }
        if *page == Page::TRUSTED {
            return usize::from(trust::page::matches(query));
        }
        if *page == Page::BACKUP {
            return usize::from(exchange::matches(query));
        }
        let found = self.found().into_iter();
        found.filter(|row| row.page == *page).count()
    }

    /// The pages of the tree: the ones whose outer pages are expanded; while a search has a query, the ones it found
    /// something on, with the pages they are inside of (UI-118).
    fn tree(&self) -> Vec<&PageRow> {
        let pages = self.model.pages.iter();
        if !self.query().is_empty() {
            let mut found: HashSet<Page> = HashSet::new();
            for row in &self.model.pages {
                if self.count(&row.page) > 0 {
                    found.extend(row.page.parents());
                    found.insert(row.page.clone());
                }
            }
            return pages.filter(|row| found.contains(&row.page)).collect();
        }
        let is_shown = |page: &Page| {
            let parents = page.parents();
            parents
                .iter()
                .all(|parent| self.pages.expanded.contains(parent))
        };
        pages.filter(|row| is_shown(&row.page)).collect()
    }

    /// The pages inside of a page, without the ones inside of them.
    fn inside<'a>(&'a self, page: &'a Page) -> impl Iterator<Item = &'a PageRow> {
        let pages = self.model.pages.iter();
        pages.filter(move |row| row.page.parent().as_ref() == Some(page))
    }

    /// What the search of the window looks for among the actions. Words that no action has, such as the name of the page or of
    /// a setting on it, hide none of them.
    fn query_of_the_keys(&self) -> &str {
        let query = self.query();
        let mut rows = self.model.keymap.iter();
        let is_of_an_action =
            query.contains(CHANGED) || rows.any(|row| row.keys.is_some() && row.matches(query));
        if is_of_an_action { query } else { "" }
    }

    /// The numbers of the bindings that are shown: by the search of the window and by the one of the page.
    fn bindings(&self) -> Vec<usize> {
        if !self.shows_keymap() {
            return Vec::new();
        }
        let rows = self.model.keymap.iter().enumerate();
        let query = self.query_of_the_keys();
        let shown = rows.filter(|(_, row)| {
            (query.is_empty() || row.keys.is_some() && row.matches(query))
                && row.matches(&self.keymap_search.text)
                && (!self.problems_only || row.has_issues())
        });
        shown.map(|(at, _)| at).collect()
    }

    /// The lines of the page of the keymap: the bindings under the headings of their sections. What is looked for is shown in
    /// the folded ones too.
    fn keymap_lines(&self) -> Vec<KeymapLine> {
        let mut shown = self.bindings();
        if self.is_one_list {
            let lines = shown.into_iter().enumerate();
            return lines
                .map(|(number, at)| KeymapLine::Binding { number, at })
                .collect();
        }
        keymap_page::by_sections(&self.model.keymap, &mut shown);
        let is_searched = !self.query_of_the_keys().is_empty()
            || !self.keymap_search.text.trim().is_empty()
            || self.problems_only;
        let (mut lines, mut sections, mut bindings) = (Vec::new(), 0, 0);
        let mut last: Option<&str> = None;
        for at in shown {
            let section = self.model.keymap[at].section.as_str();
            let is_folded = !is_searched && self.folded.contains(section);
            if last != Some(section) {
                last = Some(section);
                lines.push(KeymapLine::Section {
                    number: sections,
                    title: section.to_owned(),
                    is_folded,
                });
                sections += 1;
            }
            if !is_folded {
                lines.push(KeymapLine::Binding {
                    number: bindings,
                    at,
                });
                bindings += 1;
            }
        }
        lines
    }

    /// The query is another one: a page with a setting of this name is shown, else one where the words are said of a
    /// setting; the page that is shown stays when it is such a one, else it is the first. The setting to scroll to.
    fn follow_the_search(&mut self) -> Option<String> {
        if self.looked_for == self.query() {
            return None;
        }
        self.looked_for = self.query().to_owned();
        if self.looked_for.is_empty() {
            return None;
        }
        // A page of this very name is the one that is meant: the first letters may have found others.
        let query = self.looked_for.trim().to_lowercase();
        let mut named = self.model.pages.iter();
        let named = named.find(|row| row.name.to_lowercase() == query);
        let named = named.filter(|row| self.count(&row.page) > 0);
        let named = named.map(|row| row.page.clone());
        let found = self.found();
        let first = |is_meant: &dyn Fn(&Page) -> bool| {
            let pages = self.model.pages.iter().map(|row| &row.page);
            let mut pages = std::iter::once(&self.pages.page).chain(pages);
            pages.find(|page| is_meant(page)).cloned()
        };
        let has_its_name = |page: &Page| {
            let mut rows = found.iter().filter(|row| row.page == *page);
            rows.any(|row| row.is_named(&query))
        };
        let page = named
            .or_else(|| first(&has_its_name))
            .or_else(|| first(&|page: &Page| self.count(page) > 0))?;
        if page != self.pages.page {
            self.pages.turn_to(page);
            // What was found is what the page is scrolled to.
            self.pages.comes_back = false;
        }
        let rows = self.settings().into_iter();
        let rows: Vec<_> = rows.filter(|row| row.matches(&query)).collect();
        let named = rows.iter().find(|row| row.is_named(&query));
        Some(setting_key(&named.or(rows.first())?.key))
    }

    fn is_there(&self, page: &Page) -> bool {
        self.model.pages.iter().any(|row| row.page == *page)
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
        if !self.is_there(&self.pages.page) {
            self.pages.turn_to(Page::KEYMAP);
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
            .try_send(News::Families(fonts::Families::of_the_computer()))
            .is_ok()
        {
            bell.ring();
        }
    });
    tx.animated();
}

/// Puts the window together from the stores, with the page it had when it closed.
fn show(s: &mut State) {
    let Some(project) = &s.project else { return };
    let schemes = s.color_schemes.names();
    let model = Model::read(project, &s.settings_window.families, &schemes);
    let kept = s.settings_window.kept.take().map(|kept| Pages {
        comes_back: true,
        ..kept
    });
    let mut open = Open {
        model: Model::default(),
        pages: kept.unwrap_or_else(|| Pages::at(Page::FIRST)),
        search: TextEdit::new(""),
        looked_for: String::new(),
        scope: SettingsLayer::User,
        keymap_search: TextEdit::new(""),
        problems_only: false,
        is_one_list: false,
        folded: HashSet::new(),
        fields: HashMap::new(),
        editing: None,
        errors: HashMap::new(),
        tests: tested::Tests::default(),
    };
    open.follow(model);
    s.settings_window.open = Some(Box::new(open));
}

/// Opens the window at a page: a menu of another place leads to its settings.
pub fn open_at(s: &mut State, page: Page, tx: &mut Tx) {
    open(s, tx);
    if let Some(open) = &mut s.settings_window.open {
        open.search = TextEdit::new("");
        if open.is_there(&page) {
            open.pages.show(page);
        }
    }
}

/// Opens the window with what `query` finds, on the page of the first of it.
pub fn open_with(s: &mut State, query: &str, tx: &mut Tx) {
    open(s, tx);
    if let Some(open) = &mut s.settings_window.open {
        open.search = TextEdit::new(query);
    }
}

/// Closes the window; Rune gives the focus back to what had it before (`El::modal`). The text of a field that was not
/// committed is left.
pub fn close(s: &mut State, tx: &mut Tx) {
    let Some(open) = s.settings_window.open.take() else {
        return;
    };
    s.settings_window.kept = Some(open.pages);
    s.settings_window.pickers.clear();
    color_schemes::page::closed(s);
    tx.animated();
}

/// What the stores, the tasks and the threads of the window said since the last frame.
pub fn poll(s: &mut State, _now: f64, tx: &mut Tx) -> bool {
    let mut heard = s.color_schemes.take_news();
    if let Some(changes) = &s.settings_window.changes {
        // A plugin comes with many contributions: all of them are one look at the stores.
        heard |= changes.registry.drain().contains(&true);
        heard |= !changes.settings.drain().is_empty();
        heard |= !changes.files.drain().is_empty();
        heard |= !changes.keymap.drain().is_empty();
    }
    let mut changed = exchange::poll(s);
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
        let schemes = s.color_schemes.names();
        let families = &s.settings_window.families;
        open.follow(Model::read(project, families, &schemes));
        changed = true;
    }
    if s.settings_window.page() == Some(&Page::COLOR_SCHEME) {
        color_schemes::page::follow(s);
    }
    changed |= tested::poll(s);
    if let Some(open) = &mut s.settings_window.open {
        let page = open.pages.page.clone();
        if let Some(found) = open.follow_the_search() {
            tx.scroll_into_view(found);
        }
        changed |= page != open.pages.page;
    }
    changed
}

/// The commands of the settings window (UI-6, UI-1).
pub fn run(s: &mut State, command: &str, args: Vec<Argument>, tx: &mut Tx) -> Done {
    let args = match exchange::run(s, command, args, tx) {
        Done::NotMine(args) => args,
        done => return done,
    };
    let file = match command {
        OPEN_SETTINGS => {
            let page = args.iter().find(|arg| arg.name == SETTINGS_PAGE);
            let page = page.and_then(|page| match &page.value {
                Value::Text(page) => Page::named(page),
                _ => None,
            });
            match page {
                Some(page) => open_at(s, page, tx),
                None => open(s, tx),
            }
            return Done::Did(Ok(()));
        }
        OPEN_KEYMAP_FILE => UserFile::Keymap,
        KEYMAP_SHEET => UserFile::Sheet,
        CHANGED_SETTINGS => {
            open_with(s, CHANGED, tx);
            return Done::Did(Ok(()));
        }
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

/// Shows a page of the open window.
pub fn show_page(s: &mut State, page: Page) {
    if let Some(open) = &mut s.settings_window.open {
        open.pages.show(page);
    }
}

/// Shows the pages inside of a page, or hides them.
fn toggle(open: &mut Open, page: &Page) {
    if open.inside(page).next().is_none() {
        return;
    }
    let expanded = &mut open.pages.expanded;
    if !expanded.remove(page) {
        expanded.insert(page.clone());
    } else if open.pages.page.parents().contains(page) {
        // The page that is shown would be hidden.
        open.pages.show(page.clone());
    }
}

/// Goes back or forward through the pages that were shown (UI-121).
fn go(s: &mut State, forward: bool) {
    let Some(open) = &mut s.settings_window.open else {
        return;
    };
    let pages = &open.model.pages;
    let is_there = |page: &Page| pages.iter().any(|row| row.page == *page);
    open.pages.go(forward, is_there);
}

/// The page before or after the one that is shown (`step` -1 or 1), at the ends the same one.
fn show_beside(open: &mut Open, step: isize) {
    let pages = open.tree();
    let at = pages.iter().position(|row| row.page == open.pages.page);
    let at = at.unwrap_or(0).saturating_add_signed(step);
    if let Some(page) = pages.get(at).map(|row| row.page.clone()) {
        open.pages.show(page);
    }
}

/// Left hides the pages inside of the page, or goes to the one around it.
fn go_out(open: &mut Open) {
    let page = open.pages.page.clone();
    let has_inside = open.inside(&page).next().is_some();
    if has_inside && open.pages.expanded.remove(&page) {
        return;
    }
    if let Some(parent) = page.parent() {
        open.pages.show(parent);
    }
}

/// Right shows the pages inside of the page, or goes to the first of them.
fn go_in(open: &mut Open) {
    let page = open.pages.page.clone();
    let Some(first) = open.inside(&page).next().map(|row| row.page.clone()) else {
        return;
    };
    if !open.pages.expanded.insert(page) {
        open.pages.show(first);
    }
}

/// The keys of the tree of pages (UI-6, U45): the arrows go through it, Left and Right hide and show the inner pages,
/// Enter goes into the page.
fn pages_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(open) = &mut s.settings_window.open else {
        return false;
    };
    match event.key {
        Key::Up => show_beside(open, -1),
        Key::Down => show_beside(open, 1),
        Key::Left => go_out(open),
        Key::Right => go_in(open),
        Key::Enter => {
            let first = open.settings().first().map(|row| view::control_key(row));
            let into = match open.shows_keymap() {
                true => Some(KEYMAP_SEARCH_ID.to_owned()),
                false => first,
            };
            if let Some(key) = into {
                tx.focus(key, true);
            }
            return true;
        }
        _ => return false,
    }
    tx.scroll_into_view(page_key(&open.pages.page.id()));
    true
}

fn row_of<'a>(s: &'a State, key: &str) -> Option<&'a SettingRow> {
    let open = s.settings_window.open.as_ref()?;
    open.model.rows.iter().find(|row| row.key == key)
}

/// Whose settings the person changes.
fn scope(s: &State) -> SettingsLayer {
    let open = s.settings_window.open.as_ref();
    open.map_or(SettingsLayer::User, |open| open.scope)
}

/// The scopes in the order of their list.
const SCOPES: [SettingsLayer; 2] = [SettingsLayer::User, SettingsLayer::Project];

fn choose_scope(s: &mut State, choice: &str) {
    let scope = choice.parse::<usize>().ok().and_then(|at| SCOPES.get(at));
    if let (Some(open), Some(scope)) = (&mut s.settings_window.open, scope) {
        open.scope = *scope;
    }
}

/// Asks the system for the program of a setting (UI-117); it begins where the program is that the setting has.
fn browse(s: &mut State, key: &str, tx: &mut Tx) {
    let Some(row) = row_of(s, key) else { return };
    let now = PathBuf::from(text_of(&row.value));
    let options = FileDialogOptions {
        title: row.name.clone(),
        directory: now
            .parent()
            .filter(|directory| directory.is_absolute())
            .map(Path::to_owned),
        ..FileDialogOptions::default()
    };
    let key = key.to_owned();
    tx.open_file(options, move |s: &mut State, chosen, _tx| {
        browsed(s, &key, chosen);
    });
}

fn browsed(s: &mut State, key: &str, chosen: FileDialogResult) {
    let error = match chosen {
        Ok(None) => return,
        Ok(Some(path)) => match path.into_os_string().into_string() {
            Ok(path) => return change(s, key, Value::Text(path)),
            Err(path) => {
                t!("settings_window.not_a_text", path = path.to_string_lossy()).into_owned()
            }
        },
        Err(error) => error.to_string(),
    };
    if let Some(open) = &mut s.settings_window.open {
        open.errors.insert(key.to_owned(), error);
    }
}

/// Writes a value the person gave, into the layer that gives the value now, so that the change is seen. The value has an
/// effect at once; one that does not fit or is not written is named in the row.
pub(crate) fn change(s: &mut State, key: &str, value: Value) {
    let scope = scope(s);
    let Some(layer) = row_of(s, key).map(|row| row.layer(scope)) else {
        return;
    };
    let call = |project: &Project| project.settings.set(layer, key, value);
    let call = s.project.as_ref().map(call);
    finish(s, key, call);
}

pub(crate) fn reset(s: &mut State, key: &str) {
    let scope = scope(s);
    let Some(layer) = row_of(s, key).and_then(|row| row.reset_from(scope)) else {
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

/// The scenes: the first page, the keymap, a page with groups, a page of pages, a search, in both themes.
pub const SCENES: &[Scene] = &[
    ("s3-settings", |s| show(s)),
    ("s3-settings-dark", |s| {
        show(s);
        crate::window::set_dark(s, true);
    }),
    ("s3-settings-keymap", |s| {
        show(s);
        show_page(s, Page::KEYMAP);
    }),
    ("u5-settings-groups", |s| {
        show(s);
        show_page(s, Page::Own("editor-tabs"));
    }),
    ("u5-settings-pages", |s| {
        show(s);
        show_page(s, Page::Own("editor"));
    }),
    ("u5-settings-backup", |s| {
        show(s);
        show_page(s, Page::BACKUP);
    }),
    ("u5-settings-import", |s| {
        show(s);
        show_page(s, Page::BACKUP);
        exchange::scene(s);
    }),
    ("u5-settings-vscode", |s| {
        show(s);
        show_page(s, Page::BACKUP);
        exchange::scene_vscode(s);
    }),
    ("s3-settings-found", |s| {
        show(s);
        if let Some(open) = &mut s.settings_window.open {
            open.search = TextEdit::new("font");
        }
    }),
];

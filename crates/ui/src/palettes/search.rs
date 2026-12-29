//! Search Everywhere (NAV-6, docs/decisions/0028): files, symbols, actions and text in one palette with tabs.
//!
//! Files, symbols and text come from the sources of plugins through `SearchResults` of the core, in parts: each run of
//! a kind is forwarded to an inbox of the window, which `poll` drains. The results of the previous query stay on the
//! screen until the new ones are there — until every source has ended or [`KEEP`] has passed — so typing does not make
//! the list blink empty on every key (`main`: `crates/ui/src/search/live.rs`). The actions are the list of Find
//! Action; sources of actions of plugins come after it. The files the person was in are there at once: all of them for
//! an empty query, and above the other files the ones that fit the query (N8, docs/decisions/0185).

use std::{cmp::Reverse, sync::Arc};

use rune::Tx;
use webcyclone_core::{
    SearchRun, SearchUpdate,
    api::{
        BoxFuture,
        errors::ApiError,
        icons::Icon,
        languages::{Location, SymbolKind},
        search::{SearchKind, SearchOptions, SearchResult, SearchSource, SearchTarget},
        settings::Settings as _,
        text::Span,
        values::Value,
    },
};

use super::{
    Kind, Palette, Row, Target,
    actions::{self, Known},
    calculator,
    filter::Filter,
    groups, recent, refresh, text_options,
};
use crate::{
    bell::{Bell, Inbox, forward},
    icons,
    plugin::{GIT_TAB_SETTING, RECENT_FILES_FIRST_SETTING, TEXT_IN_ALL_SETTING},
    project::Project,
    window::State,
};

/// How long the results of the previous query stay when the new ones are slow, in seconds.
pub const KEEP: f64 = 0.08;
/// On the tab "all", so many recent files at most above the other ones.
const RECENT_IN_ALL: usize = 5;
/// On a tab of one kind.
const ON_A_TAB: u32 = 100;
/// A text is looked for on the tab "all" from so many characters on, after a pause of so many seconds.
const TEXT_FROM: usize = 3;
const TEXT_AFTER: f64 = 0.3;
/// The directory in the options of a search of files or of symbols that stands for the libraries, wherever they are.
const LIBRARIES: &str = "node_modules";
/// The files of the libraries stand under every file of the project, however good they are.
const BELOW_THE_PROJECT: i32 = 1 << 29;
/// So many symbols are looked through for the classes, and so many results when the filter leaves some of them out.
const AMONG: u32 = 1000;
/// The source of the tab Git, which its plugin gives, and the directory in the options that says it is wanted.
const GIT_SOURCE: &str = "git.search";
const GIT: &str = ".git";

/// The tabs, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    All,
    /// The classes, interfaces, types and enums among the symbols (NV-56).
    Classes,
    Files,
    Symbols,
    Actions,
    Text,
    /// The branches, the tags and the commits (NV-67).
    Git,
}

impl Tab {
    const EVERY: [Self; 7] = [
        Self::All,
        Self::Classes,
        Self::Files,
        Self::Symbols,
        Self::Actions,
        Self::Text,
        Self::Git,
    ];

    /// The tabs of a project: Git is there while its plugin is and the person wants it.
    pub fn shown(project: Option<&Project>) -> Vec<Self> {
        let has_git = project.is_some_and(|project| {
            let setting = project.settings.get(GIT_TAB_SETTING.to_owned());
            let is_there = project.registry.find::<SearchSource>(GIT_SOURCE).is_some();
            is_there && setting != Ok(Value::Boolean(false))
        });
        let tabs = Self::EVERY.into_iter();
        tabs.filter(|tab| *tab != Self::Git || has_git).collect()
    }

    pub fn title(self) -> String {
        match self {
            Self::All => rust_i18n::t!("search_everywhere.all"),
            Self::Classes => rust_i18n::t!("search_everywhere.classes"),
            Self::Files => rust_i18n::t!("search_everywhere.files"),
            Self::Symbols => rust_i18n::t!("search_everywhere.symbols"),
            Self::Actions => rust_i18n::t!("search_everywhere.actions"),
            Self::Text => rust_i18n::t!("search_everywhere.text"),
            Self::Git => rust_i18n::t!("search_everywhere.git"),
        }
        .into_owned()
    }

    /// The key of its element.
    pub fn id(self) -> &'static str {
        match self {
            Self::All => "search-everywhere-tab-all",
            Self::Classes => "search-everywhere-tab-classes",
            Self::Files => "search-everywhere-tab-files",
            Self::Symbols => "search-everywhere-tab-symbols",
            Self::Actions => "search-everywhere-tab-actions",
            Self::Text => "search-everywhere-tab-text",
            Self::Git => "search-everywhere-tab-git",
        }
    }

    /// The kinds of sources that are asked.
    pub fn kinds(self) -> &'static [SearchKind] {
        match self {
            Self::All => &[SearchKind::Files, SearchKind::Symbols, SearchKind::Actions],
            Self::Files => &[SearchKind::Files],
            Self::Classes | Self::Symbols => &[SearchKind::Symbols],
            // The contract has no kind for Git.
            Self::Actions | Self::Git => &[SearchKind::Actions],
            Self::Text => &[SearchKind::Text],
        }
    }

    /// How many results the sources of a kind are asked for. The classes are chosen among the symbols that come.
    fn limit(self, kind: SearchKind, groups: &groups::Shown, filter: &Filter) -> u32 {
        match self {
            Self::All => groups.asked(kind),
            Self::Classes => AMONG,
            _ if filter.is_on(self) => AMONG,
            _ => ON_A_TAB,
        }
    }

    /// Whether something the sources of a kind find is shown.
    fn wants(self, kind: SearchKind, filter: &Filter) -> bool {
        self != Self::All
            || match kind {
                SearchKind::Files => filter.has(Self::Files),
                SearchKind::Symbols => filter.has(Self::Classes) || filter.has(Self::Symbols),
                SearchKind::Actions => filter.has(Self::Actions),
                SearchKind::Text => filter.has(Self::Text),
            }
    }

    fn shows_actions(self) -> bool {
        matches!(self, Self::All | Self::Actions)
    }

    /// The tab after this one among the ones that are shown.
    pub fn next(self, tabs: &[Self]) -> Self {
        let at = tabs.iter().position(|tab| *tab == self).unwrap_or(0);
        tabs[(at + 1) % tabs.len()]
    }

    pub fn previous(self, tabs: &[Self]) -> Self {
        let at = tabs.iter().position(|tab| *tab == self).unwrap_or(0);
        tabs[(at + tabs.len() - 1) % tabs.len()]
    }
}

/// Whether a symbol is of a library: its file is in a directory `node_modules` or outside of the project.
fn is_of_a_library(result: &SearchResult) -> bool {
    let SearchTarget::Location(Location { path, .. }) = &result.target else {
        return false;
    };
    std::path::Path::new(path).is_absolute() || path.split('/').any(|part| part == LIBRARIES)
}

/// The results of some kinds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    kinds: Vec<KindFound>,
}

/// A result and the source that found it, whose plugin its icon is of.
#[derive(Clone, Debug, PartialEq)]
struct Hit {
    source: Arc<str>,
    result: SearchResult,
}

#[derive(Clone, Debug, PartialEq)]
struct KindFound {
    kind: SearchKind,
    /// The bigger rank first; of equal ones, the one that came first.
    results: Vec<Hit>,
    /// So many searches of this kind have not ended.
    running: usize,
    /// Why a source did not find everything.
    errors: Vec<ApiError>,
}

impl Found {
    fn new(kinds: &[SearchKind]) -> Self {
        let kinds = kinds.iter().map(|&kind| KindFound {
            kind,
            results: Vec::new(),
            running: 0,
            errors: Vec::new(),
        });
        Self {
            kinds: kinds.collect(),
        }
    }

    fn of(&self, kind: SearchKind) -> Option<&KindFound> {
        self.kinds.iter().find(|found| found.kind == kind)
    }

    fn results(&self, kind: SearchKind) -> &[Hit] {
        self.of(kind).map_or(&[], |found| &found.results)
    }

    pub fn errors(&self, kind: SearchKind) -> &[ApiError] {
        self.of(kind).map_or(&[], |found| &found.errors)
    }

    fn all_ended(&self) -> bool {
        self.kinds.iter().all(|found| found.running == 0)
    }

    fn found(&mut self, kind: SearchKind) -> Option<&mut KindFound> {
        self.kinds.iter_mut().find(|found| found.kind == kind)
    }

    fn add(&mut self, (kind, origin): Asked, update: Option<SearchUpdate>) {
        let Some(found) = self.found(kind) else {
            return;
        };
        let is_of_another = |source: &str| origin == Origin::Git && source != GIT_SOURCE;
        match update {
            // The tab Git shows nothing of the other sources of actions.
            Some(SearchUpdate::Results { source, .. } | SearchUpdate::Ended { source, .. })
                if is_of_another(&source) => {}
            Some(SearchUpdate::Results {
                source,
                mut results,
            }) => {
                if origin == Origin::Libraries {
                    // A source that does not know the question gives the symbols of the project again. The files are
                    // sorted out by their paths.
                    if kind == SearchKind::Symbols {
                        results.retain(is_of_a_library);
                    }
                    for result in &mut results {
                        result.rank = result.rank.saturating_sub(BELOW_THE_PROJECT);
                    }
                }
                let source: Arc<str> = source.into();
                let hits = results.into_iter().map(|result| Hit {
                    source: source.clone(),
                    result,
                });
                found.results.extend(hits);
                // Stable: of equal ranks the earlier one stays first.
                found.results.sort_by_key(|hit| Reverse(hit.result.rank));
            }
            Some(SearchUpdate::Ended { result, .. }) => {
                if let Err(error) = result {
                    found.errors.push(error);
                }
            }
            None => found.running = found.running.saturating_sub(1),
        }
    }
}

/// The searches of the last query and what is shown.
#[derive(Default)]
pub struct Live {
    /// The text to look for in the files on the tab "all" once the other searches have ended (NV-57).
    text: Option<String>,
    shown: Found,
    /// The results of the last query until they are shown.
    coming: Option<Found>,
    /// When the window first polled after the last query was asked, on its clock.
    asked_at: Option<f64>,
    /// What the runs of the last query say; `None` is the end of a run. Dropping them cancels the searches.
    inboxes: Vec<(Asked, Inbox<Option<SearchUpdate>>)>,
}

impl Live {
    pub fn shown(&self) -> &Found {
        &self.shown
    }

    /// Whether the results on the screen are the ones of the last query.
    pub fn shows_last(&self) -> bool {
        self.coming.is_none()
    }

    /// Whether every search of the last query has ended.
    pub fn has_ended(&self) -> bool {
        self.text.is_none() && self.others_have_ended()
    }

    /// The same without the one of the text, which has not started yet.
    fn others_have_ended(&self) -> bool {
        self.coming.is_none() && self.shown.all_ended()
    }

    fn show(&mut self) -> bool {
        match self.coming.take() {
            Some(coming) => {
                self.shown = coming;
                true
            }
            None => false,
        }
    }

    /// Takes what the runs said; whether what is shown changed.
    fn drain(&mut self, now: f64) -> bool {
        let asked_at = *self.asked_at.get_or_insert(now);
        let mut changed = false;
        for (asked, inbox) in &self.inboxes {
            let updates = inbox.drain();
            if updates.is_empty() {
                continue;
            }
            let found = self.coming.as_mut().unwrap_or(&mut self.shown);
            for update in updates {
                found.add(*asked, update);
            }
            changed |= self.coming.is_none();
        }
        let ended = self.coming.as_ref().is_some_and(Found::all_ended);
        if ended || (self.coming.is_some() && now >= asked_at + KEEP) {
            changed |= self.show();
        }
        changed
    }
}

/// Asks the sources of the tab for the query; the searches of the previous query are cancelled.
pub fn start(
    palette: &mut Palette,
    project: &Project,
    bell: &Bell,
    tab: Tab,
    query: &str,
    options: &SearchOptions,
    filter: &Filter,
) {
    let live = palette.live.get_or_insert_with(Live::default);
    // The text comes with the others once the person asked for all of its lines.
    let has_text = tab == Tab::All && palette.groups.has_text();
    let text = has_text.then_some(SearchKind::Text);
    let kinds = tab.kinds().iter().copied().chain(text);
    let kinds: Vec<SearchKind> = kinds.filter(|&kind| tab.wants(kind, filter)).collect();
    let mut coming = Found::new(&kinds);
    live.inboxes.clear();
    let question = Question {
        project,
        bell,
        query,
        options,
    };
    let of_git = SearchOptions {
        directory: Some(GIT.to_owned()),
        ..options.clone()
    };
    let (question, origin) = match tab {
        Tab::Git => {
            let options = &of_git;
            (
                Question {
                    options,
                    ..question
                },
                Origin::Git,
            )
        }
        _ => (question, Origin::Project),
    };
    for &kind in &kinds {
        let limit = tab.limit(kind, &palette.groups, filter);
        question.ask(live, &mut coming, (kind, origin), limit);
    }
    let of_libraries = SearchOptions {
        directory: Some(LIBRARIES.to_owned()),
        ..options.clone()
    };
    let outside = [SearchKind::Files, SearchKind::Symbols].into_iter();
    for kind in outside.filter(|kind| palette.with_outside && kinds.contains(kind)) {
        let question = Question {
            options: &of_libraries,
            ..question
        };
        let limit = tab.limit(kind, &palette.groups, filter);
        question.ask(live, &mut coming, (kind, Origin::Libraries), limit);
    }
    live.asked_at = None;
    let looks_for_text = || {
        let setting = project.settings.get(TEXT_IN_ALL_SETTING.to_owned());
        setting != Ok(Value::Boolean(false)) && query.trim().chars().count() >= TEXT_FROM
    };
    let is_later = tab == Tab::All && !has_text && tab.wants(SearchKind::Text, filter);
    live.text = (is_later && looks_for_text()).then(|| query.to_owned());
    live.coming = Some(coming);
    let nothing_shown = live
        .shown
        .kinds
        .iter()
        .all(|found| found.results.is_empty());
    // Nothing to wait for, or nothing to keep.
    if live.coming.as_ref().is_some_and(Found::all_ended) || nothing_shown {
        live.show();
    }
}

/// Where a search looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    Project,
    /// The files and the symbols of the libraries of the project (NV-59).
    Libraries,
    /// The history of the project (NV-67).
    Git,
}

/// What a search is for.
type Asked = (SearchKind, Origin);

/// What the sources are asked.
struct Question<'a> {
    project: &'a Project,
    bell: &'a Bell,
    query: &'a str,
    options: &'a SearchOptions,
}

impl Question<'_> {
    /// Asks the sources of a kind; what goes wrong at once is told with the results.
    fn ask(&self, live: &mut Live, found: &mut Found, asked: Asked, limit: u32) {
        let (kind, _) = asked;
        let search = &self.project.services.search;
        match search.start(kind, self.query, limit, self.options) {
            Ok(run) => {
                let inbox = forward(&*self.project.runtime, self.bell, (run, false), next);
                live.inboxes.push((asked, inbox));
                if let Some(found) = found.found(kind) {
                    found.running += 1;
                }
            }
            Err(error) => {
                if let Some(found) = found.found(kind) {
                    found.errors.push(error);
                }
            }
        }
    }
}

/// The text of the query is looked for in the files after a pause, when the other searches of the tab "all" have ended
/// with few rows: reading every file for each key would hold the rest up. Whether something changed.
fn look_for_the_text(palette: &mut Palette, project: &Project, bell: &Bell, now: f64) -> bool {
    let rows = palette.rows.iter();
    // The letters of a query are in the names of many actions.
    let found = rows.filter(|row| !matches!(row.target, Target::Action(_) | Target::More(_)));
    let few = found.count() < groups::FIRST;
    let most = palette.groups.asked(SearchKind::Text);
    let Some(live) = palette.live.as_mut() else {
        return false;
    };
    let is_time = live
        .asked_at
        .is_some_and(|asked_at| now >= asked_at + TEXT_AFTER);
    if !is_time || !live.others_have_ended() {
        return false;
    }
    let Some(query) = live.text.take() else {
        return false;
    };
    if few {
        let mut found = Found::new(&[SearchKind::Text]);
        let question = Question {
            project,
            bell,
            query: &query,
            options: &text_options::plain(),
        };
        let asked = (SearchKind::Text, Origin::Project);
        question.ask(live, &mut found, asked, most);
        live.shown.kinds.append(&mut found.kinds);
    }
    true
}

/// The next update of a run, and `None` once at its end.
fn next(run: &mut (SearchRun, bool)) -> BoxFuture<'_, Option<Option<SearchUpdate>>> {
    Box::pin(async move {
        if run.1 {
            return None;
        }
        match run.0.next().await {
            Some(update) => Some(Some(update)),
            None => {
                run.1 = true;
                Some(None)
            }
        }
    })
}

/// Asks again for the tab "all" after a group was asked for all it has. What is shown stays until the answers come.
pub(super) fn ask_again(palette: &mut Palette, project: &Project, bell: &Bell, filter: &Filter) {
    let query = palette.query.text.clone();
    let options = text_options::plain();
    start(palette, project, bell, Tab::All, &query, &options, filter);
}

/// Switches the palette to another tab; the query stays.
pub fn select_tab(palette: &mut Palette, _tab: Tab) {
    palette.live = None;
}

/// The files of the tab: the recent ones that fit the query, then the ones the sources found besides.
fn files(palette: &Palette, project: &Project, found: &Found, tab: Tab, query: &str) -> Vec<Row> {
    let first = project.settings.get(RECENT_FILES_FIRST_SETTING.to_owned());
    let mut rows = match first {
        Ok(Value::Boolean(false)) => Vec::new(),
        _ => recent::found(&palette.files, query),
    };
    if tab == Tab::All {
        rows.truncate(RECENT_IN_ALL);
    }
    let known: Vec<String> = rows.iter().filter_map(|row| path_of(&row.target)).collect();
    let others = found.results(SearchKind::Files).iter().cloned();
    let others = others.map(|hit| result_row(hit, project)).filter(|row| {
        let path = path_of(&row.target);
        !path.is_some_and(|path| known.contains(&path))
    });
    rows.extend(others);
    rows
}

/// Whether a symbol is a class, an interface, a type or an enum: its source says it by its icon.
fn is_a_class(result: &SearchResult) -> bool {
    use SymbolKind::{Class, Enum, Interface, TypeAlias};
    matches!(
        result.icon,
        Some(Icon::Symbol(Class | Interface | TypeAlias | Enum))
    )
}

/// The file a row opens.
fn path_of(target: &Target) -> Option<String> {
    match target {
        Target::Recent(file) => Some(file.path.clone()),
        Target::Found(SearchTarget::File(path)) => Some(path.clone()),
        Target::Found(SearchTarget::Location(location)) => Some(location.path.clone()),
        _ => None,
    }
}

/// The rows of the tab: by kinds on the tab "all".
pub(super) fn rows(
    palette: &Palette,
    project: &Project,
    tab: Tab,
    query: &str,
    filter: &Filter,
    known: &Known,
) -> Vec<Row> {
    let is_taken = |row: &Row| filter.takes(tab, path_of(&row.target).as_deref(), project);
    let has_recent = match tab {
        Tab::All => filter.has(Tab::Files),
        tab => tab == Tab::Files,
    };
    if query.trim().is_empty() && has_recent && !palette.files.is_empty() {
        let mut rows = recent::rows(&palette.files, "", false);
        rows.retain(is_taken);
        if tab == Tab::All
            && let Some(first) = rows.first_mut()
        {
            first.group = Some(rust_i18n::t!("commands.recent_files").into_owned());
        }
        return rows;
    }
    let own = match tab.shows_actions() {
        true => actions::rows(query, project, &palette.context, known),
        false => Vec::new(),
    };
    let empty = Found::default();
    let found = palette.live.as_ref().map_or(&empty, Live::shown);
    let row = |hit: &Hit| result_row(hit.clone(), project);
    let results = |kind: SearchKind| found.results(kind).iter().map(row);
    let symbols = |classes: bool| {
        let found = found.results(SearchKind::Symbols).iter();
        let found = found.filter(move |hit| is_a_class(&hit.result) == classes);
        found.map(row)
    };
    let of = |shown: Tab| -> Vec<Row> {
        match shown {
            Tab::Files => files(palette, project, found, tab, query),
            Tab::Classes => symbols(true).collect(),
            // On a tab of their own the classes are among the symbols.
            Tab::Symbols if tab == Tab::All => symbols(false).collect(),
            Tab::Actions => {
                let found = results(SearchKind::Actions);
                own.iter().cloned().chain(found).collect()
            }
            shown => results(shown.kinds()[0]).collect(),
        }
    };
    if tab != Tab::All {
        let mut rows = of(tab);
        rows.retain(is_taken);
        if tab != Tab::Actions && tab != Tab::Files {
            rows.truncate(ON_A_TAB as usize);
        }
        return rows;
    }
    let mut rows: Vec<Row> = calculator::row(query).into_iter().collect();
    let mut groups = [
        Tab::Files,
        Tab::Classes,
        Tab::Symbols,
        Tab::Actions,
        Tab::Text,
    ];
    // An abbreviation of an action means nothing else (UI-133).
    if !crate::abbreviations::meant(&project.settings, query).is_empty() {
        groups.sort_by_key(|group| *group != Tab::Actions);
    }
    for group in groups.into_iter().filter(|group| filter.has(*group)) {
        let mut shown = palette.groups.cut(group, of(group));
        // The parts of the actions have no headings among the other groups.
        shown.iter_mut().for_each(|row| row.group = None);
        if let Some(first) = shown.first_mut() {
            first.group = Some(group.title());
        }
        rows.extend(shown);
    }
    rows
}

/// A row of a result: its label with what matched, its detail.
fn result_row(Hit { source, result }: Hit, project: &Project) -> Row {
    let icon = result.icon.map(|icon| match icon {
        // Only a third-party plugin has pictures of its own: no other result is looked up.
        Icon::Picture(_) => {
            let source = project.registry.find::<SearchSource>(&source);
            source.map_or_else(
                || icon.clone().into(),
                |source| icons::of_plugin(&project.registry, source.plugin.as_str(), &icon),
            )
        }
        icon => icon.into(),
    });
    Row {
        matches: byte_ranges(&result.label, &result.matches),
        label: result.label,
        detail: result.detail,
        keys: None,
        available: true,
        group: None,
        target: Target::Found(result.target),
        decor: super::Decor {
            icon,
            ..super::Decor::default()
        },
    }
}

/// What the palette says when there is nothing to show, or on top of it.
pub fn note(palette: &Palette, project: &Project, tab: Tab) -> Option<String> {
    let live = palette.live.as_ref();
    let empty = Found::default();
    let found = live.map_or(&empty, Live::shown);
    let errors = tab.kinds().iter().flat_map(|&kind| found.errors(kind));
    if let Some(error) = errors.into_iter().next() {
        return Some(
            rust_i18n::t!("search_everywhere.failed", reason = error.message).into_owned(),
        );
    }
    if !palette.rows.is_empty() {
        return None;
    }
    let has_symbols = project
        .registry
        .all::<SearchSource>()
        .iter()
        .any(|source| source.value.kind == SearchKind::Symbols);
    if matches!(tab, Tab::Classes | Tab::Symbols) && !has_symbols {
        return Some(rust_i18n::t!("search_everywhere.no_symbols").into_owned());
    }
    if palette.query.text.trim().is_empty() && tab != Tab::Actions {
        return Some(rust_i18n::t!("search_everywhere.type").into_owned());
    }
    if !live.is_none_or(Live::has_ended) {
        return Some(rust_i18n::t!("search_everywhere.searching").into_owned());
    }
    Some(rust_i18n::t!("search_everywhere.nothing").into_owned())
}

/// What the searches of the palette said since the last frame; whether the palette changed.
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let Some(palette) = s.palettes.open.as_mut() else {
        return false;
    };
    if !matches!(palette.kind, Kind::Everywhere(_)) {
        return false;
    }
    let Some(live) = palette.live.as_mut() else {
        return false;
    };
    let mut changed = live.drain(now);
    if let Some(asked_at) = live.asked_at {
        if live.coming.is_some() {
            tx.wake_at(asked_at + KEEP);
        }
        if live.text.is_some() && now < asked_at + TEXT_AFTER {
            tx.wake_at(asked_at + TEXT_AFTER);
        }
    }
    if changed {
        refresh(s, false);
    }
    if let (Some(palette), Some(project)) = (s.palettes.open.as_mut(), &s.project)
        && look_for_the_text(palette, project, &s.bell, now)
    {
        refresh(s, false);
        changed = true;
    }
    changed
}

/// The parts of a label as byte ranges, in order and apart. A part outside the label is cut to it, one inside a
/// character grows to the whole of it: the spans come from plugins and count UTF-16 units (`main`:
/// `crates/ui/src/search/label.rs`).
pub fn byte_ranges(label: &str, spans: &[Span]) -> Vec<std::ops::Range<usize>> {
    // Where each UTF-16 unit starts, in bytes; the end of the label too.
    let mut starts = Vec::with_capacity(label.len() + 1);
    for (at, character) in label.char_indices() {
        for _ in 0..character.len_utf16() {
            starts.push(at);
        }
    }
    starts.push(label.len());
    let byte = |unit: u32, round_up: bool| -> usize {
        let unit = (unit as usize).min(starts.len() - 1);
        let at = starts[unit];
        // The second unit of a pair starts where the first one does.
        let inside_pair = unit > 0 && starts[unit - 1] == at && unit < starts.len() - 1;
        match round_up && inside_pair {
            true => starts[unit..]
                .iter()
                .copied()
                .find(|&next| next > at)
                .unwrap_or(label.len()),
            false => at,
        }
    };
    let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
    let mut spans: Vec<&Span> = spans.iter().filter(|span| span.start < span.end).collect();
    spans.sort_by_key(|span| span.start);
    for span in spans {
        let range = byte(span.start, false)..byte(span.end, true);
        if range.is_empty() {
            continue;
        }
        match ranges.last_mut() {
            Some(last) if last.end >= range.start => last.end = last.end.max(range.end),
            _ => ranges.push(range),
        }
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(start: u32, end: u32) -> Span {
        Span { start, end }
    }

    /// `main`: `nav6_the_units_of_the_api_are_parts_of_the_label`.
    #[test]
    fn ru6_nav6_the_units_of_the_api_are_parts_of_the_label() {
        let label = "İя.ts";
        let ranges = byte_ranges(label, &[span(1, 2)]);
        assert_eq!(
            ranges
                .iter()
                .map(|range| &label[range.clone()])
                .collect::<Vec<_>>(),
            ["я"]
        );
        let emoji = "a👋b";
        let ranges = byte_ranges(emoji, &[span(1, 2)]);
        assert_eq!(
            &emoji[ranges[0].clone()],
            "👋",
            "half a pair is the whole of it"
        );
    }

    /// `main`: `rel1_spans_that_do_not_fit_the_label_do_no_harm`.
    #[test]
    fn ru6_rel1_spans_that_do_not_fit_the_label_do_no_harm() {
        let label = "abcdef";
        let ranges = byte_ranges(label, &[span(4, 2), span(0, 2), span(1, 5), span(9, 12)]);
        assert_eq!(
            ranges
                .iter()
                .map(|range| &label[range.clone()])
                .collect::<Vec<_>>(),
            ["abcde"]
        );
    }

    /// The tab Git is one of them only when it is shown (N56, NV-67).
    #[test]
    fn ru6_nav6_the_tabs_go_around() {
        let tabs = Tab::shown(None);
        let mut tab = Tab::All;
        let mut seen = Vec::new();
        for _ in 0..7 {
            seen.push(tab);
            tab = tab.next(&tabs);
        }
        assert_eq!(
            seen,
            [
                Tab::All,
                Tab::Classes,
                Tab::Files,
                Tab::Symbols,
                Tab::Actions,
                Tab::Text,
                Tab::All
            ]
        );
        let before = |tab: Tab, tabs: &[Tab]| tab.previous(tabs);
        assert_eq!(before(before(Tab::All, &tabs), &tabs), Tab::Actions);
        assert_eq!(before(Tab::All, &Tab::EVERY), Tab::Git);
    }
}

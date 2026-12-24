//! Search Everywhere (NAV-6, docs/decisions/0028): files, symbols, actions and text in one palette with tabs.
//!
//! Files, symbols and text come from the sources of plugins through `SearchResults` of the core, in parts: each run of
//! a kind is forwarded to an inbox of the window, which `poll` drains. The results of the previous query stay on the
//! screen until the new ones are there — until every source has ended or [`KEEP`] has passed — so typing does not make
//! the list blink empty on every key (`main`: `crates/ui/src/search/live.rs`). The actions are the list of Find
//! Action; sources of actions of plugins come after it. The files the person was in are there at once: all of them for
//! an empty query, and above the other files the ones that fit the query (N8, docs/decisions/0185).

use std::cmp::Reverse;

use rune::Tx;
use webcyclone_core::{
    SearchRun, SearchUpdate,
    api::{
        BoxFuture,
        errors::ApiError,
        icons::Icon,
        languages::SymbolKind,
        search::{SearchKind, SearchOptions, SearchResult, SearchSource, SearchTarget},
        settings::Settings as _,
        text::Span,
        values::Value,
    },
};

use super::{Kind, Palette, Row, Target, find_actions, recent, refresh, text_options};
use crate::{
    bell::{Bell, Inbox, forward},
    plugin::{RECENT_FILES_FIRST_SETTING, TEXT_IN_ALL_SETTING},
    project::Project,
    window::State,
};

/// How long the results of the previous query stay when the new ones are slow, in seconds.
pub const KEEP: f64 = 0.08;
/// On the tab "all", so many of each kind.
const IN_ALL: usize = 8;
/// On the tab "all", so many recent files at most above the other ones.
const RECENT_IN_ALL: usize = 5;
/// On a tab of one kind.
const ON_A_TAB: u32 = 100;
/// A text is looked for on the tab "all" from so many characters on, after a pause of so many seconds.
const TEXT_FROM: usize = 3;
const TEXT_AFTER: f64 = 0.3;
/// The directory in the options of a search of files that stands for the libraries, wherever they are.
const LIBRARIES: &str = "node_modules";
/// The files of the libraries stand under every file of the project, however good they are.
const BELOW_THE_PROJECT: i32 = 1 << 29;
/// So many symbols are looked through for the classes.
const AMONG_SYMBOLS: u32 = 1000;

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
}

impl Tab {
    pub const ALL: [Self; 6] = [
        Self::All,
        Self::Classes,
        Self::Files,
        Self::Symbols,
        Self::Actions,
        Self::Text,
    ];

    pub fn title(self) -> String {
        match self {
            Self::All => rust_i18n::t!("search_everywhere.all"),
            Self::Classes => rust_i18n::t!("search_everywhere.classes"),
            Self::Files => rust_i18n::t!("search_everywhere.files"),
            Self::Symbols => rust_i18n::t!("search_everywhere.symbols"),
            Self::Actions => rust_i18n::t!("search_everywhere.actions"),
            Self::Text => rust_i18n::t!("search_everywhere.text"),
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
        }
    }

    /// The kinds of sources that are asked.
    pub fn kinds(self) -> &'static [SearchKind] {
        match self {
            Self::All => &[SearchKind::Files, SearchKind::Symbols, SearchKind::Actions],
            Self::Files => &[SearchKind::Files],
            Self::Classes | Self::Symbols => &[SearchKind::Symbols],
            Self::Actions => &[SearchKind::Actions],
            Self::Text => &[SearchKind::Text],
        }
    }

    /// How many results the sources of a kind are asked for. The classes are chosen among the symbols that come.
    fn limit(self, kind: SearchKind) -> u32 {
        match (self, kind) {
            (Self::Classes, _) => AMONG_SYMBOLS,
            (Self::All, SearchKind::Symbols) => ON_A_TAB,
            (Self::All, _) => IN_ALL as u32,
            _ => ON_A_TAB,
        }
    }

    fn shows_actions(self) -> bool {
        matches!(self, Self::All | Self::Actions)
    }

    pub fn next(self) -> Self {
        let at = Self::ALL.iter().position(|tab| *tab == self).unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }

    pub fn previous(self) -> Self {
        let at = Self::ALL.iter().position(|tab| *tab == self).unwrap_or(0);
        Self::ALL[(at + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

/// The results of some kinds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    kinds: Vec<KindFound>,
}

#[derive(Clone, Debug, PartialEq)]
struct KindFound {
    kind: SearchKind,
    /// The bigger rank first; of equal ones, the one that came first.
    results: Vec<SearchResult>,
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

    pub fn results(&self, kind: SearchKind) -> &[SearchResult] {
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
        match update {
            Some(SearchUpdate::Results { mut results, .. }) => {
                if origin == Origin::Libraries {
                    for result in &mut results {
                        result.rank = result.rank.saturating_sub(BELOW_THE_PROJECT);
                    }
                }
                found.results.extend(results);
                // Stable: of equal ranks the earlier one stays first.
                found.results.sort_by_key(|result| Reverse(result.rank));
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
) {
    let live = palette.live.get_or_insert_with(Live::default);
    let mut coming = Found::new(tab.kinds());
    live.inboxes.clear();
    let question = Question {
        project,
        bell,
        query,
        options,
    };
    for &kind in tab.kinds() {
        let asked = (kind, Origin::Project);
        question.ask(live, &mut coming, asked, tab.limit(kind));
    }
    if palette.with_outside && tab.kinds().contains(&SearchKind::Files) {
        let options = SearchOptions {
            directory: Some(LIBRARIES.to_owned()),
            ..options.clone()
        };
        let question = Question {
            options: &options,
            ..question
        };
        let asked = (SearchKind::Files, Origin::Libraries);
        question.ask(live, &mut coming, asked, tab.limit(SearchKind::Files));
    }
    live.asked_at = None;
    let looks_for_text = || {
        let setting = project.settings.get(TEXT_IN_ALL_SETTING.to_owned());
        setting != Ok(Value::Boolean(false)) && query.trim().chars().count() >= TEXT_FROM
    };
    live.text = (tab == Tab::All && looks_for_text()).then(|| query.to_owned());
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
    /// The files of the libraries of the project (NV-59).
    Libraries,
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
    let found = rows.filter(|row| !matches!(row.target, Target::Action(_)));
    let few = found.count() < IN_ALL;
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
        question.ask(live, &mut found, asked, IN_ALL as u32);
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
    let others = others.map(result_row).filter(|row| {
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
pub fn rows(palette: &Palette, project: &Project, tab: Tab, query: &str) -> Vec<Row> {
    if query.trim().is_empty() && matches!(tab, Tab::All | Tab::Files) && !palette.files.is_empty()
    {
        let mut rows = recent::rows(&palette.files, "", false);
        if tab == Tab::All {
            rows[0].group = Some(rust_i18n::t!("commands.recent_files").into_owned());
        }
        return rows;
    }
    let actions = match tab.shows_actions() {
        true => find_actions(query, project, &palette.context),
        false => Vec::new(),
    };
    let empty = Found::default();
    let found = palette.live.as_ref().map_or(&empty, Live::shown);
    let results = |kind: SearchKind| found.results(kind).iter().cloned().map(result_row);
    let symbols = |classes: bool| {
        let found = found.results(SearchKind::Symbols).iter();
        let found = found.filter(move |result| is_a_class(result) == classes);
        found.cloned().map(result_row)
    };
    let groups: Vec<(Option<Tab>, Vec<Row>)> = match tab {
        Tab::All => vec![
            (
                Some(Tab::Files),
                files(palette, project, found, tab, query)
                    .into_iter()
                    .take(IN_ALL)
                    .collect(),
            ),
            (Some(Tab::Classes), symbols(true).take(IN_ALL).collect()),
            (Some(Tab::Symbols), symbols(false).take(IN_ALL).collect()),
            (
                Some(Tab::Actions),
                actions
                    .into_iter()
                    .chain(results(SearchKind::Actions))
                    .take(IN_ALL)
                    .collect(),
            ),
            (Some(Tab::Text), results(SearchKind::Text).collect()),
        ],
        Tab::Actions => vec![(
            None,
            actions
                .into_iter()
                .chain(results(SearchKind::Actions))
                .collect(),
        )],
        Tab::Files => vec![(None, files(palette, project, found, tab, query))],
        Tab::Classes => vec![(None, symbols(true).take(ON_A_TAB as usize).collect())],
        Tab::Symbols | Tab::Text => vec![(None, results(tab.kinds()[0]).collect())],
    };
    let mut rows = Vec::new();
    for (title, group) in groups {
        for (index, mut row) in group.into_iter().enumerate() {
            if index == 0 {
                row.group = title.map(Tab::title);
            }
            rows.push(row);
        }
    }
    rows
}

/// A row of a result: its label with what matched, its detail.
fn result_row(result: SearchResult) -> Row {
    Row {
        matches: byte_ranges(&result.label, &result.matches),
        label: result.label,
        detail: result.detail,
        keys: None,
        available: true,
        group: None,
        target: Target::Found(result.target),
        decor: super::Decor {
            icon: result.icon,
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

    #[test]
    fn ru6_nav6_the_tabs_go_around() {
        let mut tab = Tab::All;
        let mut seen = Vec::new();
        for _ in 0..7 {
            seen.push(tab);
            tab = tab.next();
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
        assert_eq!(Tab::All.previous().previous(), Tab::Actions);
    }
}

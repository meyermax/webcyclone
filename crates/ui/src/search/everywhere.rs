//! Search Everywhere (NAV-6): files, symbols, actions and text in one palette with tabs.
//!
//! Files, symbols and text come from the sources of plugins through `SearchResults`, in parts, and the
//! next key cancels them. The actions are the list of Find Action (`find_action::find_actions`): one list,
//! not two; sources of actions of plugins come after it.

use std::rc::Rc;

use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, KeyBinding, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, TestSupportExt as _, WeakEntity, Window,
    actions,
    base::actions::Cancel,
    component::{
        ActiveTheme as _, IndexPath,
        command::{Command, CommandGroup, CommandItem, CommandState},
    },
    div,
    prelude::FluentBuilder as _,
};
use rust_i18n::t;
use webcyclone_core::{
    Changes, ContextKeys, KeymapStore,
    api::{
        errors::ApiError,
        search::{SearchKind, SearchOptions, SearchResult, SearchSource},
    },
};

use super::{
    SearchServices,
    label::row,
    live::{Live, Searching},
    open::{action_of, open_result, run_action},
};
use crate::{
    commands::CommandRunner,
    find_action::{self, Action, concerns_actions},
    main_window::MainWindow,
};

/// Element id of the palette.
pub const SEARCH_EVERYWHERE_ID: &str = "search-everywhere";

/// Element id of the tab button; the tab is its label.
pub const SEARCH_TAB_ID: &str = "search-everywhere-tab";

/// Where the tab is shown, with the message of the palette: what is wrong or why there is nothing.
pub const SEARCH_NOTE_ID: &str = "search-everywhere-note";

/// The key context of the palette: its own keys, Tab and Shift+Tab.
const CONTEXT: &str = "SearchEverywhere";

/// On the tab "all", so many of each kind.
const IN_ALL: usize = 8;
/// On a tab of one kind.
const ON_A_TAB: u32 = 100;

actions!(search_everywhere, [NextTab, PreviousTab]);

pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", NextTab, Some(CONTEXT)),
        KeyBinding::new("shift-tab", PreviousTab, Some(CONTEXT)),
    ]);
}

/// The tabs, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    All,
    Files,
    Symbols,
    Actions,
    Text,
}

impl Tab {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Files,
        Self::Symbols,
        Self::Actions,
        Self::Text,
    ];

    pub fn title(self) -> SharedString {
        match self {
            Self::All => t!("search_everywhere.all"),
            Self::Files => t!("search_everywhere.files"),
            Self::Symbols => t!("search_everywhere.symbols"),
            Self::Actions => t!("search_everywhere.actions"),
            Self::Text => t!("search_everywhere.text"),
        }
        .into()
    }

    /// The kinds of sources that are asked.
    fn kinds(self) -> &'static [SearchKind] {
        match self {
            Self::All => &[SearchKind::Files, SearchKind::Symbols, SearchKind::Actions],
            Self::Files => &[SearchKind::Files],
            Self::Symbols => &[SearchKind::Symbols],
            Self::Actions => &[SearchKind::Actions],
            Self::Text => &[SearchKind::Text],
        }
    }

    fn limit(self) -> u32 {
        match self {
            Self::All => IN_ALL as u32,
            Self::Files | Self::Symbols | Self::Actions | Self::Text => ON_A_TAB,
        }
    }

    fn shows_actions(self) -> bool {
        matches!(self, Self::All | Self::Actions)
    }

    fn next(self) -> Self {
        let at = Self::ALL.iter().position(|tab| *tab == self).unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }

    fn previous(self) -> Self {
        let at = Self::ALL.iter().position(|tab| *tab == self).unwrap_or(0);
        Self::ALL[(at + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

/// A row of the palette.
#[derive(Clone)]
enum Row {
    Action(Action),
    Found(SearchResult),
}

impl Row {
    /// What stays highlighted when more results come.
    fn key(&self) -> String {
        match self {
            Self::Action(action) => format!("action {}", action.id),
            Self::Found(result) => format!("{:?}", result.target),
        }
    }

    fn item(&self) -> CommandItem {
        match self {
            Self::Action(action) => find_action::item(action),
            Self::Found(result) => {
                let result = result.clone();
                CommandItem::new()
                    .label(result.label.clone())
                    .child(move |_, cx| {
                        row(&result.label, &result.matches, result.detail.as_deref(), cx)
                    })
            }
        }
    }
}

struct Group {
    title: Option<SharedString>,
    rows: Vec<Row>,
}

pub(crate) struct SearchEverywhere {
    main_window: WeakEntity<MainWindow>,
    runner: CommandRunner,
    keymap: KeymapStore,
    services: Option<SearchServices>,
    /// Where the focus was when the palette opened: there the actions run.
    context: ContextKeys,
    palette: Entity<CommandState>,
    tab: Tab,
    query: SharedString,
    actions: Vec<Action>,
    live: Live,
    /// What is drawn; `on_confirm` takes the row from here.
    groups: Rc<[Group]>,
    /// What has to be highlighted again after the list changed on its own.
    highlighted: Option<String>,
    /// Why a result could not be opened.
    refusal: Option<SharedString>,
    _registry: Task<()>,
}

impl Searching for SearchEverywhere {
    fn live(&mut self) -> &mut Live {
        &mut self.live
    }

    fn shown_changed(&mut self, cx: &mut Context<Self>) {
        self.keep_highlight(cx);
        self.regroup();
        cx.notify();
    }
}

impl SearchEverywhere {
    pub(crate) fn new(
        main_window: WeakEntity<MainWindow>,
        (runner, keymap): (CommandRunner, KeymapStore),
        services: Option<SearchServices>,
        tab: Tab,
        context: ContextKeys,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // Before the first look at it, so that nothing is missed.
        let registry = runner.catalog().registry().subscribe();
        let mut this = Self {
            main_window,
            runner,
            keymap,
            services,
            context,
            palette: cx.new(|cx| CommandState::new(window, cx)),
            tab,
            query: SharedString::default(),
            actions: Vec::new(),
            live: Live::default(),
            groups: Rc::from([]),
            highlighted: None,
            refusal: None,
            _registry: Self::follow_registry(registry, cx),
        };
        this.search(cx);
        this
    }

    /// New actions and sources come with plugins.
    fn follow_registry(mut changes: Changes, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            while let Some(change) = changes.next().await {
                let mut is_ours = concerns_actions(&change);
                while let Some(change) = changes.try_next() {
                    is_ours |= concerns_actions(&change);
                }
                if is_ours {
                    let refreshed = this.update(cx, |this, cx| {
                        this.keep_highlight(cx);
                        this.find_actions();
                        this.regroup();
                        cx.notify();
                    });
                    if refreshed.is_err() {
                        return;
                    }
                }
            }
        })
    }

    pub fn tab(&self) -> Tab {
        self.tab
    }

    /// How many results of a kind there are for the query on the screen.
    pub fn shown(&self, kind: SearchKind) -> usize {
        self.live.shown().results(kind).len()
    }

    /// The same, once the results of the last query are on the screen.
    pub fn answered(&self, kind: SearchKind) -> Option<usize> {
        self.live.shows_last().then(|| self.shown(kind))
    }

    /// Switches to another tab; the query stays.
    pub(crate) fn select_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if self.tab == tab {
            return;
        }
        self.tab = tab;
        self.highlighted = None;
        self.live.clear();
        self.search(cx);
        cx.notify();
    }

    fn on_query(&mut self, query: &str, cx: &mut Context<Self>) {
        self.query = SharedString::new(query);
        self.highlighted = None;
        self.refusal = None;
        self.search(cx);
        cx.notify();
    }

    /// Asks the sources of the tab and finds the actions anew.
    fn search(&mut self, cx: &mut Context<Self>) {
        self.find_actions();
        let Some(services) = self.services.clone() else {
            self.live.clear();
            self.regroup();
            return;
        };
        let options = SearchOptions {
            directory: None,
            match_case: false,
            whole_word: false,
            regular_expression: false,
            files: Vec::new(),
        };
        let runs = self.tab.kinds().iter().map(|&kind| {
            let run = services
                .search
                .start(kind, &self.query, self.tab.limit(), &options);
            (kind, run)
        });
        let runs: Vec<_> = runs.collect();
        self.live.start(runs, cx);
        self.regroup();
    }

    fn find_actions(&mut self) {
        self.actions = match self.tab.shows_actions() {
            true => {
                find_action::find_actions(&self.query, &self.runner, &self.keymap, &self.context)
            }
            false => Vec::new(),
        };
    }

    /// The rows, by kinds on the tab "all".
    fn regroup(&mut self) {
        let found = self.live.shown();
        let results = |kind: SearchKind| found.results(kind).iter().cloned().map(Row::Found);
        let actions = self.actions.iter().cloned().map(Row::Action);
        let groups: Vec<Group> = match self.tab {
            Tab::All => {
                let files = results(SearchKind::Files).take(IN_ALL).collect();
                let symbols = results(SearchKind::Symbols).take(IN_ALL).collect();
                let actions = actions
                    .chain(results(SearchKind::Actions))
                    .take(IN_ALL)
                    .collect();
                [
                    (Tab::Files, files),
                    (Tab::Symbols, symbols),
                    (Tab::Actions, actions),
                ]
                .into_iter()
                .map(|(tab, rows)| Group {
                    title: Some(tab.title()),
                    rows,
                })
                .collect()
            }
            Tab::Actions => vec![Group {
                title: None,
                rows: actions.chain(results(SearchKind::Actions)).collect(),
            }],
            Tab::Files | Tab::Symbols | Tab::Text => {
                let kind = self.tab.kinds()[0];
                vec![Group {
                    title: None,
                    rows: results(kind).collect(),
                }]
            }
        };
        let groups: Vec<Group> = groups
            .into_iter()
            .filter(|group| !group.rows.is_empty())
            .collect();
        self.groups = groups.into();
    }

    /// Remembers the highlighted row before the list changes on its own.
    fn keep_highlight(&mut self, cx: &App) {
        if self.highlighted.is_some() {
            return;
        }
        let index = self.palette.read(cx).selected_index();
        let row = index.and_then(|index| self.row(index));
        self.highlighted = row.map(Row::key);
    }

    fn row(&self, index: IndexPath) -> Option<&Row> {
        self.groups.get(index.section)?.rows.get(index.row)
    }

    fn highlight(&self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let found = self.groups.iter().enumerate().find_map(|(section, group)| {
            let row = group.rows.iter().position(|row| row.key() == key)?;
            Some(IndexPath::new(row).section(section))
        });
        if let Some(index) = found {
            self.palette.update(cx, |palette, cx| {
                palette.set_selected_index(Some(index), window, cx);
            });
        }
    }

    /// Opens what the row stands for; the palette closes, unless it could not be started.
    fn open(&mut self, row: Row, window: &mut Window, cx: &mut Context<Self>) {
        let action = match &row {
            Row::Action(action) => Some(action.id.to_string()),
            Row::Found(result) => action_of(&result.target).map(str::to_owned),
        };
        if let Some(action) = action {
            self.close(window, cx);
            run_action(action, self.context.clone(), window, cx);
            return;
        }
        let Row::Found(result) = row else {
            return;
        };
        match open_result(&result.target, &self.runner) {
            Ok(()) => self.close(window, cx),
            Err(error) => {
                self.refusal = Some(refused(&error));
                cx.notify();
            }
        }
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.main_window.update(cx, |main_window, cx| {
            main_window.close_palette(window, cx);
        });
    }

    /// What the palette says when there is nothing to show, or on top of it.
    fn note(&self) -> Option<SharedString> {
        if let Some(refusal) = &self.refusal {
            return Some(refusal.clone());
        }
        let found = self.live.shown();
        let errors = self.tab.kinds().iter().flat_map(|&kind| found.errors(kind));
        if let Some(error) = errors.into_iter().next() {
            return Some(t!("search_everywhere.failed", reason = error.message).into());
        }
        if self.services.is_none() && self.tab != Tab::Actions {
            return Some(t!("search_everywhere.not_connected").into());
        }
        if !self.groups.is_empty() {
            return None;
        }
        if self.tab == Tab::Symbols && !self.has_sources(SearchKind::Symbols) {
            return Some(t!("search_everywhere.no_symbols").into());
        }
        if self.query.trim().is_empty() && self.tab != Tab::Actions {
            return Some(t!("search_everywhere.type").into());
        }
        if !self.live.has_ended() {
            return Some(t!("search_everywhere.searching").into());
        }
        Some(t!("search_everywhere.nothing").into())
    }

    fn has_sources(&self, kind: SearchKind) -> bool {
        let sources = self.runner.catalog().registry().all::<SearchSource>();
        sources.iter().any(|source| source.value.kind == kind)
    }

    fn tabs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        let current = self.tab;
        let theme = cx.theme();
        let (active, active_text, muted) = (
            theme.tab_active,
            theme.tab_active_foreground,
            theme.muted_foreground,
        );
        div()
            .text_size(crate::look::TEXT_SIZE)
            .flex()
            .gap_1()
            .px_2()
            .pt_2()
            .children(Tab::ALL.into_iter().map(move |tab| {
                let this = this.clone();
                let is_current = tab == current;
                div()
                    .id((SEARCH_TAB_ID, tab as usize))
                    .test_support()
                    .aria_label(tab.title())
                    .aria_selected(is_current)
                    .px_2()
                    .py_0p5()
                    .rounded_md()
                    .text_size(crate::look::TEXT_SIZE)
                    .cursor_pointer()
                    .when(is_current, |tab| tab.bg(active).text_color(active_text))
                    .when(!is_current, |tab| tab.text_color(muted))
                    .child(tab.title())
                    .on_click(move |_, _, cx| {
                        let _ = this.update(cx, |this, cx| this.select_tab(tab, cx));
                    })
            }))
    }
}

fn refused(error: &ApiError) -> SharedString {
    t!("search_everywhere.refused", reason = error.message).into()
}

impl Focusable for SearchEverywhere {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.palette.focus_handle(cx)
    }
}

impl Render for SearchEverywhere {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(key) = self.highlighted.take() {
            // The palette knows the new list after this frame.
            cx.defer_in(window, move |this, window, cx| {
                this.highlight(&key, window, cx)
            });
        }
        let this = cx.weak_entity();
        let groups = self.groups.clone();
        let note = self.note();
        let mut palette = Command::new(&self.palette)
            .filterable(false)
            .bordered(false)
            .rounded(cx.theme().radius_lg)
            .max_h(gpui_kit::px(420.))
            .placeholder(t!("search_everywhere.placeholder"))
            .empty(|_, _, _| div())
            .on_query({
                let this = this.clone();
                move |query, _, cx| {
                    let _ = this.update(cx, |this, cx| this.on_query(query, cx));
                }
            })
            // What is on the screen now, whatever the list is by the time it is confirmed.
            .on_confirm(move |index, window, cx| {
                let row = groups
                    .get(index.section)
                    .and_then(|group| group.rows.get(index.row));
                if let Some(row) = row.cloned() {
                    let _ = this.update(cx, |this, cx| this.open(row, window, cx));
                }
            });
        for group in self.groups.iter() {
            let mut shown = CommandGroup::new().items(group.rows.iter().map(Row::item));
            if let Some(title) = &group.title {
                shown = shown.label(title.clone());
            }
            palette = palette.group(shown);
        }
        let muted = cx.theme().muted_foreground;
        div()
            .id(SEARCH_EVERYWHERE_ID)
            .test_support()
            .key_context(CONTEXT)
            .aria_label(self.tab.title())
            // The palette itself would first clear the query.
            .capture_action(cx.listener(|this, _: &Cancel, window, cx| {
                cx.stop_propagation();
                this.close(window, cx);
            }))
            .on_action(cx.listener(|this, _: &NextTab, _, cx| this.select_tab(this.tab.next(), cx)))
            .on_action(cx.listener(|this, _: &PreviousTab, _, cx| {
                this.select_tab(this.tab.previous(), cx);
            }))
            .child(self.tabs(cx))
            .child(palette)
            .children(note.map(|note| {
                div()
                    .id(SEARCH_NOTE_ID)
                    .test_support()
                    .aria_label(note.clone())
                    .px_4()
                    .py_3()
                    .text_size(crate::look::TEXT_SIZE)
                    .text_color(muted)
                    .child(note)
            }))
    }
}

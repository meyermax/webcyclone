//! Commands, keys and palettes — the station R4 of stage R (RU-6, docs/decisions/0159): the keys of the keymap of the
//! core run its commands in the window ([`keys`]), a double tap of a modifier too ([`double_tap`]); Find Action, Search
//! Everywhere, Recent Files and More Tool Windows are palettes of frosted glass over the window ([`view`]), which
//! spring in and out, keep the focus while they are open and give it back when they close.
//!
//! What a palette lists comes from the core, as in `main`: the actions from the catalog of commands and the keymap
//! (`crates/ui/src/find_action.rs` there), the results from the sources of search of plugins ([`search`]), the tool
//! windows from the registry, the files of Recent Files and of the Switcher from the history of the editor
//! ([`recent`]). A chosen file opens with the command of the editor `editor.open-file` ([`open`]), which the station R3
//! gives: the palettes do not know the editor. What plugins ask to show — a list of choices, a field for a line of
//! text, a question — is a palette too ([`pick_lists`]).

use std::ops::Range;

use rune::{Cx, El, Key, KeyEvent, Mods, PointerButton, TextEdit, Tx};
use webcyclone_core::{
    Change, Changes, ContextKeys, ExtensionPoint, KeymapChanges, Keystroke, PickRequest,
    api::{
        commands::Argument,
        errors::ApiError,
        search::SearchTarget,
        settings::Settings as _,
        tool_windows::{Dock, ToolWindow},
    },
    fuzzy_score,
};

use crate::{
    bell::{Bell, Inbox, forward},
    editor::{
        history::{File, places::Place, spots::Spot},
        runs::anything,
    },
    icons,
    navigation::{self, file_structure::FileStructure, select_in, switcher::Switcher},
    plugin,
    project::Project,
    settings_window, whose,
    window::{Done, Scene, State},
};

pub(crate) mod actions;
mod calculator;
pub mod double_tap;
pub mod extras;
pub mod filter;
mod groups;
pub mod keys;
pub mod locations;
pub mod open;
pub mod pick_lists;
pub mod recent;
pub mod search;
pub mod side;
mod slash;
pub mod text_options;
mod view;

#[cfg(test)]
mod tests;

pub use keys::{Bindings, context_keys};
pub use search::Tab;
pub use view::EDITED_ONLY_ID;

/// The element of each palette, as `main` named them.
pub const FIND_ACTION_ID: &str = "find-action";
pub const SEARCH_EVERYWHERE_ID: &str = "search-everywhere";
pub const RECENT_FILES_ID: &str = "recent-files";
pub const RECENT_LOCATIONS_ID: &str = "recent-locations";
pub const SWITCHER_ID: &str = "switcher";
pub const FILE_STRUCTURE_ID: &str = "file-structure";
pub const SELECT_IN_ID: &str = "select-in";
pub const RUN_ANYTHING_ID: &str = "run-anything";
pub const TOOL_WINDOW_LIST_ID: &str = "tool-window-list";
/// The palettes of what plugins ask: a list of choices, a field for a line of text, a question.
pub const PICK_LIST_ID: &str = "pick-list";
pub const PROMPT_ID: &str = "text-prompt";
pub const CONFIRM_ID: &str = "confirm";
/// The field of the query of the palette that is open.
pub const QUERY_ID: &str = "palette-query";
/// Where the palette says why there is nothing, or what went wrong.
pub const NOTE_ID: &str = "palette-note";
/// The list of rows of the palette.
pub const ROWS_ID: &str = "palette-rows";

/// The state of the palettes of the window and of its keys.
#[derive(Default)]
pub struct Palettes {
    /// The palette that is open.
    pub open: Option<Palette>,
    /// How Search Everywhere looks for a text.
    pub text: text_options::TextOptions,
    /// What Search Everywhere leaves out.
    pub filter: filter::Filter,
    /// The code under the list of Search Everywhere.
    code: extras::Code,
    /// The actions the person ran, in a window without a program behind it.
    ran: Vec<String>,
    /// The clicks in the text of an editor with Shift held.
    pub(crate) clicks: keys::Clicks,
    keys: Option<Bindings>,
    follow: Option<Following>,
}

/// What the palettes follow in the core: changes of the keymap and of the registry.
struct Following {
    keymap: Inbox<()>,
    registry: Inbox<Change>,
}

impl Palettes {
    pub fn of(project: &Project, bell: &Bell) -> Self {
        let runtime = &*project.runtime;
        let follow = Following {
            keymap: forward(runtime, bell, project.keymap.subscribe(), next_keymap),
            registry: forward(runtime, bell, project.registry.subscribe(), next_change),
        };
        Self {
            keys: Some(Bindings::new(project.keymap.keymap())),
            follow: Some(follow),
            ..Self::default()
        }
    }

    /// The bindings of the keymap in force.
    pub fn bindings(&self) -> Option<&Bindings> {
        self.keys.as_ref()
    }
}

fn next_keymap(changes: &mut KeymapChanges) -> webcyclone_core::api::BoxFuture<'_, Option<()>> {
    Box::pin(changes.next())
}

fn next_change(changes: &mut Changes) -> webcyclone_core::api::BoxFuture<'_, Option<Change>> {
    Box::pin(changes.next())
}

/// A palette over the window.
pub struct Palette {
    pub kind: Kind,
    pub query: TextEdit,
    /// What it lists for the query, in the order it shows them.
    pub rows: Vec<Row>,
    /// The highlighted row: Enter chooses it.
    pub selected: Option<usize>,
    /// Why there is nothing, or why the chosen row could not be opened.
    pub note: Option<String>,
    /// Where the focus was when the first palette opened: there the actions are available or not, and there they run.
    pub context: ContextKeys,
    /// The element that had the focus: it gets it back.
    pub return_to: Option<String>,
    /// The searches of the query of Search Everywhere.
    pub live: Option<search::Live>,
    /// When it opened, on the clock of the window.
    pub opened_at: f64,
    /// Why the chosen row could not be opened; it stays until the query changes.
    refusal: Option<String>,
    /// What a plugin asked to show, for the palettes of plugins.
    pub request: Option<PickRequest>,
    /// The item of the status bar the list is above (GIT-4); `None` at the top of the window.
    pub above: Option<String>,
    /// The items of a list of choices, once its plugin answered.
    pub items: pick_lists::Items,
    answered: Option<
        async_channel::Receiver<Result<Vec<webcyclone_core::api::pick_lists::PickItem>, ApiError>>,
    >,
    /// The files of Recent Files and of the Switcher; for Search Everywhere the recent ones.
    files: Vec<File>,
    /// The tool windows beside the files of Recent Files.
    pub side: side::Side,
    /// The places of Recent Locations.
    pub locations: locations::Locations,
    /// Recent Files and Recent Locations show only what the person changed (NV-88).
    pub edited_only: bool,
    /// Search Everywhere: the files and the symbols of the libraries too (NV-59).
    pub with_outside: bool,
    /// Search Everywhere: the groups of the tab "all" that show all they have (NV-64).
    groups: groups::Shown,
    /// What the Switcher needs besides.
    pub(crate) switcher: Switcher,
    /// The symbols of File Structure.
    pub(crate) structure: FileStructure,
    /// The document of Select In.
    document: Option<String>,
    /// Run Anything: the row was chosen with Shift, to debug it.
    is_debugged: bool,
    /// Changes with the rows.
    version: usize,
    /// The highlighted row has to come in sight.
    reveal: bool,
}

impl Palette {
    /// Its name for a screen reader: the title of the palette, or of what a plugin asks.
    pub fn title(&self, project: Option<&Project>) -> String {
        match (&self.request, project) {
            (Some(request), Some(project)) => pick_lists::title(request, project),
            _ => self.kind.title(),
        }
    }

    /// The text of the empty field.
    pub fn placeholder(&self, project: Option<&Project>) -> String {
        match (&self.request, project) {
            (Some(request), Some(project)) => {
                pick_lists::placeholder(request, project).unwrap_or_default()
            }
            _ => self.kind.placeholder(),
        }
    }
}

impl Palette {
    /// Whether Backspace takes the highlighted row out: a list of the history without a query.
    fn can_take_out(&self) -> bool {
        let is_history = matches!(self.kind, Kind::RecentFiles | Kind::RecentLocations);
        is_history && self.query.text.is_empty() && self.side.selected.is_none()
    }
}

/// Which palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    FindAction,
    Everywhere(Tab),
    RecentFiles,
    /// The places the person was at, with their code (NV-90).
    RecentLocations,
    ToolWindows,
    /// The open files, held by the keys that opened it (UI-3).
    Switcher,
    /// The symbols of the document in front (NAV-7).
    FileStructure,
    /// Where the document in front can be shown (NV-08).
    SelectIn,
    /// The runs, the scripts and any line (R15).
    RunAnything,
    /// A list of choices of a plugin.
    PickList,
    /// A field of a plugin for one line of text.
    Prompt,
    /// A question of a plugin whether to do something.
    Confirm,
}

impl Kind {
    /// The key of its element.
    pub fn id(self) -> &'static str {
        match self {
            Self::FindAction => FIND_ACTION_ID,
            Self::Everywhere(_) => SEARCH_EVERYWHERE_ID,
            Self::RecentFiles => RECENT_FILES_ID,
            Self::RecentLocations => RECENT_LOCATIONS_ID,
            Self::Switcher => SWITCHER_ID,
            Self::FileStructure => FILE_STRUCTURE_ID,
            Self::SelectIn => SELECT_IN_ID,
            Self::RunAnything => RUN_ANYTHING_ID,
            Self::ToolWindows => TOOL_WINDOW_LIST_ID,
            Self::PickList => PICK_LIST_ID,
            Self::Prompt => PROMPT_ID,
            Self::Confirm => CONFIRM_ID,
        }
    }

    /// Its name for a screen reader.
    pub fn title(self) -> String {
        match self {
            Self::FindAction => rust_i18n::t!("commands.find_action"),
            Self::Everywhere(_) => rust_i18n::t!("commands.search_everywhere"),
            Self::RecentFiles => rust_i18n::t!("commands.recent_files"),
            Self::RecentLocations => rust_i18n::t!("commands.recent_locations"),
            Self::Switcher => rust_i18n::t!("commands.switcher"),
            Self::FileStructure => rust_i18n::t!("commands.file_structure"),
            Self::ToolWindows => rust_i18n::t!("commands.more_tool_windows"),
            Self::SelectIn => rust_i18n::t!("commands.select_in"),
            Self::RunAnything => rust_i18n::t!("editor.runs.commands.anything"),
            // Their titles are the ones of their plugins (`Palette::title`).
            Self::PickList | Self::Prompt | Self::Confirm => return String::new(),
        }
        .into_owned()
    }

    pub fn placeholder(self) -> String {
        match self {
            Self::FindAction => rust_i18n::t!("find_action.placeholder"),
            Self::Everywhere(_) => rust_i18n::t!("search_everywhere.placeholder"),
            Self::RecentFiles | Self::Switcher => rust_i18n::t!("recent_files.placeholder"),
            Self::RecentLocations => rust_i18n::t!("recent_locations.placeholder"),
            Self::FileStructure => rust_i18n::t!("file_structure.placeholder"),
            Self::ToolWindows => rust_i18n::t!("tool_window_list.placeholder"),
            Self::SelectIn => rust_i18n::t!("select_in.placeholder"),
            Self::RunAnything => rust_i18n::t!("editor.runs.anything.placeholder"),
            Self::PickList | Self::Prompt | Self::Confirm => return String::new(),
        }
        .into_owned()
    }
}

/// A row of a palette.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: String,
    /// The parts of the label that match the query, as byte ranges in order.
    pub matches: Vec<Range<usize>>,
    /// Shown after the label in grey: the directory, the symbol it is in.
    pub detail: Option<String>,
    /// The strongest shortcut, as a person reads it.
    pub keys: Option<String>,
    /// Whether choosing it does something where the focus was.
    pub available: bool,
    /// The title of the group it starts, on the tab of everything of Search Everywhere.
    pub group: Option<String>,
    pub target: Target,
    pub decor: Decor,
}

/// How a row looks besides its texts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Decor {
    /// How deep it is inside of the rows above it.
    pub depth: usize,
    pub icon: Option<icons::Shown>,
    /// It is shown for where a match is.
    pub faint: bool,
    /// Its file is not on the disk any more.
    pub struck: bool,
    /// Whether the setting it stands for is on; `None`: it is no such setting.
    pub is_on: Option<bool>,
    /// The code under the name of a place.
    pub code: Option<std::rc::Rc<locations::Piece>>,
    /// The state, the lock and the declaration of a symbol (NV-86).
    pub(crate) signs: Option<navigation::signs::Signs>,
}

/// What choosing a row does.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// Runs a command without arguments where the focus was.
    Action(String),
    /// Opens a result of a source of search: a file, a place, a command with arguments.
    Found(SearchTarget),
    /// Opens a file the person was in.
    Recent(File),
    /// Goes to a place the person was at.
    Place(Place),
    /// Shows a tool window with the focus in it.
    ToolWindow(String),
    /// Shows the document in front there.
    SelectIn(select_in::Place),
    /// The button of a question of a plugin: runs its command.
    Confirm,
    /// Closes the question.
    Cancel,
    /// Shows the other rows of a group of Search Everywhere (NV-64).
    More(Tab),
    /// Puts the text on the clipboard: the result of the calculator (NV-66).
    Copy(String),
    /// Puts a group of commands into the field: `/git ` (NV-66).
    Group(String),
    /// Turns a setting, or shows it in its window (NV-66).
    Setting(String),
    /// Shows a page of the window of the settings (U16).
    Page(settings_window::Page),
}

impl Row {
    /// What stays highlighted when the list changes on its own.
    fn identity(&self) -> String {
        format!("{:?}", self.target)
    }
}

/// The scenes of the palettes, for `--scene`.
pub const SCENES: &[Scene] = &[
    ("r4-find-action", |s| {
        open_scene(s, Kind::FindAction, "", false)
    }),
    ("r4-find-action-dark", |s| {
        open_scene(s, Kind::FindAction, "tool", true)
    }),
    ("r4-search-everywhere", |s| {
        open_scene(s, Kind::Everywhere(Tab::All), "re", false)
    }),
    ("r4-search-everywhere-dark", |s| {
        open_scene(s, Kind::Everywhere(Tab::Files), "re", true)
    }),
    ("r4-recent-files", |s| {
        open_scene(s, Kind::RecentFiles, "", false)
    }),
    ("r4-tool-windows-dark", |s| {
        open_scene(s, Kind::ToolWindows, "", true)
    }),
];

/// A scene with a palette open over the window, with a query.
fn open_scene(s: &mut State, kind: Kind, query: &str, dark: bool) {
    crate::window::set_dark(s, dark);
    let main_window = || {
        let mut context = ContextKeys::new();
        context.add(crate::key_contexts::MAIN_WINDOW);
        (context, None)
    };
    open_with(s, kind, 0.0, main_window);
    if let Some(palette) = &mut s.palettes.open {
        palette.query = TextEdit::new(query);
        if kind == Kind::RecentFiles {
            // The window of the scene has not been in a file yet.
            let paths = ["README.md", "src/main.ts"];
            palette.files = paths.map(File::closed).to_vec();
        }
    }
    refresh(s, true);
}

/// The palette over the window, if one is open.
pub fn overlay(s: &State, cx: &mut Cx<State>) -> Option<El> {
    view::overlay(s, cx)
}

/// Lists of choices, prompts and questions of plugins (`pick-lists`, `dialogs`): the last one asked is shown, whatever
/// was shown before closes.
pub fn pick_lists(s: &mut State, requests: Vec<PickRequest>, tx: &mut Tx) -> bool {
    let Some(request) = requests.into_iter().last() else {
        return false;
    };
    show_request(s, request, tx);
    true
}

/// Opens the palette of what a plugin asks.
pub fn show_request(s: &mut State, request: PickRequest, tx: &mut Tx) {
    let kind = match &request {
        PickRequest::Show { .. } => Kind::PickList,
        PickRequest::Ask { .. } => Kind::Prompt,
        PickRequest::Confirm { .. } => Kind::Confirm,
    };
    // Above its item of the status bar while that is shown, as in `main`; else at the top of the window.
    let above = match &request {
        PickRequest::Show { anchor, .. } => anchor.clone().filter(|item| shows_status(s, item)),
        _ => None,
    };
    let initial = match &request {
        PickRequest::Ask { initial, .. } => initial.clone(),
        _ => String::new(),
    };
    // Another request of a plugin replaces the one that is shown.
    if s.palettes
        .open
        .as_ref()
        .is_some_and(|open| open.request.is_some())
    {
        s.palettes.open = None;
    }
    let context = place_keys(s, tx);
    let focus = || (context, tx.focused().map(str::to_owned));
    open_with(s, kind, tx.clock(), focus);
    if let (Some(palette), Some(project)) = (s.palettes.open.as_mut(), s.project.as_ref()) {
        palette.request = Some(request);
        palette.above = above;
        // Selected, as `dialogs.ask-text` says: what is typed takes its place.
        let all = initial.len();
        palette.query = TextEdit::new(initial);
        palette.query.set_selection(0, all);
        pick_lists::ask(palette, project, &s.bell);
    }
    refresh(s, true);
    tx.animated();
}

pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    let (keymap, registry) = match &s.palettes.follow {
        Some(follow) => (!follow.keymap.drain().is_empty(), follow.registry.drain()),
        None => (false, Vec::new()),
    };
    if keymap && let (Some(project), Some(keys)) = (&s.project, &mut s.palettes.keys) {
        keys.replace(project.keymap.keymap());
        changed |= s.palettes.open.is_some();
    }
    let commands_changed = registry.iter().any(concerns_actions);
    if (keymap || commands_changed) && s.palettes.open.is_some() {
        refresh(s, false);
        changed = true;
    }
    // A chord that waited long enough.
    changed |= late_chord(s, now, tx);
    changed |= search::poll(s, now, tx);
    changed |= slash::poll(s);
    changed |= extras::poll(s, tx);
    changed |= poll_requests(s, tx);
    let palette = s.palettes.open.as_mut();
    if palette.is_some_and(|palette| palette.locations.poll()) {
        refresh(s, true);
        changed = true;
    }
    // The highlighted row of a list that came at once is in sight, wherever it is.
    if let Some(palette) = s.palettes.open.as_mut()
        && std::mem::take(&mut palette.reveal)
        && let Some(selected) = palette.selected
    {
        tx.scroll_into_view(view::row_key(selected));
    }
    changed
}

/// The answer of the plugin of a list, and what goes with its plugin.
fn poll_requests(s: &mut State, tx: &mut Tx) -> bool {
    let Some(palette) = s.palettes.open.as_mut() else {
        return false;
    };
    let answer = palette
        .answered
        .as_ref()
        .and_then(|answered| answered.try_recv().ok());
    if let Some(answer) = answer {
        palette.items = Some(answer);
        palette.answered = None;
        refresh(s, true);
        return true;
    }
    let gone = match (&s.palettes.open, &s.project) {
        (Some(palette), Some(project)) => {
            let item_gone = palette
                .above
                .as_deref()
                .is_some_and(|item| !shows_status(s, item));
            item_gone || !pick_lists::still_there(palette, project)
        }
        _ => false,
    };
    if gone {
        close(s, tx);
    }
    gone
}

/// Whether the status bar shows an item of a plugin.
fn shows_status(s: &State, item: &str) -> bool {
    s.shell.status.items.iter().any(|shown| shown.id == item)
}

fn concerns_actions(change: &Change) -> bool {
    match change {
        Change::Added { point, .. } | Change::Removed { point, .. } => {
            *point == ExtensionPoint::Commands || *point == ExtensionPoint::ToolWindows
        }
        Change::PluginRegistered(_) | Change::PluginUnregistered(_) => false,
    }
}

/// The first to see a key that the focused element did not take: the keymap of the core.
pub fn on_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    // The field of a palette asked the keymap already (`field_key`).
    if s.palettes.open.is_some() && tx.text_focused() {
        return false;
    }
    let context = place_keys(s, tx);
    keymap_key(s, event, &context, tx)
}

/// The keys of the place with the focus, as the conditions of commands and bindings read them: the ones the shell knows
/// — the main window, the tool window with its content, its selected element and its tab (R2), or the editor and the
/// language of its document (R3) — and the key contexts Rune resolves around the focused element (`El::key_context`,
/// `El::key_context_kv`), such as a control of a native view.
pub fn place_keys(s: &State, tx: &Tx) -> ContextKeys {
    let mut keys = crate::shell::context_keys(s);
    keys::add_context(&mut keys, &tx.active_key_context());
    keys
}

/// Runs what the keymap binds the key to where the focus is (`context`).
fn keymap_key(s: &mut State, event: &KeyEvent, context: &ContextKeys, tx: &mut Tx) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let interval = double_tap_interval(project);
    let now = tx.clock();
    let Some(keys) = s.palettes.keys.as_mut() else {
        return false;
    };
    let matched = keys.press(event, tx, context, now, interval);
    if let Some(until) = keys.waits_until() {
        tx.wake_at(until);
    }
    for (command, context) in matched.run {
        run_bound(s, &command, &context, tx);
    }
    matched.taken
}

/// The modifier that is held after a tap of it: the key that is pressed now goes with the pair, which is no double tap
/// any more (E12, docs/decisions/0179).
pub fn modifier_of_the_pair(s: &mut State) -> Option<double_tap::Modifier> {
    let interval = double_tap_interval(s.project.as_ref()?);
    s.palettes.keys.as_mut()?.modifier_of_the_pair(interval)
}

/// A button of the pointer went down somewhere in the window: two taps of a modifier around it are no double tap, such
/// as two presses with Shift that extend a selection (NAV-6).
///
/// A button at the side of the mouse runs what the keymap binds it to where the focus is (U46).
pub fn pressed(s: &mut State, button: PointerButton, tx: &mut Tx) {
    let Some(project) = &s.project else {
        return;
    };
    let interval = double_tap_interval(project);
    let Some(keys) = s.palettes.keys.as_mut() else {
        return;
    };
    keys.interrupt(tx.clock(), interval);
    if let Some(did) = keys::side_button(button, tx.mods()) {
        let context = place_keys(s, tx);
        if let Some(command) = of_the_mouse(s, &did, &context) {
            run_bound(s, &command, &context, tx);
        }
    }
}

/// The command the keymap binds to what the mouse did.
pub(crate) fn of_the_mouse(s: &State, did: &Keystroke, context: &ContextKeys) -> Option<String> {
    let bindings = s.palettes.bindings()?;
    bindings.of_the_mouse(did, context).map(str::to_owned)
}

/// The setting of the double tap in the project of the window, in seconds.
pub(crate) fn double_tap_in_seconds(s: &State) -> f64 {
    let default = webcyclone_core::DOUBLE_TAP_INTERVAL_DEFAULT.into();
    let default = webcyclone_core::double_tap_interval(&default).as_secs_f64();
    s.project.as_ref().map_or(default, double_tap_interval)
}

/// The setting of the double tap, in seconds.
fn double_tap_interval(project: &Project) -> f64 {
    let value = project
        .settings
        .get(webcyclone_core::DOUBLE_TAP_INTERVAL_SETTING.to_owned());
    // Before the plugin `ui` is registered there is no setting.
    let value = value.unwrap_or_else(|_| webcyclone_core::DOUBLE_TAP_INTERVAL_DEFAULT.into());
    webcyclone_core::double_tap_interval(&value).as_secs_f64()
}

/// `run` with the keys of another window: a chord that is typed waits by the clock of its window (U25).
pub(crate) fn with_keys<T>(
    s: &mut State,
    keys: &mut Option<Bindings>,
    run: impl FnOnce(&mut State) -> T,
) -> T {
    let keymap = s.project.as_ref().map(|project| project.keymap.keymap());
    if let Some(keymap) = keymap {
        let known = keys.get_or_insert_with(|| Bindings::new(keymap.clone()));
        if !std::sync::Arc::ptr_eq(known.keymap(), &keymap) {
            known.replace(keymap);
        }
    }
    std::mem::swap(&mut s.palettes.keys, keys);
    let result = run(s);
    std::mem::swap(&mut s.palettes.keys, keys);
    result
}

/// Runs what a chord that waited long enough at `now` is bound to.
pub(crate) fn late_chord(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let keys = s.palettes.keys.as_mut();
    let late = keys.and_then(|keys| keys.time_passed(now));
    let is_late = late.is_some();
    if let Some((command, context)) = late {
        run_bound(s, &command, &context, tx);
    }
    if let Some(until) = s.palettes.keys.as_ref().and_then(Bindings::waits_until) {
        tx.wake_at(until);
    }
    is_late
}

/// Whether the window does the command itself on the main thread, in the keystroke that runs it: what is typed after
/// the keys of a palette is its query (`main`: `crates/ui/src/commands/main_thread.rs`). The commands of the plugin `app`
/// are all the window's (`crate::projects`).
pub fn is_window_command(command: &str) -> bool {
    (command.starts_with("ui.") && command != plugin::SELECT_THEME)
        || command.starts_with("app.")
        || navigation::is_window_command(command)
        || crate::editor::bookmarks::plugin::is_window_command(command)
        || crate::editor::test_runs::plugin::is_window_command(command)
        || crate::editor::runs::plugin::is_window_command(command)
        || crate::editor::services::plugin::is_window_command(command)
        || crate::editor::debugger::plugin::is_window_command(command)
        || command == crate::editor::plugin::GO_TO_LINE
        // It is about the text that is selected in the keystroke (U47).
        || command == crate::scratches::NEW
        // Their question is about the text of the keystroke (S1).
        || crate::editor::language::COMMANDS.iter().any(|(id, _)| *id == command)
        // They change the text between the letters that are typed.
        || crate::editor::parts::is_command(command)
}

/// Runs a command for the person where the focus was (`context`): a command of the window here and now, through the
/// runner of commands with the check of its condition; any other one in the background.
pub fn run_bound(s: &mut State, command: &str, context: &ContextKeys, tx: &mut Tx) {
    // Pressed in the window of a tool window (U25): the window of the project does its commands.
    if is_window_command(command) && crate::shell::away::passes_on(s, command, context, tx) {
        return;
    }
    crate::view_modes::assistant::ran(s, command, tx);
    let Some(project) = &s.project else {
        return;
    };
    let runner = project.runner.clone();
    if is_window_command(command) {
        runner.run_here(command, context, |args| {
            crate::window::run_command(s, command, args, tx)
        });
    } else {
        runner.run(command, context);
    }
}

/// The commands of the plugin `ui` that the palettes do.
pub fn run(s: &mut State, command: &str, args: Vec<Argument>, tx: &mut Tx) -> Done {
    let kind = match command {
        plugin::FIND_ACTION => Kind::FindAction,
        plugin::SEARCH_EVERYWHERE => Kind::Everywhere(Tab::All),
        plugin::GO_TO_CLASS => Kind::Everywhere(Tab::Classes),
        plugin::GO_TO_FILE => Kind::Everywhere(Tab::Files),
        plugin::GO_TO_SYMBOL => Kind::Everywhere(Tab::Symbols),
        plugin::GO_TO_TEXT => Kind::Everywhere(Tab::Text),
        plugin::MORE_TOOL_WINDOWS => Kind::ToolWindows,
        _ => return text_options::run(s, command).unwrap_or(Done::NotMine(args)),
    };
    if let Kind::Everywhere(tab) = kind
        && extras::again(s, tab)
    {
        return Done::Did(Ok(()));
    }
    open_palette(s, kind, tx);
    Done::Did(Ok(()))
}

/// Opens a palette, or switches the one that is open: the same palette stays as it is, another tab of Search
/// Everywhere keeps the query, another palette starts empty. The focus and the context are the ones before the first
/// palette.
pub fn open_palette(s: &mut State, kind: Kind, tx: &mut Tx) {
    let context = place_keys(s, tx);
    let focus = || (context, tx.focused().map(str::to_owned));
    if open_with(s, kind, tx.clock(), focus) {
        // Opened by a plugin, not by the person: it springs all the same.
        tx.animated();
    }
}

/// Whether a palette of this kind is open.
pub fn is_open(s: &State, kind: Kind) -> bool {
    let open = s.palettes.open.as_ref();
    open.is_some_and(|palette| palette.kind == kind && palette.request.is_none())
}

/// Opens Recent Files or the Switcher with their files.
pub fn open_files(s: &mut State, kind: Kind, files: Vec<File>, tx: &mut Tx) {
    open_palette(s, kind, tx);
    if let Some(palette) = &mut s.palettes.open {
        palette.files = files;
    }
    refresh(s, true);
}

/// Opens Recent Locations with the places, the last one last: their code is read in the background.
pub fn open_locations(s: &mut State, spots: Vec<Spot>, tx: &mut Tx) {
    open_palette(s, Kind::RecentLocations, tx);
    if let (Some(palette), Some(project)) = (&mut s.palettes.open, &s.project) {
        palette.locations = locations::Locations::read(spots, project, &s.bell);
    }
    refresh(s, true);
}

/// Show Edited Only of Recent Files and of Recent Locations: on or off.
pub fn show_edited_only(s: &mut State, on: bool) {
    if let Some(palette) = &mut s.palettes.open {
        palette.edited_only = on;
        refresh(s, true);
    }
}

/// Whether Recent Files or Recent Locations is open and shows only what the person changed.
pub fn shows_edited_only(s: &State) -> bool {
    let open = s.palettes.open.as_ref();
    open.is_some_and(|palette| palette.edited_only)
}

/// Opens File Structure with what is known of the document.
pub fn open_structure(s: &mut State, structure: FileStructure, tx: &mut Tx) {
    open_palette(s, Kind::FileStructure, tx);
    if let Some(palette) = &mut s.palettes.open {
        palette.structure = structure;
    }
    refresh(s, true);
}

/// Opens Select In for the document in front, if there is one.
pub fn open_select_in(s: &mut State, document: Option<String>, tx: &mut Tx) {
    open_palette(s, Kind::SelectIn, tx);
    if let Some(palette) = &mut s.palettes.open {
        palette.document = document;
    }
    refresh(s, true);
}

/// Closed files that are gone from the disk leave Recent Files and Search Everywhere; the highlighted one stays, if it is
/// not one of them. Whether the palette changed.
pub fn forget_files(s: &mut State, gone: &[String]) -> bool {
    let Some(palette) = s.palettes.open.as_mut() else {
        return false;
    };
    if !matches!(palette.kind, Kind::RecentFiles | Kind::Everywhere(_)) {
        return false;
    }
    palette.files.retain(|file| !gone.contains(&file.path));
    refresh(s, false);
    true
}

/// [`open_palette`] with the focus of the window given by `focus`; whether a palette came.
fn open_with(
    s: &mut State,
    kind: Kind,
    now: f64,
    focus: impl FnOnce() -> (ContextKeys, Option<String>),
) -> bool {
    if let Some(open) = &mut s.palettes.open {
        match (open.kind, kind) {
            (old, new) if old == new && open.request.is_none() => return false,
            (Kind::Everywhere(_), Kind::Everywhere(tab)) => {
                open.kind = kind;
                open.selected = None;
                search::select_tab(open, tab);
                refresh(s, true);
                return false;
            }
            _ => {}
        }
    }
    let (context, return_to) = match s.palettes.open.take() {
        Some(old) => (old.context, old.return_to),
        None => focus(),
    };
    let files = match kind {
        Kind::Everywhere(_) => crate::editor::history::recent_files(&mut s.editor),
        _ => Vec::new(),
    };
    s.palettes.open = Some(Palette {
        kind,
        query: TextEdit::new(""),
        rows: Vec::new(),
        selected: None,
        note: None,
        context,
        return_to,
        live: None,
        opened_at: now,
        refusal: None,
        request: None,
        above: None,
        items: None,
        answered: None,
        files,
        side: side::Side::default(),
        locations: locations::Locations::default(),
        edited_only: false,
        with_outside: false,
        groups: groups::Shown::default(),
        switcher: Switcher::default(),
        structure: FileStructure::default(),
        document: None,
        is_debugged: false,
        version: 0,
        reveal: false,
    });
    refresh(s, true);
    true
}

/// Closes the palette; the focus goes back where it was.
pub fn close(s: &mut State, tx: &mut Tx) {
    let Some(palette) = s.palettes.open.take() else {
        return;
    };
    if let Some(key) = palette.return_to {
        tx.return_focus(key, false);
    }
    tx.animated();
}

/// The rows of the palette for its query anew. `fresh`: the query changed, so the first row that can be chosen is
/// highlighted; else the same row as before stays highlighted.
pub fn refresh(s: &mut State, fresh: bool) {
    let known = actions::Known::of(s);
    let Some(project) = s.project.as_ref() else {
        return;
    };
    let Some(palette) = s.palettes.open.as_mut() else {
        return;
    };
    let kept = palette
        .selected
        .and_then(|index| palette.rows.get(index))
        .map(Row::identity);
    if fresh {
        palette.refusal = None;
    }
    let query = palette.query.text.clone();
    let bell = &s.bell;
    // The row to highlight, for a list that has one of its own.
    let mut wanted = None;
    let rows = match palette.kind {
        Kind::FindAction => actions::rows(&query, project, &palette.context, &known),
        Kind::Everywhere(tab) => {
            // `/` asks for a group of commands, and nothing else is looked for.
            let commands = (tab == Tab::All)
                .then(|| slash::rows(&query, project, &palette.context))
                .flatten();
            match commands {
                Some(rows) => {
                    palette.live = None;
                    rows
                }
                None => {
                    let filter = &s.palettes.filter;
                    if fresh {
                        palette.groups = groups::Shown::default();
                        let options = match tab {
                            Tab::Text => s.palettes.text.options(),
                            _ => text_options::plain(),
                        };
                        search::start(palette, project, bell, tab, &query, &options, filter);
                    }
                    search::rows(palette, project, tab, &query, filter, &known)
                }
            }
        }
        Kind::RecentFiles => {
            let rows = recent::rows(&palette.files, &query, palette.edited_only);
            let windows = tool_windows(&query, project);
            palette.side.put(windows, !rows.is_empty(), fresh);
            rows
        }
        Kind::Switcher => recent::rows(&palette.files, &query, false),
        Kind::RecentLocations => palette.locations.rows(&query, palette.edited_only),
        Kind::FileStructure => {
            let (rows, highlighted) = navigation::file_structure::rows(&palette.structure, &query);
            wanted = highlighted;
            rows
        }
        Kind::ToolWindows => tool_windows(&query, project),
        Kind::SelectIn => select_in::rows(palette.document.as_deref(), &query, project),
        Kind::RunAnything => {
            let known = &s.editor.parts.runs.anything;
            anything::rows(&query, &project.runs.runs.lock().list, known)
        }
        Kind::PickList | Kind::Prompt | Kind::Confirm => pick_lists::rows(palette, project, &query),
    };
    let palette = s.palettes.open.as_mut().expect("the palette");
    palette.rows = rows;
    palette.version += 1;
    palette.reveal = fresh;
    let first = palette.rows.iter().position(|row| row.available);
    palette.selected = match (fresh, kept) {
        (false, Some(kept)) => palette
            .rows
            .iter()
            .position(|row| row.identity() == kept)
            .or(first),
        _ => match palette.kind {
            Kind::FileStructure => wanted,
            // With a query, the best match that is not pinned.
            Kind::PickList if !palette.query.text.trim().is_empty() => {
                let pinned = palette
                    .rows
                    .iter()
                    .take_while(|row| row.group.is_none())
                    .count();
                let pinned = match &palette.items {
                    Some(Ok(items)) => items.iter().filter(|item| item.pinned).count().min(pinned),
                    _ => 0,
                };
                (pinned < palette.rows.len()).then_some(pinned).or(first)
            }
            _ => first,
        },
    };
    palette.note = note(palette, project);
}

/// What the palette says when there is nothing to show, or on top of it.
fn note(palette: &Palette, project: &Project) -> Option<String> {
    if let Some(refusal) = &palette.refusal {
        return Some(refusal.clone());
    }
    match palette.kind {
        Kind::Everywhere(tab) => search::note(palette, project, tab),
        Kind::PickList | Kind::Prompt | Kind::Confirm => pick_lists::note(palette, project),
        _ if !palette.rows.is_empty() => None,
        Kind::FindAction => Some(rust_i18n::t!("find_action.nothing").into_owned()),
        Kind::RecentFiles if palette.files.is_empty() => {
            Some(rust_i18n::t!("recent_files.none").into_owned())
        }
        Kind::RecentFiles
            if palette.edited_only && !palette.files.iter().any(|it| it.is_edited) =>
        {
            Some(rust_i18n::t!("recent_files.none_edited").into_owned())
        }
        Kind::RecentLocations => Some(
            match (
                palette.locations.is_reading(),
                palette.locations.has_any(palette.edited_only),
            ) {
                (true, _) => rust_i18n::t!("recent_locations.reading"),
                (false, true) => rust_i18n::t!("recent_locations.nothing"),
                (false, false) if palette.edited_only => {
                    rust_i18n::t!("recent_locations.none_edited")
                }
                (false, false) => rust_i18n::t!("recent_locations.none"),
            }
            .into_owned(),
        ),
        Kind::Switcher if palette.files.is_empty() => {
            Some(rust_i18n::t!("recent_files.no_open_files").into_owned())
        }
        Kind::RecentFiles | Kind::Switcher => {
            Some(rust_i18n::t!("recent_files.nothing").into_owned())
        }
        Kind::FileStructure => {
            navigation::file_structure::note(&palette.structure, &palette.query.text)
        }
        Kind::ToolWindows => Some(rust_i18n::t!("tool_window_list.nothing").into_owned()),
        Kind::RunAnything => Some(rust_i18n::t!("editor.runs.anything.nothing").into_owned()),
        Kind::SelectIn => Some(
            match palette.document {
                Some(_) => rust_i18n::t!("select_in.nothing"),
                None => rust_i18n::t!("select_in.no_document"),
            }
            .into_owned(),
        ),
    }
}

/// The actions that match a query, the best match first: the list of Find Action and the one of the tab of Search
/// Everywhere.
pub fn find_actions(query: &str, project: &Project, context: &ContextKeys) -> Vec<Row> {
    let keymap = project.keymap.keymap();
    let actions = project.runner.catalog().actions(context, "en");
    let mut found: Vec<_> = actions
        .into_iter()
        .filter_map(|action| Some((fuzzy_score(query, &action.title)?, action)))
        .collect();
    found.sort_by(|(score, action), (other_score, other)| {
        other_score
            .cmp(score)
            .then_with(|| action.title.cmp(&other.title))
            .then_with(|| action.id.cmp(&other.id))
    });
    let rows = found.into_iter().map(|(_, action)| Row {
        matches: matched(query, &action.title),
        keys: keymap.shortcuts(&action.id).first().map(keys::label),
        label: action.title,
        detail: None,
        available: action.is_available,
        group: None,
        target: Target::Action(action.id),
        decor: Decor::default(),
    });
    rows.collect()
}

/// More Tool Windows (UI-19): every tool window in the order of the columns — left, bottom, right —, with its keys.
fn tool_windows(query: &str, project: &Project) -> Vec<Row> {
    let keymap = project.keymap.keymap();
    let mut windows = project.registry.all::<ToolWindow>();
    let column = |dock: &Dock| match dock {
        Dock::Left => 0,
        Dock::Bottom => 1,
        Dock::Right => 2,
    };
    windows.sort_by_key(|entry| column(&entry.value.location));
    let query = query.trim();
    let rows = windows.into_iter().filter_map(|entry| {
        let title = project
            .registry
            .text(entry.plugin.as_str(), &entry.value.title_key, "en");
        if !query.is_empty() && fuzzy_score(query, &title).is_none() {
            return None;
        }
        let icon = entry.value.icon.as_ref();
        let icon =
            icon.map(|icon| icons::of_plugin(&project.registry, entry.plugin.as_str(), icon));
        Some(Row {
            matches: matched(query, &title),
            keys: keymap
                .shortcuts(&entry.value.toggle_command)
                .first()
                .map(keys::label),
            detail: whose::beside(&project.registry, entry.plugin.as_str(), &title),
            label: title,
            available: true,
            group: None,
            target: Target::ToolWindow(entry.value.id.clone()),
            decor: Decor {
                icon,
                ..Decor::default()
            },
        })
    });
    rows.collect()
}

/// Whether a word starts at this character: `T` of `closeTab`, `m` of `my-menu`.
fn starts_word(characters: &[(usize, char)], index: usize) -> bool {
    match index.checked_sub(1).map(|before| characters[before].1) {
        None => true,
        Some(before) if !before.is_alphanumeric() => true,
        Some(before) => before.is_lowercase() && characters[index].1.is_uppercase(),
    }
}

/// Where the words of a query are in a text, as `fuzzy_score` finds them: each character of each word after the
/// previous one, in any case, at the start of a word when there is one there. For the characters of a row that stand
/// out.
pub fn matched(query: &str, text: &str) -> Vec<Range<usize>> {
    let characters: Vec<(usize, char)> = text.char_indices().collect();
    let lower = |character: char| character.to_lowercase().next().unwrap_or(character);
    let starts_word = |index: usize| starts_word(&characters, index);
    let mut taken = vec![false; characters.len()];
    for word in query.split_whitespace() {
        // The whole word side by side, at the start of a word if it is there so: `Tool` of `Jump to Last Tool Window`.
        let wanted: Vec<char> = word.chars().map(lower).collect();
        let fits_at = |at: usize| {
            at + wanted.len() <= characters.len()
                && wanted.iter().enumerate().all(|(offset, character)| {
                    !taken[at + offset] && lower(characters[at + offset].1) == *character
                })
        };
        let side_by_side = (0..characters.len())
            .filter(|&at| fits_at(at))
            .find(|&at| starts_word(at))
            .or_else(|| (0..characters.len()).find(|&at| fits_at(at)));
        if let Some(at) = side_by_side {
            taken[at..at + wanted.len()].fill(true);
            continue;
        }
        let mut from = 0;
        for wanted in word.chars().map(lower) {
            let fits = |index: &usize| !taken[*index] && lower(characters[*index].1) == wanted;
            let found = (from..characters.len())
                .filter(fits)
                .find(|&index| starts_word(index))
                .or_else(|| (from..characters.len()).find(fits));
            let Some(found) = found else {
                break;
            };
            taken[found] = true;
            from = found + 1;
        }
    }
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for (index, (at, character)) in characters.iter().enumerate() {
        if !taken[index] {
            continue;
        }
        let end = at + character.len_utf8();
        match ranges.last_mut() {
            Some(last) if last.end == *at => last.end = end,
            _ => ranges.push(*at..end),
        }
    }
    ranges
}

/// The query changed.
fn query_changed(s: &mut State, _tx: &mut Tx) {
    refresh(s, true);
}

/// A key in the field of the palette, before the field: the keymap first, as it is stronger than the palette in
/// `main` (with no key of the context there), then the keys of the list.
fn field_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let mut context = ContextKeys::default();
    if text_options::is_shown(s) {
        context.add(text_options::CONTEXT);
    }
    if is_open(s, Kind::FileStructure) {
        context.add(navigation::file_structure::CONTEXT);
    }
    if keymap_key(s, event, &context, tx) {
        return true;
    }
    let is_alone = event.mods.alt && !(event.mods.cmd || event.mods.ctrl || event.mods.shift);
    if event.key == Key::Enter && is_alone && actions::give_keys(s, tx) {
        return true;
    }
    let Some(palette) = s.palettes.open.as_mut() else {
        return false;
    };
    let is_plain = event.mods == Mods::NONE;
    if let Some(is_forward) = groups::direction(palette, event) {
        groups::step(palette, is_forward, tx);
        return true;
    }
    match event.key {
        Key::Left | Key::Right if is_plain && palette.kind == Kind::RecentFiles => {
            side::cross(palette, event.key == Key::Left, tx);
        }
        Key::Backspace | Key::Delete if is_plain && palette.can_take_out() => take_out(s, tx),
        Key::Down => move_selection(palette, 1, tx),
        Key::Up => move_selection(palette, -1, tx),
        Key::PageDown => move_selection(palette, 10, tx),
        Key::PageUp => move_selection(palette, -10, tx),
        Key::Tab if matches!(palette.kind, Kind::Everywhere(_)) => {
            let Kind::Everywhere(tab) = palette.kind else {
                return false;
            };
            let tabs = Tab::shown(s.project.as_ref());
            let next = match event.mods.shift {
                true => tab.previous(&tabs),
                false => tab.next(&tabs),
            };
            open_palette(s, Kind::Everywhere(next), tx);
        }
        Key::Enter if palette.kind == Kind::Prompt => {
            if let Some(Err(error)) = pick_lists::answer(s)
                && let Some(project) = &s.project
            {
                project.messages.command_refused(error);
            }
            close(s, tx);
        }
        Key::Enter => {
            palette.is_debugged = event.mods.shift;
            choose_selected(s, tx);
        }
        _ => return false,
    }
    true
}

/// A key of a palette without a field, such as a question: the arrows and Enter.
fn list_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(palette) = s.palettes.open.as_mut() else {
        return false;
    };
    match event.key {
        Key::Down | Key::Tab => move_selection(palette, 1, tx),
        Key::Up => move_selection(palette, -1, tx),
        Key::Enter => choose_selected(s, tx),
        _ => return false,
    }
    true
}

/// Moves the highlight by `by` rows that can be chosen, around the ends for one row.
pub(crate) fn move_selection(palette: &mut Palette, by: isize, tx: &mut Tx) {
    if side::step(&mut palette.side, by, tx) {
        return;
    }
    let available: Vec<usize> = (0..palette.rows.len())
        .filter(|&index| palette.rows[index].available)
        .collect();
    if available.is_empty() {
        return;
    }
    let at = palette
        .selected
        .and_then(|selected| available.iter().position(|&index| index == selected));
    let count = available.len() as isize;
    let next = match at {
        None => 0,
        Some(at) if by.abs() == 1 => (at as isize + by).rem_euclid(count),
        Some(at) => (at as isize + by).clamp(0, count - 1),
    };
    let index = available[next as usize];
    palette.selected = Some(index);
    tx.scroll_into_view(view::row_key(index));
}

/// The pointer moved over a row: it is the highlighted one, if it can be chosen.
fn pointed_at(s: &mut State, index: usize) {
    if let Some(palette) = &mut s.palettes.open
        && palette.rows.get(index).is_some_and(|row| row.available)
    {
        palette.selected = Some(index);
        palette.side.selected = None;
    }
}

/// Backspace and Delete without a query: the highlighted file or place is taken out of the list and of the history. An
/// open file stays open.
fn take_out(s: &mut State, tx: &mut Tx) {
    let Some(palette) = s.palettes.open.as_mut() else {
        return;
    };
    let Some(index) = palette.selected else {
        return;
    };
    let mut history = s.editor.history.borrow_mut();
    match palette.rows.get(index).map(|row| &row.target) {
        Some(Target::Recent(file)) => {
            history.remove_recent(&file.path);
            let path = file.path.clone();
            palette.files.retain(|file| file.path != path);
        }
        Some(Target::Place(place)) => {
            history.remove_spot(place);
            let place = place.clone();
            palette.locations.remove(&place);
        }
        _ => return,
    }
    drop(history);
    refresh(s, false);
    // The next row is highlighted, or the last one.
    if let Some(palette) = s.palettes.open.as_mut()
        && let Some(last) = palette.rows.len().checked_sub(1)
    {
        palette.selected = Some(index.min(last));
        tx.scroll_into_view(view::row_key(index.min(last)));
    }
}

/// Enter: the highlighted row.
fn choose_selected(s: &mut State, tx: &mut Tx) {
    let Some(palette) = s.palettes.open.as_ref() else {
        return;
    };
    match (palette.side.selected, palette.selected) {
        (Some(window), _) => side::choose(s, window, tx),
        (None, Some(index)) => choose(s, index, tx),
        (None, None) => {}
    }
}

/// Opens what a row stands for; the palette closes, unless it could not be started.
pub fn choose(s: &mut State, index: usize, tx: &mut Tx) {
    let Some(palette) = s.palettes.open.as_ref() else {
        return;
    };
    let Some(row) = palette.rows.get(index).cloned() else {
        return;
    };
    if !row.available {
        return;
    }
    let context = palette.context.clone();
    match &row.target {
        Target::More(group) => return groups::show_all(s, *group, index, tx),
        Target::Group(group) => return slash::choose_group(s, group),
        Target::Setting(key) => return slash::choose_setting(s, key, tx),
        Target::Page(page) => return settings_window::open_at(s, page.clone(), tx),
        Target::Copy(text) => {
            tx.copy(text.clone());
            return close(s, tx);
        }
        _ => {}
    }
    if matches!(
        palette.kind,
        Kind::PickList | Kind::Confirm | Kind::RunAnything
    ) {
        let Some(project) = &s.project else {
            return;
        };
        match &row.target {
            // A person chose the item (docs/decisions/0084); the runner tells what went wrong.
            Target::Found(SearchTarget::Command(command)) => {
                let (command, arguments) = match palette.kind {
                    Kind::RunAnything => anything::command_of(command, palette.is_debugged),
                    _ => pick_lists::command_of(command),
                };
                if let Err(error) = project.runner.execute_by_person(command, arguments) {
                    project.messages.command_refused(error);
                }
            }
            Target::Confirm => pick_lists::confirm(palette, project),
            _ => {}
        }
        close(s, tx);
        return;
    }
    let action = match &row.target {
        Target::Action(id) => Some(id.clone()),
        Target::Found(target) => open::action_of(target).map(str::to_owned),
        Target::Recent(_)
        | Target::Place(_)
        | Target::ToolWindow(_)
        | Target::SelectIn(_)
        | Target::Confirm
        | Target::Cancel
        | Target::More(_)
        | Target::Copy(_)
        | Target::Group(_)
        | Target::Setting(_)
        | Target::Page(_) => None,
    };
    if let Some(action) = action {
        if matches!(row.target, Target::Action(_)) {
            actions::remember(s, &action);
        }
        // What it turned is seen in the list, which stays.
        if row.decor.is_on.is_some() {
            run_bound(s, &action, &context, tx);
            return;
        }
        // Where the focus was, the action runs; a palette it opens gives the focus back there too.
        let closed = s.palettes.open.take();
        run_bound(s, &action, &context, tx);
        let return_to = closed.and_then(|closed| closed.return_to);
        match s.palettes.open.as_mut() {
            Some(opened) => {
                opened.context = context;
                opened.return_to = return_to;
            }
            None => {
                if let Some(key) = return_to {
                    tx.return_focus(key, false);
                }
            }
        }
        tx.animated();
        return;
    }
    open_target(s, &row.target, tx);
}

/// Opens what a row stands for and closes the palette, which says why when it could not be started.
fn open_target(s: &mut State, target: &Target, tx: &mut Tx) {
    let Some(project) = &s.project else {
        return;
    };
    let opened: Result<(), ApiError> = match target {
        Target::Found(target) => open::open_result(target, &project.runner),
        Target::Recent(file) => open::open_file(&project.runner, &file.path, file.place),
        Target::Place(place) => open::open_file(&project.runner, &place.path, Some(place.position)),
        Target::ToolWindow(id) => project.host.tool_windows.show(id.clone(), true),
        Target::SelectIn(place) => {
            let palette = s.palettes.open.as_ref();
            match palette.and_then(|palette| palette.document.as_ref()) {
                Some(path) => select_in::select(*place, path, project),
                None => Ok(()),
            }
        }
        // Done by `choose`.
        Target::Action(_)
        | Target::Confirm
        | Target::Cancel
        | Target::More(_)
        | Target::Copy(_)
        | Target::Group(_)
        | Target::Setting(_)
        | Target::Page(_) => Ok(()),
    };
    match opened {
        Ok(()) => close(s, tx),
        Err(error) => {
            let reason = rust_i18n::t!("palettes.refused", reason = error.message).into_owned();
            if let Some(palette) = s.palettes.open.as_mut() {
                palette.refusal = Some(reason.clone());
                palette.note = Some(reason);
            }
        }
    }
}

/// For the tests and the scenes: the labels of the rows of the palette that is open.
pub fn labels(s: &State) -> Vec<String> {
    let rows = s.palettes.open.iter().flat_map(|palette| &palette.rows);
    rows.map(|row| row.label.clone()).collect()
}

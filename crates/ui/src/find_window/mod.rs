//! What the tool window Find shows (N6, N9, NAV-3, UI-21, docs/decisions/0033, 0145, 0182): the places that Find Usages
//! and Find in Files found, by files, each search in a tab of its own. The window is a tree of the plugin `editor`
//! ([`crate::editor::language::windows`]): its nodes are made in [`service`], on the threads of the core, out of
//! [`searches`]. Here is what the window of the project does with them: the commands, the searches in files that go on,
//! the tabs in the title of the tool window ([`view`]) and their lists ([`menu`]), and the replacement of what was found
//! ([`replace`]).

pub mod dialog;
mod facts;
pub mod found;
mod groups;
mod in_file;
pub mod menu;
pub mod options;
pub mod replace;
pub mod searches;
mod service;
pub mod shows;
pub mod tree;
pub(crate) mod usages;
pub mod view;

use std::sync::Arc;

use rune::Tx;
use rust_i18n::t;
use webcyclone_core::api::{
    errors::ApiError,
    icons::{ActionIcon, Icon},
    languages::Location,
    manifest::Contribution,
    menus::{Menu, MenuItem},
    text::{Position, Range},
    tool_windows::WindowAction,
};

pub use found::{Found, Place, Progress, What};
pub use service::Service;

use crate::{
    bell::{Inbox, answer_of},
    code_preview::beside,
    editor::{
        bookmarks,
        language::{
            tools,
            windows::{FIND_WINDOW, PROBLEMS_WINDOW, open_arguments},
        },
        plugin::OPEN_FILE,
        refactor::asked,
        test_runs, todo,
    },
    find_in_files::{
        self,
        live::{self, Asked, Live},
        within::Plan,
    },
    key_contexts,
    shell::{self, Focus},
    window::State,
};
use options::Options;
use searches::{Replacement, Searches};
use shows::{Shows, Switch};

#[cfg(test)]
pub(crate) mod tests;

/// So many lines the tool window has of a search in files at most.
pub const LIMIT: u32 = 10_000;

/// Makes the search of the tab again.
pub const RERUN: &str = "editor.find-rerun";
/// Opens what the search of the tab was asked with, to ask it otherwise.
pub const SETTINGS: &str = "editor.find-settings";
pub const PIN_TAB: &str = "editor.find-pin-tab";
pub const CLOSE_TAB: &str = "editor.find-close-tab";
pub const CLOSE_OTHERS: &str = "editor.find-close-other-tabs";
pub const SHOW_TABS: &str = "editor.find-show-tabs";
/// The names whose usages were looked for before, to look again.
pub const RECENT: &str = "editor.recent-find-usages";
/// Nothing is done with the places of the selected row, or something is again (N33); the row goes from the list.
pub const EXCLUDE: &str = "editor.find-exclude";
pub const INCLUDE: &str = "editor.find-include";
pub const REMOVE: &str = "editor.find-remove";
/// The selected place in the editor, as Enter does it, and in the split at the right.
pub const OPEN_SOURCE: &str = "editor.find-open-source";
pub const OPEN_AT_RIGHT: &str = "editor.find-open-at-right";
pub const EXPAND_ALL: &str = "editor.find-expand-all";
/// The menu of what the places are grouped by and of which of them are there (N32).
pub const VIEW_OPTIONS: &str = "editor.find-view-options";
/// The matches of a search of Replace in Files are replaced: all that are not excluded, or the ones of the selected row.
pub const REPLACE_ALL: &str = "editor.find-replace-all";
pub const REPLACE_SELECTED: &str = "editor.find-replace-selected";
/// Asks what Find Usages looks for, and looks; the usages in the file in front, in its text (N32).
pub const USAGES_SETTINGS: &str = "editor.find-usages-settings";
pub const USAGES_IN_FILE: &str = "editor.find-usages-in-file";
/// Goes through the last list of places, wherever the focus is.
pub const NEXT_OCCURRENCE: &str = "editor.next-occurrence";
pub const PREVIOUS_OCCURRENCE: &str = "editor.previous-occurrence";

/// The window of the plugin of the terminal and its commands for the frames of a stack trace.
const TERMINAL_WINDOW: &str = "terminal.window";
const NEXT_FRAME: &str = "terminal.next-frame";
const PREVIOUS_FRAME: &str = "terminal.previous-frame";

/// The commands of the tabs work in the window.
const IN_WINDOW: &str = "tool-window == editor.find-results && !refactoring-preview";

/// The code is beside the lists of `code_preview::beside::LISTS`.
const BESIDE_A_LIST: &str = "(tool-window == editor.find-results && !refactoring-preview) || tool-window == \
    editor.problems || tool-window == bookmarks.window || tool-window == todo.window";
/// The editors follow the ones of them that have no Autoscroll to Source of their own.
const FOLLOWED: &str = "(tool-window == editor.find-results && !refactoring-preview) || tool-window == bookmarks.window";

/// The commands with the keys of their titles, and where they work.
const COMMANDS: [(&str, &str, &str); 22] = [
    (RERUN, "editor.find.window_rerun", IN_WINDOW),
    (SETTINGS, "editor.find.window_settings", IN_WINDOW),
    (PIN_TAB, "editor.find.window_pin_tab", IN_WINDOW),
    (CLOSE_TAB, "editor.find.window_close_tab", IN_WINDOW),
    (CLOSE_OTHERS, "editor.find.window_close_others", IN_WINDOW),
    (SHOW_TABS, "editor.find.window_show_tabs", IN_WINDOW),
    (EXCLUDE, "editor.find.window_exclude", IN_WINDOW),
    (INCLUDE, "editor.find.window_include", IN_WINDOW),
    (REMOVE, "editor.find.window_remove", IN_WINDOW),
    (OPEN_SOURCE, "editor.find.window_open_source", IN_WINDOW),
    (OPEN_AT_RIGHT, "editor.find.window_open_at_right", IN_WINDOW),
    (EXPAND_ALL, "editor.find.window_expand_all", IN_WINDOW),
    (VIEW_OPTIONS, "editor.find.window_view_options", IN_WINDOW),
    (REPLACE_ALL, "editor.find.window_replace_all", IN_WINDOW),
    (
        REPLACE_SELECTED,
        "editor.find.window_replace_selected",
        IN_WINDOW,
    ),
    // A list that gets the code beside it (`code_preview::beside::LISTS`) has its window here too.
    (
        beside::SHOW,
        "editor.find.preview_beside_list",
        BESIDE_A_LIST,
    ),
    (beside::AUTOSCROLL, "editor.find.autoscroll", FOLLOWED),
    (
        USAGES_SETTINGS,
        "editor.find.usages_settings",
        key_contexts::EDITOR,
    ),
    (
        USAGES_IN_FILE,
        "editor.find.usages_in_file",
        key_contexts::EDITOR,
    ),
    (
        RECENT,
        "editor.find.recent_usages",
        key_contexts::MAIN_WINDOW,
    ),
    (
        NEXT_OCCURRENCE,
        "editor.find.next_occurrence",
        key_contexts::MAIN_WINDOW,
    ),
    (
        PREVIOUS_OCCURRENCE,
        "editor.find.previous_occurrence",
        key_contexts::MAIN_WINDOW,
    ),
];

/// All the commands of the window, with the keys of their titles and where they work.
pub fn commands() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    let switches = Switch::ALL.into_iter();
    let switches = switches.map(|switch| (switch.command(), switch.title_key(), IN_WINDOW));
    COMMANDS.into_iter().chain(switches)
}

/// How the places are shown, and what Find Usages looks for.
pub fn setting_contributions() -> impl Iterator<Item = Contribution> {
    shows::settings().chain(options::settings())
}

/// The lists of places that Next Occurrence goes through.
const LISTS: [&str; 4] = [
    FIND_WINDOW,
    PROBLEMS_WINDOW,
    bookmarks::plugin::WINDOW,
    todo::plugin::WINDOW,
];

/// The title of a command, for its button and its item.
fn title(command: &str) -> String {
    let title = match command {
        CLOSE_TAB => t!("editor.find.window_close_tab"),
        CLOSE_OTHERS => t!("editor.find.window_close_others"),
        SHOW_TABS => t!("editor.find.window_show_tabs"),
        RECENT => t!("editor.find.recent_usages"),
        _ => return String::new(),
    };
    title.into_owned()
}

/// The buttons of the title of the tool window.
pub fn actions() -> Vec<WindowAction> {
    let buttons = [
        (RERUN, ActionIcon::Refresh),
        (RECENT, ActionIcon::History),
        (SETTINGS, ActionIcon::Settings),
        (EXPAND_ALL, ActionIcon::ExpandAll),
        (crate::plugin::COLLAPSE_ALL, ActionIcon::CollapseAll),
    ];
    let action = |(command, icon): (&str, _)| WindowAction {
        command: command.into(),
        icon: Icon::Action(icon),
    };
    buttons.map(action).into()
}

/// Whether the window shows a refactoring in place of the searches (N17).
pub fn has_a_refactoring(s: &State) -> bool {
    service(s).is_some_and(|shared| shared.find.has_a_refactoring())
}

/// Whether the title of a tool window goes without a button: the ones of the searches and the ones of a refactoring are
/// not there together.
pub fn hides(s: &State, window: &str, command: &str) -> bool {
    if window != FIND_WINDOW || command == crate::plugin::COLLAPSE_ALL {
        return false;
    }
    let is_of_a_refactoring = [asked::DO_REFACTOR, asked::CANCEL_REFACTORING].contains(&command);
    is_of_a_refactoring != has_a_refactoring(s)
}

/// The menu of the right button on a row, by groups.
pub fn menu_items() -> impl Iterator<Item = MenuItem> {
    const GROUPS: [&[&str]; 3] = [
        &[OPEN_SOURCE, OPEN_AT_RIGHT],
        &[EXCLUDE, INCLUDE, REMOVE],
        &[REPLACE_SELECTED],
    ];
    let groups = GROUPS.iter().zip([10, 20, 30]);
    groups.flat_map(|(commands, group)| {
        let commands = commands.iter().zip(0..);
        commands.map(move |(command, order)| MenuItem {
            command: (*command).into(),
            menu: Menu::ToolWindow(FIND_WINDOW.into()),
            group,
            order,
        })
    })
}

/// The number of the tab in front: what the conditions of commands see as `tool-window-tab`.
pub fn front_tab(s: &State) -> Option<String> {
    let shared = service(s).filter(|shared| !shared.find.has_a_refactoring())?;
    let front = shared.find.searches().front()?.id;
    Some(front.to_string())
}

/// The place of the selected row of the tool window, of a file its first one; of a refactoring in place of the searches,
/// the line that it changes.
pub fn selected_place(s: &State) -> Option<Location> {
    let node = s.tool_windows.selected_node(FIND_WINDOW)?;
    let shared = service(s)?;
    match shared.find.has_a_refactoring() {
        true => shared.preview_place(&node),
        false => shared.find.place_of(&node),
    }
}

/// The place of a caret, as a search of usages keeps it.
pub fn caret(path: &str, position: Position) -> Location {
    Location {
        path: path.to_owned(),
        range: Range::new(position, position),
    }
}

/// What the window of the project keeps for the tool window Find.
#[derive(Default)]
pub struct FindWindow {
    /// The searches in files whose lines come to their tabs.
    running: Vec<Running>,
    /// The open list: the menu of a tab, all the tabs, Recent Find Usages.
    pub menu: Option<menu::Open>,
    /// Usages to ask for once their file is open.
    waiting: Option<Waiting>,
    /// The questions about usages on their way.
    asked: Vec<AskedUsages>,
    /// Find Usages Settings (N32).
    pub dialog: Option<dialog::Dialog>,
    /// The question of Find Usages in File.
    in_file: Option<in_file::Question>,
    /// The list of Show Usages at the caret (N5), or its question.
    pub show_usages: Option<crate::show_usages::ShowUsages>,
    /// The list of places that was used last.
    last_list: Option<&'static str>,
    /// The files that the window changes now.
    replacing: Option<replace::Replacing>,
    /// The place that Next Occurrence goes to when the one before it is open: commands that start together end in any
    /// order, and the last place is to be in front.
    next: Option<Location>,
    /// The end of the command that opens a place for Next Occurrence.
    opening: Option<Inbox<()>>,
}

struct Running {
    tab: u64,
    live: Live,
    /// The usages that the lines with the name come to (N32).
    usages: Option<Found>,
    /// The tab shows the lines of the search before until the first ones of this one come.
    replaces: bool,
}

struct Waiting {
    name: String,
    at: Location,
    options: Options,
    tab: Option<u64>,
}

/// Usages that were asked for from the window; their tab, when they take the place of what it has.
struct AskedUsages {
    options: Options,
    tab: Option<u64>,
    answer: Inbox<Found>,
}

/// The searches of the project; `None` before it is open.
fn service(s: &State) -> Option<Arc<crate::editor::language::windows::Shared>> {
    s.project.as_ref()?.language.shared()
}

/// Shows the lines of a search with the focus in the tool window. Without `found` they are looked for from the
/// beginning: the window shows them as they come. They have a tab of their own or take the place of another search, as
/// the check box of Find in Files says (N36).
pub fn show_lines(s: &mut State, asked: Asked, found: Option<live::Found>) {
    show(s, asked, found, None);
}

/// The same with what is to take the place of the matches (N33).
pub fn show(
    s: &mut State,
    asked: Asked,
    found: Option<live::Found>,
    replacement: Option<Replacement>,
) {
    let reuses = s.find_in_files.reuses_a_tab();
    let Some(shared) = service(s) else {
        return;
    };
    let Some(found) = found else {
        let nothing = live::Found::default();
        let nothing = Found::of_lines(asked.clone(), &nothing);
        let tab = shared.find.show_in_a_tab(nothing, reuses);
        shared.find.replaces_with(tab, replacement);
        start(s, tab, asked, false, None);
        return;
    };
    let found = Found::of_lines(asked, &found);
    let tab = shared.find.show_in_a_tab(found, reuses);
    shared.find.replaces_with(tab, replacement);
    s.find_window.running.retain(|running| running.tab != tab);
    s.find_window.last_list = Some(FIND_WINDOW);
}

/// Looks for the lines of a tab. `usages`: the tab has them already, and the lines come to them.
fn start(s: &mut State, tab: u64, asked: Asked, replaces: bool, usages: Option<Found>) {
    let plan = Plan::of(s, &asked);
    let Some(project) = &s.project else {
        return;
    };
    let mut live = Live::default();
    live.start(asked, plan, LIMIT, project, &s.bell);
    let window = &mut s.find_window;
    window.running.retain(|running| running.tab != tab);
    window.running.push(Running {
        tab,
        live,
        usages,
        replaces,
    });
    window.last_list = Some(FIND_WINDOW);
}

/// The lines that came since the last frame go to their tabs; the usages that waited for their file are asked for.
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    open_the_next(s);
    let last = s.shell.places.last();
    if let Some(list) = LISTS.into_iter().find(|list| Some(*list) == last) {
        s.find_window.last_list = Some(list);
    }
    if let Some(waiting) = &s.find_window.waiting
        && s.editor.named(&waiting.at.path).is_some()
        && let Some(waiting) = s.find_window.waiting.take()
    {
        ask_usages(s, waiting.name, waiting.at, waiting.options, waiting.tab);
    }
    if let (Some(shared), Some(project)) = (service(s), &s.project) {
        shared.find.show_so(Shows::read(&project.settings));
        shared.find.tests_are(s.tool_windows.marks().tests());
        let came = shared.find.take_what_came();
        if !came.is_empty() {
            let options = Options::read(&project.settings);
            came.into_iter()
                .for_each(|found| came_from_the_caret(s, found, options));
        }
    }
    let mut answers = Vec::new();
    s.find_window.asked.retain(|asked| {
        let answer = asked.answer.drain().pop();
        let is_there = answer.is_some();
        answers.extend(answer.map(|found| (found, asked.options, asked.tab)));
        !is_there
    });
    for (found, options, tab) in answers {
        show_usages(s, found, options, tab);
    }
    let mut changed = in_file::poll(s);
    changed |= replace::poll(s, tx);
    if s.find_window.running.is_empty() {
        return changed;
    }
    let Some(shared) = service(s) else {
        return changed;
    };
    s.find_window.running.retain_mut(|running| {
        let changed = running.live.drain(now);
        if let Some(until) = running.live.waits_until() {
            tx.wake_at(until);
        }
        let Some(asked) = running.live.asked().filter(|_| changed) else {
            // A tab that closed cancels its search.
            return shared.find.searches().get(running.tab).is_some();
        };
        let found = match &running.usages {
            Some(usages) => usages.with_texts(running.live.shown()),
            None => Found::of_lines(asked.clone(), running.live.shown()),
        };
        let is_there = match std::mem::take(&mut running.replaces) {
            true => shared.find.again(running.tab, found),
            false => shared.find.update(running.tab, found),
        };
        is_there && !running.live.has_ended()
    });
    // The tree asks for its nodes: nothing else is drawn anew.
    changed
}

/// Changes the tabs and shows the one in front; the last one closes the tool window with it.
fn change(s: &mut State, change: impl FnOnce(&mut Searches), tx: &mut Tx) {
    let Some(shared) = service(s) else {
        return;
    };
    let selected = s.tool_windows.selected_node(FIND_WINDOW);
    let mut searches = shared.find.searches();
    let before = searches.front().map(|search| search.id);
    searches.keep_selected(selected);
    change(&mut searches);
    let after = searches.front().map(|search| search.id);
    drop(searches);
    if before == after {
        return;
    }
    shared.find.redraw();
    shared.find.select();
    if after.is_some() {
        return;
    }
    let places = &mut s.shell.places;
    if places.is_shown(FIND_WINDOW) {
        places.hide(FIND_WINDOW);
        shell::focus_editors(s, tx);
    }
}

/// Another tab comes to the front, in the tool window.
fn show_tab(s: &mut State, tab: u64, tx: &mut Tx) {
    change(s, |searches| searches.show(tab), tx);
    let moved = s.shell.places.show(FIND_WINDOW, true);
    shell::move_focus(s, moved, tx);
}

/// The tab after the one in front, or before it, comes to the front; after the last one the first one.
pub fn step_tab(s: &mut State, by: isize, tx: &mut Tx) {
    if has_a_refactoring(s) {
        return;
    }
    change(s, |searches| searches.step(by), tx);
}

fn pin(s: &mut State, tab: u64) {
    if let Some(shared) = service(s)
        && let Some(search) = shared.find.searches().get_mut(tab)
    {
        search.is_pinned = !search.is_pinned;
    }
}

/// Makes the search of a tab again: the tab shows what it has until the first new places come.
fn rerun(s: &mut State, tab: u64) {
    let Some(shared) = service(s) else {
        return;
    };
    let what = shared.find.searches().get(tab).map(|it| it.what().clone());
    match what {
        Some(What::Text(asked)) => start(s, tab, asked, true, None),
        Some(What::Usages {
            name,
            at: Some(at),
            options,
        }) => ask_usages(s, name, at, options, Some(tab)),
        Some(What::Usages { at: None, .. }) | None => {}
    }
}

/// Asks for the usages of a name again, from where it was; a file that is not open is opened first.
fn ask_usages(s: &mut State, name: String, at: Location, options: Options, tab: Option<u64>) {
    let Some(shared) = service(s) else {
        return;
    };
    s.find_window.last_list = Some(FIND_WINDOW);
    match usages::ask(s, &name, &at) {
        usages::Again::Asked(answer) => {
            // The question of the same tab before is of no use any more.
            let asked = &mut s.find_window.asked;
            asked.retain(|asked| tab.is_none() || asked.tab != tab);
            asked.push(AskedUsages {
                options,
                tab,
                answer,
            });
        }
        usages::Again::NotOpen => {
            shared.open(&at);
            s.find_window.waiting = Some(Waiting {
                name,
                at,
                options,
                tab,
            });
        }
        usages::Again::Gone => {
            show_usages(
                s,
                Found::of_usages(name, Some(at), Vec::new()),
                options,
                tab,
            );
        }
    }
}

/// The usages with what the options say of them: only the ones in the files that count.
fn sifted(s: &State, mut found: Found, options: Options) -> Found {
    if let What::Usages {
        at, options: of, ..
    } = &mut found.what
    {
        *of = options;
        let admits = options
            .files
            .admit(s, at.as_ref().map_or("", |at| &at.path));
        found
            .places
            .retain(|place| options.usages && admits(&place.location.path));
    }
    found
}

/// What the command Find Usages found: without a usage it is said at the caret, and one may open at once. The usages of a
/// file and the ones that Safe Delete found (N50) are shown whole: nothing of them is left out without a word.
fn came_from_the_caret(s: &mut State, mut found: Found, options: Options) {
    match &mut found.what {
        // The caret may be anywhere in it.
        What::Usages {
            name, at: Some(at), ..
        } => usages::to_the_beginning(s, name, at),
        _ => return show_usages(s, found, Options::default(), None),
    }
    let found = sifted(s, found, options);
    if !options.texts
        && found.places.is_empty()
        && let What::Usages { name, .. } = &found.what
    {
        let is_everywhere = options.files == Options::default().files;
        let says = match is_everywhere {
            true => t!("editor.tools.no_usages", name = name),
            false => t!(
                "find_usages.none",
                name = name,
                scope = options.files.title()
            ),
        };
        let says = says.into_owned();
        return tools::say(&mut s.editor, says);
    }
    show_usages(s, found, options, None);
}

/// Shows usages in their tab, or in one as the options say, and looks for the name in the texts if they say so.
fn show_usages(s: &mut State, found: Found, options: Options, tab: Option<u64>) {
    let Some(shared) = service(s) else {
        return;
    };
    let mut found = sifted(s, found, options);
    if let ([one], true, false, None) = (
        found.places.as_slice(),
        options.skips_one,
        options.texts,
        tab,
    ) {
        return shared.open(&one.location);
    }
    let What::Usages { name, at, .. } = &found.what else {
        return;
    };
    let current = at.as_ref().map_or("", |at| &at.path);
    let text = options.texts.then(|| options.text(name, current));
    if text.is_some() {
        found.progress = Progress::Searching;
    }
    let tab = match tab {
        Some(tab) => shared.find.again(tab, found.clone()).then_some(tab),
        None => Some(shared.find.show_in_a_tab(found.clone(), !options.new_tab)),
    };
    s.find_window.last_list = Some(FIND_WINDOW);
    match (tab, text) {
        (Some(tab), Some(text)) => start(s, tab, text, false, Some(found)),
        // The lines that the tab waited for are of the search before.
        (Some(tab), None) => s.find_window.running.retain(|running| running.tab != tab),
        (None, _) => {}
    }
}

fn search_recent(s: &mut State, number: usize) {
    let Some(shared) = service(s) else {
        return;
    };
    let recent = shared.find.searches().recent().get(number).cloned();
    let options = s.project.as_ref().map(|it| Options::read(&it.settings));
    if let (Some((name, at)), Some(options)) = (recent, options) {
        ask_usages(s, name, at, options, None);
    }
}

/// Opens what a search was asked with, to ask it otherwise.
fn settings(s: &mut State, tab: u64, tx: &mut Tx) {
    let Some(shared) = service(s) else {
        return;
    };
    let searches = shared.find.searches();
    let search = searches.get(tab);
    let what = search.map(|it| (it.what().clone(), it.replacement.clone()));
    drop(searches);
    match what {
        Some((What::Text(asked), replacement)) => {
            find_in_files::open_with(s, &asked, replacement, tx);
        }
        Some((
            What::Usages {
                name,
                at: Some(at),
                options,
            },
            _,
        )) => {
            let return_to = tx.focused().map(str::to_owned);
            dialog::open_for(s, name, at, Some(options), return_to);
        }
        Some((What::Usages { at: None, .. }, _)) | None => {}
    }
}

/// Whether nothing is done with the places of a row of a tool window (N33): it is drawn so.
pub fn is_excluded(s: &State, window: &str, node: &str) -> bool {
    window == FIND_WINDOW && service(s).is_some_and(|shared| shared.find.is_excluded(node))
}

/// A command about the selected row.
fn of_the_row(s: &mut State, command: &str) {
    let node = s.tool_windows.selected_node(FIND_WINDOW);
    let (Some(node), Some(shared)) = (node, service(s)) else {
        return;
    };
    match command {
        // The next row is selected, to go through a list with one key; back the row before, as at the reference.
        EXCLUDE | INCLUDE => {
            let excludes = command == EXCLUDE;
            shared.find.exclude(&node, excludes);
            let by = if excludes { 1 } else { -1 };
            s.tool_windows.step_row(FIND_WINDOW, by);
        }
        REMOVE => shared.find.remove(&node),
        OPEN_SOURCE => {
            if let Some(place) = shared.find.opened(&node) {
                shared.open(&place);
            }
        }
        _ => {
            if let Some(place) = shared.find.opened(&node) {
                shared.open_at_right(&place);
            }
        }
    }
}

/// The next place of the last list, or the one before it, is selected there and opened. Whether there is one.
fn go_to_occurrence(s: &mut State, forward: bool) -> bool {
    // The terminal goes through the frames of a stack trace itself (R19): from its window, then from the editor that the
    // last one opened in.
    if matches!(s.shell.places.focus(), Focus::ToolWindow(window) if window == TERMINAL_WINDOW) {
        s.find_window.last_list = Some(TERMINAL_WINDOW);
    }
    // So does the window of the tests, through the failed ones (R14).
    if matches!(s.shell.places.focus(), Focus::ToolWindow(window) if window == test_runs::plugin::WINDOW)
    {
        return test_runs::go_to_failed(s, forward);
    }
    let list = s.find_window.last_list.unwrap_or(FIND_WINDOW);
    if list == TERMINAL_WINDOW {
        let Some(project) = &s.project else {
            return false;
        };
        let frame = if forward { NEXT_FRAME } else { PREVIOUS_FRAME };
        project.runner.run_with(frame, Vec::new());
        return true;
    }
    if list != FIND_WINDOW {
        return s.tool_windows.go_to_occurrence(list, forward);
    }
    let Some(shared) = service(s) else {
        return false;
    };
    let selected = s.tool_windows.selected_node(FIND_WINDOW);
    let Some((place, node)) = shared.find.next(selected.as_deref(), forward) else {
        return false;
    };
    s.tool_windows.select_node(FIND_WINDOW, &node);
    s.find_window.next = Some(place);
    open_the_next(s);
    true
}

/// Opens the place that Next Occurrence came to last, unless another one opens now.
fn open_the_next(s: &mut State) {
    let window = &mut s.find_window;
    if let Some(opening) = &window.opening
        && opening.drain().is_empty()
    {
        return;
    }
    window.opening = None;
    let (Some(place), Some(project)) = (window.next.take(), &s.project) else {
        return;
    };
    let Some(shared) = project.language.shared() else {
        return;
    };
    if let Ok(call) = shared.calls.run_command(OPEN_FILE, open_arguments(&place)) {
        window.opening = Some(answer_of(project, &s.bell, async move {
            let _ = call.await;
        }));
    }
}

/// Runs a command of the window. `None`: not one of them.
pub fn run(s: &mut State, command: &str, tx: &mut Tx) -> Option<Result<(), ApiError>> {
    if shows::turn(s, command) {
        return Some(Ok(()));
    }
    if !COMMANDS.iter().any(|(id, ..)| *id == command) {
        return None;
    }
    match command {
        RECENT => menu::open_recent(s, tx),
        VIEW_OPTIONS => shows::open_menu(s, tx),
        USAGES_SETTINGS => dialog::open(s, tx),
        USAGES_IN_FILE => in_file::ask(s),
        NEXT_OCCURRENCE | PREVIOUS_OCCURRENCE => {
            go_to_occurrence(s, command == NEXT_OCCURRENCE);
        }
        beside::SHOW | beside::AUTOSCROLL => {
            let window = match s.shell.places.focus() {
                Focus::ToolWindow(window) => window.clone(),
                Focus::Editors | Focus::Elsewhere => FIND_WINDOW.to_owned(),
            };
            match command {
                beside::SHOW => beside::toggle(s, &window),
                _ => beside::toggle_autoscroll(s, &window),
            };
        }
        EXCLUDE | INCLUDE | REMOVE | OPEN_SOURCE | OPEN_AT_RIGHT => of_the_row(s, command),
        EXPAND_ALL => s.tool_windows.expand_all(FIND_WINDOW),
        REPLACE_ALL | REPLACE_SELECTED => replace::replace(s, command == REPLACE_SELECTED, tx),
        _ => {
            let front = service(s)?.find.searches().front().map(|search| search.id);
            // Without a search there is no tab to do it with.
            let Some(tab) = front else {
                return Some(Ok(()));
            };
            match command {
                RERUN => rerun(s, tab),
                SETTINGS => settings(s, tab, tx),
                PIN_TAB => pin(s, tab),
                CLOSE_TAB => change(s, |searches| searches.close(tab), tx),
                CLOSE_OTHERS => change(s, |searches| searches.close_others(tab), tx),
                _ => menu::open_tabs(s, tx),
            }
        }
    }
    Some(Ok(()))
}

//! Find in Files (N9, NAV-7, UI-21, UI-68, docs/decisions/0182): a window over the window of the project with what to
//! look for, where, the lines that were found and the code of the chosen one. The sources of the kind `text` of the
//! plugins search ([`live`]); a chosen line opens with the command of the editor `editor.open-file`; Open in Find Window
//! hands the lines over to the tool window Find ([`crate::find_window`]).
//!
//! The texts, the options and the place of the window stay while the project is open: opened again, it looks for the
//! same once more.
//!
//! Replace in Files (N11) is the same window with a field for what takes the place of the matches ([`replace`]).

pub mod history;
pub mod live;
pub mod replace;
pub mod rewrite;
mod view;

use std::cell::Cell;

use rune::{Cx, Drag, El, Key, KeyEvent, Mods, Phase, TextEdit, Tx};
use webcyclone_core::api::{
    commands::Argument, errors::ApiError, languages::Location, notifications::Notifications as _,
    search::SearchOptions, values::Value,
};

pub use view::{
    CARD, CLOSE, DIRECTORIES, DIRECTORY_FIELD, IN_DIRECTORY, IN_PROJECT, LINES, MASK_FIELD,
    MASK_ON, MASKS, MATCH_CASE, PRESERVE_CASE, PREVIEW, QUERIES, QUERY, REGEX, REPLACE,
    REPLACE_ALL, REPLACEMENT, REPLACEMENTS, STATUS, TO_FIND_WINDOW, TOP, WHOLE_WORDS, row_key,
};

use crate::{
    code_preview::{self, Preview},
    editor::find::{self, Switch},
    find_window, palettes,
    plugin::{DIRECTORY, FIND_IN_FILES, NOTHING_FOR_FIND_WINDOW, OPEN_IN_FIND_WINDOW},
    project::Project,
    shell::Focus,
    window::{Done, State},
};
use history::Field;
use live::{Asked, Live, place_of};

#[cfg(test)]
mod tests;

/// The key context of the window.
pub const CONTEXT: &str = "find-in-files";
/// So many lines are found at most here; the counter says that there are more. The tool window Find has more of them.
pub const LIMIT: u32 = 1000;
/// So many lines Page Up and Page Down go.
const PAGE: isize = 10;

/// The way to the code of the chosen line.
const MINE: code_preview::Mine = |s| Some(&mut s.find_in_files.preview);

/// Where it looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Project,
    /// The directory in the field, with what is in it.
    Directory,
}

/// The window Find in Files of a project, open or not.
pub struct FindInFiles {
    pub is_open: bool,
    pub query: TextEdit,
    /// The masks of the names of files, by commas; `!` before one leaves its files out.
    pub mask: TextEdit,
    /// The masks are used: without it their text stays and does nothing.
    pub mask_on: bool,
    pub directory: TextEdit,
    pub scope: Scope,
    pub match_case: bool,
    pub whole_words: bool,
    pub is_regex: bool,
    live: Live,
    selected: Option<usize>,
    /// Another query was asked, and its first line is not chosen yet.
    is_new: bool,
    /// Changes with the lines.
    version: usize,
    /// The chosen line has to come in sight.
    reveal: bool,
    pub(crate) preview: Preview,
    /// The open list of what was looked for before, and the masks and directories that are in them.
    history: Option<history::Open>,
    kept: history::Kept,
    /// The window has the field of the replacement (N11).
    pub replaces: bool,
    pub replacement: TextEdit,
    /// A replacement is written in the case of what it replaces.
    pub keeps_case: bool,
    /// What takes the place of the matches; `None` while it cannot be read, or nothing is looked for.
    rewrite: Option<rewrite::Rewrite>,
    replacing: replace::Replacing,
    /// Why the chosen line could not be opened.
    refusal: Option<String>,
    /// Where the person put the window; `None`: in the middle.
    place: Option<[f32; 2]>,
    /// Where the window was when the drag of it began.
    dragged_from: Option<[f32; 2]>,
    /// The rectangle of the window and the size of the window of the project, as they were drawn last.
    drawn: Cell<([f32; 4], [f32; 2])>,
    /// The element that had the focus: it gets it back.
    return_to: Option<String>,
}

impl Default for FindInFiles {
    fn default() -> Self {
        Self {
            is_open: false,
            query: TextEdit::new(""),
            mask: TextEdit::new(""),
            mask_on: false,
            directory: TextEdit::new(""),
            scope: Scope::Project,
            match_case: false,
            whole_words: false,
            is_regex: false,
            live: Live::default(),
            selected: None,
            is_new: false,
            version: 0,
            reveal: false,
            preview: Preview::new(PREVIEW, MINE).editable(),
            history: None,
            kept: history::Kept::default(),
            replaces: false,
            replacement: TextEdit::new(""),
            keeps_case: false,
            rewrite: None,
            replacing: replace::Replacing::default(),
            refusal: None,
            place: None,
            dragged_from: None,
            drawn: Cell::default(),
            return_to: None,
        }
    }
}

impl FindInFiles {
    /// What the window looks for as it is filled in; `None` without a text.
    pub fn asked(&self) -> Option<Asked> {
        if self.query.text.is_empty() {
            return None;
        }
        let masks = self.mask.text.split(',').map(str::trim);
        let masks = masks.filter(|mask| self.mask_on && !mask.is_empty());
        let directory = self.directory.text.trim().trim_matches('/');
        let in_directory = self.scope == Scope::Directory && !directory.is_empty();
        Some(Asked {
            query: self.query.text.clone(),
            options: SearchOptions {
                directory: in_directory.then(|| directory.to_owned()),
                match_case: self.match_case,
                whole_word: self.whole_words,
                regular_expression: self.is_regex,
                files: masks.map(str::to_owned).collect(),
            },
        })
    }

    /// The search and what it found.
    pub fn live(&self) -> &Live {
        &self.live
    }

    /// The number of the chosen line.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn preview(&self) -> &Preview {
        &self.preview
    }

    /// The place of the chosen line.
    fn chosen(&self) -> Option<&Location> {
        place_of(self.live.shown().lines.get(self.selected?)?)
    }

    fn is_on(&self, switch: Switch) -> bool {
        match switch {
            Switch::MatchCase => self.match_case,
            Switch::WholeWords => self.whole_words,
            Switch::Regex => self.is_regex,
            Switch::PreserveCase => self.keeps_case,
            Switch::InSelection => false,
        }
    }

    /// The focus goes to a field.
    fn focus(&mut self, field: Field) {
        self.query.focused = field == Field::Query;
        self.replacement.focused = field == Field::Replacement;
        self.mask.focused = field == Field::Mask;
        self.directory.focused = field == Field::Directory;
    }
}

/// The commands of the plugin `ui` that this window does.
pub fn run(s: &mut State, command: &str, args: Vec<Argument>, tx: &mut Tx) -> Done {
    match command {
        FIND_IN_FILES => {
            let directory = args.iter().find(|argument| argument.name == DIRECTORY);
            let directory = match directory.map(|argument| &argument.value) {
                Some(Value::Text(directory)) => Some(directory.clone()),
                _ => None,
            };
            open(s, directory, false, tx);
            Done::Did(Ok(()))
        }
        OPEN_IN_FIND_WINDOW => Done::Did(open_in_find_window(s, tx)),
        _ => Done::NotMine(args),
    }
}

/// The commands of the search in the file that this window has too: its switches and the list of the queries before.
/// Whether the window took it.
pub fn took(s: &mut State, command: &str) -> bool {
    if command == find::HISTORY && s.find_in_files.is_open {
        history::toggle(s, history::focused(&s.find_in_files));
        return true;
    }
    let switch = match command {
        find::MATCH_CASE => Switch::MatchCase,
        find::WHOLE_WORDS => Switch::WholeWords,
        find::REGEX => Switch::Regex,
        find::PRESERVE_CASE => Switch::PreserveCase,
        _ => return false,
    };
    if !s.find_in_files.is_open {
        return false;
    }
    turn(s, switch);
    true
}

/// The directory of the window Project that is chosen while the window has the focus (UI-68); empty for the root.
fn chosen_directory(s: &State) -> Option<String> {
    match s.shell.places.focus() {
        Focus::ToolWindow(id) => s.tool_windows.selected_directory(id),
        Focus::Editors | Focus::Elsewhere => None,
    }
}

/// What is selected in the editor the person works in; a selection of several lines is no query.
fn selected_text(s: &State) -> Option<String> {
    if *s.shell.places.focus() != Focus::Editors {
        return None;
    }
    let tab = s.editor.front()?;
    let text = tab.edit.text.get(find::selected(tab))?;
    (!text.is_empty() && !text.contains('\n')).then(|| text.to_owned())
}

/// Opens the window with what is selected in the editor as the query (N10), or makes the one that is open ready for
/// another query: what is typed takes the place of the last one. `directory`: where to look, from the root of the project;
/// the root is the whole project. `replaces`: with the field of the replacement (N11).
pub fn open(s: &mut State, directory: Option<String>, replaces: bool, tx: &mut Tx) {
    let directory = directory.or_else(|| chosen_directory(s));
    let selected = selected_text(s);
    let dialog = &mut s.find_in_files;
    dialog.replaces = replaces;
    if let Some(directory) = directory {
        dialog.scope = match directory.is_empty() {
            true => Scope::Project,
            false => Scope::Directory,
        };
        if !directory.is_empty() {
            dialog.directory = TextEdit::new(directory);
        }
    }
    if !dialog.is_open {
        if let Some(text) = selected {
            dialog.query = TextEdit::new(match dialog.is_regex {
                true => regex::escape(&text),
                false => text,
            });
        }
        dialog.is_open = true;
        dialog.return_to = tx.focused().map(str::to_owned);
        tx.animated();
    }
    let all = dialog.query.text.len();
    dialog.query.set_selection(0, all);
    dialog.focus(Field::Query);
    dialog.history = None;
    search(s);
}

/// Opens the window with what another search looked for (N6).
pub fn open_with(s: &mut State, asked: &Asked, tx: &mut Tx) {
    let Asked { query, options } = asked;
    let dialog = &mut s.find_in_files;
    dialog.query = TextEdit::new(query.clone());
    dialog.match_case = options.match_case;
    dialog.whole_words = options.whole_word;
    dialog.is_regex = options.regular_expression;
    dialog.mask_on = !options.files.is_empty();
    if dialog.mask_on {
        dialog.mask = TextEdit::new(options.files.join(", "));
    }
    let directory = options.directory.clone().unwrap_or_default();
    open(s, Some(directory), false, tx);
}

/// Closes the window and cancels its search; the focus goes back where it was.
pub fn close(s: &mut State, tx: &mut Tx) {
    let dialog = &mut s.find_in_files;
    if !std::mem::take(&mut dialog.is_open) {
        return;
    }
    history::remember(s);
    let dialog = &mut s.find_in_files;
    replace::closes(dialog);
    dialog.history = None;
    dialog.live.clear();
    dialog.selected = None;
    dialog.refusal = None;
    dialog.dragged_from = None;
    dialog.version += 1;
    if let Some(key) = dialog.return_to.take() {
        tx.return_focus(key, false);
    }
    follow(s);
    tx.animated();
}

/// Looks for what the window says now, unless it does already.
fn search(s: &mut State) {
    let dialog = &mut s.find_in_files;
    dialog.refusal = None;
    dialog.read_replacement();
    if dialog.asked().as_ref() != dialog.live.asked() {
        dialog.is_new = true;
        again(s);
    }
}

/// Looks for the same once more: the files changed.
fn again(s: &mut State) {
    let dialog = &mut s.find_in_files;
    match (dialog.asked(), &s.project) {
        (Some(asked), Some(project)) => dialog.live.start(asked, LIMIT, project, &s.bell),
        _ => dialog.live.clear(),
    }
    take_lines(s);
}

/// The lines changed: the first one of another query is chosen, and then the chosen one stays when more came above it.
fn take_lines(s: &mut State) {
    let dialog = &mut s.find_in_files;
    let is_first = dialog.is_new && dialog.live.shows_last();
    dialog.is_new &= !is_first;
    let lines = &dialog.live.shown().lines;
    let chosen = dialog.preview.wanted().filter(|_| !is_first).cloned();
    let kept = lines
        .iter()
        .position(|line| chosen.is_some() && place_of(line) == chosen.as_ref());
    // The place is gone: the one that has its number now.
    let number = dialog.selected.filter(|_| !is_first).unwrap_or(0);
    let last = lines.len().checked_sub(1);
    let selected = kept.or(last.map(|last| number.min(last)));
    dialog.reveal |= selected != dialog.selected;
    dialog.selected = selected;
    dialog.version += 1;
    follow(s);
}

/// The preview shows the chosen line.
fn follow(s: &mut State) {
    let Some(project) = &s.project else {
        return;
    };
    let dialog = &mut s.find_in_files;
    let place = dialog.chosen().cloned();
    dialog.preview.show(place.as_ref(), project, &s.bell);
}

/// Chooses a line.
fn select(s: &mut State, index: usize) {
    let dialog = &mut s.find_in_files;
    if index < dialog.live.shown().lines.len() {
        dialog.selected = Some(index);
        dialog.version += 1;
        dialog.refusal = None;
        dialog.reveal = true;
        follow(s);
    }
}

/// Goes `by` lines on; it stops at the ends of the list.
fn move_by(s: &mut State, by: isize) {
    let dialog = &s.find_in_files;
    let last = dialog.live.shown().lines.len().saturating_sub(1);
    let at = dialog.selected.unwrap_or(0);
    select(s, at.saturating_add_signed(by).min(last));
}

/// Opens a line in the editor and closes the window.
fn open_line(s: &mut State, index: usize, tx: &mut Tx) {
    let dialog = &mut s.find_in_files;
    let line = dialog.live.shown().lines.get(index);
    let (Some(line), Some(project)) = (line, &s.project) else {
        return;
    };
    match palettes::open::open_result(&line.target, &project.runner) {
        Ok(()) => {
            // The editor takes the focus: it does not go back.
            dialog.return_to = None;
            close(s, tx);
        }
        Err(error) => {
            let refusal = rust_i18n::t!("find_in_files.refused", reason = error.message);
            dialog.refusal = Some(refusal.into_owned());
        }
    }
}

/// Open in Find Window: the lines go to the tool window Find, by files, and the window closes. A search that has not
/// ended, or that stopped at its limit, goes on for the tool window.
fn open_in_find_window(s: &mut State, tx: &mut Tx) -> Result<(), ApiError> {
    let Some(asked) = s.find_in_files.asked() else {
        if let Some(project) = &s.project {
            let notifications = &project.services.notifications;
            notifications.show(NOTHING_FOR_FIND_WINDOW.into(), Vec::new())?;
        }
        return Ok(());
    };
    let live = &s.find_in_files.live;
    let is_whole = live.asked() == Some(&asked) && live.has_ended() && !live.shown().is_cut;
    let found = is_whole.then(|| live.shown().clone());
    find_window::show_lines(s, asked, found);
    // The tool window takes the focus.
    s.find_in_files.return_to = None;
    close(s, tx);
    Ok(())
}

/// Turns a switch and looks again.
fn turn(s: &mut State, switch: Switch) {
    let dialog = &mut s.find_in_files;
    let on = match switch {
        Switch::MatchCase => &mut dialog.match_case,
        Switch::WholeWords => &mut dialog.whole_words,
        Switch::Regex => &mut dialog.is_regex,
        Switch::PreserveCase => &mut dialog.keeps_case,
        Switch::InSelection => return,
    };
    *on = !*on;
    search(s);
}

/// The masks are used or not: their field gets the focus with them, the query without them.
fn turn_mask(s: &mut State) {
    let dialog = &mut s.find_in_files;
    dialog.mask_on = !dialog.mask_on;
    dialog.focus(match dialog.mask_on {
        true => Field::Mask,
        false => Field::Query,
    });
    search(s);
}

/// Another scope: the field of the directory gets the focus with it, the query with the project.
fn look_in(s: &mut State, scope: Scope) {
    let dialog = &mut s.find_in_files;
    dialog.scope = scope;
    dialog.focus(match scope {
        Scope::Directory => Field::Directory,
        Scope::Project => Field::Query,
    });
    search(s);
}

/// A key in a field of the window, before the field takes it.
fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if history::key(s, event) {
        return true;
    }
    let is_plain = event.mods == Mods::NONE;
    match event.key {
        Key::Down if is_plain => move_by(s, 1),
        Key::Up if is_plain => move_by(s, -1),
        Key::PageDown if is_plain => move_by(s, PAGE),
        Key::PageUp if is_plain => move_by(s, -PAGE),
        Key::Enter if is_plain => {
            if let Some(index) = s.find_in_files.selected {
                open_line(s, index, tx);
            }
        }
        Key::Escape if is_plain => close(s, tx),
        Key::Down if event.mods == Mods::ALT => {
            history::toggle(s, history::focused(&s.find_in_files));
        }
        // From what is looked for to what takes its place and back, past the switches between them.
        Key::Tab if s.find_in_files.replaces && matches!(event.mods, Mods::NONE | Mods::SHIFT) => {
            let dialog = &mut s.find_in_files;
            let (from, to) = match event.mods.shift {
                false => (Field::Query, Field::Replacement),
                true => (Field::Replacement, Field::Query),
            };
            if history::focused(dialog) != from {
                return false;
            }
            dialog.focus(to);
        }
        // The field would take them: Alt and a letter types a sign.
        Key::Enter => return palettes::on_key(s, event, tx),
        Key::Text(_) if event.mods.alt => return palettes::on_key(s, event, tx),
        _ => return false,
    }
    true
}

/// The top row moves the window, inside of the window of the project.
fn drag(s: &mut State, drag: &mut Drag) {
    let dialog = &mut s.find_in_files;
    let ([x, y, ..], _) = dialog.drawn.get();
    match drag.phase {
        Phase::Down => dialog.dragged_from = Some([x, y]),
        Phase::Move => {
            if let Some([x, y]) = dialog.dragged_from {
                let (rect, window) = dialog.drawn.get();
                let place = [x + drag.dx, y + drag.dy];
                dialog.place = Some(view::inside(place, [rect[2], rect[3]], window));
            }
        }
        Phase::Up => {
            let from = dialog.dragged_from.take();
            if drag.cancelled && dialog.place.is_some() {
                dialog.place = from;
            }
        }
    }
}

/// The start of a frame: what the search said, the file of the preview. Whether the window changed.
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    // What was asked to be replaced ends without the window too.
    let mut changed = replace::poll(s, now, tx);
    let dialog = &mut s.find_in_files;
    if !dialog.is_open {
        return changed;
    }
    let came = dialog.live.drain(now);
    changed |= came;
    if let Some(until) = dialog.live.waits_until() {
        tx.wake_at(until);
    }
    if came {
        take_lines(s);
    }
    let dialog = &mut s.find_in_files;
    changed |= code_preview::poll(&mut dialog.preview, tx);
    // What is typed there is in the file, and the lines after it are further down (N36).
    changed |= code_preview::follow(s, MINE, now, tx);
    let dialog = &mut s.find_in_files;
    for shift in dialog.preview.take_shifts() {
        dialog.live.follow(&shift);
        dialog.preview.follow_the_list(&shift);
        dialog.version += 1;
    }
    if std::mem::take(&mut dialog.reveal)
        && let Some(selected) = dialog.selected
    {
        tx.scroll_into_view(row_key(selected));
    }
    changed
}

/// The window over the window of the project, when it is open.
pub fn overlay(s: &State, cx: &mut Cx<State>) -> Option<El> {
    s.find_in_files.is_open.then(|| view::layer(s, cx))
}

/// Whether what the sources of the project find is not for agents.
fn is_private(project: Option<&Project>) -> bool {
    project.is_some_and(live::is_private)
}

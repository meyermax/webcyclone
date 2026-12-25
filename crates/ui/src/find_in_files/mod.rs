//! Find in Files (N9, NAV-7, UI-21, UI-68, docs/decisions/0182): a window over the window of the project with what to
//! look for, where, the lines that were found and the code of the chosen one. The sources of the kind `text` of the
//! plugins search ([`live`]); a chosen line opens with the command of the editor `editor.open-file`; Open in Find Window
//! hands the lines over to the tool window Find ([`crate::find_window`]).
//!
//! The texts, the options and the place of the window stay while the project is open: opened again, it looks for the
//! same once more. All but the texts stay between the runs too ([`kept`]). Pinned, it stays beside the work, and a line
//! opens without closing it (N36).
//!
//! Replace in Files (N11) is the same window with a field for what takes the place of the matches ([`replace`]).
//!
//! Where it looks and what of a text counts is more than the sources know (N35): [`within`].

pub mod choices;
pub mod history;
mod kept;
pub mod live;
pub mod replace;
pub mod rewrite;
mod view;
pub mod within;

pub(crate) use view::check;

use std::cell::Cell;

use rune::{Cx, Drag, El, Key, KeyEvent, Mods, Phase, TextEdit, Tx};
use webcyclone_core::api::{
    commands::Argument, errors::ApiError, languages::Location, notifications::Notifications as _,
    search::SearchOptions, values::Value,
};

pub use view::{
    CARD, CLOSE, DIRECTORIES, DIRECTORY_FIELD, FILE_SET, FILTER, IN_DIRECTORY, IN_FILE_SET,
    IN_MODULE, IN_PROJECT, LINES, MASK_FIELD, MASK_ON, MASKS, MATCH_CASE, NEW_LINE, NEW_TAB, PIN,
    PRESERVE_CASE, PREVIEW, QUERIES, QUERY, REGEX, REPLACE, REPLACE_ALL, REPLACEMENT, REPLACEMENTS,
    SPLIT, STATUS, SUBDIRECTORIES, TO_FIND_WINDOW, TOP, WHOLE_WORDS, edge_key, row_key,
};

use crate::{
    code_preview::{self, Preview},
    editor::find::{self, Switch},
    find_window::{self, searches::Replacement},
    palettes,
    plugin::{DIRECTORY, FIND_IN_FILES, NOTHING_FOR_FIND_WINDOW, OPEN_IN_FIND_WINDOW},
    project::Project,
    shell::Focus,
    window::{Done, State},
};
use history::Field;
use live::{Asked, Live, place_of};
use within::{Area, Context, FileSet, Plan, Within};

#[cfg(test)]
mod tests;

/// The key context of the window.
pub const CONTEXT: &str = "find-in-files";
/// So many lines are found at most here; the counter says that there are more. The tool window Find has more of them.
pub const LIMIT: u32 = 1000;
/// So many lines Page Up and Page Down go.
const PAGE: isize = 10;
/// A longer selection is no query.
const LONGEST: usize = 10_000;

/// The way to the code of the chosen line.
const MINE: code_preview::Mine = |s| Some(&mut s.find_in_files.preview);

/// Where it looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Project,
    /// The package of the file in front.
    Module,
    /// The directory in the field, with what is in it.
    Directory,
    /// The chosen set of files.
    FileSet,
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
    /// Only the files right in the directory are looked at.
    pub is_flat: bool,
    pub scope: Scope,
    pub file_set: FileSet,
    /// The name of the scope, for [`FileSet::Named`].
    pub named: Option<String>,
    /// What of a text counts.
    pub context: Context,
    /// The file that was in front when the window opened: its package is the module, and it is the current one.
    front: Option<String>,
    choosing: Option<choices::Open>,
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
    /// How big the person made it; `None`: as big as it is at first.
    size: Option<[f32; 2]>,
    /// How high the list of the lines is; the code has the rest.
    lines_height: f32,
    /// The window stays beside the work: it neither dims the rest nor keeps the focus, and a line opens without closing it.
    is_pinned: bool,
    /// Open in Find Window takes the place of another search there, instead of a tab of its own.
    reuses_a_tab: bool,
    stored: kept::Kept,
    /// The place or the size when the drag of it began.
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
            is_flat: false,
            scope: Scope::Project,
            file_set: FileSet::default(),
            named: None,
            context: Context::default(),
            front: None,
            choosing: None,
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
            size: None,
            lines_height: view::LINES_HEIGHT,
            is_pinned: false,
            reuses_a_tab: false,
            stored: kept::Kept::default(),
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
            within: Within {
                context: self.context,
                area: self.area(in_directory),
            },
        })
    }

    fn area(&self, in_directory: bool) -> Area {
        match self.scope {
            Scope::Directory if in_directory && self.is_flat => Area::Flat,
            Scope::Project | Scope::Directory => Area::All,
            Scope::Module => Area::Module(self.front.clone()),
            Scope::FileSet => {
                let of = match self.file_set {
                    FileSet::Current => self.front.clone(),
                    FileSet::Named => self.named.clone(),
                    _ => None,
                };
                Area::Set(self.file_set, of)
            }
        }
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

    pub fn is_pinned(&self) -> bool {
        self.is_pinned
    }

    /// Whether lines take the place of another search in the tool window Find.
    pub fn reuses_a_tab(&self) -> bool {
        self.reuses_a_tab
    }

    /// Whether the window is open and the person works in it: a pinned one may be open beside the work.
    fn has_the_focus(&self) -> bool {
        let fields = [&self.query, &self.replacement, &self.mask, &self.directory];
        let is_in = fields.iter().any(|field| field.focused) || self.preview.is_focused();
        self.is_open && (is_in || !self.is_pinned)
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
    if command == find::HISTORY && s.find_in_files.has_the_focus() {
        history::toggle(s, history::focused(&s.find_in_files));
        return true;
    }
    if command == find::NEW_LINE && s.find_in_files.has_the_focus() {
        put(s, "\n");
        return true;
    }
    let switch = match command {
        find::MATCH_CASE => Switch::MatchCase,
        find::WHOLE_WORDS => Switch::WholeWords,
        find::REGEX => Switch::Regex,
        find::PRESERVE_CASE => Switch::PreserveCase,
        _ => return false,
    };
    if !s.find_in_files.has_the_focus() {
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

/// What is selected in the editor the person works in.
fn selected_text(s: &State) -> Option<String> {
    if *s.shell.places.focus() != Focus::Editors {
        return None;
    }
    let tab = s.editor.front()?;
    let text = tab.edit.text.get(find::selected(tab))?;
    (!text.is_empty() && text.len() <= LONGEST).then(|| text.to_owned())
}

/// Opens the window with what is selected in the editor as the query (N10), or makes the one that is open ready for
/// another query: what is typed takes the place of the last one. `directory`: where to look, from the root of the project;
/// the root is the whole project. `replaces`: with the field of the replacement (N11).
pub fn open(s: &mut State, directory: Option<String>, replaces: bool, tx: &mut Tx) {
    let directory = directory.or_else(|| chosen_directory(s));
    let selected = selected_text(s);
    let front = s.editor.front().map(|tab| tab.name.clone());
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
    let was_open = dialog.is_open;
    let comes = !dialog.has_the_focus();
    if comes {
        dialog.front = front;
        if let Some(text) = selected {
            dialog.query = TextEdit::new(match dialog.is_regex {
                true => regex::escape(&text),
                false => text,
            });
        }
        dialog.is_open = true;
        dialog.return_to = tx.focused().map(str::to_owned);
    }
    if !was_open {
        tx.animated();
    }
    let all = dialog.query.text.len();
    dialog.query.set_selection(0, all);
    dialog.focus(Field::Query);
    // A pinned one is no modal one: the field of the editor would keep the focus.
    tx.focus(QUERY, false);
    dialog.history = None;
    dialog.choosing = None;
    let is_the_same = dialog.asked().as_ref() == dialog.live.asked();
    search(s);
    // The files may have changed while the person worked beside the window.
    if comes && was_open && is_the_same {
        again(s);
    }
}

/// Opens the window with what another search looked for (N6), and with what it was to be replaced with (N33).
pub fn open_with(s: &mut State, asked: &Asked, replacement: Option<Replacement>, tx: &mut Tx) {
    let Asked {
        query,
        options,
        within,
    } = asked;
    let dialog = &mut s.find_in_files;
    dialog.query = TextEdit::new(query.clone());
    dialog.match_case = options.match_case;
    dialog.whole_words = options.whole_word;
    dialog.is_regex = options.regular_expression;
    dialog.mask_on = !options.files.is_empty();
    if dialog.mask_on {
        dialog.mask = TextEdit::new(options.files.join(", "));
    }
    let replaces = replacement.is_some();
    if let Some(Replacement { new, keeps_case }) = replacement {
        (dialog.replacement, dialog.keeps_case) = (TextEdit::new(new), keeps_case);
    }
    let directory = options.directory.clone().unwrap_or_default();
    open(s, Some(directory), replaces, tx);
    let dialog = &mut s.find_in_files;
    dialog.context = within.context;
    dialog.is_flat = within.area == Area::Flat;
    match &within.area {
        Area::All | Area::Flat => {}
        Area::Module(file) => {
            dialog.scope = Scope::Module;
            dialog.front.clone_from(file);
        }
        Area::Set(FileSet::Named, name) => {
            (dialog.scope, dialog.file_set) = (Scope::FileSet, FileSet::Named);
            dialog.named.clone_from(name);
        }
        Area::Set(files, file) => {
            (dialog.scope, dialog.file_set) = (Scope::FileSet, *files);
            if file.is_some() {
                dialog.front.clone_from(file);
            }
        }
    }
    search(s);
}

/// Closes the window and cancels its search; the focus goes back where it was.
pub fn close(s: &mut State, tx: &mut Tx) {
    let dialog = &mut s.find_in_files;
    let had_the_focus = dialog.has_the_focus();
    if !std::mem::take(&mut dialog.is_open) {
        return;
    }
    history::remember(s);
    kept::save(s);
    let dialog = &mut s.find_in_files;
    replace::closes(dialog);
    dialog.history = None;
    dialog.choosing = None;
    dialog.live.clear();
    dialog.selected = None;
    dialog.refusal = None;
    dialog.dragged_from = None;
    dialog.version += 1;
    if let Some(key) = dialog.return_to.take().filter(|_| had_the_focus) {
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
    kept::save(s);
}

/// Looks for the same once more: the files changed.
fn again(s: &mut State) {
    let asked = s.find_in_files.asked();
    let asked = asked.map(|asked| (Plan::of(s, &asked), asked));
    let live = &mut s.find_in_files.live;
    match (asked, &s.project) {
        (Some((plan, asked)), Some(project)) => live.start(asked, plan, LIMIT, project, &s.bell),
        _ => live.clear(),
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

/// Opens a line in the editor and closes the window, unless it is pinned.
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
            match dialog.is_pinned {
                true => history::remember(s),
                false => close(s, tx),
            }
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
    let dialog = &s.find_in_files;
    let is_read = dialog.replaces && dialog.rewrite.is_some();
    let replacement = is_read.then(|| Replacement {
        new: dialog.replacement.text.clone(),
        keeps_case: dialog.keeps_case,
    });
    find_window::show(s, asked, found, replacement);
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
        Scope::Project | Scope::Module | Scope::FileSet => Field::Query,
    });
    search(s);
}

/// The directories in the directory are looked at too, or not.
fn turn_subdirectories(s: &mut State) {
    s.find_in_files.is_flat ^= true;
    search(s);
}

/// Puts a text of several lines, or a new line, into the field of the query or of the replacement, whichever has the
/// focus: the others have one line.
fn put(s: &mut State, text: &str) -> bool {
    let dialog = &mut s.find_in_files;
    let field = match history::focused(dialog) {
        Field::Query => &mut dialog.query,
        Field::Replacement => &mut dialog.replacement,
        Field::Mask | Field::Directory => return false,
    };
    field.focused = true;
    field.insert(text);
    search(s);
    true
}

/// Whether the arrows go through the lines of the query: it has several, and the caret is not at their end yet.
fn is_among_lines(dialog: &FindInFiles, goes_down: bool) -> bool {
    let edit = match history::focused(dialog) {
        Field::Query => &dialog.query,
        Field::Replacement => &dialog.replacement,
        Field::Mask | Field::Directory => return false,
    };
    let caret = edit.focus.min(edit.text.len());
    match goes_down {
        true => edit.text[caret..].contains('\n'),
        false => edit.text[..caret].contains('\n'),
    }
}

/// A key in a field of the window, before the field takes it.
fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if choices::key(s, event) || history::key(s, event) {
        return true;
    }
    let is_plain = event.mods == Mods::NONE;
    let Mods {
        shift,
        cmd,
        ctrl,
        alt,
        ..
    } = event.mods;
    match event.key {
        Key::Down | Key::Up
            if is_plain && is_among_lines(&s.find_in_files, event.key == Key::Down) =>
        {
            return false;
        }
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
        Key::Enter if shift && (cmd || ctrl) && !alt => return put(s, "\n"),
        // The field would join the lines.
        Key::Command('v') if !shift && !alt => match history::focused(&s.find_in_files) {
            Field::Query | Field::Replacement => paste(tx),
            Field::Mask | Field::Directory => return false,
        },
        // The field would take them: Alt and a letter types a sign.
        Key::Enter => return palettes::on_key(s, event, tx),
        Key::Text(_) if event.mods.alt => return palettes::on_key(s, event, tx),
        _ => return false,
    }
    true
}

/// Pastes the text of the clipboard into the field with the focus.
fn paste(tx: &mut Tx) {
    tx.read_clipboard(|s: &mut State, content, _tx| {
        let text = content.text().replace("\r\n", "\n");
        if !text.is_empty() {
            put(s, &text);
        }
    });
}

/// The window stays beside the work, or goes with a chosen line again.
fn pin(s: &mut State) {
    let dialog = &mut s.find_in_files;
    dialog.is_pinned = !dialog.is_pinned;
    // The field keeps the focus when the window lets go of it.
    dialog.focus(history::focused(dialog));
    kept::save(s);
}

/// Whether Open in Find Window gives each search a tab of its own.
fn turn_new_tab(s: &mut State) {
    s.find_in_files.reuses_a_tab ^= true;
    kept::save(s);
}

/// An edge of the window makes it bigger or smaller; `sides`: across and down.
fn resize(s: &mut State, sides: [bool; 2], drag: &mut Drag) {
    let dialog = &mut s.find_in_files;
    let ([x, y, width, height], window) = dialog.drawn.get();
    match drag.phase {
        Phase::Down => {
            dialog.dragged_from = Some([width, height]);
            // The other edges stay where they are.
            dialog.place = Some([x, y]);
        }
        Phase::Move => {
            if let Some(from) = dialog.dragged_from {
                let travel = [drag.dx, drag.dy];
                let size = [0, 1].map(|side| match sides[side] {
                    true => (from[side] + travel[side])
                        .min(window[side] - [x, y][side])
                        .max(view::LEAST[side]),
                    false => from[side],
                });
                dialog.size = Some(size);
            }
        }
        Phase::Up => {
            let from = dialog.dragged_from.take();
            if drag.cancelled {
                dialog.size = from;
            }
            kept::save(s);
        }
    }
}

/// The line between the lines and the code is dragged.
fn split(s: &mut State, drag: &mut Drag) {
    let dialog = &mut s.find_in_files;
    match drag.phase {
        Phase::Down => drag.data = dialog.lines_height,
        Phase::Move => dialog.lines_height = (drag.data + drag.dy).max(view::LEAST_LINES),
        Phase::Up => {
            if drag.cancelled {
                dialog.lines_height = drag.data;
            }
            kept::save(s);
        }
    }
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
            kept::save(s);
        }
    }
}

/// The start of a frame: what the search said, the file of the preview. Whether the window changed.
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    // What was asked to be replaced ends without the window too.
    let mut changed = replace::poll(s, now, tx) | kept::poll(s);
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

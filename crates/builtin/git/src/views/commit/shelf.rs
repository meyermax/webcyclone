//! The tab Shelf of the window Commit (UI-27, decision 56 of docs/plans/stage-6b.md, docs/decisions/0153): the entries of
//! the stash, the newest first — the message, the branch, when in words —, each expands into its files with their
//! directories and states, read the first time. The strip and the menu of the right button have Unshelve, Unshelve and
//! Drop, Drop and Show Diff of a file, the menu the others of `crate::shelf::commands`: commands of the registry, which get
//! the selected row as their `element`. An entry that came back into the files says so; the ones that were dropped lately
//! are shown when the person wants them (G41).
//!
//! The stash is read on threads of the view: when the view is made, and when the plugin says that it may have changed
//! (`State::shelf_news`); news that come meanwhile read it again after.

use std::{
    collections::{BTreeSet, HashMap},
    rc::Rc,
    thread,
};

use jiff::{Timestamp, tz::TimeZone};
use rune::{Color, El, Key, KeyEvent, PointerHandler, Tx, TxHandler, row};
use webcyclone_plugin_api::{
    icons::{ActionIcon, Icon},
    texts::Message,
    themes::ColorRole,
};
use webcyclone_view_api::{Glyph, Look, MenuLine};

use super::{
    AROUND_ROWS, Action, Core, Picture,
    changes::{name_and_directory, nothing},
    rows::{Arrow, List, Row, escaped},
    strip,
};
use crate::{
    commit::{
        COLLAPSE_ALL, DROP_SHELVED, EXPAND_ALL, REFRESH, SHOW_SHELVED_DIFF, ShelfRequest, UNSHELVE,
        UNSHELVE_AND_DROP, commands::SHELF_KEY,
    },
    shelf::{
        ShelvedEntry, ShelvedFile, ShelvedKind, ShelvedState,
        commands::{BRANCH, COMPARE, RENAME, RESTORE, SHOW_DELETED, WITH_INDEX},
        file_row, split_row,
    },
    views::parts::Given,
};

/// The key of the list of the entries: it takes the focus of the tab.
pub const SHELF: &str = "commit-shelf";

/// The key of a row: `<id of the entry>` or `<id>:<path>`.
pub fn shelf_key(id: &str) -> String {
    escaped("shelf-row", id)
}

/// The entries of the stash, or why they are not there; `None` without a repository.
type Listing = Result<Option<Vec<ShelvedEntry>>, String>;
type Files = Result<Vec<ShelvedFile>, String>;

/// What the threads read, for the main thread.
#[derive(Default)]
pub(super) struct Data {
    entries: Option<Listing>,
    files: Vec<(String, Files)>,
}

/// What the entries are now.
pub(super) enum Entries {
    /// Not read yet.
    Reading,
    NoRepository,
    Failed(String),
    Read(Vec<ShelvedEntry>),
}

/// A row as it is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ShelfRow {
    id: String,
    /// The entry, and for a file its place among the files of the entry.
    entry: usize,
    file: Option<usize>,
}

/// What the main thread keeps of the tab.
pub(super) struct Shelf {
    pub(super) entries: Entries,
    /// The files of the entries read so far, by the id of the entry; an id is a commit and never changes.
    files: HashMap<String, Files>,
    expanded: BTreeSet<String>,
    /// The entries that were dropped lately are shown too (`State::shows_deleted`).
    shows_deleted: bool,
    pub(super) selected: Option<String>,
    pub(super) rows: Rc<Vec<ShelfRow>>,
    /// The news of the stash the tab read for last (`State::shelf_news`).
    seen_news: u64,
    is_reading: bool,
    /// News came while the entries were read.
    again: bool,
    reading_files: BTreeSet<String>,
    pub(super) zone: Option<TimeZone>,
}

impl Shelf {
    pub(super) fn new(seen_news: u64) -> Self {
        Self {
            entries: Entries::Reading,
            files: HashMap::new(),
            expanded: BTreeSet::new(),
            shows_deleted: false,
            selected: None,
            rows: Rc::default(),
            seen_news,
            is_reading: false,
            again: false,
            reading_files: BTreeSet::new(),
            zone: TimeZone::try_system().ok(),
        }
    }

    fn entry_list(&self) -> &[ShelvedEntry] {
        match &self.entries {
            Entries::Read(entries) => entries,
            _ => &[],
        }
    }

    fn make_rows(&mut self) {
        let mut rows = Vec::new();
        for (at, entry) in self.entry_list().iter().enumerate() {
            if entry.state == ShelvedState::Deleted && !self.shows_deleted {
                continue;
            }
            rows.push(ShelfRow {
                id: entry.id.clone(),
                entry: at,
                file: None,
            });
            if !self.expanded.contains(&entry.id) {
                continue;
            }
            if let Some(Ok(files)) = self.files.get(&entry.id) {
                rows.extend(files.iter().enumerate().map(|(place, file)| ShelfRow {
                    id: file_row(&entry.id, &file.path),
                    entry: at,
                    file: Some(place),
                }));
            }
        }
        self.rows = Rc::new(rows);
    }

    /// A row that is gone is selected no more.
    fn keep_the_selection(&mut self) {
        let gone = |id: &String| self.position(id).is_none();
        if self.selected.as_ref().is_some_and(gone) {
            self.selected = None;
        }
    }

    fn state_of(&self, row: &ShelfRow) -> ShelvedState {
        let entry = self.entry_list().get(row.entry);
        entry.map_or_else(Default::default, |entry| entry.state)
    }

    fn position(&self, id: &str) -> Option<usize> {
        self.rows.iter().position(|row| row.id == id)
    }

    fn selected_row(&self) -> Option<&ShelfRow> {
        let selected = self.selected.as_deref()?;
        self.rows.iter().find(|row| row.id == selected)
    }

    fn file_of(&self, row: &ShelfRow) -> Option<&ShelvedFile> {
        let entry = self.entry_list().get(row.entry)?;
        match self.files.get(&entry.id) {
            Some(Ok(files)) => files.get(row.file?),
            _ => None,
        }
    }
}

impl Core {
    /// Reads the entries on a thread; news that come meanwhile read them again after.
    pub(super) fn read_the_shelf(&self) {
        let mut shelf = self.shelf.borrow_mut();
        if shelf.is_reading {
            shelf.again = true;
            return;
        }
        shelf.is_reading = true;
        let (shared, source) = (self.shared.clone(), self.source.clone());
        thread::Builder::new()
            .name("git.view.shelf".into())
            .spawn(move || {
                if let Some(read) = shared.wait_while(source.entries()) {
                    shared.change(|data| data.entries = Some(read));
                }
            })
            .expect("a thread for the shelf");
    }

    fn read_the_files(&self, id: &str) {
        let mut shelf = self.shelf.borrow_mut();
        if shelf.files.contains_key(id) || !shelf.reading_files.insert(id.to_owned()) {
            return;
        }
        let (shared, source, id) = (self.shared.clone(), self.source.clone(), id.to_owned());
        thread::Builder::new()
            .name("git.view.shelved".into())
            .spawn(move || {
                if let Some(read) = shared.wait_while(source.files(&id)) {
                    shared.change(|data| data.files.push((id, read)));
                }
            })
            .expect("a thread for the files of an entry");
    }

    /// What the threads read is taken, and the news of the plugin are followed: the stash is read again when it may have
    /// changed; a command asked to expand or to collapse every entry.
    pub(super) fn follow_the_shelf(&self) {
        let (entries, files) = {
            let mut data = self.shared.data();
            (data.entries.take(), std::mem::take(&mut data.files))
        };
        if entries.is_some() || !files.is_empty() {
            self.touch();
            let mut shelf = self.shelf.borrow_mut();
            for (id, read) in files {
                shelf.reading_files.remove(&id);
                shelf.files.insert(id, read);
            }
            if let Some(read) = entries {
                shelf.is_reading = false;
                shelf.entries = match read {
                    Ok(None) => Entries::NoRepository,
                    Ok(Some(entries)) => Entries::Read(entries),
                    Err(problem) => Entries::Failed(problem),
                };
                // The files of an entry that is gone are no more.
                let ids = shelf.entry_list().iter().map(|entry| entry.id.clone());
                let ids: BTreeSet<String> = ids.collect();
                shelf.expanded.retain(|id| ids.contains(id));
                shelf.files.retain(|id, _| ids.contains(id));
            }
            shelf.make_rows();
            shelf.keep_the_selection();
            let again = !shelf.is_reading && std::mem::take(&mut shelf.again);
            drop(shelf);
            if again {
                self.read_the_shelf();
            }
        }
        let (news, shows_deleted) = {
            let state = self.commit.lock();
            (state.shelf_news, state.shows_deleted)
        };
        {
            let mut shelf = self.shelf.borrow_mut();
            if std::mem::replace(&mut shelf.shows_deleted, shows_deleted) != shows_deleted {
                shelf.make_rows();
                shelf.keep_the_selection();
                self.touch();
            }
        }
        let seen = std::mem::replace(&mut self.shelf.borrow_mut().seen_news, news);
        if news != seen {
            self.read_the_shelf();
        }
        match self.commit.take_shelf_request() {
            Some(ShelfRequest::ExpandAll) => self.expand_all_entries(true),
            Some(ShelfRequest::CollapseAll) => self.expand_all_entries(false),
            None => {}
        }
    }

    fn select_at(&self, at: usize) {
        let mut shelf = self.shelf.borrow_mut();
        let id = shelf.rows.get(at).map(|row| row.id.clone());
        if id.is_some() {
            shelf.selected = id;
            self.entries.show(at);
            self.touch();
        }
    }

    fn select_the_last(&self) {
        let last = self.shelf.borrow().rows.len().saturating_sub(1);
        self.select_at(last);
    }

    fn select_id(&self, id: &str) {
        let at = self.shelf.borrow().position(id);
        if let Some(at) = at {
            self.select_at(at);
        }
    }

    /// Up or down by `by` rows, stopping at the ends.
    fn step_the_shelf(&self, by: isize) {
        let at = {
            let shelf = self.shelf.borrow();
            let Some(last) = shelf.rows.len().checked_sub(1) else {
                return;
            };
            let selected = shelf.selected.as_deref();
            match selected.and_then(|id| shelf.position(id)) {
                None if by > 0 => 0,
                None => last,
                Some(at) => at.saturating_add_signed(by).min(last),
            }
        };
        self.select_at(at);
    }

    /// Expands or collapses an entry; its files are read the first time.
    fn expand_entry(&self, id: &str, expanded: bool) {
        if expanded {
            self.read_the_files(id);
        }
        let mut shelf = self.shelf.borrow_mut();
        match expanded {
            true => {
                shelf.expanded.insert(id.to_owned());
            }
            false => {
                shelf.expanded.remove(id);
                // The selected file of a collapsed entry: the entry is selected.
                let inside = |selected: &String| split_row(selected).0 == id;
                if shelf.selected.as_ref().is_some_and(inside) {
                    shelf.selected = Some(id.to_owned());
                }
            }
        }
        shelf.make_rows();
        self.touch();
    }

    fn expand_all_entries(&self, expanded: bool) {
        let ids: Vec<String> = {
            let shelf = self.shelf.borrow();
            let entries = shelf.entry_list().iter();
            entries.map(|entry| entry.id.clone()).collect()
        };
        for id in ids {
            self.expand_entry(&id, expanded);
        }
    }

    /// The selected row, and whether its entry is expanded.
    fn selected_entry(&self) -> Option<(ShelfRow, bool)> {
        let shelf = self.shelf.borrow();
        let row = shelf.selected_row()?.clone();
        let expanded = shelf.expanded.contains(&row.id);
        Some((row, expanded))
    }

    /// Enter, a double click: the difference of a file; an entry expands or collapses.
    fn activate_shelved(&self, tx: &mut Tx) {
        match self.selected_entry() {
            Some((ShelfRow { file: Some(_), .. }, _)) => self.run(SHOW_SHELVED_DIFF, tx),
            Some((row, expanded)) => self.expand_entry(&row.id, !expanded),
            None => {}
        }
    }

    fn on_key_of_the_shelf(&self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.shift {
            return false;
        }
        match &event.key {
            Key::Up => self.step_the_shelf(-1),
            Key::Down => self.step_the_shelf(1),
            Key::PageUp => self.step_the_shelf(-self.entries.page()),
            Key::PageDown => self.step_the_shelf(self.entries.page()),
            Key::Home => self.select_at(0),
            Key::End => self.select_the_last(),
            Key::Enter => self.activate_shelved(tx),
            Key::Left => match self.selected_entry() {
                None => self.step_the_shelf(1),
                // From a file to its entry.
                Some((row, _)) if row.file.is_some() => self.select_id(split_row(&row.id).0),
                Some((row, _)) => self.expand_entry(&row.id, false),
            },
            Key::Right => match self.selected_entry() {
                None => self.step_the_shelf(1),
                Some((row, _)) if row.file.is_some() => {}
                Some((row, false)) => self.expand_entry(&row.id, true),
                Some((_, true)) => self.step_the_shelf(1),
            },
            _ => return false,
        }
        true
    }

    /// The menu of the selected row: Unshelve, Unshelve and Drop, Show Diff and Compare with Local of a file, what is done with
    /// an entry, Drop. An entry that was dropped lately can only be looked at and restored (G41).
    fn menu_of_the_shelf(&self) -> Vec<MenuLine> {
        let Some((row, _)) = self.selected_entry() else {
            return Vec::new();
        };
        let item = |command: &str, key: &str, available: bool| MenuLine::Item {
            command: command.to_owned(),
            title: self.text(key),
            available,
        };
        let (is_file, shows_deleted) = (row.file.is_some(), self.shelf.borrow().shows_deleted);
        let differences = [
            item(SHOW_SHELVED_DIFF, "shelf.buttons.show-diff", is_file),
            item(COMPARE, "shelf.buttons.compare", is_file),
        ];
        let deleted = match shows_deleted {
            true => "shelf.buttons.hide-deleted",
            false => "shelf.buttons.show-deleted",
        };
        let deleted = [MenuLine::Separator, item(SHOW_DELETED, deleted, true)];
        let is_deleted = self.shelf.borrow().state_of(&row) == ShelvedState::Deleted;
        if is_deleted {
            let mut lines = vec![item(RESTORE, "shelf.buttons.restore", true)];
            lines.extend(differences);
            lines.extend(deleted);
            return lines;
        }
        let mut lines = vec![
            item(UNSHELVE, "shelf.buttons.unshelve", true),
            item(UNSHELVE_AND_DROP, "shelf.buttons.unshelve-and-drop", true),
            // What was staged is known of the whole entry.
            item(WITH_INDEX, "shelf.buttons.with-index", !is_file),
            item(BRANCH, "shelf.buttons.branch", !is_file),
        ];
        lines.extend(differences);
        lines.extend([
            MenuLine::Separator,
            item(RENAME, "shelf.buttons.rename", !is_file),
            item(DROP_SHELVED, "shelf.buttons.drop", true),
        ]);
        lines.extend(deleted);
        lines
    }

    /// The label of a row, what is muted after it, and when.
    fn texts_of(
        &self,
        given: &Given,
        shelf: &Shelf,
        row: &ShelfRow,
    ) -> (String, Option<String>, Option<String>) {
        if let Some(file) = shelf.file_of(row) {
            let shown = self.source.in_project(&file.path);
            let shown = shown.unwrap_or_else(|| file.path.clone());
            let (name, directory) = name_and_directory(&shown);
            let directory = (!directory.is_empty()).then(|| directory.to_owned());
            return (name, directory, None);
        }
        let Some(entry) = shelf.entry_list().get(row.entry) else {
            return Default::default();
        };
        let branch = entry.branch.as_ref().map(|branch| {
            given.message(&Message::new("shelf.on-branch").with("branch", branch.as_str()))
        });
        let state = match entry.state {
            ShelvedState::Shelved => None,
            ShelvedState::Unshelved => Some(given.text("shelf.unshelved")),
            ShelvedState::Deleted => Some(given.text("shelf.deleted")),
        };
        let detail: Vec<String> = [state, branch].into_iter().flatten().collect();
        let detail = (!detail.is_empty()).then(|| detail.join(", "));
        let time = shelf
            .zone
            .as_ref()
            .map(|zone| given.message(&time_words(entry.time, Timestamp::now(), zone)));
        (entry.message.clone(), detail, time)
    }

    fn shelf_row(self: &Rc<Self>, index: usize, focused: bool, look: &Look) -> El {
        let (given, shelf) = (self.given.borrow(), self.shelf.borrow());
        let Some(shown) = shelf.rows.get(index) else {
            return row();
        };
        let (label, detail, time) = self.texts_of(&given, &shelf, shown);
        let file = shelf.file_of(shown);
        let (icon, color, kind) = match file {
            Some(file) => (
                Icon::File(file.path.clone()),
                kind_color(file.kind, look),
                Some(given.text(kind_key(file.kind))),
            ),
            None => {
                let color = match shelf.state_of(shown) {
                    ShelvedState::Shelved => look.panel_text(),
                    ShelvedState::Unshelved | ShelvedState::Deleted => look.muted(),
                };
                (Icon::Action(ActionIcon::Stash), color, None)
            }
        };
        let spoken = [Some(label.clone()), kind, detail.clone(), time.clone()];
        let spoken: Vec<String> = spoken.into_iter().flatten().collect();
        let arrow = shown.file.is_none().then(|| {
            let expanded = shelf.expanded.contains(&shown.id);
            let (core, id) = (self.clone(), shown.id.clone());
            Arrow {
                key: escaped("shelf-arrow", &shown.id),
                expanded,
                press: TxHandler::any(move |_tx: &mut Tx| core.expand_entry(&id, !expanded)),
            }
        });
        let drawn = Row {
            spoken: spoken.join(", "),
            depth: usize::from(shown.file.is_some()),
            arrow,
            icon: Some(icon),
            label,
            color,
            detail,
            time,
            selected: shelf.selected.as_deref() == Some(shown.id.as_str()),
            ..Row::default()
        };
        let drawn = drawn.draw(&given, look, focused);
        let (core, id) = (self.clone(), shown.id.clone());
        let (menu_core, menu_id) = (self.clone(), shown.id.clone());
        drawn
            .on_press(TxHandler::any(move |tx: &mut Tx| {
                tx.focus(SHELF, false);
                core.select_id(&id);
                if tx.press_clicks() == 2 {
                    core.activate_shelved(tx);
                }
            }))
            .on_secondary_press_local_handler(PointerHandler::any(move |press, tx: &mut Tx| {
                tx.focus(SHELF, false);
                menu_core.select_id(&menu_id);
                let (at, lines) = (press.window(), menu_core.menu_of_the_shelf());
                if let Some(host) = &menu_core.given.borrow().host {
                    host.open_menu((at.x, at.y), lines);
                }
            }))
    }
}

/// When an entry was shelved, in words: today and yesterday with the time, an older one with its date.
pub(super) fn time_words(seconds: i64, now: Timestamp, zone: &TimeZone) -> Message {
    let Ok(when) = Timestamp::from_second(seconds) else {
        return Message::new("shelf.date").with("date", "").with("time", "");
    };
    let when = when.to_zoned_datetime(zone.clone());
    let today = now.to_zoned_datetime(zone.clone()).date();
    let two = |value: i8| format!("{value:02}");
    let time = format!("{}:{}", two(when.hour()), two(when.minute()));
    let date = when.date();
    if date == today {
        return Message::new("shelf.today").with("time", time);
    }
    if today.yesterday().is_ok_and(|yesterday| yesterday == date) {
        return Message::new("shelf.yesterday").with("time", time);
    }
    let date = format!("{}-{}-{}", date.year(), two(date.month()), two(date.day()));
    Message::new("shelf.date")
        .with("date", date)
        .with("time", time)
}

fn kind_color(kind: ShelvedKind, look: &Look) -> Color {
    look.color(match kind {
        ShelvedKind::Added => ColorRole::VcsAdded,
        ShelvedKind::Modified => ColorRole::VcsModified,
        ShelvedKind::Deleted => ColorRole::VcsDeleted,
        ShelvedKind::Renamed => ColorRole::VcsRenamed,
        ShelvedKind::Untracked => ColorRole::VcsUntracked,
    })
}

fn kind_key(kind: ShelvedKind) -> &'static str {
    match kind {
        ShelvedKind::Added => "commit.kinds.added",
        ShelvedKind::Modified => "commit.kinds.modified",
        ShelvedKind::Deleted => "commit.kinds.deleted",
        ShelvedKind::Renamed => "commit.kinds.renamed",
        ShelvedKind::Untracked => "commit.kinds.untracked",
    }
}

/// The tab, in the element of the window.
pub(super) fn view(core: &Rc<Core>, whole: El, look: &Look) -> El {
    whole.child(toolbar(core, look)).child(list(core, look))
}

/// The strip: Refresh; Unshelve, Unshelve and Drop, Drop, Show Diff; Expand All, Collapse All.
fn toolbar(core: &Rc<Core>, look: &Look) -> El {
    let (selected, is_file, has_entries, shows_deleted) = {
        let shelf = core.shelf.borrow();
        let row = shelf.selected_row();
        let is_file = row.is_some_and(|row| row.file.is_some());
        let is_there = row.is_some_and(|row| shelf.state_of(row) != ShelvedState::Deleted);
        (
            is_there,
            is_file,
            !shelf.rows.is_empty(),
            shelf.shows_deleted,
        )
    };
    let action = |command, key: &str, picture, enabled| Action {
        command,
        title: core.text(key),
        picture,
        enabled,
        on: None,
    };
    let icon = |icon: ActionIcon| Picture::Icon(Icon::Action(icon));
    let mut deleted = action(
        SHOW_DELETED,
        "shelf.buttons.show-deleted",
        Picture::Glyph(Glyph::Recent),
        true,
    );
    deleted.on = Some(shows_deleted);
    let groups = vec![
        vec![
            action(
                REFRESH,
                "shelf.buttons.refresh",
                icon(ActionIcon::Refresh),
                true,
            ),
            deleted,
        ],
        vec![
            action(
                UNSHELVE,
                "shelf.buttons.unshelve",
                Picture::Glyph(Glyph::TakeOut),
                selected,
            ),
            action(
                UNSHELVE_AND_DROP,
                "shelf.buttons.unshelve-and-drop",
                Picture::Glyph(Glyph::TakeOutAndDrop),
                selected,
            ),
            action(
                DROP_SHELVED,
                "shelf.buttons.drop",
                Picture::Glyph(Glyph::Drop),
                selected,
            ),
            action(
                SHOW_SHELVED_DIFF,
                "shelf.buttons.show-diff",
                Picture::Glyph(Glyph::Compare),
                is_file,
            ),
        ],
        vec![
            action(
                EXPAND_ALL,
                "shelf.buttons.expand-all",
                icon(ActionIcon::ExpandAll),
                has_entries,
            ),
            action(
                COLLAPSE_ALL,
                "shelf.buttons.collapse-all",
                icon(ActionIcon::CollapseAll),
                has_entries,
            ),
        ],
    ];
    let label = core.text("shelf.toolbar");
    strip(core, "shelf-toolbar", label, groups, look)
}

/// The entries, or why there are none.
fn list(core: &Rc<Core>, look: &Look) -> El {
    let given = core.given.borrow().clone();
    let shelf = core.shelf.borrow();
    let empty = match &shelf.entries {
        Entries::Reading => Some(given.text("shelf.loading")),
        Entries::NoRepository => Some(given.text("shelf.no-repository")),
        Entries::Failed(problem) => {
            Some(given.message(&Message::new("shelf.failed").with("reason", problem.as_str())))
        }
        Entries::Read(_) if shelf.rows.is_empty() => Some(given.text("shelf.empty")),
        Entries::Read(_) => None,
    };
    if let Some(words) = empty {
        return nothing(core, SHELF, SHELF_KEY, words, look);
    }
    let rows = shelf.rows.clone();
    let (rows_core, keys_core, rows_look) = (core.clone(), core.clone(), look.clone());
    let list = List {
        key: SHELF,
        role: "tree",
        label: given.text("shelf.list"),
        contexts: vec![SHELF_KEY],
        place: &core.entries,
        look,
    };
    let list = list.draw(
        rows.len(),
        move |index| {
            let row = rows.get(index);
            row.map_or_else(String::new, |row| shelf_key(&row.id))
        },
        move |index, focused| rows_core.shelf_row(index, focused, &rows_look),
        (core.version.get(), look.id.clone(), look.dark),
        move |event, tx| keys_core.on_key_of_the_shelf(event, tx),
    );
    given.scroll_bar(list, false, look).my(AROUND_ROWS)
}

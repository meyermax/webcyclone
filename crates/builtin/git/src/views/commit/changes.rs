//! The tab Commit of the window Commit: the strip of buttons, the changes with a flag for every file, directory and
//! section, Amend, the message, Commit and Commit and Push, and what the last commit said (UI-27, docs/decisions/0058,
//! 0153).
//!
//! The changes are a list by default — in each section its files by name, each with its directory beside it — and the
//! button Group by Directory shows them under their directories (decision 58 of docs/plans/stage-6b.md). Every button and
//! every item of the menu of the right button runs a command of the registry (UI-4); the keys of the commands are the ones
//! of the keymap data where it has them (`crate::keys`).
//!
//! Keys, as in the tree of the project: Up and Down go through the rows, Left collapses or goes to the parent, Right
//! expands, Page Up and Page Down go by what is in sight, Home and End to the ends, Space checks or unchecks the row, Enter
//! shows the difference of a file with the flags of its groups, or expands a directory.

use std::{collections::BTreeSet, rc::Rc, sync::Arc};

use rune::{
    Color, El, Key, KeyEvent, KeyHandler, PointerHandler, ScrollSpec, TextEdit, TextStyle, Tx,
    TxHandler, col, row, text, text_input,
};
use webcyclone_plugin_api::{
    icons::{ActionIcon, Icon},
    texts::Message,
    themes::ColorRole,
};
use webcyclone_view_api::{
    Glyph, Look, MenuLine,
    controls::{self, Face},
};

use super::{
    AROUND_ROWS, Action, Core, Picture,
    rows::{Arrow, List, Row as Drawn, escaped},
    strip,
};
use crate::{
    commit::{
        COLLAPSE_ALL, COMMIT, COMMIT_AND_PUSH, Change, Check, EXPAND_ALL, GROUP_BY_DIRECTORY,
        JUMP_TO_SOURCE, Kind, NoAmend, REFRESH, ROLLBACK, Row, RowKind, Rows, SELECT_OPENED_FILE,
        SHELVE, SHOW_COMMIT_DIFF, SHOW_IGNORED, Said, Section, State, TOGGLE_AMEND, Tree,
        amended::{CHOOSE, Earlier},
        by_an_agent::WRITE_MESSAGE,
        checks::{self, Finding, Step},
        commands::CHANGES_KEY,
        form::{REFORMAT, Remark, remarks},
        lists::{self, Lists},
        message::{EDIT_LAST, HISTORY, TOGGLE_HOOKS},
        selected::{COPY_PATH, COPY_RELATIVE_PATH, DELETE, FOLLOW, PREVIEW, SHOW_HISTORY},
    },
    diff::DiffKey,
    failure::Reason,
    files::{ADD_SELECTED, EXCLUDE_SELECTED, IGNORE_SELECTED},
    merge::commands::RESOLVE,
    patch::{COPY, CREATE},
    repository::Operation,
    shelf::commands::SAVE,
    views::parts::{BOX, Given, SMALL_TEXT, Tool, checkbox, flag, small},
};

/// Trusts the project (the command of the core): the hooks of the repository may run then.
const TRUST: &str = "app.trust-project";

/// The key of the list of the changes: it takes the focus of the tab.
pub const CHANGES: &str = "commit-changes";
/// The key of the words that open the window with the conflicts (GT-154).
pub const RESOLVE_KEY: &str = "commit-resolve";
/// The key of the field of the message.
pub const MESSAGE: &str = "commit-message";
/// The keys of the flag Amend, of the two buttons and of what the last commit said.
pub const AMEND: &str = "commit-amend";
/// The key of what says which commit the next one joins (G38).
pub const JOINS: &str = "commit-joins";
/// The key of what is not right in the message (G39).
pub const REMARKS: &str = "commit-remarks";
/// The key of the flag of the hooks (G7).
pub const HOOKS: &str = "commit-hooks";
/// The key of the flags of what is done before a commit, and of what it found (G40).
pub const CHECKS: &str = "commit-checks";
pub const FOUND: &str = "commit-found";
pub const COMMIT_BUTTON: &str = "commit-commit";
pub const AND_PUSH: &str = "commit-and-push";
pub const SAID: &str = "commit-said";
/// The button that asks an agent for the message (L36).
pub const WRITE: &str = "commit-write";

/// The height of the field of the message, about four lines, and of a line in it.
const FIELD: f32 = 92.;
const MESSAGE_LINE: f32 = 20.;
/// The height of the line that says how many changes are chosen, and of Amend.
const COUNT: f32 = 28.4;
const AMEND_LINE: f32 = 21.;
/// The most of the words of git that are in sight at once.
const WORDS: f32 = 160.;

/// The key of a row, by its id in the state of the plugin.
pub fn change_key(id: &str) -> String {
    escaped("commit-row", id)
}

/// The key of the flag of a row.
pub fn check_key(id: &str) -> String {
    escaped("commit-check", id)
}

/// What the buttons, the items of the menu and the flag Amend can do now.
struct Can {
    refresh: bool,
    roll_back: bool,
    diff: bool,
    source: bool,
    shelve: bool,
    has_chosen: bool,
    changes: bool,
    grouped: bool,
    /// The section of the ignored files is wanted (G6).
    ignored: bool,
    /// The difference follows the selection, and the row is about files (G38).
    previews: bool,
    has_paths: bool,
    /// The row is one file or one directory that the last commit has.
    has_a_history: bool,
    /// The row of a changelist, and whether it has files that can go into another one (G37).
    of_a_list: Option<OfAList>,
    can_move: bool,
    /// The row is about changes, and not about what git leaves out (G42).
    has_changes: bool,
    can_delete: bool,
    /// The row has files to add to git, and ones to ignore.
    add: bool,
    ignore: bool,
    no_amend: Option<NoAmend>,
    amend: bool,
    writing: bool,
    /// What the next commit joins (GT-47).
    joins: Option<Earlier>,
    without_hooks: bool,
    /// What is done before a commit; `None`: its flags are not shown (G40).
    steps: Option<BTreeSet<Step>>,
}

/// What a changelist can do.
struct OfAList {
    is_active: bool,
    is_first: bool,
}

impl Can {
    fn of(state: &mut State) -> Self {
        let has_changes = state.tree.as_ref().is_some_and(|tree| !tree.is_empty());
        let locked = state.is_locked();
        let at_cursor: Vec<Change> = state.changes_at_cursor();
        let file = state
            .cursor
            .as_deref()
            .and_then(|cursor| cursor.strip_prefix("file:"))
            .and_then(|path| at_cursor.iter().find(|change| change.in_project == path));
        let cursor = state.cursor.as_deref();
        let file = file.or_else(|| state.change_elsewhere(cursor?));
        let is_tracked = |change: &Change| change.kind != Kind::Untracked;
        let has_tracked = state
            .tree
            .as_ref()
            .is_some_and(|tree| tree.changes().iter().any(is_tracked));
        let has_chosen = !state.chosen_changes().is_empty();
        let is_ignored = |cursor: &str| cursor.starts_with("ignored:");
        let is_a_row_of_files = state
            .cursor
            .as_deref()
            .is_some_and(|cursor| !cursor.starts_with("section:"));
        let has_new = at_cursor.iter().any(|change| !is_tracked(change));
        let has_difference = |change: &&Change| !change.in_project.ends_with('/');
        Self {
            refresh: state.repository == Some(true),
            roll_back: at_cursor.iter().any(is_tracked) && !locked,
            diff: file.filter(has_difference).is_some(),
            source: file
                .filter(has_difference)
                .is_some_and(|change| change.kind != Kind::Deleted),
            shelve: (has_tracked || has_chosen) && !locked,
            has_chosen: has_chosen && !locked,
            changes: has_changes || !state.elsewhere().is_empty(),
            grouped: state.grouped,
            ignored: state.show_ignored,
            previews: state.previews,
            has_paths: !state.paths_at_cursor().is_empty(),
            has_a_history: state.path_with_a_history().is_some(),
            has_changes: !at_cursor.is_empty(),
            can_move: at_cursor.iter().any(is_tracked),
            of_a_list: state.cursor.as_deref().and_then(|cursor| {
                let list = state.lists.at(cursor)?;
                (list.row() == cursor).then(|| OfAList {
                    is_active: state.lists.is_active(list.id),
                    is_first: list.id == state.lists.all()[0].id,
                })
            }),
            can_delete: state.cursor.as_deref().is_some_and(is_ignored)
                || is_a_row_of_files && at_cursor.iter().any(|it| it.kind != Kind::Deleted),
            add: has_new || state.cursor.as_deref().is_some_and(is_ignored),
            ignore: has_new,
            no_amend: state.no_amend(),
            amend: state.amend,
            writing: state.writing,
            joins: state.amend_of.clone(),
            without_hooks: state.without_hooks,
            steps: state.shows_steps.then(|| state.steps.clone()),
        }
    }
}

/// The name of a path of the project and its directory from the root of the project: `a.ts` and `src/core`; a directory
/// of untracked files keeps its `/`.
pub(super) fn name_and_directory(path: &str) -> (String, &str) {
    let trimmed = path.trim_end_matches('/');
    let (directory, name) = match trimmed.rsplit_once('/') {
        Some((directory, name)) => (directory, name),
        None => ("", trimmed),
    };
    let name = match path.ends_with('/') {
        true => format!("{name}/"),
        false => name.to_owned(),
    };
    (name, directory)
}

pub(super) fn kind_color(kind: &Kind, look: &Look) -> Color {
    look.color(match kind {
        Kind::Added => ColorRole::VcsAdded,
        Kind::Modified => ColorRole::VcsModified,
        Kind::Deleted => ColorRole::VcsDeleted,
        Kind::Renamed { .. } => ColorRole::VcsRenamed,
        Kind::Untracked => ColorRole::VcsUntracked,
        Kind::Conflicted => ColorRole::VcsConflicted,
    })
}

/// What the color of a file says, in words, for whoever does not see it.
pub(super) fn kind_key(kind: &Kind) -> &'static str {
    match kind {
        Kind::Added => "commit.kinds.added",
        Kind::Modified => "commit.kinds.modified",
        Kind::Deleted => "commit.kinds.deleted",
        Kind::Renamed { .. } => "commit.kinds.renamed",
        Kind::Untracked => "commit.kinds.untracked",
        Kind::Conflicted => "commit.kinds.conflicted",
    }
}

/// The label of a row and what is shown muted after it.
pub(super) fn label_of(
    given: &Given,
    row: &Row,
    (tree, lists): (&Tree, &Lists),
    grouped: bool,
) -> (String, Option<String>) {
    let files = |count: usize| {
        Some(given.message(&match count {
            1 => Message::new("commit.one-file"),
            count => Message::new("commit.files").with("count", count.to_string()),
        }))
    };
    match &row.what {
        RowKind::Section(Section::Changes) => {
            let list = lists.at(&row.id);
            let name = list.map(|list| list.name.clone());
            let name = name.filter(|name| !name.is_empty());
            let files = files(row.files);
            let is_active = list.is_some_and(|list| lists.is_active(list.id));
            let detail = match lists.are_several() && is_active {
                true => {
                    files.map(|files| format!("{files}, {}", given.text("commit.lists.active")))
                }
                false => files,
            };
            (name.unwrap_or_else(|| given.text("commit.changes")), detail)
        }
        RowKind::Section(section) => {
            let key = match section {
                Section::Conflicts => "commit.conflicts",
                Section::Changes => "commit.changes",
                Section::Untracked => "commit.untracked",
                Section::Amended => "commit.amended-files",
                Section::Ignored => "commit.ignored",
            };
            (given.text(key), files(row.files))
        }
        RowKind::Directory { name } => (format!("{name}/"), files(row.files)),
        RowKind::Repository { name, waits } => {
            let detail = match waits {
                true => Some(given.text("repositories.waits")),
                false => files(row.files),
            };
            (name.clone(), detail)
        }
        // Its section says the repository: the directory is the one in it.
        RowKind::Elsewhere { change } => label_of_path(given, change, &change.path, false),
        RowKind::Ignored { path } => {
            let (name, directory) = name_and_directory(path);
            (name, (!directory.is_empty()).then(|| directory.to_owned()))
        }
        RowKind::Amended { change } => label_of_change(given, change, false),
        RowKind::File { change } => label_of_change(given, &tree.changes()[*change], grouped),
    }
}

/// The name of a changed file, and muted after it its directory and where it came from.
fn label_of_change(given: &Given, change: &Change, grouped: bool) -> (String, Option<String>) {
    label_of_path(given, change, &change.in_project, grouped)
}

fn label_of_path(
    given: &Given,
    change: &Change,
    path: &str,
    grouped: bool,
) -> (String, Option<String>) {
    let (name, directory) = name_and_directory(path);
    let renamed = match &change.kind {
        Kind::Renamed { from } => {
            let from = Message::new("commit.renamed-from").with("path", from.as_str());
            Some(given.message(&from))
        }
        _ => None,
    };
    // In the list the directory is beside the name; in the tree it is the row above.
    let directory = (!grouped && !directory.is_empty()).then_some(directory);
    let detail = match (directory, renamed) {
        (Some(directory), Some(renamed)) => Some(format!("{directory}  {renamed}")),
        (Some(directory), None) => Some(directory.to_owned()),
        (None, renamed) => renamed,
    };
    (name, detail)
}

impl Core {
    /// The state of the plugin changed: the row a command selected comes into sight.
    pub(super) fn follow_the_changes(&self) {
        let (reveal, at) = {
            let mut state = self.commit.lock();
            let rows = state.rows();
            let cursor = state.cursor.as_deref();
            (
                state.reveal,
                cursor.and_then(|cursor| rows.position(cursor)),
            )
        };
        if self.revealed.replace(reveal) != reveal
            && let Some(at) = at
        {
            self.changes.center(at);
        }
    }

    /// The rows and where the cursor is among them.
    fn rows(&self) -> (Arc<Rows>, Option<usize>) {
        let mut state = self.commit.lock();
        let rows = state.rows();
        let at = state.cursor.as_deref();
        let at = at.and_then(|cursor| rows.position(cursor));
        (rows, at)
    }

    fn go_to(&self, index: usize, rows: &Rows) {
        if let Some(row) = rows.rows.get(index) {
            self.commit.set_cursor(Some(row.id.clone()));
            self.changes.show(index);
            self.follow_the_cursor();
        }
    }

    fn has_a_conflict(&self, change: usize) -> bool {
        let tree = self.commit.lock().tree.clone().unwrap_or_default();
        let change = tree.changes().get(change);
        change.is_some_and(|change| change.kind == Kind::Conflicted)
    }

    /// The preview shows the file the person went to.
    fn follow_the_cursor(&self) {
        if self.commit.lock().previews {
            self.given.borrow().run(FOLLOW);
        }
    }

    /// Home and End, from wherever the cursor is.
    fn go_to_the_end(&self, last: bool) {
        let (rows, _) = self.rows();
        let end = if last { rows.rows.len() } else { 1 };
        self.go_to(end.saturating_sub(1), &rows);
    }

    /// Up or down by `by` rows, stopping at the ends.
    fn step(&self, by: isize) {
        let (rows, at) = self.rows();
        let Some(last) = rows.rows.len().checked_sub(1) else {
            return;
        };
        let index = match at {
            None if by > 0 => 0,
            None => last,
            Some(at) => at.saturating_add_signed(by).min(last),
        };
        self.go_to(index, &rows);
    }

    /// Left: collapses an expanded section or directory, else goes to the one it is in.
    fn left(&self) {
        let (rows, at) = self.rows();
        let Some(at) = at else {
            return self.step(1);
        };
        let row = &rows.rows[at];
        if row.expanded && !row.what.is_leaf() {
            return self.commit.set_expanded(&row.id, false);
        }
        let mut above = rows.rows[..at].iter();
        if let Some(parent) = above.rposition(|above| above.depth + 1 == row.depth) {
            self.go_to(parent, &rows);
        }
    }

    /// Right: expands a collapsed section or directory, else goes into it.
    fn right(&self) {
        let (rows, at) = self.rows();
        let Some(at) = at else {
            return self.step(1);
        };
        let row = &rows.rows[at];
        match (&row.what, row.expanded) {
            (what, _) if what.is_leaf() => {}
            (_, false) => self.commit.set_expanded(&row.id, true),
            (_, true) => self.go_to(at + 1, &rows),
        }
    }

    /// Enter, a double click: the difference of a file, with the flags of its groups; a directory expands or collapses.
    fn confirm(&self, tx: &mut Tx) {
        let (rows, at) = self.rows();
        let Some(row) = at.map(|at| &rows.rows[at]) else {
            return;
        };
        match &row.what {
            // The merge of the file, where both sides are.
            RowKind::File { change } if self.has_a_conflict(*change) => self.run(RESOLVE, tx),
            RowKind::File { .. } | RowKind::Elsewhere { .. } => {
                match self.source.opens_the_source() {
                    true => self.run(JUMP_TO_SOURCE, tx),
                    false => self.run(SHOW_COMMIT_DIFF, tx),
                }
            }
            RowKind::Ignored { .. } => {}
            RowKind::Amended { change } => {
                let last = self.commit.lock().last_commit.clone();
                if let Some(last) = last {
                    let from = match &change.kind {
                        Kind::Renamed { from } => Some(from.clone()),
                        _ => None,
                    };
                    let key = DiffKey::in_commit(&last.id, change.path.as_str(), from);
                    self.source.show_difference(&key);
                }
            }
            _ => self.commit.set_expanded(&row.id, !row.expanded),
        }
    }

    fn on_key_of_the_changes(&self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.shift {
            return false;
        }
        match &event.key {
            Key::Up => self.step(-1),
            Key::Down => self.step(1),
            Key::Left => self.left(),
            Key::Right => self.right(),
            Key::PageUp => self.step(-self.changes.page()),
            Key::PageDown => self.step(self.changes.page()),
            Key::Home => self.go_to_the_end(false),
            Key::End => self.go_to_the_end(true),
            Key::Enter => self.confirm(tx),
            // Checks or unchecks the row the person is on.
            Key::Text(text) if text == " " => {
                let (rows, at) = self.rows();
                if let Some(at) = at {
                    self.commit.toggle(&rows.rows[at].id);
                }
            }
            _ => return false,
        }
        true
    }

    /// The lines of the menu of the selected row: Show Diff and Jump to Source of a file, what git does with new files
    /// where there are some, then Rollback and Shelve, then Show Ignored Files, Preview Diff and Refresh; gray where there is nothing to
    /// do.
    fn menu_of_the_changes(&self) -> Vec<MenuLine> {
        let can = Can::of(&mut self.commit.lock());
        let item = |command: &str, key: &str, available: bool| MenuLine::Item {
            command: command.to_owned(),
            title: self.text(key),
            available,
        };
        let mut lines = vec![
            item(SHOW_COMMIT_DIFF, "commit.buttons.show-diff", can.diff),
            item(JUMP_TO_SOURCE, "commit.buttons.jump-to-source", can.source),
            item(
                SHOW_HISTORY,
                "commit.buttons.show-history",
                can.has_a_history,
            ),
            MenuLine::Separator,
        ];
        if can.add {
            lines.push(item(ADD_SELECTED, "commit.buttons.add", true));
            let ignore = [
                item(IGNORE_SELECTED, "commit.buttons.ignore", true),
                item(EXCLUDE_SELECTED, "commit.buttons.exclude", true),
            ];
            lines.extend(ignore.into_iter().filter(|_| can.ignore));
            lines.push(MenuLine::Separator);
        }
        let ignored = match can.ignored {
            true => "commit.buttons.hide-ignored",
            false => "commit.buttons.show-ignored",
        };
        let preview = match can.previews {
            true => "commit.buttons.no-preview",
            false => "commit.buttons.preview",
        };
        lines.extend([
            item(ROLLBACK, "commit.buttons.rollback", can.roll_back),
            item(SHELVE, "commit.buttons.shelve", can.shelve),
            item(SAVE, "commit.buttons.save", can.has_chosen),
        ]);
        lines.push(MenuLine::Separator);
        lines.extend(can.of_a_list.into_iter().flat_map(|of| {
            [
                item(
                    lists::SET_ACTIVE,
                    "commit.buttons.set-active",
                    !of.is_active,
                ),
                item(lists::EDIT, "commit.buttons.edit-list", true),
                item(lists::DELETE, "commit.buttons.delete-list", !of.is_first),
            ]
        }));
        lines.extend([
            item(lists::MOVE, "commit.buttons.move-to-list", can.can_move),
            item(lists::NEW, "commit.buttons.new-list", true),
            MenuLine::Separator,
            item(CREATE, "commit.buttons.create-patch", can.has_changes),
            item(COPY, "commit.buttons.copy-patch", can.has_changes),
            MenuLine::Separator,
            item(DELETE, "commit.buttons.delete", can.can_delete),
            MenuLine::Separator,
            MenuLine::Submenu {
                name: "copy-path".into(),
                title: self.text("commit.buttons.copy-path"),
                lines: vec![
                    item(COPY_PATH, "commit.buttons.absolute-path", can.has_paths),
                    item(
                        COPY_RELATIVE_PATH,
                        "commit.buttons.path-from-root",
                        can.has_paths,
                    ),
                ],
            },
            MenuLine::Separator,
            item(SHOW_IGNORED, ignored, true),
            item(PREVIEW, preview, can.changes),
            item(REFRESH, "commit.buttons.refresh", can.refresh),
        ]);
        lines
    }
}

/// What the rows are drawn with: the same for all of them.
struct Drawing {
    core: Rc<Core>,
    given: Given,
    look: Look,
    rows: Arc<Rows>,
    tree: Arc<Tree>,
    lists: Lists,
    cursor: Option<String>,
    grouped: bool,
    locked: bool,
    /// The repository of the window, while there are changes of others.
    here: Option<String>,
}

impl Drawing {
    fn row(self: &Rc<Self>, index: usize, focused: bool) -> El {
        let Some(shown) = self.rows.rows.get(index) else {
            return row();
        };
        let (given, look) = (&self.given, &self.look);
        let (label, detail) = label_of(given, shown, (&self.tree, &self.lists), self.grouped);
        // The sections of the repository of the window say which one it is, as the others do.
        let detail = match (&shown.what, &self.here) {
            (
                RowKind::Section(Section::Conflicts | Section::Changes | Section::Untracked),
                Some(here),
            ) => detail.map(|detail| format!("{detail}, {here}")),
            _ => detail,
        };
        let (icon, color, description, locked) = match &shown.what {
            RowKind::Section(section) => {
                let of_git = matches!(section, Section::Changes | Section::Conflicts);
                let locked = self.locked && of_git;
                (None, look.panel_text(), None, locked)
            }
            RowKind::Directory { .. } => {
                let color = look.panel_text();
                (Some(Icon::Directory), color, None, self.locked)
            }
            RowKind::Repository { .. } => (None, look.panel_text(), None, false),
            RowKind::Ignored { path } => {
                let icon = match path.ends_with('/') {
                    true => Icon::Directory,
                    false => Icon::File(path.clone()),
                };
                let kind = given.text("commit.kinds.ignored");
                let color = look.color(ColorRole::VcsIgnored);
                (Some(icon), color, Some(kind), true)
            }
            RowKind::File { .. } | RowKind::Amended { .. } | RowKind::Elsewhere { .. } => {
                let (change, is_of_another) = match &shown.what {
                    RowKind::Amended { change } | RowKind::Elsewhere { change } => (change, true),
                    RowKind::File { change } => (&self.tree.changes()[*change], false),
                    _ => return row(),
                };
                let icon = match change.in_project.ends_with('/') {
                    true => Icon::Directory,
                    false => Icon::File(change.in_project.clone()),
                };
                let kind = given.text(kind_key(&change.kind));
                let description = match &detail {
                    Some(detail) => format!("{kind}, {detail}"),
                    None => kind,
                };
                let locked = self.locked && change.kind != Kind::Untracked && !is_of_another;
                let color = kind_color(&change.kind, look);
                (Some(icon), color, Some(description), locked)
            }
        };
        let has_flag = !matches!(
            shown.what,
            RowKind::Ignored { .. }
                | RowKind::Section(Section::Ignored)
                | RowKind::Repository { waits: true, .. }
        );
        let arrow = (!shown.what.is_leaf()).then(|| {
            let (core, id, expanded) = (self.core.clone(), shown.id.clone(), shown.expanded);
            Arrow {
                key: escaped("commit-arrow", &shown.id),
                expanded,
                press: TxHandler::any(move |_tx: &mut Tx| core.commit.set_expanded(&id, !expanded)),
            }
        });
        let is_of_the_conflicts = shown.what == RowKind::Section(Section::Conflicts);
        let drawn = Drawn {
            spoken: label.clone(),
            description,
            depth: shown.depth,
            arrow,
            flag: has_flag.then(|| self.flag(shown, locked)),
            icon,
            label,
            color,
            // The active one of several lists stands out.
            strong: matches!(shown.what, RowKind::Section(_) | RowKind::Repository { .. })
                && self
                    .lists
                    .at(&shown.id)
                    .is_none_or(|list| self.lists.is_active(list.id)),
            detail,
            act: is_of_the_conflicts.then(|| self.resolve()),
            selected: self.cursor.as_deref() == Some(shown.id.as_str()),
            ..Drawn::default()
        };
        let drawn = drawn.draw(given, look, focused);
        let (core, id) = (self.core.clone(), shown.id.clone());
        let (menu_core, menu_id) = (self.core.clone(), shown.id.clone());
        drawn
            .on_press(TxHandler::any(move |tx: &mut Tx| {
                tx.focus(CHANGES, false);
                core.commit.set_cursor(Some(id.clone()));
                core.follow_the_cursor();
                if tx.press_clicks() == 2 {
                    core.confirm(tx);
                }
            }))
            .on_secondary_press_local_handler(PointerHandler::any(move |press, tx: &mut Tx| {
                tx.focus(CHANGES, false);
                menu_core.commit.set_cursor(Some(menu_id.clone()));
                let (at, lines) = (press.window(), menu_core.menu_of_the_changes());
                if let Some(host) = &menu_core.given.borrow().host {
                    host.open_menu((at.x, at.y), lines);
                }
            }))
    }

    /// The words beside the files with conflicts that open the window with them (GT-154).
    fn resolve(&self) -> El {
        let (given, look) = (&self.given, &self.look);
        let title = given.text("commit.resolve");
        let run = given.clone();
        row()
            .key(RESOLVE_KEY)
            .role("button")
            .label(title.clone())
            .help(given.tooltip(&given.text("commands.resolve-conflicts"), RESOLVE))
            .px(4.)
            .radius(4.)
            .center_y()
            .shrink_by(0.)
            .hover(look.hover())
            .child(small(title, look.accent()).nowrap().a11y_hidden())
            .on_press(TxHandler::any(move |tx: &mut Tx| {
                tx.focus(CHANGES, false);
                run.run(RESOLVE);
            }))
    }

    /// The flag of a row; while a merge or a rebase waits git commits every change, and the flags are locked.
    fn flag(&self, shown: &Row, locked: bool) -> El {
        let said = self.given.text(match shown.check {
            Check::Checked => "commit.checked",
            Check::Unchecked => "commit.unchecked",
            Check::Partial => "commit.partial",
        });
        let flag = checkbox(
            flag(&self.given, shown.check, !locked, BOX, &self.look),
            shown.check,
        );
        let flag = flag.key(check_key(&shown.id)).label(said);
        if locked {
            return flag.disabled(true);
        }
        let (commit, id) = (self.core.commit.clone(), shown.id.clone());
        // The press leaves the focus in the list: Space goes on to act on the selected row.
        flag.keyboard_focus_only()
            .tab_index(-1)
            .on_press(TxHandler::any(move |_tx: &mut Tx| commit.toggle(&id)))
    }
}

/// The tab, in the element of the window.
pub(super) fn view(core: &Rc<Core>, message: &TextEdit, whole: El, look: &Look) -> El {
    let (can, busy, operation, said, rows) = {
        let mut state = core.commit.lock();
        (
            Can::of(&mut state),
            state.busy,
            state.operation,
            state.said.clone(),
            state.rows(),
        )
    };
    let given = core.given.borrow().clone();
    let only_message = core.commit.lock().only_message;
    let count = match (busy, can.amend) {
        (false, true) if only_message => given.text("commit.only-message"),
        (true, true) => given.text("commit.amending"),
        (true, false) => given.text("commit.committing"),
        _ => given.message(
            &Message::new("commit.chosen")
                .with("chosen", rows.chosen.to_string())
                .with("total", rows.total.to_string()),
        ),
    };
    let mut whole = whole
        .child(toolbar(core, &can, look))
        .child(list(core, &given, look));
    if operation.is_some() {
        whole = whole.child(
            small(
                given.text("commit.operation"),
                look.color(ColorRole::Warning),
            )
            .key("commit-operation")
            .role("note")
            .wrap()
            .px(8.)
            .py(4.),
        );
    }
    whole
        .child(
            // What comes and goes around the message has a key each: an element without one is known by its place among the
            // others.
            row()
                .key("commit-count-line")
                .w_full()
                .h(COUNT)
                .px(8.)
                .center_y()
                .border_sides([1., 0., 0., 0.], look.border())
                .child(
                    small(count, look.muted())
                        .key("commit-count")
                        .role("status")
                        .truncate(),
                ),
        )
        .child(amend(core, &given, &can, look))
        .children(can.steps.as_ref().map(|on| steps(core, &given, on, look)))
        .child(field(core, &given, message, look))
        .children(remarks_of(core, &given, message, look))
        .child(buttons(core, &given, busy, can.amend, operation, look))
        .children(said.map(|said| said_block(core, &given, said, look)))
}

/// The strip of buttons under the title (UI-27, as on the picture of the owner): Refresh, Rollback, Show Diff, Shelve;
/// Group by Directory, Select Opened File; Expand All, Collapse All. There is room for no more of them in a window as wide
/// as it is at first: Show Ignored Files and Preview Diff are in the menu of the rows.
fn toolbar(core: &Rc<Core>, can: &Can, look: &Look) -> El {
    let action = |command, key: &str, picture, enabled| Action {
        command,
        title: core.text(key),
        picture,
        enabled,
        on: None,
    };
    let icon = |icon: ActionIcon| Picture::Icon(Icon::Action(icon));
    let mut grouping = action(
        GROUP_BY_DIRECTORY,
        "commit.buttons.group-by-directory",
        Picture::Glyph(Glyph::Directories),
        can.changes,
    );
    grouping.on = Some(can.grouped);
    let groups = vec![
        vec![
            action(
                REFRESH,
                "commit.buttons.refresh",
                icon(ActionIcon::Refresh),
                can.refresh,
            ),
            action(
                ROLLBACK,
                "commit.buttons.rollback",
                Picture::Glyph(Glyph::Undo),
                can.roll_back,
            ),
            action(
                SHOW_COMMIT_DIFF,
                "commit.buttons.show-diff",
                Picture::Glyph(Glyph::Compare),
                can.diff,
            ),
            action(
                SHELVE,
                "commit.buttons.shelve",
                icon(ActionIcon::Stash),
                can.shelve,
            ),
        ],
        vec![
            grouping,
            action(
                SELECT_OPENED_FILE,
                "commit.buttons.select-opened-file",
                icon(ActionIcon::Locate),
                can.changes,
            ),
        ],
        vec![
            action(
                EXPAND_ALL,
                "commit.buttons.expand-all",
                icon(ActionIcon::ExpandAll),
                can.changes,
            ),
            action(
                COLLAPSE_ALL,
                "commit.buttons.collapse-all",
                icon(ActionIcon::CollapseAll),
                can.changes,
            ),
        ],
    ];
    let label = core.text("commit.toolbar");
    strip(core, "commit-toolbar", label, groups, look)
}

/// The changes, or why there are none.
fn list(core: &Rc<Core>, given: &Given, look: &Look) -> El {
    let (drawing, seen) = {
        let mut state = core.commit.lock();
        let empty = match (state.repository, &state.tree) {
            (Some(false), _) => Some("commit.no-repository"),
            (_, None) => Some("commit.loading"),
            (_, Some(tree))
                if tree.is_empty() && state.elsewhere().is_empty() && !state.shows_ignored() =>
            {
                Some("commit.no-changes")
            }
            _ => None,
        };
        if let Some(key) = empty {
            return nothing(core, CHANGES, CHANGES_KEY, given.text(key), look);
        }
        let drawing = Drawing {
            core: core.clone(),
            given: given.clone(),
            look: look.clone(),
            rows: state.rows(),
            tree: state.tree.clone().unwrap_or_default(),
            lists: state.lists.clone(),
            cursor: state.cursor.clone(),
            grouped: state.grouped,
            locked: state.is_locked(),
            here: state.here().map(str::to_owned),
        };
        (Rc::new(drawing), core.commit.signal().seen())
    };
    let (rows, keys_core) = (drawing.rows.clone(), core.clone());
    let list = List {
        key: CHANGES,
        role: "tree",
        label: given.text("commit.list"),
        contexts: vec![CHANGES_KEY],
        place: &core.changes,
        look,
    };
    let list = list.draw(
        rows.rows.len(),
        move |index| {
            let row = rows.rows.get(index);
            row.map_or_else(String::new, |row| change_key(&row.id))
        },
        move |index, focused| drawing.row(index, focused),
        (seen, look.id.clone(), look.dark),
        move |event, tx| keys_core.on_key_of_the_changes(event, tx),
    );
    given.scroll_bar(list, false, look).my(AROUND_ROWS)
}

/// Words in the place of a list that has no rows; the focus of the tab is there.
pub(super) fn nothing(
    core: &Rc<Core>,
    key: &'static str,
    context: &'static str,
    words: String,
    look: &Look,
) -> El {
    let place = match key {
        CHANGES => &core.changes,
        _ => &core.entries,
    };
    let focus = place.clone();
    let words = col()
        .key(key)
        .focusable(true)
        .no_focus_ring()
        .key_context(context)
        .w_full()
        .grow(1.)
        .min_h(0.)
        .on_focus_within_change_any(move |inside, _tx: &mut Tx| focus.set_focused(inside))
        .child(
            text(words)
                .key(format!("{key}-empty"))
                .role("status")
                .color(look.muted())
                .wrap()
                .padding(16.),
        );
    // In a place as the one of the list beside its bar: the focus stays when the list comes instead of the words.
    let place = col().key(format!("{key}-scroll-area"));
    place.w_full().grow(1.).min_h(0.).child(words)
}

/// What is above the message: the flag Amend (UI-27, decision 59), gray with the reason in its tooltip where there is
/// nothing to amend, the flag of the hooks, and the button of the messages before (G7).
fn amend(core: &Rc<Core>, given: &Given, can: &Can, look: &Look) -> El {
    let reason = given.text(match can.no_amend {
        Some(NoAmend::NoCommit) => "commit.amend-no-commit",
        Some(NoAmend::Operation) => "commit.amend-during-operation",
        None => "commit.amend-tooltip",
    });
    let check = match can.amend || can.joins.is_some() {
        true => Check::Checked,
        false => Check::Unchecked,
    };
    let amend = Flag {
        key: AMEND,
        label: "commit.amend",
        reason,
        check,
        enabled: can.no_amend.is_none(),
        command: TOGGLE_AMEND,
    };
    let hooks = Flag {
        key: HOOKS,
        label: "commit.hooks",
        reason: given.text("commit.hooks-tooltip"),
        check: match can.without_hooks {
            true => Check::Unchecked,
            false => Check::Checked,
        },
        enabled: true,
        command: TOGGLE_HOOKS,
    };
    let title = given.text("commands.amend-earlier");
    let earlier = Tool {
        key: CHOOSE,
        command: CHOOSE,
        title: &title,
        picture: Picture::Icon(Icon::Action(ActionIcon::Commit)),
        enabled: amend.enabled,
        on: None,
    };
    let earlier = earlier.in_low_bar(given, look, core.command(CHOOSE));
    let title = given.text("commands.message-history");
    let history = Tool {
        key: HISTORY,
        command: HISTORY,
        title: &title,
        picture: Picture::Glyph(Glyph::Recent),
        enabled: true,
        on: None,
    };
    let title = given.text("commands.show-commit-checks");
    let checks = Tool {
        key: checks::SHOW,
        command: checks::SHOW,
        title: &title,
        picture: Picture::Icon(Icon::Action(ActionIcon::Settings)),
        enabled: true,
        on: Some(can.steps.is_some()),
    };
    // The message by an agent (L36).
    let (title, icon) = match can.writing {
        true => ("commit.agent.stop", ActionIcon::Stop),
        false => ("commit.agent.write", ActionIcon::Draft),
    };
    let title = given.text(title);
    let write = Tool {
        key: WRITE,
        command: WRITE_MESSAGE,
        title: &title,
        picture: Picture::Icon(Icon::Action(icon)),
        enabled: true,
        on: None,
    };
    let write = write.in_low_bar(given, look, core.command(WRITE_MESSAGE));
    let joins = can.joins.as_ref().map(|earlier| {
        let words = Message::new("commit.joins")
            .with("commit", earlier.short.as_str())
            .with("subject", earlier.subject.as_str());
        small(given.message(&words), look.muted())
            .key(JOINS)
            .role("note")
            .truncate()
    });
    let flags = row()
        .w_full()
        .flex_wrap()
        .gap(8.)
        .center_y()
        .child(
            row()
                .gap(2.)
                .center_y()
                .child(amend.draw(core, given, look))
                .child(earlier),
        )
        .child(hooks.draw(core, given, look))
        .child(
            // At the right edge, on a line of their own too.
            row()
                .grow(1.)
                .justify_end()
                .gap(2.)
                .center_y()
                .child(write)
                .child(checks.in_low_bar(given, look, core.command(checks::SHOW)))
                .child(history.in_low_bar(given, look, core.command(HISTORY))),
        );
    let area = col().key("commit-flags").w_full().px(8.).pt(4.);
    area.children(joins).child(flags)
}

/// The flags of what is done with the files before a commit, under the button that shows them (G40).
fn steps(core: &Rc<Core>, given: &Given, on: &BTreeSet<Step>, look: &Look) -> El {
    let title = given.text("commit.checks.title");
    let flags = Step::ALL.map(|step| {
        let flag = Flag {
            key: step.command(),
            label: step.label_key(),
            reason: given.text(step.title_key()),
            check: match on.contains(&step) {
                true => Check::Checked,
                false => Check::Unchecked,
            },
            enabled: true,
            command: step.command(),
        };
        flag.draw(core, given, look)
    });
    col()
        .key(CHECKS)
        .role("group")
        .label(title.clone())
        .w_full()
        .px(8.)
        .pt(4.)
        .child(small(title, look.muted()).a11y_hidden())
        .children(flags)
}

/// A flag above the message.
struct Flag {
    key: &'static str,
    /// The key of its label, and what its tooltip says.
    label: &'static str,
    reason: String,
    check: Check,
    enabled: bool,
    command: &'static str,
}

impl Flag {
    fn draw(self, core: &Rc<Core>, given: &Given, look: &Look) -> El {
        let Self {
            key,
            label,
            reason,
            check,
            enabled,
            command,
        } = self;
        let label = given.text(label);
        let color = match enabled {
            true => look.panel_text(),
            false => look.muted(),
        };
        let flag = checkbox(row().key(key), check)
            .label(label.clone())
            .description(reason.clone())
            .help(reason)
            .gap(6.)
            .center_y()
            .child(flag(given, check, enabled, BOX, look).a11y_hidden())
            .child(text(label).color(color).a11y_hidden());
        let flag = match enabled {
            true => flag
                .focusable(true)
                .keyboard_focus_only()
                .preserve_focus_on_press(true)
                .on_press(core.command(command)),
            false => flag.disabled(true),
        };
        flag.h(AMEND_LINE)
    }
}

/// The field of the message, four lines high; a longer message scrolls in it.
fn field(core: &Rc<Core>, given: &Given, message: &TextEdit, look: &Look) -> El {
    let input = text_input(message, controls::TEXT.lh(MESSAGE_LINE))
        .key(MESSAGE)
        .label(given.text("commit.message"))
        .placeholder(given.text("commit.message-placeholder"), look.muted())
        .return_inserts_newline(true)
        .w_full()
        .min_h(FIELD - 2.)
        .px(10.)
        .py(8.)
        .color(look.text());
    let input = match &given.host {
        Some(host) => host.field(MESSAGE, input),
        None => input,
    };
    // A field takes Enter before the keys of the window do, with Cmd too: from here it commits as from the list (G7).
    let keys = core.clone();
    let on_key = move |event: &KeyEvent, tx: &mut Tx| {
        let mods = event.mods;
        let commits = event.key == Key::Enter && (mods.cmd || mods.ctrl);
        let commits = commits && !mods.alt && !mods.shift;
        if commits {
            keys.run(COMMIT, tx);
        }
        commits
    };
    let input = input.on_input_key_handler(KeyHandler::any(on_key));
    let focus = core.clone();
    let border = match core.message_focused.get() {
        true => look.color(ColorRole::FocusBorder),
        false => look.field_border(),
    };
    let place = col()
        .key("commit-message-place")
        .w_full()
        .h(FIELD)
        .radius(controls::RADIUS)
        .clip_rounded(controls::RADIUS)
        .fill(look.field())
        .border(1., border)
        .focus_within_ring(2., 0., look.color(ColorRole::FocusBorder).alpha(0.5))
        .scroll(ScrollSpec::default())
        .on_focus_within_change_any(move |inside, _tx: &mut Tx| focus.message_focused.set(inside))
        .child(input);
    let place = given.scroll_bar(place, false, look);
    let area = col().key("commit-message-area");
    area.w_full().px(8.).pt(4.).child(place)
}

/// What is not right in the form of the message, under its field: nothing keeps the person from a commit (G39, GT-43).
fn remarks_of(core: &Rc<Core>, given: &Given, message: &TextEdit, look: &Look) -> Option<El> {
    if core.commit.lock().is_blank() {
        return None;
    }
    let remarks = remarks(&message.text, core.source.limits());
    if remarks.is_empty() {
        return None;
    }
    let can_reformat = remarks.iter().any(|remark| remark.is_of_the_form());
    let warning = look.color(ColorRole::Warning);
    let lines = remarks.iter().map(|remark: &Remark| {
        let words = given.message(&remark.message());
        small(words, warning).wrap()
    });
    let mut block = row().w_full().px(8.).pt(4.).gap(8.).items_start().child(
        col()
            .key(REMARKS)
            .role("status")
            .grow(1.)
            .min_w(0.)
            .children(lines),
    );
    if can_reformat {
        let label = given.text("commit.remarks.reformat");
        let tooltip = given.tooltip(&given.text("commands.reformat-message"), REFORMAT);
        let press = core.command(REFORMAT);
        let button = controls::button(REFORMAT, label, Face::Plain, look, press)
            .keyboard_focus_only()
            .preserve_focus_on_press(true);
        block = block.child(controls::small(button).help(tooltip));
    }
    Some(block)
}

/// Commit and Commit and Push; with Amend they say so, and the first one what it ends when something waits.
fn buttons(
    core: &Rc<Core>,
    given: &Given,
    busy: bool,
    amend: bool,
    operation: Option<Operation>,
    look: &Look,
) -> El {
    let (commit, push) = match amend {
        true => ("commit.amend-commit", "commit.amend-commit-and-push"),
        false => ("commit.commit", "commit.commit-and-push"),
    };
    let commit = match operation {
        Some(Operation::Merge) => "commit.commit-merge",
        Some(Operation::CherryPick) => "commit.commit-cherry-pick",
        Some(Operation::Revert) => "commit.commit-revert",
        _ => commit,
    };
    let button = |key: &'static str, label: String, command: &'static str, face: Face| {
        let tooltip = given.tooltip(&label, command);
        let button = match busy {
            true => controls::idle_button(key, label, face, look),
            false => controls::button(key, label, face, look, core.command(command))
                .keyboard_focus_only()
                .preserve_focus_on_press(true),
        };
        controls::small(button).help(tooltip)
    };
    row()
        .key("commit-buttons")
        .w_full()
        // With Amend the words are longer than the window is wide at first.
        .flex_wrap()
        .padding(8.)
        .gap(8.)
        .child(button(
            COMMIT_BUTTON,
            given.text(commit),
            COMMIT,
            Face::Main,
        ))
        .child(button(
            AND_PUSH,
            given.text(push),
            COMMIT_AND_PUSH,
            Face::Plain,
        ))
}

/// What the last commit said: its id and its subject, or why there is none with the words of git or of the hook in full.
fn said_block(core: &Rc<Core>, given: &Given, said: Said, look: &Look) -> El {
    let block = col().key(SAID).w_full().px(8.).pb(8.).gap(4.);
    match said {
        Said::Committed { commit, subject } => {
            let words = Message::new("commit.committed")
                .with("commit", commit)
                .with("subject", subject);
            let words = given.message(&words);
            // A word that is wrong is seen right after the commit (GT-57). A notification with a button would stay.
            let label = given.text("commit.edit-message");
            let edit = core.command(EDIT_LAST);
            let edit = controls::button(EDIT_LAST, label, Face::Plain, look, edit);
            block
                .role("status")
                .label(words.clone())
                .child(small(words, look.muted()).wrap())
                .child(controls::small(edit).self_start())
        }
        Said::Refused(failure) => {
            let reason = given.message(&failure.message());
            let words = failure.text.trim().to_owned();
            let mut block = block
                .role("alert")
                .label(reason.clone())
                .child(small(reason, look.color(ColorRole::Error)).wrap());
            if !words.is_empty() {
                let words = col()
                    .key("commit-git-words")
                    .w_full()
                    .max_h(WORDS)
                    .padding(4.)
                    .radius(4.)
                    .fill(look.color(ColorRole::MutedBackground))
                    .scroll(ScrollSpec::default())
                    .child(
                        text(words)
                            .font(TextStyle::new(SMALL_TEXT, 400.).mono())
                            .color(look.panel_text())
                            .selectable(true)
                            .wrap(),
                    );
                block = block.child(given.scroll_bar(words, false, look));
            }
            if let Reason::Checks { found, .. } = &failure.reason {
                block = block.child(found_by_checks(core, given, found, look));
                let label = given.text("commit.checks.anyway");
                let anyway = core.command(checks::ANYWAY);
                let anyway = controls::button(checks::ANYWAY, label, Face::Plain, look, anyway);
                block = block.child(controls::small(anyway).self_start());
            }
            if failure.reason == Reason::Untrusted {
                let label = given.text("commit.trust");
                let trust = core.command(TRUST);
                let button = controls::button("commit-trust", label, Face::Plain, look, trust);
                block = block.child(controls::small(button).self_start());
            }
            block
        }
    }
}

/// What the checks before a commit found, a line for each; a press brings its file into sight in the list, and opens it at the
/// line if it has one (G40).
fn found_by_checks(core: &Rc<Core>, given: &Given, found: &[Finding], look: &Look) -> El {
    let lines = found.iter().enumerate().map(|(index, finding)| {
        let (place, words) = (finding.place(), given.message(&finding.message()));
        let said = match place.is_empty() {
            true => words.clone(),
            false => format!("{place} {words}"),
        };
        let line = row()
            .key(format!("{FOUND}-{index}"))
            .w_full()
            .gap(6.)
            .px(4.)
            .radius(4.)
            .label(said)
            .children((!place.is_empty()).then(|| small(place, look.panel_text()).a11y_hidden()))
            .child(
                small(words, look.muted())
                    .wrap()
                    .grow(1.)
                    .min_w(0.)
                    .a11y_hidden(),
            );
        if finding.path.is_empty() {
            return line.role("note");
        }
        let (core, finding) = (core.clone(), finding.clone());
        let press = TxHandler::any(move |tx: &mut Tx| {
            let is_there = core.commit.reveal(&finding.path);
            if is_there && let Some(line) = finding.line {
                core.commit.go_to_a_line(&finding.path, line);
                core.run(JUMP_TO_SOURCE, tx);
            }
        });
        line.role("button")
            .focusable(true)
            .keyboard_focus_only()
            .hover(look.hover())
            .on_press(press)
    });
    let lines = col()
        .key(FOUND)
        .w_full()
        .max_h(WORDS)
        .scroll(ScrollSpec::default())
        .children(lines);
    given.scroll_bar(lines, false, look)
}

//! The tab Commit of the window Commit (GIT-2, step 6 of stage 3; UI-27, step 6b): the strip of buttons, the changes
//! with a flag for every file, directory and section, Amend, the message, Commit and Commit and Push, and what the
//! last commit said (docs/decisions/0058, 0153). What it shows and what the user chooses is the state of the plugin
//! ([`crate::commit::Commit`]): the commands of the registry change it too, and the view follows it.
//!
//! The changes are a list by default — in each section its files by name, each with its directory beside it — and
//! the button Group by Directory shows them under their directories, as before (decision 58 of
//! docs/plans/stage-6b.md). Every button and every item of the menu of the right button runs a command of the registry
//! (UI-4); the keys of the commands are the ones of the keymap data where it has them (`crate::keys`).
//!
//! Nothing here waits (AR-4): the tree is made when the statuses come, on the task of the plugin; the view draws the
//! rows that are in sight, a few dozen a frame of thousands; a commit runs in the queue of the operations of the
//! plugin.
//!
//! Keys, as in the tree of the project: Up and Down go through the rows, Left collapses or goes to the parent,
//! Right expands, Page Up and Page Down go by what is in sight, Home and End to the ends (the bindings of the
//! core in the context `tool-window`), Space checks or unchecks the row, Enter shows the difference of a file
//! with the flags of its groups, or expands a directory.

use std::{ops::Range, rc::Rc, sync::Arc};

use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, DismissEvent, Entity, FocusHandle,
    Focusable, InteractiveElement as _, IntoElement, KeyContext, KeyDownEvent, MouseButton,
    MouseUpEvent, ParentElement as _, Pixels, Point, Render, Role, ScrollStrategy, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, TestSupportExt as _, Toggled,
    UniformListScrollHandle, Window, anchored,
    base::actions::{
        Confirm, SelectDown, SelectFirst, SelectLast, SelectLeft, SelectPageDown, SelectPageUp,
        SelectRight, SelectUp,
    },
    component::{
        ActiveTheme as _, Disableable as _, Icon, IconName, Selectable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{InputEvent, Textarea, TextareaState},
        menu::PopupMenu,
        scroll::ScrollableElement as _,
        v_flex,
    },
    deferred, div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};
use webcyclone_plugin_api::{
    icons::{ActionIcon, Icon as ContractIcon},
    texts::Message,
};
use webcyclone_view_api::{
    NativeViews, ThemeRoles, ViewHost,
    elements::{
        self, CHEVRON_PLACE, CHEVRON_SIZE, ICON_GAP, ICON_SIZE, INDENT, MenuLine, PADDING,
        PLATE_MARGIN, PLATE_RADIUS, ROW_HEIGHT, WITHOUT_FOCUS,
    },
    guarded, guarded_listener, guarded_subscribe,
};

use crate::{
    commit::{
        COLLAPSE_ALL, COMMIT, COMMIT_AND_PUSH, Change, Check, Commit, EXPAND_ALL,
        GROUP_BY_DIRECTORY, JUMP_TO_SOURCE, Kind, NoAmend, REFRESH, ROLLBACK, Row, RowKind, Rows,
        SELECT_OPENED_FILE, SHELVE, SHOW_COMMIT_DIFF, Said, Section, TOGGLE_AMEND, Tree, WINDOW,
        commands::CHANGES_KEY,
    },
    failure::Reason,
    shelf::{NoShelf, ShelfSource},
};

/// How many rows Page Up and Page Down go before the list is laid out.
const PAGE_BEFORE_LAYOUT: usize = 10;

/// Trusts the project (the command of the core): the hooks of the repository may run then.
const TRUST: &str = "app.trust-project";

/// Element ids for the tests and the pictures.
pub const LIST_ID: &str = "commit-tree";
pub const TOOLBAR_ID: &str = "commit-toolbar";
pub const AMEND_ID: &str = "commit-amend";

/// The id of the button of a command in the strip.
pub fn button_id(command: &str) -> SharedString {
    SharedString::from(format!("commit-button:{command}"))
}

/// The id of a row: its id in the state of the plugin.
pub fn row_id(id: &str) -> SharedString {
    SharedString::from(format!("commit-row:{id}"))
}

/// The factory of the window, without a repository for its shelf: as the tests of the tab Commit have it.
pub fn add(views: &mut NativeViews, commit: Arc<Commit>) {
    add_with_shelf(views, commit, Arc::new(NoShelf));
}

/// The factory of the window with the tabs Commit and Shelf (UI-27).
pub fn add_with_shelf(views: &mut NativeViews, commit: Arc<Commit>, shelf: Arc<dyn ShelfSource>) {
    // Not `views.add(…)`: the policy of the disk reads that spelling as `GitignoreBuilder::add`.
    NativeViews::add(views, WINDOW, move |_, view_host, window, cx| {
        super::commit_window::made(commit.clone(), shelf.clone(), view_host, window, cx)
    });
}

/// The open menu of the right button.
struct OpenMenu {
    menu: Entity<PopupMenu>,
    position: Point<Pixels>,
    lines: Vec<MenuLine>,
    _dismissed: Subscription,
}

/// The view of the tab.
pub struct CommitView {
    commit: Arc<Commit>,
    view_host: Rc<dyn ViewHost>,
    /// The focus of the list: the window gives it to the view.
    focus: FocusHandle,
    message: Entity<TextareaState>,
    /// The version of the message the field has (`State::message_version`).
    message_version: u64,
    /// The request to bring the cursor into sight that the view followed last (`State::reveal`).
    revealed: u64,
    scroll: UniformListScrollHandle,
    menu: Option<OpenMenu>,
    _following: Task<()>,
    _typing: Subscription,
}

impl CommitView {
    pub fn new(
        commit: Arc<Commit>,
        view_host: Rc<dyn ViewHost>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (text, version, revealed) = {
            let state = commit.lock();
            (state.message.clone(), state.message_version, state.reveal)
        };
        let placeholder = view_host.text("commit.message-placeholder");
        let message = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(placeholder)
                .rows(4)
                .default_value(text)
        });
        let typing = guarded_subscribe(
            cx,
            &message,
            "views/commit.rs the message",
            |view, field, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = field.read(cx).value().to_string();
                    view.commit.set_message(text);
                }
            },
        );
        let following = follow(commit.clone(), window, cx);
        Self {
            commit,
            view_host,
            focus: cx.focus_handle(),
            message,
            message_version: version,
            revealed,
            scroll: UniformListScrollHandle::new(),
            menu: None,
            _following: following,
            _typing: typing,
        }
    }

    /// The field of the message, for the tests.
    pub fn message_field(&self) -> &Entity<TextareaState> {
        &self.message
    }

    /// The lines of the open menu of the right button, for the tests.
    pub fn menu_lines(&self) -> Option<&[MenuLine]> {
        self.menu.as_ref().map(|menu| menu.lines.as_slice())
    }

    /// The state of the plugin changed: the message the plugin set goes into the field, and the row a command
    /// selected comes into sight.
    fn followed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (version, text, reveal) = {
            let state = self.commit.lock();
            (state.message_version, state.message.clone(), state.reveal)
        };
        if version != self.message_version {
            self.message_version = version;
            self.message
                .update(cx, |field, cx| field.set_value(text, window, cx));
        }
        if reveal != self.revealed {
            self.revealed = reveal;
            let rows = self.rows();
            if let Some(at) = self.cursor(&rows) {
                self.scroll.scroll_to_item(at, ScrollStrategy::Center);
            }
        }
        cx.notify();
    }

    fn rows(&self) -> Arc<Rows> {
        self.commit.lock().rows()
    }

    fn cursor(&self, rows: &Rows) -> Option<usize> {
        let cursor = self.commit.lock().cursor.clone()?;
        rows.position(&cursor)
    }

    fn go_to(&mut self, index: usize, rows: &Rows, cx: &mut Context<Self>) {
        let Some(row) = rows.rows.get(index) else {
            return;
        };
        self.commit.set_cursor(Some(row.id.clone()));
        self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        cx.notify();
    }

    /// Up or down by `by` rows, stopping at the ends.
    pub fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let rows = self.rows();
        if rows.rows.is_empty() {
            return;
        }
        let last = rows.rows.len() - 1;
        let index = match self.cursor(&rows) {
            None if by > 0 => 0,
            None => last,
            Some(at) => at.saturating_add_signed(by).min(last),
        };
        self.go_to(index, &rows, cx);
    }

    fn page(&mut self, down: bool, cx: &mut Context<Self>) {
        let rows = self.rows().rows.len();
        let shown = self.scroll.0.borrow().last_item_size;
        let shown = shown.filter(|_| rows > 0).map(|size| {
            let row = size.contents.height / rows as f32;
            (size.item.height / row).floor() as usize
        });
        let in_sight = shown.unwrap_or(PAGE_BEFORE_LAYOUT).saturating_sub(1).max(1) as isize;
        self.step(if down { in_sight } else { -in_sight }, cx);
    }

    fn go_to_an_end(&mut self, last: bool, cx: &mut Context<Self>) {
        let rows = self.rows();
        if let Some(index) = rows.rows.len().checked_sub(1) {
            self.go_to(if last { index } else { 0 }, &rows, cx);
        }
    }

    /// Left: collapses an expanded section or directory, else goes to the one it is in.
    fn left(&mut self, cx: &mut Context<Self>) {
        let rows = self.rows();
        let Some(at) = self.cursor(&rows) else {
            return self.step(1, cx);
        };
        let row = &rows.rows[at];
        if row.expanded && !matches!(row.what, RowKind::File { .. }) {
            return self.commit.set_expanded(&row.id, false);
        }
        let parent = rows.rows[..at]
            .iter()
            .rposition(|above| above.depth + 1 == row.depth);
        if let Some(parent) = parent {
            self.go_to(parent, &rows, cx);
        }
    }

    /// Right: expands a collapsed section or directory, else goes into it.
    fn right(&mut self, cx: &mut Context<Self>) {
        let rows = self.rows();
        let Some(at) = self.cursor(&rows) else {
            return self.step(1, cx);
        };
        let row = &rows.rows[at];
        match (&row.what, row.expanded) {
            (RowKind::File { .. }, _) => {}
            (_, false) => self.commit.set_expanded(&row.id, true),
            (_, true) => self.go_to(at + 1, &rows, cx),
        }
    }

    /// Enter: the difference of a file, with the flags of its groups; a directory expands or collapses.
    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.rows();
        let Some(at) = self.cursor(&rows) else {
            return;
        };
        let row = &rows.rows[at];
        match row.what {
            RowKind::File { .. } => self.view_host.run(SHOW_COMMIT_DIFF, window, cx),
            _ => self.commit.set_expanded(&row.id, !row.expanded),
        }
    }

    /// Space: checks or unchecks the row the user is on.
    pub fn toggle_cursor(&mut self, cx: &mut Context<Self>) {
        let rows = self.rows();
        if let Some(at) = self.cursor(&rows) {
            self.commit.toggle(&rows.rows[at].id);
            cx.notify();
        }
    }

    /// What a user sees of the window, in a line: for the tests of the application.
    pub fn describe(&self, _: &App) -> String {
        let mut state = self.commit.lock();
        let rows = state.rows();
        let said = match &state.said {
            None => String::new(),
            Some(Said::Refused(failure)) => format!(" refused: {}", failure.reason.key()),
            Some(Said::Committed { commit, .. }) => format!(" committed {commit}"),
        };
        let what = match (state.repository, &state.tree) {
            (Some(false), _) => "no repository".to_owned(),
            (_, None) => "loading".to_owned(),
            (_, Some(tree)) if tree.is_empty() => "no changes".to_owned(),
            _ => format!("{} of {} chosen", rows.chosen, rows.total),
        };
        let cursor = state.cursor.clone().unwrap_or_default();
        let busy = if state.busy { " busy" } else { "" };
        format!("{what} at {cursor:?}{busy}{said}")
    }

    /// The rows as a reader of the screen hears them, one a line with its depth: for the tests (UI-27).
    pub fn rows_text(&self, cx: &App) -> Vec<String> {
        let mut state = self.commit.lock();
        let rows = state.rows();
        let tree = state.tree.clone();
        drop(state);
        let Some(tree) = tree else {
            return Vec::new();
        };
        rows.rows
            .iter()
            .map(|row| {
                let (label, detail, _) = self.label_of(row, &tree, cx);
                let check = match row.check {
                    Check::Checked => "[x]",
                    Check::Unchecked => "[ ]",
                    Check::Partial => "[-]",
                };
                let detail = detail
                    .map(|detail| format!(" · {detail}"))
                    .unwrap_or_default();
                format!("{}{check} {label}{detail}", "  ".repeat(row.depth))
            })
            .collect()
    }

    fn text(&self, key: &str) -> SharedString {
        self.view_host.text(key)
    }

    /// Runs a command of the strip, of the menu or of Amend where the focus is in the tab, so that its condition holds:
    /// the focus comes into the list when it is not in the tab.
    fn run(&self, command: &str, window: &mut Window, cx: &mut App) {
        let message = self.message.read(cx).focus_handle(cx);
        if !self.focus.contains_focused(window, cx) && !message.contains_focused(window, cx) {
            window.focus(&self.focus, cx);
        }
        self.view_host.run(command, window, cx);
    }

    /// The label of a row, what is shown muted after it, and its color.
    fn label_of(
        &self,
        row: &Row,
        tree: &Tree,
        cx: &App,
    ) -> (SharedString, Option<SharedString>, Option<gpui_kit::Hsla>) {
        let files = |count: usize| {
            let message = match count {
                1 => Message::new("commit.one-file"),
                count => Message::new("commit.files").with("count", count.to_string()),
            };
            Some(self.view_host.message(&message))
        };
        match &row.what {
            RowKind::Section(section) => {
                let key = match section {
                    Section::Changes => "commit.changes",
                    Section::Untracked => "commit.untracked",
                };
                (self.text(key), files(row.files), None)
            }
            RowKind::Directory { name } => (format!("{name}/").into(), files(row.files), None),
            RowKind::File { change } => {
                let change = &tree.changes()[*change];
                let (name, directory) = name_and_directory(&change.in_project);
                let renamed =
                    match &change.kind {
                        Kind::Renamed { from } => Some(self.view_host.message(
                            &Message::new("commit.renamed-from").with("path", from.as_str()),
                        )),
                        _ => None,
                    };
                // In the list the directory is beside the name; in the tree it is the row above.
                let grouped = self.commit.lock().grouped;
                let directory = (!grouped && !directory.is_empty()).then_some(directory);
                let detail = match (directory, renamed) {
                    (Some(directory), Some(renamed)) => {
                        Some(format!("{directory}  {renamed}").into())
                    }
                    (Some(directory), None) => Some(directory.to_owned().into()),
                    (None, renamed) => renamed,
                };
                (name.into(), detail, Some(kind_color(&change.kind, cx)))
            }
        }
    }

    fn render_rows(
        &self,
        range: Range<usize>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut state = self.commit.lock();
        let rows = state.rows();
        let tree = state.tree.clone();
        let cursor = state.cursor.clone();
        let locked = state.is_locked();
        drop(state);
        let Some(tree) = tree else {
            return Vec::new();
        };
        let has_focus = self.focus.contains_focused(window, cx);
        let range = range.start.min(rows.rows.len())..range.end.min(rows.rows.len());
        rows.rows[range.clone()]
            .iter()
            .zip(range)
            .map(|(row, index)| {
                let selected = cursor.as_deref() == Some(row.id.as_str());
                self.render_row(index, row, &tree, selected, has_focus, locked, cx)
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_row(
        &self,
        index: usize,
        row: &Row,
        tree: &Tree,
        selected: bool,
        has_focus: bool,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let (label, detail, color) = self.label_of(row, tree, cx);
        let (icon, description, change_locked) = match &row.what {
            RowKind::Section(section) => (None, None, locked && *section == Section::Changes),
            RowKind::Directory { .. } => (Some(ContractIcon::Directory), None, false),
            RowKind::File { change } => {
                let change = &tree.changes()[*change];
                let icon = match change.in_project.ends_with('/') {
                    true => ContractIcon::Directory,
                    false => ContractIcon::File(change.in_project.clone()),
                };
                let mut description = self.text(kind_key(&change.kind)).to_string();
                if let Some(detail) = &detail {
                    description = format!("{description}, {detail}");
                }
                let locked = locked && change.kind != Kind::Untracked;
                (Some(icon), Some(SharedString::from(description)), locked)
            }
        };
        let id = row.id.clone();
        let expandable = !matches!(row.what, RowKind::File { .. });
        let chevron = expandable.then(|| {
            let (commit, id, expanded) = (self.commit.clone(), id.clone(), row.expanded);
            div()
                .id("chevron")
                .test_support()
                .child(elements::chevron(expanded, CHEVRON_SIZE, cx))
                .on_click(guarded("views/commit.rs on_click", move |_, _, cx| {
                    cx.stop_propagation();
                    commit.set_expanded(&id, !expanded);
                }))
        });
        let toggled = match row.check {
            Check::Checked => Toggled::True,
            Check::Unchecked => Toggled::False,
            Check::Partial => Toggled::Mixed,
        };
        let check_label = match row.check {
            Check::Checked => self.text("commit.checked"),
            Check::Unchecked => self.text("commit.unchecked"),
            Check::Partial => self.text("commit.partial"),
        };
        let checkbox = {
            let (commit, id) = (self.commit.clone(), id.clone());
            let toggle = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                commit.toggle(&id);
            };
            let toggle = (!change_locked).then_some(toggle);
            checkbox(
                ("commit-check", index),
                row.check,
                toggle,
                check_label,
                toggled,
                cx,
            )
        };
        let icon = icon.map(|icon| {
            div()
                .flex_none()
                .ml(ICON_GAP)
                .child(elements::icon(&icon, ICON_SIZE, None, cx))
        });
        let background = selected.then(|| match has_focus {
            true => theme.list_active,
            false => theme.list_active.opacity(WITHOUT_FOCUS),
        });
        let hovered = theme.list_hover;
        let muted = theme.muted_foreground;
        let is_section = matches!(row.what, RowKind::Section(_));
        let plate = h_flex()
            .size_full()
            .min_w_0()
            .items_center()
            .rounded(PLATE_RADIUS)
            .pl(PADDING + INDENT * row.depth as f32)
            .pr(PADDING)
            .when_some(background, |plate, background| plate.bg(background))
            .when(!selected, |plate| {
                plate.group_hover("commit-row", move |plate| plate.bg(hovered))
            })
            .child(
                div()
                    .w(CHEVRON_PLACE)
                    .flex_none()
                    .flex()
                    .items_center()
                    .children(chevron),
            )
            .child(checkbox)
            .children(icon)
            .child(
                // The name gives up its width after the directory beside it does.
                div()
                    .ml(ICON_GAP)
                    .min_w_0()
                    .flex_shrink(0.01)
                    .truncate()
                    .when(is_section, |this| {
                        this.font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    })
                    .when_some(color, |this, color| this.text_color(color))
                    .child(label.clone()),
            )
            .children(detail.map(|detail| {
                div()
                    .min_w_0()
                    .flex_shrink(1.)
                    .ml_2()
                    .truncate()
                    .text_color(muted)
                    .child(detail)
            }));
        let commit = self.commit.clone();
        let host = self.view_host.clone();
        let click_id = id.clone();
        let is_file = !expandable;
        let expanded = row.expanded;
        div()
            .id(("commit-row", index))
            .test_support()
            .group("commit-row")
            .h(ROW_HEIGHT)
            .w_full()
            .flex()
            .px(PLATE_MARGIN)
            .role(Role::TreeItem)
            .aria_label(label)
            .aria_level(row.depth + 1)
            .aria_selected(selected)
            .aria_toggled(toggled)
            .when(expandable, |this| this.aria_expanded(row.expanded))
            .when_some(description, |this, description| {
                this.aria_description(description)
            })
            .child(plate)
            .on_click(guarded(
                "views/commit.rs on_click",
                move |event: &ClickEvent, window, cx| {
                    commit.set_cursor(Some(click_id.clone()));
                    if event.click_count() == 2 {
                        match is_file {
                            true => host.run(SHOW_COMMIT_DIFF, window, cx),
                            false => commit.set_expanded(&click_id, !expanded),
                        }
                    }
                },
            ))
            // On the release, as the menus of the core: the main window takes the right button down from the
            // fields of gpui-kit (UI-23).
            .on_mouse_up(
                MouseButton::Right,
                guarded_listener(
                    cx,
                    "views/commit.rs the right button",
                    move |this, event: &MouseUpEvent, window, cx| {
                        cx.stop_propagation();
                        this.open_menu(&id, event.position, window, cx);
                    },
                ),
            )
            .into_any_element()
    }

    /// The right button on a row: it is selected, the focus comes into the list, and the menu of its actions opens at
    /// the pointer.
    pub fn open_menu(
        &mut self,
        id: &str,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.commit.set_cursor(Some(id.to_owned()));
        let lines = self.menu_of_cursor();
        let Some(menu) = elements::open_menu(lines.clone(), &self.focus, window, cx) else {
            return;
        };
        let dismissed = guarded_subscribe(
            cx,
            &menu,
            "views/commit.rs the menu",
            |this, _, _: &DismissEvent, cx| {
                this.menu = None;
                cx.notify();
            },
        );
        self.menu = Some(OpenMenu {
            menu,
            position,
            lines,
            _dismissed: dismissed,
        });
        cx.notify();
    }

    /// The lines of the menu of the selected row: Show Diff and Jump to Source of a file, then Rollback and Shelve,
    /// then Refresh; gray where there is nothing to do.
    pub fn menu_of_cursor(&self) -> Vec<MenuLine> {
        let can = self.can();
        let item = |command: &str, key: &str, available: bool| MenuLine::Item {
            command: command.to_owned().into(),
            title: self.text(key),
            available,
        };
        vec![
            item(SHOW_COMMIT_DIFF, "commit.buttons.show-diff", can.diff),
            item(JUMP_TO_SOURCE, "commit.buttons.jump-to-source", can.source),
            MenuLine::Separator,
            item(ROLLBACK, "commit.buttons.rollback", can.roll_back),
            item(SHELVE, "commit.buttons.shelve", can.shelve),
            MenuLine::Separator,
            item(REFRESH, "commit.buttons.refresh", can.refresh),
        ]
    }

    /// What the buttons and the items of the menu can do now.
    fn can(&self) -> Can {
        let mut state = self.commit.lock();
        let has_changes = state.tree.as_ref().is_some_and(|tree| !tree.is_empty());
        let locked = state.is_locked();
        let at_cursor: Vec<Change> = state.changes_at_cursor();
        let file = state
            .cursor
            .as_deref()
            .and_then(|cursor| cursor.strip_prefix("file:"))
            .and_then(|path| at_cursor.iter().find(|change| change.in_project == path))
            .cloned();
        let tracked = at_cursor
            .iter()
            .any(|change| change.kind != Kind::Untracked);
        let has_tracked = state.tree.as_ref().is_some_and(|tree| {
            tree.changes()
                .iter()
                .any(|change| change.kind != Kind::Untracked)
        });
        let chosen = !state.chosen_changes().is_empty();
        Can {
            refresh: state.repository == Some(true),
            roll_back: tracked && !locked,
            diff: file
                .as_ref()
                .is_some_and(|change| !change.in_project.ends_with('/')),
            source: file.as_ref().is_some_and(|change| {
                !change.in_project.ends_with('/') && change.kind != Kind::Deleted
            }),
            shelve: (has_tracked || chosen) && !locked,
            changes: has_changes,
            grouped: state.grouped,
            no_amend: state.no_amend(),
            amend: state.amend,
        }
    }

    fn render_tree(&self, rows: &Rows, cx: &mut Context<Self>) -> AnyElement {
        let list = uniform_list(
            "commit-rows",
            rows.rows.len(),
            cx.processor(|this, range: Range<usize>, window, cx| {
                this.render_rows(range, window, cx)
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        div()
            .id(LIST_ID)
            .test_support()
            .role(Role::Tree)
            .aria_label(self.text("commit.list"))
            .size_full()
            .py_1()
            .child(list)
            .vertical_scrollbar(&self.scroll)
            .into_any_element()
    }

    fn render_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut state = self.commit.lock();
        let rows = state.rows();
        let shown = match (state.repository, &state.tree) {
            (Some(false), _) => Some("commit.no-repository"),
            (_, None) => Some("commit.loading"),
            (_, Some(tree)) if tree.is_empty() => Some("commit.no-changes"),
            _ => None,
        };
        drop(state);
        match shown {
            Some(key) => div()
                .id("commit-empty")
                .test_support()
                .role(Role::Status)
                .size_full()
                .p_4()
                .text_color(cx.theme().muted_foreground)
                .child(self.text(key))
                .into_any_element(),
            None => self.render_tree(&rows, cx),
        }
    }

    /// The strip of buttons under the title (UI-27, as on the picture of the owner): Refresh, Rollback, Show Diff,
    /// Shelve; Group by Directory, Select Opened File; Expand All, Collapse All.
    fn render_toolbar(&self, can: &Can, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let buttons = [
            (
                REFRESH,
                "commit.buttons.refresh",
                Picture::Contract(ActionIcon::Refresh),
                can.refresh,
            ),
            (
                ROLLBACK,
                "commit.buttons.rollback",
                Picture::Kit(IconName::Undo2),
                can.roll_back,
            ),
            (
                SHOW_COMMIT_DIFF,
                "commit.buttons.show-diff",
                Picture::Kit(IconName::Replace),
                can.diff,
            ),
            (
                SHELVE,
                "commit.buttons.shelve",
                Picture::Contract(ActionIcon::Stash),
                can.shelve,
            ),
        ];
        let view = [
            (
                GROUP_BY_DIRECTORY,
                "commit.buttons.group-by-directory",
                Picture::Kit(IconName::FolderClosed),
                can.changes,
            ),
            (
                SELECT_OPENED_FILE,
                "commit.buttons.select-opened-file",
                Picture::Contract(ActionIcon::Locate),
                can.changes,
            ),
        ];
        let trees = [
            (
                EXPAND_ALL,
                "commit.buttons.expand-all",
                Picture::Contract(ActionIcon::ExpandAll),
                can.changes,
            ),
            (
                COLLAPSE_ALL,
                "commit.buttons.collapse-all",
                Picture::Contract(ActionIcon::CollapseAll),
                can.changes,
            ),
        ];
        let separator = || div().w(px(1.)).h(px(16.)).mx_1().bg(theme.border);
        let mut strip = h_flex()
            .id(TOOLBAR_ID)
            .test_support()
            .role(Role::Toolbar)
            .aria_label(self.text("commit.toolbar"))
            .flex_none()
            .w_full()
            .px_1()
            .py_1()
            .gap_0p5()
            .items_center()
            .border_b_1()
            .border_color(theme.border);
        for (group, buttons) in [buttons.as_slice(), view.as_slice(), trees.as_slice()]
            .into_iter()
            .enumerate()
        {
            if group > 0 {
                strip = strip.child(separator());
            }
            for (command, title, picture, enabled) in buttons {
                let pressed = *command == GROUP_BY_DIRECTORY && can.grouped;
                let picture = picture.clone();
                strip = strip
                    .child(self.button(command, title, picture, *enabled, pressed, window, cx));
            }
        }
        strip.into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn button(
        &self,
        command: &'static str,
        title: &str,
        picture: Picture,
        enabled: bool,
        pressed: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = self.text(title);
        let tooltip = match elements::shortcut(command, window, cx) {
            Some(keys) => SharedString::from(format!("{title}  {keys}")),
            None => title.clone(),
        };
        let button = Button::new(button_id(command))
            .ghost()
            .small()
            .tooltip(tooltip)
            .selected(pressed)
            .disabled(!enabled);
        let button = match picture {
            Picture::Contract(icon) => button.child(elements::icon(
                &ContractIcon::Action(icon),
                ICON_SIZE,
                None,
                cx,
            )),
            Picture::Kit(name) => button.icon(name),
        };
        div()
            .id(SharedString::from(format!("{command}-place")))
            .test_support()
            .aria_label(title)
            .when(pressed, |place| place.aria_toggled(Toggled::True))
            .child(button.on_click(guarded_listener(
                cx,
                "views/commit.rs a button",
                move |this, _: &ClickEvent, window, cx| this.run(command, window, cx),
            )))
            .into_any_element()
    }

    /// The flag Amend above the message (UI-27, decision 59): gray with the reason in its tooltip where there is
    /// nothing to amend.
    fn render_amend(&self, can: &Can, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (check, toggled) = match can.amend {
            true => (Check::Checked, Toggled::True),
            false => (Check::Unchecked, Toggled::False),
        };
        let reason = match can.no_amend {
            Some(NoAmend::NoCommit) => "commit.amend-no-commit",
            Some(NoAmend::Operation) => "commit.amend-during-operation",
            None => "commit.amend-tooltip",
        };
        let reason = self.text(reason);
        let label = self.text("commit.amend");
        let toggle = can.no_amend.is_none().then(|| {
            guarded_listener(
                cx,
                "views/commit.rs the flag Amend",
                |this: &mut Self, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.run(TOGGLE_AMEND, window, cx);
                },
            )
        });
        let disabled = toggle.is_none();
        let flag = checkbox(
            ("commit-amend-check", 0),
            check,
            toggle,
            label.clone(),
            toggled,
            cx,
        );
        h_flex()
            .id(AMEND_ID)
            .test_support()
            .gap(ICON_GAP)
            .items_center()
            .px_2()
            .pt_1()
            .text_color(match disabled {
                true => theme.muted_foreground,
                false => theme.sidebar_foreground,
            })
            .role(Role::Group)
            .aria_label(label.clone())
            .aria_description(reason.clone())
            .tooltip({
                let reason = reason.clone();
                move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(reason.clone()).build(window, cx)
                }
            })
            .child(flag)
            .child(label)
            .into_any_element()
    }

    fn render_said(&self, said: Option<Said>, cx: &App) -> Option<AnyElement> {
        let theme = cx.theme();
        match said? {
            Said::Committed { commit, subject } => {
                let message = Message::new("commit.committed")
                    .with("commit", commit)
                    .with("subject", subject);
                Some(
                    div()
                        .id("commit-said")
                        .test_support()
                        .role(Role::Status)
                        .px_2()
                        .pb_2()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(self.view_host.message(&message))
                        .into_any_element(),
                )
            }
            Said::Refused(failure) => {
                let host = self.view_host.clone();
                let untrusted = failure.reason == Reason::Untrusted;
                let words = failure.text.trim().to_owned();
                Some(
                    v_flex()
                        .id("commit-said")
                        .test_support()
                        .role(Role::Alert)
                        .gap_1()
                        .px_2()
                        .pb_2()
                        .text_xs()
                        .child(
                            div()
                                .text_color(theme.danger)
                                .child(self.view_host.message(&failure.message())),
                        )
                        // The words of git or of the hook, all of them.
                        .when(!words.is_empty(), |this| {
                            this.child(
                                div()
                                    .id("commit-git-words")
                                    .test_support()
                                    .max_h(px(160.))
                                    .overflow_y_scroll()
                                    .p_1()
                                    .rounded_sm()
                                    .bg(theme.muted)
                                    .font_family(theme.mono_font_family.clone())
                                    .whitespace_normal()
                                    .child(words),
                            )
                        })
                        .when(untrusted, |this| {
                            this.child(
                                Button::new("commit-trust")
                                    .label(self.text("commit.trust"))
                                    .small()
                                    .tab_stop(false)
                                    .on_click(guarded(
                                        "views/commit.rs on_click",
                                        move |_, window, cx| host.run(TRUST, window, cx),
                                    )),
                            )
                        })
                        .into_any_element(),
                )
            }
        }
    }
}

/// What the buttons, the items of the menu and the flag Amend can do now.
struct Can {
    refresh: bool,
    roll_back: bool,
    diff: bool,
    source: bool,
    shelve: bool,
    changes: bool,
    grouped: bool,
    no_amend: Option<NoAmend>,
    amend: bool,
}

/// The picture of a button: an icon of the contract, as the core draws it, or one of gpui-kit where the contract has
/// none (docs/decisions/0143).
#[derive(Clone)]
enum Picture {
    Contract(ActionIcon),
    Kit(IconName),
}

/// The name of a path of the project and its directory from the root of the project: `a.ts` and `src/core`; a
/// directory of untracked files keeps its `/`.
pub fn name_and_directory(path: &str) -> (String, &str) {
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

/// The state of the plugin changes on any thread: the view follows it at an `await`.
fn follow(commit: Arc<Commit>, window: &mut Window, cx: &mut Context<CommitView>) -> Task<()> {
    cx.spawn_in(window, async move |view, cx| {
        let mut seen = commit.signal().seen();
        loop {
            seen = commit.signal().after(seen).await;
            let followed = view.update_in(cx, |view, window, cx| view.followed(window, cx));
            if followed.is_err() {
                return;
            }
        }
    })
}

/// A flag of three states, drawn by the view: the one of gpui-kit has two. Without `toggle` it is locked.
pub(crate) fn checkbox(
    id: (&'static str, usize),
    check: Check,
    toggle: Option<impl Fn(&ClickEvent, &mut Window, &mut App) + 'static>,
    label: SharedString,
    toggled: Toggled,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let disabled = toggle.is_none();
    let on = check != Check::Unchecked;
    let icon = match check {
        Check::Checked => Some(IconName::Check),
        Check::Partial => Some(IconName::Minus),
        Check::Unchecked => None,
    };
    div()
        .id(id)
        .test_support()
        .flex_none()
        .size(px(14.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_sm()
        .border_1()
        .border_color(if on { theme.primary } else { theme.input })
        .when(on, |this| {
            this.bg(theme.primary).text_color(theme.primary_foreground)
        })
        .when(disabled, |this| this.opacity(0.5))
        .role(Role::CheckBox)
        .aria_label(label)
        .aria_toggled(toggled)
        .when_some(toggle, |this, toggle| {
            this.cursor_pointer()
                .on_click(guarded("views/commit.rs on_click", toggle))
        })
        .children(icon.map(|icon| Icon::new(icon).xsmall()))
        .into_any_element()
}

pub(crate) fn kind_color(kind: &Kind, cx: &App) -> gpui_kit::Hsla {
    let colors = ThemeRoles::global(cx).vcs;
    match kind {
        Kind::Added => colors.added,
        Kind::Modified => colors.modified,
        Kind::Deleted => colors.deleted,
        Kind::Renamed { .. } => colors.renamed,
        Kind::Untracked => colors.untracked,
        Kind::Conflicted => colors.conflicted,
    }
}

/// What the color of a file says, in words, for whoever does not see it.
pub(crate) fn kind_key(kind: &Kind) -> &'static str {
    match kind {
        Kind::Added => "commit.kinds.added",
        Kind::Modified => "commit.kinds.modified",
        Kind::Deleted => "commit.kinds.deleted",
        Kind::Renamed { .. } => "commit.kinds.renamed",
        Kind::Untracked => "commit.kinds.untracked",
        Kind::Conflicted => "commit.kinds.conflicted",
    }
}

impl Focusable for CommitView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for CommitView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (said, busy, locked, rows) = {
            let mut state = self.commit.lock();
            (
                state.said.clone(),
                state.busy,
                state.is_locked(),
                state.rows(),
            )
        };
        let can = self.can();
        let chosen = Message::new("commit.chosen")
            .with("chosen", rows.chosen.to_string())
            .with("total", rows.total.to_string());
        let theme = cx.theme().clone();
        let (commit_label, push_label, busy_label) = match can.amend {
            true => (
                "commit.amend-commit",
                "commit.amend-commit-and-push",
                "commit.amending",
            ),
            false => (
                "commit.commit",
                "commit.commit-and-push",
                "commit.committing",
            ),
        };
        let mut context = KeyContext::parse(CHANGES_KEY).unwrap_or_default();
        if let Some(cursor) = self.commit.lock().cursor.clone() {
            context.set(elements::ELEMENT, cursor);
        }
        let menu = self.menu.as_ref().map(|open| {
            deferred(anchored().position(open.position).child(open.menu.clone())).with_priority(1)
        });
        v_flex()
            .id("git-commit")
            .size_full()
            .bg(theme.sidebar)
            .text_color(theme.sidebar_foreground)
            .text_size(webcyclone_view_api::theme::UI_TEXT_SIZE)
            .child(self.render_toolbar(&can, window, cx))
            .child(
                div()
                    .id("commit-keys")
                    .key_context(context)
                    .flex_1()
                    .min_h_0()
                    .track_focus(&self.focus)
                    .on_action(guarded_listener(
                        cx,
                        "views/commit.rs listener",
                        |this, _: &SelectUp, _, cx| this.step(-1, cx),
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/commit.rs listener",
                        |this, _: &SelectDown, _, cx| this.step(1, cx),
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/commit.rs listener",
                        |this, _: &SelectLeft, _, cx| this.left(cx),
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/commit.rs listener",
                        |this, _: &SelectRight, _, cx| this.right(cx),
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/commit.rs listener",
                        |this, _: &Confirm, window, cx| this.confirm(window, cx),
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/commit.rs listener",
                        |this, _: &SelectPageUp, _, cx| this.page(false, cx),
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/commit.rs listener",
                        |this, _: &SelectPageDown, _, cx| this.page(true, cx),
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/commit.rs listener",
                        |this, _: &SelectFirst, _, cx| this.go_to_an_end(false, cx),
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/commit.rs listener",
                        |this, _: &SelectLast, _, cx| this.go_to_an_end(true, cx),
                    ))
                    .on_key_down(guarded_listener(
                        cx,
                        "views/commit.rs listener",
                        |this, event: &KeyDownEvent, _, cx| {
                            let keystroke = &event.keystroke;
                            let plain = !keystroke.modifiers.modified();
                            if keystroke.key == "space" && plain {
                                cx.stop_propagation();
                                this.toggle_cursor(cx);
                            }
                        },
                    ))
                    .child(self.render_body(cx)),
            )
            .when(locked, |this| {
                this.child(
                    div()
                        .id("commit-operation")
                        .test_support()
                        .role(Role::Note)
                        .px_2()
                        .py_1()
                        .text_xs()
                        .text_color(theme.warning)
                        .child(self.text("commit.operation")),
                )
            })
            .child(
                div()
                    .id("commit-count")
                    .test_support()
                    .role(Role::Status)
                    .px_2()
                    .py_1()
                    .border_t_1()
                    .border_color(theme.border)
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .truncate()
                    .child(match busy {
                        true => self.text(busy_label),
                        false => self.view_host.message(&chosen),
                    }),
            )
            .child(self.render_amend(&can, cx))
            .child(
                div().px_2().pt_1().child(
                    Textarea::new(&self.message)
                        .aria_label(self.text("commit.message"))
                        .h(px(92.)),
                ),
            )
            .child(
                h_flex()
                    .id("commit-buttons")
                    .gap_2()
                    .p_2()
                    .child(
                        Button::new("commit-commit")
                            .label(self.text(commit_label))
                            .primary()
                            .small()
                            .disabled(busy)
                            .loading(busy)
                            .on_click(guarded_listener(
                                cx,
                                "views/commit.rs on_click",
                                |this, _: &ClickEvent, window, cx| this.run(COMMIT, window, cx),
                            )),
                    )
                    .child(
                        Button::new("commit-and-push")
                            .label(self.text(push_label))
                            .small()
                            .disabled(busy)
                            .on_click(guarded_listener(
                                cx,
                                "views/commit.rs on_click",
                                |this, _: &ClickEvent, window, cx| {
                                    this.run(COMMIT_AND_PUSH, window, cx)
                                },
                            )),
                    ),
            )
            .children(self.render_said(said, cx))
            .children(menu)
    }
}

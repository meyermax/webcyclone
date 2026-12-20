//! The tab Shelf of the window Commit (UI-27, decision 56 of docs/plans/stage-6b.md, docs/decisions/0153): the entries
//! of the stash, the newest first — the message, the branch, when in words — each a node with its files: the name in
//! the color of what the entry did to it and the directory muted beside it. A strip of buttons and the menu of the
//! right button run the actions of the selected row, commands of the registry that get it as their `element`
//! (`crate::shelf`): Unshelve, Unshelve and Drop, Drop after a question, Show Diff of a file.
//!
//! The entries are read in the background through the source (the plugin, or a test) when the tab is made and whenever
//! the plugin says the stash may have changed (`State::shelf_news`); the files of an entry when it is first expanded.
//! Only the rows in sight are made.

use std::{
    collections::{BTreeSet, HashMap},
    ops::Range,
    rc::Rc,
    sync::Arc,
};

use gpui_kit::{
    AnyElement, App, ClickEvent, Context, DismissEvent, Entity, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, KeyContext, MouseButton, MouseUpEvent,
    ParentElement as _, Pixels, Point, Render, Role, ScrollStrategy, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, TestSupportExt as _,
    UniformListScrollHandle, Window, anchored,
    base::actions::{
        Confirm, SelectDown, SelectFirst, SelectLast, SelectLeft, SelectPageDown, SelectPageUp,
        SelectRight, SelectUp,
    },
    component::{
        ActiveTheme as _, Disableable as _, IconName, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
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
    ThemeRoles, ViewHost,
    elements::{
        self, CHEVRON_PLACE, CHEVRON_SIZE, ICON_GAP, ICON_SIZE, INDENT, MenuLine, PADDING,
        PLATE_MARGIN, PLATE_RADIUS, ROW_HEIGHT, WITHOUT_FOCUS,
    },
    guarded_listener, guarded_subscribe,
};

use super::commit::name_and_directory;
use crate::{
    commit::{
        COLLAPSE_ALL, Commit, DROP_SHELVED, EXPAND_ALL, REFRESH, SHOW_SHELVED_DIFF, ShelfRequest,
        UNSHELVE, UNSHELVE_AND_DROP, commands::SHELF_KEY,
    },
    shelf::{ShelfSource, ShelvedEntry, ShelvedFile, ShelvedKind, file_row, split_row},
};

/// The time zone and the moment of the words of when, for the tests.
pub use jiff::{Timestamp, tz::TimeZone};

/// How many rows Page Up and Page Down go before the list is laid out.
const PAGE: usize = 10;

/// Element ids for the tests and the pictures.
pub const LIST_ID: &str = "shelf-list";
pub const TOOLBAR_ID: &str = "shelf-toolbar";

/// The id of the button of a command in the strip.
pub fn button_id(command: &str) -> SharedString {
    SharedString::from(format!("shelf-button:{command}"))
}

/// The id of a row: `<id of the entry>` or `<id>:<path>`.
pub fn row_id(id: &str) -> SharedString {
    SharedString::from(format!("shelf-row:{id}"))
}

/// A row as it is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ShelfRow {
    id: String,
    /// The entry, and for a file its place among the files of the entry.
    entry: usize,
    file: Option<usize>,
}

/// The open menu of the right button.
struct OpenMenu {
    menu: Entity<PopupMenu>,
    position: Point<Pixels>,
    lines: Vec<MenuLine>,
    _dismissed: Subscription,
}

/// What the entries are now.
enum Entries {
    /// Not read yet.
    Reading,
    NoRepository,
    Failed(String),
    Read(Vec<ShelvedEntry>),
}

/// The view of the tab.
pub struct ShelfView {
    commit: Arc<Commit>,
    source: Arc<dyn ShelfSource>,
    host: Rc<dyn ViewHost>,
    focus: FocusHandle,
    entries: Entries,
    /// The files of the entries read so far, by the id of the entry; an id is a commit and never changes.
    files: HashMap<String, Result<Vec<ShelvedFile>, String>>,
    expanded: BTreeSet<String>,
    selected: Option<String>,
    rows: Vec<ShelfRow>,
    /// The news of the stash the view read for last (`State::shelf_news`).
    seen_news: u64,
    reading: Option<Task<()>>,
    again: bool,
    reading_files: HashMap<String, Task<()>>,
    scroll: UniformListScrollHandle,
    menu: Option<OpenMenu>,
    zone: Option<jiff::tz::TimeZone>,
    _following: Task<()>,
}

impl ShelfView {
    pub fn new(
        commit: Arc<Commit>,
        source: Arc<dyn ShelfSource>,
        host: Rc<dyn ViewHost>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let seen_news = commit.lock().shelf_news;
        let following = {
            let commit = commit.clone();
            cx.spawn_in(window, async move |view, cx| {
                let mut seen = commit.signal().seen();
                loop {
                    seen = commit.signal().after(seen).await;
                    if view.update(cx, |view, cx| view.followed(cx)).is_err() {
                        return;
                    }
                }
            })
        };
        let mut view = Self {
            commit,
            source,
            host,
            focus: cx.focus_handle(),
            entries: Entries::Reading,
            files: HashMap::new(),
            expanded: BTreeSet::new(),
            selected: None,
            rows: Vec::new(),
            seen_news,
            reading: None,
            again: false,
            reading_files: HashMap::new(),
            scroll: UniformListScrollHandle::new(),
            menu: None,
            zone: jiff::tz::TimeZone::try_system().ok(),
            _following: following,
        };
        view.read(cx);
        view
    }

    /// A view with the time zone of a test, so that the words of the dates do not depend on the machine.
    pub fn set_zone(&mut self, zone: jiff::tz::TimeZone, cx: &mut Context<Self>) {
        self.zone = Some(zone);
        cx.notify();
    }

    /// The state of the plugin changed: the stash is read again when it may have changed; a command asked to expand or
    /// collapse every entry.
    fn followed(&mut self, cx: &mut Context<Self>) {
        let news = self.commit.lock().shelf_news;
        if news != self.seen_news {
            self.seen_news = news;
            self.read(cx);
        }
        match self.commit.take_shelf_request() {
            Some(ShelfRequest::ExpandAll) => self.set_all_expanded(true, cx),
            Some(ShelfRequest::CollapseAll) => self.set_all_expanded(false, cx),
            None => {}
        }
    }

    /// Reads the entries in the background; news that come meanwhile read them again after.
    fn read(&mut self, cx: &mut Context<Self>) {
        if self.reading.is_some() {
            self.again = true;
            return;
        }
        let reading = self.source.entries();
        self.reading = Some(cx.spawn(async move |this, cx| {
            let read = reading.await;
            let _ = this.update(cx, |this, cx| {
                this.reading = None;
                this.entries = match read {
                    Ok(None) => Entries::NoRepository,
                    Ok(Some(entries)) => Entries::Read(entries),
                    Err(problem) => Entries::Failed(problem),
                };
                // The files of an entry that is gone are no more; the expanded ones that are there are read.
                let ids: BTreeSet<String> = this
                    .entry_list()
                    .iter()
                    .map(|entry| entry.id.clone())
                    .collect();
                this.expanded.retain(|id| ids.contains(id));
                this.files.retain(|id, _| ids.contains(id));
                for id in this.expanded.clone() {
                    this.read_files(&id, cx);
                }
                this.make_rows();
                if this
                    .selected
                    .as_ref()
                    .is_some_and(|selected| this.position(selected).is_none())
                {
                    this.selected = None;
                }
                if std::mem::take(&mut this.again) {
                    this.read(cx);
                }
                cx.notify();
            });
        }));
    }

    fn read_files(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.files.contains_key(id) || self.reading_files.contains_key(id) {
            return;
        }
        let reading = self.source.files(id);
        let key = id.to_owned();
        let task = cx.spawn(async move |this, cx| {
            let read = reading.await;
            let _ = this.update(cx, |this, cx| {
                this.reading_files.remove(&key);
                this.files.insert(key, read);
                this.make_rows();
                cx.notify();
            });
        });
        self.reading_files.insert(id.to_owned(), task);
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
            rows.push(ShelfRow {
                id: entry.id.clone(),
                entry: at,
                file: None,
            });
            if !self.expanded.contains(&entry.id) {
                continue;
            }
            if let Some(Ok(files)) = self.files.get(&entry.id) {
                for (place, file) in files.iter().enumerate() {
                    rows.push(ShelfRow {
                        id: file_row(&entry.id, &file.path),
                        entry: at,
                        file: Some(place),
                    });
                }
            }
        }
        self.rows = rows;
    }

    fn position(&self, id: &str) -> Option<usize> {
        self.rows.iter().position(|row| row.id == id)
    }

    fn selected_row(&self) -> Option<&ShelfRow> {
        let selected = self.selected.as_deref()?;
        self.rows.iter().find(|row| row.id == selected)
    }

    fn select(&mut self, at: usize, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get(at) {
            self.selected = Some(row.id.clone());
            self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    /// Up or down by `by` rows, stopping at the ends.
    pub fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        if self.rows.is_empty() {
            return;
        }
        let last = self.rows.len() - 1;
        let at = match self.selected.as_deref().and_then(|id| self.position(id)) {
            None if by > 0 => 0,
            None => last,
            Some(at) => at.saturating_add_signed(by).min(last),
        };
        self.select(at, cx);
    }

    /// Expands or collapses an entry; its files are read the first time.
    pub fn set_expanded(&mut self, id: &str, expanded: bool, cx: &mut Context<Self>) {
        match expanded {
            true => {
                self.expanded.insert(id.to_owned());
                self.read_files(id, cx);
            }
            false => {
                self.expanded.remove(id);
                // The selected file of a collapsed entry: the entry is selected.
                if self
                    .selected
                    .as_deref()
                    .is_some_and(|selected| split_row(selected).0 == id)
                {
                    self.selected = Some(id.to_owned());
                }
            }
        }
        self.make_rows();
        cx.notify();
    }

    fn set_all_expanded(&mut self, expanded: bool, cx: &mut Context<Self>) {
        let ids: Vec<String> = self
            .entry_list()
            .iter()
            .map(|entry| entry.id.clone())
            .collect();
        for id in ids {
            self.set_expanded(&id, expanded, cx);
        }
    }

    fn left(&mut self, cx: &mut Context<Self>) {
        let Some(row) = self.selected_row().cloned() else {
            return self.step(1, cx);
        };
        match row.file {
            Some(_) => {
                let entry = split_row(&row.id).0.to_owned();
                if let Some(at) = self.position(&entry) {
                    self.select(at, cx);
                }
            }
            None => self.set_expanded(&row.id, false, cx),
        }
    }

    fn right(&mut self, cx: &mut Context<Self>) {
        let Some(row) = self.selected_row().cloned() else {
            return self.step(1, cx);
        };
        if row.file.is_some() {
            return;
        }
        match self.expanded.contains(&row.id) {
            false => self.set_expanded(&row.id, true, cx),
            true => self.step(1, cx),
        }
    }

    /// Enter, a double click: the difference of a file; an entry expands or collapses.
    fn activate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.selected_row().cloned() else {
            return;
        };
        match row.file {
            Some(_) => self.run(SHOW_SHELVED_DIFF, window, cx),
            None => {
                let expanded = self.expanded.contains(&row.id);
                self.set_expanded(&row.id, !expanded, cx);
            }
        }
    }

    /// Runs a command with the focus in the list, so that it gets the selected row.
    fn run(&self, command: &str, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
        self.host.run(command, window, cx);
    }

    /// The selected row, for the tests.
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// The lines of the open menu, for the tests.
    pub fn menu_lines(&self) -> Option<&[MenuLine]> {
        self.menu.as_ref().map(|menu| menu.lines.as_slice())
    }

    /// What the tab shows, in a line: for the tests and the scenario.
    pub fn describe(&self) -> String {
        let what = match &self.entries {
            Entries::Reading => "loading".to_owned(),
            Entries::NoRepository => "no repository".to_owned(),
            Entries::Failed(problem) => format!("failed: {problem}"),
            Entries::Read(entries) if entries.is_empty() => "empty".to_owned(),
            Entries::Read(entries) => format!("{} shelved", entries.len()),
        };
        let selected = self.selected.clone().unwrap_or_default();
        format!("{what} at {selected:?}")
    }

    /// The rows as they read, one a line: for the tests.
    pub fn rows_text(&self) -> Vec<String> {
        self.rows
            .iter()
            .map(|row| {
                let (label, detail, time) = self.texts_of(row);
                let mut line = format!("{}{label}", "  ".repeat(usize::from(row.file.is_some())));
                for part in [detail, time].into_iter().flatten() {
                    line.push_str(&format!(" · {part}"));
                }
                line
            })
            .collect()
    }

    /// The label of a row, what is muted after it, and when.
    fn texts_of(
        &self,
        row: &ShelfRow,
    ) -> (SharedString, Option<SharedString>, Option<SharedString>) {
        let entry = &self.entry_list()[row.entry];
        match row.file.and_then(|file| self.file_of(&entry.id, file)) {
            Some(file) => {
                let shown = self
                    .source
                    .in_project(&file.path)
                    .unwrap_or_else(|| file.path.clone());
                let (name, directory) = name_and_directory(&shown);
                let directory =
                    (!directory.is_empty()).then(|| SharedString::from(directory.to_owned()));
                (name.into(), directory, None)
            }
            None => {
                let branch = entry.branch.as_ref().map(|branch| {
                    self.host
                        .message(&Message::new("shelf.on-branch").with("branch", branch.as_str()))
                });
                let time = self.zone.as_ref().map(|zone| {
                    self.host
                        .message(&time_words(entry.time, jiff::Timestamp::now(), zone))
                });
                (entry.message.clone().into(), branch, time)
            }
        }
    }

    fn file_of(&self, id: &str, place: usize) -> Option<&ShelvedFile> {
        match self.files.get(id) {
            Some(Ok(files)) => files.get(place),
            _ => None,
        }
    }

    fn open_menu(
        &mut self,
        at: usize,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.select(at, cx);
        let lines = self.menu_of_selected();
        let Some(menu) = elements::open_menu(lines.clone(), &self.focus, window, cx) else {
            return;
        };
        let dismissed = guarded_subscribe(
            cx,
            &menu,
            "views/shelf.rs the menu",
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

    /// The menu of the selected row: Unshelve, Unshelve and Drop, Show Diff of a file, Drop.
    pub fn menu_of_selected(&self) -> Vec<MenuLine> {
        let Some(row) = self.selected_row() else {
            return Vec::new();
        };
        let item = |command: &str, key: &str, available: bool| MenuLine::Item {
            command: command.to_owned().into(),
            title: self.host.text(key),
            available,
        };
        vec![
            item(UNSHELVE, "shelf.buttons.unshelve", true),
            item(UNSHELVE_AND_DROP, "shelf.buttons.unshelve-and-drop", true),
            item(
                SHOW_SHELVED_DIFF,
                "shelf.buttons.show-diff",
                row.file.is_some(),
            ),
            MenuLine::Separator,
            item(DROP_SHELVED, "shelf.buttons.drop", true),
        ]
    }

    fn render_row(&self, at: usize, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let row = self.rows.get(at)?.clone();
        let theme = cx.theme();
        let selected = self.selected.as_deref() == Some(row.id.as_str());
        let has_focus = self.focus.contains_focused(window, cx);
        let background = selected.then(|| match has_focus {
            true => theme.list_active,
            false => theme.list_active.opacity(WITHOUT_FOCUS),
        });
        let hovered = theme.list_hover;
        let muted = theme.muted_foreground;
        let (label, detail, time) = self.texts_of(&row);
        let entry_id = split_row(&row.id).0.to_owned();
        let file = row
            .file
            .and_then(|file| self.file_of(&entry_id, file))
            .cloned();
        let expanded = row.file.is_none().then(|| self.expanded.contains(&row.id));
        let chevron = expanded.map(|open| {
            let id = row.id.clone();
            div()
                .id("chevron")
                .child(elements::chevron(open, CHEVRON_SIZE, cx))
                .on_click(guarded_listener(
                    cx,
                    "views/shelf.rs the arrow",
                    move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.set_expanded(&id, !open, cx);
                    },
                ))
        });
        let (icon, color, kind) = match &file {
            Some(file) => (
                ContractIcon::File(file.path.clone()),
                Some(kind_color(file.kind, cx)),
                Some(self.host.text(kind_key(file.kind))),
            ),
            None => (ContractIcon::Action(ActionIcon::Stash), None, None),
        };
        let spoken = [Some(label.clone()), kind, detail.clone(), time.clone()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(", ");
        let depth = usize::from(row.file.is_some());
        let plate = h_flex()
            .size_full()
            .min_w_0()
            .items_center()
            .rounded(PLATE_RADIUS)
            .pl(PADDING + INDENT * depth as f32)
            .pr(PADDING)
            .when_some(background, |plate, background| plate.bg(background))
            .when(!selected, |plate| {
                plate.group_hover("shelf-row", move |plate| plate.bg(hovered))
            })
            .child(
                div()
                    .w(CHEVRON_PLACE)
                    .flex_none()
                    .flex()
                    .items_center()
                    .children(chevron),
            )
            .child(
                div()
                    .flex_none()
                    .mr(ICON_GAP)
                    .child(elements::icon(&icon, ICON_SIZE, None, cx)),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_shrink(0.01)
                    .truncate()
                    .when_some(color, |this, color| this.text_color(color))
                    .child(label),
            )
            .children(detail.map(|detail| {
                div()
                    .min_w_0()
                    .flex_shrink(1.)
                    .ml_2()
                    .truncate()
                    .text_color(muted)
                    .child(detail)
            }))
            .child(div().flex_1())
            .children(time.map(|time| div().flex_none().ml_2().text_color(muted).child(time)));
        let id = row.id.clone();
        Some(
            div()
                .id(row_id(&row.id))
                .test_support()
                .group("shelf-row")
                .h(ROW_HEIGHT)
                .w_full()
                .flex()
                .px(PLATE_MARGIN)
                .role(Role::TreeItem)
                .aria_label(SharedString::from(spoken))
                .aria_selected(selected)
                .aria_level(depth + 1)
                .when_some(expanded, |row, open| row.aria_expanded(open))
                .child(plate)
                .on_click(guarded_listener(
                    cx,
                    "views/shelf.rs a row",
                    move |this, event: &ClickEvent, window, cx| {
                        window.focus(&this.focus, cx);
                        let Some(at) = this.position(&id) else {
                            return;
                        };
                        this.select(at, cx);
                        if event.click_count() == 2 {
                            this.activate(window, cx);
                        }
                    },
                ))
                .on_mouse_up(
                    MouseButton::Right,
                    guarded_listener(
                        cx,
                        "views/shelf.rs the right button",
                        move |this, event: &MouseUpEvent, window, cx| {
                            cx.stop_propagation();
                            this.open_menu(at, event.position, window, cx);
                        },
                    ),
                )
                .into_any_element(),
        )
    }

    /// The strip: Refresh; Unshelve, Unshelve and Drop, Drop, Show Diff; Expand All, Collapse All.
    fn render_toolbar(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let row = self.selected_row().cloned();
        let has_entries = !self.entry_list().is_empty();
        let is_file = row.as_ref().is_some_and(|row| row.file.is_some());
        let groups: [&[(&'static str, &str, Picture, bool)]; 3] = [
            &[(
                REFRESH,
                "shelf.buttons.refresh",
                Picture::Contract(ActionIcon::Refresh),
                true,
            )],
            &[
                (
                    UNSHELVE,
                    "shelf.buttons.unshelve",
                    Picture::Kit(IconName::ArrowUp),
                    row.is_some(),
                ),
                (
                    UNSHELVE_AND_DROP,
                    "shelf.buttons.unshelve-and-drop",
                    Picture::Kit(IconName::Inbox),
                    row.is_some(),
                ),
                (
                    DROP_SHELVED,
                    "shelf.buttons.drop",
                    Picture::Kit(IconName::Delete),
                    row.is_some(),
                ),
                (
                    SHOW_SHELVED_DIFF,
                    "shelf.buttons.show-diff",
                    Picture::Kit(IconName::Replace),
                    is_file,
                ),
            ],
            &[
                (
                    EXPAND_ALL,
                    "shelf.buttons.expand-all",
                    Picture::Contract(ActionIcon::ExpandAll),
                    has_entries,
                ),
                (
                    COLLAPSE_ALL,
                    "shelf.buttons.collapse-all",
                    Picture::Contract(ActionIcon::CollapseAll),
                    has_entries,
                ),
            ],
        ];
        let mut strip = h_flex()
            .id(TOOLBAR_ID)
            .test_support()
            .role(Role::Toolbar)
            .aria_label(self.host.text("shelf.toolbar"))
            .flex_none()
            .w_full()
            .px_1()
            .py_1()
            .gap_0p5()
            .items_center()
            .border_b_1()
            .border_color(theme.border);
        for (group, buttons) in groups.into_iter().enumerate() {
            if group > 0 {
                strip = strip.child(div().w(px(1.)).h(px(16.)).mx_1().bg(theme.border));
            }
            for (command, title, picture, enabled) in buttons {
                let title = self.host.text(title);
                let tooltip = match elements::shortcut(command, window, cx) {
                    Some(keys) => SharedString::from(format!("{title}  {keys}")),
                    None => title.clone(),
                };
                let button = Button::new(button_id(command))
                    .ghost()
                    .small()
                    .tooltip(tooltip)
                    .disabled(!*enabled);
                let button = match picture {
                    Picture::Contract(icon) => button.child(elements::icon(
                        &ContractIcon::Action(*icon),
                        ICON_SIZE,
                        None,
                        cx,
                    )),
                    Picture::Kit(name) => button.icon(name.clone()),
                };
                let command: &'static str = command;
                strip = strip.child(
                    div()
                        .id(SharedString::from(format!("shelf-{command}-place")))
                        .test_support()
                        .aria_label(title)
                        .child(button.on_click(guarded_listener(
                            cx,
                            "views/shelf.rs a button",
                            move |this, _: &ClickEvent, window, cx| this.run(command, window, cx),
                        ))),
                );
            }
        }
        strip.into_any_element()
    }

    fn render_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let empty = match &self.entries {
            Entries::Reading => Some(self.host.text("shelf.loading")),
            Entries::NoRepository => Some(self.host.text("shelf.no-repository")),
            Entries::Failed(problem) => Some(
                self.host
                    .message(&Message::new("shelf.failed").with("reason", problem.as_str())),
            ),
            Entries::Read(entries) if entries.is_empty() => Some(self.host.text("shelf.empty")),
            Entries::Read(_) => None,
        };
        if let Some(empty) = empty {
            return div()
                .id("shelf-empty")
                .test_support()
                .role(Role::Status)
                .size_full()
                .p_4()
                .text_color(cx.theme().muted_foreground)
                .child(empty)
                .into_any_element();
        }
        let rows = cx.processor(|this, rows: Range<usize>, window, cx| {
            rows.filter_map(|row| this.render_row(row, window, cx))
                .collect::<Vec<_>>()
        });
        div()
            .id(LIST_ID)
            .test_support()
            .role(Role::Tree)
            .aria_label(self.host.text("shelf.list"))
            .size_full()
            .py_1()
            .child(
                uniform_list("shelf-rows", self.rows.len(), rows)
                    .track_scroll(&self.scroll)
                    .size_full(),
            )
            .vertical_scrollbar(&self.scroll)
            .into_any_element()
    }

    fn page(&self) -> isize {
        let shown = self.scroll.0.borrow().last_item_size;
        let rows = self.rows.len();
        let in_sight = shown.filter(|_| rows > 0).map(|size| {
            let row = size.contents.height / rows as f32;
            (size.item.height / row).floor() as usize
        });
        in_sight.unwrap_or(PAGE).saturating_sub(1).max(1) as isize
    }
}

/// The picture of a button.
#[derive(Clone)]
enum Picture {
    Contract(ActionIcon),
    Kit(IconName),
}

/// When an entry was shelved, in words: today and yesterday with the time, an older one with its date.
pub fn time_words(seconds: i64, now: jiff::Timestamp, zone: &jiff::tz::TimeZone) -> Message {
    let Ok(when) = jiff::Timestamp::from_second(seconds) else {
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

fn kind_color(kind: ShelvedKind, cx: &App) -> gpui_kit::Hsla {
    let colors = ThemeRoles::global(cx).vcs;
    match kind {
        ShelvedKind::Added => colors.added,
        ShelvedKind::Modified => colors.modified,
        ShelvedKind::Deleted => colors.deleted,
        ShelvedKind::Renamed => colors.renamed,
        ShelvedKind::Untracked => colors.untracked,
    }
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

impl Focusable for ShelfView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ShelfView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let mut context = KeyContext::parse(SHELF_KEY).unwrap_or_default();
        if let Some(selected) = &self.selected {
            context.set(elements::ELEMENT, selected.clone());
        }
        let menu = self.menu.as_ref().map(|open| {
            deferred(anchored().position(open.position).child(open.menu.clone())).with_priority(1)
        });
        v_flex()
            .id("git-shelf")
            .size_full()
            .bg(theme.sidebar)
            .text_color(theme.sidebar_foreground)
            .text_size(webcyclone_view_api::theme::UI_TEXT_SIZE)
            .child(self.render_toolbar(window, cx))
            .child(
                div()
                    .id("shelf-keys")
                    .key_context(context)
                    .track_focus(&self.focus)
                    .flex_1()
                    .min_h_0()
                    .on_action(guarded_listener(
                        cx,
                        "views/shelf.rs up",
                        |this, _: &SelectUp, _, cx| this.step(-1, cx),
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/shelf.rs down",
                        |this, _: &SelectDown, _, cx| this.step(1, cx),
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/shelf.rs left",
                        |this, _: &SelectLeft, _, cx| this.left(cx),
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/shelf.rs right",
                        |this, _: &SelectRight, _, cx| this.right(cx),
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/shelf.rs enter",
                        |this, _: &Confirm, window, cx| this.activate(window, cx),
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/shelf.rs page up",
                        |this, _: &SelectPageUp, _, cx| {
                            let page = this.page();
                            this.step(-page, cx)
                        },
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/shelf.rs page down",
                        |this, _: &SelectPageDown, _, cx| {
                            let page = this.page();
                            this.step(page, cx)
                        },
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/shelf.rs home",
                        |this, _: &SelectFirst, _, cx| this.select(0, cx),
                    ))
                    .on_action(guarded_listener(
                        cx,
                        "views/shelf.rs end",
                        |this, _: &SelectLast, _, cx| {
                            let last = this.rows.len().saturating_sub(1);
                            this.select(last, cx)
                        },
                    ))
                    .child(self.render_list(cx)),
            )
            .children(menu)
    }
}

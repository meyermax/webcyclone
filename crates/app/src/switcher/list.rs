//! The list of projects (UI-9, docs/decisions/0048): Open… first; the open projects in the order of the tabs,
//! the one of the window marked, the ones that wait for the user too (REL-3); the recent projects that are
//! not open, the last one first, the ones whose directory is gone marked and not chosen. Every project has its
//! badge, its name, its path with `~` for the home directory and the branch of its repository.
//!
//! Typing looks for a project by its name and its path: the projects whose name matches come before the ones
//! whose path only matches, and among equal ones the one opened last comes first (the order of Recent
//! Projects before this list put the last one first whatever matched, docs/plans/stage-2a/
//! report-step-4-acceptance.md). Enter brings an open project to the front, opens a recent one, or asks for a
//! directory; Escape closes the list.
//!
//! The list opens at once with what the process knows; whether the directories are there and their branches
//! come from the disk in the background, each within [`LOOK_LIMIT`](super::LOOK_LIMIT), and what comes later
//! is not shown (AR-4).

use std::{path::PathBuf, rc::Rc};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, WindowId,
    base::actions::Cancel,
    component::{
        ActiveTheme as _, Disableable as _, IndexPath,
        command::{Command, CommandGroup, CommandItem, CommandState},
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use rust_i18n::t;
use webcyclone_core::fuzzy_score;
use webcyclone_ui::commands::RunCommand;

use super::{Close, LOOK_LIMIT, Look, badge, look_at, name_of};
use crate::{
    open,
    plugin::OPEN_PROJECT,
    projects::{project_windows, roots_in_open_order},
    recent, tabs,
};

/// Element id of the list.
pub const PROJECT_LIST_ID: &str = "project-list";
/// Where the list says why there is nothing to choose, or what is wrong with the file of recent projects.
pub const PROJECT_LIST_NOTE_ID: &str = "project-list-note";

/// How wide the list is.
pub(crate) const WIDTH: Pixels = px(560.);
/// What the list leaves below it in the window, at least.
const BELOW: Pixels = px(24.);

/// A project of the list.
#[derive(Clone, Debug)]
struct Row {
    root: PathBuf,
    /// The window of an open project, also of one that waits.
    window: Option<AnyWindowHandle>,
    /// The name of the directory: the badge.
    name: SharedString,
    /// What the row calls it: the title of its tab for an open project, else the name.
    title: SharedString,
    /// Where it is, the home directory as `~`.
    path: SharedString,
    /// The project of the window over which the list is open.
    is_current: bool,
    /// The place in the list of recent projects, the last opened first; the open projects it does not have
    /// come after it.
    recency: usize,
    /// What the disk said, once it did in time.
    look: Option<Look>,
}

impl Row {
    fn is_open(&self) -> bool {
        self.window.is_some()
    }

    fn is_gone(&self) -> bool {
        !self.is_open() && self.look.as_ref().is_some_and(|look| !look.is_there)
    }

    fn branch(&self) -> Option<&str> {
        self.look.as_ref()?.branch.as_deref()
    }

    /// What a screen reader says and a test sees.
    fn label(&self, searching: bool) -> SharedString {
        let mut label = t!("project_list.row", name = self.title, path = self.path).into_owned();
        if let Some(branch) = self.branch() {
            label = t!("project_list.row_with_branch", row = label, branch = branch).into_owned();
        }
        let mark = if self.is_current {
            Some(t!("project_list.current"))
        } else if self.is_open() && searching {
            Some(t!("project_list.open"))
        } else if self.is_gone() {
            Some(t!("project_list.gone"))
        } else {
            None
        };
        match mark {
            Some(mark) => format!("{label} ({mark})").into(),
            None => label.into(),
        }
    }
}

/// What a row of the list shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    /// Open…: asks the system for a directory.
    Open,
    Project(usize),
}

/// A part of the list, with its heading.
struct Group {
    heading: Option<SharedString>,
    entries: Vec<Entry>,
}

pub struct ProjectList {
    rows: Vec<Row>,
    palette: Entity<CommandState>,
    query: SharedString,
    groups: Rc<Vec<Group>>,
    /// The entry to highlight after the next frame.
    highlighted: Option<IndexPath>,
    /// What was wrong with the file of the recent projects when it was read.
    problem: Option<String>,
    /// The time to look at the disk is over: what it says later is not shown.
    looked: bool,
    is_open: bool,
    close: Close,
}

impl ProjectList {
    /// The list as it is open over the window `here`.
    pub(crate) fn new(
        here: WindowId,
        close: Close,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (recent, problem) = recent::list(cx);
        let rows = rows(here, &recent, cx);
        for (index, row) in rows.iter().enumerate() {
            let looking = look_at(row.root.clone(), cx);
            cx.spawn(async move |this, cx| {
                let look = looking.await;
                let _ = this.update(cx, |this, cx| this.saw(index, look, cx));
            })
            .detach();
        }
        let limit = cx.background_executor().timer(LOOK_LIMIT);
        cx.spawn(async move |this, cx| {
            limit.await;
            let _ = this.update(cx, |this, cx| {
                this.looked = true;
                cx.notify();
            });
        })
        .detach();
        let mut this = Self {
            rows,
            palette: cx.new(|cx| CommandState::new(window, cx)),
            query: SharedString::default(),
            groups: Rc::default(),
            highlighted: None,
            problem,
            looked: false,
            is_open: true,
            close,
        };
        this.find();
        this
    }

    /// The disk said this about the project of a row; too late, it is not shown.
    fn saw(&mut self, row: usize, look: Look, cx: &mut Context<Self>) {
        if self.looked {
            return;
        }
        let Some(found) = self.rows.get_mut(row) else {
            return;
        };
        found.look = Some(look);
        // The highlighted entry stays, unless it cannot be chosen now.
        let highlighted = self.palette.read(cx).selected_index();
        self.find();
        if let Some(highlighted) = highlighted
            && self
                .entry(highlighted)
                .is_some_and(|entry| self.can_choose(entry))
        {
            self.highlighted = Some(highlighted);
        }
        cx.notify();
    }

    fn entry(&self, index: IndexPath) -> Option<Entry> {
        let group = self.groups.get(index.section)?;
        group.entries.get(index.row).copied()
    }

    fn can_choose(&self, entry: Entry) -> bool {
        match entry {
            Entry::Open => true,
            Entry::Project(row) => self.rows.get(row).is_some_and(|row| !row.is_gone()),
        }
    }

    /// The entries for the query, and the one to highlight.
    fn find(&mut self) {
        let query = self.query.trim().to_owned();
        let groups = match query.is_empty() {
            true => self.everything(),
            false => self.found(&query),
        };
        self.groups = Rc::new(groups);
        self.highlighted = self.first_to_highlight(query.is_empty());
    }

    /// Without a query: Open…, the open projects, the recent ones.
    fn everything(&self) -> Vec<Group> {
        let projects = |open: bool| -> Vec<Entry> {
            let rows = self.rows.iter().enumerate();
            let rows = rows.filter(|(_, row)| row.is_open() == open);
            rows.map(|(index, _)| Entry::Project(index)).collect()
        };
        let groups = [
            (None, vec![Entry::Open]),
            (Some(t!("project_list.open_projects")), projects(true)),
            (Some(t!("project_list.recent_projects")), projects(false)),
        ];
        let groups = groups
            .into_iter()
            .filter(|(_, entries)| !entries.is_empty());
        let groups = groups.map(|(heading, entries)| Group {
            heading: heading.map(|heading| heading.into_owned().into()),
            entries,
        });
        groups.collect()
    }

    /// With a query: the projects whose name matches, then the ones whose path matches, the last opened
    /// first among equals.
    fn found(&self, query: &str) -> Vec<Group> {
        let mut found: Vec<(u8, usize, usize)> = self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(index, row)| {
                let kind = if fuzzy_score(query, &row.title).is_some() {
                    0
                } else if fuzzy_score(query, &row.path).is_some() {
                    1
                } else {
                    return None;
                };
                Some((kind, row.recency, index))
            })
            .collect();
        found.sort();
        let entries: Vec<Entry> = found
            .into_iter()
            .map(|(_, _, index)| Entry::Project(index))
            .collect();
        match entries.is_empty() {
            true => Vec::new(),
            false => vec![Group {
                heading: None,
                entries,
            }],
        }
    }

    /// The first project other than the one of the window — the list is most often opened to go to another
    /// one: without a query, the first other open project, else the first recent one that can be chosen, else
    /// Open…; with a query, the first that matches; the one of the window when nothing else does.
    fn first_to_highlight(&self, everything: bool) -> Option<IndexPath> {
        let at = |section: usize, row: usize| Some(IndexPath::new(row).section(section));
        let groups = self.groups.iter().enumerate();
        let mut entries = groups.flat_map(|(section, group)| {
            let entries = group.entries.iter().enumerate();
            entries.map(move |(row, entry)| (section, row, *entry))
        });
        let wanted = |entry: Entry| match entry {
            Entry::Open => !everything,
            Entry::Project(row) => {
                let row = &self.rows[row];
                !row.is_gone() && !row.is_current
            }
        };
        if let Some((section, row, _)) = entries.clone().find(|(_, _, entry)| wanted(*entry)) {
            return at(section, row);
        }
        let choosable = entries.find(|(_, _, entry)| self.can_choose(*entry));
        choosable.and_then(|(section, row, _)| at(section, row))
    }

    fn on_query(&mut self, query: &str, cx: &mut Context<Self>) {
        self.query = SharedString::new(query);
        self.find();
        cx.notify();
    }

    /// Brings an open project to the front, opens a recent one, or asks for a directory; a project whose
    /// directory is gone is not chosen.
    fn choose(&mut self, entry: Entry, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_choose(entry) {
            return;
        }
        self.is_open = false;
        (self.close)(window, cx);
        match entry {
            Entry::Open => {
                window.dispatch_action(Box::new(RunCommand::new(OPEN_PROJECT)), cx);
            }
            Entry::Project(row) => {
                let row = self.rows[row].clone();
                match row.window {
                    // One that waits comes to the front and is put together there (REL-3).
                    Some(window) => tabs::activate_window(window, cx),
                    None => open::open_directory(row.root, cx),
                }
            }
        }
    }

    fn highlight(&self, index: IndexPath, window: &mut Window, cx: &mut Context<Self>) {
        self.palette.update(cx, |palette, cx| {
            palette.set_selected_index(Some(index), window, cx);
        });
    }

    fn note(&self) -> Option<SharedString> {
        if let Some(problem) = &self.problem {
            return Some(t!("project_list.unreadable", reason = problem).into());
        }
        let has_projects = self.groups.iter().any(|group| {
            let mut entries = group.entries.iter();
            entries.any(|entry| matches!(entry, Entry::Project(_)))
        });
        if has_projects {
            return None;
        }
        Some(match (self.rows.is_empty(), self.query.trim().is_empty()) {
            (_, false) => t!("project_list.nothing").into(),
            (true, true) => t!("project_list.none").into(),
            (false, true) => return None,
        })
    }

    /// The entries that are shown, as a screen reader says them, a heading as `# Heading`: for the tests.
    pub fn rows(&self) -> Vec<String> {
        let searching = !self.query.trim().is_empty();
        let mut shown = Vec::new();
        for group in self.groups.iter() {
            if let Some(heading) = &group.heading {
                shown.push(format!("# {heading}"));
            }
            for entry in &group.entries {
                shown.push(match entry {
                    Entry::Open => t!("project_list.open_directory").into_owned(),
                    Entry::Project(row) => self.rows[*row].label(searching).to_string(),
                });
            }
        }
        shown
    }

    /// The entry that Enter chooses now, as [`rows`](Self::rows) has it: for the tests.
    pub fn highlighted(&self, cx: &App) -> Option<String> {
        let index = self.palette.read(cx).selected_index()?;
        let searching = !self.query.trim().is_empty();
        Some(match self.entry(index)? {
            Entry::Open => t!("project_list.open_directory").into_owned(),
            Entry::Project(row) => self.rows[row].label(searching).to_string(),
        })
    }

    /// Whether the list is still open where it was opened.
    pub fn is_open(&self) -> bool {
        self.is_open
    }

    /// The list was closed where it was open.
    pub(crate) fn closed(&mut self) {
        self.is_open = false;
    }

    /// What has the focus while the list is open: its field of the query.
    pub(crate) fn focus(&self, cx: &App) -> FocusHandle {
        self.palette.focus_handle(cx)
    }

    fn item(&self, entry: Entry) -> CommandItem {
        let searching = !self.query.trim().is_empty();
        match entry {
            Entry::Open => {
                let label = SharedString::from(t!("project_list.open_directory").into_owned());
                let shown = label.clone();
                CommandItem::new().label(label).child(move |_, cx| {
                    let directory = webcyclone_ui::icons::picture(
                        &webcyclone_core::api::icons::Icon::Directory,
                    );
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(directory.element(cx).size(px(16.)))
                        .child(shown.clone())
                })
            }
            Entry::Project(row) => {
                let row = &self.rows[row];
                item(row, row.label(searching), searching)
            }
        }
    }
}

/// A project as a row: its badge; its name, the mark and the branch on the first line; its path below.
fn item(row: &Row, label: SharedString, searching: bool) -> CommandItem {
    let (name, title, path) = (row.name.clone(), row.title.clone(), row.path.clone());
    let branch = row
        .branch()
        .map(|branch| SharedString::from(branch.to_owned()));
    let mark = if row.is_current {
        Some(t!("project_list.current"))
    } else if row.is_open() && searching {
        Some(t!("project_list.open"))
    } else if row.is_gone() {
        Some(t!("project_list.gone"))
    } else {
        None
    };
    let mark = mark.map(|mark| SharedString::from(mark.into_owned()));
    let is_gone = row.is_gone();
    CommandItem::new()
        .label(label)
        .disabled(is_gone)
        .child(move |_, cx| {
            let muted = cx.theme().muted_foreground;
            let branch_icon = webcyclone_ui::icons::branch().element(cx);
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_2p5()
                .py_0p5()
                .child(badge::badge(&name, badge::Size::Row, cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .min_w_0()
                                .child(
                                    div()
                                        .flex_none()
                                        .max_w(px(260.))
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .when(is_gone, |name| name.line_through().text_color(muted))
                                        .child(title.clone()),
                                )
                                .children(mark.clone().map(|mark| {
                                    div().flex_none().text_xs().text_color(muted).child(mark)
                                }))
                                .child(div().flex_1())
                                .children(branch.clone().map(|branch| {
                                    div()
                                        .flex()
                                        .flex_none()
                                        .max_w(px(200.))
                                        .items_center()
                                        .gap_1()
                                        .text_xs()
                                        .text_color(muted)
                                        .child(branch_icon.size(px(12.)).text_color(muted))
                                        .child(
                                            div()
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_ellipsis()
                                                .child(branch),
                                        )
                                })),
                        )
                        .child(
                            // The end of a path tells projects apart: what does not fit goes at the start.
                            div()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis_start()
                                .text_xs()
                                .text_color(muted)
                                .child(path.clone()),
                        ),
                )
        })
}

/// The projects of the list: the open ones in the order of the tabs, then the recent ones that are not open.
fn rows(here: WindowId, recent: &[PathBuf], cx: &mut App) -> Vec<Row> {
    // The title of a tab, as the windows have them.
    let open_roots = roots_in_open_order(cx);
    let roots: Vec<PathBuf> = open_roots.iter().map(|(_, root)| root.clone()).collect();
    let titles: Vec<(WindowId, String)> = open_roots
        .iter()
        .map(|(window, _)| window.window_id())
        .zip(tabs::titles(&roots))
        .collect();
    let home = std::env::home_dir();
    let shown_path = |root: &PathBuf| -> SharedString {
        match home
            .as_deref()
            .and_then(|home| root.strip_prefix(home).ok())
        {
            Some(inside) if !inside.as_os_str().is_empty() => {
                format!("~/{}", inside.display()).into()
            }
            _ => root.display().to_string().into(),
        }
    };
    let recency = |roots: &[&PathBuf]| recent.iter().position(|known| roots.contains(&known));
    let mut rows = Vec::new();
    let mut open: Vec<PathBuf> = Vec::new();
    let windows = project_windows(cx);
    for (place, shown) in windows.into_iter().enumerate() {
        let paths = shown.application.as_ref().map(|app| app.paths.clone());
        let mut known: Vec<PathBuf> = vec![shown.root.clone()];
        if let Some(paths) = &paths {
            known.push(paths.root().to_owned());
            known.extend(paths.real_root().map(PathBuf::from));
        }
        let id = shown.window.window_id();
        let name = name_of(&shown.root);
        let title = titles.iter().find(|(window, _)| *window == id);
        let title = title.map_or_else(|| name.clone(), |(_, title)| title.clone());
        let at = recency(&known.iter().collect::<Vec<_>>());
        rows.push(Row {
            root: shown.root.clone(),
            window: Some(shown.window),
            name: name.into(),
            title: title.into(),
            path: shown_path(&shown.root),
            is_current: id == here,
            recency: at.unwrap_or(recent.len() + place),
            look: None,
        });
        open.extend(known);
    }
    for (place, root) in recent.iter().enumerate() {
        if open.contains(root) {
            continue;
        }
        let name = name_of(root);
        rows.push(Row {
            root: root.clone(),
            window: None,
            name: name.clone().into(),
            title: name.into(),
            path: shown_path(root),
            is_current: false,
            recency: place,
            look: None,
        });
    }
    rows
}

impl Focusable for ProjectList {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.palette.focus_handle(cx)
    }
}

impl Render for ProjectList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(index) = self.highlighted.take() {
            // The palette knows the new entries after this frame.
            cx.defer_in(window, move |this, window, cx| {
                this.highlight(index, window, cx)
            });
        }
        let this = cx.weak_entity();
        let groups = self.groups.clone();
        let mut palette = Command::new(&self.palette)
            .filterable(false)
            .bordered(false)
            .placeholder(t!("project_list.placeholder"))
            .empty(|_, _, _| div());
        for group in groups.iter() {
            let items = group.entries.iter().map(|entry| self.item(*entry));
            let mut shown = CommandGroup::new().items(items.collect::<Vec<_>>());
            if let Some(heading) = &group.heading {
                shown = shown.label(heading.clone());
            }
            palette = palette.group(shown);
        }
        // Whole in the window: under the title bar, above its bottom.
        let room = window.viewport_size().height
            - webcyclone_ui::title_bar::TITLE_HEIGHT
            - webcyclone_ui::title_bar::TAB_BAR_HEIGHT
            - BELOW
            - px(56.);
        let palette = palette
            .max_h(room.clamp(px(160.), px(560.)))
            .on_query({
                let this = this.clone();
                move |query, _, cx| {
                    let _ = this.update(cx, |this, cx| this.on_query(query, cx));
                }
            })
            .on_confirm(move |index, window, cx| {
                let Some(entry) = groups
                    .get(index.section)
                    .and_then(|group| group.entries.get(index.row).copied())
                else {
                    return;
                };
                let _ = this.update(cx, |this, cx| this.choose(entry, window, cx));
            });
        let note = self.note();
        let muted = cx.theme().muted_foreground;
        div()
            .id(PROJECT_LIST_ID)
            .test_support()
            .w(WIDTH)
            .aria_label(SharedString::from(t!("commands.recent_projects")))
            // The palette itself would first clear the query.
            .capture_action(cx.listener(|this, _: &Cancel, window, cx| {
                cx.stop_propagation();
                this.is_open = false;
                (this.close)(window, cx);
            }))
            .child(palette)
            .children(note.map(|note| {
                div()
                    .id(PROJECT_LIST_NOTE_ID)
                    .test_support()
                    .aria_label(note.clone())
                    .px_4()
                    .py_3()
                    .text_sm()
                    .text_color(muted)
                    .child(note)
            }))
    }
}

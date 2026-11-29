//! Recent Projects (UI-8): the projects opened before, the last one first, as Recent Files shows the files.
//! Typing looks for a name or a path and keeps the order. A project that is open is marked and comes to the
//! front when chosen; one whose directory is gone is marked and cannot be chosen; any other one opens.

use std::{path::PathBuf, rc::Rc};

use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, Window,
    base::actions::Cancel,
    component::{
        ActiveTheme as _, Disableable as _, IndexPath,
        command::{Command, CommandItem, CommandState},
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use rust_i18n::t;
use webcyclone_core::fuzzy_score;

use crate::{open, project_of, projects::project_windows_in_open_order, recent, tabs, welcome};

/// Element id of the palette.
pub const RECENT_PROJECTS_ID: &str = "recent-projects";
/// Where the palette says why there is nothing to choose, or what is wrong with the list.
pub const RECENT_PROJECTS_NOTE_ID: &str = "recent-projects-note";

const WIDTH: gpui_kit::Pixels = px(620.);

/// A project of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    root: PathBuf,
    name: SharedString,
    /// Where it is, the home directory as `~`.
    path: SharedString,
    is_open: bool,
    /// The directory is not there any more, as far as it is known.
    is_gone: bool,
}

impl Row {
    /// What a screen reader says and a test sees.
    fn label(&self) -> SharedString {
        let label = t!("recent_projects.row", name = self.name, path = self.path);
        let mark = match (self.is_open, self.is_gone) {
            (true, _) => Some(t!("recent_projects.open")),
            (false, true) => Some(t!("recent_projects.gone")),
            (false, false) => None,
        };
        match mark {
            Some(mark) => format!("{label} ({mark})").into(),
            None => label.into_owned().into(),
        }
    }
}

/// The palette of the command Recent Projects, in the window where it is run: over the window of a project
/// as the other palettes, or over the window without a project.
pub(crate) fn open(window: &mut Window, cx: &mut App) {
    let here = window.window_handle().window_id();
    if let Some(app) = project_of(here, cx) {
        let main_window = app.main_window.clone();
        let close: Close = Rc::new(move |window, cx| {
            main_window.update(cx, |main_window, cx| main_window.close_palette(window, cx));
        });
        let palette = cx.new(|cx| RecentProjects::new(close, window, cx));
        app.main_window.update(cx, |main_window, cx| {
            if main_window.palette::<RecentProjects>().is_some() {
                return;
            }
            main_window.close_palette(window, cx);
            main_window.open_palette(palette, WIDTH, window, cx);
        });
        return;
    }
    welcome::open_palette(window, cx, |close, window, cx| {
        (cx.new(|cx| RecentProjects::new(close, window, cx)), WIDTH)
    });
}

/// How the palette closes itself in its window.
pub(crate) type Close = Rc<dyn Fn(&mut Window, &mut App)>;

pub struct RecentProjects {
    rows: Vec<Row>,
    palette: Entity<CommandState>,
    query: SharedString,
    /// What is drawn, as indices of `rows`.
    shown: Rc<[usize]>,
    /// The row to highlight after the next frame.
    highlighted: Option<usize>,
    /// What was wrong with the file of the list when it was read.
    problem: Option<String>,
    close: Close,
}

impl RecentProjects {
    fn new(close: Close, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (roots, problem) = recent::list(cx);
        // The projects that wait for the user to look at them are open too (REL-3).
        let open: Vec<PathBuf> = project_windows_in_open_order(cx)
            .iter()
            .flat_map(|shown| {
                let paths = shown.application.as_ref().map(|app| &app.paths);
                [
                    paths.and_then(|paths| paths.real_root().map(PathBuf::from)),
                    paths.map(|paths| paths.root().to_owned()),
                    Some(shown.root.clone()),
                ]
            })
            .flatten()
            .collect();
        let home = std::env::home_dir();
        let rows: Vec<Row> = roots
            .into_iter()
            .map(|root| {
                let name = root.file_name().unwrap_or(root.as_os_str());
                let name = name.to_string_lossy().into_owned().into();
                let path = match home
                    .as_deref()
                    .and_then(|home| root.strip_prefix(home).ok())
                {
                    Some(inside) if !inside.as_os_str().is_empty() => {
                        format!("~/{}", inside.display())
                    }
                    _ => root.display().to_string(),
                };
                Row {
                    is_open: open.contains(&root),
                    is_gone: false,
                    name,
                    path: path.into(),
                    root,
                }
            })
            .collect();
        // Whether the directories are there, in the background (AR-4).
        let roots: Vec<PathBuf> = rows.iter().map(|row| row.root.clone()).collect();
        let looking = cx.background_spawn(async move {
            let gone = roots.iter().filter(|root| !root.is_dir());
            gone.cloned().collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let gone = looking.await;
            let _ = this.update(cx, |this, cx| this.mark_gone(&gone, cx));
        })
        .detach();
        let mut this = Self {
            rows,
            palette: cx.new(|cx| CommandState::new(window, cx)),
            query: SharedString::default(),
            shown: Rc::from([]),
            highlighted: None,
            problem,
            close,
        };
        this.find();
        this
    }

    fn mark_gone(&mut self, gone: &[PathBuf], cx: &mut Context<Self>) {
        for row in &mut self.rows {
            row.is_gone = gone.contains(&row.root);
        }
        let highlighted = self.palette.read(cx).selected_index();
        let highlighted = highlighted.and_then(|index| self.shown.get(index.row).copied());
        self.find();
        // The row that was highlighted stays so, unless it cannot be chosen now.
        self.highlighted = highlighted
            .filter(|&row| self.can_choose(row))
            .and_then(|row| self.shown.iter().position(|&shown| shown == row))
            .or(self.highlighted);
        cx.notify();
    }

    fn can_choose(&self, row: usize) -> bool {
        self.rows
            .get(row)
            .is_some_and(|row| row.is_open || !row.is_gone)
    }

    /// The projects whose name or path match the query, in the order of the list; the first one that can be
    /// chosen is highlighted.
    fn find(&mut self) {
        let query = self.query.trim();
        let rows = self.rows.iter().enumerate();
        let shown = rows.filter(|(_, row)| {
            let text = format!("{} {}", row.name, row.path);
            query.is_empty() || fuzzy_score(query, &text).is_some()
        });
        self.shown = shown.map(|(index, _)| index).collect();
        let first = self.shown.iter().position(|&row| self.can_choose(row));
        self.highlighted = first;
    }

    fn on_query(&mut self, query: &str, cx: &mut Context<Self>) {
        self.query = SharedString::new(query);
        self.find();
        cx.notify();
    }

    /// Brings the project to the front if it is open, else opens it; a directory that is gone is not opened.
    fn choose(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(row).cloned() else {
            return;
        };
        if !self.can_choose_row(&row) {
            return;
        }
        (self.close)(window, cx);
        // One that waits comes to the front and is put together there (REL-3).
        let open_one = project_windows_in_open_order(cx).into_iter().find(|shown| {
            let paths = shown.application.as_ref().map(|app| &app.paths);
            shown.root == row.root
                || paths.is_some_and(|paths| {
                    paths.real_root() == Some(row.root.as_path()) || paths.root() == row.root
                })
        });
        match open_one {
            Some(shown) => tabs::activate_window(shown.window, cx),
            None => open::open_directory(row.root, cx),
        }
    }

    fn can_choose_row(&self, row: &Row) -> bool {
        row.is_open || !row.is_gone
    }

    fn highlight(&self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.palette.update(cx, |palette, cx| {
            palette.set_selected_index(Some(IndexPath::new(row)), window, cx);
        });
    }

    fn note(&self) -> Option<SharedString> {
        if let Some(problem) = &self.problem {
            return Some(t!("recent_projects.unreadable", reason = problem).into());
        }
        if !self.shown.is_empty() {
            return None;
        }
        Some(match self.rows.is_empty() {
            true => t!("recent_projects.none").into(),
            false => t!("recent_projects.nothing").into(),
        })
    }

    /// The rows that are shown, as a screen reader says them: for the tests.
    pub fn rows(&self) -> Vec<String> {
        let rows = self
            .shown
            .iter()
            .map(|&row| self.rows[row].label().to_string());
        rows.collect()
    }

    fn item(row: &Row) -> CommandItem {
        let (name, path) = (row.name.clone(), row.path.clone());
        let mark = match (row.is_open, row.is_gone) {
            (true, _) => Some(SharedString::from(t!("recent_projects.open").into_owned())),
            (false, true) => Some(SharedString::from(t!("recent_projects.gone").into_owned())),
            (false, false) => None,
        };
        let is_gone = row.is_gone && !row.is_open;
        CommandItem::new()
            .label(row.label())
            .disabled(is_gone)
            .child(move |_, cx| {
                let muted = cx.theme().muted_foreground;
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_none()
                            .when(is_gone, |name| name.line_through().text_color(muted))
                            .child(name.clone()),
                    )
                    .child(
                        // The end of a path tells projects apart: what does not fit goes at the start.
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis_start()
                            .text_color(muted)
                            .child(path.clone()),
                    )
                    .children(
                        mark.clone()
                            .map(|mark| div().flex_none().text_xs().text_color(muted).child(mark)),
                    )
            })
    }
}

impl Focusable for RecentProjects {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.palette.focus_handle(cx)
    }
}

impl Render for RecentProjects {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(row) = self.highlighted.take() {
            // The palette knows the new rows after this frame.
            cx.defer_in(window, move |this, window, cx| {
                this.highlight(row, window, cx)
            });
        }
        let this = cx.weak_entity();
        let shown = self.shown.clone();
        let items: Vec<_> = shown
            .iter()
            .map(|&row| Self::item(&self.rows[row]))
            .collect();
        let note = self.note();
        let muted = cx.theme().muted_foreground;
        let palette = Command::new(&self.palette)
            .items(items)
            .filterable(false)
            .bordered(false)
            .rounded(cx.theme().radius_lg)
            .max_h(px(420.))
            .placeholder(t!("recent_projects.placeholder"))
            .empty(|_, _, _| div())
            .on_query({
                let this = this.clone();
                move |query, _, cx| {
                    let _ = this.update(cx, |this, cx| this.on_query(query, cx));
                }
            })
            .on_confirm(move |index, window, cx| {
                if let Some(&row) = shown.get(index.row) {
                    let _ = this.update(cx, |this, cx| this.choose(row, window, cx));
                }
            });
        div()
            .id(RECENT_PROJECTS_ID)
            .test_support()
            .aria_label(SharedString::from(t!("commands.recent_projects")))
            // The palette itself would first clear the query.
            .capture_action(cx.listener(|this, _: &Cancel, window, cx| {
                cx.stop_propagation();
                (this.close)(window, cx);
            }))
            .child(palette)
            .children(note.map(|note| {
                div()
                    .id(RECENT_PROJECTS_NOTE_ID)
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

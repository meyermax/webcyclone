//! The title bar the window draws itself (UI-9, RU-3, docs/decisions/0048): the row after the controls of the system
//! ("traffic lights", `Cx::chrome_insets`), which moves the window when it is dragged, with the button of the project.
//!
//! The button names the project and opens its list under it: Open…, the project of this window, and the projects
//! opened before, the last one first — the list of recent projects of the person, the file the build on GPUI keeps too
//! ([`super::recent`]). A recent project opens in this window in place of the one it has: the window of stage R has
//! one project (several projects in a process are the next stage, `docs/plans/stage-r.md`).

use std::path::{Path, PathBuf};

use rune::{Align, Cx, El, Side, TextStyle, Transition, Tx, col, row, text};
use rust_i18n::t;

use crate::{
    bell::{Bell, Inbox, forward},
    look,
    project::Project,
    window::State,
};

use super::{frame, icons, recent::RecentFile};

/// The key of the button of the project, of its list, of the row Open… and of a recent project.
pub const BUTTON_KEY: &str = "project-button";
pub const LIST_KEY: &str = "project-list";
pub const OPEN_KEY: &str = "project-list-open";
pub const CURRENT_KEY: &str = "project-list-current";

pub fn recent_key(index: usize) -> String {
    format!("project-list-recent-{index}")
}

/// The list of the button of the project, while it is open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectList;

/// The state of the title bar.
#[derive(Default)]
pub struct TitleBar {
    /// The recent projects, the last opened first, this one too.
    pub recent: Vec<PathBuf>,
    /// What was wrong with the file of the recent projects when it was read.
    pub problem: Option<String>,
    /// The list is open.
    pub list: Option<ProjectList>,
    /// The list read and written off the main thread.
    reading: Option<Inbox<Result<Vec<PathBuf>, String>>>,
}

impl TitleBar {
    /// The title bar of a project that opens: the project goes first in the list of recent projects, in the
    /// background.
    pub fn of(project: &Project, bell: &Bell) -> Self {
        let file = RecentFile::of(project.user.as_ref());
        let paths = project.paths.clone();
        let (sender, receiver) = async_channel::bounded(1);
        project.runtime.spawn(Box::pin(async move {
            paths.find_real_root();
            let root = paths.real_root().unwrap_or(paths.root()).to_owned();
            let read = file.read();
            let list = match file.add(&root) {
                Ok(list) => read.map(|_| list),
                // Not written: the list as it was read, with this project first.
                Err(_) => read.map(|mut list| {
                    list.retain(|known| *known != root);
                    list.insert(0, root);
                    list
                }),
            };
            let _ = sender.send(list).await;
        }));
        let reading = forward(&*project.runtime, bell, receiver, |receiver| {
            Box::pin(async { receiver.recv().await.ok() })
        });
        Self {
            reading: Some(reading),
            ..Self::default()
        }
    }

    /// Takes the list when it is read; whether it changed.
    pub fn poll(&mut self, _project: &Project) -> bool {
        let Some(reading) = &self.reading else {
            return false;
        };
        let Some(read) = reading.drain().pop() else {
            return false;
        };
        match read {
            Ok(list) => self.recent = list,
            Err(problem) => self.problem = Some(problem),
        }
        true
    }
}

/// The row of the window's title bar.
pub fn view(s: &State, leading: f32) -> El {
    let look = &s.look;
    let mut bar = row()
        .key("title-bar")
        .h(look::TITLE_BAR_HEIGHT)
        .w_full()
        .pl(leading.max(12.) + 6.)
        .pr(10.)
        .gap(6.)
        .center_y()
        .window_drag();
    if s.project.is_none() {
        // The window without a project: the name of the application where the button of the project is.
        return bar.child(
            row()
                .key(BUTTON_KEY)
                .h(24.)
                .px(6.)
                .center_y()
                .role("button")
                .label(s.title())
                .child(
                    text(s.title())
                        .font(TextStyle::new(13., 600.))
                        .color(look.text())
                        .a11y_hidden(),
                ),
        );
    }
    let open = s.shell.title.list.is_some();
    bar = bar.child(
        row()
            .key(BUTTON_KEY)
            .h(24.)
            .px(6.)
            .gap(4.)
            .center_y()
            .radius(6.)
            .fill(if open {
                look.selected_row()
            } else {
                rune::Color::TRANSPARENT
            })
            .hover(look.hover())
            .role("button")
            .label(t!("project_button.label", name = s.title()).into_owned())
            .keyboard_focus_only()
            .on_press(|s: &mut State, tx: &mut Tx| toggle_list(s, tx))
            .child(
                text(s.title())
                    .font(TextStyle::new(13., 600.))
                    .color(look.text())
                    .a11y_hidden(),
            )
            .child(
                icons::project_arrow()
                    .element(look.dark, 14., Some(look.muted()))
                    .a11y_hidden(),
            ),
    );
    bar
}

/// A path as the person reads it: `~` for their home.
pub fn home_relative(path: &Path) -> String {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    match home
        .as_deref()
        .and_then(|home| path.strip_prefix(home).ok())
    {
        Some(rest) if !rest.as_os_str().is_empty() => format!("~/{}", rest.display()),
        Some(_) => "~".into(),
        None => path.display().to_string(),
    }
}

/// Opens the list with the focus in it, or closes it.
pub fn toggle_list(s: &mut State, tx: &mut Tx) {
    if s.shell.title.list.take().is_some() {
        return;
    }
    s.shell.title.list = Some(ProjectList);
    tx.focus(OPEN_KEY, false);
}

/// The scene `r1-project-list`: the list of the button of the project is open.
pub fn scene_list(s: &mut State) {
    s.shell.title.list = Some(ProjectList);
}

/// The roots of the recent projects other than this one.
fn others(s: &State) -> Vec<PathBuf> {
    let Some(project) = &s.project else {
        return Vec::new();
    };
    let here = [
        project.root.clone(),
        project
            .paths
            .real_root()
            .map(Path::to_owned)
            .unwrap_or_default(),
    ];
    let others = s
        .shell
        .title
        .recent
        .iter()
        .filter(|root| !here.contains(root));
    others.cloned().collect()
}

/// The list under the button, while it is open.
pub fn overlay(s: &State, _cx: &mut Cx<State>) -> Option<El> {
    s.shell.title.list.as_ref()?;
    let look = &s.look;
    let header = |key: &str, label: String| {
        text(label.clone())
            .key(key.to_owned())
            .role("heading")
            .label(label)
            .font(TextStyle::new(11.5, 600.))
            .color(look.muted())
            .px(8.)
            .pt(6.)
    };
    let mut list = col()
        .key(LIST_KEY)
        .role("list")
        .label(t!("project_list.open_projects").into_owned())
        .w(380.)
        .padding(6.)
        .gap(2.)
        .radius(8.)
        .fill(look.popup())
        .border(1., look.border())
        .shadow(
            8.,
            24.,
            rune::Color::BLACK.alpha(if look.dark { 0.45 } else { 0.16 }),
        )
        .anchored(BUTTON_KEY, Side::Bottom, Align::Start, 4.)
        .transition(Transition::offset(0., -6.).combined(Transition::opacity()))
        .focus_group()
        .focus_return(BUTTON_KEY)
        .on_escape(|s: &mut State, _tx: &mut Tx| s.shell.title.list = None)
        .child(choice(
            s,
            OPEN_KEY,
            t!("project_list.open_directory").into_owned(),
            true,
            |s, tx| {
                s.shell.title.list = None;
                frame::open_project(s, tx);
            },
        ));
    list = list.child(header(
        "project-list-open-projects",
        t!("project_list.open_projects").into_owned(),
    ));
    // The path of this project is in the tooltip of the button: the row says only which window it is.
    let current = t!(
        "project_list.row",
        name = s.title(),
        path = t!("project_list.current")
    )
    .into_owned();
    list = list.child(choice(s, CURRENT_KEY, current, true, |s, _tx| {
        s.shell.title.list = None;
    }));
    list = list.child(header(
        "project-list-recent-projects",
        t!("project_list.recent_projects").into_owned(),
    ));
    let others = others(s);
    if let Some(problem) = &s.shell.title.problem {
        list = list.child(note(
            s,
            t!("project_list.unreadable", reason = problem).into_owned(),
        ));
    } else if others.is_empty() {
        list = list.child(note(s, t!("project_list.none").into_owned()));
    }
    for (index, root) in others.into_iter().enumerate() {
        let name = root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| root.display().to_string());
        let there = root.is_dir();
        let mut path = home_relative(&root);
        if !there {
            path = format!("{path} ({})", t!("project_list.gone"));
        }
        let label = t!("project_list.row", name = name, path = path).into_owned();
        let opened = root.clone();
        list = list.child(choice(
            s,
            &recent_key(index),
            label,
            there,
            move |s, _tx| {
                s.shell.title.list = None;
                if let Some(opening) = s.opening {
                    s.open(opening(opened.clone()));
                }
            },
        ));
    }
    Some(list)
}

fn note(s: &State, label: String) -> El {
    text(label)
        .wrap()
        .font(TextStyle::new(12., 420.))
        .color(s.look.muted())
        .px(8.)
        .py(4.)
}

/// A row of the list: pressed, or Return or Space on it with the focus. One that cannot be chosen, a project that is
/// not on the disk, is drawn muted and does nothing.
fn choice(
    s: &State,
    key: &str,
    label: String,
    can_choose: bool,
    chosen: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let look = &s.look;
    let row_ = row()
        .key(key.to_owned())
        .h(look::ROW_HEIGHT + 2.)
        .px(8.)
        .center_y()
        .radius(look::PLATE_RADIUS)
        .role("button")
        .label(label.clone())
        .child(
            text(label)
                .font(TextStyle::new(13., 420.))
                .color(if can_choose {
                    look.text()
                } else {
                    look.muted()
                })
                .truncate_middle()
                .a11y_hidden(),
        );
    if !can_choose {
        return row_;
    }
    row_.hover(look.hover())
        .focusable(true)
        .press_on_return()
        .on_press(move |s: &mut State, tx: &mut Tx| chosen(s, tx))
}

/// Every key of a row of the list, for the tests: the row Open…, this project, the recent ones.
pub fn keys(s: &State) -> Vec<String> {
    let mut keys = vec![OPEN_KEY.to_owned(), CURRENT_KEY.to_owned()];
    keys.extend((0..others(s).len()).map(recent_key));
    keys
}

/// What the person sees of the list, for the tests: the labels of its rows.
pub fn rows(s: &State) -> Vec<String> {
    let mut rows = vec![t!("project_list.open_directory").into_owned()];
    rows.extend(others(s).iter().map(|root| home_relative(root)));
    rows
}

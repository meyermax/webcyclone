//! The button of the project in the title bar and its list (UI-9, docs/decisions/0046, 0048): the badge and the name of
//! the project of the window; a click, or the command Recent Projects, opens under it the list of projects ([`list`]).
//! A window without a project put together has no button: the command opens the same list over it.
//!
//! The list opens at once with what the program knows; whether the directories are there and their branches come from the
//! disk in the background, each within [`LOOK_LIMIT`], and what comes later is not shown: the list never waits for the
//! disk (AR-4).

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use async_channel::{Receiver, Sender};
use rune::{
    Align, Color, Cx, El, Key, KeyEvent, PointerPress, ScrollSpec, Side, TextEdit, TextStyle,
    Transition, Tx, col, el, row, text, text_input,
};
use rust_i18n::t;
use webcyclone_core::api::themes::ColorRole;
use webcyclone_view_api::{Look as Colors, Says as _};

mod badge;
mod branch;
mod list;
pub(crate) mod mark;
#[cfg(test)]
mod tests;

pub use badge::{COLORS as BADGE_COLORS, LETTERS as BADGE_LETTERS};
pub use list::Look;

use crate::{
    icons,
    projects::{self, OpenProject, plugin},
    scroll_bars,
    surface::{self, HEADING_HEIGHT, LIST_PADDING},
    window::{Scene, State},
};
use list::{Entry, List, Row};
use mark::{Mark, Pictures};

/// The button of the project in the title bar.
pub const BUTTON_ID: &str = "project-button";
/// The name in it.
pub const BUTTON_NAME_ID: &str = "project-button-name";
/// The list, its field, its lines, and where it says why there is nothing to choose.
pub const LIST_ID: &str = "project-list";
pub const QUERY_ID: &str = "project-list-query";
pub const ROWS_ID: &str = "project-list-rows";
pub const NOTE_ID: &str = "project-list-note";

/// The line of the list with this number, from 0.
pub fn line_key(line: usize) -> String {
    format!("project-list-line-{line}")
}

/// How long the list looks at the disk for each project, in seconds of the window.
pub const LOOK_LIMIT: f64 = 1.;

/// How wide the list is.
const WIDTH: f32 = 560.;
/// How high its lines and headings are, and how much of them is in sight.
const LINE: f32 = 58.;
const OPEN_LINE: f32 = 35.;
const IN_SIGHT: (f32, f32) = (160., 560.);
/// What the window has above the list and below it, at least.
const AROUND: f32 = crate::look::TITLE_BAR_HEIGHT + 28. + 24. + 56.;
/// The name of a project, and what stands small beside it and below it.
const NAME: TextStyle = TextStyle::new(14., 400.);
const SMALL: TextStyle = TextStyle::new(12., 400.);

/// How the list looks at the directory of a project; the tests make the disk slow.
pub type LookAt = Arc<dyn Fn(&Path) -> Look + Send + Sync>;

/// The list of the window.
pub struct Switcher {
    open: Option<Open>,
    pub look_at: LookAt,
    /// The pictures the person gave to projects (U24).
    pub(crate) pictures: Pictures,
}

impl Default for Switcher {
    fn default() -> Self {
        Self {
            open: None,
            look_at: Arc::new(read_the_disk),
            pictures: Pictures::default(),
        }
    }
}

struct Open {
    list: List,
    query: TextEdit,
    /// What had the focus before.
    return_to: Option<String>,
    /// Under the button, else in the middle of the window.
    is_under_button: bool,
    opened_at: f64,
    looks: Receiver<(usize, Look)>,
}

impl Switcher {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The lines of the open list as a screen reader says them, a heading as `# Heading`: for the tests.
    pub fn labels(&self) -> Vec<String> {
        let open = self.open.as_ref();
        open.map(|open| open.list.labels()).unwrap_or_default()
    }

    /// The line that Enter chooses now: for the tests.
    pub fn highlighted(&self) -> Option<String> {
        self.open.as_ref()?.list.highlighted()
    }
}

/// What the disk says about a directory, read now: not on the thread that draws (AR-4).
pub fn read_the_disk(root: &Path) -> Look {
    Look {
        is_there: root.is_dir(),
        branch: branch::read(root).map(|branch| branch.text().to_owned()),
    }
}

/// The open projects and the recent ones; a window outside of the program has its own project.
fn projects_of(s: &State) -> (String, Vec<OpenProject>, Vec<PathBuf>, Option<String>) {
    if let Some(program) = &s.projects.program {
        let (recent, problem) = program.recent();
        return (
            s.projects.key.clone(),
            program.open_projects(),
            recent,
            problem,
        );
    }
    let own = s.project.as_ref().map(|project| OpenProject {
        key: String::new(),
        root: project.root.clone(),
        title: s.title(),
    });
    (String::new(), own.into_iter().collect(), Vec::new(), None)
}

/// Opens the list with the focus in its field (the command Recent Projects).
pub fn open(s: &mut State, tx: &mut Tx) {
    if s.switcher.open.is_some() {
        return;
    }
    // One of the lists at a time: the place with the focus is the one from before the palette.
    crate::palettes::close(s, tx);
    let (here, open, recent, problem) = projects_of(s);
    let list = List::new(&here, open, recent, problem);
    let (sender, looks) = async_channel::unbounded();
    for (row, found) in list.rows.iter().enumerate() {
        look_at(s, row, found.root.clone(), sender.clone());
    }
    s.switcher.open = Some(Open {
        list,
        query: TextEdit::new(""),
        return_to: tx.focused().map(str::to_owned),
        is_under_button: s.project.is_some(),
        opened_at: tx.clock(),
        looks,
    });
    tx.animated();
}

/// A thread for each directory: one on a disk that does not answer holds no other.
fn look_at(s: &State, row: usize, root: PathBuf, sender: Sender<(usize, Look)>) {
    let (look, bell) = (s.switcher.look_at.clone(), s.bell.clone());
    projects::aside(move || {
        if sender.try_send((row, look(&root))).is_ok() {
            bell.ring();
        }
    });
}

/// Closes the list; the focus goes back where it was.
pub fn close(s: &mut State, tx: &mut Tx) {
    let Some(open) = s.switcher.open.take() else {
        return;
    };
    if let Some(key) = open.return_to {
        tx.return_focus(key, false);
    }
    tx.animated();
}

/// A press on the button: opens the list, or closes it.
fn toggle(s: &mut State, tx: &mut Tx) {
    match s.switcher.open.is_some() {
        true => close(s, tx),
        false => open(s, tx),
    }
}

/// The root of the project of the window, the one its mark is kept by.
fn root(s: &State) -> Option<&Path> {
    let of_the_project = s.project.as_ref();
    of_the_project
        .map(|project| project.paths.real_root().unwrap_or(project.paths.root()))
        .or(s.projects.waiting_root())
}

/// How the person marked a project.
fn mark_of(s: &State, root: &Path) -> Mark {
    let program = s.projects.program.as_ref();
    program
        .map(|program| program.mark_of(root))
        .unwrap_or_default()
}

/// The badge of a project.
fn badge_of(s: &State, name: &str, root: &Path, size: badge::Size) -> El {
    let mark = mark_of(s, root);
    let file = mark.picture.as_deref();
    let picture = file.and_then(|file| s.switcher.pictures.get(file));
    badge::badge(name, size, &mark, picture)
}

/// The color of the project of the window.
pub(crate) fn color(s: &State) -> Option<Color> {
    let root = root(s)?;
    let name = projects::titles::name_of(root);
    Some(Color::srgb(mark_of(s, root).color_of(&name)))
}

/// The pictures of the badges in sight: the ones that are not there yet are asked for.
fn poll_pictures(s: &mut State) -> bool {
    let list = s.switcher.open.as_ref().map(|open| &open.list.rows);
    let of_rows = list.into_iter().flatten().map(|row| row.root.as_path());
    let roots = root(s).into_iter().chain(of_rows);
    let files: Vec<PathBuf> = roots.filter_map(|root| mark_of(s, root).picture).collect();
    for file in &files {
        s.switcher.pictures.ask(file, &s.bell);
    }
    s.switcher.pictures.poll(&s.bell)
}

/// What the disk said since the last frame, in time.
pub fn poll(s: &mut State, now: f64, _tx: &mut Tx) -> bool {
    let mut changed = poll_pictures(s);
    let Some(open) = &mut s.switcher.open else {
        return changed;
    };
    while let Ok((row, look)) = open.looks.try_recv() {
        if now - open.opened_at < LOOK_LIMIT {
            open.list.saw(row, look);
            changed = true;
        }
    }
    changed
}

fn query_changed(s: &mut State, tx: &mut Tx) {
    if let Some(open) = &mut s.switcher.open {
        let query = open.query.text.clone();
        open.list.find(&query);
        reveal(open, tx);
    }
}

fn reveal(open: &Open, tx: &mut Tx) {
    if let Some(line) = open.list.selected {
        tx.scroll_into_view(line_key(line));
    }
}

fn field_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(open) = &mut s.switcher.open else {
        return false;
    };
    match event.key {
        Key::Down => open.list.step(1),
        Key::Up => open.list.step(-1),
        Key::PageDown => open.list.step(10),
        Key::PageUp => open.list.step(-10),
        Key::Enter => {
            if let Some(line) = open.list.selected {
                choose(s, line, tx);
            }
            return true;
        }
        _ => return false,
    }
    reveal(open, tx);
    true
}

/// The pointer moved over a line: it is the highlighted one, if it can be chosen.
fn pointed_at(s: &mut State, line: usize) {
    if let Some(open) = &mut s.switcher.open
        && open.list.can_choose(line)
    {
        open.list.selected = Some(line);
    }
}

/// Brings an open project to the front, opens a recent one, or asks for a directory; a project whose directory is gone is
/// not chosen.
fn choose(s: &mut State, line: usize, tx: &mut Tx) {
    let Some(open) = &s.switcher.open else {
        return;
    };
    let Some(line) = open.list.lines.get(line) else {
        return;
    };
    let row = match line.entry {
        Entry::Open => None,
        Entry::Project(row) => Some(open.list.rows[row].clone()),
    };
    close(s, tx);
    let Some(program) = s.projects.program.clone() else {
        return;
    };
    match row {
        None => projects::run_bound(
            s,
            plugin::OPEN_PROJECT,
            &webcyclone_core::ContextKeys::default(),
            tx,
        ),
        // One that waits comes to the front and is put together there (REL-3).
        Some(Row {
            window: Some(window),
            ..
        }) => program.go_to(&window),
        Some(row) => program.open_directory(row.root),
    }
}

/// The button of the project, for the title bar.
pub(crate) fn button(s: &State) -> El {
    let look = &s.look;
    let title = s.title();
    let mut button = row()
        .key(BUTTON_ID)
        .h(24.)
        .px(8.)
        .gap(6.)
        .center_y()
        .radius(surface::CONTROL_RADIUS)
        .fill(match s.switcher.is_open() {
            true => look.selected_row(),
            false => Color::TRANSPARENT,
        })
        .hover_fill(look.button_hover())
        .role("button")
        .label(t!("project_button.label", name = title).into_owned())
        .expanded(s.switcher.is_open())
        .keyboard_focus_only()
        // The focus of before is what the list gives back.
        .preserve_focus_on_press(true)
        .on_press(|s: &mut State, tx: &mut Tx| toggle(s, tx));
    if let Some(root) = root(s) {
        button = button
            .help(crate::shell::title_bar::home_relative(root))
            .child(badge_of(
                s,
                &projects::titles::name_of(root),
                root,
                badge::Size::Button,
            ));
    }
    button
        .child(
            text(title)
                .key(BUTTON_NAME_ID)
                .max_w(320.)
                .truncate()
                .font(NAME)
                .color(look.text())
                .a11y_hidden(),
        )
        .child(
            icons::project_arrow()
                .element(look.dark, 14., Some(look.muted()))
                .a11y_hidden(),
        )
}

/// The list over the window while it is open.
pub fn overlay(s: &State, cx: &mut Cx<State>) -> Option<El> {
    let open = s.switcher.open.as_ref()?;
    let look = &s.look;
    let title = t!("commands.recent_projects").into_owned();
    let most = (cx.window_size().1 - AROUND).clamp(IN_SIGHT.0, IN_SIGHT.1);
    let card = surface::card(look.popup(), look)
        .key(LIST_ID)
        .role("dialog")
        .label(title.clone())
        .w(WIDTH)
        .modal_tx(true, |s: &mut State, tx: &mut Tx| close(s, tx))
        .child(surface::query_row(field(open, look), look))
        .child(lines(s, open, title, most))
        .children(open.list.note().map(|note| {
            text(note.clone())
                .key(NOTE_ID)
                .role("status")
                .label(note)
                .px(16.)
                .py(12.)
                .wrap()
                .font(NAME)
                .color(look.muted())
        }));
    if open.is_under_button {
        let card = surface::springs_in(card, Transition::offset(0., -6.));
        return Some(card.anchored(BUTTON_ID, Side::Bottom, Align::Start, 4.));
    }
    let card = surface::springs_in(card, Transition::scale(0.94));
    Some(surface::over("project-list-layer", look, card))
}

fn field(open: &Open, look: &Colors) -> El {
    let placeholder = t!("project_list.placeholder").into_owned();
    text_input(&open.query, NAME)
        .key(QUERY_ID)
        .label(placeholder.as_str())
        .single_line()
        .grow(1.)
        .placeholder(placeholder, look.muted())
        .caret_color(look.color(ColorRole::Caret))
        .color(look.popup_text())
        .autofocus()
        .on_edit_opt(|s: &mut State| s.switcher.open.as_mut().map(|open| &mut open.query))
        .on_input_change(query_changed)
        .on_input_key(field_key)
}

/// The lines of the list; what is higher than `most` scrolls.
fn lines(s: &State, open: &Open, title: String, most: f32) -> El {
    let look = &s.look;
    let list = &open.list;
    let mut content = col().key("project-list-content").padding(LIST_PADDING);
    let mut height = 2. * LIST_PADDING;
    for (at, line) in list.lines.iter().enumerate() {
        if let Some(heading) = &line.heading {
            height += HEADING_HEIGHT;
            let heading = surface::heading(heading, look);
            content = content.child(heading.key(format!("project-list-heading-{at}")));
        }
        let is_on = list.selected == Some(at);
        let (inside, line_height) = match line.entry {
            Entry::Open => (open_line(look), OPEN_LINE),
            Entry::Project(row) => (project_line(s, &list.rows[row], list.is_searching()), LINE),
        };
        height += line_height;
        content = content.child(
            inside
                .key(line_key(at))
                .role("option")
                .label(list.label(line))
                .says_selected(is_on)
                .disabled(!list.can_choose(at))
                .h(line_height)
                .px(surface::ROW_PADDING)
                .gap(match line.entry {
                    Entry::Open => 8.,
                    Entry::Project(_) => 10.,
                })
                .center_y()
                .radius(surface::CONTROL_RADIUS)
                .fill(surface::row_ground(is_on, look))
                .on_pointer_move(move |s: &mut State, _: PointerPress| pointed_at(s, at))
                .on_press(move |s: &mut State, tx: &mut Tx| choose(s, at, tx)),
        );
    }
    let viewport = col()
        .key(ROWS_ID)
        .role("listbox")
        .label(title)
        .h(height.min(most))
        .scroll(ScrollSpec::default())
        .child(content);
    scroll_bars::down(viewport, look)
}

fn open_line(look: &Colors) -> El {
    let label = t!("project_list.open_directory").into_owned();
    row()
        .child(
            icons::picture(&webcyclone_core::api::icons::Icon::Directory)
                .element(look.dark, 16., None)
                .a11y_hidden(),
        )
        .child(
            text(label)
                .font(NAME)
                .color(look.popup_text())
                .a11y_hidden(),
        )
}

/// A project as a line: its badge; its name, the mark and the branch above, its path below.
fn project_line(s: &State, project: &Row, searching: bool) -> El {
    let look = &s.look;
    let is_gone = project.is_gone();
    let faint = look.muted();
    let color = if is_gone { faint } else { look.popup_text() };
    let small = |line: String| text(line).font(SMALL).color(faint);
    let mut name = text(project.title.as_str())
        .truncate()
        .max_w(260.)
        .shrink()
        .font(NAME)
        .color(color);
    if is_gone {
        name = name.strike(0, project.title.len(), Some(color));
    }
    let mut above = row().gap(8.).center_y().w_full().child(name);
    above = above.children(project.mark(searching).map(small));
    above = above.child(el().grow(1.));
    if let Some(branch) = project.branch() {
        above = above.child(
            row()
                .gap(4.)
                .center_y()
                .max_w(200.)
                .child(icons::branch().element(look.dark, 12., Some(faint)))
                .child(small(branch.to_owned()).truncate().shrink()),
        );
    }
    row()
        .child(badge_of(s, &project.name, &project.root, badge::Size::Row))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .gap(5.)
                .child(above)
                // The end of a path tells projects apart: what does not fit goes at the start.
                .child(small(project.path.clone()).truncate_head())
                .a11y_hidden(),
        )
}

/// The scenes of the list: projects that are nobody's, so that a picture has no path of the person who takes it.
pub const SCENES: &[Scene] = &[
    ("s3-project-list", |s| scene(s, "")),
    ("s3-project-list-dark", |s| {
        scene(s, "");
        crate::window::set_dark(s, true);
    }),
    ("s3-project-list-found", |s| scene(s, "server")),
];

fn scene(s: &mut State, query: &str) {
    let open = [
        ("1", "/work/sample", "sample"),
        ("2", "/work/web-server", "web-server"),
    ];
    let open = open.map(|(key, root, title)| OpenProject {
        key: key.into(),
        root: root.into(),
        title: title.into(),
    });
    let recent = ["/work/server/billing", "/work/notes", "/work/old-server"];
    let mut list = List::new("1", open.into(), recent.map(PathBuf::from).into(), None);
    for (row, branch) in [
        Some("main"),
        Some("feature/orders"),
        None,
        Some("main"),
        None,
    ]
    .into_iter()
    .enumerate()
    {
        let look = Look {
            is_there: row != 4,
            branch: branch.map(str::to_owned),
        };
        list.saw(row, look);
    }
    list.find(query);
    s.switcher.open = Some(Open {
        list,
        query: TextEdit::new(query),
        return_to: None,
        is_under_button: s.project.is_some(),
        opened_at: 0.,
        looks: async_channel::unbounded().1,
    });
}

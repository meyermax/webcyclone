//! The code beside the list of a tool window (N7): at its right when the window is under the editors, under it when the
//! window is at a side of them. A button in the title of the window turns it on and off. Autoscroll to Source (N33), the
//! button before it, opens the place of the selected row in the editors at once, while the list keeps the focus. The
//! windows are in [`LISTS`]: a list says where its places are, all the rest is here.

use rune::{Cursor, Drag, El, Phase, Tx, TxHandler, col, el, row};
use rust_i18n::t;
use webcyclone_core::api::{
    icons::{ActionIcon, Icon},
    languages::Location,
    tool_windows::Dock,
};
use webcyclone_view_api::Says as _;

use super::{Mine, Preview, follow, poll as poll_the_text, view};
use crate::{
    editor::{
        bookmarks::{self, plugin::WINDOW as BOOKMARKS},
        find::view::{keys_of, picture_button},
        language::windows::{FIND_WINDOW, PROBLEMS_WINDOW},
        problems,
        todo::{self, plugin::WINDOW as TODO},
    },
    find_window, icons,
    tool_windows::content_key,
    window::State,
};

/// The command that shows the code beside the list of the tool window with the focus, or hides it.
pub const SHOW: &str = "editor.preview-beside-list";

/// The command that makes the editors follow the selected row of such a list, or not any more.
pub const AUTOSCROLL: &str = "editor.autoscroll-to-source";

/// The editors follow a row that is selected so long: not every row that the arrows pass, in seconds.
const RESTS: f64 = 0.1;
/// A file opens within this time, in seconds: then the focus of its tab is the person's.
const OPENS: f64 = 3.;

/// A tool window whose rows are places in files.
pub struct List {
    /// The id of the tool window.
    pub window: &'static str,
    /// The key of the element of the code: another one for each list.
    pub key: &'static str,
    /// The way to its preview: [`Beside::preview`] with the id.
    pub mine: Mine,
    /// The place of the selected row, or of the first one in it; `None`: nothing is selected, or it is no place.
    pub place: fn(&State) -> Option<Location>,
    /// Autoscroll to Source is the one of this module; `false`: the window has its own.
    pub scrolls: bool,
}

/// The lists that have the code beside them. Another one is a line here, and its window in the condition of [`SHOW`].
pub static LISTS: [List; 4] = [
    List {
        window: FIND_WINDOW,
        key: "find-window-preview",
        mine: |s| s.beside.preview(FIND_WINDOW),
        place: find_window::selected_place,
        scrolls: true,
    },
    List {
        window: PROBLEMS_WINDOW,
        key: "problems-preview",
        mine: |s| s.beside.preview(PROBLEMS_WINDOW),
        place: problems::selected_place,
        // The same as of TODO: a setting, and the tab of the preview.
        scrolls: false,
    },
    List {
        window: BOOKMARKS,
        key: "bookmarks-preview",
        mine: |s| s.beside.preview(BOOKMARKS),
        place: bookmarks::selected_place,
        scrolls: true,
    },
    List {
        window: TODO,
        key: "todo-preview",
        mine: |s| s.beside.preview(TODO),
        place: todo::selected_place,
        // Its own one goes on after a restart and leaves no tabs behind.
        scrolls: false,
    },
];

/// The least the code and the list have, across the line between them.
const LEAST: f32 = 120.;
/// How wide the code is at the right of a list, and how high under one, before the person moves the line.
const WIDTH: f32 = 480.;
const HEIGHT: f32 = 240.;
/// The line between them is thin, and the mouse takes it in this width.
const HANDLE: f32 = 5.;

/// The code beside the lists of a window.
#[derive(Default)]
pub struct Beside(Vec<Shown>);

/// The code beside one list.
struct Shown {
    window: &'static str,
    /// The row that was selected in the last frame.
    row: Option<String>,
    is_on: bool,
    /// Its width at the right of the list and its height under it.
    sizes: [f32; 2],
    preview: Preview,
    autoscroll: Autoscroll,
}

/// How the editors follow a list.
#[derive(Default)]
struct Autoscroll {
    is_on: bool,
    /// The place the editors show, or will when the row was selected long enough.
    place: Option<Location>,
    due: Option<f64>,
    /// The file that opens for the list, and until when its tab gives the focus back.
    opens: Option<(String, f64)>,
}

fn list(window: &str) -> Option<&'static List> {
    LISTS.iter().find(|list| list.window == window)
}

impl Beside {
    fn of(&self, window: &str) -> Option<&Shown> {
        self.0.iter().find(|shown| shown.window == window)
    }

    fn of_mut(&mut self, list: &'static List) -> &mut Shown {
        let at = self.0.iter().position(|shown| shown.window == list.window);
        let at = at.unwrap_or_else(|| {
            self.0.push(Shown {
                window: list.window,
                row: None,
                is_on: false,
                sizes: [WIDTH, HEIGHT],
                preview: Preview::new(list.key, list.mine).editable(),
                autoscroll: Autoscroll::default(),
            });
            self.0.len() - 1
        });
        &mut self.0[at]
    }

    /// The code beside the list of a tool window, once it was shown.
    pub fn preview(&mut self, window: &str) -> Option<&mut Preview> {
        let shown = self.0.iter_mut().find(|shown| shown.window == window)?;
        Some(&mut shown.preview)
    }

    /// Whether the code is shown beside the list.
    pub fn is_on(&self, window: &str) -> bool {
        self.of(window).is_some_and(|shown| shown.is_on)
    }

    /// Whether the editors follow the selected row of the list (N33).
    pub fn follows(&self, window: &str) -> bool {
        self.of(window).is_some_and(|shown| shown.autoscroll.is_on)
    }
}

/// Shows the code beside the list of a tool window, or hides it. Whether it is one of the lists.
pub fn toggle(s: &mut State, window: &str) -> bool {
    let Some(list) = list(window) else {
        return false;
    };
    let shown = s.beside.of_mut(list);
    shown.is_on = !shown.is_on;
    true
}

/// Makes the editors follow the list of a tool window, or not any more. Whether it is one of the lists.
pub fn toggle_autoscroll(s: &mut State, window: &str) -> bool {
    let Some(list) = list(window).filter(|list| list.scrolls) else {
        return false;
    };
    let shown = s.beside.of_mut(list);
    shown.autoscroll = Autoscroll {
        is_on: !shown.autoscroll.is_on,
        ..Autoscroll::default()
    };
    true
}

/// Opens the place of the row that was selected, in the frame that finds it selected long enough.
fn scroll_the_editors(s: &mut State, list: &'static List, now: f64, tx: &mut Tx) {
    if !s.beside.follows(list.window) {
        return;
    }
    let has_focus = s.shell.places.has_focus(list.window);
    let place = (list.place)(s);
    let front = s.editor.front().filter(|tab| tab.edit.focused);
    let front = front.map(|tab| (tab.id, tab.name.clone()));
    let autoscroll = &mut s.beside.of_mut(list).autoscroll;
    if let Some((path, until)) = &autoscroll.opens {
        let is_open = front.as_ref().is_some_and(|(_, name)| name == path);
        let is_late = now > *until;
        if is_open || is_late {
            autoscroll.opens = None;
        }
        if let Some((id, _)) = front.filter(|_| is_open && !is_late) {
            if let Some(tab) = s.editor.tab_mut(id) {
                tab.edit.focused = false;
            }
            tx.focus(content_key(list.window), false);
            return;
        }
    }
    let autoscroll = &mut s.beside.of_mut(list).autoscroll;
    if autoscroll.place != place {
        autoscroll.place = place;
        // Next Occurrence opens its place itself.
        autoscroll.due = has_focus.then_some(now + RESTS);
    }
    let Some(due) = autoscroll.due else {
        return;
    };
    if now < due {
        tx.wake_at(due);
        return;
    }
    autoscroll.due = None;
    let Some(place) = autoscroll.place.clone() else {
        return;
    };
    autoscroll.opens = Some((place.path.clone(), now + OPENS));
    if let Some(shared) = s.project.as_ref().and_then(|it| it.language.shared()) {
        shared.open(&place);
    }
}

/// Where a tool window is.
fn dock_of(s: &State, window: &str) -> Option<Dock> {
    let docks = [Dock::Bottom, Dock::Left, Dock::Right];
    docks
        .into_iter()
        .find(|dock| s.shell.places.shown(*dock) == Some(window))
}

/// The start of a frame: each list in sight shows its selected row. Whether something changed.
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    for list in &LISTS {
        if s.beside.of(list.window).is_none() {
            continue;
        }
        scroll_the_editors(s, list, now, tx);
        let in_sight = s.beside.is_on(list.window) && dock_of(s, list.window).is_some();
        let place = in_sight.then(|| (list.place)(s)).flatten();
        let row = s.tool_windows.selected_node(list.window);
        let Some(project) = &s.project else {
            continue;
        };
        let shown = s.beside.of_mut(list);
        let is_the_same_row = std::mem::replace(&mut shown.row, row.clone()) == row;
        let preview = &mut shown.preview;
        let was = preview.wanted().cloned();
        if let Some(place) = place.as_ref().filter(|_| is_the_same_row) {
            preview.follow_the_row(place);
        }
        // Out of sight it shows nothing, and what was typed in it goes to the disk.
        preview.show(place.as_ref(), project, &s.bell);
        changed |= was != place;
        changed |= poll_the_text(preview, tx);
        changed |= follow(s, list.mine, now, tx);
        // The list says itself that its files changed.
        if let Some(preview) = s.beside.preview(list.window) {
            preview.take_shifts();
        }
    }
    changed
}

/// The buttons in the title of a tool window with a list; none: it has none.
pub fn buttons(s: &State, window: &str) -> Vec<El> {
    let Some(list) = list(window) else {
        return Vec::new();
    };
    let autoscroll = switch(
        s,
        &autoscroll_key(window),
        AUTOSCROLL,
        t!("code_preview.autoscroll").into_owned(),
        icons::picture(&Icon::Action(ActionIcon::Locate)),
        s.beside.follows(window),
        TxHandler::new(move |s: &mut State, _: &mut Tx| {
            toggle_autoscroll(s, list.window);
        }),
    );
    let code = switch(
        s,
        &button_key(window),
        SHOW,
        t!("code_preview.show").into_owned(),
        icons::eye(),
        s.beside.is_on(window),
        TxHandler::new(move |s: &mut State, _: &mut Tx| {
            toggle(s, list.window);
        }),
    );
    let autoscroll = list.scrolls.then_some(autoscroll);
    autoscroll.into_iter().chain([code]).collect()
}

fn switch(
    s: &State,
    key: &str,
    command: &str,
    title: String,
    picture: icons::Picture,
    is_on: bool,
    pressed: TxHandler,
) -> El {
    let look = &s.look;
    let keys = keys_of(s, command);
    let button = picture_button(key, title, keys.as_ref(), picture, look, pressed);
    let button = button.role("switch").says_checked(is_on);
    match is_on {
        true => button.fill(look.button_on()),
        false => button,
    }
}

/// The keys of the buttons and of the line between the list and the code.
pub fn button_key(window: &str) -> String {
    format!("code-beside-button-{window}")
}

pub fn autoscroll_key(window: &str) -> String {
    format!("autoscroll-button-{window}")
}

pub fn line_key(window: &str) -> String {
    format!("code-beside-line-{window}")
}

/// The content of a tool window, with the code beside it when the person wants it.
pub fn with_code(s: &State, window: &str, content: El) -> El {
    let shown = s.beside.of(window).filter(|shown| shown.is_on);
    let (Some(shown), Some(list)) = (shown, list(window)) else {
        return content;
    };
    let is_under = dock_of(s, window) != Some(Dock::Bottom);
    let side = usize::from(is_under);
    let size = shown.sizes[side];
    let look = &s.look;
    let line = el()
        .key(line_key(window))
        .role("separator")
        .label(t!("shell.resize").into_owned())
        .center()
        .preserve_focus_on_press(true)
        .on_drag(move |s: &mut State, drag: &mut Drag, tx: &mut Tx| {
            resize(s, list, side, drag, tx);
        });
    let mark = el().fill(look.border()).a11y_hidden();
    let code = view(s, &shown.preview).h_full();
    let both = match is_under {
        false => row()
            .child(content.shrink().min_w(LEAST))
            .child(
                line.w(HANDLE)
                    .h_full()
                    .cursor(Cursor::ResizeColumn)
                    .child(mark.w(1.).h_full()),
            )
            .child(col().w(size).min_w(LEAST).shrink().h_full().child(code)),
        true => col()
            .child(content.shrink().min_h(LEAST))
            .child(
                line.h(HANDLE)
                    .w_full()
                    .cursor(Cursor::ResizeRow)
                    .child(mark.h(1.).w_full()),
            )
            .child(col().h(size).min_h(LEAST).shrink().w_full().child(code)),
    };
    both.w_full()
}

/// The line between the list and the code is dragged.
fn resize(s: &mut State, list: &'static List, side: usize, drag: &mut Drag, tx: &mut Tx) {
    let shown = s.beside.of_mut(list);
    let travel = [drag.dx, drag.dy][side];
    match drag.phase {
        Phase::Down => drag.data = shown.sizes[side],
        Phase::Move => {
            // The code is after the line.
            shown.sizes[side] = (drag.data - travel).max(LEAST);
            tx.instant();
        }
        Phase::Up => {
            if drag.escaped {
                shown.sizes[side] = drag.data;
            }
        }
    }
}

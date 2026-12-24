//! The code beside the list of a tool window (N7): at its right when the window is under the editors, under it when the
//! window is at a side of them. A button in the title of the window turns it on and off. The windows are in [`LISTS`]: a
//! list says where its places are, all the rest is here.

use rune::{Cursor, Drag, El, Phase, Tx, TxHandler, col, el, row};
use rust_i18n::t;
use webcyclone_core::api::{languages::Location, tool_windows::Dock};
use webcyclone_view_api::Says as _;

use super::{Mine, Preview, follow, poll as poll_the_text, view};
use crate::{
    editor::{
        find::view::{keys_of, picture_button},
        language::windows::FIND_WINDOW,
    },
    find_window, icons,
    window::State,
};

/// The command that shows the code beside the list of the tool window with the focus, or hides it.
pub const SHOW: &str = "editor.preview-beside-list";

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
}

/// The lists that have the code beside them. Another one is a line here, and its window in the condition of [`SHOW`].
pub static LISTS: [List; 1] = [List {
    window: FIND_WINDOW,
    key: "find-window-preview",
    mine: |s| s.beside.preview(FIND_WINDOW),
    place: find_window::selected_place,
}];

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
    is_on: bool,
    /// Its width at the right of the list and its height under it.
    sizes: [f32; 2],
    preview: Preview,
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
                is_on: false,
                sizes: [WIDTH, HEIGHT],
                preview: Preview::new(list.key, list.mine).editable(),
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
        let in_sight = s.beside.is_on(list.window) && dock_of(s, list.window).is_some();
        let place = in_sight.then(|| (list.place)(s)).flatten();
        let Some(project) = &s.project else {
            continue;
        };
        let preview = &mut s.beside.of_mut(list).preview;
        // Out of sight it shows nothing, and what was typed in it goes to the disk.
        let was = preview.wanted().cloned();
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

/// The button in the title of a tool window with a list; `None`: it has none.
pub fn button(s: &State, window: &str) -> Option<El> {
    let list = list(window)?;
    let is_on = s.beside.is_on(window);
    let look = &s.look;
    let keys = keys_of(s, SHOW);
    let pressed = TxHandler::new(move |s: &mut State, _: &mut Tx| {
        toggle(s, list.window);
    });
    let title = t!("code_preview.show").into_owned();
    let button = picture_button(
        &button_key(window),
        title,
        keys.as_ref(),
        icons::eye(),
        look,
        pressed,
    );
    let button = button.role("switch").says_checked(is_on);
    Some(match is_on {
        true => button.fill(look.button_on()),
        false => button,
    })
}

/// The keys of the button and of the line between the list and the code.
pub fn button_key(window: &str) -> String {
    format!("code-beside-button-{window}")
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

//! The frame of the window around the editors (RU-3, RS-12, UI-16, docs/decisions/0142, 0173): the underlay, opaque and
//! of the color of the title bar of the theme, the title bar, the stripes, the cards of the places and of the editors,
//! and the status bar.
//!
//! The cards lie on the underlay with a gap of 6 between them and a band of 3 to the stripes, the title bar and the
//! status bar; Rune clips each to its rounded corners (`clip_rounded`), so no squares of the color of the underlay
//! cover the corners as on GPUI. The bottom place spans the width between the stripes; the side places and the editors
//! end above it. A hidden place takes no room. The gap beside a shown place is its edge: dragged, it resizes the
//! place.
//!
//! Which card has the focus is seen as in `main`: by the button of its tool window, its selected row and its caret.

use rune::{Color, Cursor, Cx, Drag, El, Phase, Transition, Tx, col, el, row};
use rust_i18n::t;
use webcyclone_core::api::tool_windows::Dock;

use crate::{look, project::Project, tool_windows, window::State};

use super::{Focus, Room, places, status_bar, stripes, title_bar};

/// The key of the card of the editors.
pub const EDITORS_KEY: &str = "island-editors";

/// The key of the card of a place.
pub fn place_key(dock: Dock) -> &'static str {
    match dock {
        Dock::Left => "place-left",
        Dock::Right => "place-right",
        Dock::Bottom => "place-bottom",
    }
}

/// The key of the edge of a place, in the gap toward the editors.
pub fn edge_key(dock: Dock) -> &'static str {
    match dock {
        Dock::Left => "edge-left",
        Dock::Right => "edge-right",
        Dock::Bottom => "edge-bottom",
    }
}

/// The key of the mark in the edge of a place.
pub fn edge_mark_key(dock: Dock) -> String {
    format!("{}-mark", edge_key(dock))
}

/// The whole frame of the window around `editors`.
pub fn window(s: &State, cx: &mut Cx<State>, editors: El) -> El {
    let look = &s.look;
    // Neither the wallpaper behind the window nor whether the window is active changes the color of the frame.
    let mut window = crate::window::root().fill(look.underlay());
    let insets = cx.chrome_insets();
    if s.view_modes.has_title_bar() {
        window = window.child(title_bar::view(s, insets.leading));
    }
    if let Some(height) = s.projects.tab_bar() {
        // The system draws the tabs of the projects there, as high at every zoom.
        let height = height / crate::schemes::zoom(s);
        window = window.child(el().key("system-tabs").h(height).w_full());
    }
    let body = match &s.project {
        Some(project) => body(s, cx, project, editors),
        None => crate::projects::without_project(s).unwrap_or_else(|| el().grow(1.)),
    };
    window
        .children(crate::navigation_bar::on_top(s))
        .child(body)
        .child(status_bar::view(s))
}

/// The room of the places in a window of `size`: between the stripes, between the title bar and the status bar, less
/// the bands at the edges.
pub fn room(size: (f32, f32), right_stripe: bool) -> Room {
    let stripes = look::STRIPE_WIDTH * if right_stripe { 2. } else { 1. };
    Room {
        width: size.0 - stripes - 2. * look::ISLAND_MARGIN,
        height: size.1
            - look::TITLE_BAR_HEIGHT
            - look::STATUS_BAR_HEIGHT
            - 2. * look::ISLAND_MARGIN,
    }
}

/// The stripes and the cards between them.
fn body(s: &State, cx: &mut Cx<State>, project: &Project, editors: El) -> El {
    let places = &s.shell.places;
    let has_stripes = !s.view_modes.is_quiet();
    let right_stripe = has_stripes && !places.windows(Dock::Right).is_empty();
    let size = cx.window_size();
    // What the tabs of the system and the navigation bar take of the window is not the room of the islands.
    let above = s.projects.tab_bar().unwrap_or_default() + crate::navigation_bar::height(s);
    let size = (size.0, size.1 - above);
    let room = room(size, right_stripe);
    s.shell.room.set(room);
    let height = stripes::column_height(size);
    let mut body = row().key("body").grow(1.).min_h(0.);
    if has_stripes {
        body = body.child(stripes::left(s, project, height));
    }
    body = body.child(islands(s, cx, room, editors));
    if right_stripe {
        body = body.child(stripes::right(s, project, height));
    }
    body
}

/// The cards of the places and of the editors.
fn islands(s: &State, cx: &mut Cx<State>, room: Room, editors: El) -> El {
    let places = &s.shell.places;
    let look = &s.look;
    let mut middle = row().key("islands-middle").grow(1.).min_h(0.);
    if let Some(id) = places.shown(Dock::Left) {
        let size = places.drawn_size(Dock::Left, room) - look::ISLAND_GAP;
        middle = middle
            .child(place(s, cx, Dock::Left, id).w(size))
            .child(edge(s, Dock::Left));
    }
    let card = look.editor_card();
    middle = middle.child(
        island(EDITORS_KEY, card, Focus::Editors, editors)
            .grow(1.)
            .min_w(0.),
    );
    if let Some(id) = places.shown(Dock::Right) {
        let size = places.drawn_size(Dock::Right, room) - look::ISLAND_GAP;
        middle = middle
            .child(edge(s, Dock::Right))
            .child(place(s, cx, Dock::Right, id).w(size));
    }
    let mut cards = col()
        .key("islands")
        .grow(1.)
        .min_w(0.)
        .h_full()
        .padding(look::ISLAND_MARGIN)
        .child(middle);
    if let Some(id) = places.shown(Dock::Bottom) {
        let size = places.drawn_size(Dock::Bottom, room) - look::ISLAND_GAP;
        cards = cards
            .child(edge(s, Dock::Bottom))
            .child(place(s, cx, Dock::Bottom, id).h(size));
    }
    cards
}

/// The card of a place with the tool window `id` in front of it: what the tool windows draw (R2).
fn place(s: &State, cx: &mut Cx<State>, dock: Dock, id: &str) -> El {
    let content = tool_windows::content(s, cx, id);
    let focus = Focus::ToolWindow(id.to_owned());
    // Over the card of the editors, which is still on its way out of the place: the place takes the pointer at once.
    island(place_key(dock), s.look.tool_card(), focus, content).paint_order(1)
}

/// A card: clipped to its rounded corners by Rune, and the focus of the shell following Rune's: a press in the card
/// gives it the focus.
///
/// The cards move with their springs when a place is shown or hidden, but a card comes and goes in one frame, opaque, and
/// so does what it shows: Rune fades every element in and out otherwise, and the text of a new window was seen over the
/// text that was there (RS-12, docs/decisions/0173).
fn island(key: &str, fill: Color, focus: Focus, content: El) -> El {
    let card = col()
        .key(key.to_owned())
        .grow(1.)
        .min_w(0.)
        .min_h(0.)
        .radius(look::ISLAND_RADIUS)
        .clip_rounded(look::ISLAND_RADIUS)
        .fill(fill)
        .transition(Transition::none())
        .focusable(true)
        .no_focus_ring()
        .on_focus_within_change(move |s: &mut State, inside: bool, tx: &mut Tx| {
            let places = &mut s.shell.places;
            if inside {
                places.focus_moved(focus.clone());
            } else if *places.focus() == focus {
                places.focus_moved(Focus::Elsewhere);
            }
            tx.animated();
        })
        .child(content.transition(Transition::none()).instant_changes());
    // The key keeps the card itself when another one comes or goes before it.
    col()
        .key(format!("{key}-island"))
        .transition(Transition::none())
        .child(card)
}

/// The edge of a place: the gap between its card and the editors. Dragged, it resizes the place; let go nearer the
/// stripe than the smallest size, it hides it, and the focus leaves it (as the docks of gpui-kit did).
fn edge(s: &State, dock: Dock) -> El {
    let look = &s.look;
    let dragging = s.shell.dragging == Some(dock);
    let edge = el()
        .key(edge_key(dock))
        .role("separator")
        .label(t!("shell.resize").into_owned())
        .cursor(match dock {
            Dock::Bottom => Cursor::ResizeRow,
            Dock::Left | Dock::Right => Cursor::ResizeColumn,
        })
        .center()
        .transition(Transition::none())
        .paint_order(1)
        .hover_group_pointer()
        .preserve_focus_on_press(true)
        .on_drag(move |s: &mut State, drag: &mut Drag, tx: &mut Tx| drag_edge(s, dock, drag, tx))
        .child(edge_mark(look, dock, dragging));
    match dock {
        Dock::Bottom => edge.h(look::ISLAND_GAP).w_full(),
        Dock::Left | Dock::Right => edge.w(look::ISLAND_GAP).h_full(),
    }
}

/// What shows that a gap can be dragged: a short thick line in its middle under the pointer, a longer one while it is
/// dragged, nothing at rest.
fn edge_mark(look: &crate::theme::Look, dock: Dock, dragging: bool) -> El {
    let (length, share) = match dragging {
        true => look::EDGE_MARK_DRAGGED,
        false => look::EDGE_MARK_HOVERED,
    };
    let mark = el()
        .key(edge_mark_key(dock))
        .radius(look::EDGE_MARK / 2.)
        .fill(look.muted())
        .group_opacity(if dragging { share } else { 0. }, share)
        .a11y_hidden();
    match dock {
        Dock::Bottom => mark.size(length, look::EDGE_MARK),
        Dock::Left | Dock::Right => mark.size(look::EDGE_MARK, length),
    }
}

/// A drag of the edge of a place: the size follows the pointer from the size it had when the drag began.
fn drag_edge(s: &mut State, dock: Dock, drag: &mut Drag, tx: &mut Tx) {
    let room = s.shell.room.get();
    let places = &mut s.shell.places;
    let travel = match dock {
        Dock::Left => drag.dx,
        Dock::Right => -drag.dx,
        Dock::Bottom => -drag.dy,
    };
    match drag.phase {
        Phase::Down => {
            drag.data = places.drawn_size(dock, room);
            s.shell.dragging = Some(dock);
        }
        Phase::Move => {
            places.drag_to(dock, drag.data + travel, room);
            tx.instant();
        }
        Phase::Up => {
            s.shell.dragging = None;
            let wanted = drag.data + travel;
            if drag.escaped {
                places.drag_to(dock, drag.data, room);
            } else if wanted < places::SMALLEST / 2. {
                // Let go nearer the stripe: the place hides with the size it had.
                places.drag_to(dock, drag.data, room);
                let had_focus = places.shown(dock).is_some_and(|id| places.has_focus(id));
                places.hide_place(dock);
                s.shell.sync_shown();
                if had_focus {
                    super::focus_editors(s, tx);
                }
            }
        }
    }
}

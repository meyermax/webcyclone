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
use webcyclone_view_api::Measures;

use crate::{look, project::Project, tool_windows, window::State};

use super::{
    Focus, Room, moving,
    places::{self, Half, Slot},
    status_bar, stripes, title_bar,
};

/// The key of the card of the editors.
pub const EDITORS_KEY: &str = "island-editors";

/// The key of the card of the first half of a side.
pub fn place_key(dock: Dock) -> &'static str {
    slot_key(Slot::first(dock))
}

/// The key of the card of a place.
pub fn slot_key(slot: Slot) -> &'static str {
    match (slot.dock, slot.half) {
        (Dock::Left, Half::First) => "place-left",
        (Dock::Left, Half::Second) => "place-left-second",
        (Dock::Right, Half::First) => "place-right",
        (Dock::Right, Half::Second) => "place-right-second",
        (Dock::Bottom, Half::First) => "place-bottom",
        (Dock::Bottom, Half::Second) => "place-bottom-second",
    }
}

/// The key of what is around the cards of a side.
fn side_key(dock: Dock) -> &'static str {
    match dock {
        Dock::Left => "side-left",
        Dock::Right => "side-right",
        Dock::Bottom => "side-bottom",
    }
}

/// The key of the line between the halves of a side.
pub fn line_key(dock: Dock) -> &'static str {
    match dock {
        Dock::Left => "halves-left",
        Dock::Right => "halves-right",
        Dock::Bottom => "halves-bottom",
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
        .child(status_bar::view(s, cx))
}

/// The room of the places in a window of `size`: between the stripes, which are `stripes` wide together, between the title
/// bar and the status bar, less the bands at the edges.
pub fn room(size: (f32, f32), stripes: f32, measures: &Measures) -> Room {
    Room {
        width: size.0 - stripes - measures.gap,
        height: size.1 - look::TITLE_BAR_HEIGHT - measures.status_bar - measures.gap,
    }
}

/// The stripes and the cards between them.
fn body(s: &State, cx: &mut Cx<State>, project: &Project, editors: El) -> El {
    let places = &s.shell.places;
    let has_stripes = stripes::are_there(s);
    let right_stripe = has_stripes && stripes::has_right(places);
    let size = cx.window_size();
    // What the tabs of the system and the navigation bar take of the window is not the room of the islands.
    let above = s.projects.tab_bar().unwrap_or_default() + crate::navigation_bar::height(s);
    let size = (size.0, size.1 - above);
    let columns = f32::from(u8::from(has_stripes) + u8::from(right_stripe));
    let columns = stripes::measures(s).stripe * columns;
    let room = room(size, columns, s.look.measures());
    s.shell.room.set(room);
    let height = stripes::column_height(size, s.look.measures());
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
    if is_over(s, Dock::Left) {
        middle = middle.child(over(s, cx, Dock::Left, room));
    } else if places.is_side_open(Dock::Left) {
        middle = middle
            .children(under_the_maximized(s, Dock::Left, room))
            .child(side(s, cx, Dock::Left, room))
            .child(edge(s, Dock::Left));
    }
    let card = island(EDITORS_KEY, look.editor_card(), Focus::Editors, editors);
    let card = card.grow(1.).min_w(0.);
    middle = middle.child(match places.options.is_widescreen {
        true => {
            let between = col().key("islands-between").grow(1.).min_w(0.).min_h(0.);
            with_the_bottom(s, cx, room, between.child(card.min_h(0.)))
        }
        false => card,
    });
    if is_over(s, Dock::Right) {
        middle = middle.child(over(s, cx, Dock::Right, room));
    } else if places.is_side_open(Dock::Right) {
        middle = middle
            .child(edge(s, Dock::Right))
            .children(under_the_maximized(s, Dock::Right, room))
            .child(side(s, cx, Dock::Right, room));
    }
    let cards = col()
        .key("islands")
        .grow(1.)
        .min_w(0.)
        .h_full()
        .padding(look.measures().margin())
        .child(middle);
    let cards = match places.options.is_widescreen {
        true => cards,
        false => with_the_bottom(s, cx, room, cards),
    };
    moving::over_the_room(s, room, cards)
}

/// `above` with the bottom side under it: it is under the whole room, or only under the editors when the sides have the
/// corners (UI-32).
fn with_the_bottom(s: &State, cx: &mut Cx<State>, room: Room, above: El) -> El {
    let places = &s.shell.places;
    if is_over(s, Dock::Bottom) {
        return above.child(over(s, cx, Dock::Bottom, room));
    }
    // Under a window at the left or at the right that has all the room there is nothing: it would be longer than what it
    // is in otherwise. In the widescreen layout it is not over the bottom.
    let maximized = places.maximized().and_then(|id| places.slot_of(id));
    let is_under = maximized.is_some_and(|slot| slot.dock != Dock::Bottom);
    if !places.is_side_open(Dock::Bottom) || (is_under && !places.options.is_widescreen) {
        return above;
    }
    above
        .child(edge(s, Dock::Bottom))
        .children(under_the_maximized(s, Dock::Bottom, room))
        .child(side(s, cx, Dock::Bottom, room))
}

/// From the edges of what the bottom side is in to its own: that has a band around the cards, or is between the sides.
fn band_of_the_bottom(s: &State) -> f32 {
    match s.shell.places.options.is_widescreen {
        true => 0.,
        false => s.look.measures().margin(),
    }
}

/// Whether a side lies over the editors, which keep their room (UI-26). One whose window has all the room is drawn as any
/// other.
fn is_over(s: &State, dock: Dock) -> bool {
    let places = &s.shell.places;
    places.is_side_open(dock) && places.is_over(dock) && places.maximized().is_none()
}

/// A side over the editors: its cards and its edge at the side of the room, on the color between the cards.
fn over(s: &State, cx: &mut Cx<State>, dock: Dock, room: Room) -> El {
    let margin = Some(match dock {
        Dock::Bottom => band_of_the_bottom(s),
        Dock::Left | Dock::Right => 0.,
    });
    let (cards, edge) = (side(s, cx, dock, room), edge(s, dock));
    let over = match dock {
        Dock::Left => row()
            .pin(margin, margin, None, margin)
            .child(cards)
            .child(edge),
        Dock::Right => row()
            .pin(None, margin, margin, margin)
            .child(edge)
            .child(cards),
        Dock::Bottom => col()
            .pin(margin, None, margin, margin)
            .child(edge)
            .child(cards),
    };
    over.key(format!("{}-over", side_key(dock)))
        .fill(s.look.underlay())
        .paint_order(2)
        .transition(Transition::none())
}

/// How long a side is, along the line of the stripe, in `room`: what its two halves and the `gap` between them share.
fn extent(places: &places::Places, dock: Dock, room: Room, gap: f32) -> f32 {
    let is_widescreen = places.options.is_widescreen;
    match dock {
        Dock::Bottom if is_widescreen => {
            room.width - places.taken(Dock::Left, room) - places.taken(Dock::Right, room)
        }
        Dock::Bottom => room.width,
        Dock::Left | Dock::Right if places.is_in_a_row(dock) => places.drawn_size(dock, room) - gap,
        Dock::Left | Dock::Right if is_widescreen => room.height,
        Dock::Left | Dock::Right => room.height - places.taken(Dock::Bottom, room),
    }
}

/// The place of a side whose window has all the room (U3): it stays, so the text of the editors under the window does not
/// move and is not wrapped anew.
fn under_the_maximized(s: &State, dock: Dock, room: Room) -> Option<El> {
    maximized_at(s, dock)?;
    let size = s.shell.places.drawn_size(dock, room) - s.look.measures().gap;
    let place = el().key(format!("{}-room", side_key(dock)));
    Some(match dock {
        Dock::Bottom => place.h(size).w_full(),
        Dock::Left | Dock::Right => place.w(size).h_full(),
    })
}

/// The tool window of a side that has all the room.
fn maximized_at(s: &State, dock: Dock) -> Option<(Slot, &str)> {
    let places = &s.shell.places;
    let id = places.maximized()?;
    let slot = places.slot_of(id).filter(|slot| slot.dock == dock)?;
    Some((slot, id))
}

/// The cards of a side that is shown: the one of the half that is open, or both with the line between them (U2). A window
/// that has all the room lies over the editors and the other sides, in the element it is in otherwise: its rows stay where
/// they were.
fn side(s: &State, cx: &mut Cx<State>, dock: Dock, room: Room) -> El {
    let places = &s.shell.places;
    if let Some((slot, id)) = maximized_at(s, dock) {
        let band = match dock {
            Dock::Bottom => band_of_the_bottom(s),
            Dock::Left | Dock::Right => 0.,
        };
        // Between the sides, the bottom reaches over them.
        let over = |other: Dock| match dock == Dock::Bottom && places.options.is_widescreen {
            true => Some(-places.taken(other, room)),
            false => Some(band),
        };
        let (left, right) = (over(Dock::Left), over(Dock::Right));
        let cards = if places.is_in_a_row(dock) {
            row()
        } else {
            col()
        };
        return cards
            .key(side_key(dock))
            .pin(left, Some(band), right, Some(band))
            .paint_order(2)
            .transition(Transition::none())
            .child(place(s, cx, slot, id).grow(1.));
    }
    let size = places.drawn_size(dock, room) - s.look.measures().gap;
    let first = places.shown(Slot::first(dock));
    let second = places.shown(Slot::second(dock));
    // The same element around one card and around two: a card that stays keeps what it has when the other one comes.
    let is_in_a_row = places.is_in_a_row(dock);
    let cards = if is_in_a_row { row() } else { col() };
    let mut cards = match dock {
        Dock::Bottom => cards.h(size).w_full(),
        Dock::Left | Dock::Right => cards.w(size).h_full(),
    }
    .key(side_key(dock))
    // Over the card of the editors, which is still on its way out of the place: the place takes the pointer at once.
    .paint_order(1)
    .transition(Transition::none());
    if let Some(id) = first {
        let card = place(s, cx, Slot::first(dock), id);
        cards = cards.child(match second {
            None => card.grow(1.),
            Some(_) => {
                let gap = s.look.measures().gap;
                let both = (extent(places, dock, room, gap) - gap).max(0.);
                let own = both * places.share(dock);
                if is_in_a_row {
                    card.w(own)
                } else {
                    card.h(own)
                }
            }
        });
    }
    if first.is_some() && second.is_some() {
        cards = cards.child(line(s, dock));
    }
    if let Some(id) = second {
        cards = cards.child(place(s, cx, Slot::second(dock), id).grow(1.));
    }
    cards
}

/// The card of a place with the tool window `id` in front of it: what the tool windows draw (R2).
fn place(s: &State, cx: &mut Cx<State>, slot: Slot, id: &str) -> El {
    let content = tool_windows::content(s, cx, id);
    let focus = Focus::ToolWindow(id.to_owned());
    island(slot_key(slot), s.look.tool_card(), focus, content)
        .min_w(0.)
        .min_h(0.)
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
                s.shell.sync_shown();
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
        Dock::Bottom => edge.h(look.measures().gap).w_full(),
        Dock::Left | Dock::Right => edge.w(look.measures().gap).h_full(),
    }
}

/// The line between the halves of a side: the gap between their cards. Dragged, it gives more to one of them.
fn line(s: &State, dock: Dock) -> El {
    let is_dragged = s.shell.dragging_line == Some(dock);
    let is_across = s.shell.places.is_in_a_row(dock);
    let mark = edge_mark(
        &s.look,
        if is_across { Dock::Left } else { Dock::Bottom },
        is_dragged,
    );
    let line = el()
        .key(line_key(dock))
        .role("separator")
        .label(t!("shell.resize").into_owned())
        .cursor(match is_across {
            true => Cursor::ResizeColumn,
            false => Cursor::ResizeRow,
        })
        .center()
        .transition(Transition::none())
        .paint_order(1)
        .hover_group_pointer()
        .preserve_focus_on_press(true)
        .on_drag(move |s: &mut State, drag: &mut Drag, tx: &mut Tx| drag_line(s, dock, drag, tx))
        .child(mark.key(format!("{}-mark", line_key(dock))));
    match is_across {
        true => line.w(s.look.measures().gap).h_full(),
        false => line.h(s.look.measures().gap).w_full(),
    }
}

/// A drag of the line between the halves of a side: it follows the pointer from where it was when the drag began.
fn drag_line(s: &mut State, dock: Dock, drag: &mut Drag, tx: &mut Tx) {
    let room = s.shell.room.get();
    let gap = s.look.measures().gap;
    let places = &mut s.shell.places;
    let both = (extent(places, dock, room, gap) - gap).max(1.);
    let travel = match places.is_in_a_row(dock) {
        true => drag.dx,
        false => drag.dy,
    };
    match drag.phase {
        Phase::Down => {
            drag.data = places.share(dock);
            s.shell.dragging_line = Some(dock);
        }
        Phase::Move => {
            places.share_to(dock, drag.data + travel / both);
            tx.instant();
        }
        Phase::Up => {
            s.shell.dragging_line = None;
            if drag.escaped {
                places.share_to(dock, drag.data);
            }
        }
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
                let had_focus = match places.focus() {
                    Focus::ToolWindow(id) => places.window(id).is_some_and(|it| it.dock == dock),
                    Focus::Editors | Focus::Elsewhere => false,
                };
                places.hide_place(dock);
                s.shell.sync_shown();
                if had_focus {
                    super::focus_editors(s, tx);
                }
            }
        }
    }
}

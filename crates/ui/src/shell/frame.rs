//! The frame of the window around the editors (RU-3, UI-16, docs/decisions/0142): the underlay — the system material
//! `Sidebar` with the tint of the theme as a layer of its own above it —, the title bar, the stripes, the cards of the
//! places and of the editors, and the status bar.
//!
//! The cards lie on the underlay with a gap of 6 between them and a band of 3 to the stripes, the title bar and the
//! status bar; Rune clips each to its rounded corners (`clip_rounded`), so no squares of the color of the underlay
//! cover the corners as on GPUI. The bottom place spans the width between the stripes; the side places and the editors
//! end above it. A hidden place takes no room. The gap beside a shown place is its edge: dragged, it resizes the
//! place.
//!
//! The card with the focus glows: a soft ring of the accent around it that springs in and out with the focus (the
//! prototype `rune-demo/src/bin/islands.rs`), drawn by a layer under the card, so that the spring of the glow is not
//! the one of what the card shows.

use rune::{
    Color, Cursor, Cx, Drag, El, Phase, Spring, SystemMaterial, TextStyle, Tx, col, el, row, text,
};
use rust_i18n::t;
use webcyclone_core::{
    ErrorCode,
    api::{errors::ApiError, themes::ColorRole, tool_windows::Dock},
};

use crate::{
    look,
    messages::{Message, MessageKind, error_line},
    project::Project,
    tool_windows,
    window::State,
};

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

/// The key of the glow of a card.
pub fn glow_key(card: &str) -> String {
    format!("{card}-glow")
}

/// How the glow of the card with the focus springs in and out: soft, without a bounce.
pub const GLOW_SPRING: Spring = Spring::new(0.35, 0.);
/// The blur of the glow, and how much of the accent it has; the ring of the accent at the edge of the card.
pub const GLOW_BLUR: f32 = 18.;
pub const GLOW_ALPHA: f32 = 0.28;
pub const RING_ALPHA: f32 = 0.45;

/// The whole frame of the window around `editors`.
pub fn window(s: &State, cx: &mut Cx<State>, editors: El) -> El {
    let look = &s.look;
    let mut window = crate::window::root();
    // One native material view behind everything; the islands are opaque cards on top of it. On macOS the fill of the
    // element with the material is not drawn over the glass, so the tint of the theme is a layer of its own above it.
    window = if s.material {
        let tint = if look.dark {
            look::UNDERLAY_TINT_DARK
        } else {
            look::UNDERLAY_TINT_LIGHT
        };
        window.system_material(SystemMaterial::Sidebar).child(
            el().key("underlay-tint")
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .fill(look.underlay().alpha(tint)),
        )
    } else {
        window.fill(look.underlay())
    };
    let insets = cx.chrome_insets();
    window = window.child(title_bar::view(s, insets.leading));
    let body = match &s.project {
        Some(project) => body(s, cx, project, editors),
        None => without_project(s),
    };
    window.child(body).child(status_bar::view(s))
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
    let right_stripe = !places.windows(Dock::Right).is_empty();
    let size = cx.window_size();
    let room = room(size, right_stripe);
    s.shell.room.set(room);
    let height = stripes::column_height(size);
    let mut body = row()
        .key("body")
        .grow(1.)
        .min_h(0.)
        .child(stripes::left(s, project, height));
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
    let focused = *places.focus() == Focus::Editors;
    middle = middle.child(
        island(
            s,
            EDITORS_KEY,
            look.editor_card(),
            focused,
            Focus::Editors,
            editors,
        )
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
    let focused = s.shell.places.has_focus(id);
    island(
        s,
        place_key(dock),
        s.look.tool_card(),
        focused,
        Focus::ToolWindow(id.to_owned()),
        content,
    )
}

/// A card: clipped to its rounded corners by Rune, the glow of the accent under it while the focus is in it, and the
/// focus of the shell following Rune's: a press in the card gives it the focus.
fn island(s: &State, key: &str, fill: Color, focused: bool, focus: Focus, content: El) -> El {
    let accent = s.look.accent();
    let (glow, ring) = if focused {
        (accent.alpha(GLOW_ALPHA), accent.alpha(RING_ALPHA))
    } else {
        (accent.alpha(0.), accent.alpha(0.))
    };
    let glow = el()
        .key(glow_key(key))
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .radius(look::ISLAND_RADIUS)
        .shadow(0., if focused { GLOW_BLUR } else { 0. }, glow)
        .motion(GLOW_SPRING)
        .inert();
    let card = col()
        .key(key.to_owned())
        .grow(1.)
        .min_w(0.)
        .min_h(0.)
        .radius(look::ISLAND_RADIUS)
        .clip_rounded(look::ISLAND_RADIUS)
        .fill(fill)
        .border(1., ring)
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
        .child(content);
    col().child(glow).child(card)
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
        .radius(look::ISLAND_GAP / 2.)
        .fill(if dragging {
            look.muted().alpha(0.5)
        } else {
            Color::TRANSPARENT
        })
        .hover(look.muted().alpha(0.25))
        .preserve_focus_on_press(true)
        .on_drag(move |s: &mut State, drag: &mut Drag, tx: &mut Tx| drag_edge(s, dock, drag, tx));
    match dock {
        Dock::Bottom => edge.h(look::ISLAND_GAP).w_full(),
        Dock::Left | Dock::Right => edge.w(look::ISLAND_GAP).h_full(),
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

/// The window without a project (UI-8): what opens one.
fn without_project(s: &State) -> El {
    let look = &s.look;
    let mut content = col()
        .key("without-project")
        .grow(1.)
        .min_h(0.)
        .center()
        .gap(12.)
        .child(
            row()
                .key("open-project")
                .h(28.)
                .px(12.)
                .center_y()
                .radius(6.)
                .border(1., look.border())
                .hover(look.hover())
                .role("button")
                .label(t!("window.open_project").into_owned())
                .on_press(|s: &mut State, tx: &mut Tx| open_project(s, tx))
                .child(
                    text(t!("window.open_project").into_owned())
                        .font(TextStyle::new(13., 500.))
                        .color(look.text()),
                ),
        );
    if let Some(error) = &s.open_error {
        content = content.child(
            text(error_line(error))
                .font(TextStyle::new(12., 400.))
                .color(look.color(ColorRole::Error)),
        );
    }
    content
}

/// Rune has the dialogs of the system only with its feature `native-file-dialog`, and says so when a dialog is asked for,
/// not when it is built; without a screen the tests answer the dialog themselves and do not notice. This does not
/// compile without the feature.
const _: fn() -> rune::FileDialogs = rune::FileDialogs::native;

/// The button "Open Project": the dialog of the system, and the chosen directory opens in this window. A dialog that
/// cannot be shown says so: under the button, or in a card over the project.
pub fn open_project(s: &mut State, tx: &mut Tx) {
    if s.opening.is_none() {
        return;
    }
    tx.open_folder(
        rune::FileDialogOptions::default(),
        |s: &mut State, result, tx: &mut Tx| match result {
            Ok(Some(path)) => crate::leaving::open_project(s, path),
            Ok(None) => {}
            Err(error) => {
                let error = no_dialog(&error.to_string());
                if s.project.is_none() {
                    s.open_error = Some(error);
                } else {
                    let kind = MessageKind::CommandFailed;
                    let errors = vec![error];
                    super::messages(s, vec![Message { kind, errors }], tx);
                }
            }
        },
    );
}

/// Why the dialog of the system that asks for a directory was not shown.
fn no_dialog(reason: &str) -> ApiError {
    ErrorCode::SystemCannotOpen.error(
        t!("window.dialog"),
        t!("window.no_dialog", reason = reason),
        t!("window.dialog_expected"),
        t!("window.no_dialog_fix"),
    )
}

//! The shell of the window — the station R1 of stage R (RU-3, RU-8, docs/decisions/0156): the underlay with the system
//! material, the title bar with the button of the project, the columns of buttons, the places of the tool windows
//! around the editors, the status bar and the cards of notifications and messages.
//!
//! What R0 left here is the frame of the prototype (`rune-demo/src/bin/islands.rs`) on the data of the core: the
//! islands of `0142` clipped by Rune, the material with the tint of the theme as a layer, the places with the tool
//! windows the registry opens at the start, a plain status bar. R1 replaces the inside of every function; the
//! signatures are the seams the root window (`crate::window`) calls.

use rune::{Color, Cx, El, KeyEvent, SystemMaterial, TextStyle, Tx, col, el, row, text};
use rust_i18n::t;
use webcyclone_core::{
    ClipboardRequest,
    api::{
        commands::Argument,
        tool_windows::{Dock, ToolWindow},
    },
};

use crate::{
    bell::Bell,
    look,
    messages::{Message, error_line},
    project::Project,
    tool_windows::{self, Move},
    window::{Done, Scene, State},
};

#[cfg(test)]
mod tests;

/// The state of the shell.
#[derive(Default)]
pub struct Shell {
    /// The tool windows that are shown, by their ids: at most one in each place.
    pub shown: Vec<String>,
    /// The messages the window shows, the newest last.
    pub messages: Vec<Message>,
}

impl Shell {
    /// The shell of a project that opens: the tool windows its registry opens at the start are shown, the first of
    /// each place.
    pub fn of(project: &Project, _bell: &Bell) -> Self {
        let mut shown = Vec::new();
        for dock in [Dock::Left, Dock::Bottom, Dock::Right] {
            let windows = project.registry.all::<ToolWindow>();
            let first = windows
                .iter()
                .find(|entry| entry.value.location == dock && entry.value.open_at_start);
            if let Some(entry) = first {
                shown.push(entry.value.id.clone());
            }
        }
        Self {
            shown,
            messages: Vec::new(),
        }
    }
}

/// The scenes of the shell, for `--scene` (`crate::window::scenes`).
pub const SCENES: &[Scene] = &[];

/// The whole frame of the window around `editors`, the content of the central island.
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
    window = window.child(title_bar(s, insets.leading));
    let body = match &s.project {
        Some(project) => islands(s, cx, project, editors),
        None => without_project(s),
    };
    window.child(body).child(status_bar(s))
}

fn title_bar(s: &State, leading: f32) -> El {
    let look = &s.look;
    let name = text(s.title())
        .font(TextStyle::new(13., 600.))
        .color(look.text());
    row()
        .key("title-bar")
        .h(look::TITLE_BAR_HEIGHT)
        .w_full()
        .pl(leading.max(12.) + 6.)
        .pr(10.)
        .gap(6.)
        .center_y()
        .window_drag()
        .child(
            row()
                .key("project-button")
                .h(24.)
                .px(6.)
                .center_y()
                .radius(6.)
                .hover(look.hover())
                .role("button")
                .label(s.title())
                .child(name),
        )
}

/// The places and the central island, between the columns of buttons.
fn islands(s: &State, cx: &mut Cx<State>, project: &Project, editors: El) -> El {
    let look = &s.look;
    let place_of = |dock: Dock| -> Option<String> {
        s.shell
            .shown
            .iter()
            .find(|id| dock_of(project, id) == Some(dock))
            .cloned()
    };
    let mut middle = row().grow(1.).min_h(0.).gap(look::ISLAND_GAP);
    if let Some(id) = place_of(Dock::Left) {
        let content = tool_windows::content(s, cx, &id);
        middle =
            middle.child(island("place-left", look.tool_card(), content).w(look::SIDE_PLACE_WIDTH));
    }
    middle = middle.child(
        island("island-editors", look.editor_card(), editors)
            .grow(1.)
            .min_w(0.),
    );
    if let Some(id) = place_of(Dock::Right) {
        let content = tool_windows::content(s, cx, &id);
        middle = middle
            .child(island("place-right", look.tool_card(), content).w(look::SIDE_PLACE_WIDTH));
    }
    let mut cards = col()
        .key("islands")
        .grow(1.)
        .min_w(0.)
        .h_full()
        .padding(look::ISLAND_MARGIN)
        .gap(look::ISLAND_GAP)
        .child(middle);
    if let Some(id) = place_of(Dock::Bottom) {
        let content = tool_windows::content(s, cx, &id);
        cards = cards
            .child(island("place-bottom", look.tool_card(), content).h(look::BOTTOM_PLACE_HEIGHT));
    }
    row()
        .key("body")
        .grow(1.)
        .min_h(0.)
        .child(stripe(s, project, true))
        .child(cards)
        .child(stripe(s, project, false))
}

/// A card: clipped to its rounded corners by Rune, no squares over its corners (docs/decisions/0142).
fn island(key: &str, fill: Color, content: El) -> El {
    col()
        .key(key.to_owned())
        .radius(look::ISLAND_RADIUS)
        .clip_rounded(look::ISLAND_RADIUS)
        .fill(fill)
        .child(content)
}

/// A column of buttons: one for each tool window of its side, by the first letter of its title until R1 draws icons.
fn stripe(s: &State, project: &Project, left: bool) -> El {
    let look = &s.look;
    let docks: &[Dock] = if left {
        &[Dock::Left, Dock::Bottom]
    } else {
        &[Dock::Right]
    };
    let mut column = col()
        .key(if left { "stripe-left" } else { "stripe-right" })
        .w(look::STRIPE_WIDTH)
        .h_full()
        .pt(look::STRIPE_GAP)
        .gap(look::STRIPE_GAP)
        .items_center();
    for entry in project.registry.all::<ToolWindow>() {
        if !docks.contains(&entry.value.location) {
            continue;
        }
        let title = project
            .registry
            .text(entry.plugin.as_str(), &entry.value.title_key, "en");
        let shown = s.shell.shown.contains(&entry.value.id);
        let letter: String = title.chars().take(1).collect();
        column = column.child(
            el().key(format!("stripe-button-{}", entry.value.id))
                .size(look::STRIPE_BUTTON, look::STRIPE_BUTTON)
                .radius(7.)
                .center()
                .fill(if shown {
                    look.selected_row()
                } else {
                    Color::TRANSPARENT
                })
                .hover(look.hover())
                .role("button")
                .label(title)
                .child(
                    text(letter)
                        .font(TextStyle::new(13., 600.))
                        .color(look.muted()),
                ),
        );
    }
    column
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
                .color(look.color(webcyclone_core::api::themes::ColorRole::Error)),
        );
    }
    content
}

/// The button "Open Project": the dialog of the system, and the chosen directory opens in this window.
pub fn open_project(s: &mut State, tx: &mut Tx) {
    if s.opening.is_none() {
        return;
    }
    tx.open_folder(
        rune::FileDialogOptions::default(),
        |s: &mut State, result, _tx: &mut Tx| {
            let (Some(opening), Ok(Some(path))) = (s.opening, result) else {
                return;
            };
            s.open(opening(path));
        },
    );
}

fn status_bar(s: &State) -> El {
    let look = &s.look;
    row()
        .key("status-bar")
        .h(look::STATUS_BAR_HEIGHT)
        .w_full()
        .px(14.)
        .gap(16.)
        .center_y()
        .child(
            text(s.title())
                .font(TextStyle::new(12.5, 420.))
                .color(look.muted()),
        )
}

/// The cards of the messages over the corner of the window, if there are any.
pub fn overlay(s: &State, _cx: &mut Cx<State>) -> Option<El> {
    let message = s.shell.messages.last()?;
    let look = &s.look;
    let lines = message
        .errors
        .iter()
        .map(error_line)
        .collect::<Vec<_>>()
        .join("\n");
    Some(
        row()
            .key("message-layer")
            .pin(None, None, Some(12.), Some(look::STATUS_BAR_HEIGHT + 8.))
            .child(
                col()
                    .key("message")
                    .w(360.)
                    .padding(12.)
                    .gap(6.)
                    .radius(8.)
                    .fill(look.popup())
                    .border(1., look.border())
                    .child(
                        text(message.title())
                            .font(TextStyle::new(13., 600.))
                            .color(look.text()),
                    )
                    .child(
                        text(lines)
                            .wrap()
                            .font(TextStyle::new(12., 400.))
                            .color(look.muted()),
                    ),
            ),
    )
}

/// Messages of the core for the person.
pub fn messages(s: &mut State, messages: Vec<Message>, _tx: &mut Tx) -> bool {
    s.shell.messages.extend(messages);
    true
}

/// What plugins asked of the places of their tool windows: show, toggle.
pub fn tool_window_moves(s: &mut State, moves: &[Move], _tx: &mut Tx) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let mut changed = false;
    for request in moves {
        let (window, toggle) = match request {
            Move::Show { window, .. } => (window, false),
            Move::Toggle { window, .. } => (window, true),
        };
        let shown = s.shell.shown.iter().position(|id| id == window);
        match (shown, toggle) {
            (Some(at), true) => {
                s.shell.shown.remove(at);
            }
            (Some(_), false) => continue,
            (None, _) => {
                // One window a place: the one there goes.
                let dock = dock_of(project, window);
                s.shell.shown.retain(|id| dock_of(project, id) != dock);
                s.shell.shown.push(window.clone());
            }
        }
        changed = true;
    }
    changed
}

/// The side of a tool window.
fn dock_of(project: &Project, id: &str) -> Option<Dock> {
    project
        .registry
        .find::<ToolWindow>(id)
        .map(|entry| entry.value.location)
}

/// The clipboard of the system for a plugin (`clipboard`): R1 connects it to the clipboard of Rune. Until then a read
/// finds nothing and a write is dropped.
pub fn clipboard(_s: &mut State, request: ClipboardRequest, _tx: &mut Tx) {
    match request {
        ClipboardRequest::Read(answer) => {
            let _ = answer.try_send(None);
        }
        ClipboardRequest::Write(_, done) => {
            let _ = done.try_send(());
        }
    }
}

/// What changed in the shell since the last frame.
pub fn poll(_s: &mut State, _now: f64, _tx: &mut Tx) -> bool {
    false
}

/// A key nobody before the shell took.
pub fn on_key(_s: &mut State, _event: &KeyEvent, _tx: &mut Tx) -> bool {
    false
}

/// The commands of the plugin `ui` that the shell does (`ui.hide-all-tool-windows`, `ui.stretch-tool-window`…).
pub fn run(_s: &mut State, _command: &str, args: Vec<Argument>, _tx: &mut Tx) -> Done {
    Done::NotMine(args)
}

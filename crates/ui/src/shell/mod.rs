//! The shell of the window — the station R1 of stage R (RU-3, RU-8, docs/decisions/0156): the underlay, the
//! title bar with the button of the project, the stripes of buttons of the tool windows, the places of
//! the tool windows around the editors, the status bar and the cards of notifications and messages. The behaviour is
//! the one of the window on GPUI in `main` (`crates/ui/src/{main_window,dock,stripes,status_bar,notification_cards,
//! operations,messages,write_refusal,title_bar}.rs` there); what Rune does better — the islands clipped to their
//! corners, the springs of the cards, the busy mark on the clock of the renderer
//! — is said where it is done.
//!
//! The parts:
//!
//! - [`places`]: the model of the places (which window is in front, shown or hidden, the sizes, the focus), plain data;
//! - [`frame`]: the view of the window around the editors — underlay, title bar, stripes, islands, the edges that
//!   resize the places;
//! - [`stripes`]: the buttons of the tool windows at the edges;
//! - [`moving`]: Move To, the place of a tool window that the person chooses (U1);
//! - [`title_bar`]: the row at the top with the button of the project (docs/decisions/0048), [`recent`]: the file of the
//!   recent projects;
//! - [`title_menu`]: the menus of that row (U24), [`title_branch`]: the branch in it (G36);
//! - [`status_bar`]: the items of plugins and of the editor, the indicator of operations and its list (UI-7, UI-10);
//! - [`power`]: Power Save Mode (U57);
//! - [`status_widgets`]: which of them the person sees, [`status_order`]: and in which order (U57);
//! - [`cards`]: the notifications of plugins and the messages of the window (PL-9, REL-1);
//! - [`away`]: how a tool window is shown, and the windows of the system some of them have (U25);
//! - [`compact`]: Compact Mode (U14);
//! - [`options`]: what the person chose for all the tool windows (U54);
//! - [`layouts`]: the layouts of the tool windows (U26);
//! - [`history`]: the tool window Notifications, where a missed card is found (U12);
//! - [`last_message`]: the latest of them at the left of the status bar (U57).
//!
//! The functions of this file are the seams the root window (`crate::window`) calls.

pub mod away;
pub mod cards;
pub mod compact;
pub mod consents;
pub mod frame;
pub mod history;
pub mod last_message;
pub mod layouts;
pub mod moving;
pub mod options;
pub mod places;
pub mod power;
pub mod recent;
pub mod signals;
pub mod status_bar;
pub mod status_order;
pub mod status_widgets;
pub mod stripes;
pub mod title_bar;
pub mod title_branch;
pub mod title_menu;

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use rune::{Cx, El, Key, KeyEvent, Tx};
use webcyclone_core::{
    Change, ClipboardRequest, ContextKeys, ExtensionPoint, TrustLevel,
    api::{commands::Argument, errors::ApiError, tool_windows::ToolWindow},
    writes,
};

use crate::{
    bell::{Bell, Inbox, forward},
    key_contexts,
    messages::Message,
    plugin,
    project::Project,
    tool_windows::{self, Move},
    window::{Done, Scene, State},
};

pub use places::{Focus, MoveFocus, Places, Room, Slot};

#[cfg(test)]
mod tests;

/// The state of the shell.
#[derive(Default)]
pub struct Shell {
    /// The places of the tool windows and where the focus is.
    pub places: Places,
    /// The tool windows in front of a shown place, by their ids: what R0 gave the other stations; kept in step with
    /// [`Shell::places`].
    pub shown: Vec<String>,
    /// The room of the places as the last view of the window had it: the commands that resize a place read it.
    pub room: Cell<Room>,
    /// The edge of a place a person drags now.
    pub dragging: Option<webcyclone_core::api::tool_windows::Dock>,
    /// The side whose line between the halves a person drags now.
    pub dragging_line: Option<webcyclone_core::api::tool_windows::Dock>,
    /// Where the tool window a person drags goes when the button is let go.
    pub target: Option<moving::Target>,
    /// The messages of the core the window got, the newest last, at most [`MESSAGES_KEPT`]: the seam R0 gave (its
    /// tests read it); the cards show them.
    pub messages: Vec<Message>,
    /// The status bar: items, operations, the document of the editor.
    pub status: status_bar::StatusBar,
    /// The cards over the corner of the window.
    pub cards: cards::Cards,
    /// The menu of the title bar while it is open.
    pub(crate) title_menu: Option<title_menu::Opened>,
    /// The branch was pressed last in the status bar and not in the title bar: its lists open there (G36).
    pub(crate) branch_is_below: bool,
    /// What the window Notifications shows; its view has the same.
    pub history: Rc<RefCell<history::History>>,
    /// What the commands of the layouts wait for.
    layouts: layouts::Waiting,
    /// The commands of the windows of third-party plugins that run since the person pressed their buttons: how many of
    /// each window.
    pressed: std::collections::BTreeMap<String, usize>,
    /// The windows of the system that tool windows have of their own.
    away: away::Away,
    inboxes: Option<Inboxes>,
}

impl Default for Room {
    fn default() -> Self {
        let (width, height) = crate::window::SIZE;
        Room { width, height }
    }
}

/// How many messages [`Shell::messages`] keeps.
pub const MESSAGES_KEPT: usize = 32;

/// What the core says to the shell, waiting for the next poll.
struct Inboxes {
    registry: Inbox<Change>,
    status: Inbox<std::collections::BTreeSet<String>>,
    notifications: Inbox<std::collections::BTreeSet<String>>,
    operations: Inbox<std::collections::BTreeSet<u64>>,
    writes: Inbox<std::collections::BTreeSet<()>>,
}

impl Shell {
    /// The shell of a project that opens: the places of the tool windows of the registry, the status bar, the
    /// notifications and the operations the core has already, and the subscriptions that bring their changes.
    pub fn of(project: &Project, bell: &Bell) -> Self {
        let runtime = &*project.runtime;
        // Subscribed before the first look: nothing between the two is missed.
        let inboxes = Inboxes {
            registry: forward(runtime, bell, project.registry.subscribe(), |changes| {
                Box::pin(changes.next())
            }),
            status: forward(
                runtime,
                bell,
                project.services.status_items.subscribe(),
                |changes| Box::pin(changes.next()),
            ),
            notifications: forward(
                runtime,
                bell,
                project.services.notifications.subscribe(),
                |changes| Box::pin(changes.next()),
            ),
            operations: forward(runtime, bell, project.operations.subscribe(), |changes| {
                Box::pin(changes.next())
            }),
            writes: forward(runtime, bell, writes::subscribe(), |changes| {
                Box::pin(changes.next())
            }),
        };
        let mut shell = Self {
            inboxes: Some(inboxes),
            ..Self::default()
        };
        shell.places.options = options::Options::of(&project.settings);
        shell.places.sync(&tool_windows_of(project), 0.);
        shell.sync_shown();
        shell.status.read_items(project);
        shell.status.read_operations(project);
        shell.history.borrow_mut().read_the_choices(project);
        shell.cards.read_notifications(project);
        shell.cards.read_question(project);
        shell.cards.read_consent(project);
        shell.history.borrow_mut().refresh(project);
        shell.cards.refused = writes::is_refused();
        shell
    }

    /// Keeps [`Shell::shown`] in step with the places.
    pub(crate) fn sync_shown(&mut self) {
        self.shown = self.places.seen();
    }
}

/// Whether the tool window `id` is in front of a shown place; `None`: no window of that id has a place.
pub fn is_tool_window_open(s: &State, id: &str) -> Option<bool> {
    let known = s
        .project
        .as_ref()
        .is_some_and(|project| project.registry.find::<ToolWindow>(id).is_some());
    known.then(|| s.shell.places.is_shown(id))
}

/// The tool windows of the registry, in its order, as the places need them.
pub fn tool_windows_of(project: &Project) -> Vec<places::Window> {
    let entries = project.registry.all::<ToolWindow>();
    let windows = entries.iter().map(|entry| {
        let plugin = project.registry.plugin(entry.plugin.as_str());
        places::Window {
            id: entry.value.id.clone(),
            dock: entry.value.location,
            open_at_start: entry.value.open_at_start,
            third_party: plugin.is_some_and(|plugin| plugin.trust == TrustLevel::ThirdParty),
        }
    });
    windows.collect()
}

/// The scenes of the shell, for `--scene` (`crate::window::scenes`): the places, the status bar, the cards, in both
/// themes.
pub const SCENES: &[Scene] = &[
    ("r1-hidden", |s| {
        s.shell.places.hide_all();
        s.shell.sync_shown();
    }),
    ("r1-busy", status_bar::scene_busy),
    ("r1-busy-dark", |s| {
        status_bar::scene_busy(s);
        crate::window::set_dark(s, true);
    }),
    ("r1-cards", cards::scene_cards),
    ("r1-cards-dark", |s| {
        cards::scene_cards(s);
        crate::window::set_dark(s, true);
    }),
    ("r1-card", cards::scene_card_comes),
];

/// The whole frame of the window around `editors`, the content of the central island.
pub fn window(s: &State, cx: &mut Cx<State>, editors: El) -> El {
    frame::window(s, cx, editors)
}

/// The layers over the window: the cards, the list of operations.
pub fn overlay(s: &State, cx: &mut Cx<State>) -> Option<El> {
    let layers = [
        cards::overlay(s, cx),
        status_bar::overlay(s, cx),
        title_menu::overlay(s, cx),
    ];
    let layers: Vec<El> = layers.into_iter().flatten().collect();
    if layers.is_empty() {
        return None;
    }
    let mut layer = rune::el()
        .key("shell-layers")
        .pin(Some(0.), Some(0.), Some(0.), Some(0.));
    for child in layers {
        layer = layer.child(child);
    }
    Some(layer)
}

/// Messages of the core for the person: the cards of the window (REL-1).
pub fn messages(s: &mut State, messages: Vec<Message>, tx: &mut Tx) -> bool {
    let now = tx.clock();
    for message in messages {
        crate::projects::logs::said(&message);
        s.shell.messages.push(message.clone());
        s.shell.history.borrow_mut().hear(&message);
        s.shell.cards.message(message, now);
    }
    let over = s.shell.messages.len().saturating_sub(MESSAGES_KEPT);
    s.shell.messages.drain(..over);
    if let Some(project) = &s.project {
        project
            .messages
            .set_on_screen(s.shell.cards.not_used_errors());
        s.shell.history.borrow_mut().refresh(project);
    }
    s.shell.cards.wake(now, tx);
    tx.animated();
    true
}

/// What plugins and the person asked of the places of the tool windows: show, toggle, in their order.
///
/// The person opens and closes a window of a third-party plugin at once, whatever its code does ([`Move::Pressed`]); the
/// toggle that the command of the window asks for while it runs has been done by then (docs/decisions/0213).
pub fn tool_window_moves(s: &mut State, moves: &[Move], tx: &mut Tx) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    if moves.is_empty() {
        return false;
    }
    // A plugin may register its window and ask to show it at once: the request is here before the news of the registry
    // (`poll`), and a window the places do not know would stay hidden.
    let is_new = moves
        .iter()
        .any(|request| s.shell.places.window(request.window()).is_none());
    if is_new {
        let windows = tool_windows_of(project);
        let moved = s.shell.places.sync(&windows, tx.clock());
        move_focus(s, moved, tx);
    }
    for request in moves {
        let moved = match request {
            Move::Show { window, focus } => s.shell.places.show(window, *focus),
            Move::Toggle { window, .. } if s.shell.pressed.contains_key(window) => None,
            Move::Toggle { window, focus } => s.shell.places.toggle(window, *focus),
            Move::Pressed { window } => {
                *s.shell.pressed.entry(window.clone()).or_default() += 1;
                s.shell.places.toggle(window, true)
            }
            Move::Ended { window, error } => {
                if let Some(count) = s.shell.pressed.get_mut(window) {
                    *count -= 1;
                    if *count == 0 {
                        s.shell.pressed.remove(window);
                    }
                }
                if let Some(error) = error {
                    tool_windows::command_failed(s, window, error.clone());
                }
                None
            }
        };
        move_focus(s, moved, tx);
    }
    s.shell.sync_shown();
    tx.animated();
    true
}

/// Moves the focus of Rune as the places say.
pub fn move_focus(s: &mut State, moved: Option<MoveFocus>, tx: &mut Tx) {
    match moved {
        None => {}
        Some(MoveFocus::ToolWindow(id)) => {
            if let Some(slot) = s.shell.places.slot_of(&id) {
                // The content hears the keys of its rows; a native view takes the focus in its place itself (R5).
                let key = match tool_windows::hears_keys(s, &id) {
                    true => tool_windows::content_key(&id),
                    false if s.shell.places.is_away(&id) => away::CARD_KEY.to_owned(),
                    false => frame::slot_key(slot).to_owned(),
                };
                s.shell.places.focus_moved(Focus::ToolWindow(id.clone()));
                away::focus(s, &id, key, tx);
            }
        }
        Some(MoveFocus::Editors) => focus_editors(s, tx),
    }
}

/// The focus goes to the editors: to the text of the document in front, so that the next letter is typed into it, or to
/// the central island without one.
pub fn focus_editors(s: &mut State, tx: &mut Tx) {
    s.shell.places.focus_moved(Focus::Editors);
    s.shell.sync_shown();
    if away::is_here(s, tx) {
        return away::to_editors(s);
    }
    if !crate::editor::take_focus(&mut s.editor) && !crate::editor::views::focus(s, tx) {
        tx.focus(frame::EDITORS_KEY, false);
    }
}

/// The clipboard of the system for a plugin: Rune reads it off the main thread and answers when it has it; a write
/// puts the text there.
pub fn clipboard(_s: &mut State, request: ClipboardRequest, tx: &mut Tx) {
    match request {
        ClipboardRequest::Read(answer) => {
            tx.read_clipboard(
                move |_: &mut State, content: &rune::ClipboardContent, _tx: &mut Tx| {
                    let text = content.text();
                    let _ = answer.try_send((!text.is_empty()).then(|| text.to_owned()));
                },
            );
        }
        ClipboardRequest::Write(text, done) => {
            tx.copy(text);
            let _ = done.try_send(());
        }
    }
}

/// What changed in the shell since the last frame: the registry (tool windows, status items, notifications of plugins
/// that came or went), the items, the notifications, the operations, the refusal of the system to write; and the time
/// of the cards that hide by themselves.
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let Some(inboxes) = &s.shell.inboxes else {
        return false;
    };
    let changes = inboxes.registry.drain();
    let points: Vec<ExtensionPoint> = changes
        .iter()
        .filter_map(|change| match change {
            Change::Added { point, .. } | Change::Removed { point, .. } => Some(*point),
            _ => None,
        })
        .collect();
    let status =
        !inboxes.status.drain().is_empty() || points.contains(&ExtensionPoint::StatusItems);
    let notifications = !inboxes.notifications.drain().is_empty()
        | points.contains(&ExtensionPoint::Notifications)
        | s.shell.history.borrow_mut().read_the_choices(project);
    let operations = !inboxes.operations.drain().is_empty();
    let writes = !inboxes.writes.drain().is_empty();
    let windows = points.contains(&ExtensionPoint::ToolWindows);
    // What moves with a spring when the core changes it: the places and the cards. The status bar and the title bar
    // take what the core says at once: a window that opens draws no frames of motion for them (R1 at rest: 0).
    let options = options::Options::of(&project.settings);
    let mut moved = std::mem::replace(&mut s.shell.places.options, options) != options;
    if windows {
        let moved_focus = s.shell.places.sync(&tool_windows_of(project), now);
        s.shell.sync_shown();
        move_focus(s, moved_focus, tx);
        moved = true;
    }
    let Some(project) = &s.project else {
        return moved;
    };
    let mut changed = false;
    if status {
        changed |= s.shell.status.read_items(project);
    }
    if operations {
        changed |= s.shell.status.read_operations(project);
    }
    if notifications {
        moved |= s.shell.cards.read_notifications(project);
    }
    moved |= s.shell.cards.read_question(project);
    moved |= s.shell.cards.read_consent(project);
    if writes {
        let refused = writes::is_refused();
        moved |= s.shell.cards.refused != refused;
        s.shell.cards.refused = refused;
    }
    // The list of operations goes when nothing runs any more.
    if s.shell.status.list_open && s.shell.status.operations.is_empty() {
        s.shell.status.list_open = false;
        moved = true;
    }
    moved |= s.shell.cards.tick(Some(project), now);
    s.shell.cards.wake(now, tx);
    if moved {
        // A change that is not of the input of a person: the cards and the places move with their springs.
        tx.animated();
    }
    changed |= history::poll(s, notifications, tx);
    changed |= layouts::poll(s, tx);
    changed || moved
}

/// A key nobody before the shell took: Escape in a tool window gives the focus to the editors (UI-2), Escape closes
/// the lists of the shell.
pub fn on_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key != Key::Escape || event.mods != rune::Mods::NONE {
        return false;
    }
    if s.shell.status.list_open {
        s.shell.status.list_open = false;
        return true;
    }
    if matches!(s.shell.places.focus(), Focus::ToolWindow(_)) {
        focus_editors(s, tx);
        return true;
    }
    false
}

/// The commands of the plugin `ui` that the shell does (UI-2, UI-10).
pub fn run(s: &mut State, command: &str, args: Vec<Argument>, tx: &mut Tx) -> Done {
    let moved = match command {
        plugin::HIDE_ACTIVE_TOOL_WINDOW => s.shell.places.hide_active(),
        plugin::HIDE_ALL_TOOL_WINDOWS => s.shell.places.hide_all(),
        plugin::JUMP_TO_LAST_TOOL_WINDOW => s.shell.places.jump_to_last(),
        plugin::FOCUS_EDITOR => Some(MoveFocus::Editors),
        plugin::STRETCH_TOOL_WINDOW | plugin::SHRINK_TOOL_WINDOW => {
            let by = match command {
                plugin::STRETCH_TOOL_WINDOW => places::RESIZE_STEP,
                _ => -places::RESIZE_STEP,
            };
            let room = s.shell.room.get();
            s.shell.places.resize_focused(by, room);
            None
        }
        plugin::SHOW_BACKGROUND_OPERATIONS => {
            status_bar::toggle_list(s);
            None
        }
        compact::TOGGLE => {
            compact::toggle(s);
            None
        }
        history::TOGGLE => s.shell.places.toggle(history::WINDOW, true),
        cards::GO_TO_QUESTION => {
            if let Some(refusal) = s.shell.cards.refusal_key() {
                tx.focus(refusal, true);
            }
            None
        }
        cards::CLOSE_FIRST | cards::CLOSE_ALL => {
            cards::close(s, command == cards::CLOSE_ALL);
            None
        }
        _ if layouts::is_command(command) => return Done::Did(layouts::run(s, command, &args)),
        _ if options::is_command(command) => options::run(s, command),
        _ if status_widgets::run(s, command, tx) || title_menu::run(s, command) => None,
        _ if power::run(s, command) => None,
        _ if crate::editor::background::run(s, command, tx) => None,
        _ if moving::run(s, command, tx) || away::run(s, command, tx) => {
            return Done::Did(Ok(()));
        }
        _ => return Done::NotMine(args),
    };
    move_focus(s, moved, tx);
    s.shell.sync_shown();
    tx.animated();
    Done::Did(Ok(()))
}

/// Runs a command as a person who pressed a button of the shell: in the context of the place with the focus, as the
/// window on GPUI dispatched it from the focused element. A command that cannot run is said in a card.
pub fn run_command(s: &State, command: &str) {
    if let Some(project) = &s.project {
        project.runner.run(command, &context_keys(s));
    }
}

/// Runs the command of an item of the status bar. The place of the caret is the one of the text in front, whatever has the
/// focus.
fn run_of_the_bar(s: &State, command: &str) {
    let (Some(project), true) = (&s.project, command == crate::editor::plugin::GO_TO_LINE) else {
        return run_command(s, command);
    };
    let mut keys = ContextKeys::new();
    keys.add(key_contexts::MAIN_WINDOW);
    keys.add(key_contexts::EDITOR);
    project.runner.run(command, &keys);
}

/// The context keys of the place with the focus: the main window, and the tool window with what is selected in it, or the
/// editor with the language of its document. The editors without a document are no editor tab (`keymap.wit`).
pub fn context_keys(s: &State) -> ContextKeys {
    let mut keys = keys_of_the_focus(s);
    add_the_debugger(s, &mut keys);
    keys
}

/// The key of the program that is debugged, which is there wherever the focus is.
pub(crate) fn add_the_debugger(s: &State, keys: &mut ContextKeys) {
    let debugger = &s.editor.parts.debugger;
    if debugger.is_debugged {
        let how = match debugger.stands() {
            true => key_contexts::STANDS,
            false => key_contexts::RUNS,
        };
        keys.set(key_contexts::DEBUGGER, how);
    }
}

fn keys_of_the_focus(s: &State) -> ContextKeys {
    if let Some(keys) = tool_windows::focused_context_keys(s) {
        return keys;
    }
    let mut keys = ContextKeys::new();
    keys.add(key_contexts::MAIN_WINDOW);
    if *s.shell.places.focus() == Focus::Editors {
        if crate::editor::markdown::hides_the_text(&s.editor) {
            // The commands of a text would change one that the person does not see.
            keys.set(key_contexts::VIEW, crate::editor::markdown::VIEW);
        } else if let Some(tab) = s.editor.front() {
            keys.add(key_contexts::EDITOR);
            keys.set(key_contexts::EDITOR_LANGUAGE, tab.language.clone());
        } else if let Some(tab) = s.editor.front_view() {
            // The tab of a native view is no editor (`native-views.wit`).
            keys.set(key_contexts::VIEW, tab.view.clone());
        }
    }
    keys
}

/// An error of a command of the shell, such as a list of a plugin that cannot be read.
pub fn said(s: &State, error: ApiError) {
    if let Some(project) = &s.project {
        project.messages.command_failed(error);
    }
}

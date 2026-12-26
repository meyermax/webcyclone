//! How a tool window is shown (UI-25, UI-26, UI-27, docs/decisions/0188): View Mode in the menu "⋮" of its title, in the menu
//! of its button and in Find Action. Dock Pinned and Dock Unpinned are places beside the editors, Undock lies over them;
//! Float and Window take the tool window out of the window of the project into a window of the system of its own, which
//! this module opens, draws and closes.
//!
//! Such a window is a second view of the same state (`rune::SharedWindowSpec`), so what the tool window shows is the one it
//! showed in its place. Rune gives every window its own focus, scrolling and clock, and that is what the seams here are
//! for:
//!
//! - [`focus`] moves the focus to a tool window wherever it is; what is meant for another window waits for its frame;
//! - the commands of the window (`ui.find-action`, `app.open-project`…) are done by the window of the project, where the
//!   palettes and the editors are ([`passes_on`]);
//! - while a window of a tool window is in front, nothing in the window of the project has the focus: what takes it there
//!   — a palette, a text that opens — brings that window to the front ([`poll`]);
//! - a chord waits by the clock of the window it is typed in.
//!
//! The person closes such a window: the tool window is hidden, and opens where it was the next time. A window that Rune
//! could not open leaves its tool window in its place.

use std::collections::BTreeMap;

use rune::{
    CloseResponse, ColorScheme, Cx, El, Key, KeyEvent, SharedWindowSpec, Transition, Tx,
    WindowHandle, WindowOptions, WindowPlacement, col, el,
};
use rust_i18n::t;
use webcyclone_core::{
    ContextKeys,
    api::{commands::Command, errors::ApiError, manifest::Contribution, tool_windows::ToolWindow},
};

use super::{Focus, places::ViewMode};
use crate::{key_contexts, palettes, projects::native, schemes, tool_windows, window::State};

/// The commands, a mode each.
const MODES: [(&str, ViewMode); 5] = [
    ("ui.tool-window-dock-pinned", ViewMode::Pinned),
    ("ui.tool-window-dock-unpinned", ViewMode::Unpinned),
    ("ui.tool-window-undock", ViewMode::Undocked),
    ("ui.tool-window-float", ViewMode::Float),
    ("ui.tool-window-window", ViewMode::Window),
];

/// The key of the card of the tool window in its own window.
pub const CARD_KEY: &str = "own-window-card";

/// The size of a window that opens for the first time, and the smallest one.
const SIZE: (f32, f32) = (640., 440.);
const SMALLEST: (f32, f32) = (240., 160.);

/// The windows of the system of the tool windows.
#[derive(Default)]
pub(crate) struct Away {
    /// The open ones, by the tool window.
    open: BTreeMap<String, Own>,
    /// How many were opened: a window that opens again while the last one still closes has a key of its own.
    opened: u64,
    /// The key of the window of the project, once it drew a frame.
    main: Option<String>,
    /// The tool window whose window is in front of the others of the system.
    front: Option<String>,
    /// The window of the project has the focus of the system, as Rune says at once.
    main_has_focus: bool,
    /// What the window of the project had the focus on when one of the others came to the front.
    left: Option<Option<String>>,
    /// The element that gets the focus in the next frame of its window: of a tool window, or of the project.
    asked: Option<(Option<String>, String)>,
    /// The focus goes to the editors.
    to_editors: bool,
    /// The commands that were pressed in the other windows, with where they were.
    passed: Vec<(String, ContextKeys)>,
}

struct Own {
    handle: WindowHandle,
    mode: ViewMode,
    is_dark: bool,
    keys: Option<palettes::Bindings>,
}

/// The commands, for the plugin `ui`.
pub fn contributions() -> impl Iterator<Item = Contribution> {
    let titles = [
        "commands.tool_window_dock_pinned",
        "commands.tool_window_dock_unpinned",
        "commands.tool_window_undock",
        "commands.tool_window_float",
        "commands.tool_window_window",
    ];
    MODES.into_iter().zip(titles).map(|((id, _), title)| {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: Some(key_contexts::TOOL_WINDOW.to_owned()),
            parameters: Vec::new(),
        }
        .into()
    })
}

/// Whether the window does the command here.
pub fn is_command(command: &str) -> bool {
    MODES.iter().any(|(id, _)| *id == command)
}

/// Runs a command of this module for the tool window that has the focus, or had it last; `false`: it is not one of them.
pub(super) fn run(s: &mut State, command: &str, tx: &mut Tx) -> bool {
    let Some((_, mode)) = MODES.iter().find(|(id, _)| *id == command) else {
        return false;
    };
    if let Some(window) = s.shell.places.last().map(str::to_owned) {
        set_mode(s, &window, *mode, tx);
    }
    true
}

/// The person chooses how a tool window is shown.
pub(super) fn set_mode(s: &mut State, window: &str, mode: ViewMode, tx: &mut Tx) {
    let focus = s.shell.places.set_mode(window, mode);
    s.shell.sync_shown();
    super::move_focus(s, focus, tx);
    tx.animated();
}

/// The modes for the menus of `window`: the command, the name, and whether it is the one the window has.
pub(crate) fn modes_of(s: &State, window: &str) -> [(&'static str, String, bool); 5] {
    let now = s.shell.places.mode(window);
    MODES.map(|(id, mode)| (id, name(mode), now == mode))
}

/// The modes by their names, for the menu of a button.
pub(super) fn modes(s: &State, window: &str) -> [(ViewMode, String, bool); 5] {
    let now = s.shell.places.mode(window);
    MODES.map(|(_, mode)| (mode, name(mode), now == mode))
}

/// What a mode is called in the menus.
fn name(mode: ViewMode) -> String {
    match mode {
        ViewMode::Pinned => t!("tool_window_mode.dock_pinned"),
        ViewMode::Unpinned => t!("tool_window_mode.dock_unpinned"),
        ViewMode::Undocked => t!("tool_window_mode.undock"),
        ViewMode::Float => t!("tool_window_mode.float"),
        ViewMode::Window => t!("tool_window_mode.window"),
    }
    .into_owned()
}

impl Away {
    /// The window of the project has the focus on what was asked for, so it does not go back to where it was.
    fn has_a_new_focus(&mut self) {
        if self.front.is_some() {
            self.left = Some(None);
        }
    }

    /// The tool window whose window has this key.
    fn of(&self, key: Option<&str>) -> Option<&str> {
        let mut open = self.open.iter();
        let own = open.find(|(_, own)| Some(own.handle.key()) == key);
        own.map(|(id, _)| id.as_str())
    }
}

/// The tool window whose window `tx` is of; `None`: it is of the window of the project.
fn here(s: &State, tx: &Tx) -> Option<String> {
    s.shell.away.of(tx.window_key()).map(str::to_owned)
}

/// Whether `tx` is of the window of a tool window.
pub(super) fn is_here(s: &State, tx: &Tx) -> bool {
    here(s, tx).is_some()
}

/// Whether one of the windows of the project is in front of the ones of other programs.
fn is_in_front(s: &State) -> bool {
    s.has_focus || s.shell.away.front.is_some()
}

/// The window of the project got the focus of the system, or lost it. Rune says it at once, also of a window that is hidden
/// with the program and gets no frame any more, which `El::on_window_focus` would wait for. The notifications of the system
/// are for a person who is in another program (`super::signals`).
pub(crate) fn main_seen(s: &mut State, has_focus: bool) {
    s.shell.away.main_has_focus = has_focus;
    tell_the_signals(s);
}

fn tell_the_signals(s: &State) {
    let away = &s.shell.away;
    if let Some(project) = &s.project {
        let is_in_front = away.main_has_focus || away.front.is_some();
        project.signals.set_in_front(is_in_front);
    }
}

/// Gives the focus to the element `key` of the tool window `id`, in the window of the system the tool window is in.
pub(crate) fn focus(s: &mut State, id: &str, key: String, tx: &mut Tx) {
    let there = s.shell.places.is_away(id).then(|| id.to_owned());
    if here(s, tx) == there {
        tx.focus(key, false);
        if there.is_none() {
            s.shell.away.has_a_new_focus();
        }
    } else {
        s.shell.away.asked = Some((there.clone(), key));
    }
    // Behind the windows of another program they stay there.
    if !is_in_front(s) {
        return;
    }
    let away = &s.shell.away;
    let window = match &there {
        Some(id) if away.front.as_ref() != Some(id) => {
            away.open.get(id).map(|own| own.handle.key().to_owned())
        }
        None if away.front.is_some() => away.main.clone(),
        _ => None,
    };
    if let Some(window) = window {
        tx.focus_window(window);
    }
}

/// The focus goes to the editors from the window of a tool window.
pub(super) fn to_editors(s: &mut State) {
    s.shell.away.to_editors = true;
}

/// A command of the window that was pressed in the window of a tool window is done by the window of the project, in its
/// next frame. Returns whether this one is.
pub(crate) fn passes_on(s: &mut State, command: &str, context: &ContextKeys, tx: &Tx) -> bool {
    let is_away = is_here(s, tx);
    if is_away {
        let passed = (command.to_owned(), context.clone());
        s.shell.away.passed.push(passed);
    }
    is_away
}

/// A frame of the window of the project: the windows of the tool windows open and close as the places say, and what the
/// others left for this one is done.
pub(crate) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    if s.shell.away.main.is_none() {
        s.shell.away.main = tx.window_key().map(str::to_owned);
    }
    let mut changed = false;
    for (command, context) in std::mem::take(&mut s.shell.away.passed) {
        palettes::run_bound(s, &command, &context, tx);
        changed = true;
    }
    let mut is_wanted = take_asked(s, None, tx);
    if std::mem::take(&mut s.shell.away.to_editors) {
        super::focus_editors(s, tx);
        is_wanted = true;
    }
    changed |= is_wanted;
    let away = &mut s.shell.away;
    if is_wanted {
        away.has_a_new_focus();
    }
    if away.front.is_some() {
        if !is_wanted && away.left.is_none() {
            away.left = Some(tx.focused().map(str::to_owned));
            tx.blur();
        } else if (is_wanted || tx.focused().is_some())
            && let Some(main) = &away.main
        {
            tx.focus_window(main.clone());
        }
    } else if tx.focused().is_some() {
        // It has the focus on something again, though the system did not say that it came to the front.
        away.left = None;
    }
    follow_the_places(s, tx) || changed
}

/// The element that waits for the focus in this window gets it.
fn take_asked(s: &mut State, window: Option<&str>, tx: &mut Tx) -> bool {
    let is_here = |asked: &mut (Option<String>, String)| asked.0.as_deref() == window;
    let asked = s.shell.away.asked.take_if(is_here);
    let is_asked = asked.is_some();
    if let Some((_, key)) = asked {
        tx.focus(key, false);
    }
    is_asked
}

/// The window of the project came to the front, or left it.
pub(crate) fn main_focused(s: &mut State, has_focus: bool, tx: &mut Tx) {
    if !has_focus {
        return;
    }
    s.shell.away.front = None;
    let left = s.shell.away.left.take().flatten();
    if let Some(key) = left
        && tx.focused().is_none()
        && s.shell.away.asked.is_none()
    {
        tx.focus(key, false);
    }
}

/// Opens and closes the windows as the places say.
fn follow_the_places(s: &mut State, tx: &mut Tx) -> bool {
    let wanted: Vec<_> = s.shell.places.away().cloned().collect();
    let is_dark = s.look.dark;
    let away = &mut s.shell.away;
    if wanted.is_empty() && away.open.is_empty() {
        return false;
    }
    let is_gone = |id: &String| wanted.iter().all(|it| it.id != *id);
    let gone: Vec<String> = away.open.keys().filter(|id| is_gone(id)).cloned().collect();
    let mut changed = !gone.is_empty();
    let is_for_gone = |(to, _): &mut (Option<String>, String)| to.as_ref().is_some_and(is_gone);
    away.asked.take_if(is_for_gone);
    for id in gone {
        away.front.take_if(|front| *front == id);
        if let Some(own) = away.open.remove(&id) {
            own.handle.close();
        }
    }
    for shown in wanted {
        if let Some(own) = s.shell.away.open.get_mut(&shown.id) {
            if own.mode != shown.mode {
                own.mode = shown.mode;
                own.handle.set_always_on_top(shown.mode == ViewMode::Float);
            }
            if own.is_dark != is_dark {
                own.is_dark = is_dark;
                own.handle.set_color_scheme(scheme(is_dark));
            }
            continue;
        }
        let is_asked = matches!(&s.shell.away.asked, Some((Some(id), _)) if *id == shown.id);
        let spec = spec(s, &shown.id, shown.mode, shown.bounds, is_dark);
        // One that opens with the project, or is shown without the focus, does not take it from the text.
        let handle = tx.open_shared_window(match is_asked {
            true => spec,
            false => spec.open_inactive(),
        });
        if is_asked {
            tx.focus_window(handle.key());
        }
        let own = Own {
            handle,
            mode: shown.mode,
            is_dark,
            keys: None,
        };
        s.shell.away.open.insert(shown.id, own);
        changed = true;
    }
    changed
}

fn scheme(is_dark: bool) -> ColorScheme {
    match is_dark {
        true => ColorScheme::Dark,
        false => ColorScheme::Light,
    }
}

fn spec(
    s: &mut State,
    id: &str,
    mode: ViewMode,
    bounds: Option<[f32; 4]>,
    is_dark: bool,
) -> SharedWindowSpec<State> {
    let away = &mut s.shell.away;
    away.opened += 1;
    let main = away.main.as_deref().unwrap_or_default();
    let key = format!("{main}/{id}/{}", away.opened);
    let size = bounds.map_or(SIZE, |[_, _, width, height]| (width, height));
    let place = bounds.and_then(native::on_a_display);
    let size = place.map_or(size, |[_, _, width, height]| (width, height));
    let size = (size.0.max(SMALLEST.0), size.1.max(SMALLEST.1));
    let options = WindowOptions::default().always_on_top(mode == ViewMode::Float);
    let spec = SharedWindowSpec::new(key, title(s, id), size, view)
        .min_size(SMALLEST)
        .options(options)
        .color_scheme(scheme(is_dark))
        .poll(own_poll)
        .on_key(own_key)
        .on_ime(tool_windows::ime)
        .on_focus(own_focused)
        .on_placement(placed)
        .on_close_request(closes)
        .on_close(closed)
        .on_open_failed(not_opened);
    let spec = stands_alone(spec);
    match place {
        Some([x, y, _, _]) => spec.logical_position((f64::from(x), f64::from(y))),
        None => spec.centered(),
    }
}

/// The system does not put the window among the tabs of the projects.
#[cfg(target_os = "macos")]
fn stands_alone(spec: SharedWindowSpec<State>) -> SharedWindowSpec<State> {
    let options = rune::MacWindowOptions::default();
    spec.macos_window(options.tabbing_mode(rune::MacTabbingMode::Disallowed))
}

#[cfg(not(target_os = "macos"))]
fn stands_alone(spec: SharedWindowSpec<State>) -> SharedWindowSpec<State> {
    spec
}

/// The name of the tool window with the one of the project, as WebStorm has it.
fn title(s: &State, id: &str) -> String {
    let project = s.project.as_ref();
    let own = project.and_then(|project| {
        let entry = project.registry.find::<ToolWindow>(id)?;
        let key = &entry.value.title_key;
        Some(project.registry.text(entry.plugin.as_str(), key, "en"))
    });
    let own = own.unwrap_or_else(|| id.to_owned());
    match s.projects.title() {
        Some(project) => format!("{own} – {project}"),
        None => own,
    }
}

/// The tool window in its own window: its card as it is in a place, and its menu over it.
fn view(s: &State, cx: &mut Cx<State>) -> El {
    cx.zoom(schemes::zoom(s));
    cx.foreground(s.look.text());
    let root = crate::window::root().fill(s.look.tool_card());
    let Some(id) = s.shell.away.of(cx.window_key()).map(str::to_owned) else {
        return root;
    };
    let content = tool_windows::content(s, cx, &id);
    let focus = Focus::ToolWindow(id);
    let card = col()
        .key(CARD_KEY)
        .grow(1.)
        .min_w(0.)
        .min_h(0.)
        .transition(Transition::none())
        .focusable(true)
        .no_focus_ring()
        .on_focus_within_change(move |s: &mut State, inside: bool, _tx: &mut Tx| {
            if inside {
                s.shell.places.focus_moved(focus.clone());
                s.shell.sync_shown();
            }
        })
        .child(content.transition(Transition::none()).instant_changes());
    let mut root = root
        .child(card)
        .on_any_press(|s: &mut State, button, _at, tx: &mut Tx| {
            if let Some(id) = here(s, tx) {
                with_own_keys(s, &id, |s| palettes::pressed(s, button, tx));
            }
        })
        .on_key_preview(|s: &mut State, event: &KeyEvent, tx: &mut Tx| {
            event.key == Key::Function(6) && keymap(s, event, tx)
        });
    if s.tool_windows.has_menu() {
        root = root.child(
            el().key("tool-window-menus")
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .overlay_target(tool_windows::MENUS),
        );
    }
    root
}

/// `run` with the keys of the window of the tool window `id`.
fn with_own_keys<T>(s: &mut State, id: &str, run: impl FnOnce(&mut State) -> T) -> T {
    let own = s.shell.away.open.get_mut(id);
    let mut keys = own.and_then(|own| own.keys.take());
    let result = palettes::with_keys(s, &mut keys, run);
    if let Some(own) = s.shell.away.open.get_mut(id) {
        own.keys = keys;
    }
    result
}

/// A frame of the window of a tool window.
fn own_poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let Some(id) = here(s, tx) else {
        return false;
    };
    let late = with_own_keys(s, &id, |s| palettes::late_chord(s, now, tx));
    let asked = take_asked(s, Some(&id), tx);
    tool_windows::poll_away(s, &id, tx) || late || asked
}

fn keymap(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(id) = here(s, tx) else {
        return false;
    };
    with_own_keys(s, &id, |s| palettes::on_key(s, event, tx))
}

/// A key the focused element did not take. Cmd+W that the keymap binds to nothing here closes the window, as in every
/// program of the system.
fn own_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if keymap(s, event, tx) || super::on_key(s, event, tx) {
        return true;
    }
    let is_close = event.key == Key::Command('w') && !event.mods.shift && !event.mods.alt;
    if is_close {
        // The window closes with its tool window, in the next frame of the project.
        closes(s, tx);
    }
    is_close
}

fn own_focused(s: &mut State, has_focus: bool, tx: &mut Tx) {
    let Some(id) = here(s, tx) else {
        return;
    };
    if !has_focus {
        s.shell.away.front.take_if(|front| *front == id);
        tell_the_signals(s);
        return;
    }
    s.shell.places.focus_moved(Focus::ToolWindow(id.clone()));
    s.shell.sync_shown();
    if tx.focused().is_none() && s.shell.away.asked.is_none() {
        tx.focus(tool_windows::content_key(&id), false);
    }
    s.shell.away.front = Some(id);
    tell_the_signals(s);
}

fn placed(s: &mut State, placement: WindowPlacement, tx: &mut Tx) -> bool {
    if let (Some(id), Some(bounds)) = (here(s, tx), native::stands_at(&placement)) {
        s.shell.places.moved_away_to(&id, bounds);
    }
    false
}

/// The person closes the window: its tool window is hidden. The end of the program closes it without asking, and the next
/// run opens it again.
fn closes(s: &mut State, tx: &mut Tx) -> CloseResponse {
    if let Some(id) = here(s, tx) {
        let focus = s.shell.places.hide(&id);
        s.shell.sync_shown();
        super::move_focus(s, focus, tx);
    }
    CloseResponse::Close
}

fn closed(s: &mut State, tx: &mut Tx) {
    if let Some(id) = here(s, tx) {
        s.shell.away.open.remove(&id);
        s.shell.away.front.take_if(|front| *front == id);
    }
}

fn not_opened(s: &mut State, why: &str, tx: &mut Tx) {
    let Some(id) = here(s, tx) else {
        return;
    };
    s.shell.away.open.remove(&id);
    set_mode(s, &id, ViewMode::Pinned, tx);
    if let Some(project) = &s.project {
        project.messages.command_failed(ApiError {
            code: "ui.window-not-opened".into(),
            place: format!("tool window {id}"),
            message: why.to_owned(),
            expected: "a window of the system for the tool window".into(),
            fix: "choose View Mode in the menu of the tool window again".into(),
            source: None,
        });
    }
}

/// The window of the project closes, and these with it.
pub(crate) fn end(s: &mut State) {
    for own in std::mem::take(&mut s.shell.away.open).into_values() {
        own.handle.close();
    }
}

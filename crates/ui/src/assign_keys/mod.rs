//! The window where a person gives a command its keys (U15, UI-130, UI-131, docs/decisions/0191): the keys it has, a field
//! that hears the new ones, whom they are taken from — before anything is written —, and the way back to the keys of the
//! default keymap. It opens from the page Keymap of the settings and from Find Action; the keys go into the keymap file of
//! the person, and the rest of the file stays as it is.

mod stroke;
#[cfg(test)]
mod tests;
mod view;

use async_channel::{Receiver, Sender};
use rune::{El, PhysicalInput, PhysicalKeyCode, TextEdit, Tx};
use rust_i18n::t;
use webcyclone_core::{
    Call, Keymap, Keys, Keystroke, Source, Trial, api::commands::Command, api::errors::ApiError,
};

use crate::{
    palettes::{
        double_tap::{Input, Modifier, Recognizer},
        keys::click,
    },
    window::{Scene, State},
};

/// The window, for the tests and the screen reader.
pub const WINDOW_ID: &str = "assign-keys";
/// Its heading.
pub const TITLE_ID: &str = "assign-keys-title";
/// The command the keys are for.
pub const COMMAND_ID: &str = "assign-keys-command";
/// The field that hears the new keys.
pub const FIELD_ID: &str = "assign-keys-field";
/// The box that lets a second keystroke follow the first one.
pub const SECOND_ID: &str = "assign-keys-second";
/// The field with the abbreviations of the command (UI-133).
pub const ABBREVIATION_ID: &str = "assign-keys-abbreviation";
/// The box that takes the keys away from the commands that have them.
pub const TAKE_ID: &str = "assign-keys-take";
/// What the person has to know of the new keys.
pub const WARNINGS_ID: &str = "assign-keys-warnings";
pub const ASSIGN_ID: &str = "assign-keys-assign";
pub const CANCEL_ID: &str = "assign-keys-cancel";
/// The button that gives the command the keys of the default keymap back.
pub const RESET_ID: &str = "assign-keys-reset";

/// The button that takes the keys number `index` away from the command.
pub fn remove_key(index: usize) -> String {
    format!("assign-keys-remove-{index}")
}

/// The window, open or not, and what the tasks that write the file have to say.
pub struct AssignKeys {
    /// In a box: the states of the windows are in one value, which the tests keep on the stack.
    open: Option<Box<Open>>,
    answers: (Sender<Answer>, Receiver<Answer>),
}

impl Default for AssignKeys {
    fn default() -> Self {
        Self {
            open: None,
            answers: async_channel::unbounded(),
        }
    }
}

/// What came of a change of the file.
struct Answer {
    result: Result<(), ApiError>,
    /// The window is done when the change is.
    closes: bool,
}

struct Open {
    command: String,
    title: String,
    /// The keys that run the command now.
    bound: Vec<(Keys, Source)>,
    /// The keymap file says something of the command.
    is_changed: bool,
    /// The abbreviations of the command (UI-133), as they are and as they are typed.
    abbreviation: String,
    typed: TextEdit,
    /// The keystrokes that were pressed: one, or two.
    pressed: Vec<Keystroke>,
    /// A second keystroke may follow.
    has_second: bool,
    /// The new keys.
    keys: Option<Keys>,
    /// What they would do.
    trial: Trial,
    /// They are taken away from the commands that have them.
    takes: bool,
    taps: Recognizer,
    /// Why the last change of the file did not work.
    error: Option<String>,
    /// A change is being written: nothing else begins.
    is_writing: bool,
    /// The person closed it.
    is_left: bool,
    /// What had the focus: it gets it back.
    return_to: Option<String>,
}

impl AssignKeys {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The new keys as the file writes them, for the tests.
    pub fn keys(&self) -> Option<String> {
        self.open.as_ref()?.keys.as_ref().map(ToString::to_string)
    }
}

impl Open {
    fn of(command: &str, title: String, return_to: Option<String>) -> Self {
        Self {
            command: command.to_owned(),
            title,
            bound: Vec::new(),
            is_changed: false,
            abbreviation: String::new(),
            typed: TextEdit::new(""),
            pressed: Vec::new(),
            has_second: false,
            keys: None,
            trial: Trial::default(),
            takes: true,
            taps: Recognizer::default(),
            error: None,
            is_writing: false,
            is_left: false,
            return_to,
        }
    }

    /// The keys and the file as they are now.
    fn follow(&mut self, keymap: &Keymap, is_changed: bool) {
        let bindings = keymap.bindings().iter().rev();
        let of_it = bindings.filter(|binding| binding.command == self.command);
        self.bound.clear();
        for binding in of_it {
            if !self.bound.iter().any(|(keys, _)| *keys == binding.keys) {
                self.bound
                    .push((binding.keys.clone(), binding.source.clone()));
            }
        }
        self.is_changed = is_changed;
    }

    /// Whether the new keys can be given to the command.
    fn can_assign(&self) -> bool {
        self.keys.is_some() && !self.trial.is_bound && !self.is_writing
    }

    /// Whether there are other abbreviations to keep.
    fn is_called_otherwise(&self) -> bool {
        self.typed.text.trim() != self.abbreviation
    }

    /// Whether the main button has something to do: new keys that nobody has yet, or new abbreviations alone.
    fn can_finish(&self) -> bool {
        let is_without_keys = self.keys.is_none() && !self.is_writing;
        self.can_assign() || (is_without_keys && self.is_called_otherwise())
    }

    fn forget(&mut self) {
        self.pressed.clear();
        self.keys = None;
        self.trial = Trial::default();
        self.error = None;
    }
}

/// Opens the window for a command over whatever is open; the focus is in the field.
pub fn open(s: &mut State, command: &str, return_to: Option<String>, tx: &mut Tx) {
    let Some(project) = &s.project else { return };
    let commands = project.registry.all::<Command>().into_iter();
    let mut commands = commands.filter(|entry| entry.value.id == command);
    let Some(entry) = commands.next() else {
        return;
    };
    let title = project
        .registry
        .text(entry.plugin.as_str(), &entry.value.title_key, "en");
    let mut open = Open::of(command, title, return_to);
    open.follow(&project.keymap.keymap(), project.keymap.is_changed(command));
    open.abbreviation = crate::abbreviations::of(&project.settings, command);
    open.typed = TextEdit::new(open.abbreviation.as_str());
    s.assign_keys.open = Some(Box::new(open));
    tx.focus(FIELD_ID, false);
    tx.animated();
}

/// The person closes the window without the new keys.
fn leave(s: &mut State) {
    if let Some(open) = &mut s.assign_keys.open {
        open.is_left = true;
    }
}

fn close(s: &mut State, tx: &mut Tx) {
    let closed = s.assign_keys.open.take();
    if let Some(key) = closed.and_then(|closed| closed.return_to) {
        tx.return_focus(key, false);
    }
    tx.animated();
}

/// A key in the field, before anything else hears it: also the keys the keymap binds and the ones of the menus. Return,
/// Escape, Tab and Backspace alone are of the window: they can be bound in the file.
fn pressed(s: &mut State, input: &PhysicalInput, tx: &mut Tx) -> bool {
    let interval = crate::palettes::double_tap_in_seconds(s);
    let Some(open) = &mut s.assign_keys.open else {
        return false;
    };
    let now = tx.clock();
    match input {
        PhysicalInput::FocusLost => {
            open.taps = Recognizer::default();
            false
        }
        PhysicalInput::Modifiers(mods) => {
            if let Some(modifier) = open.taps.feed(Input::Modifiers(*mods), now, interval) {
                tapped_twice(s, modifier);
            }
            false
        }
        PhysicalInput::Key {
            key,
            mods,
            pressed: is_pressed,
            repeat,
            ..
        } => {
            let keystroke = stroke::of(*key, *mods, tx.key_base());
            let Some(keystroke) = keystroke else {
                // A modifier goes down or up.
                if let Some(modifier) = open.taps.feed(Input::Modifiers(*mods), now, interval) {
                    tapped_twice(s, modifier);
                }
                return true;
            };
            if !is_pressed || *repeat {
                return true;
            }
            open.taps.feed(Input::Other, now, interval);
            let is_plain = keystroke.modifiers == webcyclone_core::Modifiers::default();
            match key {
                PhysicalKeyCode::Escape if is_plain => return false,
                PhysicalKeyCode::Tab if !mods.ctrl && !mods.alt && !mods.cmd && !mods.logo => {
                    return false;
                }
                PhysicalKeyCode::Enter | PhysicalKeyCode::NumpadEnter if is_plain => {
                    finish(s, tx);
                }
                PhysicalKeyCode::Backspace if is_plain => open.forget(),
                _ => typed(s, keystroke),
            }
            true
        }
    }
}

/// A keystroke: the second one goes after the first one when the person asked for two, else it begins the keys anew.
fn typed(s: &mut State, keystroke: Keystroke) {
    let Some(open) = &mut s.assign_keys.open else {
        return;
    };
    let most = if open.has_second { 2 } else { 1 };
    if open.pressed.len() >= most {
        open.pressed.clear();
    }
    open.pressed.push(keystroke);
    let written: Vec<String> = open.pressed.iter().map(ToString::to_string).collect();
    try_keys(s, &written.join(" "));
}

/// A click in the field with a modifier held (UI-132); one without only gives it the focus.
fn clicked(s: &mut State, tx: &mut Tx) {
    let did = click(tx.press_clicks(), tx.mods());
    let with_a_modifier = |did: &Keystroke| did.modifiers != webcyclone_core::Modifiers::default();
    if let Some(did) = did.filter(with_a_modifier) {
        of_the_mouse(s, did);
    }
}

/// What the mouse does stands alone, also when the person asked for two keystrokes.
fn of_the_mouse(s: &mut State, did: Keystroke) {
    if let Some(open) = &mut s.assign_keys.open {
        open.pressed.clear();
    }
    try_keys(s, &did.to_string());
}

/// A modifier pressed twice, such as Shift Shift, is keys of its own.
fn tapped_twice(s: &mut State, modifier: Modifier) {
    if let Some(open) = &mut s.assign_keys.open {
        open.pressed.clear();
    }
    let name = match modifier {
        Modifier::Shift => "shift",
        Modifier::Ctrl => "ctrl",
        Modifier::Alt => "alt",
        Modifier::Cmd => "cmd",
    };
    try_keys(s, &format!("{name} {name}"));
}

/// Looks what the keys would do.
fn try_keys(s: &mut State, written: &str) {
    let (Some(open), Some(project)) = (&mut s.assign_keys.open, &s.project) else {
        return;
    };
    open.error = None;
    match Keys::parse(written) {
        Ok(keys) => {
            let keys = project.keymap.keymap().as_bound(&keys);
            open.trial = project.keymap.trial(&open.command, &keys);
            open.keys = Some(keys);
        }
        Err(error) => {
            open.forget();
            open.error = Some(error.at(written).message);
        }
    }
}

fn turn_second(s: &mut State) {
    if let Some(open) = &mut s.assign_keys.open {
        open.has_second = !open.has_second;
        // One of two keystrokes is no keys of the person's choice any more.
        if !open.has_second && open.pressed.len() > 1 {
            open.forget();
        }
    }
}

fn turn_takes(s: &mut State) {
    if let Some(open) = &mut s.assign_keys.open {
        open.takes = !open.takes || open.trial.must_take;
    }
}

/// Gives the command the new keys; the window closes when they are written.
fn assign(s: &mut State, _tx: &mut Tx) {
    let (Some(open), Some(project)) = (&s.assign_keys.open, &s.project) else {
        return;
    };
    let Some(keys) = open.keys.as_ref().filter(|_| open.can_assign()) else {
        return;
    };
    let mut from: Vec<(String, Keys)> = Vec::new();
    if open.takes || open.trial.must_take {
        for other in &open.trial.loses {
            let taken = (other.command.clone(), other.keys.clone());
            if !from.contains(&taken) {
                from.push(taken);
            }
        }
    }
    let call = project.keymap.assign_written(&open.command, keys, &from);
    write(s, call, true);
}

/// The main button and Return: the abbreviations are kept, the new keys are written.
fn finish(s: &mut State, tx: &mut Tx) {
    let Some(open) = s.assign_keys.open.as_mut().filter(|it| it.can_finish()) else {
        return;
    };
    if open.is_called_otherwise() {
        open.abbreviation = open.typed.text.trim().to_owned();
        let (command, words) = (open.command.clone(), open.abbreviation.clone());
        crate::abbreviations::give(s, &command, &words);
    }
    match s.assign_keys.open.as_deref().is_some_and(Open::can_assign) {
        true => assign(s, tx),
        false => leave(s),
    }
}

/// Takes the keys number `index` away from the command.
fn remove(s: &mut State, index: usize) {
    let (Some(open), Some(project)) = (&s.assign_keys.open, &s.project) else {
        return;
    };
    let Some((keys, _)) = open.bound.get(index).filter(|_| !open.is_writing) else {
        return;
    };
    let call = project.keymap.unbind_written(&open.command, keys);
    write(s, call, false);
}

/// Gives the command the keys of the default keymap and of the plugins back.
fn reset(s: &mut State) {
    let (Some(open), Some(project)) = (&s.assign_keys.open, &s.project) else {
        return;
    };
    if open.is_changed && !open.is_writing {
        let call = project.keymap.reset_written(&open.command);
        write(s, call, false);
    }
}

fn write(s: &mut State, call: Result<Call<String>, ApiError>, closes: bool) {
    let (Some(open), Some(project)) = (&mut s.assign_keys.open, &s.project) else {
        return;
    };
    open.error = None;
    open.is_writing = true;
    let (answers, bell) = (s.assign_keys.answers.0.clone(), s.bell.clone());
    project.runtime.spawn(Box::pin(async move {
        let result = match call {
            Ok(call) => call.await.map(|_| ()),
            Err(error) => Err(error),
        };
        if answers.send(Answer { result, closes }).await.is_ok() {
            bell.ring();
        }
    }));
}

/// What was written, and the keymap as it is now.
pub fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let mut changed = false;
    if s.assign_keys.open.as_ref().is_some_and(|open| open.is_left) {
        close(s, tx);
        changed = true;
    }
    while let Ok(answer) = s.assign_keys.answers.1.try_recv() {
        changed = true;
        let Some(open) = &mut s.assign_keys.open else {
            continue;
        };
        open.is_writing = false;
        match answer.result {
            Ok(()) if answer.closes => close(s, tx),
            Ok(()) => tx.focus(FIELD_ID, false),
            Err(error) => {
                let (reason, fix) = (error.message, error.fix);
                let says = t!("assign_keys.not_written", reason = reason, fix = fix);
                open.error = Some(says.into_owned());
            }
        }
    }
    let (Some(open), Some(project)) = (&mut s.assign_keys.open, &s.project) else {
        return changed;
    };
    let before = (open.bound.clone(), open.is_changed);
    let is_changed = project.keymap.is_changed(&open.command);
    open.follow(&project.keymap.keymap(), is_changed);
    if before != (open.bound.clone(), open.is_changed) {
        changed = true;
        // Somebody may have the new keys now, or nobody any more.
        if let Some(keys) = &open.keys {
            open.trial = project.keymap.trial(&open.command, keys);
        }
    }
    changed
}

/// The window over all the others while it is open.
pub fn overlay(s: &State) -> Option<El> {
    let open = s.assign_keys.open.as_ref()?;
    Some(view::layer(s, open))
}

/// The scenes: the keys of a command, new keys that others have.
pub const SCENES: &[Scene] = &[
    ("u15-assign-keys", |s| {
        s.assign_keys.open = scene(s, None).map(Box::new);
    }),
    ("u15-assign-keys-taken", |s| {
        s.assign_keys.open = scene(s, Some("cmd-d")).map(Box::new);
    }),
    ("u15-assign-keys-taken-dark", |s| {
        s.assign_keys.open = scene(s, Some("cmd-d")).map(Box::new);
        crate::window::set_dark(s, true);
    }),
];

fn scene(s: &State, keys: Option<&str>) -> Option<Open> {
    let binding = |command: &str, written: &str| webcyclone_core::Binding {
        command: command.to_owned(),
        keys: Keys::parse(written).expect("keys"),
        context: None,
        when: None,
        source: Source::Default,
    };
    let mut open = Open::of(
        "ui.find-action",
        rust_i18n::t!("commands.find_action").into_owned(),
        None,
    );
    if let Some(project) = &s.project {
        open.follow(&project.keymap.keymap(), false);
    }
    open.keys = keys.map(|written| Keys::parse(written).expect("keys"));
    if let Some(written) = keys {
        open.trial.loses = vec![binding("editor.duplicate", written)];
    }
    Some(open)
}

//! The keys of the keymap of the core in the window on Rune (UI-1, NAV-6; docs/decisions/0009, 0026, 0159).
//!
//! The keymap of the core says which keys run which command and when (`Binding::when`: the context of the binding and
//! the condition of its command). Here a key event of Rune is matched against the bindings in force: a keystroke of
//! the core is a [`Chord`] of Rune, which knows the layouts and platforms (Command on macOS, Control elsewhere); the
//! binding with the highest priority — the last one — wins, as in `main`; a chord waits for its next keystroke while
//! a longer binding that works where the focus is could go on, unless the shorter one has the higher priority; a
//! double tap of a modifier is recognized from the modifiers Rune reports ([`super::double_tap`]).
//!
//! The context is where the focus is: the key contexts that the elements on its path set with `El::key_context` and
//! `El::key_context_kv` (the names of `crate::key_contexts`), which Rune resolves (`Tx::active_key_context`), and the
//! key of the main window, which every place of the window of a project has.

use std::sync::Arc;

use rune::{Chord, KeyEvent, Mods, PointerButton, Tx};
use webcyclone_core::{Condition, ContextKeys, Keymap, Keys, Keystroke, Modifiers};

use super::double_tap::{Input, Modifier, Recognizer};
use crate::key_contexts;

/// How long a started chord waits for its next keystroke, in seconds of the clock of the window; then the shorter
/// binding runs, if there is one. GPUI waited as long.
pub const CHORD_WAITS: f64 = 1.0;

/// Where a tool window puts the id of its selected node or list item, as `main` did: not a key of a condition (the
/// name has a `:`, which no condition can write), but `ContextKeys::element` for a command with the parameter
/// `element` (`menus.wit`).
pub const ELEMENT: &str = "webcyclone:element";

/// The bindings of a keymap as the window matches them, and the chord that is being typed.
pub struct Bindings {
    keymap: Arc<Keymap>,
    bound: Vec<Bound>,
    pending: Option<Pending>,
    recognizer: Recognizer,
}

/// A binding that the window can match.
struct Bound {
    command: String,
    when: Option<Condition>,
    keys: Pressed,
}

enum Pressed {
    Chords(Vec<Chord>),
    Twice(Modifier),
    /// A click with modifiers or a side button (U46).
    Mouse(Keystroke),
}

/// A chord whose first keystrokes were typed.
struct Pending {
    typed: usize,
    /// The bindings that may still match, by their index.
    candidates: Vec<usize>,
    /// The binding of the keystrokes so far, if there is one: it runs when the chord does not go on.
    shorter: Option<usize>,
    /// Where the focus was at the first keystroke.
    context: ContextKeys,
    /// When the chord stops waiting.
    until: f64,
}

/// What a key did.
#[derive(Debug, Default, PartialEq)]
pub struct Matched {
    /// The key is taken: nothing else hears of it.
    pub taken: bool,
    /// The commands to run, in their order, with the context they run in.
    pub run: Vec<(String, ContextKeys)>,
}

impl Bindings {
    pub fn new(keymap: Arc<Keymap>) -> Self {
        let bound = keymap.bindings().iter().filter_map(|binding| {
            let keys = pressed(&binding.keys)?;
            Some(Bound {
                command: binding.command.clone(),
                when: binding.when.clone(),
                keys,
            })
        });
        Self {
            bound: bound.collect(),
            keymap,
            pending: None,
            recognizer: Recognizer::default(),
        }
    }

    /// The keymap the bindings are of.
    pub fn keymap(&self) -> &Arc<Keymap> {
        &self.keymap
    }

    /// The bindings of another keymap; a chord that was being typed is forgotten.
    pub fn replace(&mut self, keymap: Arc<Keymap>) {
        let recognizer = std::mem::take(&mut self.recognizer);
        *self = Self::new(keymap);
        self.recognizer = recognizer;
    }

    /// Whether a chord waits for its next keystroke.
    pub fn is_waiting(&self) -> bool {
        self.pending.is_some()
    }

    /// When the chord that waits stops waiting.
    pub fn waits_until(&self) -> Option<f64> {
        self.pending.as_ref().map(|pending| pending.until)
    }

    /// A key went down where the focus is (`context`), at `now` on the clock of the window. `interval` is the setting
    /// of the double tap, in seconds.
    pub fn press(
        &mut self,
        event: &KeyEvent,
        tx: &Tx,
        context: &ContextKeys,
        now: f64,
        interval: f64,
    ) -> Matched {
        if let rune::Key::Modifier { .. } = event.key {
            let tapped = self
                .recognizer
                .feed(Input::Modifiers(event.mods), now, interval);
            let run = tapped.and_then(|modifier| self.twice(modifier, context));
            return Matched {
                taken: run.is_some(),
                run: run.into_iter().collect(),
            };
        }
        self.recognizer.feed(Input::Other, now, interval);
        let mut matched = Matched::default();
        if let Some(pending) = self.pending.take() {
            let candidates = pending.candidates.clone();
            match self.step(&candidates, pending.typed, event, tx, &pending.context) {
                Step::Run(index) => {
                    matched.taken = true;
                    matched.run.push(self.command(index, &pending.context));
                    return matched;
                }
                Step::Wait { shorter, longer } => {
                    matched.taken = true;
                    self.pending = Some(Pending {
                        typed: pending.typed + 1,
                        candidates: longer,
                        shorter,
                        context: pending.context,
                        until: now + CHORD_WAITS,
                    });
                    return matched;
                }
                // The chord does not go on: what its start was bound to runs, and the key is a key of its own.
                Step::Nothing => {
                    if let Some(index) = pending.shorter {
                        matched.run.push(self.command(index, &pending.context));
                    }
                }
            }
        }
        let all: Vec<usize> = (0..self.bound.len()).collect();
        match self.step(&all, 0, event, tx, context) {
            Step::Run(index) => {
                matched.taken = true;
                matched.run.push(self.command(index, context));
            }
            Step::Wait { shorter, longer } => {
                matched.taken = true;
                self.pending = Some(Pending {
                    typed: 1,
                    candidates: longer,
                    shorter,
                    context: context.clone(),
                    until: now + CHORD_WAITS,
                });
            }
            Step::Nothing => {}
        }
        matched
    }

    /// The modifier that is held after a tap of it ([`Recognizer::key_of_the_pair`]).
    pub fn modifier_of_the_pair(&mut self, interval: f64) -> Option<Modifier> {
        self.recognizer.key_of_the_pair(interval)
    }

    /// Something else than a key came between two taps of a modifier.
    pub fn interrupt(&mut self, now: f64, interval: f64) {
        self.recognizer.feed(Input::Other, now, interval);
    }

    /// The chord that waits has waited long enough: what its start is bound to runs.
    pub fn time_passed(&mut self, now: f64) -> Option<(String, ContextKeys)> {
        let pending = self.pending.take_if(|pending| now >= pending.until)?;
        let index = pending.shorter?;
        Some(self.command(index, &pending.context))
    }

    /// The command of what the mouse did, with the highest priority of the ones that work where it did it.
    pub fn of_the_mouse(&self, did: &Keystroke, context: &ContextKeys) -> Option<&str> {
        let found = self.bound.iter().rev().find(|bound| {
            matches!(&bound.keys, Pressed::Mouse(bound) if bound == did) && holds(bound, context)
        })?;
        Some(&found.command)
    }

    fn command(&self, index: usize, context: &ContextKeys) -> (String, ContextKeys) {
        (self.bound[index].command.clone(), context.clone())
    }

    /// The binding of a double tap of `modifier` with the highest priority that works where the focus is.
    fn twice(&self, modifier: Modifier, context: &ContextKeys) -> Option<(String, ContextKeys)> {
        let found = self.bound.iter().rev().find(|bound| {
            matches!(bound.keys, Pressed::Twice(tapped) if tapped == modifier)
                && holds(bound, context)
        })?;
        Some((found.command.clone(), context.clone()))
    }

    /// What the keystroke number `typed` of the candidates does.
    fn step(
        &self,
        candidates: &[usize],
        typed: usize,
        event: &KeyEvent,
        tx: &Tx,
        context: &ContextKeys,
    ) -> Step {
        let mut exact = None;
        let mut longer = Vec::new();
        for &index in candidates {
            let bound = &self.bound[index];
            let Pressed::Chords(chords) = &bound.keys else {
                continue;
            };
            let Some(chord) = chords.get(typed) else {
                continue;
            };
            if !chord.matches_tx(event, tx) || !holds(bound, context) {
                continue;
            }
            match chords.len() == typed + 1 {
                // The one with the highest priority is the last one.
                true => exact = Some(index),
                false => longer.push(index),
            }
        }
        match (exact, longer.last()) {
            (None, None) => Step::Nothing,
            // A binding of the start that comes after the longer ones is stronger: it does not wait for them.
            (Some(exact), Some(&last)) if exact > last => Step::Run(exact),
            (Some(exact), None) => Step::Run(exact),
            (shorter, Some(_)) => Step::Wait { shorter, longer },
        }
    }
}

enum Step {
    Run(usize),
    Wait {
        shorter: Option<usize>,
        longer: Vec<usize>,
    },
    Nothing,
}

fn holds(bound: &Bound, context: &ContextKeys) -> bool {
    bound.when.as_ref().is_none_or(|when| when.holds(context))
}

/// How the window recognizes keys of the core: chords of Rune, or a double tap. `None` for keys that no key event of
/// Rune can be, such as the key `fn` held with others.
fn pressed(keys: &Keys) -> Option<Pressed> {
    if let Some(modifier) = Modifier::of(keys) {
        return Some(Pressed::Twice(modifier));
    }
    if let [did] = keys.keystrokes()
        && did.is_of_the_mouse()
    {
        return Some(Pressed::Mouse(did.clone()));
    }
    let chords = keys.keystrokes().iter().map(chord);
    Some(Pressed::Chords(chords.collect::<Option<Vec<_>>>()?))
}

/// What the first button of the mouse did, `clicks` times in a row with these modifiers held; `None`: more often than a
/// keymap can say.
pub fn click(clicks: u32, mods: Mods) -> Option<Keystroke> {
    let key = match clicks {
        1 => "click",
        2 => "doubleclick",
        3 => "tripleclick",
        _ => return None,
    };
    Some(Keystroke {
        modifiers: modifiers(mods),
        key: key.to_owned(),
    })
}

/// Counts the clicks in a row with Shift held: Rune says of each of them in a text that it is the first one.
#[derive(Default)]
pub(crate) struct Clicks {
    count: u32,
    /// When and where the last one was, and what was held.
    last: Option<(f64, (f32, f32), Mods)>,
}

impl Clicks {
    /// How many this one is, which Rune takes for the one number `said`; `interval` is the longest pause between two.
    pub(crate) fn count(
        &mut self,
        said: u32,
        (x, y): (f32, f32),
        mods: Mods,
        now: f64,
        interval: f64,
    ) -> u32 {
        if !mods.shift {
            self.last = None;
            return said;
        }
        let goes_on = self.last.is_some_and(|(then, (old_x, old_y), held)| {
            let is_near = (x - old_x).abs() <= NEAR && (y - old_y).abs() <= NEAR;
            held == mods && now - then <= interval && is_near
        });
        self.count = if goes_on { self.count + 1 } else { 1 };
        self.last = Some((now, (x, y), mods));
        self.count
    }
}

/// How far the pointer may go between two clicks in a row.
const NEAR: f32 = 4.;

/// A press of a button at the side of the mouse; `None`: another button.
pub fn side_button(button: PointerButton, mods: Mods) -> Option<Keystroke> {
    let key = match button {
        PointerButton::Back => "button4",
        PointerButton::Forward => "button5",
        _ => return None,
    };
    Some(Keystroke {
        modifiers: modifiers(mods),
        key: key.to_owned(),
    })
}

/// The modifiers as the keymap names them; Rune reports Command on macOS as `cmd`, and Control elsewhere too.
pub fn modifiers(mods: Mods) -> Modifiers {
    Modifiers {
        function: false,
        ctrl: mods.ctrl,
        alt: mods.alt,
        cmd: match cfg!(target_os = "macos") {
            true => mods.cmd || mods.logo,
            false => mods.logo,
        },
        shift: mods.shift,
    }
}

/// How a person reads what the mouse does: `⌘Click`.
fn mouse_label(did: &Keystroke) -> String {
    let title = match did.key.as_str() {
        "click" => rust_i18n::t!("mouse.click"),
        "doubleclick" => rust_i18n::t!("mouse.double_click"),
        "tripleclick" => rust_i18n::t!("mouse.triple_click"),
        "button4" => rust_i18n::t!("mouse.button_4"),
        _ => rust_i18n::t!("mouse.button_5"),
    };
    // The modifiers as beside any other key, which is one letter long.
    let with_a_letter = chord(&Keystroke {
        key: "a".to_owned(),
        ..did.clone()
    });
    let held = with_a_letter.map(|chord| chord.label()).unwrap_or_default();
    format!("{}{title}", held.strip_suffix('A').unwrap_or_default())
}

/// The chord of Rune of a keystroke of the core: the same modifiers (`cmd` of the core is Command on macOS and Super
/// elsewhere, Rune's `super`) and the same key.
pub fn chord(keystroke: &Keystroke) -> Option<Chord> {
    let modifiers = keystroke.modifiers;
    if modifiers.function {
        return None;
    }
    let mut written = String::new();
    for (held, name) in [
        (modifiers.ctrl, "ctrl"),
        (modifiers.alt, "alt"),
        (modifiers.shift, "shift"),
        (modifiers.cmd, "super"),
    ] {
        if held {
            written.push_str(name);
            written.push('+');
        }
    }
    written.push_str(match keystroke.key.as_str() {
        "back" => "browserback",
        "forward" => "browserforward",
        "menu" => "contextmenu",
        key => key,
    });
    Chord::parse(&written).ok()
}

/// The keys of the place with the focus, as the conditions of commands and bindings read them: the key contexts of
/// the elements around the focus and the main window.
pub fn context_keys(tx: &Tx) -> ContextKeys {
    of_context(&tx.active_key_context())
}

/// The keys of a resolved key context of Rune, in the main window.
pub fn of_context(context: &rune::KeyContext) -> ContextKeys {
    let mut keys = ContextKeys::new();
    keys.add(key_contexts::MAIN_WINDOW);
    add_context(&mut keys, context);
    keys
}

/// Adds the keys of a resolved key context of Rune to `keys`.
pub fn add_context(keys: &mut ContextKeys, context: &rune::KeyContext) {
    for tag in context.tags() {
        keys.add(tag);
    }
    for (key, value) in context.values() {
        match key.as_str() {
            ELEMENT => keys.set_element(value.as_str()),
            key => keys.set(key, value.as_str()),
        }
    }
}

/// The label of keys as a person reads them on this platform: `⇧⌘A`, `⌃K ⌃S`, `⇧ ⇧`.
pub fn label(keys: &Keys) -> String {
    if let Some(modifier) = Modifier::of(keys) {
        let glyph = match modifier {
            Modifier::Shift => "⇧",
            Modifier::Ctrl => "⌃",
            Modifier::Alt => "⌥",
            Modifier::Cmd => "⌘",
        };
        return format!("{glyph} {glyph}");
    }
    let strokes = keys
        .keystrokes()
        .iter()
        .map(|keystroke| match chord(keystroke) {
            _ if keystroke.is_of_the_mouse() => mouse_label(keystroke),
            Some(chord) => chord.label(),
            None => keystroke.to_string(),
        });
    strokes.collect::<Vec<_>>().join(" ")
}

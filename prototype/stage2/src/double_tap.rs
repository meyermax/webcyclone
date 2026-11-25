//! Probe A (NAV-6): two presses of one modifier in a row, such as Shift Shift.
//!
//! [`Recognizer`] is the logic without GPUI. [`init`] feeds it with the input of every window and turns
//! a double tap into one keystroke with a key no keyboard has ([`key`]), so everything after that is
//! the ordinary keymap of GPUI: contexts, priorities, actions.
//!
//! GPUI 0.3.14 makes a keystroke `shift` of a lone Shift itself and could bind `shift shift` as a chord.
//! Its notion of a lone Shift is too wide, the tests of the module `native` show how.

use std::time::{Duration, Instant};

use gpui_kit::{
    AnyElement, App, Capslock, Context, Empty, Global, InputEvent as _, InteractiveElement as _,
    IntoElement, KeyDownEvent, Keystroke, Modifiers, ModifiersChangedEvent, MouseDownEvent,
    MouseUpEvent, ParentElement as _, Render, ScrollEvent, Styled as _, Subscription, WeakEntity,
    Window,
    base::{Root, RootPlugin},
    canvas, div,
};
/// How long the whole double tap may take: from the first press to the second release.
pub const INTERVAL: Duration = Duration::from_millis(500);

/// A modifier that can be tapped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modifier {
    Shift,
    Ctrl,
    Alt,
    Cmd,
}

impl Modifier {
    pub const ALL: [Self; 4] = [Self::Shift, Self::Ctrl, Self::Alt, Self::Cmd];

    /// The modifier if it is the only one.
    fn only(modifiers: Modifiers) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|modifier| modifiers == modifier.modifiers())
    }

    fn modifiers(self) -> Modifiers {
        match self {
            Self::Shift => Modifiers::shift(),
            Self::Ctrl => Modifiers::control(),
            Self::Alt => Modifiers::alt(),
            Self::Cmd => Modifiers::command(),
        }
    }
}

/// The name of the key of the keystroke that stands for a double tap. GPUI takes any name in a binding,
/// and a name without a dash is read back as it is.
pub fn key(modifier: Modifier) -> &'static str {
    match modifier {
        Modifier::Shift => "doubleshift",
        Modifier::Ctrl => "doublectrl",
        Modifier::Alt => "doublealt",
        Modifier::Cmd => "doublecmd",
    }
}

/// What to bind in GPUI for the keys of a keymap file: `shift shift` is a double tap.
pub fn gpui_keys(keys: &str) -> &str {
    match keys {
        "shift shift" => key(Modifier::Shift),
        "ctrl ctrl" => key(Modifier::Ctrl),
        "alt alt" => key(Modifier::Alt),
        "cmd cmd" => key(Modifier::Cmd),
        keys => keys,
    }
}

/// What the recognizer has to know about.
#[derive(Clone, Copy, Debug)]
pub enum Input {
    /// The modifiers that are held now.
    Modifiers(Modifiers, Capslock),
    /// Anything else the user does: a key, a button of the mouse, the wheel, another window.
    Other,
}

/// Two presses and releases of one modifier within an interval, with nothing else in between.
#[derive(Debug)]
pub struct Recognizer {
    interval: Duration,
    state: State,
    /// What was held at the last change.
    last: Option<(Modifiers, Capslock)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    /// Nothing is held.
    Idle,
    /// Held once. `first` is when.
    Held { modifier: Modifier, first: Instant },
    /// Pressed and released once.
    Tapped { modifier: Modifier, first: Instant },
    /// Held for the second time. `second` is when; the press may be the first one of the next double
    /// tap, if this one turns out to be too slow.
    HeldAgain {
        modifier: Modifier,
        first: Instant,
        second: Instant,
    },
    /// Something is held that is not a tap any more.
    Spoiled,
}

impl Recognizer {
    pub fn new(interval: Duration) -> Self {
        Self {
            interval,
            state: State::Idle,
            last: None,
        }
    }

    /// The modifier that was tapped twice, at the moment of the second release.
    pub fn feed(&mut self, input: Input, now: Instant) -> Option<Modifier> {
        let (modifiers, capslock) = match input {
            Input::Modifiers(modifiers, capslock) => (modifiers, capslock),
            Input::Other => {
                self.spoil();
                return None;
            }
        };
        let last = self.last.replace((modifiers, capslock));
        if last == Some((modifiers, capslock)) {
            return None;
        }
        let in_time = |first: Instant| now.duration_since(first) <= self.interval;
        let is_released = modifiers == Modifiers::none();
        let mut recognized = None;
        self.state = match (self.state, Modifier::only(modifiers)) {
            // A press: the first one, or the second one. Whether that was in time is seen at its release.
            (State::Idle, Some(modifier)) => State::Held {
                modifier,
                first: now,
            },
            (State::Tapped { modifier, first }, Some(pressed)) if pressed == modifier => {
                State::HeldAgain {
                    modifier,
                    first,
                    second: now,
                }
            }
            (State::Tapped { .. }, Some(modifier)) => State::Held {
                modifier,
                first: now,
            },
            // A release.
            (State::Held { modifier, first }, None) if is_released => {
                State::Tapped { modifier, first }
            }
            (
                State::HeldAgain {
                    modifier, first, ..
                },
                None,
            ) if is_released && in_time(first) => {
                recognized = Some(modifier);
                State::Idle
            }
            (
                State::HeldAgain {
                    modifier, second, ..
                },
                None,
            ) if is_released && in_time(second) => State::Tapped {
                modifier,
                first: second,
            },
            (_, None) if is_released => State::Idle,
            // More modifiers on top, or fewer of them, or Caps Lock.
            _ => State::Spoiled,
        };
        recognized
    }

    fn spoil(&mut self) {
        self.state = match self.state {
            State::Idle | State::Tapped { .. } => State::Idle,
            State::Held { .. } | State::HeldAgain { .. } | State::Spoiled => State::Spoiled,
        };
    }
}

/// Binds double taps in every window opened after this: [`key`] is dispatched as a keystroke. Call once,
/// after `gpui_kit::init`.
pub fn init(interval: Duration, cx: &mut App) {
    cx.set_global(Interval(interval));
    Root::register_plugin(cx, Watcher::new);
}

struct Interval(Duration);

impl Global for Interval {}

/// Listens to the input of one window. It is a plugin of the root, so it is around everything that can
/// be focused, the dialogs too.
struct Watcher {
    this: WeakEntity<Self>,
    recognizer: Recognizer,
    _subscriptions: [Subscription; 2],
}

impl Watcher {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let this = cx.weak_entity();
        // A key that runs an action never reaches the elements, so keys are taken before that.
        let keys = cx.intercept_keystrokes({
            let this = this.clone();
            move |event, window, cx| {
                // GPUI makes keystrokes of lone modifiers too.
                if !event.keystroke.is_modifier_key() {
                    feed(&this, Input::Other, window, cx);
                }
            }
        });
        let activation = cx.observe_window_activation(window, |this, _, cx| {
            // The release may go to another window.
            this.recognizer.feed(Input::Other, now(cx));
        });
        Self {
            this,
            recognizer: Recognizer::new(cx.global::<Interval>().0),
            _subscriptions: [keys, activation],
        }
    }
}

fn now(cx: &App) -> Instant {
    cx.background_executor().now()
}

fn feed(watcher: &WeakEntity<Watcher>, input: Input, window: &mut Window, cx: &mut App) {
    let now = now(cx);
    let tapped = watcher.update(cx, |watcher, _| watcher.recognizer.feed(input, now));
    if let Ok(Some(modifier)) = tapped {
        // The release itself is still being handled.
        window.defer(cx, move |window, cx| dispatch(modifier, window, cx));
    }
}

/// Runs what the double tap is bound to where the focus is.
fn dispatch(modifier: Modifier, window: &mut Window, cx: &mut App) {
    let keystroke = Keystroke {
        key: key(modifier).to_owned(),
        ..Keystroke::default()
    };
    let is_bound = {
        let bindings = cx.key_bindings();
        let bindings = bindings.borrow();
        let input = std::slice::from_ref(&keystroke);
        let (bound, is_chord) = bindings.bindings_for_input(input, &window.context_stack());
        is_chord || !bound.is_empty()
    };
    // Otherwise the elements would hear of a key that does not exist.
    if is_bound {
        // Not `dispatch_keystroke`: it types the name of the key when the action is passed on.
        let event = KeyDownEvent {
            keystroke,
            is_held: false,
            prefer_character_input: false,
        };
        window.dispatch_event(event.to_platform_input(), cx);
    }
}

impl RootPlugin for Watcher {
    /// Around the whole window.
    fn decorate(
        &self,
        surface: AnyElement,
        _: &Root,
        _: &mut Window,
        _: &mut App,
    ) -> impl IntoElement {
        let this = self.this.clone();
        let mut around = div().size_full();
        let interactivity = around.interactivity();
        interactivity.on_modifiers_changed({
            let this = this.clone();
            move |event: &ModifiersChangedEvent, window, cx| {
                let input = Input::Modifiers(event.modifiers, event.capslock);
                feed(&this, input, window, cx);
            }
        });
        // What an input method takes is never a key down, but it is a key up.
        interactivity.capture_key_up({
            let this = this.clone();
            move |_, window, cx| feed(&this, Input::Other, window, cx)
        });
        // The first one to be drawn is the first one to hear of the mouse.
        around.child(watch_mouse(this)).child(surface)
    }
}

/// Every event of the mouse that is not a move, wherever the pointer is.
fn watch_mouse(watcher: WeakEntity<Watcher>) -> impl IntoElement {
    let paint = move |_, (), window: &mut Window, _: &mut App| {
        let on = || {
            let watcher = watcher.clone();
            move |is_capture: bool, window: &mut Window, cx: &mut App| {
                if is_capture {
                    feed(&watcher, Input::Other, window, cx);
                }
            }
        };
        let (down, up, wheel) = (on(), on(), on());
        window.on_mouse_event(move |_: &MouseDownEvent, phase, window, cx| {
            down(phase.capture(), window, cx);
        });
        window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
            up(phase.capture(), window, cx);
        });
        window.on_mouse_event(move |_: &ScrollEvent, phase, window, cx| {
            wheel(phase.capture(), window, cx);
        });
    };
    canvas(|_, _, _| (), paint).absolute().size_0()
}

impl Render for Watcher {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

#[cfg(test)]
mod tests;

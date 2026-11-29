//! A modifier pressed and released twice in a row, such as Shift Shift (NAV-6). Taken from probe A of
//! step 1 of stage 2 (`docs/plans/stage-2/report-step-1-probes.md`).
//!
//! [`Recognizer`] is the logic without GPUI. [`init`] feeds it with the input of every window and turns a
//! double tap into one keystroke with a key that no keyboard has ([`key`]). Everything after that is the
//! ordinary keymap of GPUI and the bridge of [`commands`](crate::commands): contexts, priorities, the
//! command. How a keymap writes a double tap and the interval are in `webcyclone_core` (`DOUBLE_TAP_*`).
//!
//! GPUI 0.3.14 makes a keystroke `shift` of a lone Shift itself and could bind `shift shift` as a chord.
//! Its notion of a lone Shift is too wide: a click with Shift, the wheel, Caps Lock and a long press all
//! count. The probe has the tests.

use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyElement, App, Capslock, Context, Empty, Global, InputEvent as _, InteractiveElement as _,
    IntoElement, KeyDownEvent, Keystroke, Modifiers, ModifiersChangedEvent, MouseDownEvent,
    MouseUpEvent, ParentElement as _, Render, ScrollEvent, Styled as _, Subscription, WeakEntity,
    Window, WindowId,
    base::{Root, RootPlugin},
    canvas, div,
};
use webcyclone_core::{
    DOUBLE_TAP_INTERVAL_SETTING, Keys, SettingsStore, api::settings::Settings as _,
    double_tap_interval,
};

use crate::per_window;

/// A modifier that can be tapped twice.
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

    /// The modifier of keys such as `shift shift`.
    pub fn of(keys: &Keys) -> Option<Self> {
        match keys.doubled_modifier()? {
            "shift" => Some(Self::Shift),
            "ctrl" => Some(Self::Ctrl),
            "alt" => Some(Self::Alt),
            "cmd" => Some(Self::Cmd),
            _ => None,
        }
    }
}

/// The name of the key of the keystroke that stands for a double tap. GPUI takes any name in a binding,
/// and a name without a dash is read back as it is. No platform sends such a key.
pub fn key(modifier: Modifier) -> &'static str {
    match modifier {
        Modifier::Shift => "doubleshift",
        Modifier::Ctrl => "doublectrl",
        Modifier::Alt => "doublealt",
        Modifier::Cmd => "doublecmd",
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
#[derive(Debug, Default)]
pub struct Recognizer {
    state: State,
    /// What was held at the last change.
    last: Option<(Modifiers, Capslock)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum State {
    /// Nothing is held.
    #[default]
    Idle,
    /// Held once. `first` is when.
    Held { modifier: Modifier, first: Instant },
    /// Pressed and released once.
    Tapped { modifier: Modifier, first: Instant },
    /// Held for the second time. `second` is when; the press may be the first one of the next double tap,
    /// if this one turns out to be too slow.
    HeldAgain {
        modifier: Modifier,
        first: Instant,
        second: Instant,
    },
    /// Something is held that is not a tap any more.
    Spoiled,
}

impl Recognizer {
    /// The modifier that was tapped twice, at the moment of the second release. `interval` is the longest
    /// time from the first press to the second release, inclusive.
    pub fn feed(&mut self, input: Input, now: Instant, interval: Duration) -> Option<Modifier> {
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
        let in_time = |first: Instant| now.duration_since(first) <= interval;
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

/// Recognizes double taps in every window opened after this: [`key`] is dispatched as a keystroke where
/// the focus is. The interval is the setting of the core, read at every change of the modifiers. Call
/// once, after `gpui_kit::init` and before the first window: the settings are the ones of every window that
/// is not the window of a project ([`init_in`]).
pub fn init(settings: SettingsStore, cx: &mut App) {
    install(cx);
    cx.set_global(Interval(Rc::new(interval_of(settings))));
}

/// The interval of the window of a project is the one of its settings: the one of the user, unless the
/// project has its own (UI-8). Call [`install`] before the window opens.
pub fn init_in(window: WindowId, settings: SettingsStore, cx: &mut App) {
    per_window::insert(window, Interval(Rc::new(interval_of(settings))), cx);
}

/// Recognizes double taps in every window opened after this, one recognizer for each window, whatever
/// number of projects calls it: else a window would recognize each double tap twice.
pub fn install(cx: &mut App) {
    struct Installed;
    impl Global for Installed {}
    if cx.has_global::<Installed>() {
        return;
    }
    cx.set_global(Installed);
    Root::register_plugin(cx, Watcher::new);
}

fn interval_of(settings: SettingsStore) -> impl Fn() -> Duration + 'static {
    move || {
        let value = settings.get(DOUBLE_TAP_INTERVAL_SETTING.to_owned());
        // Before the plugin `ui` is registered there is no setting.
        let value = value.unwrap_or_else(|_| webcyclone_core::DOUBLE_TAP_INTERVAL_DEFAULT.into());
        double_tap_interval(&value)
    }
}

struct Interval(Rc<dyn Fn() -> Duration>);

impl Global for Interval {}

/// Listens to the input of one window. It is a plugin of the root, so it is around everything that can be
/// focused, the dialogs too.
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
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            // The release may go to another window.
            let interval = interval(window, cx);
            this.recognizer.feed(Input::Other, now(cx), interval);
        });
        Self {
            this,
            recognizer: Recognizer::default(),
            _subscriptions: [keys, activation],
        }
    }
}

fn now(cx: &App) -> Instant {
    cx.background_executor().now()
}

/// The interval of the project of the window, else the one of the process.
fn interval(window: &Window, cx: &App) -> Duration {
    let own = per_window::get::<Interval>(window.window_handle().window_id(), cx);
    let interval = own.or_else(|| cx.try_global::<Interval>());
    interval.map_or(Duration::ZERO, |interval| (interval.0)())
}

fn feed(watcher: &WeakEntity<Watcher>, input: Input, window: &mut Window, cx: &mut App) {
    let (now, interval) = (now(cx), interval(window, cx));
    let tapped = watcher.update(cx, |watcher, _| {
        watcher.recognizer.feed(input, now, interval)
    });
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

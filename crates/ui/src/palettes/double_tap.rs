//! A modifier pressed and released twice in a row, such as Shift Shift (NAV-6, docs/decisions/0026): the recognizer of
//! `main` (`crates/ui/src/double_tap.rs` there) without GPUI. The window feeds it the modifiers Rune reports
//! (`App::modifier_keys`) and every other key; the keymap of the core says what a double tap runs.

use rune::Mods;
use webcyclone_core::Keys;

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

    /// The modifier if it is the only one held.
    fn only(mods: Mods) -> Option<Self> {
        match held(mods) {
            (true, false, false, false) => Some(Self::Shift),
            (false, true, false, false) => Some(Self::Ctrl),
            (false, false, true, false) => Some(Self::Alt),
            (false, false, false, true) => Some(Self::Cmd),
            _ => None,
        }
    }

    /// The modifiers Rune reports while this one alone is held.
    #[cfg(test)]
    fn mods(self) -> Mods {
        match self {
            Self::Shift => Mods::SHIFT,
            Self::Ctrl => Mods {
                ctrl: true,
                ..Mods::NONE
            },
            Self::Alt => Mods::ALT,
            Self::Cmd => Mods {
                cmd: true,
                logo: true,
                ..Mods::NONE
            },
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

/// The modifiers as the keys of the core name them: Rune reports Command on macOS as `cmd` and `logo` together, and
/// Control elsewhere as `cmd` and `ctrl` together.
fn held(mods: Mods) -> (bool, bool, bool, bool) {
    let (ctrl, cmd) = if cfg!(target_os = "macos") {
        (mods.ctrl, mods.cmd || mods.logo)
    } else {
        (mods.ctrl, mods.logo)
    };
    (mods.shift, ctrl, mods.alt, cmd)
}

/// What the recognizer has to know about.
#[derive(Clone, Copy, Debug)]
pub enum Input {
    /// The modifiers that are held now.
    Modifiers(Mods),
    /// Anything else the person does: a key, Caps Lock, another window.
    Other,
}

/// Two presses and releases of one modifier within an interval, with nothing else in between.
#[derive(Debug, Default)]
pub struct Recognizer {
    state: State,
    /// What was held at the last change.
    last: Option<(bool, bool, bool, bool)>,
}

/// Times are seconds of the clock of the window (`Tx::clock`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum State {
    /// Nothing is held.
    #[default]
    Idle,
    /// Held once. `first` is when.
    Held { modifier: Modifier, first: f64 },
    /// Pressed and released once.
    Tapped { modifier: Modifier, first: f64 },
    /// Held for the second time. `second` is when; the press may be the first one of the next double tap, if this one
    /// turns out to be too slow.
    HeldAgain {
        modifier: Modifier,
        first: f64,
        second: f64,
    },
    /// Held for the second time, and a key went with it ([`Recognizer::key_of_the_pair`]).
    HeldWithKeys { modifier: Modifier },
    /// Something is held that is not a tap any more.
    Spoiled,
}

impl Recognizer {
    /// The modifier that was tapped twice, at the moment of the second release. `interval` is the longest time from
    /// the first press to the second release, inclusive, in seconds; `now` is the clock of the window.
    pub fn feed(&mut self, input: Input, now: f64, interval: f64) -> Option<Modifier> {
        let mods = match input {
            Input::Modifiers(mods) => mods,
            Input::Other => {
                self.spoil();
                return None;
            }
        };
        let flags = held(mods);
        let last = self.last.replace(flags);
        if last == Some(flags) {
            return None;
        }
        // A millisecond of the clock of a frame is not a reason to refuse.
        let in_time = |first: f64| now - first <= interval + 1e-9;
        let is_released = flags == (false, false, false, false);
        let mut recognized = None;
        self.state = match (self.state, Modifier::only(mods)) {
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
            // More modifiers on top, or fewer of them.
            _ => State::Spoiled,
        };
        recognized
    }

    /// The modifier that was tapped once and is held since its second press, which came within `interval` seconds of the
    /// first one: a key pressed now goes with it, such as the arrow of Clone Caret Below (E12). The next keys do too until
    /// the release, which is no double tap then. For a key that is not of the pair, [`Input::Other`] says so.
    pub fn key_of_the_pair(&mut self, interval: f64) -> Option<Modifier> {
        let modifier = match self.state {
            State::HeldAgain {
                modifier,
                first,
                second,
            } if second - first <= interval + 1e-9 => modifier,
            State::HeldWithKeys { modifier } => modifier,
            _ => return None,
        };
        self.state = State::HeldWithKeys { modifier };
        Some(modifier)
    }

    fn spoil(&mut self) {
        self.state = match self.state {
            State::Idle | State::Tapped { .. } => State::Idle,
            State::Held { .. }
            | State::HeldAgain { .. }
            | State::HeldWithKeys { .. }
            | State::Spoiled => State::Spoiled,
        };
    }
}

#[cfg(test)]
mod tests {
    //! The tests of the recognizer of `main` (`crates/ui/src/double_tap/tests.rs`), on the clock of the window.

    use super::*;

    const INTERVAL: f64 = 0.5;

    /// Feeds presses and releases of one modifier `gaps` milliseconds apart: down, up, down, up…
    fn taps(recognizer: &mut Recognizer, modifier: Modifier, gaps: &[u32]) -> Vec<Modifier> {
        let mut now = 0.0;
        let mut found = Vec::new();
        for (index, gap) in gaps.iter().enumerate() {
            now += f64::from(*gap) / 1000.0;
            let mods = if index % 2 == 0 {
                modifier.mods()
            } else {
                Mods::NONE
            };
            found.extend(recognizer.feed(Input::Modifiers(mods), now, INTERVAL));
        }
        found
    }

    #[test]
    fn ru6_nav_6_two_taps_in_time_are_a_double_tap_of_any_one_modifier() {
        for modifier in Modifier::ALL {
            let mut recognizer = Recognizer::default();
            assert_eq!(
                taps(&mut recognizer, modifier, &[0, 80, 120, 80]),
                [modifier]
            );
        }
    }

    #[test]
    fn ru6_nav_6_the_interval_is_from_the_first_press_to_the_second_release() {
        let mut recognizer = Recognizer::default();
        assert_eq!(
            taps(&mut recognizer, Modifier::Shift, &[0, 100, 300, 100]),
            [Modifier::Shift]
        );
        let mut recognizer = Recognizer::default();
        assert!(taps(&mut recognizer, Modifier::Shift, &[0, 100, 300, 101]).is_empty());
    }

    #[test]
    fn ru6_nav_6_the_interval_is_a_parameter() {
        let feed = |interval: f64| {
            let mut recognizer = Recognizer::default();
            let mut now = 0.0;
            let mut found = None;
            for (gap, mods) in [
                (0, Mods::SHIFT),
                (200, Mods::NONE),
                (200, Mods::SHIFT),
                (200, Mods::NONE),
            ] {
                now += f64::from(gap) / 1000.0;
                found = found.or(recognizer.feed(Input::Modifiers(mods), now, interval));
            }
            found
        };
        assert_eq!(feed(0.6), Some(Modifier::Shift));
        assert_eq!(feed(0.599), None);
    }

    #[test]
    fn ru6_nav_6_a_late_tap_is_the_first_one_of_the_next_pair() {
        // The second tap is too late for the first one…
        let mut recognizer = Recognizer::default();
        assert!(taps(&mut recognizer, Modifier::Shift, &[0, 100, 500, 100]).is_empty());
        // …and the third one is in time for the second.
        let mut recognizer = Recognizer::default();
        let found = taps(
            &mut recognizer,
            Modifier::Shift,
            &[0, 100, 500, 100, 100, 100],
        );
        assert_eq!(found, [Modifier::Shift]);
        // Four taps in time are two double taps.
        let mut recognizer = Recognizer::default();
        let found = taps(
            &mut recognizer,
            Modifier::Shift,
            &[0, 50, 50, 50, 50, 50, 50, 50],
        );
        assert_eq!(found, [Modifier::Shift, Modifier::Shift]);
    }

    #[test]
    fn ru6_nav_6_anything_else_in_between_spoils_it() {
        let mut recognizer = Recognizer::default();
        let shift = Input::Modifiers(Mods::SHIFT);
        let none = Input::Modifiers(Mods::NONE);
        assert_eq!(recognizer.feed(shift, 0.0, INTERVAL), None);
        assert_eq!(recognizer.feed(Input::Other, 0.05, INTERVAL), None);
        assert_eq!(recognizer.feed(none, 0.1, INTERVAL), None);
        assert_eq!(recognizer.feed(shift, 0.2, INTERVAL), None);
        assert_eq!(
            recognizer.feed(none, 0.3, INTERVAL),
            None,
            "a key while Shift was held made it no tap"
        );
        // Between the taps too.
        let mut recognizer = Recognizer::default();
        recognizer.feed(shift, 0.0, INTERVAL);
        recognizer.feed(none, 0.1, INTERVAL);
        recognizer.feed(Input::Other, 0.15, INTERVAL);
        recognizer.feed(shift, 0.2, INTERVAL);
        assert_eq!(recognizer.feed(none, 0.3, INTERVAL), None);
    }

    #[test]
    fn ru6_nav_6_other_modifiers_spoil_it() {
        let mut recognizer = Recognizer::default();
        let shift = Input::Modifiers(Mods::SHIFT);
        let none = Input::Modifiers(Mods::NONE);
        let both = Input::Modifiers(Mods {
            shift: true,
            alt: true,
            ..Mods::NONE
        });
        recognizer.feed(shift, 0.0, INTERVAL);
        recognizer.feed(none, 0.1, INTERVAL);
        recognizer.feed(shift, 0.2, INTERVAL);
        recognizer.feed(both, 0.25, INTERVAL);
        recognizer.feed(shift, 0.27, INTERVAL);
        assert_eq!(recognizer.feed(none, 0.3, INTERVAL), None);
    }

    #[test]
    fn ru6_nav_6_a_double_tap_of_one_modifier_follows_a_tap_of_another() {
        let mut recognizer = Recognizer::default();
        let alt = Input::Modifiers(Mods::ALT);
        let shift = Input::Modifiers(Mods::SHIFT);
        let none = Input::Modifiers(Mods::NONE);
        recognizer.feed(alt, 0.0, INTERVAL);
        recognizer.feed(none, 0.05, INTERVAL);
        recognizer.feed(shift, 0.1, INTERVAL);
        recognizer.feed(none, 0.15, INTERVAL);
        recognizer.feed(shift, 0.2, INTERVAL);
        assert_eq!(recognizer.feed(none, 0.25, INTERVAL), Some(Modifier::Shift));
    }

    #[test]
    fn ru6_nav_6_a_report_that_changes_nothing_is_ignored() {
        let mut recognizer = Recognizer::default();
        let shift = Input::Modifiers(Mods::SHIFT);
        let none = Input::Modifiers(Mods::NONE);
        recognizer.feed(shift, 0.0, INTERVAL);
        recognizer.feed(shift, 0.01, INTERVAL);
        recognizer.feed(none, 0.1, INTERVAL);
        recognizer.feed(none, 0.11, INTERVAL);
        recognizer.feed(shift, 0.2, INTERVAL);
        assert_eq!(recognizer.feed(none, 0.3, INTERVAL), Some(Modifier::Shift));
    }

    /// E12: the keys pressed while Alt is held for the second time go with it, however long it is held; its release is no
    /// double tap then, and the next pair begins anew.
    #[test]
    fn e12_the_keys_of_a_held_double_tap_go_with_it() {
        let alt = Input::Modifiers(Mods::ALT);
        let none = Input::Modifiers(Mods::NONE);
        let mut recognizer = Recognizer::default();
        assert_eq!(recognizer.key_of_the_pair(INTERVAL), None);
        recognizer.feed(alt, 0.0, INTERVAL);
        assert_eq!(recognizer.key_of_the_pair(INTERVAL), None, "held once");
        recognizer.feed(none, 0.1, INTERVAL);
        assert_eq!(recognizer.key_of_the_pair(INTERVAL), None, "not held");
        recognizer.feed(alt, 0.2, INTERVAL);
        assert_eq!(recognizer.key_of_the_pair(INTERVAL), Some(Modifier::Alt));
        assert_eq!(recognizer.key_of_the_pair(INTERVAL), Some(Modifier::Alt));
        assert_eq!(recognizer.feed(none, 0.3, INTERVAL), None, "no double tap");
        recognizer.feed(alt, 0.35, INTERVAL);
        assert_eq!(recognizer.key_of_the_pair(INTERVAL), None, "a new pair");
    }

    /// E12: a second press that came too late begins a new pair; another key in between ends it.
    #[test]
    fn e12_a_late_or_a_broken_pair_has_no_keys() {
        let alt = Input::Modifiers(Mods::ALT);
        let none = Input::Modifiers(Mods::NONE);
        let held_at = |second: f64| {
            let mut recognizer = Recognizer::default();
            recognizer.feed(alt, 0.0, INTERVAL);
            recognizer.feed(none, 0.1, INTERVAL);
            recognizer.feed(alt, second, INTERVAL);
            recognizer
        };
        assert_eq!(
            held_at(0.5).key_of_the_pair(INTERVAL),
            Some(Modifier::Alt),
            "in time, inclusive"
        );
        assert_eq!(held_at(0.51).key_of_the_pair(INTERVAL), None);
        let mut broken = held_at(0.2);
        broken.key_of_the_pair(INTERVAL);
        broken.feed(Input::Other, 0.25, INTERVAL);
        assert_eq!(broken.key_of_the_pair(INTERVAL), None);
    }

    #[test]
    fn ru6_nav_6_the_keys_of_a_keymap_name_the_double_tap() {
        for (written, modifier) in [
            ("shift shift", Modifier::Shift),
            ("ctrl ctrl", Modifier::Ctrl),
            ("alt alt", Modifier::Alt),
            ("cmd cmd", Modifier::Cmd),
        ] {
            let keys = Keys::parse(written).expect("keys");
            assert_eq!(Modifier::of(&keys), Some(modifier), "{written}");
        }
        assert_eq!(Modifier::of(&Keys::parse("shift-a").unwrap()), None);
    }
}

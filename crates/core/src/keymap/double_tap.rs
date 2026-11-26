//! A modifier pressed and released twice in a row (NAV-6): how a keymap writes it and how fast it has to
//! be.
//!
//! Both are a proposal that the owner has not confirmed yet (docs/decisions/0026). So they are here and
//! nowhere else: the parser of keys, the recognizer of the interface and the setting of the interval
//! take them from this module.

use std::{ops::RangeInclusive, time::Duration};

use crate::api::values::Value;

/// How the keys of a double tap are written: the name of the modifier twice, `shift shift`. These are the
/// modifiers that can be doubled; the systems use `fn` alone themselves.
pub const DOUBLE_TAP_MODIFIERS: [&str; 4] = ["shift", "ctrl", "alt", "cmd"];

/// The setting of the interval, in milliseconds: from the first press to the second release. The plugin
/// of the interface `ui` contributes it.
pub const DOUBLE_TAP_INTERVAL_SETTING: &str = "ui.double-tap-interval";

/// The interval by default, in milliseconds.
pub const DOUBLE_TAP_INTERVAL_DEFAULT: i64 = 500;

/// The intervals a setting may give, in milliseconds. Faster than the first one nobody taps twice; slower
/// than the last one two taps of Shift to type capital letters would run the command.
pub const DOUBLE_TAP_INTERVALS: RangeInclusive<i64> = 100..=2000;

/// The modifier of keys that are written as a double tap: `shift` of `shift shift`. `words` are the
/// keystrokes as they are written.
pub(super) fn written_twice<'a>(words: &[&'a str]) -> Option<&'a str> {
    match words {
        [first, second] if first == second && DOUBLE_TAP_MODIFIERS.contains(first) => Some(first),
        _ => None,
    }
}

/// The interval that a value of the setting stands for. A value out of the range is taken as the closest
/// end of it, a value of another kind as the default.
pub fn double_tap_interval(value: &Value) -> Duration {
    let milliseconds = match value {
        Value::Integer(milliseconds) => *milliseconds,
        _ => DOUBLE_TAP_INTERVAL_DEFAULT,
    };
    let (min, max) = DOUBLE_TAP_INTERVALS.into_inner();
    let milliseconds = milliseconds.clamp(min, max);
    Duration::from_millis(milliseconds.unsigned_abs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav6_the_interval_is_the_setting_within_its_range() {
        let interval = |value: Value| double_tap_interval(&value).as_millis();
        assert_eq!(interval(DOUBLE_TAP_INTERVAL_DEFAULT.into()), 500);
        assert_eq!(interval(300.into()), 300);
        assert_eq!(interval(100.into()), 100);
        assert_eq!(interval(99.into()), 100);
        assert_eq!(interval((-5).into()), 100);
        assert_eq!(interval(2000.into()), 2000);
        assert_eq!(interval(i64::MAX.into()), 2000);
        assert_eq!(interval("fast".into()), 500);
        assert!(DOUBLE_TAP_INTERVALS.contains(&DOUBLE_TAP_INTERVAL_DEFAULT));
    }

    #[test]
    fn nav6_only_a_modifier_written_twice_is_a_double_tap() {
        for modifier in DOUBLE_TAP_MODIFIERS {
            assert_eq!(written_twice(&[modifier, modifier]), Some(modifier));
        }
        for words in [
            &["fn", "fn"][..],
            &["shift"],
            &["shift", "ctrl"],
            &["shift", "shift", "shift"],
            &["a", "a"],
            &[],
        ] {
            assert_eq!(written_twice(words), None, "{words:?}");
        }
    }
}

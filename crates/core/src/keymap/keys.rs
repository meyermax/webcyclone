//! Keys of a binding: `cmd-shift-a`, `ctrl-k ctrl-s`. The syntax is described in `keymap.wit`.

use std::{fmt, str::FromStr};

use crate::{error::ErrorCode, syntax::SyntaxError};

/// The modifiers of a keystroke.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Modifiers {
    pub function: bool,
    pub ctrl: bool,
    pub alt: bool,
    /// Command on macOS, Win on Windows, Super on Linux.
    pub cmd: bool,
    pub shift: bool,
}

impl Modifiers {
    /// Name and state in the order they are printed, the one of GPUI.
    fn named(&mut self) -> [(&'static str, &mut bool); 5] {
        [
            ("fn", &mut self.function),
            ("ctrl", &mut self.ctrl),
            ("alt", &mut self.alt),
            ("cmd", &mut self.cmd),
            ("shift", &mut self.shift),
        ]
    }
}

/// One keystroke: modifiers and a key.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Keystroke {
    pub modifiers: Modifiers,
    /// A character or a name such as `enter`.
    pub key: String,
}

/// What a binding is bound to: one keystroke or a chord of several.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Keys(Vec<Keystroke>);

/// The names the platforms give to the keys without a character, besides `f1`…`f35`.
const NAMED: [&str; 18] = [
    "backspace",
    "back",
    "delete",
    "down",
    "end",
    "enter",
    "escape",
    "forward",
    "home",
    "insert",
    "left",
    "menu",
    "pagedown",
    "pageup",
    "right",
    "space",
    "tab",
    "up",
];

impl Keys {
    pub fn parse(text: &str) -> Result<Self, SyntaxError> {
        let mut keystrokes = Vec::new();
        let mut at = 0;
        while let Some(start) = text[at..].find(|c: char| !c.is_whitespace()) {
            let start = at + start;
            let rest = &text[start..];
            let length = rest.find(char::is_whitespace).unwrap_or(rest.len());
            keystrokes.push(keystroke(text, start, &rest[..length])?);
            at = start + length;
        }
        if keystrokes.is_empty() {
            return Err(error(text, 0, "there are no keys", "correct the keys"));
        }
        Ok(Self(keystrokes))
    }

    /// At least one.
    pub fn keystrokes(&self) -> &[Keystroke] {
        &self.0
    }

    /// Whether `other` is the start of these keys or all of them.
    pub(crate) fn starts_with(&self, other: &Self) -> bool {
        self.0.starts_with(&other.0)
    }
}

/// `text[start..]` starts with `source`, which has no spaces.
fn keystroke(text: &str, start: usize, source: &str) -> Result<Keystroke, SyntaxError> {
    let mut modifiers = Modifiers::default();
    let mut key = source;
    'modifiers: loop {
        for (name, is_set) in modifiers.named() {
            let rest = key.strip_prefix(name).and_then(|key| key.strip_prefix('-'));
            let Some(rest) = rest.filter(|rest| !rest.is_empty()) else {
                continue;
            };
            if std::mem::replace(is_set, true) {
                let offset = start + source.len() - key.len();
                let message = format!("the modifier `{name}` is given twice");
                return Err(error(text, offset, message, "remove one of them"));
            }
            key = rest;
            continue 'modifiers;
        }
        break;
    }

    let offset = start + source.len() - key.len();
    let mut characters = key.chars();
    let is_key = match (characters.next(), characters.next()) {
        (Some(character), None) => !character.is_uppercase() && !character.is_control(),
        _ => NAMED.contains(&key) || is_function_key(key),
    };
    if is_key {
        return Ok(Keystroke {
            modifiers,
            key: key.to_owned(),
        });
    }
    Err(wrong_key(text, offset, key))
}

/// `f1`…`f35`
fn is_function_key(key: &str) -> bool {
    let number = key.strip_prefix('f');
    let number = number.filter(|number| !number.starts_with(['0', '+']));
    number
        .and_then(|number| number.parse().ok())
        .is_some_and(|number: u8| (1..=35).contains(&number))
}

fn wrong_key(text: &str, offset: usize, key: &str) -> SyntaxError {
    let lower = key.to_lowercase();
    if lower != key {
        let message = format!("`{key}` is not lowercase");
        return error(text, offset, message, format!("write `{lower}`"));
    }
    let without_dash = key.strip_suffix('-').unwrap_or(key);
    if Modifiers::default()
        .named()
        .iter()
        .any(|(name, _)| *name == without_dash)
    {
        let message = format!("there is no key after `{without_dash}`");
        return error(text, offset, message, "add a key");
    }
    let fix = match key.split_once('-') {
        Some(("super" | "win" | "meta" | "command", key)) => format!("write `cmd-{key}`"),
        Some(("control", key)) => format!("write `ctrl-{key}`"),
        Some(("option" | "opt", key)) => format!("write `alt-{key}`"),
        Some(("secondary", _)) => {
            "write `cmd` or `ctrl` and list the platforms of the binding".to_owned()
        }
        Some(_) => "join modifiers and one key with dashes, separate keystrokes with spaces".into(),
        None => format!(
            "use a single character, `f1` to `f35` or one of: {}",
            NAMED.join(", ")
        ),
    };
    error(text, offset, format!("`{key}` is not a key"), fix)
}

fn error(
    text: &str,
    offset: usize,
    message: impl Into<String>,
    fix: impl Into<String>,
) -> SyntaxError {
    SyntaxError::new(
        ErrorCode::KeymapInvalidKeys,
        text,
        offset,
        message,
        "modifiers (`ctrl`, `alt`, `shift`, `fn`, `cmd`) and a key joined with dashes, all \
         lowercase; several keystrokes are separated with spaces",
        fix,
    )
}

impl FromStr for Keys {
    type Err = SyntaxError;

    fn from_str(text: &str) -> Result<Self, SyntaxError> {
        Self::parse(text)
    }
}

/// The text [`Keys::parse`] reads.
impl fmt::Display for Keys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, keystroke) in self.0.iter().enumerate() {
            if index > 0 {
                f.write_str(" ")?;
            }
            write!(f, "{keystroke}")?;
        }
        Ok(())
    }
}

impl fmt::Display for Keystroke {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut modifiers = self.modifiers;
        for (name, is_set) in modifiers.named() {
            if *is_set {
                write!(f, "{name}-")?;
            }
        }
        f.write_str(&self.key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn printed(text: &str) -> String {
        let keys = Keys::parse(text);
        keys.unwrap_or_else(|error| panic!("{text}: {error:?}"))
            .to_string()
    }

    #[test]
    fn ui1_keys_are_modifiers_and_a_key() {
        for (text, same) in [
            ("a", "a"),
            ("f5", "f5"),
            ("f35", "f35"),
            ("cmd-shift-a", "cmd-shift-a"),
            ("shift-cmd-a", "cmd-shift-a"),
            ("shift-cmd-alt-ctrl-fn-a", "fn-ctrl-alt-cmd-shift-a"),
            ("ctrl-k ctrl-s", "ctrl-k ctrl-s"),
            ("  ctrl-k \t s ", "ctrl-k s"),
            ("alt-enter", "alt-enter"),
            ("cmd-pageup", "cmd-pageup"),
            ("-", "-"),
            ("cmd--", "cmd--"),
            ("cmd-[", "cmd-["),
            ("cmd-* 1", "cmd-* 1"),
            ("ctrl-ж", "ctrl-ж"),
        ] {
            assert_eq!(printed(text), same, "{text}");
            assert_eq!(printed(same), same);
        }
    }

    #[test]
    fn ui1_a_keystroke_is_read_into_its_parts() {
        let keys = Keys::parse("ctrl-k cmd-alt-shift-fn-up").unwrap();
        let [first, second] = keys.keystrokes() else {
            panic!("{keys:?}");
        };
        assert_eq!(first.key, "k");
        let ctrl = Modifiers {
            ctrl: true,
            ..Modifiers::default()
        };
        assert_eq!(first.modifiers, ctrl);
        assert_eq!(second.key, "up");
        let rest = Modifiers {
            function: true,
            ctrl: false,
            alt: true,
            cmd: true,
            shift: true,
        };
        assert_eq!(second.modifiers, rest);
    }

    #[test]
    fn ag6_wrong_keys_say_where_and_how_to_correct_them() {
        for (text, column, message, fix) in [
            ("", 1, "there are no keys", "correct"),
            (" ", 1, "there are no keys", "correct"),
            ("cmd", 1, "there is no key after `cmd`", "add a key"),
            ("cmd-", 1, "there is no key after `cmd`", "add a key"),
            (
                "ctrl-shift",
                6,
                "there is no key after `shift`",
                "add a key",
            ),
            (
                "cmd-cmd-a",
                5,
                "the modifier `cmd` is given twice",
                "remove",
            ),
            (
                "a ctrl-a-b",
                8,
                "`a-b` is not a key",
                "join modifiers and one key",
            ),
            ("cmd-A", 5, "`A` is not lowercase", "write `a`"),
            ("Cmd-a", 1, "`Cmd-a` is not lowercase", "write `cmd-a`"),
            ("cmd-Enter", 5, "`Enter` is not lowercase", "write `enter`"),
            ("cmd-Ж", 5, "`Ж` is not lowercase", "write `ж`"),
            ("super-a", 1, "`super-a` is not a key", "write `cmd-a`"),
            ("shift-win-a", 7, "`win-a` is not a key", "write `cmd-a`"),
            ("control-a", 1, "`control-a` is not a key", "write `ctrl-a`"),
            ("option-a", 1, "`option-a` is not a key", "write `alt-a`"),
            (
                "secondary-a",
                1,
                "`secondary-a` is not a key",
                "list the platforms",
            ),
            ("cmd-return", 5, "`return` is not a key", "pageup"),
            ("f0", 1, "`f0` is not a key", "`f1` to `f35`"),
            ("f36", 1, "`f36` is not a key", "`f1` to `f35`"),
            ("f05", 1, "`f05` is not a key", "`f1` to `f35`"),
            ("cmd+a", 1, "`cmd+a` is not a key", "use a single character"),
            (
                "ctrl-k  ctrl-",
                9,
                "there is no key after `ctrl`",
                "add a key",
            ),
            (
                "ж shift-shift-b",
                9,
                "the modifier `shift` is given twice",
                "remove",
            ),
        ] {
            let error = Keys::parse(text).expect_err(text);
            assert_eq!(error.column, column, "`{text}`: {error:?}");
            assert_eq!(error.message, message, "`{text}`");
            assert!(error.fix.contains(fix), "`{text}`: {error:?}");
        }
        let error = Keys::parse("cmd-A").unwrap_err().at("plugin a");
        assert_eq!(error.code, "keymap.invalid-keys");
        assert_eq!(error.place, "plugin a, column 5");
    }

    #[test]
    fn ui1_a_chord_starts_with_its_first_keystrokes() {
        let keys = |text| Keys::parse(text).unwrap();
        assert!(keys("ctrl-k ctrl-s").starts_with(&keys("ctrl-k")));
        assert!(keys("ctrl-k").starts_with(&keys("ctrl-k")));
        assert!(!keys("ctrl-k").starts_with(&keys("ctrl-k ctrl-s")));
        assert!(!keys("ctrl-k ctrl-s").starts_with(&keys("ctrl-s")));
    }
}

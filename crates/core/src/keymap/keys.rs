//! Keys of a binding: `cmd-shift-a`, `ctrl-k ctrl-s`. The syntax is described in `keymap.wit`.

use std::{fmt, str::FromStr};

use super::double_tap;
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

/// What a binding is bound to: one keystroke, a chord of several or a modifier that is pressed twice. The
/// last one is two keystrokes without modifiers whose key is the name of the modifier.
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

/// The names of what the mouse does (U46, docs/decisions/0191): its first button pressed once, twice or three times with
/// modifiers held, and the buttons at its side, which most mice have for Back and Forward.
const CLICKS: [&str; 3] = ["click", "doubleclick", "tripleclick"];
const SIDE_BUTTONS: [&str; 2] = ["button4", "button5"];

impl Keystroke {
    /// Whether it is of the mouse, not of the keyboard.
    pub fn is_of_the_mouse(&self) -> bool {
        let key = self.key.as_str();
        CLICKS.contains(&key) || SIDE_BUTTONS.contains(&key)
    }
}

impl Keys {
    /// Whether they are of the mouse: then there is one keystroke.
    pub fn is_of_the_mouse(&self) -> bool {
        self.0.iter().any(Keystroke::is_of_the_mouse)
    }

    /// Reads keys as WebCyclone writes them. A refusal of keys as people write them — `Ctrl+Alt+D`, `Cmd-Shift-K`,
    /// `control-a`, `⌘⇧P` — proposes the same keys written so that they are read: "write `ctrl-alt-d`". Keys that
    /// a refusal names in backticks are always read without an error: an agent that follows the fix does not end in
    /// another refusal (AG-6, review B of stage 5).
    pub fn parse(text: &str) -> Result<Self, SyntaxError> {
        as_written(text).map_err(|mut error| {
            if let Some(keys) = corrected(text) {
                error.fix = format!("write `{keys}`");
            }
            error
        })
    }

    /// The modifier that is pressed and released twice in a row: `shift` of `shift shift`.
    pub fn doubled_modifier(&self) -> Option<&str> {
        match self.0.as_slice() {
            [first, second] if first == second && first.modifiers == Modifiers::default() => {
                double_tap::written_twice(&[&first.key, &second.key])
            }
            _ => None,
        }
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

/// [`Keys::parse`] without the guess of what was meant.
fn as_written(text: &str) -> Result<Keys, SyntaxError> {
    let mut sources = Vec::new();
    let mut at = 0;
    while let Some(start) = text[at..].find(|c: char| !c.is_whitespace()) {
        let start = at + start;
        let rest = &text[start..];
        let length = rest.find(char::is_whitespace).unwrap_or(rest.len());
        sources.push((start, &rest[..length]));
        at = start + length;
    }
    if let Some(modifier) = doubled_modifier(text, &sources)? {
        let tap = Keystroke {
            modifiers: Modifiers::default(),
            key: modifier.to_owned(),
        };
        return Ok(Keys(vec![tap.clone(), tap]));
    }
    let keystrokes = sources.into_iter();
    let keystrokes = keystrokes.map(|(start, source)| keystroke(text, start, source));
    let keystrokes = keystrokes.collect::<Result<Vec<_>, _>>()?;
    if keystrokes.len() > 1 && keystrokes.iter().any(Keystroke::is_of_the_mouse) {
        let fix = "write the click or the button alone, with its modifiers";
        return Err(error(text, 0, "the mouse is no part of a chord", fix));
    }
    if keystrokes.is_empty() {
        return Err(error(text, 0, "there are no keys", "correct the keys"));
    }
    Ok(Keys(keystrokes))
}

/// What other programs and people call the modifiers, and the name WebCyclone gives each.
const MODIFIER_NAMES: [(&str, &str); 19] = [
    ("fn", "fn"),
    ("function", "fn"),
    ("ctrl", "ctrl"),
    ("control", "ctrl"),
    ("ctl", "ctrl"),
    ("⌃", "ctrl"),
    ("alt", "alt"),
    ("option", "alt"),
    ("opt", "alt"),
    ("⌥", "alt"),
    ("cmd", "cmd"),
    ("command", "cmd"),
    ("super", "cmd"),
    ("win", "cmd"),
    ("windows", "cmd"),
    ("meta", "cmd"),
    ("⌘", "cmd"),
    ("shift", "shift"),
    ("⇧", "shift"),
];

/// What other programs and people call some keys, and the name WebCyclone gives each.
const KEY_NAMES: [(&str, &str); 22] = [
    ("return", "enter"),
    ("↵", "enter"),
    ("⏎", "enter"),
    ("esc", "escape"),
    ("del", "delete"),
    ("ins", "insert"),
    ("pgup", "pageup"),
    ("pgdn", "pagedown"),
    ("pgdown", "pagedown"),
    ("page_up", "pageup"),
    ("page_down", "pagedown"),
    ("spacebar", "space"),
    ("arrowup", "up"),
    ("arrowdown", "down"),
    ("arrowleft", "left"),
    ("arrowright", "right"),
    ("↑", "up"),
    ("↓", "down"),
    ("←", "left"),
    ("→", "right"),
    ("⌫", "backspace"),
    ("⇥", "tab"),
];

/// The keys that `text`, as a person or another program writes them, most likely means, written as WebCyclone reads
/// them: `Ctrl+Alt+D` → `ctrl-alt-d`, `⌘⇧P` → `cmd-shift-p`, `Control-Return` → `ctrl-enter`. `None` when the guess
/// is not keys either, or is the text itself.
fn corrected(text: &str) -> Option<String> {
    let words: Vec<String> = text
        .split_whitespace()
        .map(corrected_keystroke)
        .collect::<Option<_>>()?;
    let guess = words.join(" ");
    let keys = as_written(&guess).ok()?.to_string();
    (keys != text).then_some(keys)
}

/// One keystroke of [`corrected`]: modifiers by any of their names, joined by `+`, `-` or nothing (`⌘⇧p`), then a
/// key by any of its names, in any case.
fn corrected_keystroke(word: &str) -> Option<String> {
    let lower = word.to_lowercase();
    let mut rest = lower.as_str();
    let mut parts: Vec<&str> = Vec::new();
    'modifiers: loop {
        for (name, ours) in MODIFIER_NAMES {
            let Some(after) = rest.strip_prefix(name) else {
                continue;
            };
            let is_symbol = !name.is_ascii();
            let after = match after.strip_prefix(['+', '-']) {
                Some(after) => after,
                None if is_symbol => after,
                None => continue,
            };
            if after.is_empty() {
                continue;
            }
            parts.push(ours);
            rest = after;
            continue 'modifiers;
        }
        break;
    }
    let key = KEY_NAMES
        .iter()
        .find(|(name, _)| *name == rest)
        .map_or(rest, |(_, ours)| ours);
    if key.is_empty() {
        return None;
    }
    parts.push(key);
    Some(parts.join("-"))
}

/// The modifier of keys that are nothing but a modifier, twice. In other keys one without a key has no
/// meaning: a chord cannot contain it.
fn doubled_modifier<'a>(
    text: &str,
    sources: &[(usize, &'a str)],
) -> Result<Option<&'a str>, SyntaxError> {
    let is_alone = |&&(_, source): &&(usize, &str)| is_modifier(source);
    let words: Vec<&str> = sources.iter().map(|(_, source)| *source).collect();
    if let Some(modifier) = double_tap::written_twice(&words) {
        return Ok(Some(modifier));
    }
    match sources {
        // What is wrong with a single one is said where the key is read.
        [_] | [] => Ok(None),
        _ => match sources.iter().find(is_alone) {
            Some((start, modifier)) => Err(error(
                text,
                *start,
                "a modifier alone can only be doubled",
                match *modifier {
                    "fn" => "add a key: fn cannot be doubled".to_owned(),
                    modifier => {
                        format!("write `{modifier} {modifier}` and nothing else, or add a key")
                    }
                },
            )),
            None => Ok(None),
        },
    }
}

fn is_modifier(name: &str) -> bool {
    let mut modifiers = Modifiers::default();
    let mut names = modifiers.named().into_iter();
    names.any(|(modifier, _)| modifier == name)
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
    let read = Keystroke {
        modifiers,
        key: key.to_owned(),
    };
    if CLICKS.contains(&key) && !(modifiers.ctrl || modifiers.alt || modifiers.cmd) {
        let message = format!("`{source}` puts the caret or selects");
        let fix = format!("hold a modifier: `cmd-{source}`, `ctrl-{source}` or `alt-{source}`");
        return Err(error(text, start, message, fix));
    }
    if is_key || read.is_of_the_mouse() {
        return Ok(read);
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

/// Why `key` is not a key, and how to write what was meant. The fix names in backticks only keys that are read
/// (`is_read`): what it cannot correct it says in words.
fn wrong_key(text: &str, offset: usize, key: &str) -> SyntaxError {
    let is_read = |keys: &str| as_written(keys).is_ok();
    let one_key = || {
        format!(
            "a single character, `f1` to `f35` or one of: {}, {}, {}",
            NAMED.join(", "),
            CLICKS.join(", "),
            SIDE_BUTTONS.join(", ")
        )
    };
    let lower = key.to_lowercase();
    if lower != key {
        let message = format!("`{key}` is not lowercase");
        let fix = match is_read(&lower) {
            true => format!("write `{lower}`"),
            false => format!("write the key in lowercase: {}", one_key()),
        };
        return error(text, offset, message, fix);
    }
    let without_dash = key.strip_suffix('-').unwrap_or(key);
    if is_modifier(without_dash) {
        let message = format!("there is no key after `{without_dash}`");
        return error(text, offset, message, "add a key");
    }
    let fix = match key.split_once('-') {
        Some(("secondary", rest))
            if is_read(&format!("cmd-{rest}")) && is_read(&format!("ctrl-{rest}")) =>
        {
            format!(
                "write `cmd-{rest}` for macOS and `ctrl-{rest}` for Windows and Linux, and list the platforms of each \
             binding"
            )
        }
        Some(("secondary", _)) => {
            "write cmd or ctrl instead of secondary and list the platforms of the binding"
                .to_owned()
        }
        Some(_) => "join modifiers and one key with dashes, separate keystrokes with spaces".into(),
        None => format!("use {}", one_key()),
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
         lowercase; several keystrokes are separated with spaces; a modifier alone is given twice",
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

    /// U46: a click with modifiers and a side button are keys that stand alone.
    #[test]
    fn u46_ui132_the_mouse_has_keys() {
        for keys in [
            "cmd-click",
            "alt-cmd-doubleclick",
            "ctrl-shift-tripleclick",
            "button4",
        ] {
            assert_eq!(printed(keys), keys);
            assert!(Keys::parse(keys).unwrap().is_of_the_mouse(), "{keys}");
        }
        assert_eq!(printed("shift-button5"), "shift-button5");
        assert!(!Keys::parse("cmd-b").unwrap().is_of_the_mouse());
        for wrong in [
            "click",
            "shift-click",
            "doubleclick",
            "cmd-k cmd-click",
            "button6",
        ] {
            assert!(Keys::parse(wrong).is_err(), "{wrong}");
        }
        let error = Keys::parse("shift-click").unwrap_err();
        assert!(error.fix.contains("`cmd-shift-click`"), "{}", error.fix);
        assert!(Keys::parse("cmd-shift-click").is_ok());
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
            ("shift shift", "shift shift"),
            (" alt\talt ", "alt alt"),
            ("ctrl ctrl", "ctrl ctrl"),
            ("cmd cmd", "cmd cmd"),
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

    /// NAV-6: a pair is a gesture of its own, not a chord.
    #[test]
    fn nav6_a_modifier_is_doubled_only_as_the_whole_of_the_keys() {
        for modifier in ["shift", "ctrl", "alt", "cmd"] {
            let keys = Keys::parse(&format!("{modifier} {modifier}")).unwrap();
            assert_eq!(keys.doubled_modifier(), Some(modifier));
            let [first, second] = keys.keystrokes() else {
                panic!("{keys:?}");
            };
            assert_eq!(first, second);
            assert_eq!(first.modifiers, Modifiers::default());
            assert_eq!(first.key, modifier);
        }
        for text in [
            "shift-a",
            "a a",
            "ctrl-k ctrl-k",
            "up up",
            "shift-up shift-up",
        ] {
            assert_eq!(
                Keys::parse(text).unwrap().doubled_modifier(),
                None,
                "{text}"
            );
        }
        for (text, column) in [
            ("shift shift shift", 1),
            ("shift ctrl", 1),
            ("shift a", 1),
            ("ctrl-k shift", 8),
            ("a shift shift", 3),
            ("shift shift-a", 1),
            ("fn fn", 1),
        ] {
            let error = Keys::parse(text).expect_err(text);
            assert_eq!(error.column, column, "`{text}`: {error:?}");
            assert_eq!(error.message, "a modifier alone can only be doubled");
            assert!(error.fix.contains("add a key"), "`{text}`: {error:?}");
        }
        // A pair is not the start of anything.
        let keys = |text| Keys::parse(text).unwrap();
        assert!(!keys("ctrl-k ctrl-s").starts_with(&keys("ctrl ctrl")));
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
            ("cmd-A", 5, "`A` is not lowercase", "write `cmd-a`"),
            ("Cmd-a", 1, "`Cmd-a` is not lowercase", "write `cmd-a`"),
            (
                "cmd-Enter",
                5,
                "`Enter` is not lowercase",
                "write `cmd-enter`",
            ),
            ("cmd-Ж", 5, "`Ж` is not lowercase", "write `cmd-ж`"),
            ("cmd-Foo", 5, "`Foo` is not lowercase", "a single character"),
            ("super-a", 1, "`super-a` is not a key", "write `cmd-a`"),
            (
                "shift-win-a",
                7,
                "`win-a` is not a key",
                "write `cmd-shift-a`",
            ),
            ("control-a", 1, "`control-a` is not a key", "write `ctrl-a`"),
            ("option-a", 1, "`option-a` is not a key", "write `alt-a`"),
            (
                "secondary-a",
                1,
                "`secondary-a` is not a key",
                "list the platforms",
            ),
            (
                "cmd-return",
                5,
                "`return` is not a key",
                "write `cmd-enter`",
            ),
            ("cmd-retour", 5, "`retour` is not a key", "pageup"),
            ("f0", 1, "`f0` is not a key", "`f1` to `f35`"),
            ("f36", 1, "`f36` is not a key", "`f1` to `f35`"),
            ("f05", 1, "`f05` is not a key", "`f1` to `f35`"),
            ("cmd+a", 1, "`cmd+a` is not a key", "write `cmd-a`"),
            (
                "Ctrl+Alt+D",
                1,
                "`Ctrl+Alt+D` is not lowercase",
                "write `ctrl-alt-d`",
            ),
            (
                "ctrl+alt+d",
                1,
                "`ctrl+alt+d` is not a key",
                "write `ctrl-alt-d`",
            ),
            ("⌘⇧P", 1, "`⌘⇧P` is not lowercase", "write `cmd-shift-p`"),
            (
                "Control-Return",
                1,
                "`Control-Return` is not lowercase",
                "write `ctrl-enter`",
            ),
            (
                "Ctrl+K Ctrl+S",
                1,
                "`Ctrl+K` is not lowercase",
                "write `ctrl-k ctrl-s`",
            ),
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

    /// AG-6 (review B of stage 5): whatever keys the fix of a refusal names in backticks are read without an error —
    /// for keys as people and other programs write them, and for any text at all. The texts are made by a small
    /// generator with a fixed seed: the same ones on every run.
    #[test]
    fn ag6_every_keys_a_fix_proposes_are_read() {
        let modifiers = [
            "",
            "ctrl",
            "Ctrl",
            "CTRL",
            "control",
            "Control",
            "ctl",
            "alt",
            "Alt",
            "option",
            "Opt",
            "cmd",
            "Cmd",
            "command",
            "Super",
            "win",
            "Meta",
            "shift",
            "Shift",
            "fn",
            "function",
            "⌘",
            "⇧",
            "⌥",
            "⌃",
            "secondary",
        ];
        let separators = ["-", "+", "", " ", "--", "++"];
        let keys = [
            "a",
            "A",
            "d",
            "K",
            "1",
            "-",
            "+",
            "[",
            "Enter",
            "return",
            "Esc",
            "PgUp",
            "Space",
            "spacebar",
            "F5",
            "f36",
            "Left",
            "ArrowLeft",
            "←",
            "Tab",
            "Ж",
            "é",
            "Foo",
            "",
        ];
        let mut texts = Vec::new();
        for first in modifiers {
            for second in modifiers {
                for separator in separators {
                    for key in keys {
                        let parts: Vec<&str> = [first, second, key]
                            .into_iter()
                            .filter(|part| !part.is_empty())
                            .collect();
                        texts.push(parts.join(separator));
                    }
                }
            }
        }
        // Any text of these characters, of up to 12 of them.
        let alphabet: Vec<char> = "aAdK1-+ ⌘⇧ctrlCTRLshiftSHIFTmdnfe5[".chars().collect();
        let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
        for _ in 0..20_000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let length = (state % 13) as usize;
            let text: String = (0..length)
                .map(|index| {
                    let at = (state >> (index * 5 % 59)) as usize % alphabet.len();
                    alphabet[at]
                })
                .collect();
            texts.push(text);
        }
        let mut refused = 0;
        for text in &texts {
            let Err(error) = Keys::parse(text) else {
                continue;
            };
            refused += 1;
            for proposed in error.fix.split('`').skip(1).step_by(2) {
                assert!(
                    Keys::parse(proposed).is_ok(),
                    "`{text}`: the fix {:?} names `{proposed}`, which is refused: {:?}",
                    error.fix,
                    Keys::parse(proposed).err()
                );
            }
        }
        assert!(refused > 10_000, "the texts are mostly refused: {refused}");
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

//! A keystroke as the keymap writes it (`ctrl-shift-tab`, `cmd-}`, `alt-cmd-~`) as the keys of the keyboard:
//! the code of the key (the U.S. layout names it) and the modifiers. The system gives the characters.

/// The event of one keystroke.
#[derive(Clone, Debug)]
pub struct Stroke {
    pub code: u16,
    /// Shift, Control, Option and Command, as `NSEventModifierFlags`.
    pub modifier_flags: usize,
    /// The key of a modifier, for the event of the modifiers.
    pub modifier_code: u16,
    /// What the key adds itself: the function key, the numeric pad of the arrows.
    pub key_flags: usize,
}

const SHIFT: usize = 1 << 17;
const CONTROL: usize = 1 << 18;
const OPTION: usize = 1 << 19;
const COMMAND: usize = 1 << 20;
const NUMERIC_PAD: usize = 1 << 21;
const FUNCTION: usize = 1 << 23;

/// The keys with a character: the code, the character, the character with Shift.
const CHARACTERS: &[(u16, &str, &str)] = &[
    (0, "a", "A"),
    (1, "s", "S"),
    (2, "d", "D"),
    (3, "f", "F"),
    (4, "h", "H"),
    (5, "g", "G"),
    (6, "z", "Z"),
    (7, "x", "X"),
    (8, "c", "C"),
    (9, "v", "V"),
    (11, "b", "B"),
    (12, "q", "Q"),
    (13, "w", "W"),
    (14, "e", "E"),
    (15, "r", "R"),
    (16, "y", "Y"),
    (17, "t", "T"),
    (18, "1", "!"),
    (19, "2", "@"),
    (20, "3", "#"),
    (21, "4", "$"),
    (22, "6", "^"),
    (23, "5", "%"),
    (24, "=", "+"),
    (25, "9", "("),
    (26, "7", "&"),
    (27, "-", "_"),
    (28, "8", "*"),
    (29, "0", ")"),
    (30, "]", "}"),
    (31, "o", "O"),
    (32, "u", "U"),
    (33, "[", "{"),
    (34, "i", "I"),
    (35, "p", "P"),
    (37, "l", "L"),
    (38, "j", "J"),
    (39, "'", "\""),
    (40, "k", "K"),
    (41, ";", ":"),
    (42, "\\", "|"),
    (43, ",", "<"),
    (44, "/", "?"),
    (45, "n", "N"),
    (46, "m", "M"),
    (47, ".", ">"),
    (50, "`", "~"),
];

/// The keys with a name: the code, the name, the character AppKit gives, the flags of the key.
const NAMED: &[(u16, &str, &str, usize)] = &[
    (36, "enter", "\r", 0),
    (48, "tab", "\t", 0),
    (49, "space", " ", 0),
    (51, "backspace", "\u{7f}", 0),
    (53, "escape", "\u{1b}", 0),
    (117, "delete", "\u{F728}", FUNCTION),
    (115, "home", "\u{F729}", FUNCTION),
    (119, "end", "\u{F72B}", FUNCTION),
    (116, "pageup", "\u{F72C}", FUNCTION),
    (121, "pagedown", "\u{F72D}", FUNCTION),
    (126, "up", "\u{F700}", FUNCTION | NUMERIC_PAD),
    (125, "down", "\u{F701}", FUNCTION | NUMERIC_PAD),
    (123, "left", "\u{F702}", FUNCTION | NUMERIC_PAD),
    (124, "right", "\u{F703}", FUNCTION | NUMERIC_PAD),
    (122, "f1", "\u{F704}", FUNCTION),
    (120, "f2", "\u{F705}", FUNCTION),
    (99, "f3", "\u{F706}", FUNCTION),
    (118, "f4", "\u{F707}", FUNCTION),
    (96, "f5", "\u{F708}", FUNCTION),
    (97, "f6", "\u{F709}", FUNCTION),
    (98, "f7", "\u{F70A}", FUNCTION),
    (100, "f8", "\u{F70B}", FUNCTION),
    (101, "f9", "\u{F70C}", FUNCTION),
    (109, "f10", "\u{F70D}", FUNCTION),
    (103, "f11", "\u{F70E}", FUNCTION),
    (111, "f12", "\u{F70F}", FUNCTION),
];

/// The event of a keystroke written as the keymap writes it; `None` for a key the table does not have.
pub fn stroke(text: &str) -> Option<Stroke> {
    let mut rest = text;
    let (mut shift, mut control, mut option, mut command) = (false, false, false, false);
    loop {
        let found = ["ctrl", "alt", "shift", "cmd"].into_iter().find(|name| {
            rest.len() > name.len() + 1
                && rest.starts_with(name)
                && rest[name.len()..].starts_with('-')
        });
        let Some(name) = found else { break };
        match name {
            "ctrl" => control = true,
            "alt" => option = true,
            "shift" => shift = true,
            _ => command = true,
        }
        rest = &rest[name.len() + 1..];
    }
    let (code, key_flags) =
        if let Some(&(code, _, _, flags)) = NAMED.iter().find(|(_, name, _, _)| *name == rest) {
            (code, flags)
        } else if let Some(&(code, plain, shifted)) = CHARACTERS
            .iter()
            .find(|(_, plain, shifted)| *plain == rest || *shifted == rest)
        {
            // `cmd-}` is Shift with `]`.
            if shifted == rest && plain != rest {
                shift = true;
            }
            (code, 0)
        } else {
            return None;
        };
    let mut modifier_flags = 0;
    let mut modifier_code = 0;
    for (on, flag, code) in [
        (shift, SHIFT, 56),
        (option, OPTION, 58),
        (control, CONTROL, 59),
        (command, COMMAND, 55),
    ] {
        if on {
            modifier_flags |= flag;
            modifier_code = code;
        }
    }
    Some(Stroke {
        code,
        modifier_flags,
        modifier_code,
        key_flags,
    })
}

/// Whether the keystroke has Command or Control: a key equivalent of AppKit.
pub fn is_shortcut(stroke: &Stroke) -> bool {
    stroke.modifier_flags & (COMMAND | CONTROL) != 0
}

//! Keys of Rune, pastes and the mouse as the bytes a terminal of the kind `xterm-256color` sends (report of the probe of
//! the terminal, "Клавиши"). What `alacritty_terminal` does not do: it is a model of the screen, the input is the
//! terminal's own. The bytes are the ones of `main` for the same keys (docs/decisions/0160).

use alacritty_terminal::term::TermMode;
use rune::{Key, KeyEvent, Mods};

use crate::{COMPLETE_KEYS, EDITOR_TAB_KEYS, KEPT_BY_THE_IDE, SPLIT_KEYS, VIEW_KEYS};

/// Whether this build is for macOS: Cmd is the IDE's there, and the commands of the view have keys with Cmd.
const MACOS: bool = cfg!(target_os = "macos");

/// The parameter of the modifiers in `CSI 1 ; m X`: 1 + Shift 1 + Alt 2 + Ctrl 4.
fn modifier_code(mods: Mods) -> u8 {
    1 + u8::from(mods.shift) + 2 * u8::from(mods.alt) + 4 * u8::from(mods.ctrl)
}

/// The bytes of a key, or `None` when it is not for the terminal (Cmd on macOS, the Super key: the IDE's).
/// `option_as_meta`: Alt sends Esc before the key instead of the character macOS makes of it; `key_base` is the
/// character the key types without modifiers (`Tx::key_base`), `a` for the `å` of Option+A.
pub fn to_bytes(
    event: &KeyEvent,
    key_base: Option<char>,
    mode: TermMode,
    option_as_meta: bool,
) -> Option<Vec<u8>> {
    if has_cmd(event) {
        return None;
    }
    let m = event.mods;
    let code = modifier_code(m);
    let app_cursor = mode.contains(TermMode::APP_CURSOR);
    let csi = |final_byte: char| -> Vec<u8> {
        if code == 1 {
            let prefix = if app_cursor { "\x1bO" } else { "\x1b[" };
            format!("{prefix}{final_byte}").into_bytes()
        } else {
            format!("\x1b[1;{code}{final_byte}").into_bytes()
        }
    };
    let tilde = |number: u8| -> Vec<u8> {
        if code == 1 {
            format!("\x1b[{number}~").into_bytes()
        } else {
            format!("\x1b[{number};{code}~").into_bytes()
        }
    };
    let ss3 = |final_byte: char| -> Vec<u8> {
        if code == 1 {
            format!("\x1bO{final_byte}").into_bytes()
        } else {
            format!("\x1b[1;{code}{final_byte}").into_bytes()
        }
    };
    let escaped = |bytes: &[u8]| -> Vec<u8> {
        let mut out = Vec::with_capacity(bytes.len() + 1);
        if m.alt {
            out.push(0x1b);
        }
        out.extend_from_slice(bytes);
        out
    };
    let bytes = match &event.key {
        // A new line in a text that Enter sends, as Claude Code and other programs of agents read it (U4, UI-153); xterm
        // sends the same as for Enter, and nobody could tell the two.
        Key::Enter if m.shift => b"\x1b\r".to_vec(),
        Key::Enter => escaped(b"\r"),
        Key::Backspace if m.ctrl => escaped(b"\x08"),
        Key::Backspace => escaped(b"\x7f"),
        Key::Tab if m.shift => b"\x1b[Z".to_vec(),
        Key::Tab => escaped(b"\t"),
        Key::Escape => escaped(b"\x1b"),
        Key::Up => csi('A'),
        Key::Down => csi('B'),
        Key::Right => csi('C'),
        Key::Left => csi('D'),
        Key::Home => csi('H'),
        Key::End => csi('F'),
        Key::Insert => tilde(2),
        Key::Delete => tilde(3),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::Function(number) => match number {
            1 => ss3('P'),
            2 => ss3('Q'),
            3 => ss3('R'),
            4 => ss3('S'),
            5 => tilde(15),
            6 => tilde(17),
            7 => tilde(18),
            8 => tilde(19),
            9 => tilde(20),
            10 => tilde(21),
            11 => tilde(23),
            12 => tilde(24),
            _ => return None,
        },
        // Off macOS a key with Ctrl comes as the character of the US key with `cmd` and `ctrl`.
        Key::Command(c) if m.ctrl => escaped(&[control_byte(*c)?]),
        Key::Command(_) => return None,
        Key::Text(text) if m.ctrl => {
            let mut chars = text.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if c.is_control() => escaped(text.as_bytes()),
                (Some(c), None) => escaped(&[control_byte(c.to_ascii_lowercase())?]),
                _ => return None,
            }
        }
        Key::Text(text) if m.alt && option_as_meta => {
            let mut typed = match key_base {
                // macOS makes `å` of Option+A: the key itself is sent after Esc.
                Some(base) if !text.is_ascii() && base.is_ascii() => base.to_string(),
                _ => text.clone(),
            };
            if m.shift && typed.chars().count() == 1 {
                typed = typed.to_uppercase();
            }
            escaped(typed.as_bytes())
        }
        Key::Text(text) if !text.is_empty() => text.as_bytes().to_vec(),
        _ => return None,
    };
    Some(bytes)
}

/// Ctrl with a key: the C0 control of xterm.
fn control_byte(c: char) -> Option<u8> {
    Some(match c {
        'a'..='z' => c as u8 - b'a' + 1,
        '@' | '2' | ' ' => 0,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '^' | '6' => 0x1e,
        '_' | '7' | '/' | '-' => 0x1f,
        '8' | '?' => 0x7f,
        _ => return None,
    })
}

/// Whether the key is with Cmd of macOS, or with the Super key: the IDE's or the system's, never the program's.
pub fn has_cmd(event: &KeyEvent) -> bool {
    event.mods.logo || (MACOS && event.mods.cmd)
}

/// Whether the IDE keeps the key over the terminal: the bindings of [`KEPT_BY_THE_IDE`] in the context of the
/// terminal, the one that takes a tab into the editors and back, and off macOS the keys of the commands of the view
/// ([`VIEW_KEYS`]: Ctrl+Shift+T…), which on macOS have Cmd ([`has_cmd`]). The terminal leaves them to the keymap of the
/// window.
pub fn is_kept_by_the_ide(event: &KeyEvent) -> bool {
    let kept = KEPT_BY_THE_IDE.iter().map(|(_, keys)| *keys);
    let of_the_view = VIEW_KEYS
        .iter()
        .filter(|_| !MACOS)
        .map(|(_, _, others)| *others);
    kept.chain([EDITOR_TAB_KEYS])
        .chain(of_the_view)
        .filter(|keys| !keys.is_empty())
        .any(|keys| matches(keys, event))
}

/// Whether a key goes over the terminals of a split tab ([`SPLIT_KEYS`]), which are keys of macOS.
pub fn is_for_a_split(event: &KeyEvent) -> bool {
    MACOS && SPLIT_KEYS.iter().any(|(_, keys)| matches(keys, event))
}

/// Whether a key asks for the completions of the shell ([`COMPLETE_KEYS`]).
pub fn is_for_completions(event: &KeyEvent) -> bool {
    let (macos, others) = COMPLETE_KEYS;
    matches(if MACOS { macos } else { others }, event)
}

/// A key without modifiers.
pub fn is_plain(event: &KeyEvent) -> bool {
    event.mods == Mods::NONE
}

pub fn is_plain_or_shift(event: &KeyEvent) -> bool {
    matches!(event.mods, Mods::NONE | Mods::SHIFT)
}

/// Alt+C, Match Case of the fields of a search. macOS makes `ç` of it: `key_base` is the key itself.
pub fn is_match_case(event: &KeyEvent, key_base: Option<char>) -> bool {
    let m = event.mods;
    let is_alone = m.alt && !m.ctrl && !m.shift && !m.logo && !m.cmd;
    let is_c = match &event.key {
        Key::Text(text) => key_base == Some('c') || text.eq_ignore_ascii_case("c"),
        _ => false,
    };
    is_alone && is_c
}

/// Whether a keystroke of the keymap (`ctrl-shift-tab`, `alt-f12`) is this key.
fn matches(keystroke: &str, event: &KeyEvent) -> bool {
    let mut parts: Vec<&str> = keystroke.split('-').collect();
    let Some(key) = parts.pop() else {
        return false;
    };
    let has = |name: &str| parts.contains(&name);
    let m = event.mods;
    if has("shift") != m.shift || has("alt") != m.alt || has("ctrl") != m.ctrl {
        return false;
    }
    if has("cmd") != has_cmd(event) {
        return false;
    }
    let name = match &event.key {
        Key::Function(number) => format!("f{number}"),
        Key::Escape => "escape".into(),
        Key::Enter => "enter".into(),
        Key::Tab => "tab".into(),
        Key::Right => "right".into(),
        Key::Left => "left".into(),
        Key::Text(text) if text == " " => "space".into(),
        Key::Text(text) => text.to_lowercase(),
        Key::Command(c) => c.to_lowercase().collect(),
        _ => return false,
    };
    name == key
}

/// A paste: bracketed when the program asked for it (DECSET 2004). The end marker inside the text is removed, so that
/// a pasted text cannot end the bracket and run as typed.
pub fn paste(text: &str, mode: TermMode) -> Vec<u8> {
    if mode.contains(TermMode::BRACKETED_PASTE) {
        let clean = text.replace("\x1b[201~", "").replace('\x1b', "");
        format!("\x1b[200~{clean}\x1b[201~").into_bytes()
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
}

/// A mouse report: SGR (1006) when asked for, the old form of X10 otherwise. `column` and `line` from 0.
pub fn mouse_report(
    button: MouseButton,
    pressed: bool,
    motion: bool,
    column: usize,
    line: usize,
    mods: Mods,
    mode: TermMode,
) -> Option<Vec<u8>> {
    let mut code: u32 = match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
        MouseButton::WheelUp => 64,
        MouseButton::WheelDown => 65,
    };
    if motion {
        code += 32;
    }
    code += 4 * u32::from(mods.shift) + 8 * u32::from(mods.alt) + 16 * u32::from(mods.ctrl);
    if mode.contains(TermMode::SGR_MOUSE) {
        let end = if pressed { 'M' } else { 'm' };
        return Some(format!("\x1b[<{code};{};{}{end}", column + 1, line + 1).into_bytes());
    }
    if !pressed {
        code = 3 + (code & !3);
    }
    let (x, y) = (column + 1 + 32, line + 1 + 32);
    if x > 255 || y > 255 {
        return None;
    }
    Some(vec![0x1b, b'[', b'M', (32 + code) as u8, x as u8, y as u8])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key as a keystroke of `main`'s tests writes it (`ctrl-left`, `alt-b`), as Rune gives it on this system.
    pub(crate) fn key(text: &str) -> KeyEvent {
        let mut parts: Vec<&str> = text.split('-').collect();
        let name = parts.pop().expect("a key");
        let has = |part: &str| parts.contains(&part);
        let ctrl = has("ctrl");
        let cmd = has("cmd") || (ctrl && !MACOS);
        let mods = Mods {
            shift: has("shift"),
            cmd,
            alt: has("alt"),
            ctrl,
            logo: has("cmd") && MACOS,
        };
        let key = match name {
            "enter" => Key::Enter,
            "backspace" => Key::Backspace,
            "tab" => Key::Tab,
            "escape" => Key::Escape,
            "up" => Key::Up,
            "down" => Key::Down,
            "left" => Key::Left,
            "right" => Key::Right,
            "home" => Key::Home,
            "end" => Key::End,
            "pageup" => Key::PageUp,
            "pagedown" => Key::PageDown,
            "insert" => Key::Insert,
            "delete" => Key::Delete,
            "space" => Key::Text(" ".into()),
            name if name.len() > 1 && name.starts_with('f') => {
                Key::Function(name[1..].parse().expect("a function key"))
            }
            // Cmd on macOS, Ctrl elsewhere: the character of the key, as Rune gives it.
            name if cmd => Key::Command(name.chars().next().expect("a character")),
            name => Key::Text(name.into()),
        };
        KeyEvent { key, mods }
    }

    fn bytes(text: &str) -> Vec<u8> {
        to_bytes(&key(text), None, TermMode::default(), true).unwrap_or_default()
    }

    /// RUN-1, RU-7: the keys as xterm sends them — the same bytes as `main`.
    #[test]
    fn run1_ru7_keys_as_xterm_sends_them() {
        assert_eq!(bytes("enter"), b"\r");
        assert_eq!(bytes("ctrl-c"), [3]);
        assert_eq!(bytes("ctrl-d"), [4]);
        assert_eq!(bytes("ctrl-["), [0x1b]);
        assert_eq!(bytes("ctrl-space"), [0]);
        assert_eq!(bytes("up"), b"\x1b[A");
        assert_eq!(bytes("ctrl-left"), b"\x1b[1;5D");
        assert_eq!(bytes("shift-tab"), b"\x1b[Z");
        assert_eq!(bytes("f1"), b"\x1bOP");
        assert_eq!(bytes("f5"), b"\x1b[15~");
        assert_eq!(bytes("shift-f5"), b"\x1b[15;2~");
        assert_eq!(bytes("alt-b"), b"\x1bb");
        assert_eq!(bytes("alt-shift-b"), b"\x1bB");
        assert_eq!(bytes("alt-backspace"), b"\x1b\x7f");
        assert_eq!(bytes("ctrl-backspace"), b"\x08");
        assert_eq!(bytes("pageup"), b"\x1b[5~");
        assert_eq!(bytes("delete"), b"\x1b[3~");
        assert_eq!(bytes("a"), b"a");
        let app = to_bytes(&key("up"), None, TermMode::APP_CURSOR, true);
        assert_eq!(app.as_deref(), Some(&b"\x1bOA"[..]));
        if MACOS {
            assert_eq!(
                to_bytes(&key("cmd-c"), None, TermMode::default(), true),
                None
            );
        }
        // Option+A of macOS is `å`; as Meta it is Esc and the key itself, else the character.
        let option_a = KeyEvent {
            key: Key::Text("å".into()),
            mods: Mods::ALT,
        };
        let meta = to_bytes(&option_a, Some('a'), TermMode::default(), true);
        assert_eq!(meta.as_deref(), Some(&b"\x1ba"[..]));
        let typed = to_bytes(&option_a, Some('a'), TermMode::default(), false);
        assert_eq!(typed.as_deref(), Some("å".as_bytes()));
    }

    /// RUN-1: the keys the IDE keeps over the terminal reach the keymap of the window, the others the shell.
    #[test]
    fn run1_ru7_the_keys_the_ide_keeps() {
        for kept in ["alt-f12", "shift-escape", "ctrl-tab", "ctrl-shift-tab"] {
            assert!(is_kept_by_the_ide(&key(kept)), "{kept}");
        }
        for shell in ["escape", "f12", "tab", "ctrl-c", "alt-left", "up"] {
            if MACOS || shell != "alt-left" {
                assert!(!is_kept_by_the_ide(&key(shell)), "{shell}");
            }
        }
        assert_eq!(is_kept_by_the_ide(&key("ctrl-shift-t")), !MACOS);
        assert!(is_kept_by_the_ide(&key(EDITOR_TAB_KEYS)));
    }

    /// U29, UI-150: the keys of the completions are with the space bar.
    #[test]
    fn u29_ui150_the_keys_of_the_completions() {
        let (macos, others) = COMPLETE_KEYS;
        let (own, other) = if MACOS {
            (macos, others)
        } else {
            (others, macos)
        };
        assert!(is_for_completions(&key(own)));
        assert!(!is_for_completions(&key(other)));
        assert!(!is_for_completions(&key("space")));
    }

    /// U4, UI-144: Alt+C is Match Case, also where the keyboard makes another character of it; with one more modifier, or
    /// without Alt, it is not.
    #[test]
    fn u4_ui144_the_key_of_match_case() {
        let typed = |text: &str, mods| KeyEvent {
            key: Key::Text(text.into()),
            mods,
        };
        assert!(is_match_case(&typed("ç", Mods::ALT), Some('c')));
        assert!(is_match_case(&typed("c", Mods::ALT), None));
        assert!(is_match_case(&typed("C", Mods::ALT), None));
        assert!(!is_match_case(&typed("ç", Mods::ALT), None));
        assert!(!is_match_case(&typed("v", Mods::ALT), Some('v')));
        for others in ["alt-shift-c", "ctrl-alt-c", "c"] {
            let mods = key(others).mods;
            assert!(!is_match_case(&typed("c", mods), Some('c')), "{others}");
        }
        assert!(!is_match_case(&key("alt-enter"), Some('c')));
    }

    #[test]
    fn run1_a_bracketed_paste_cannot_end_its_bracket() {
        let text = "echo 1\x1b[201~\nrm -rf x\n";
        let pasted = paste(text, TermMode::BRACKETED_PASTE);
        let pasted = String::from_utf8(pasted).expect("text");
        assert_eq!(pasted.matches("\x1b[201~").count(), 1);
        assert!(pasted.ends_with("\x1b[201~"));
        assert_eq!(paste("a\nb", TermMode::default()), b"a\rb");
    }

    #[test]
    fn run1_mouse_reports() {
        let none = Mods::NONE;
        let sgr = mouse_report(
            MouseButton::Left,
            true,
            false,
            4,
            2,
            none,
            TermMode::SGR_MOUSE,
        );
        assert_eq!(sgr.as_deref(), Some(&b"\x1b[<0;5;3M"[..]));
        let old = mouse_report(
            MouseButton::Left,
            false,
            false,
            0,
            0,
            none,
            TermMode::default(),
        );
        assert_eq!(old, Some(vec![0x1b, b'[', b'M', 35, 33, 33]));
        let wheel = mouse_report(
            MouseButton::WheelUp,
            true,
            false,
            0,
            0,
            Mods::SHIFT,
            TermMode::SGR_MOUSE,
        );
        assert_eq!(wheel.as_deref(), Some(&b"\x1b[<68;1;1M"[..]));
    }
}

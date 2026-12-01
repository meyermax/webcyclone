//! Keystrokes of GPUI, pastes and the mouse as the bytes a terminal of the kind `xterm-256color` sends
//! (report of the probe of the terminal, "Клавиши"). What `alacritty_terminal` does not do: it is a model of
//! the screen, the input is the terminal's own.

use alacritty_terminal::term::TermMode;
use gpui_kit::Keystroke;

/// The parameter of the modifiers in `CSI 1 ; m X`: 1 + Shift 1 + Alt 2 + Ctrl 4.
fn modifier_code(keystroke: &Keystroke) -> u8 {
    let m = &keystroke.modifiers;
    1 + u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.control)
}

/// The bytes of a keystroke, or `None` when it is not for the terminal (Cmd on macOS: the IDE's).
/// `option_as_meta`: Alt sends Esc before the key instead of the character macOS makes of it.
pub fn to_bytes(keystroke: &Keystroke, mode: TermMode, option_as_meta: bool) -> Option<Vec<u8>> {
    let m = &keystroke.modifiers;
    if m.platform {
        return None;
    }
    let code = modifier_code(keystroke);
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
    let bytes = match keystroke.key.as_str() {
        "enter" => escaped(b"\r"),
        "backspace" if m.control => escaped(b"\x08"),
        "backspace" => escaped(b"\x7f"),
        "tab" if m.shift => b"\x1b[Z".to_vec(),
        "tab" => escaped(b"\t"),
        "escape" => escaped(b"\x1b"),
        "space" if m.control => escaped(b"\x00"),
        "up" => csi('A'),
        "down" => csi('B'),
        "right" => csi('C'),
        "left" => csi('D'),
        "home" => csi('H'),
        "end" => csi('F'),
        "insert" => tilde(2),
        "delete" => tilde(3),
        "pageup" => tilde(5),
        "pagedown" => tilde(6),
        "f1" => ss3('P'),
        "f2" => ss3('Q'),
        "f3" => ss3('R'),
        "f4" => ss3('S'),
        "f5" => tilde(15),
        "f6" => tilde(17),
        "f7" => tilde(18),
        "f8" => tilde(19),
        "f9" => tilde(20),
        "f10" => tilde(21),
        "f11" => tilde(23),
        "f12" => tilde(24),
        key if m.control => {
            let control = control_byte(key)?;
            escaped(&[control])
        }
        key if m.alt && option_as_meta => {
            let mut text = match keystroke.key_char.as_deref() {
                // macOS makes `å` of Alt+A: the key itself is sent after Esc.
                Some(typed) if typed.is_ascii() => typed.to_owned(),
                _ if key == "space" => " ".to_owned(),
                _ => key.to_owned(),
            };
            if m.shift && text.len() == 1 {
                text = text.to_uppercase();
            }
            escaped(text.as_bytes())
        }
        _ => keystroke.key_char.as_deref()?.as_bytes().to_vec(),
    };
    Some(bytes)
}

/// Ctrl with a key: the C0 control of xterm.
fn control_byte(key: &str) -> Option<u8> {
    let mut chars = key.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return None;
    };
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

/// A paste: bracketed when the program asked for it (DECSET 2004). The end marker inside the text is
/// removed, so that a pasted text cannot end the bracket and run as typed.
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
    modifiers: &gpui_kit::Modifiers,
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
    code += 4 * u32::from(modifiers.shift)
        + 8 * u32::from(modifiers.alt)
        + 16 * u32::from(modifiers.control);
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

    fn key(text: &'static str) -> Keystroke {
        Keystroke::parse(text).expect("a keystroke")
    }

    fn bytes(text: &'static str) -> Vec<u8> {
        let mut keystroke = key(text);
        if keystroke.key_char.is_none() && keystroke.key.chars().count() == 1 {
            keystroke.key_char = Some(keystroke.key.clone());
        }
        to_bytes(&keystroke, TermMode::default(), true).unwrap_or_default()
    }

    #[test]
    fn run1_keys_as_xterm_sends_them() {
        assert_eq!(bytes("enter"), b"\r");
        assert_eq!(bytes("ctrl-c"), [3]);
        assert_eq!(bytes("ctrl-d"), [4]);
        assert_eq!(bytes("ctrl-["), [0x1b]);
        assert_eq!(bytes("up"), b"\x1b[A");
        assert_eq!(bytes("ctrl-left"), b"\x1b[1;5D");
        assert_eq!(bytes("shift-tab"), b"\x1b[Z");
        assert_eq!(bytes("f1"), b"\x1bOP");
        assert_eq!(bytes("f5"), b"\x1b[15~");
        assert_eq!(bytes("shift-f5"), b"\x1b[15;2~");
        assert_eq!(bytes("alt-b"), b"\x1bb");
        assert_eq!(bytes("alt-backspace"), b"\x1b\x7f");
        assert_eq!(bytes("pageup"), b"\x1b[5~");
        let app = to_bytes(&key("up"), TermMode::APP_CURSOR, true);
        assert_eq!(app.as_deref(), Some(&b"\x1bOA"[..]));
        assert_eq!(to_bytes(&key("cmd-c"), TermMode::default(), true), None);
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
        let none = gpui_kit::Modifiers::default();
        let sgr = mouse_report(
            MouseButton::Left,
            true,
            false,
            4,
            2,
            &none,
            TermMode::SGR_MOUSE,
        );
        assert_eq!(sgr.as_deref(), Some(&b"\x1b[<0;5;3M"[..]));
        let old = mouse_report(
            MouseButton::Left,
            false,
            false,
            0,
            0,
            &none,
            TermMode::default(),
        );
        assert_eq!(old, Some(vec![0x1b, b'[', b'M', 35, 33, 33]));
    }
}

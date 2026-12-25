//! From a key the person presses to a keystroke of the keymap (U15): the letter of the layout when it is a Latin one, else
//! the key of a US keyboard in its place, as Rune finds the bindings of a Russian layout ([`rune::Chord::matches_tx`]).

use rune::{Mods, PhysicalKeyCode as Code, dom_code};
use webcyclone_core::{Keystroke, Modifiers};

/// The modifiers as the keymap names them; Rune reports Command on macOS as `cmd`, and Control elsewhere too.
fn modifiers(mods: Mods) -> Modifiers {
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

/// The names of the keys that type nothing, and of Space.
fn named(key: Code) -> Option<&'static str> {
    Some(match key {
        Code::Enter | Code::NumpadEnter => "enter",
        Code::Escape => "escape",
        Code::Tab => "tab",
        Code::Space => "space",
        Code::Backspace | Code::NumpadBackspace => "backspace",
        Code::Delete => "delete",
        Code::Insert | Code::Help => "insert",
        Code::Home => "home",
        Code::End => "end",
        Code::PageUp => "pageup",
        Code::PageDown => "pagedown",
        Code::ArrowLeft => "left",
        Code::ArrowRight => "right",
        Code::ArrowUp => "up",
        Code::ArrowDown => "down",
        Code::ContextMenu => "menu",
        Code::BrowserBack => "back",
        Code::BrowserForward => "forward",
        _ => return None,
    })
}

/// The character of a key on a US keyboard, by the name browsers give the key.
fn of_a_us_keyboard(code: &str) -> Option<char> {
    let letter = code.strip_prefix("Key").or(code.strip_prefix("Digit"));
    if let Some(letter) = letter.or(code.strip_prefix("Numpad")) {
        let mut characters = letter.chars();
        if let (Some(only), None) = (characters.next(), characters.next()) {
            return Some(only.to_ascii_lowercase());
        }
    }
    Some(match code {
        "Backquote" => '`',
        "Backslash" | "IntlBackslash" => '\\',
        "BracketLeft" => '[',
        "BracketRight" => ']',
        "Comma" => ',',
        "Equal" | "NumpadEqual" => '=',
        "Minus" | "NumpadSubtract" => '-',
        "Period" | "NumpadDecimal" => '.',
        "Quote" => '\'',
        "Semicolon" => ';',
        "Slash" | "NumpadDivide" => '/',
        "NumpadAdd" => '+',
        "NumpadMultiply" => '*',
        _ => return None,
    })
}

/// The keystroke of a key: `base` is the character it types without modifiers in the layout of the person. `None`: a
/// modifier, or a key no binding can have.
pub(super) fn of(key: Code, mods: Mods, base: Option<char>) -> Option<Keystroke> {
    let code = dom_code(key).unwrap_or_default();
    let function = || {
        let number: u8 = code.strip_prefix('F')?.parse().ok()?;
        // What Rune can recognize.
        (1..=24).contains(&number).then(|| format!("f{number}"))
    };
    let character = || {
        let base = base.filter(char::is_ascii_graphic);
        let character = base.or_else(|| of_a_us_keyboard(code))?;
        Some(character.to_ascii_lowercase().to_string())
    };
    let name = named(key).map(str::to_owned);
    Some(Keystroke {
        modifiers: modifiers(mods),
        key: name.or_else(function).or_else(character)?,
    })
}

#[cfg(test)]
mod tests {
    use webcyclone_core::Keys;

    use super::*;

    fn written(key: Code, mods: Mods, base: Option<char>) -> Option<String> {
        let written = of(key, mods, base)?.to_string();
        assert_eq!(Keys::parse(&written).unwrap().to_string(), written);
        Some(written)
    }

    const COMMAND: Mods = Mods {
        cmd: true,
        logo: true,
        ..Mods::NONE
    };

    /// U15: the keys as the keymap file writes them, whatever the layout is.
    #[test]
    fn u15_the_keystroke_of_a_key() {
        let shift_command = Mods {
            shift: true,
            ..COMMAND
        };
        let of = |key, mods, base| written(key, mods, base).unwrap();
        assert_eq!(of(Code::KeyD, COMMAND, Some('d')), "cmd-d");
        assert_eq!(of(Code::KeyD, COMMAND, Some('в')), "cmd-d");
        // The letter where the person sees it: Q of a US keyboard is A of a French one.
        assert_eq!(of(Code::KeyQ, COMMAND, Some('a')), "cmd-a");
        assert_eq!(
            of(Code::BracketLeft, shift_command, Some('[')),
            "cmd-shift-["
        );
        assert_eq!(of(Code::Minus, COMMAND, None), "cmd--");
        assert_eq!(of(Code::F12, Mods::SHIFT, None), "shift-f12");
        assert_eq!(of(Code::ArrowUp, Mods::ALT, None), "alt-up");
        assert_eq!(of(Code::Space, Mods::CTRL, Some(' ')), "ctrl-space");
        assert_eq!(of(Code::Numpad5, COMMAND, None), "cmd-5");
        for key in [
            Code::ShiftLeft,
            Code::SuperRight,
            Code::Fn,
            Code::CapsLock,
            Code::F25,
        ] {
            assert_eq!(written(key, Mods::NONE, None), None, "{key:?}");
        }
    }
}

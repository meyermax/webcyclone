//! UI-1: the keys of the core and the keystrokes of GPUI are the same.

use std::path::Path;

use gpui_kit::Keystroke;
use webcyclone_core::Keys;
use webcyclone_ui::commands::keystrokes;

/// What `Keystroke::parse` of GPUI makes of keys. It wants a static text.
fn gpui(keys: &str) -> Option<Vec<Keystroke>> {
    let keystrokes = keys.split_whitespace();
    keystrokes
        .map(|keystroke| Keystroke::parse(String::leak(keystroke.to_owned())).ok())
        .collect()
}

/// The keys of every entry of every default keymap.
fn default_keys() -> Vec<(String, String)> {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/keymaps");
    let mut found = Vec::new();
    for file in std::fs::read_dir(directory).expect("the keymaps are there") {
        let path = file.expect("a file").path();
        let text = std::fs::read_to_string(&path).expect("the keymap is readable");
        let table: toml::Table = text.parse().expect("the keymap is TOML");
        for binding in table["bindings"].as_array().expect("a list") {
            let keys = binding["keys"].as_str().expect("a string");
            let name = path.file_name().expect("a name").to_string_lossy();
            found.push((name.into_owned(), keys.to_owned()));
        }
    }
    found
}

#[test]
fn ui1_gpui_reads_the_default_keymaps_as_the_core_does() {
    let default_keys = default_keys();
    assert!(default_keys.len() >= 3, "{default_keys:?}");
    for (file, keys) in default_keys {
        let core = Keys::parse(&keys).unwrap_or_else(|error| panic!("{file}: {error:?}"));
        assert_eq!(gpui(&keys), Some(keystrokes(&core)), "{file}: {keys}");
    }
}

/// QA-3, decision 0004: the data name their source, and NOTICE does.
#[test]
fn qa3_notice_names_the_source_of_the_default_keymaps() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let notice = std::fs::read_to_string(root.join("NOTICE")).expect("NOTICE exists");
    for text in [
        "https://github.com/l0ng-ai/openidea",
        "5006e1934da26a991b6369120aef39681755a997",
        "Copyright 2026 OpenIDEA contributors",
        "crates/core/keymaps",
    ] {
        assert!(notice.contains(text), "{text}");
    }
    for file in ["default-macos.toml", "default-windows-linux.toml"] {
        let path = root.join("crates/core/keymaps").join(file);
        let text = std::fs::read_to_string(path).expect("the keymap is readable");
        assert!(
            text.contains("# OpenIDEA, navigate.findAction (see NOTICE)."),
            "{file}"
        );
    }
}

#[test]
fn ui1_gpui_reads_keys_as_the_core_does() {
    let modifiers = [
        "",
        "ctrl-",
        "alt-",
        "shift-",
        "fn-",
        "cmd-",
        "shift-cmd-",
        "ctrl-alt-shift-fn-cmd-",
    ];
    let named = [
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
    let mut keys: Vec<String> = named.map(str::to_owned).into();
    keys.extend((1..=35).map(|number| format!("f{number}")));
    // Every character of a US keyboard that is typed without Shift or with it.
    let characters = ('!'..='~').filter(|c| !c.is_ascii_uppercase());
    keys.extend(characters.map(String::from));
    keys.extend(["ж", "é", "ß"].map(str::to_owned));

    let mut checked = 0;
    for key in &keys {
        for modifiers in modifiers {
            let text = format!("{modifiers}{key}");
            for text in [text.clone(), format!("ctrl-k {text}"), format!("{text} a")] {
                let core = Keys::parse(&text).unwrap_or_else(|error| panic!("{text}: {error:?}"));
                let expected = Some(keystrokes(&core));
                assert_eq!(gpui(&text), expected, "{text}");
                // What the bridge gives to GPUI.
                assert_eq!(gpui(&core.to_string()), expected, "{core}");
                checked += 1;
            }
        }
    }
    assert!(checked > 2000, "{checked}");
}

/// What GPUI does not read, the core does not read either.
#[test]
fn ui1_the_core_refuses_what_gpui_refuses() {
    for keys in ["cmd-a-b", "a-b", "secondary-a", "ctrl-k a-b c"] {
        assert_eq!(gpui(keys), None, "{keys}");
        assert!(Keys::parse(keys).is_err(), "{keys}");
    }
}

/// The core is stricter on purpose: keys have one spelling, and a typo is an error and not a key that
/// is never pressed (`keymap.wit`).
#[test]
fn ui1_the_core_refuses_what_gpui_would_guess() {
    for keys in [
        "",
        "cmd",
        "shift",
        "cmd-",
        "CMD-a",
        "cmd-A",
        "super-a",
        "win-a",
        "cmd-cmd-a",
        "cmd-return",
        "cmd+a",
        "cmd-x-",
        "f36",
        "a->b",
    ] {
        assert!(gpui(keys).is_some(), "GPUI reads `{keys}`");
        assert!(Keys::parse(keys).is_err(), "{keys}");
    }
}

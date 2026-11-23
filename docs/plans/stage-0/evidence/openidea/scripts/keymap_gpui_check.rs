//! Feeds every keyboard binding of a converted keymap to GPUI's own keystroke parser.
//! Usage: keymap-gpui-check <keymap.json>...

use gpui_kit::Keystroke;

fn main() {
    let mut failed = false;
    for path in std::env::args().skip(1) {
        let text = std::fs::read_to_string(&path).expect("read keymap");
        let document: serde_json::Value = serde_json::from_str(&text).expect("parse keymap");
        let (mut bindings, mut strokes, mut chords, mut errors) = (0, 0, 0, Vec::new());
        for action in document["actions"].as_array().expect("actions") {
            for binding in action["bindings"].as_array().expect("bindings") {
                if binding["type"] != "key" {
                    continue;
                }
                bindings += 1;
                let keys = binding["keys"].as_str().expect("keys");
                let parts: Vec<&str> = keys.split(' ').collect();
                chords += usize::from(parts.len() > 1);
                for part in parts {
                    strokes += 1;
                    // `parse` wants a 'static str; a leak is fine in a one-shot checker.
                    match Keystroke::parse(Box::leak(part.to_owned().into_boxed_str())) {
                        Ok(stroke) if stroke.key.is_empty() => errors.push(format!("{}: `{part}` has no key", action["action"])),
                        Ok(_) => {}
                        Err(error) => errors.push(format!("{}: `{part}`: {error}", action["action"])),
                    }
                }
            }
        }
        println!("{path}: {bindings} keyboard bindings, {chords} chords, {strokes} strokes, {} rejected", errors.len());
        for error in &errors {
            println!("  {error}");
        }
        failed |= !errors.is_empty();
    }
    for sample in ["cmd-[", "cmd--", "shift-cmd-*", "alt-shift-.", "ctrl-`", "shift", "ctrl-shift-+", "win-up"] {
        match Keystroke::parse(sample) {
            Ok(stroke) => println!("sample `{sample}` -> key={:?} modifiers={:?}", stroke.key, stroke.modifiers),
            Err(error) => println!("sample `{sample}` -> ERROR {error}"),
        }
    }
    std::process::exit(i32::from(failed));
}

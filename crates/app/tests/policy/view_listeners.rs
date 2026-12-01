//! REL-1 (review C of stage 3, finding 12, docs/decisions/0064): a listener of a view of a built-in plugin — of the mouse,
//! of the keys of an element, of an action, of a button — is set through `webcyclone_view_api::guarded` or
//! `guarded_listener`, which stop its panic in the view: GPUI calls listeners from functions of the system that may not
//! unwind, and a panic that left one ended the application with every project. Clippy forbids the methods of `Context`
//! that take a listener (`crates/builtin/clippy.toml`); this test reads every `.on_…(` and `.capture_…(` of the sources of
//! the plugins, whatever element or component it is of.

use std::{fs, path::Path};

use crate::workspace;

/// The Rust files under a directory.
fn rust_files(directory: &Path, found: &mut Vec<std::path::PathBuf>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

/// The text between the parenthesis at `open` and the one that closes it, strings skipped.
fn arguments(text: &str, open: usize) -> &str {
    let bytes = text.as_bytes();
    let mut depth = 0;
    let mut at = open;
    while at < bytes.len() {
        match bytes[at] {
            b'"' => {
                at += 1;
                while at < bytes.len() && bytes[at] != b'"' {
                    if bytes[at] == b'\\' {
                        at += 1;
                    }
                    at += 1;
                }
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return &text[open + 1..at];
                }
            }
            _ => {}
        }
        at += 1;
    }
    &text[open + 1..]
}

/// The listeners set without a guard: `file:line .on_x(` for each.
fn unguarded(text: &str, file: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find('.') {
        let start = from + at + 1;
        from = start;
        let rest = &text[start..];
        let is_listener = rest.starts_with("on_") || rest.starts_with("capture_");
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_lowercase() || *c == '_')
            .collect();
        if !is_listener || !rest[name.len()..].starts_with('(') {
            continue;
        }
        let open = start + name.len();
        let inside = arguments(text, open);
        // The guard comes before the listener itself: before the first closure, or anywhere in a short argument.
        let head = inside.split('|').next().unwrap_or(inside);
        if !head.contains("guarded") {
            let line = text[..start].matches('\n').count() + 1;
            found.push(format!("{file}:{line} .{name}("));
        }
    }
    found
}

#[test]
fn rel1_every_listener_of_a_view_of_a_plugin_is_guarded() {
    let builtin = workspace::root().join("crates/builtin");
    let mut files = Vec::new();
    rust_files(&builtin, &mut files);
    let mut found = Vec::new();
    for file in &files {
        let text = fs::read_to_string(file).unwrap();
        let name = file.strip_prefix(&builtin).unwrap().display().to_string();
        found.extend(unguarded(&text, &name));
        for direct in ["cx.listener(", "cx.subscribe("] {
            assert!(
                !text.contains(direct),
                "{name}: `{direct}` sets a listener whose panic ends the application; use the guards of webcyclone_view_api"
            );
        }
    }
    assert!(
        found.is_empty(),
        "listeners of views of plugins set without webcyclone_view_api::guarded or guarded_listener: a panic in them \
         ends the application with every project: {found:?}"
    );
    // The reader finds what it looks for.
    let sample =
        "div().on_click(move |_, _, _| {}).on_mouse_down(MouseButton::Left, guarded(\"x\", f))";
    assert_eq!(unguarded(sample, "sample"), ["sample:1 .on_click("]);
}

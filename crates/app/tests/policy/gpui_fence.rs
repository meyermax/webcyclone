//! AR-3 (finding 7 of the review B of stage 3, docs/decisions/0063): the fence of Clippy for the built-in
//! plugins with views (`crates/builtin/clippy.toml`) covers every method of `gpui::App`. Each public method of
//! `impl App` in the sources of GPUI is either fenced — it reaches the whole process, the windows of other
//! projects, the system or the network — or allowed here with the reason. A new version of GPUI with a method
//! that is neither fails this test until someone decides; a fenced name that GPUI no longer has fails it too.
//! Clippy itself refuses a fenced path that does not resolve.

use std::{collections::BTreeSet, fs, path::PathBuf};

use crate::workspace::{self, list, text};

/// The methods of `App` a view of a plugin may call: its own entities, tasks and focus; what it reads of the
/// process (the keymap to show a shortcut, the displays, the appearance); the clipboard at the user's copy
/// and paste.
const ALLOWED: [&str; 80] = [
    "action_deprecation_messages",
    "action_documentation",
    "action_schema_by_name",
    "action_schemas",
    "active_display",
    "active_drag_cursor_style",
    "all_action_names",
    "all_bindings_for_input",
    "app_path",
    "assert_no_new_leaks",
    "asset_source",
    "background_executor",
    "build_action",
    "button_layout",
    "can_select_mixed_files_and_dirs",
    "compositor_name",
    "cursor_hide_mode",
    "debug_state",
    "defer",
    "deprecated_actions_to_preferred_actions",
    "displays",
    "drop_image",
    "fetch_asset",
    "find_display",
    "focus_handle",
    "foreground_executor",
    "foreground_journal",
    "get_menus",
    "get_name",
    "global",
    "graphical_environment",
    "has_active_drag",
    "has_asset",
    "has_global",
    "is_action_available",
    "is_cursor_visible",
    "is_screen_capture_supported",
    "is_test",
    "keyboard_layout",
    "keyboard_mapper",
    "leak_detector_snapshot",
    "notify",
    "observe",
    "observe_displays",
    "observe_global",
    "observe_release",
    "observe_release_in",
    "on_keyboard_layout_change",
    "on_memory_warning",
    "on_missing_glyphs",
    "on_system_sleep",
    "on_system_wake",
    "on_thermal_state_change",
    "path_for_auxiliary_executable",
    "platform_info",
    "power_mode",
    "primary_display",
    "propagate",
    // The terminal reads the clipboard on Paste and writes it on Copy, as the user asked; what a program
    // writes with OSC 52 waits for a setting (`terminal.programs-write-the-clipboard`).
    "read_from_clipboard",
    "read_from_clipboard_async",
    "read_from_find_pasteboard",
    "read_from_primary",
    "reduce_motion",
    "ref_counts_drop_handle",
    "should_auto_hide_scrollbars",
    "spawn",
    "spawn_with_priority",
    "stop_propagation",
    "subscribe",
    "svg_renderer",
    "text_rendering_mode",
    "text_system",
    "thermal_state",
    "to_async",
    "try_global",
    "window_appearance",
    "write_to_clipboard",
    "write_to_primary",
    // Built only with a feature of GPUI that the workspace does not turn on: Clippy cannot resolve it, so it
    // cannot be fenced; a build that turns the feature on fences it here first.
    "start_hang_monitor",
    // Built only for the tests of GPUI (`test-support`): only the tests of a plugin could call it.
    "clear_globals",
];

/// What the probe of the review found open, and what was always closed: each must be fenced.
const MUST_BE_FENCED: [&str; 16] = [
    "key_bindings",
    "observe_keystrokes",
    "windows",
    "open_url",
    "open_with_system",
    "on_action",
    "dispatch_action",
    "restart",
    "observe_new",
    "set_global",
    "global_mut",
    "bind_keys",
    "intercept_keystrokes",
    "open_window",
    "quit",
    "activate",
];

/// The public methods of `impl App` in the sources of GPUI that the workspace builds.
fn methods_of_app() -> BTreeSet<String> {
    let metadata = workspace::metadata();
    let gpui = list(&metadata, "packages")
        .iter()
        .find(|package| text(package, "name") == "gpui-pre")
        .expect("gpui-pre is a package of the graph");
    let manifest = PathBuf::from(text(gpui, "manifest_path"));
    let app = manifest.parent().unwrap().join("src/app.rs");
    let source =
        fs::read_to_string(&app).unwrap_or_else(|error| panic!("{}: {error}", app.display()));
    let mut methods = BTreeSet::new();
    let mut inside = false;
    for line in source.lines() {
        if line.starts_with("impl App {") {
            inside = true;
            continue;
        }
        if inside && line.starts_with('}') {
            inside = false;
        }
        if let Some(rest) = line.strip_prefix("    pub fn ")
            && inside
        {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            methods.insert(name);
        }
    }
    assert!(
        methods.len() > 100,
        "{} methods of App in {}: the reader of the sources is broken",
        methods.len(),
        app.display()
    );
    methods
}

/// The methods of `App` the fence names.
fn fenced() -> BTreeSet<String> {
    let path = workspace::root().join("crates/builtin/clippy.toml");
    let fence = fs::read_to_string(&path).unwrap();
    let lines = fence
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'));
    let names = lines.filter_map(|line| {
        let rest = line.split("path = \"gpui::App::").nth(1)?;
        Some(rest.split('"').next()?.to_owned())
    });
    names.collect()
}

#[test]
fn ar3_every_method_of_app_is_fenced_or_allowed_with_a_reason() {
    let methods = methods_of_app();
    let fenced = fenced();
    let allowed: BTreeSet<String> = ALLOWED.iter().map(|name| (*name).to_owned()).collect();
    let neither: Vec<&String> = methods
        .iter()
        .filter(|name| !fenced.contains(*name) && !allowed.contains(*name))
        .collect();
    assert!(
        neither.is_empty(),
        "GPUI has methods of App that crates/builtin/clippy.toml neither forbids nor this test allows: \
         {neither:?}; a method that reaches the whole process, another window, the system or the network goes \
         to the fence, a harmless one to ALLOWED with its reason"
    );
    let both: Vec<&String> = fenced.intersection(&allowed).collect();
    assert!(both.is_empty(), "fenced and allowed at once: {both:?}");
    let gone: Vec<&String> = fenced.difference(&methods).collect();
    assert!(
        gone.is_empty(),
        "fenced, but GPUI has no such method of App: {gone:?}"
    );
    let stale: Vec<&String> = allowed.difference(&methods).collect();
    assert!(
        stale.is_empty(),
        "allowed, but GPUI has no such method of App: {stale:?}"
    );
    for name in MUST_BE_FENCED {
        assert!(
            fenced.contains(name),
            "App::{name} is not in the fence: a view could reach the whole process with it"
        );
    }
}

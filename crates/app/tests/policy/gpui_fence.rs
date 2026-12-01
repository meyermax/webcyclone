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
const ALLOWED: [&str; 67] = [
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

/// The methods of `Window` a view may call: the layout and the paint of its elements, its own focus, hitboxes, state and
/// assets, what it reads of its window; the bindings of an action to show its keys.
const ALLOWED_WINDOW: [&str; 157] = [
    "appearance",
    "available_actions",
    "bindings_for_action",
    "bindings_for_action_in",
    "bindings_for_action_in_context",
    "blur",
    "bounds",
    "bounds_changed",
    "capslock",
    "capture_long_press",
    "capture_pointer",
    "captured_hitbox",
    "client_inset",
    "compute_layout",
    "content_mask",
    "context_stack",
    "current_view",
    "debug_a11y_tree_json",
    "default_prevented",
    "defer_draw",
    "disable_focus",
    "display",
    "draw",
    "drop_image",
    "element_offset",
    "focus",
    "focus_lost_restore_target",
    "focus_next",
    "focus_prev",
    "focused",
    "fully_visible_bounds",
    "get_asset",
    "gpu_specs",
    "handle_input",
    "has_active_prompt",
    "has_long_press_capture",
    "has_pending_keystrokes",
    "highest_precedence_binding_for_action",
    "highest_precedence_binding_for_action_in",
    "highest_precedence_binding_for_action_in_context",
    "inner_window_bounds",
    "insert_hitbox",
    "insert_inspector_hitbox",
    "insert_window_control_hitbox",
    "insets",
    "invalidate_character_coordinates",
    "is_a11y_active",
    "is_a11y_enabled",
    "is_action_available",
    "is_action_available_in",
    "is_fullscreen",
    "is_inspector_picking",
    "is_maximized",
    "is_minimizable",
    "is_resizable",
    "is_simple_fullscreen",
    "is_visible",
    "is_window_active",
    "is_window_hovered",
    "keystroke_text_for",
    "last_input_was_keyboard",
    "last_input_was_touch",
    "layout_bounds",
    "line_height",
    "modifiers",
    "mouse_position",
    "native_window_state",
    "notify_text_input_changed",
    "notify_text_selection_changed",
    "paint_drop_shadows",
    "paint_emoji",
    "paint_glyph",
    "paint_image",
    "paint_inset_shadows",
    "paint_layer",
    "paint_path",
    "paint_quad",
    "paint_strikethrough",
    "paint_surface",
    "paint_svg",
    "paint_underline",
    "paint_underline_with_exclusions",
    "pending_input",
    "pending_input_keystrokes",
    "pixel_snap",
    "pixel_snap_bounds",
    "pixel_snap_f64",
    "pixel_snap_point",
    "possible_bindings_for_input",
    "prevent_default",
    "refresh",
    "refresh_interval",
    "release_pointer",
    "rem_size",
    "request_animation_frame",
    "request_autoscroll",
    "request_layout",
    "request_measured_layout",
    "root",
    "scale_factor",
    "set_cursor_style",
    "set_focus_handle",
    "set_key_context",
    "set_tooltip",
    "set_view_id",
    "set_window_cursor_style",
    "spawn",
    "spawn_with_priority",
    "tab_bar_visible",
    "take_autoscroll",
    "text_style",
    "text_system",
    "to_async",
    "touch_prediction_enabled",
    "transact",
    "underline_bounds",
    "use_asset",
    "use_keyed_state",
    "use_state",
    "viewport_size",
    "visibility",
    "visual_viewport_bounds",
    "window_bounds",
    "window_controls",
    "window_decorations",
    "window_handle",
    "window_title",
    "with_absolute_element_offset",
    "with_content_mask",
    "with_element_namespace",
    "with_element_offset",
    "with_element_state",
    "with_global_id",
    "with_id",
    "with_image_cache",
    "with_inspector_state",
    "with_optional_element_state",
    "with_rem_size",
    "with_tab_group",
    "with_text_style",
    // Built only for the tests of GPUI (`test-support`), with its profiler or on Wayland: Clippy cannot resolve them in a build
    // of the product, which does not have them.
    "has_image_atlas_entry",
    "painted_quads",
    "painted_underlines",
    "render_to_image",
    "set_modifiers",
    "set_scale_factor",
    "simulate_mouse_move",
    "simulate_next_frame",
    "cycle_debug_frame_overlay_mode",
    "debug_frame_overlay_mode",
    "frame_duration_snapshot",
    "input_latency_snapshot",
    "present_if_needed",
    "reset_debug_frame_overlay_stats",
    "rendered_scene",
    "set_debug_frame_overlay_mode",
    "set_exclusive_edge",
];
/// The methods of `Context` a view may call: its entity, its tasks, its focus, its events and the render of the rows of a
/// list (`processor`, the render of the view: only GPUI can fence it, backlog).
const ALLOWED_CONTEXT: [&str; 12] = [
    "emit",
    "entity",
    "entity_id",
    "focus_self",
    "focus_view",
    "notify",
    "on_drop",
    "processor",
    "spawn",
    "spawn_in",
    "spawn_in_with_priority",
    "weak_entity",
];
/// The methods of `AsyncApp` a task of a view may call: its executors, the reading of a global, an update of the
/// application, where the fence of `App` holds.
const ALLOWED_ASYNC_APP: [&str; 9] = [
    "background_executor",
    "foreground_executor",
    "has_global",
    "is_test",
    "on_drop",
    "read_global",
    "spawn",
    "try_read_global",
    "update",
];
/// The methods of `AsyncWindowContext` a task of a view may call: the same, in its window.
const ALLOWED_ASYNC_WINDOW: [&str; 4] = ["read_global", "spawn", "update", "window_handle"];
/// The methods of the trait `AppContext`: entities, the windows the view already has a handle of, tasks, globals read.
const ALLOWED_APP_CONTEXT: [&str; 11] = [
    "as_mut",
    "background_spawn",
    "insert_entity",
    "new",
    "read_entity",
    "read_global",
    "read_window",
    "reserve_entity",
    "update_entity",
    "update_window",
    "with_window",
];
/// The methods of the trait `VisualContext` but the one that replaces the root of the window.
const ALLOWED_VISUAL_CONTEXT: [&str; 4] = [
    "focus",
    "new_window_entity",
    "update_window_entity",
    "window_handle",
];

/// What the probe of the review found open, and what was always closed: each must be fenced.
const MUST_BE_FENCED: [&str; 28] = [
    "App::key_bindings",
    "App::observe_keystrokes",
    "App::windows",
    "App::open_url",
    "App::open_with_system",
    "App::on_action",
    "App::dispatch_action",
    "App::restart",
    "App::observe_new",
    "App::set_global",
    "App::global_mut",
    "App::bind_keys",
    "App::intercept_keystrokes",
    "App::open_window",
    "App::quit",
    "App::activate",
    "Context::observe_keystrokes",
    "Context::on_app_quit",
    "Context::listener",
    "Context::subscribe",
    "AsyncApp::update_global",
    "AsyncApp::open_window",
    "Window::dispatch_keystroke",
    "Window::dispatch_action",
    "Window::remove_window",
    "Window::replace_root",
    "VisualContext::replace_root_view",
    "App::defer",
    // Review C of stage 3, findings 7 and 12.
];

/// A type of GPUI whose methods a view may reach: its name in the paths of the fence, the file of its sources, the
/// lines that open its blocks of methods, how a method starts there, what is allowed, and how many methods it has at
/// least (else the reader of the sources is broken).
struct Fenced {
    name: &'static str,
    file: &'static str,
    starts: &'static [&'static str],
    method: &'static str,
    allowed: &'static [&'static str],
    at_least: usize,
}

/// `App` and, since the review C of stage 3 (finding 7), the contexts, the window and the traits a view reaches them by.
const TYPES: [Fenced; 8] = [
    Fenced {
        name: "App",
        file: "src/app.rs",
        starts: &["impl App {"],
        method: "    pub fn ",
        allowed: &ALLOWED,
        at_least: 100,
    },
    Fenced {
        name: "Context",
        file: "src/app/context.rs",
        starts: &[
            "impl<'a, T: 'static> Context<'a, T> {",
            "impl<T> Context<'_, T> {",
        ],
        method: "    pub fn ",
        allowed: &ALLOWED_CONTEXT,
        at_least: 40,
    },
    Fenced {
        name: "Window",
        file: "src/window.rs",
        starts: &["impl Window {"],
        method: "    pub fn ",
        allowed: &ALLOWED_WINDOW,
        at_least: 200,
    },
    Fenced {
        name: "AsyncApp",
        file: "src/app/async_context.rs",
        starts: &["impl AsyncApp {"],
        method: "    pub fn ",
        allowed: &ALLOWED_ASYNC_APP,
        at_least: 10,
    },
    Fenced {
        name: "AsyncWindowContext",
        file: "src/app/async_context.rs",
        starts: &["impl AsyncWindowContext {"],
        method: "    pub fn ",
        allowed: &ALLOWED_ASYNC_WINDOW,
        at_least: 5,
    },
    Fenced {
        name: "AppContext",
        file: "src/gpui.rs",
        starts: &["pub trait AppContext"],
        method: "    fn ",
        allowed: &ALLOWED_APP_CONTEXT,
        at_least: 10,
    },
    Fenced {
        name: "VisualContext",
        file: "src/gpui.rs",
        starts: &["pub trait VisualContext"],
        method: "    fn ",
        allowed: &ALLOWED_VISUAL_CONTEXT,
        at_least: 4,
    },
    Fenced {
        name: "BorrowAppContext",
        file: "src/gpui.rs",
        starts: &["pub trait BorrowAppContext"],
        method: "    fn ",
        allowed: &[],
        at_least: 3,
    },
];

/// The directory of the sources of GPUI that the workspace builds.
fn gpui_sources() -> PathBuf {
    let metadata = workspace::metadata();
    let gpui = list(&metadata, "packages")
        .iter()
        .find(|package| text(package, "name") == "gpui-pre")
        .expect("gpui-pre is a package of the graph");
    let manifest = PathBuf::from(text(gpui, "manifest_path"));
    manifest.parent().unwrap().to_owned()
}

/// The methods of a type in the sources of GPUI.
fn methods_of(fenced: &Fenced, sources: &std::path::Path) -> BTreeSet<String> {
    let file = sources.join(fenced.file);
    let source =
        fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
    let mut methods = BTreeSet::new();
    let mut inside = false;
    for line in source.lines() {
        if fenced.starts.iter().any(|start| line.starts_with(start)) {
            inside = true;
            continue;
        }
        if inside && line.starts_with('}') {
            inside = false;
        }
        if let Some(rest) = line.strip_prefix(fenced.method)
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
        methods.len() >= fenced.at_least,
        "{} methods of {} in {}: the reader of the sources is broken",
        methods.len(),
        fenced.name,
        file.display()
    );
    methods
}

/// The methods of a type the fence names.
fn fenced(name: &str) -> BTreeSet<String> {
    let path = workspace::root().join("crates/builtin/clippy.toml");
    let fence = fs::read_to_string(&path).unwrap();
    let lines = fence
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'));
    let prefix = format!("path = \"gpui::{name}::");
    let names = lines.filter_map(|line| {
        let rest = line.split(prefix.as_str()).nth(1)?;
        Some(rest.split('"').next()?.to_owned())
    });
    names.collect()
}

/// AR-3, REL-1 (finding 7 of the review B, findings 7 and 12 of the review C): every method of `App`, of the contexts,
/// of the window and of the traits a view reaches them by is either fenced or allowed here with its reason.
#[test]
fn ar3_every_method_of_app_is_fenced_or_allowed_with_a_reason() {
    let sources = gpui_sources();
    let mut all_fenced = BTreeSet::new();
    for fenced_type in &TYPES {
        let name = fenced_type.name;
        let methods = methods_of(fenced_type, &sources);
        let fenced = fenced(name);
        let allowed: BTreeSet<String> = fenced_type
            .allowed
            .iter()
            .map(|name| (*name).to_owned())
            .collect();
        let neither: Vec<&String> = methods
            .iter()
            .filter(|method| !fenced.contains(*method) && !allowed.contains(*method))
            .collect();
        assert!(
            neither.is_empty(),
            "GPUI has methods of {name} that crates/builtin/clippy.toml neither forbids nor this test allows: \
             {neither:?}; a method that reaches the whole process, another window, the system or the network, or \
             that takes a listener, goes to the fence, a harmless one to the list of the allowed with its reason"
        );
        let both: Vec<&String> = fenced.intersection(&allowed).collect();
        assert!(
            both.is_empty(),
            "{name}: fenced and allowed at once: {both:?}"
        );
        let gone: Vec<&String> = fenced.difference(&methods).collect();
        assert!(
            gone.is_empty(),
            "fenced, but GPUI has no such method of {name}: {gone:?}"
        );
        let stale: Vec<&String> = allowed.difference(&methods).collect();
        assert!(
            stale.is_empty(),
            "allowed, but GPUI has no such method of {name}: {stale:?}"
        );
        all_fenced.extend(fenced.into_iter().map(|method| format!("{name}::{method}")));
    }
    for name in MUST_BE_FENCED {
        assert!(
            all_fenced.contains(name),
            "{name} is not in the fence: a view could reach the whole process with it"
        );
    }
}

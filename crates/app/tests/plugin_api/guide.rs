//! The code in the guide is the code of the samples, which compile and are tested.

/// The one guide of the plugin API, next to the contract (docs/decisions/0051).
const GUIDE: &str = include_str!("../../../plugin_api/GUIDE.md");

/// The plugin, a command, a setting, a window, a theme (0.1); the plugin of a language server (0.2); git,
/// the terminal and npm (0.3); a plugin with native views, its views and their tests (docs/decisions/0052);
/// third-party plugins with a table and a form, a language and a server, quick fixes (0.4).
const SAMPLES: [&str; 7] = [
    include_str!("sample.rs"),
    include_str!("language.rs"),
    include_str!("stage3.rs"),
    include_str!("pad/mod.rs"),
    include_str!("pad/views.rs"),
    include_str!("../application/native_views.rs"),
    include_str!("stage4.rs"),
];

/// The guides that it replaced point to it, and only that.
const FORMER: [&str; 2] = [
    include_str!("../../../../docs/plans/stage-1/api-guide.md"),
    include_str!("../../../../docs/plans/stage-2/api-guide.md"),
];

use webcyclone_core::{ExtensionPoint, PERMISSION_RULES};

/// The Rust blocks of a Markdown document.
fn rust_blocks(markdown: &str) -> Vec<&str> {
    markdown
        .split("```rust\n")
        .skip(1)
        .map(|rest| rest.split("```").next().expect("a split has a first part"))
        .collect()
}

#[test]
fn ag8_the_code_of_the_guide_is_in_the_samples() {
    let blocks = rust_blocks(GUIDE);
    assert!(blocks.len() >= 40, "{} blocks", blocks.len());
    for block in blocks {
        assert!(
            SAMPLES.iter().any(|sample| sample.contains(block)),
            "not in a sample, copy it from there with its indentation:\n{block}"
        );
    }
}

/// Every extension point is in the guide.
#[test]
fn ag8_the_guide_shows_a_contribution_to_every_point() {
    let code = rust_blocks(GUIDE).concat();
    let contributions = [
        "Command {",
        "KeyBinding {",
        "Setting {",
        "ToolWindow {",
        "Theme {",
        "MenuItem {",
        "DocumentListener {",
        "ProjectListener {",
        "LanguageProvider {",
        "SearchSource {",
        "StatusItem {",
        "Notification {",
        "BackgroundTask {",
        "Process {",
        "Download {",
        "EditorView {",
        "VcsProvider {",
        "PickList {",
        "TextPrompt {",
        "TerminalProvider {",
        "Confirmation {",
        "Language {",
        "LanguageServer {",
        "DecorationSource {",
    ];
    assert_eq!(contributions.len(), ExtensionPoint::ALL.len());
    for contribution in contributions {
        assert!(code.contains(contribution), "no `{contribution}`");
    }
}

/// And every service.
#[test]
fn ag8_the_guide_names_every_service_and_handler() {
    let generated = include_str!("../../../plugin_api/src/generated.rs");
    let world = generated.split("pub struct Imports").nth(1).unwrap();
    let fields = world.lines().filter_map(|line| {
        let (name, _) = line.trim().strip_prefix("pub ")?.split_once(": ")?;
        Some(name.replace('_', "-"))
    });
    let mut count = 0;
    for name in fields {
        // In the text or as a field in the code.
        let names = [format!("`{name}`"), format!("{}:", name.replace('-', "_"))];
        assert!(names.iter().any(|name| GUIDE.contains(name)), "no `{name}`");
        count += 1;
    }
    // The services of 0.1, 0.2, 0.3 and 0.4 (`plugins` with step 11 of stage 4), then the handlers.
    assert_eq!(count, (4 + 8 + 6 + 6) + (3 + 5 + 3));
}

/// PL-14: the table of the guide is the one of the core, row by row (docs/decisions/0070).
#[test]
fn pl14_the_guide_has_the_rule_of_every_function() {
    for (function, need) in PERMISSION_RULES {
        let row = format!("| `{function}` | {need} |");
        assert!(GUIDE.contains(&row), "no row `{row}`");
    }
}

/// AG-8: one guide; the old ones only say where it is.
#[test]
fn ag8_there_is_one_guide() {
    for former in FORMER {
        assert!(rust_blocks(former).is_empty(), "{former}");
        assert!(former.contains("crates/plugin_api/GUIDE.md"), "{former}");
    }
}

#[test]
fn ag8_rust_blocks_are_found_in_a_document() {
    let markdown = "a\n```rust\nlet x;\n```\nb\n```\nnot rust\n```\n```rust\nlet y;\n```\n";
    assert_eq!(rust_blocks(markdown), ["let x;\n", "let y;\n"]);
}

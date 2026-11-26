//! The code in the guides is the code of the samples, which compile and are tested.

const GUIDE: &str = include_str!("../../../../docs/plans/stage-1/api-guide.md");
const SAMPLE: &str = include_str!("sample.rs");

/// What 0.2 adds.
const GUIDE_0_2: &str = include_str!("../../../../docs/plans/stage-2/api-guide.md");
const SAMPLE_0_2: &str = include_str!("language.rs");

use webcyclone_core::ExtensionPoint;

/// The Rust blocks of a Markdown document.
fn rust_blocks(markdown: &str) -> Vec<&str> {
    markdown
        .split("```rust\n")
        .skip(1)
        .map(|rest| rest.split("```").next().expect("a split has a first part"))
        .collect()
}

#[test]
fn ag8_the_code_of_the_guide_is_in_the_sample() {
    for (guide, sample) in [(GUIDE, SAMPLE), (GUIDE_0_2, SAMPLE_0_2)] {
        let blocks = rust_blocks(guide);
        assert!(blocks.len() >= 10, "{} blocks", blocks.len());
        for block in blocks {
            assert!(
                sample.contains(block),
                "not in the sample, copy it from there with its indentation:\n{block}"
            );
        }
    }
}

/// Every extension point is in one of the guides.
#[test]
fn ag8_the_guide_shows_a_contribution_to_every_point() {
    let code = [GUIDE, GUIDE_0_2].map(|guide| rust_blocks(guide).concat());
    let code = code.concat();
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
    let guides = [GUIDE, GUIDE_0_2].concat();
    let fields = world.lines().filter_map(|line| {
        let (name, _) = line.trim().strip_prefix("pub ")?.split_once(": ")?;
        Some(name.replace('_', "-"))
    });
    let mut count = 0;
    for name in fields {
        // In the text or as a field in the code.
        let names = [format!("`{name}`"), format!("{}:", name.replace('-', "_"))];
        assert!(
            names.iter().any(|name| guides.contains(name)),
            "no `{name}`"
        );
        count += 1;
    }
    assert_eq!(count, 12 + 8);
}

#[test]
fn ag8_rust_blocks_are_found_in_a_document() {
    let markdown = "a\n```rust\nlet x;\n```\nb\n```\nnot rust\n```\n```rust\nlet y;\n```\n";
    assert_eq!(rust_blocks(markdown), ["let x;\n", "let y;\n"]);
}

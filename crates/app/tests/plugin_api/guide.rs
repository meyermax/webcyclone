//! The code in `docs/plans/stage-1/api-guide.md` is the code of the sample, which compiles.

const GUIDE: &str = include_str!("../../../../docs/plans/stage-1/api-guide.md");
const SAMPLE: &str = include_str!("sample.rs");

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
    let blocks = rust_blocks(GUIDE);
    assert!(blocks.len() >= 10, "{} blocks", blocks.len());
    for block in blocks {
        assert!(
            SAMPLE.contains(block),
            "not in the sample, copy it from there with its indentation:\n{block}"
        );
    }
}

/// Every extension point is in the guide.
#[test]
fn ag8_the_guide_shows_a_contribution_to_every_point() {
    let code = rust_blocks(GUIDE).concat();
    for contribution in [
        "Command {",
        "KeyBinding {",
        "Setting {",
        "ToolWindow {",
        "Theme {",
    ] {
        assert!(code.contains(contribution), "no `{contribution}`");
    }
}

#[test]
fn ag8_rust_blocks_are_found_in_a_document() {
    let markdown = "a\n```rust\nlet x;\n```\nb\n```\nnot rust\n```\n```rust\nlet y;\n```\n";
    assert_eq!(rust_blocks(markdown), ["let x;\n", "let y;\n"]);
}

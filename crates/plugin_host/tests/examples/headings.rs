//! QA-2, PL-9: the example `acme.headings` — a tree of the Markdown files and their headings, asked for a level at a
//! time, with the depth of its setting and the file of a heading opened at its line.

use webcyclone_core::api::{
    documents::Documents as _,
    texts::Label,
    tool_windows::{ToolWindowEvent, TreeNode},
};

use super::*;

const ID: &str = "acme.headings";
const TREE: &str = "acme.headings.tree";

fn level(world: &World, parent: Option<&str>) -> Vec<TreeNode> {
    let asked = world.test.calls.tree_children(TREE, parent).unwrap();
    wait(asked).unwrap()
}

/// The nodes below `parent`, each followed by the ones below it: `  text`, two spaces a level.
fn drawn(world: &World, parent: &str, depth: usize) -> Vec<String> {
    let mut rows = Vec::new();
    for node in level(world, Some(parent)) {
        let Label::Data(text) = &node.label else {
            panic!("{node:?}");
        };
        rows.push(format!("{}{text}", "  ".repeat(depth)));
        let below = drawn(world, &node.id, depth + 1);
        assert_eq!(node.expandable, !below.is_empty(), "{text}");
        rows.extend(below);
    }
    rows
}

/// QA-2: the tree has the Markdown files of the project and not the ones of packages; below a file its headings by their
/// levels, a skipped level too, without the ones in a block of code; the setting says how deep they go; Enter opens the
/// file at the heading; an edit that is not saved counts.
#[test]
fn s7_qa2_the_example_with_a_tree_shows_the_headings_of_the_project() {
    let guide = "# Guide\n\ntext\n\n### Skipped a level\n\n## Install\n\n```sh\n# not a heading\n```\n\n### By hand\n\n#### Deep\n\n# Second #\n";
    let files = [
        ("README.md", "no headings\n"),
        ("docs/guide.md", guide),
        ("docs/main.ts", "// # not Markdown\n"),
        ("node_modules/a/README.md", "# Of a package\n"),
    ];
    let world = World::with(&[ID], &files);
    world.test.settings.set(
        "acme.headings.depth",
        webcyclone_core::api::values::Value::Integer(3),
    );
    let top = level(&world, None);
    let names: Vec<_> = top.iter().map(|node| node.path.clone().unwrap()).collect();
    assert_eq!(names, ["README.md", "docs/guide.md"]);
    assert!(level(&world, Some(&top[0].id)).is_empty());
    let guide_node = &top[1].id;
    assert_eq!(
        drawn(&world, guide_node, 0),
        [
            "Guide",
            "  Skipped a level",
            "  Install",
            "    By hand",
            "Second"
        ]
    );
    world.test.settings.set(
        "acme.headings.depth",
        webcyclone_core::api::values::Value::Integer(1),
    );
    assert_eq!(drawn(&world, guide_node, 0), ["Guide", "Second"]);

    // Enter on a heading: the file opens at its line, for the person who pressed it.
    let second = level(&world, Some(guide_node)).remove(1).id;
    assert_eq!(second, "16:docs/guide.md");
    let pressed = ToolWindowEvent::Activated(second);
    wait(
        world
            .test
            .calls
            .tool_window_event_by_person(TREE, pressed)
            .unwrap(),
    )
    .unwrap();
    eventually(|| {
        let open = world.test.documents.open_documents();
        open.iter().any(|document| document.path == "docs/guide.md")
    });
    assert_eq!(world.told(), [], "the plugin may open a file now");

    // The open document with an edit that is not on the disk.
    world.test.documents.open("README.md");
    world
        .test
        .documents
        .type_after("README.md", "no headings", "\n# New");
    assert_eq!(drawn(&world, &top[0].id, 0), ["New"]);
}

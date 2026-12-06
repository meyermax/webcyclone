//! The examples of the handlers: the core calls the handler of the plugin and gets what the page says.

use webcyclone_core::api::{
    search::{SearchKind, SearchTarget},
    text::{Position, Range},
    tool_windows::ToolWindowEvent,
};

use super::*;

/// `command-handler`: the arguments reach `run`; an `ApiError` it throws is the error of the command.
pub fn command_handler() {
    let world = World::of("command-handler");
    world.run("author.counter.add");
    world.notified("Count: 1");
    world.run_with("author.counter.add", vec![argument("step", 5_i64)]);
    world.notified("Count: 6");
}

/// `settings-handler`: the value when the code is loaded, then the change.
pub fn settings_handler() {
    let world = World::of("settings-handler");
    world.run("author.speed.show");
    world.status_says("Speed: slow");
    world.test.settings.set("author.speed.mode", "fast");
    world.status_says("Speed: fast");
}

/// `tool-window-handler`: the levels of the tree, and the event of what the person did.
pub fn tool_window_handler() {
    let world = World::of("tool-window-handler");
    let calls = &world.test.calls;
    let top = wait(calls.tree_children("author.fruits.tree", None).unwrap()).unwrap();
    let ids: Vec<&str> = top.iter().map(|node| node.id.as_str()).collect();
    assert_eq!(ids, ["fruits"]);
    let fruits = wait(
        calls
            .tree_children("author.fruits.tree", Some("fruits"))
            .unwrap(),
    )
    .unwrap();
    let ids: Vec<&str> = fruits.iter().map(|node| node.id.as_str()).collect();
    assert_eq!(ids, ["apple", "pear"]);
    let event = ToolWindowEvent::Activated("apple".into());
    wait(
        calls
            .tool_window_event("author.fruits.tree", event)
            .unwrap(),
    )
    .unwrap();
    world.notified("You chose apple");
}

/// `document-handler`: the event of an opened document.
pub fn document_handler() {
    let world = World::with(
        "document-handler",
        Start {
            files: &[("story.md", "one two three\n")],
            ..Start::default()
        },
    );
    world.test.documents.open("story.md");
    world.status_says("Words: 3");
}

/// `project-handler`: woken by its `activation`, then the event of the trust.
pub fn project_handler() {
    let world = World::with(
        "project-handler",
        Start {
            files: &[("package.json", "{}\n")],
            ..Start::default()
        },
    );
    world.status_says("Project: trusted");
    world.test.trust.set(false);
    world.status_says("Project: not trusted");
}

/// `language-handler`: the quick fix of a diagnostic and its edits.
pub fn language_handler() {
    let world = World::with(
        "language-handler",
        Start {
            files: &[("note.md", "I saw teh cat\n")],
            ..Start::default()
        },
    );
    let document = world.test.documents.open("note.md");
    world.until("no warning of the typo", || {
        let published = world.test.services.diagnostics.of("note.md");
        published
            .iter()
            .any(|published| published.diagnostics.len() == 1)
    });
    let range = Range::new(Position::new(0, 7), Position::new(0, 7));
    let answers = wait(
        world
            .test
            .calls
            .code_actions(&document, range, None)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(answers.len(), 1, "{answers:?}");
    let action = &answers[0];
    assert_eq!(action.provider, "author.spelling.checks");
    assert_eq!(action.value.title, "Replace with 'the'");
    let edits = world
        .test
        .calls
        .resolve_code_action(&action.provider, &document, &action.value.data)
        .unwrap();
    let edits = wait(edits).unwrap();
    assert_eq!(edits[0].edits[0].new_text, "the");
    assert_eq!(
        edits[0].edits[0].range,
        Range::new(Position::new(0, 6), Position::new(0, 9))
    );
}

/// `search-handler`: the results it adds, with their targets.
pub fn search_handler() {
    let world = World::of("search-handler");
    let found = world.search(SearchKind::Symbols, "api");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].label, "API");
    assert!(
        matches!(&found[0].target, SearchTarget::Location(location) if location.path == "GLOSSARY.md")
    );
}

/// `pick-list-handler`: the items for the context of the list, a pinned one and the groups.
pub fn pick_list_handler() {
    let world = World::of("pick-list-handler");
    world.run("author.pets.dogs");
    world.logged("show-list author.pets.list dogs center");
    let items = wait(
        world
            .test
            .calls
            .pick_list_items("author.pets.list", Some("dogs".into()))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(items.len(), 3);
    assert!(items[0].pinned);
    assert_eq!(items[1].group_key.as_deref(), Some("lists.old"));
    let chosen = &items[1].command;
    world.run_with(&chosen.command, chosen.arguments.clone());
    world.notified("You chose Rex");
}

//! The examples of the services: the plugin calls the service and what it did is seen.

use webcyclone_core::api::search::{SearchKind, SearchTarget};

use super::*;

/// `documents`: the open ones and the active one.
pub fn documents() {
    let world = World::with(
        "documents",
        Start {
            files: &[("todo.md", "a\n"), ("notes.md", "b\n")],
            ..Start::default()
        },
    );
    world.test.documents.open("todo.md");
    world.test.documents.open("notes.md");
    world.run("author.open-files.count");
    world.notified("Open documents: 2, the active one is notes.md");
}

/// `diagnostics`: what the command published.
pub fn diagnostics() {
    let long = "x".repeat(100);
    let text = format!("short\n{long}\n");
    let world = World::with(
        "diagnostics",
        Start {
            files: &[("wide.md", &text)],
            ..Start::default()
        },
    );
    world.test.documents.open("wide.md");
    world.run("author.long-lines.check");
    world.until("no diagnostic of the long line", || {
        let published = world.test.services.diagnostics.of("wide.md");
        published.iter().any(|published| {
            published.provider == "author.long-lines.checks"
                && published.diagnostics.len() == 1
                && published.diagnostics[0].message == "The line is 100 characters long"
        })
    });
}

/// `commands`: the command it started, with its argument.
pub fn commands() {
    let world = World::of("commands");
    world.run("author.chain.start");
    world.notified("Step 2");
}

/// `settings`: the value of a setting of its own.
pub fn settings() {
    let world = World::of("settings");
    world.run("author.margin.show");
    world.notified("The margin is 80 columns");
    world.test.settings.set("author.margin.columns", 100_i64);
    world.run("author.margin.show");
    world.notified("The margin is 100 columns");
}

/// `tool-windows`: shown with the focus while the person waits, then asked again.
pub fn tool_windows() {
    let world = World::of("tool-windows");
    world.run("author.clock-window.show");
    world.logged("show author.clock-window.window with focus");
    let text = wait(world.test.calls.text("author.clock-window.window").unwrap()).unwrap();
    assert_eq!(text, "Shown 1 times");
}

/// `project`: the name of its root and the trust.
pub fn project() {
    let world = World::of("project");
    world.run("author.where.show");
    let name = world
        .root
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    world.notified(&format!("Project {name}, trusted"));
}

/// `search`: the results it added to a search of Find in Files.
pub fn search() {
    let world = World::with(
        "search",
        Start {
            files: &[("plan.md", "# Plan\n- TODO the dates\n")],
            ..Start::default()
        },
    );
    world.test.documents.open("plan.md");
    let found = world.search(SearchKind::Text, "todo");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].label, "- TODO the dates");
    assert!(
        matches!(&found[0].target, SearchTarget::Location(location) if location.path == "plan.md")
    );
}

/// `status-bar`: what the item shows after each command.
pub fn status_bar() {
    let world = World::of("status-bar");
    world.status_says("Idle");
    world.run("author.busy.toggle");
    world.status_says("Working");
    world.run("author.busy.toggle");
    world.status_says("Idle");
}

/// `notifications`: shown, then hidden.
pub fn notifications() {
    let world = World::of("notifications");
    world.run("author.reminder.remind");
    world.notified("Drink some water");
    world.run("author.reminder.dismiss");
    world.until("the notification is still shown", || {
        world.notifications().is_empty()
    });
}

/// `processes`: what it gave the program on its input, and what it read.
pub fn processes() {
    let world = World::with(
        "processes",
        Start {
            files: &[("list.md", "a\nb\nc\n")],
            programs: &["wc"],
        },
    );
    world.test.documents.open("list.md");
    let call = world
        .test
        .calls
        .run_command_by_person("author.line-count.count", Vec::new())
        .unwrap();
    world.until("wc does not get its whole input", || {
        let started = world.test.processes.started();
        started
            .first()
            .is_some_and(|process| process.input_is_closed())
    });
    let process = world.test.processes.started().remove(0);
    assert_eq!(process.read_input(), b"a\nb\nc\n");
    process.write("       3\n");
    process.exit(Some(0));
    wait(call).unwrap();
    world.notified("3 lines");
}

/// `pick-lists`: the list over its own status item.
pub fn pick_lists() {
    let world = World::of("pick-lists");
    world.status_says("Mood: ?");
    world.run("author.mood.pick");
    world.logged("show-list author.mood.list - status-item author.mood.item");
    let items = wait(
        world
            .test
            .calls
            .pick_list_items("author.mood.list", None)
            .unwrap(),
    )
    .unwrap();
    let chosen = &items[1].command;
    world.run_with(&chosen.command, chosen.arguments.clone());
    world.status_says("Mood: busy");
}

/// `dialogs`: the prompt, asked again with its error, and the answer.
pub fn dialogs() {
    let world = World::of("dialogs");
    world.run("author.new-note.create");
    world.logged("ask-text author.new-note.title \"\"");
    world.run_with("author.new-note.answer", vec![argument("text", " ")]);
    world.logged("ask-text author.new-note.title \"\" error prompts.empty");
    world.run_with(
        "author.new-note.answer",
        vec![argument("text", "Groceries")],
    );
    world.notified("Note created: Groceries");
}

/// `terminals`: the provider of the terminal was asked to run the program by its absolute path.
pub fn terminals() {
    let world = World::of("terminals");
    // The program of the project's PATH of the test, which the core finds by its name.
    let npm = world.root.join("bin/npm");
    write(&npm, "#!/bin/sh\n");
    world.run("author.tests.run");
    world.notified("The tests run in the terminal");
    let asked = world.terminal.lock().unwrap().clone();
    assert!(
        asked
            .iter()
            .any(|call| call.contains(&npm.display().to_string()) && call.contains("Tests")),
        "{asked:?}"
    );
}

/// `system`: the link it opened.
pub fn system() {
    let world = World::of("system");
    world.run("author.docs-link.open");
    world.logged("open-url https://example.com/docs");
}

/// `storage`: the value it kept, from one run of the command to the next.
pub fn storage() {
    let world = World::of("storage");
    world.run("author.visits.count");
    world.notified("Visit 1");
    world.run("author.visits.count");
    world.notified("Visit 2");
}

/// `clipboard`: the text on the clipboard.
pub fn clipboard() {
    let world = World::with(
        "clipboard",
        Start {
            files: &[("src/app.ts", "let a;\n")],
            ..Start::default()
        },
    );
    world.test.documents.open("src/app.ts");
    world.run("author.copy-path.copy");
    world.notified("Copied src/app.ts");
    assert_eq!(
        world.clipboard.lock().unwrap().as_deref(),
        Some("src/app.ts")
    );
}

/// `secrets`: none, then the one it kept.
pub fn secrets() {
    let world = World::of("secrets");
    world.run("author.token.check");
    world.notified("No token");
    world.run("author.token.remember");
    world.run("author.token.check");
    world.notified("A token is kept");
}

/// `leaving`: the mark of the question before leaving, and its end.
pub fn leaving() {
    let world = World::of("leaving");
    world.run("author.upload.start");
    let marks = world._own.leaving.shown("en");
    assert_eq!(marks.len(), 1, "{marks:?}");
    assert_eq!(marks[0].doing, "An upload runs");
    world.run("author.upload.done");
    assert!(world._own.leaving.is_empty());
}

/// `decorations`: what the command set.
pub fn decorations() {
    let world = World::with(
        "decorations",
        Start {
            files: &[("a.ts", "// FIXME one\nlet a; // FIXME two\n")],
            ..Start::default()
        },
    );
    world.test.documents.open("a.ts");
    world.run("author.underline.mark");
    world.until("no decorations of the source", || {
        let set = world.test.services.decorations.of("a.ts");
        set.iter().any(|source| source.decorations.len() == 4)
    });
}

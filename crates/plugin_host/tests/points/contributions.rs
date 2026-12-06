//! The examples of the contributions: what `plugin.toml` declares is in the registry, and what a person does with
//! it gives what the page of the point says.

use webcyclone_core::api::{
    commands::Command, language_servers::LanguageServer, languages::Language,
    notifications::Notification, search::SearchKind, settings::Setting, status_bar::StatusItem,
    themes::Theme, tool_windows::ToolWindow,
};

use super::*;

/// `[[command]]`: the command is registered, and running it shows the notification of the plugin.
pub fn command() {
    let world = World::of("command");
    assert!(world.contributes::<Command>("author.hello.say"));
    world.run("author.hello.say");
    world.notified("Hello from a command");
}

/// `[[key-binding]]`: registered without a problem (its keys are free), its command runs.
pub fn key_binding() {
    let world = World::of("key-binding");
    assert!(world.points().contains(&ExtensionPoint::KeyBindings));
    world.run("author.keys.hello");
    world.notified("Hello from the keys");
}

/// `[[setting]]`: its default, then the value a person set.
pub fn setting() {
    let world = World::of("setting");
    assert!(world.contributes::<Setting>("author.salute.name"));
    world.run("author.salute.greet");
    world.notified("Hello, World!");
    world.test.settings.set("author.salute.name", "Ada");
    world.run("author.salute.greet");
    world.notified("Hello, Ada!");
}

/// `[[tool-window]]` with a list: the core asks for its items.
pub fn tool_window() {
    let world = World::of("tool-window");
    assert!(world.contributes::<ToolWindow>("author.notes.list"));
    let items = wait(world.test.calls.list_items("author.notes.list").unwrap()).unwrap();
    let ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(ids, ["milk", "call"], "{}", world.point);
    world.run("author.notes.toggle");
    world.logged("toggle author.notes.list");
}

/// `[[theme]]`: among the themes without a line of code.
pub fn theme() {
    let world = World::of("theme");
    let theme = world.test.registry.find::<Theme>("author.dusk.theme");
    let theme = theme.expect("the theme is registered");
    assert_eq!(theme.value.colors.len(), 3);
    assert_eq!(
        world.status().unwrap().state,
        PluginState::Registered,
        "no code ran"
    );
}

/// `[[menu-item]]`: in the menu of the editor, its command runs.
pub fn menu_item() {
    let world = World::of("menu-item");
    assert!(world.points().contains(&ExtensionPoint::MenuItems));
    world.run("author.menu.hello");
    world.notified("Hello from the menu");
}

/// `[[document-listener]]`: an opened Markdown document is told to the plugin, which says so.
pub fn document_listener() {
    let world = World::with(
        "document-listener",
        Start {
            files: &[("README.md", "# Read me\n")],
            ..Start::default()
        },
    );
    world.test.documents.open("README.md");
    world.status_says("Opened: README.md");
}

/// `[[project-listener]]`: woken by its `activation`, told of a file written on the disk.
pub fn project_listener() {
    let world = World::with(
        "project-listener",
        Start {
            files: &[("README.md", "# Read me\n")],
            ..Start::default()
        },
    );
    world.wait_until("woken by README.md", |status| {
        status.state == PluginState::Running
    });
    // The watcher of the system: what it sees after the plugin is loaded.
    let round = std::cell::Cell::new(0);
    world.until("the change of notes.txt is not told", || {
        round.set(round.get() + 1);
        write(
            &world.root.join("notes.txt"),
            &format!("note {}\n", round.get()),
        );
        std::thread::sleep(Duration::from_millis(100));
        world
            .status_items()
            .iter()
            .any(|item| item == "Changed: notes.txt")
    });
}

/// `[[language-provider]]`: what it publishes is the diagnostics of the document.
pub fn language_provider() {
    let world = World::with(
        "language-provider",
        Start {
            files: &[("plan.md", "# Plan\nTODO write it\ndone\n")],
            ..Start::default()
        },
    );
    world.test.documents.open("plan.md");
    world.until("no diagnostics of the provider", || {
        let published = world.test.services.diagnostics.of("plan.md");
        published.iter().any(|published| {
            published.provider == "author.todos.checks"
                && published.diagnostics.len() == 1
                && published.diagnostics[0].range.start.line == 1
        })
    });
}

/// `[[search-source]]`: Search Everywhere finds its result, whose command runs.
pub fn search_source() {
    let world = World::of("search-source");
    let found = world.search(SearchKind::Actions, "home");
    let labels: Vec<&str> = found.iter().map(|result| result.label.as_str()).collect();
    assert_eq!(labels, ["Bookmark: Home Page"]);
    world.run_with(
        "author.bookmarks.show",
        vec![argument("url", "https://example.com/")],
    );
    world.notified("Bookmark: https://example.com/");
}

/// `[[status-item]]` with `initial`: shown without a line of code.
pub fn status_item() {
    let world = World::of("status-item");
    assert!(world.contributes::<StatusItem>("author.ready.state"));
    world.status_says("Ready");
    assert_eq!(
        world.status().unwrap().state,
        PluginState::Registered,
        "no code ran"
    );
}

/// `[[notification]]`: the command shows it with its argument, its button runs the command again.
pub fn notification() {
    let world = World::of("notification");
    assert!(world.contributes::<Notification>("author.greeting.hello"));
    world.run("author.greeting.greet");
    world.notified("Hello, World!");
    let shown = world.test.services.notifications.shown("en");
    let actions: Vec<&str> = shown[0]
        .actions
        .iter()
        .map(|action| action.title.as_str())
        .collect();
    assert_eq!(actions, ["Again"]);
}

/// `[[process]]`: the program runs as the process of the contribution, its output is read to its end.
pub fn process() {
    let world = World::with(
        "process",
        Start {
            programs: &["uname"],
            ..Start::default()
        },
    );
    let call = world
        .test
        .calls
        .run_command_by_person("author.system.name", Vec::new())
        .unwrap();
    world.until("uname is not started", || {
        !world.test.processes.started().is_empty()
    });
    let started = world.test.processes.started();
    started[0].write("Darwin\n");
    started[0].exit(Some(0));
    wait(call).unwrap();
    world.notified("System: Darwin");
}

/// `[[pick-list]]`: shown in the middle, its items, the command of the chosen one.
pub fn pick_list() {
    let world = World::of("pick-list");
    world.run("author.colors.pick");
    world.logged("show-list author.colors.list - center");
    let items = wait(
        world
            .test
            .calls
            .pick_list_items("author.colors.list", None)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(items.len(), 3);
    let chosen = &items[0].command;
    world.run_with(&chosen.command, chosen.arguments.clone());
    world.notified("You picked red");
}

/// `[[text-prompt]]`: asked while the person waits, the answer is the argument `text` of its command.
pub fn text_prompt() {
    let world = World::of("text-prompt");
    world.run("author.ask.start");
    world.logged("ask-text author.ask.name \"\"");
    world.run_with("author.ask.answer", vec![argument("text", "Ada")]);
    world.notified("Nice to meet you, Ada");
}

/// `[[confirmation]]`: asked while the person waits; its button runs the command.
pub fn confirmation() {
    let world = World::of("confirmation");
    world.run("author.reset.start");
    world.logged("confirm author.reset.ask count=3 -> author.reset.confirmed");
    wait(
        world
            .test
            .calls
            .run_confirmed("author.reset.ask", Vec::new())
            .unwrap(),
    )
    .unwrap();
    world.notified("The counter is reset");
}

/// `[[language]]`: files get it by their names, without a line of code.
pub fn language() {
    let world = World::of("language");
    assert!(world.contributes::<Language>("ini"));
    assert_eq!(world.test.registry.language_of("config/app.ini"), "ini");
    assert_eq!(world.test.registry.language_of(".editorconfig"), "ini");
}

/// `[[language-server]]`: registered, and its program may run once a person allowed it.
pub fn language_server() {
    let world = World::of("language-server");
    assert!(world.contributes::<LanguageServer>("author.marksman.server"));
    world
        .test
        .registry
        .may_run("author.marksman", "marksman")
        .unwrap();
    assert!(
        world
            .test
            .registry
            .may_run("author.marksman", "bash")
            .is_err()
    );
}

/// `[[decoration-source]]`: what it sets is the decorations of the document.
pub fn decoration_source() {
    let world = World::with(
        "decoration-source",
        Start {
            files: &[("notes.md", "# Notes\nNOTE check the dates\nplain\n")],
            ..Start::default()
        },
    );
    world.test.documents.open("notes.md");
    world.until("no decorations of the source", || {
        let set = world.test.services.decorations.of("notes.md");
        set.iter().any(|source| source.decorations.len() == 2)
    });
}

//! Third-party plugins in the application (docs/decisions/0076): a folder of the user with `plugin.toml` and
//! TypeScript is a plugin of every project; the ones of a project run while it is trusted; `--safe-mode` runs
//! none and says so. Their code runs on the threads of the host of plugins, so these tests let the executor
//! wait for them (`allow_parking`) and look again until it is done.

use std::{path::Path, time::Duration};

use gpui_kit::TestAppContext;
use webcyclone_core::api::commands::Argument;
use webcyclone_plugin_host::lifecycle::{GrantAsked, Origin, PluginState};

use crate::support::{FILE, Profile, Running};

/// The engine and the converter compiled once for the tests of a run.
fn cache() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("plugin-lifecycle-cache")
}

/// `<folder>/<id>`: a command `<id>.go`, an item of the status bar with its text before the plugin runs, and
/// TypeScript whose top level and command show notifications.
fn write_plugin(folder: &Path, id: &str, main: &str) {
    let plugin = folder.join(id);
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    std::fs::create_dir_all(plugin.join("strings")).unwrap();
    let manifest = format!(
        "id = \"{id}\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\nimplementation = \"ts\"\n\n\
         [[command]]\nid = \"{id}.go\"\ntitle-key = \"go\"\n\n\
         [[notification]]\nid = \"{id}.said\"\nseverity = \"information\"\ntext-key = \"said\"\n\n\
         [[notification]]\nid = \"{id}.top\"\nseverity = \"information\"\ntext-key = \"said\"\n\n\
         [[status-item]]\nid = \"{id}.state\"\nside = \"right\"\norder = 50\n\
         initial = {{ text = {{ key = \"idle\" }}, level = \"normal\", command = \"{id}.go\" }}\n"
    );
    std::fs::write(plugin.join("plugin.toml"), manifest).unwrap();
    let strings =
        "name = \"Third\"\ngo = \"Say It Now\"\nsaid = \"Said: %{what}\"\nidle = \"Not woken\"\n";
    std::fs::write(plugin.join("strings/en.toml"), strings).unwrap();
    std::fs::write(plugin.join("src/main.ts"), main).unwrap();
}

/// Top level and command say something with a notification of the plugin.
fn saying(id: &str) -> String {
    format!(
        "import {{ notifications, type Plugin }} from \"webcyclone:plugin\";\n\
         notifications.show(\"{id}.top\", [{{ name: \"what\", value: \"top\" }}]);\n\
         export default {{ commandHandler: {{ run(): void {{\n  \
         notifications.show(\"{id}.said\", [{{ name: \"what\", value: \"command\" }}]);\n}} }} }} satisfies Plugin;\n"
    )
}

fn notifications(running: &Running) -> Vec<String> {
    let shown = running.app.services.notifications.shown("en").into_iter();
    shown.map(|shown| shown.text).collect()
}

fn state(running: &Running, id: &str) -> Option<PluginState> {
    let statuses = running.app.plugins.statuses().into_iter();
    statuses
        .filter(|status| status.id == id)
        .map(|status| status.state)
        .next_back()
}

/// What the display does first: the callbacks of the frame. Before it nothing of a plugin runs (PL-3).
fn first_frame(running: &Running) {
    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
}

/// Settles until `done`, with the threads of the host working meanwhile.
fn settle_until(running: &Running, done: impl Fn(&Running) -> bool) {
    for _ in 0..2000 {
        if done(running) {
            return;
        }
        running.settle();
        std::thread::sleep(Duration::from_millis(5));
    }
    let statuses = running.app.plugins.statuses();
    panic!(
        "not done in time: {statuses:?}; notifications {:?}",
        notifications(running)
    );
}

/// PL-3, PL-20: a global plugin of the user is in the project before any of its code runs — its command is in
/// the catalog of Find Action, its item in the status bar has its first text — and the command runs it: the top
/// level, then the command, each telling it with a notification of the plugin.
#[gpui_kit::test]
fn pl3_pl20_a_global_plugin_is_in_the_window_before_its_code_runs(cx: &mut TestAppContext) {
    let profile = Profile::new();
    write_plugin(&profile.plugins(), "acme.third", &saying("acme.third"));
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    settle_until(&running, |running| {
        state(running, "acme.third") == Some(PluginState::Registered)
    });
    let catalog = running.app.runner.catalog();
    let actions = catalog.actions(&running.context(), "en");
    let found = actions.iter().find(|action| action.id == "acme.third.go");
    assert_eq!(
        found.map(|action| action.title.as_str()),
        Some("Say It Now"),
        "in Find Action"
    );
    let items = running.app.services.status_items.items("en");
    assert!(
        items.iter().any(|item| item.text == "Not woken"),
        "{items:?}"
    );
    assert_eq!(
        notifications(&running),
        [""; 0],
        "no line of the plugin ran"
    );
    first_frame(&running);
    std::thread::sleep(Duration::from_millis(100));
    running.settle();
    assert_eq!(
        notifications(&running),
        [""; 0],
        "the first frame does not wake it"
    );

    running.execute("acme.third.go", Vec::<Argument>::new());
    settle_until(&running, |running| notifications(running).len() == 2);
    assert_eq!(notifications(&running), ["Said: top", "Said: command"]);
    assert_eq!(state(&running, "acme.third"), Some(PluginState::Running));
}

/// PL-19: `--safe-mode` — no third-party plugin is read or run, and the window says so.
#[gpui_kit::test]
fn pl19_safe_mode_runs_no_plugin_and_the_window_says_so(cx: &mut TestAppContext) {
    let profile = Profile::new();
    write_plugin(&profile.plugins(), "acme.third", &saying("acme.third"));
    let mut startup = profile.startup();
    startup.plugins.safe_mode = true;
    let running = profile.start_with(startup, cx);
    running.settle();
    assert_eq!(state(&running, "acme.third"), Some(PluginState::SafeMode));
    assert!(running.app.registry.plugin("acme.third").is_none());
    let message = running.the_message();
    assert!(message.contains("safe mode"), "{message}");
}

/// PL-20, SEC-2: a plugin of a project that is not trusted runs no line; trusted, it is registered without a
/// restart.
#[gpui_kit::test]
fn pl20_sec2_a_plugin_of_the_project_runs_after_the_project_is_trusted(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let of_project = profile.project().join(".webcyclone/plugins");
    write_plugin(&of_project, "acme.local", &saying("acme.local"));
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    settle_until(&running, |running| {
        state(running, "acme.local") == Some(PluginState::UntrustedProject)
    });
    first_frame(&running);
    assert!(running.app.registry.plugin("acme.local").is_none());
    running.app.trust.set(true);
    settle_until(&running, |running| {
        state(running, "acme.local") == Some(PluginState::Registered)
    });
    running.execute("acme.local.go", Vec::<Argument>::new());
    settle_until(&running, |running| notifications(running).len() == 2);
    let origin = running.app.plugins.statuses()[0].origin;
    assert_eq!(origin, Origin::Project);
}

/// PL-16, AR-4: a plugin whose top level loops is stopped by the limit of loading; meanwhile the editor takes
/// what is typed, and the command that woke it ends with the error, which the window shows.
#[gpui_kit::test]
fn pl16_ar4_an_endless_loop_at_the_top_level_does_not_keep_the_input(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let looping = "import type { Plugin } from \"webcyclone:plugin\";\nwhile (true) {}\n\
                   export default { commandHandler: { run(): void {} } } satisfies Plugin;\n";
    write_plugin(&profile.plugins(), "acme.loop", looping);
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    startup.plugins.decision = Some(std::sync::Arc::new(GrantAsked));
    startup.plugins.limits.load = Duration::from_secs(2);
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    settle_until(&running, |running| {
        state(running, "acme.loop") == Some(PluginState::Registered)
    });
    first_frame(&running);
    running.open_file(FILE);
    running.execute("acme.loop.go", Vec::<Argument>::new());
    // While the plugin loops on the threads of the host.
    running.type_text("abc");
    let documents = running.documents();
    assert!(documents[0].1.starts_with("abc"), "{documents:?}");
    assert!(
        !matches!(state(&running, "acme.loop"), Some(PluginState::Failed(_))),
        "typed while it loops"
    );
    settle_until(&running, |running| {
        matches!(state(running, "acme.loop"), Some(PluginState::Failed(_)))
    });
    settle_until(&running, |running| !running.messages().is_empty());
    let messages = running.messages().join("\n");
    // The command that failed and what is wrong with the plugin, with its name.
    assert!(messages.contains("plugin acme.loop"), "{messages}");
    assert!(messages.contains("past the limit"), "{messages}");
}

/// AR-4: quitting does not wait for the code of a plugin: while its command loops on a thread of the host, the
/// application quits at once, before the limit of the command ends it.
#[gpui_kit::test]
fn ar4_quitting_does_not_wait_for_the_code_of_a_plugin(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let looping = "import type { Plugin } from \"webcyclone:plugin\";\n\
                   export default { commandHandler: { run(): void { while (true) {} } } } satisfies Plugin;\n";
    write_plugin(&profile.plugins(), "acme.busy", looping);
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    settle_until(&running, |running| {
        state(running, "acme.busy") == Some(PluginState::Registered)
    });
    first_frame(&running);
    running.execute("acme.busy.go", Vec::<Argument>::new());
    settle_until(&running, |running| {
        state(running, "acme.busy") == Some(PluginState::Running)
    });
    running.execute(webcyclone_app::QUIT, Vec::<Argument>::new());
    running.settle();
    assert_eq!(running.quits.get(), 1, "quit at once");
    let calls = running.app.plugins.statuses()[0].account.calls;
    assert_eq!(calls, 0, "the command of the plugin still runs");
}

/// PL-13, docs/decisions/0073: a third-party plugin gets the services that act for it — its own store of data —
/// as a built-in one does, not the services of the project, which know no plugin.
#[gpui_kit::test]
fn pl13_a_third_party_plugin_keeps_its_own_data(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let keeping = "import { notifications, storage, type Plugin } from \"webcyclone:plugin\";\n\
                   export default { commandHandler: { run(): void {\n  \
                   storage.set(\"global\", \"count\", \"7\");\n  \
                   const count = storage.get(\"global\", \"count\") ?? \"none\";\n  \
                   notifications.show(\"acme.keeps.said\", [{ name: \"what\", value: count }]);\n\
                   } } } satisfies Plugin;\n";
    write_plugin(&profile.plugins(), "acme.keeps", keeping);
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    settle_until(&running, |running| {
        state(running, "acme.keeps") == Some(PluginState::Registered)
    });
    first_frame(&running);
    running.execute("acme.keeps.go", Vec::<Argument>::new());
    settle_until(&running, |running| !notifications(running).is_empty());
    assert_eq!(notifications(&running), ["Said: 7"]);
}

/// The command says `word`.
fn saying_word(id: &str, word: &str) -> String {
    saying(id).replace("value: \"command\"", &format!("value: \"{word}\""))
}

fn is_frozen(running: &Running, id: &str) -> Option<(bool, bool)> {
    let mut statuses = running.app.plugins.statuses().into_iter();
    let status = statuses.rfind(|status| status.id == id)?;
    Some((status.frozen, status.draft_differs))
}

/// PL-21: Freeze Plugin and Unfreeze Plugin are in Find Action. Frozen from it, a global plugin runs from its
/// snapshot in the window: an edit of its source changes nothing; unfrozen, the edit runs.
#[gpui_kit::test]
fn pl21_a_plugin_frozen_from_find_action_runs_from_its_snapshot(cx: &mut TestAppContext) {
    let profile = Profile::new();
    write_plugin(
        &profile.plugins(),
        "acme.icy",
        &saying_word("acme.icy", "one"),
    );
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    settle_until(&running, |running| {
        state(running, "acme.icy") == Some(PluginState::Registered)
    });
    let catalog = running.app.runner.catalog();
    let actions = catalog.actions(&running.context(), "en");
    let titles: Vec<&str> = actions.iter().map(|action| action.title.as_str()).collect();
    assert!(titles.contains(&"Freeze Plugin"), "{titles:?}");
    assert!(titles.contains(&"Unfreeze Plugin"), "{titles:?}");
    first_frame(&running);

    let plugin = [Argument::new("plugin", "acme.icy")];
    running.execute("plugins.freeze", plugin.to_vec());
    settle_until(&running, |running| {
        is_frozen(running, "acme.icy") == Some((true, false))
            && notifications(running)
                .iter()
                .any(|text| text.starts_with("Third is frozen"))
    });
    // The watcher of the disk is off in these tests: the edit is on the disk, nobody tells the plugin about it
    // (with the watcher: crates/plugin_host/tests/lifecycle/freeze.rs).
    let main = profile.plugins().join("acme.icy/src/main.ts");
    std::fs::write(&main, saying_word("acme.icy", "two")).unwrap();
    running.execute("acme.icy.go", Vec::<Argument>::new());
    settle_until(&running, |running| {
        notifications(running).contains(&"Said: one".to_owned())
    });
    assert!(!notifications(&running).contains(&"Said: two".to_owned()));

    // The button of the question of the core answers it (docs/decisions/0084).
    running
        .app
        .runner
        .run_confirmed("plugins.confirm-unfreeze", plugin.to_vec());
    running.settle();
    settle_until(&running, |running| {
        is_frozen(running, "acme.icy") == Some((false, false))
    });
    assert!(!profile.plugins().join("acme.icy/frozen").exists());
    running.execute("acme.icy.go", Vec::<Argument>::new());
    settle_until(&running, |running| {
        notifications(running).contains(&"Said: two".to_owned())
    });
}

// --- A plugin with a shown window, reloaded and edited (review B, findings 9 and 12) ---

const ROWS: &str = "acme.rows";
const ROWS_LIST: &str = "acme.rows.list";

fn rows_manifest(extra: &str) -> String {
    format!(
        "id = \"{ROWS}\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\nmain = \"src/main.ts\"\n\n\
         [[command]]\nid = \"acme.rows.toggle\"\ntitle-key = \"toggle\"\n\n{extra}\
         [[tool-window]]\nid = \"{ROWS_LIST}\"\ntitle-key = \"list\"\nlocation = \"bottom\"\n\
         icon = {{ action = \"find\" }}\ntoggle-command = \"acme.rows.toggle\"\ncontent = \"list\"\n\
         open-at-start = false\n"
    )
}

fn rows_source(version: &str) -> String {
    format!(
        "import {{ toolWindows, type ListItem, type Plugin }} from \"webcyclone:plugin\";\n\
         export default {{\n  commandHandler: {{ run(command: string): void {{ toolWindows.toggle(\"{ROWS_LIST}\"); }} }},\n  \
         toolWindowHandler: {{\n    listItems(): ListItem[] {{\n      \
         return [{{ id: \"a\", label: {{ tag: \"data\", val: \"{version} row\" }}, matches: [] }}];\n    }},\n  }},\n\
         }} satisfies Plugin;\n"
    )
}

/// The labels of the list of `acme.rows` when it is shown.
fn shown_rows(running: &Running) -> Option<Vec<String>> {
    use gpui_kit::{Role, test::TestWindowExt as _};
    let id = webcyclone_ui::tool_window_element_id(ROWS_LIST);
    running.update(|window, _| {
        let shown = window
            .try_find(id.clone())
            .is_some_and(|panel| panel.visible());
        shown.then(|| {
            let items = window
                .within(id)
                .find_all_by_role(Role::ListItem)
                .into_iter();
            items
                .map(|item| item.label().unwrap_or_default().to_owned())
                .collect()
        })
    })
}

/// Reload of the window Plugins as its button does, waited for.
fn reload_rows(running: &Running) {
    let reloading = running.app.plugins.reload(ROWS);
    let (sender, receiver) = async_channel::bounded(1);
    let executor = running.cx.borrow().executor();
    executor
        .spawn(async move {
            let _ = sender.send(reloading.await).await;
        })
        .detach();
    settle_until(running, |_| !receiver.is_empty());
    assert!(matches!(receiver.try_recv(), Ok(Ok(()))));
}

/// UI-1, PL-21 (review B, findings 9 and 12): the shown window of a plugin shows what its new version says after
/// Reload, and stays shown when its `plugin.toml` changes — the plugin is registered again with its windows.
#[gpui_kit::test]
fn ui1_pl21_the_window_of_a_plugin_follows_a_new_version_and_an_edit_of_its_manifest(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let folder = profile.plugins().join(ROWS);
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::create_dir_all(folder.join("strings")).unwrap();
    std::fs::write(folder.join("plugin.toml"), rows_manifest("")).unwrap();
    std::fs::write(
        folder.join("strings/en.toml"),
        "name = \"Rows\"\ntoggle = \"Toggle Rows\"\nlist = \"Rows\"\nextra = \"Extra\"\n",
    )
    .unwrap();
    std::fs::write(folder.join("src/main.ts"), rows_source("v1")).unwrap();
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    startup.plugins.decision = Some(std::sync::Arc::new(GrantAsked));
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    settle_until(&running, |running| {
        state(running, ROWS) == Some(PluginState::Registered)
    });
    first_frame(&running);
    running.execute("acme.rows.toggle", Vec::new());
    settle_until(&running, |running| {
        shown_rows(running) == Some(vec!["v1 row".to_owned()])
    });

    std::fs::write(folder.join("src/main.ts"), rows_source("v2")).unwrap();
    reload_rows(&running);
    settle_until(&running, |running| {
        shown_rows(running) == Some(vec!["v2 row".to_owned()])
    });

    let extra = "[[command]]\nid = \"acme.rows.extra\"\ntitle-key = \"extra\"\n\n";
    std::fs::write(folder.join("plugin.toml"), rows_manifest(extra)).unwrap();
    reload_rows(&running);
    settle_until(&running, |running| {
        running
            .app
            .registry
            .find::<webcyclone_core::api::commands::Command>("acme.rows.extra")
            .is_some()
    });
    for _ in 0..20 {
        running.update(|window, cx| window.simulate_next_frame(cx));
        running.settle();
    }
    assert_eq!(
        shown_rows(&running),
        Some(vec!["v2 row".to_owned()]),
        "the window stays shown when plugin.toml changes"
    );
}

// --- A window open at the start that a person closed (docs/decisions/0090, review B, finding B-3) ---

const WIN: &str = "acme.win";
const WIN_LIST: &str = "acme.win.list";

fn win_manifest(extra: &str) -> String {
    format!(
        "id = \"{WIN}\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\nmain = \"src/main.ts\"\n\n\
         [[command]]\nid = \"acme.win.toggle\"\ntitle-key = \"toggle\"\n\n{extra}\
         [[tool-window]]\nid = \"{WIN_LIST}\"\ntitle-key = \"list\"\nlocation = \"right\"\n\
         icon = {{ action = \"find\" }}\ntoggle-command = \"acme.win.toggle\"\ncontent = \"list\"\n\
         open-at-start = true\n"
    )
}

fn right_open(running: &Running) -> bool {
    use webcyclone_core::api::tool_windows::Dock;
    let cx = running.cx.borrow();
    cx.read(|cx| {
        running
            .app
            .main_window
            .read(cx)
            .is_place_open(Dock::Right, cx)
    })
}

fn win_registered(running: &Running) -> bool {
    use webcyclone_core::api::tool_windows::ToolWindow;
    running.app.registry.find::<ToolWindow>(WIN_LIST).is_some()
}

/// Frames for a while: what the registry changed reaches the window, and a window that would open opens.
fn frames(running: &Running) {
    for _ in 0..20 {
        running.update(|window, cx| window.simulate_next_frame(cx));
        running.settle();
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// What a person does to the window: the focus in it, then the keys of Hide Active Tool Window (Shift+Escape).
fn close_by_person(running: &Running) {
    running.focus_tool_window(WIN_LIST);
    running.press_shortcut(webcyclone_ui::HIDE_ACTIVE_TOOL_WINDOW);
    frames(running);
    assert!(!right_open(running), "the person closed the window");
}

/// Waits for an action of the window Plugins.
fn act(
    running: &Running,
    action: impl Future<Output = Result<(), webcyclone_core::api::errors::ApiError>> + Send + 'static,
) {
    let (sender, receiver) = async_channel::bounded(1);
    running
        .cx
        .borrow()
        .executor()
        .spawn(async move {
            let _ = sender.send(action.await).await;
        })
        .detach();
    settle_until(running, |_| !receiver.is_empty());
    assert!(matches!(receiver.try_recv(), Ok(Ok(()))));
}

/// UI-2, PL-3, PL-21 (docs/decisions/0090, review B, finding B-3): a window with `open-at-start` that a person
/// closed stays closed when its plugin is registered again — its `plugin.toml` edited and read again by Reload, the
/// plugin turned off and on. It opened at its first appearance in the project; freezing and unfreezing do not open
/// it either.
#[gpui_kit::test]
fn ui2_pl3_a_window_a_person_closed_stays_closed_when_its_plugin_is_registered_again(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let folder = profile.plugins().join(WIN);
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::create_dir_all(folder.join("strings")).unwrap();
    std::fs::write(folder.join("plugin.toml"), win_manifest("")).unwrap();
    std::fs::write(
        folder.join("strings/en.toml"),
        "name = \"Win\"\ntoggle = \"Toggle Win\"\nlist = \"Win\"\nextra = \"Extra\"\n",
    )
    .unwrap();
    let main = format!(
        "import {{ toolWindows, type ListItem, type Plugin }} from \"webcyclone:plugin\";\n\
         export default {{\n  commandHandler: {{ run(): void {{ toolWindows.toggle(\"{WIN_LIST}\"); }} }},\n  \
         toolWindowHandler: {{ listItems(): ListItem[] {{ return []; }} }},\n}} satisfies Plugin;\n"
    );
    std::fs::write(folder.join("src/main.ts"), main).unwrap();
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    startup.plugins.decision = Some(std::sync::Arc::new(GrantAsked));
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    settle_until(&running, |running| {
        state(running, WIN) == Some(PluginState::Registered)
    });
    first_frame(&running);
    frames(&running);
    assert!(
        right_open(&running),
        "open at its first appearance in the project"
    );

    close_by_person(&running);
    let extra = "[[command]]\nid = \"acme.win.extra\"\ntitle-key = \"extra\"\n\n";
    std::fs::write(folder.join("plugin.toml"), win_manifest(extra)).unwrap();
    act(&running, running.app.plugins.reload(WIN));
    settle_until(&running, |running| {
        let commands = &running.app.registry;
        commands
            .find::<webcyclone_core::api::commands::Command>("acme.win.extra")
            .is_some()
    });
    frames(&running);
    assert!(
        !right_open(&running),
        "plugin.toml edited and read again: still closed"
    );

    act(&running, running.app.plugins.set_enabled(WIN, false));
    settle_until(&running, |running| !win_registered(running));
    act(&running, running.app.plugins.set_enabled(WIN, true));
    settle_until(&running, win_registered);
    frames(&running);
    assert!(!right_open(&running), "turned off and on: still closed");

    act(&running, running.app.plugins.freeze(WIN));
    frames(&running);
    act(&running, running.app.plugins.unfreeze(WIN));
    frames(&running);
    assert!(!right_open(&running), "frozen and unfrozen: still closed");
}

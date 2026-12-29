//! Third-party plugins in the program (docs/decisions/0076): a folder of the user with `plugin.toml` and TypeScript is a
//! plugin of every project; the ones of a project run while it is trusted; `--safe-mode` runs none and says so. The tests
//! of `main` with their names (`crates/app/tests/application/third_party.rs`, commit a95c65d3).

use std::{path::Path, rc::Rc, time::Duration};

use webcyclone_core::api::commands::{Argument, Command};
use webcyclone_plugin_host::lifecycle::{Origin, PluginState};

use super::kit::*;
use crate::agents::support::FILE;

/// A plugin with the command `<id>.go`, a notification `<id>.said` and an item of the status bar.
fn write_plugin(plugins: &Path, id: &str, main: &str) {
    let manifest = format!(
        "id = \"{id}\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\nmain = \"src/main.ts\"\n\n\
         [[command]]\nid = \"{id}.go\"\ntitle-key = \"go\"\n\n\
         [[notification]]\nid = \"{id}.said\"\nseverity = \"information\"\ntext-key = \"said\"\n\n\
         [[notification]]\nid = \"{id}.top\"\nseverity = \"information\"\ntext-key = \"said\"\n\n\
         [[status-item]]\nid = \"{id}.state\"\nside = \"right\"\norder = 60\n\
         initial = {{ text = {{ key = \"idle\" }}, level = \"normal\" }}\n"
    );
    let strings =
        "name = \"Third\"\ngo = \"Say It Now\"\nsaid = \"Said: %{what}\"\nidle = \"Not woken\"\n";
    write(plugins, id, &manifest, strings, main);
}

/// The top level says `top`, the command says `word`.
fn saying(id: &str, word: &str) -> String {
    format!(
        "import {{ notifications, type Plugin }} from \"webcyclone:plugin\";\n\
         const say = (id: string, value: string) => notifications.show(id, [{{ name: \"what\", value }}]);\n\
         say(\"{id}.top\", \"top\");\n\
         export default {{ commandHandler: {{ run(): void {{ say(\"{id}.said\", \"{word}\"); }} }} }} satisfies Plugin;\n"
    )
}

fn started(id: &str, main: &str, change: impl FnOnce(&mut Starting)) -> (Rc<Profile>, Running) {
    let profile = Profile::new();
    write_plugin(&profile.plugins(), id, main);
    let running = start_with(&profile, change);
    registered(&running, &[id]);
    (profile, running)
}

fn go(running: &Running, id: &str) {
    running.execute(&format!("{id}.go"), Vec::<Argument>::new());
}

/// PL-3, PL-20: a global plugin of the user is in the project before any of its code runs — its command is in Find Action,
/// its item in the status bar has its first text — and the command runs it: the top level, then the command.
#[test]
fn pl3_pl20_a_global_plugin_is_in_the_window_before_its_code_runs() {
    let id = "acme.third";
    let (_profile, running) = started(id, &saying(id, "command"), |_| {});
    assert!(actions(&running).contains(&"Say It Now".to_owned()));
    let items = status_items(&running);
    assert!(items.contains(&"Not woken".to_owned()), "{items:?}");
    wait(&running, Duration::from_millis(100));
    assert_eq!(said(&running), [""; 0], "the first frame does not wake it");
    go(&running, id);
    running.until("both said", |running| said(running).len() == 2);
    assert_eq!(said(&running), ["Said: top", "Said: command"]);
    assert_eq!(state(&running, id), Some(PluginState::Running));
}

/// PL-19: `--safe-mode`: no third-party plugin is read or run, and the window says so.
#[test]
fn pl19_safe_mode_runs_no_plugin_and_the_window_says_so() {
    let profile = Profile::new();
    let id = "acme.third";
    write_plugin(&profile.plugins(), id, &saying(id, "command"));
    let running = start_with(&profile, |startup| startup.plugins.safe_mode = true);
    running.until("it is known", |running| state(running, id).is_some());
    assert_eq!(state(&running, id), Some(PluginState::SafeMode));
    assert!(running.app.registry.plugin(id).is_none());
    let message = running.the_message();
    assert!(message.contains("safe mode"), "{message}");
}

/// PL-20, SEC-2: a plugin of a project that is not trusted runs no line; trusted, it is registered without a restart.
#[test]
fn pl20_sec2_a_plugin_of_the_project_runs_after_the_project_is_trusted() {
    let profile = Profile::new();
    let id = "acme.local";
    let of_project = profile.project().join(".webcyclone/plugins");
    write_plugin(&of_project, id, &saying(id, "command"));
    let running = start(&profile);
    running.until("it is found", |running| {
        state(running, id) == Some(PluginState::UntrustedProject)
    });
    wait(&running, Duration::from_millis(100));
    assert!(running.app.registry.plugin(id).is_none());
    assert_eq!(said(&running), [""; 0]);
    running.app.trust.set(true);
    registered(&running, &[id]);
    go(&running, id);
    running.until("both said", |running| said(running).len() == 2);
    assert_eq!(status(&running, id).unwrap().origin, Origin::Project);
}

/// PL-16, AR-4: a plugin whose top level loops is stopped by the limit of loading; meanwhile the editor takes what is
/// typed, and the command that woke it ends with the error, which the window shows.
#[test]
fn pl16_ar4_an_endless_loop_at_the_top_level_does_not_keep_the_input() {
    let id = "acme.loop";
    let looping = "import type { Plugin } from \"webcyclone:plugin\";\nwhile (true) {}\n\
                   export default { commandHandler: { run(): void {} } } satisfies Plugin;\n";
    let (_profile, running) = started(id, looping, |startup| {
        startup.plugins.limits.load = Duration::from_secs(2);
    });
    running.open_file(FILE);
    go(&running, id);
    running.type_text("abc");
    let text = running.text(FILE).unwrap();
    assert!(text.starts_with("abc"), "{text}");
    let has_failed = |running: &Running| matches!(state(running, id), Some(PluginState::Failed(_)));
    assert!(!has_failed(&running), "typed while it loops");
    running.until("the limit ends it", has_failed);
    running.until("the window says so", |running| {
        !running.messages().is_empty()
    });
    let messages = running.messages().join("\n");
    assert!(messages.contains("plugin acme.loop"), "{messages}");
    assert!(messages.contains("past the limit"), "{messages}");
}

/// AR-4: quitting does not wait for the code of a plugin: while its command loops on a thread of the host, the program
/// ends at once, before the limit of the command.
#[test]
fn ar4_quitting_does_not_wait_for_the_code_of_a_plugin() {
    let id = "acme.busy";
    let looping = "import type { Plugin } from \"webcyclone:plugin\";\n\
                   export default { commandHandler: { run(): void { while (true) {} } } } satisfies Plugin;\n";
    let (_profile, running) = started(id, looping, |startup| {
        startup.plugins.limits.command = Duration::from_secs(30);
    });
    go(&running, id);
    running.until("it runs", |running| {
        state(running, id) == Some(PluginState::Running)
    });
    let begun = std::time::Instant::now();
    running.quit();
    assert!(
        begun.elapsed() < Duration::from_secs(10),
        "{:?}",
        begun.elapsed()
    );
    let calls = running.app.plugins.statuses()[0].account.calls;
    assert_eq!(calls, 0, "the command of the plugin still runs");
}

/// PL-13, docs/decisions/0073: a third-party plugin gets the services that act for it — its own store of data — as a
/// built-in one does, not the services of the project, which know no plugin.
#[test]
fn pl13_a_third_party_plugin_keeps_its_own_data() {
    let id = "acme.keeps";
    let keeping = "import { notifications, storage, type Plugin } from \"webcyclone:plugin\";\n\
                   export default { commandHandler: { run(): void {\n  \
                   storage.set(\"global\", \"count\", \"7\");\n  \
                   const value = storage.get(\"global\", \"count\") ?? \"none\";\n  \
                   notifications.show(\"acme.keeps.said\", [{ name: \"what\", value }]);\n\
                   } } } satisfies Plugin;\n";
    let (_profile, running) = started(id, keeping, |_| {});
    go(&running, id);
    running.until("it said", |running| !said(running).is_empty());
    assert_eq!(said(&running), ["Said: 7"]);
}

/// PL-21: Freeze Plugin and Unfreeze Plugin are in Find Action. Frozen, a global plugin runs from its snapshot: an edit of
/// its source changes nothing; unfrozen, the edit runs.
#[test]
fn pl21_a_plugin_frozen_from_find_action_runs_from_its_snapshot() {
    let id = "acme.icy";
    let (profile, running) = started(id, &saying(id, "one"), |_| {});
    let titles = actions(&running);
    for title in ["Freeze Plugin", "Unfreeze Plugin"] {
        assert!(titles.contains(&title.to_owned()), "{titles:?}");
    }
    let is_frozen = |running: &Running| {
        let status = status(running, id).unwrap();
        (status.frozen, status.draft_differs)
    };
    let plugin = vec![Argument::new("plugin", id)];
    running.execute("plugins.freeze", plugin.clone());
    running.until("it is frozen", |running| {
        let told = said(running);
        is_frozen(running) == (true, false)
            && told.iter().any(|text| text.starts_with("Third is frozen"))
    });
    // Nobody watches the disk in these tests: the edit is there, and the plugin is not told.
    let main = profile.plugins().join(id).join("src/main.ts");
    std::fs::write(&main, saying(id, "two")).unwrap();
    go(&running, id);
    running.until("the snapshot answers", |running| {
        has_said(running, "Said: one")
    });
    assert!(!has_said(&running, "Said: two"));

    // The button of the question of the core answers it (docs/decisions/0084).
    let runner = &running.app.runner;
    runner.run_confirmed("plugins.confirm-unfreeze", plugin);
    running.until("it is not frozen", |running| {
        is_frozen(running) == (false, false)
    });
    assert!(!profile.plugins().join(id).join("frozen").exists());
    go(&running, id);
    running.until("the edit runs", |running| has_said(running, "Said: two"));
}

// --- A window that is shown, while its plugin is reloaded and edited (review B, findings 9 and 12) ---

/// The manifest of a plugin with a list; `extra` stands before the window.
fn listing(id: &str, location: &str, is_open_at_start: bool, extra: &str) -> String {
    format!(
        "id = \"{id}\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\nmain = \"src/main.ts\"\n\n\
         [[command]]\nid = \"{id}.toggle\"\ntitle-key = \"toggle\"\n\n{extra}\
         [[tool-window]]\nid = \"{id}.list\"\ntitle-key = \"list\"\nlocation = \"{location}\"\n\
         icon = {{ action = \"find\" }}\ntoggle-command = \"{id}.toggle\"\ncontent = \"list\"\n\
         open-at-start = {is_open_at_start}\n"
    )
}

fn extra(id: &str) -> String {
    format!("[[command]]\nid = \"{id}.extra\"\ntitle-key = \"extra\"\n\n")
}

const LISTING: &str =
    "name = \"Rows\"\ntoggle = \"Toggle Rows\"\nlist = \"Rows\"\nextra = \"Extra\"\n";

fn listing_code(id: &str, row: &str) -> String {
    format!(
        "import {{ toolWindows, type ListItem, type Plugin }} from \"webcyclone:plugin\";\n\
         export default {{\n  commandHandler: {{ run(): void {{ toolWindows.toggle(\"{id}.list\"); }} }},\n  \
         toolWindowHandler: {{ listItems(): ListItem[] {{\n    \
         return [{{ id: \"a\", label: {{ tag: \"data\", val: \"{row}\" }}, matches: [] }}];\n  }} }},\n\
         }} satisfies Plugin;\n"
    )
}

fn has_extra(running: &Running, id: &str) -> bool {
    let command = running.app.registry.find::<Command>(&format!("{id}.extra"));
    command.is_some()
}

/// UI-1, PL-21 (review B, findings 9 and 12): the shown window of a plugin shows what its new version says after Reload,
/// and stays shown when its `plugin.toml` changes: the plugin is registered again with its windows.
#[test]
fn ui1_pl21_the_window_of_a_plugin_follows_a_new_version_and_an_edit_of_its_manifest() {
    let (id, list) = ("acme.rows", "acme.rows.list");
    let profile = Profile::new();
    let manifest = listing(id, "bottom", false, "");
    write(
        &profile.plugins(),
        id,
        &manifest,
        LISTING,
        &listing_code(id, "v1 row"),
    );
    let running = start(&profile);
    registered(&running, &[id]);
    press_button(&running, list);
    until_rows(&running, list, &["v1 row"]);

    let folder = profile.plugins().join(id);
    std::fs::write(folder.join("src/main.ts"), listing_code(id, "v2 row")).unwrap();
    running.wait(running.app.plugins.reload(id)).unwrap();
    until_rows(&running, list, &["v2 row"]);

    let with_extra = listing(id, "bottom", false, &extra(id));
    std::fs::write(folder.join("plugin.toml"), with_extra).unwrap();
    running.wait(running.app.plugins.reload(id)).unwrap();
    running.until("the manifest is read", |running| has_extra(running, id));
    until_rows(&running, list, &["v2 row"]);
}

/// UI-2, PL-3, PL-21 (docs/decisions/0090, review B, finding B-3): a window with `open-at-start` that a person closed stays
/// closed when its plugin is registered again: its `plugin.toml` read again by Reload, the plugin turned off and on, frozen
/// and unfrozen. It opened at its first appearance in the project.
#[test]
fn ui2_pl3_a_window_a_person_closed_stays_closed_when_its_plugin_is_registered_again() {
    let (id, list) = ("acme.win", "acme.win.list");
    let profile = Profile::new();
    let manifest = listing(id, "right", true, "");
    write(
        &profile.plugins(),
        id,
        &manifest,
        LISTING,
        &listing_code(id, "row"),
    );
    let running = start(&profile);
    running.until("it opens at its first appearance", |running| {
        is_open(running, list)
    });
    running.focus_tool_window(list);
    running.execute_by_person(webcyclone_ui::plugin::HIDE_ACTIVE_TOOL_WINDOW, Vec::new());
    assert!(!is_open(&running, list), "the person closed it");

    let with_extra = listing(id, "right", true, &extra(id));
    let file = profile.plugins().join(id).join("plugin.toml");
    std::fs::write(file, with_extra).unwrap();
    running.wait(running.app.plugins.reload(id)).unwrap();
    running.until("the manifest is read", |running| has_extra(running, id));
    running.settle();
    assert!(!is_open(&running, list), "read again: still closed");

    let is_there = |running: &Running| running.app.registry.plugin(id).is_some();
    running
        .wait(running.app.plugins.set_enabled(id, false))
        .unwrap();
    running.until("it is off", |running| !is_there(running));
    running
        .wait(running.app.plugins.set_enabled(id, true))
        .unwrap();
    running.until("it is on", is_there);
    running.settle();
    assert!(!is_open(&running, list), "turned off and on: still closed");

    running.wait(running.app.plugins.freeze(id)).unwrap();
    running.settle();
    running.wait(running.app.plugins.unfreeze(id)).unwrap();
    running.settle();
    assert!(
        !is_open(&running, list),
        "frozen and unfrozen: still closed"
    );
}

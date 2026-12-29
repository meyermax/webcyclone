//! A third-party plugin that fails: its window says what went wrong and whose it is, and starts the plugin anew.

use std::time::Duration;

use webcyclone_plugin_host::lifecycle::PluginState;
use webcyclone_ui::{
    projects::{TRUST_ID, TRUST_QUESTION_ID},
    shell::consents,
    testing,
    tool_windows::{REFUSED_ID, REMEDY_ID, RESTART_ID, TROUBLE_ID, trouble_key},
};

use super::kit::*;

const WEAK: &str = "acme.weak";
const LIST: &str = "acme.weak.list";

fn manifest() -> String {
    format!(
        "id = \"{WEAK}\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\nmain = \"src/main.ts\"\n\n\
         [[command]]\nid = \"acme.weak.toggle\"\ntitle-key = \"toggle\"\n\n\
         [[tool-window]]\nid = \"{LIST}\"\ntitle-key = \"list\"\nlocation = \"right\"\n\
         toggle-command = \"acme.weak.toggle\"\ncontent = \"list\"\nopen-at-start = false\n"
    )
}

const STRINGS: &str = "name = \"Weak\"\ntoggle = \"Toggle the List\"\nlist = \"List\"\n";

/// The code of the plugin: `top` runs when it is loaded, `run` when its command does, `list` gives the rows.
fn main_of(top: &str, run: &str, list: &str) -> String {
    format!(
        "import {{ toolWindows, type ListItem, type Plugin }} from \"webcyclone:plugin\";\n{top}\n\
         export default {{\n  commandHandler: {{ run(): void {{ toolWindows.toggle(\"{LIST}\"); {run} }} }},\n  \
         toolWindowHandler: {{ listItems(): ListItem[] {{ {list} }} }},\n}} satisfies Plugin;\n"
    )
}

const ROW: &str = "return [{ id: \"a\", label: { tag: \"data\", val: \"a row\" }, matches: [] }];";

fn started(main: &str) -> (std::rc::Rc<Profile>, Running) {
    let profile = Profile::new();
    write(&profile.plugins(), WEAK, &manifest(), STRINGS, main);
    let running = start_with(&profile, |startup| {
        startup.plugins.limits.load = Duration::from_secs(3);
        startup.plugins.limits.command = Duration::from_secs(2);
        startup.plugins.limits.answer = Duration::from_secs(2);
    });
    registered(&running, &[WEAK]);
    (profile, running)
}

/// What the page of the window says, without its buttons.
fn page(running: &Running) -> Vec<String> {
    ["alert", "status"]
        .into_iter()
        .flat_map(|role| words(running, LIST, role))
        // The title of the window says whose it is as well.
        .filter(|words| words != "Weak (acme.weak)")
        .collect()
}

fn until_page(running: &Running) {
    running.until("the window says what went wrong", |running| {
        running.shows(&trouble_key(LIST, TROUBLE_ID))
    });
}

/// REL-1, PL-18: the code of the plugin throws when it is loaded. Its button still opens the window, which says what
/// happened, whose plugin it is and where in its files; the person does not read the same in a card. Restart Plugin loads
/// the code again: the same error as long as the file is as it was, the rows once it is mended.
#[test]
fn s7_rel1_a_plugin_that_cannot_be_loaded_says_so_in_its_window_and_is_restarted_from_there() {
    let broken = main_of("throw new Error(\"no engine\");", "", ROW);
    let (profile, running) = started(&broken);
    press_button(&running, LIST);
    assert!(is_open(&running, LIST));
    until_page(&running);
    let said = page(&running);
    assert!(
        said[0].starts_with("Cannot show the content: ") && said[0].contains("no engine"),
        "{said:?}"
    );
    assert_eq!(said[1], "Weak (acme.weak), src/main.ts:2");
    assert!(matches!(
        state(&running, WEAK),
        Some(PluginState::Failed(_))
    ));
    wait(&running, Duration::from_millis(200));
    // The card about a plugin that does not work, and none that its command did not either.
    let messages = running.messages();
    assert_eq!(messages.len(), 1, "{messages:?}");

    let restart = trouble_key(LIST, RESTART_ID);
    assert_eq!(
        name_of(&running, &restart).as_deref(),
        Some("Restart Plugin")
    );
    running.click(&restart);
    until_page(&running);
    assert!(page(&running)[0].contains("no engine"));

    let main = profile.plugins().join(WEAK).join("src/main.ts");
    std::fs::write(main, main_of("", "", ROW)).unwrap();
    running.until("the button", |running| running.shows(&restart));
    running.click(&restart);
    until_rows(&running, LIST, &["a row"]);
    running.until("the card goes", |running| running.messages().is_empty());
}

/// REL-1: the code runs and the content does not come: an error of the plugin. Its window says so instead of the rows it
/// had, and Restart Plugin brings the plugin back with what it starts with.
#[test]
fn s7_rel1_restart_brings_back_a_plugin_that_got_stuck() {
    let (_profile, running) = with_plugin(BOARD);
    press_button(&running, TASKS);
    until_rows_are_there(&running);
    running.execute_by_person("acme.board.break", Vec::new());
    let page = trouble_key(TASKS, TROUBLE_ID);
    running.until("the page", |running| running.shows(&page));
    assert_eq!(
        words(&running, TASKS, "alert"),
        ["Cannot show the content: the board fell off the wall"]
    );
    assert_eq!(state(&running, BOARD), Some(PluginState::Running));
    // The frame after the press, while the plugin is only beginning to start again.
    testing::click(
        &mut running.rt.borrow_mut(),
        &trouble_key(TASKS, RESTART_ID),
    );
    assert!(!running.shows(&page), "it is being restarted");
    assert_eq!(
        words(&running, TASKS, "status"),
        ["Task Board (acme.board)", "Loading…"]
    );
    until_rows_are_there(&running);
}

fn until_rows_are_there(running: &Running) {
    running.until("the tasks", |running| rows(running, TASKS).len() == 5);
}

/// REL-1: an answer that never comes: the limit of the host ends the call, and the window says so.
#[test]
fn s7_rel1_a_window_whose_plugin_does_not_answer() {
    let (_profile, running) = started(&main_of("", "", "for (;;) {}"));
    press_button(&running, LIST);
    until_page(&running);
    assert_eq!(
        page(&running),
        [
            "The plugin did not answer in time",
            "Weak (acme.weak), src/main.ts:5"
        ]
    );
}

/// REL-1: the command of the window fails and its content does not: the window is there with its rows, and a card tells the
/// error, which nothing else says.
#[test]
fn s7_rel1_an_error_that_the_window_does_not_show_is_told() {
    let main = main_of("", "throw new Error(\"no paper\");", ROW);
    let (_profile, running) = started(&main);
    press_button(&running, LIST);
    until_rows(&running, LIST, &["a row"]);
    running.until("the card", |running| !running.messages().is_empty());
    let messages = running.messages();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(
        messages[0].contains("plugin acme.weak") && messages[0].contains("no paper"),
        "{messages:?}"
    );
    assert!(is_open(&running, LIST), "the window stays open");
}

/// UI-1, PL-18: Show Log of the page shows the plugin in the window Plugin.
#[test]
fn s7_pl18_the_log_of_the_plugin_is_a_press_away() {
    let (_profile, running) = started(&main_of("", "", "throw new Error(\"no ink\");"));
    press_button(&running, LIST);
    until_page(&running);
    running.click(&trouble_key(LIST, "log"));
    running.until("the window Plugin", |running| {
        is_open(running, "plugins.details")
    });
    running.until("the plugin is in it", |running| {
        rows(running, "plugins.details")
            .iter()
            .any(|row| row.contains("Weak"))
    });
}

/// SEC-2, PL-18 (docs/decisions/0214): a plugin runs no program in a project that is not trusted. Beside that, in its
/// window and in its list alike, stands the button that asks the person to trust the project; once they do, the window has
/// its content without another press.
#[test]
fn s7_sec2_a_plugin_that_wants_a_program_has_the_question_of_trust_beside() {
    let manifest = format!(
        "{}\n[[process]]\nid = \"acme.weak.p\"\n\n[[command]]\nid = \"acme.weak.choose\"\ntitle-key = \"choose\"\n\n\
         [[pick-list]]\nid = \"acme.weak.choice\"\ntitle-key = \"choose\"\n\n[permissions]\n\
         processes = [\"/usr/bin/true\"]\n",
        manifest()
    );
    let main = format!(
        "import {{ pickLists, processes, toolWindows, type Plugin }} from \"webcyclone:plugin\";\n\
         async function run(): Promise<void> {{\n  \
         await processes.start(\"acme.weak.p\", {{ program: \"/usr/bin/true\", arguments: [], environment: [] }});\n}}\n\
         export default {{\n  commandHandler: {{ run(command: string): void {{\n    \
         if (command === \"acme.weak.choose\") pickLists.show(\"acme.weak.choice\", undefined, {{ tag: \"center\" }});\n    \
         else toolWindows.toggle(\"{LIST}\"); }} }},\n  \
         pickListHandler: {{ async items() {{ await run(); return []; }} }},\n  \
         toolWindowHandler: {{ async listItems() {{ await run(); {ROW} }} }},\n}} satisfies Plugin;\n"
    );
    let profile = Profile::new();
    let strings = format!("{STRINGS}choose = \"Choose\"\n");
    write(&profile.plugins(), WEAK, &manifest, &strings, &main);
    let running = start(&profile);
    registered(&running, &[WEAK]);
    assert!(!running.app.trust.is_trusted());

    running.execute_by_person("acme.weak.choose", Vec::new());
    running.until("the list says what helps", |running| {
        found(running) == [("Trust Project…".to_owned(), None)]
    });
    choose(&running, 0);
    running.until("the question of trust", |running| {
        running.shows(TRUST_QUESTION_ID)
    });
    running.press("escape");
    assert!(!running.shows(TRUST_QUESTION_ID) && !running.app.trust.is_trusted());

    press_button(&running, LIST);
    until_page(&running);
    let helps = trouble_key(LIST, REMEDY_ID);
    assert_eq!(name_of(&running, &helps).as_deref(), Some("Trust Project…"));
    running.click(&helps);
    running.until("the question of trust", |running| {
        running.shows(TRUST_QUESTION_ID)
    });
    running.click(TRUST_ID);
    until_rows(&running, LIST, &["a row"]);
}

/// PL-14, UI-142: a window that fails because the person did not allow a program has one button of the question about it:
/// the one of the bar, and on the page itself once the bar is closed.
#[test]
fn s7_pl14_the_question_of_the_permissions_has_one_button() {
    let manifest = format!(
        "{}\n[[process]]\nid = \"acme.weak.p\"\n\n[permissions]\nprocesses = [\"/usr/bin/true\"]\n",
        manifest()
    );
    let main = format!(
        "import {{ processes, toolWindows, type Plugin }} from \"webcyclone:plugin\";\n\
         export default {{\n  commandHandler: {{ run: () => toolWindows.toggle(\"{LIST}\") }},\n  \
         toolWindowHandler: {{ async listItems() {{\n    \
         await processes.start(\"acme.weak.p\", {{ program: \"/usr/bin/true\", arguments: [], environment: [] }});\n    \
         {ROW} }} }},\n}} satisfies Plugin;\n"
    );
    let profile = Profile::new();
    write(&profile.plugins(), WEAK, &manifest, STRINGS, &main);
    let running = start(&profile);
    running.app.trust.set(true);
    registered(&running, &[WEAK]);
    let nothing = webcyclone_core::api::manifest::Permissions::default();
    assert!(running.app.registry.set_granted(WEAK, nothing));
    press_button(&running, LIST);
    until_page(&running);
    let (bar, helps) = (trouble_key(LIST, REFUSED_ID), trouble_key(LIST, REMEDY_ID));
    assert!(running.shows(&bar) && !running.shows(&helps));
    running.click(&trouble_key(LIST, "refused-close"));
    assert!(!running.shows(&bar));
    assert_eq!(
        name_of(&running, &helps).as_deref(),
        Some("Review Permissions…")
    );
    running.click(&helps);
    running.until("the question", |running| {
        running.shows(consents::CONSENT_KEY)
    });
}

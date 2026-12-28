//! A third-party plugin that fails: its window says what went wrong and whose it is, and starts the plugin anew.

use std::time::Duration;

use webcyclone_plugin_host::lifecycle::PluginState;
use webcyclone_ui::tool_windows::{RESTART_ID, TROUBLE_ID, trouble_key};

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
    running.click(&trouble_key(TASKS, RESTART_ID));
    assert!(!running.shows(&page), "it is being restarted");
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

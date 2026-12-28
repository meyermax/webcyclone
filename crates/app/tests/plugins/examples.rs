//! QA-2: the examples of the SDK in the program (docs/decisions/0082). The folders of `plugins/examples`, as they are in the
//! repository, are the global plugins of a profile, and each one's scenario runs with the keys and the commands of a
//! person, as a draft and frozen with Freeze Plugin. Then the permissions and the trust: an example that asks waits for a
//! person, a call without its permission is an error with a code that the example tells, an example of a project that is
//! not trusted runs no line; and a plugin that loops is stopped by its limits while the editor takes the keys. The tests of
//! `main` with their names (`crates/app/tests/application/examples.rs`, commit a95c65d3).

use std::{path::Path, rc::Rc, time::Duration};

use webcyclone_core::api::commands::Argument;
use webcyclone_plugin_host::lifecycle::PluginState;
use webcyclone_ui::{editor::plugin_marks::icon_key, plugin, tool_windows::row_key};

use super::kit::*;
use crate::agents::support::FILE;

const HELLO: &str = "acme.hello";
const TODO: &str = "acme.todo";
const NO_CONSOLE: &str = "acme.no-console";
const ENDLESS: &str = "acme.endless";
const LIST: &str = "acme.todo.list";

/// The program with the plugins of the profile, registered; a loop ends soon.
fn started(profile: &Rc<Profile>, ids: &[&str]) -> Running {
    let running = start_with(profile, |startup| {
        startup.plugins.limits.command = Duration::from_secs(2);
    });
    registered(&running, ids);
    running
}

/// Freezes a plugin as the window Plugins does (`ProjectPlugins::freeze`, docs/decisions/0081).
fn freeze(running: &Running, id: &str) {
    running.wait(running.app.plugins.freeze(id)).unwrap();
    running.until("it is frozen", |running| {
        status(running, id).unwrap().frozen
    });
}

fn unfreeze(running: &Running, id: &str) {
    running.wait(running.app.plugins.unfreeze(id)).unwrap();
    running.until("it is not frozen", |running| {
        !status(running, id).unwrap().frozen
    });
}

// --- Example 1: a command ---

/// The name of the setting of `acme.hello` is in the settings of the person.
fn hello_profile() -> Rc<Profile> {
    let profile = Profile::new();
    install(&profile.plugins(), HELLO);
    std::fs::write(profile.settings(), "[acme.hello]\nname = \"Ada\"\n").unwrap();
    profile
}

/// PL-5, PL-13: Say Hello by its keys twice and from Find Action: the notification greets the name of the setting and
/// counts the greetings, and the count is in the store of the plugin on the disk.
fn greet_three_times(running: &Running, profile: &Profile) {
    let greeted = |running: &Running, number: usize| {
        let text = format!("Hello, Ada! Greeting number {number}.");
        running.until(&text, |running| has_said(running, &text));
    };
    press(running, "ctrl-alt-g");
    greeted(running, 1);
    press(running, "ctrl-alt-g");
    greeted(running, 2);
    run_from_find_action(running, "Say Hello");
    greeted(running, 3);
    let store = profile
        .paths()
        .plugin_data()
        .join(HELLO)
        .join("global.toml");
    running.until("the count is on the disk", |_| {
        std::fs::read_to_string(&store).is_ok_and(|text| text.contains("greetings = \"3\""))
    });
}

/// PL-3, PL-5, PL-13, QA-2: the command example as a draft: Say Hello is in Find Action with its keys before a line runs.
#[test]
fn pl3_pl5_pl13_qa2_the_command_example_as_a_draft_greets_by_its_keys_and_counts() {
    let profile = hello_profile();
    let running = started(&profile, &[HELLO]);
    assert!(actions(&running).contains(&"Say Hello".to_owned()));
    assert_eq!(
        running.shortcut("acme.hello.greet").to_string(),
        "ctrl-alt-g"
    );
    assert_eq!(state(&running, HELLO), Some(PluginState::Registered));
    greet_three_times(&running, &profile);
    assert_eq!(state(&running, HELLO), Some(PluginState::Running));
}

/// PL-21, PL-5, PL-13, QA-2: frozen it runs the same scenario from its snapshot; an edit of its source changes nothing;
/// Unfreeze Plugin gives the draft back with the edit.
#[test]
fn pl21_qa2_the_command_example_frozen_greets_the_same_and_keeps_to_its_snapshot() {
    let profile = hello_profile();
    let running = started(&profile, &[HELLO]);
    freeze(&running, HELLO);
    greet_three_times(&running, &profile);

    let main = profile.plugins().join(HELLO).join("src/main.ts");
    let text = std::fs::read_to_string(&main).unwrap();
    let louder = text.replace("value: name() }", "value: name().toUpperCase() }");
    assert_ne!(louder, text, "the test follows the code of the example");
    std::fs::write(&main, louder).unwrap();
    press(&running, "ctrl-alt-g");
    running.until("the snapshot greets", |running| {
        has_said(running, "Hello, Ada! Greeting number 4.")
    });
    unfreeze(&running, HELLO);
    press(&running, "ctrl-alt-g");
    running.until("the draft greets", |running| {
        has_said(running, "Hello, ADA! Greeting number 5.")
    });
}

// --- Example 2: a tool window with a list ---

const MARKED: &str = "// TODO: say why\nexport const a = 1; // FIXME: one too few\n";

fn todo_profile() -> Rc<Profile> {
    let profile = Profile::new();
    install(&profile.plugins(), TODO);
    std::fs::write(profile.project().join("src/marked.ts"), MARKED).unwrap();
    // Text that is not code: no marks are looked for there.
    std::fs::write(profile.project().join("src/notes.txt"), "TODO: not code\n").unwrap();
    profile
}

/// PL-6, PL-9, PL-10: the button shows the marks of the files of code and their count; a double click on a row opens its
/// file at the mark; an edit that is not saved and a file written on the disk change the list; Search Everywhere finds a
/// mark.
fn list_the_marks(running: &Running) {
    press_button(running, LIST);
    until_rows(running, LIST, &["TODO: say why", "FIXME: one too few"]);
    let counted = |running: &Running, count: usize| {
        let text = format!("TODO: {count}");
        running.until(&text, |running| status_items(running).contains(&text));
    };
    counted(running, 2);

    let row = row_key(LIST, "1:src/marked.ts");
    running.click(&row);
    running.click(&row);
    let at = MARKED.find("FIXME").unwrap();
    running.until("the file opened at the mark", |running| {
        let rt = running.rt.borrow();
        let front = rt.state.editor.front();
        front.is_some_and(|tab| {
            let selected = (tab.edit.anchor, tab.edit.focus);
            tab.name == "src/marked.ts"
                && (selected == (at, at + "FIXME".len()) || selected == (at + "FIXME".len(), at))
        })
    });

    // An edit of the document, before it is saved.
    running.select(0..0);
    running.type_text("// TODO: typed\n");
    until_rows(
        running,
        LIST,
        &["TODO: typed", "TODO: say why", "FIXME: one too few"],
    );
    // A file another program writes: the watcher of the project tells the plugin.
    running.write("src/written.ts", "// FIXME: from the disk\n");
    running.until("the written mark", |running| {
        rows(running, LIST).contains(&"FIXME: from the disk".to_owned())
    });
    counted(running, 4);

    running.execute_by_person(plugin::GO_TO_SYMBOL, Vec::new());
    running.type_text("from the disk");
    running.until("Search Everywhere finds it", |running| {
        found(running)
            .iter()
            .any(|(label, _)| label == "FIXME: from the disk")
    });
    press(running, "escape");
}

/// PL-3, PL-6, PL-9, PL-10, QA-2: the list example as a draft: its commands and its item of the status bar are there
/// before a line runs.
#[test]
fn pl3_pl6_pl9_pl10_qa2_the_list_example_as_a_draft_lists_opens_and_follows() {
    let running = started(&todo_profile(), &[TODO]);
    assert!(actions(&running).contains(&"Refresh TODO".to_owned()));
    assert!(status_items(&running).contains(&"TODO".to_owned()));
    list_the_marks(&running);
}

/// PL-21, PL-9, QA-2: the same frozen; Unfreeze Plugin gives the draft back.
#[test]
fn pl21_qa2_the_list_example_frozen_lists_opens_and_follows() {
    let running = started(&todo_profile(), &[TODO]);
    freeze(&running, TODO);
    list_the_marks(&running);
    unfreeze(&running, TODO);
    running.execute("acme.todo.refresh", Vec::new());
    running.until("the draft answers", |running| {
        state(running, TODO) == Some(PluginState::Running) && rows(running, LIST).len() == 4
    });
}

// --- Example 3: a diagnostic with a quick fix ---

const LOGGED: &str = "export function f(): void {\n  console.log(\"f\");\n}\n";
const FIXED: &str = "export function f(): void {\n}\n";

fn no_console_profile() -> Rc<Profile> {
    let profile = Profile::new();
    install(&profile.plugins(), NO_CONSOLE);
    std::fs::write(profile.project().join(FILE), LOGGED).unwrap();
    profile
}

/// The lines the editor underlines in the document in front.
fn underlined(running: &Running) -> Vec<u32> {
    let rt = running.rt.borrow();
    let found = rt.state.editor.language.problems.found();
    let mut lines: Vec<u32> = found.iter().map(|(it, _)| it.range.start.line).collect();
    lines.sort_unstable();
    lines
}

fn until_underlined(running: &Running, lines: &[u32]) {
    running.until(&format!("the lines {lines:?}"), |running| {
        underlined(running) == lines
    });
}

/// Alt+Enter on the call offers its removal first, Enter takes it.
fn take_the_fix(running: &Running) {
    let at = LOGGED.find("console").unwrap();
    running.select(at..at);
    press(running, "alt-enter");
    running.until("the fix is offered", |running| {
        let rt = running.rt.borrow();
        let pick = rt.state.editor.language.tools.pick();
        let first = pick.and_then(|pick| pick.rows.first());
        first.is_some_and(|(title, _)| title == "Remove console.log")
    });
    press(running, "enter");
}

fn text_is(running: &Running, text: &str) -> bool {
    running.text(FILE).as_deref() == Some(text)
}

/// PL-7, PL-8: the file with a call of `console.log` opens: a warning on it; its quick fix removes the line, one undo
/// brings it back.
fn fix_the_call(running: &Running) {
    running.open_file(FILE);
    until_underlined(running, &[1]);
    // The icon on the margin says what a press does, and does it.
    let icon = icon_key(1);
    running.until("the icon", |running| running.shows(&icon));
    assert_eq!(
        name_of(running, &icon).as_deref(),
        Some("console.log is left in the code: click to remove its line — No console.log")
    );
    running.click(&icon);
    running.until("the press removes it", |running| text_is(running, FIXED));
    running.until("the icon goes", |running| !running.shows(&icon));
    running.execute_by_person("editor.undo", Vec::new());
    until_underlined(running, &[1]);

    take_the_fix(running);
    running.until("the line is removed", |running| text_is(running, FIXED));
    until_underlined(running, &[]);
    running.execute_by_person("editor.undo", Vec::new());
    assert!(text_is(running, LOGGED), "one step of undo");
    until_underlined(running, &[1]);
}

/// PL-3, PL-7, PL-8, QA-2: the diagnostics example as a draft, asleep until a document of its languages opens.
#[test]
fn pl3_pl7_pl8_qa2_the_diagnostics_example_as_a_draft_marks_fixes_and_undoes() {
    fix_the_call(&started(&no_console_profile(), &[NO_CONSOLE]));
}

/// PL-21, PL-7, PL-8, QA-2: the same frozen.
#[test]
fn pl21_qa2_the_diagnostics_example_frozen_marks_fixes_and_undoes() {
    let running = started(&no_console_profile(), &[NO_CONSOLE]);
    freeze(&running, NO_CONSOLE);
    fix_the_call(&running);
    assert!(status(&running, NO_CONSOLE).unwrap().frozen);
}

/// ED-5, PL-7, PL-21 (review B): the quick fix in a document with edits of the person that are not saved, after the plugin
/// was reloaded in the middle: the removal joins the edits, the file on the disk is as it was, and one undo takes back
/// only the removal.
#[test]
fn ed5_pl7_pl21_a_quick_fix_keeps_the_unsaved_edits_of_the_person() {
    let profile = no_console_profile();
    std::fs::write(profile.settings(), "[editor]\nautosave = false\n").unwrap();
    let running = started(&profile, &[NO_CONSOLE]);
    running.open_file(FILE);
    until_underlined(&running, &[1]);
    running.select(LOGGED.len()..LOGGED.len());
    running.type_text("// mine\n");
    let typed = format!("{LOGGED}// mine\n");
    assert!(text_is(&running, &typed));
    running
        .wait(running.app.plugins.reload(NO_CONSOLE))
        .unwrap();
    until_underlined(&running, &[1]);
    take_the_fix(&running);
    let fixed = format!("{FIXED}// mine\n");
    running.until("the line is removed", |running| text_is(running, &fixed));
    let documents = running.documents().into_iter();
    let mut own = documents.filter(|(name, ..)| name == FILE);
    assert!(own.next().is_some_and(|(_, _, is_modified, _)| is_modified));
    let on_disk = std::fs::read_to_string(running.project().join(FILE)).unwrap();
    assert_eq!(on_disk, LOGGED);
    running.execute_by_person("editor.undo", Vec::new());
    assert!(text_is(&running, &typed), "only the removal is taken back");
}

/// PL-7, QA-2 (review C): the example publishes every version it follows, also after an edit that changes no call in its
/// lines: a call stays underlined after a space typed on another line, and moves with a line typed above it.
#[test]
fn pl7_qa2_the_diagnostics_example_underlines_a_call_after_every_edit() {
    let profile = no_console_profile();
    let text = "let a = 1;\nconsole.log(\"x\");\nlet b = 2;\n";
    std::fs::write(profile.project().join("src/small.ts"), text).unwrap();
    let running = started(&profile, &[NO_CONSOLE]);
    running.open_file("src/small.ts");
    until_underlined(&running, &[1]);
    running.select(10..10);
    running.type_text(" ");
    until_underlined(&running, &[1]);
    running.select(0..0);
    running.type_text("// above\n");
    until_underlined(&running, &[2]);
}

// --- Permissions and trust ---

/// PL-15, QA-2: with what a person answers, the example that asks for nothing loads, the ones that ask for the files wait:
/// not registered, no line run, the window asks with a notification.
#[test]
fn pl15_qa2_the_examples_that_ask_for_permissions_wait_for_a_person() {
    let profile = Profile::new();
    for id in [HELLO, TODO, NO_CONSOLE] {
        install(&profile.plugins(), id);
    }
    let running = start_with(&profile, |startup| startup.plugins.decision = None);
    running.until("the answer is asked for", |running| {
        state(running, HELLO) == Some(PluginState::Registered)
            && state(running, TODO) == Some(PluginState::WaitsForPermissions)
            && state(running, NO_CONSOLE) == Some(PluginState::WaitsForPermissions)
    });
    for id in [TODO, NO_CONSOLE] {
        assert!(running.app.registry.plugin(id).is_none());
    }
    let titles = actions(&running);
    assert!(titles.contains(&"Say Hello".to_owned()), "{titles:?}");
    assert!(!titles.contains(&"Refresh TODO".to_owned()), "{titles:?}");
    running.until("the question", |running| {
        let mut texts = said(running).into_iter();
        texts.any(|text| text.contains("TODO") && text.contains("No console.log"))
    });
}

/// PL-14, QA-2: the list example without its `[permissions]` loads, and its calls that read the files end with
/// `permissions.not-granted`: the example tells it with its notification, the code in it.
#[test]
fn pl14_qa2_a_call_of_an_example_without_its_permission_is_an_error_with_a_code() {
    let profile = todo_profile();
    let manifest = profile.plugins().join(TODO).join("plugin.toml");
    let text = std::fs::read_to_string(&manifest).unwrap();
    let (before, rest) = text.split_once("[permissions]").expect("it asks");
    let (_, after) = rest.split_once("[[command]]").expect("commands after it");
    std::fs::write(&manifest, format!("{before}[[command]]{after}")).unwrap();
    let running = start_with(&profile, |startup| startup.plugins.decision = None);
    registered(&running, &[TODO]);
    press_button(&running, LIST);
    running.until("the error is told", |running| {
        said(running).iter().any(|text| {
            text.starts_with("TODO could not read all the files of the project")
                && text.contains("(permissions.not-granted)")
        })
    });
    assert_eq!(rows(&running, LIST), [""; 0], "nothing is read");
}

/// PL-20, SEC-2, QA-2: the command example among the plugins of a project that is not trusted runs no line: it is not
/// registered, its keys do nothing.
#[test]
fn pl20_sec2_qa2_an_example_of_an_untrusted_project_runs_no_line() {
    let profile = Profile::new();
    install(&profile.project().join(".webcyclone/plugins"), HELLO);
    let running = start(&profile);
    let is_kept_out =
        |running: &Running| state(running, HELLO) == Some(PluginState::UntrustedProject);
    running.until("it is found", is_kept_out);
    press(&running, "ctrl-alt-g");
    wait(&running, Duration::from_millis(200));
    assert!(running.app.registry.plugin(HELLO).is_none());
    assert!(!actions(&running).contains(&"Say Hello".to_owned()));
    assert_eq!(said(&running), [""; 0]);
    assert!(is_kept_out(&running));
}

// --- Limits ---

/// PL-16, AR-4: while a command of a plugin loops, the editor takes what is typed — the text is there before the limit of
/// the call ends the loop; the limit ends it with an error the window shows; the next call of the plugin answers.
#[test]
fn pl16_ar4_a_plugin_that_loops_is_stopped_by_its_limit_while_the_editor_takes_the_keys() {
    let profile = Profile::new();
    install(&profile.plugins(), ENDLESS);
    let running = started(&profile, &[ENDLESS]);
    running.open_file(FILE);
    running.execute("acme.endless.spin", Vec::<Argument>::new());
    running.until("it spins", |running| {
        let log = running.app.plugins.console(ENDLESS, 1000);
        log.is_some_and(|log| log.iter().any(|line| line.text == "spin 1"))
    });
    running.type_text("abc");
    assert!(running.text(FILE).unwrap().starts_with("abc"));
    let account = status(&running, ENDLESS).unwrap().account;
    assert_eq!(
        account.errors, 0,
        "typed while the command loops: {account:?}"
    );
    assert_eq!(running.messages(), [""; 0]);
    running.until("the limit ends it", |running| {
        !running.messages().is_empty()
    });
    let messages = running.messages().join("\n");
    assert!(messages.contains(ENDLESS), "{messages}");
    running.execute("acme.endless.answer", Vec::<Argument>::new());
    running.until("the next call answers", |running| {
        has_said(running, "Answered after 1 spins")
    });
}

/// PL-16, AR-4 (review B, finding 11): the listener of every change of a document loops at each edit, and the editor takes
/// the keys: what is typed is there while the events of the plugin end by their limit.
#[test]
fn pl16_ar4_the_editor_takes_the_keys_while_the_listener_of_every_edit_loops() {
    let profile = Profile::new();
    install(&profile.plugins(), ENDLESS);
    let running = started(&profile, &[ENDLESS]);
    running.open_file(FILE);
    // The first edit wakes it; the next ones loop.
    running.type_text("x");
    running.until("an edit wakes it", |running| {
        state(running, ENDLESS) == Some(PluginState::Running)
    });
    running.type_text("abcdef");
    assert!(running.text(FILE).unwrap().starts_with("xabcdef"));
    running.until("the limit ends its events", |running| {
        status(running, ENDLESS).unwrap().account.errors > 0
    });
    let account = status(&running, ENDLESS).unwrap().account;
    let last = account.last_error.expect("the error of the last event");
    assert_eq!(last.code, "call.timeout", "{last}");
}

/// PL-16, QA-2, AR-4 (review B, finding 10): the examples follow typing in a file of 6000 lines within the limit of an
/// event: an edit looks at the lines it touched, so none of their events ends by the limit, and what they show is right
/// after the edits.
#[test]
fn pl16_qa2_ar4_the_examples_follow_typing_in_a_long_file_within_the_limit() {
    const LONG: &str = "src/long.ts";
    let profile = Profile::new();
    install(&profile.plugins(), TODO);
    install(&profile.plugins(), NO_CONSOLE);
    let lines = (0..6000).map(|line| match line {
        100 => "// TODO: the first mark\n".to_owned(),
        5000 => "console.log(\"late\");\n".to_owned(),
        _ => format!("export const value{line} = {line} + 1; // a line of the file\n"),
    });
    let text: String = lines.collect();
    std::fs::write(profile.project().join(LONG), &text).unwrap();
    // The 50 ms of an event are for a machine that is not busy and a build that is not for debugging.
    let running = start_with(&profile, |startup| {
        startup.plugins.limits.event = Duration::from_millis(300);
    });
    registered(&running, &[TODO, NO_CONSOLE]);
    running.open_file(LONG);
    let calls = |running: &Running| {
        let published = running.app.services.diagnostics.of(LONG).into_iter();
        let found = published.flat_map(|published| published.diagnostics.to_vec());
        let mut lines: Vec<u32> = found.map(|it| it.range.start.line).collect();
        lines.sort_unstable();
        lines
    };
    let counted = |running: &Running, text: &str| status_items(running).contains(&text.to_owned());
    running.until("the call is marked", |running| calls(running) == [5000]);
    running.until("the mark is counted", |running| counted(running, "TODO: 1"));

    // In the middle: a mark and a call on new lines, then more typing on a line.
    let middle = text.find("export const value3000").unwrap();
    running.select(middle..middle);
    running.type_text("// TODO: typed in the middle\nconsole.log(1);\n");
    running.type_text("const typed = 1; ");
    running.until("the typed mark is counted", |running| {
        counted(running, "TODO: 2")
    });
    running.until("the calls are where they are now", |running| {
        calls(running) == [3001, 5002]
    });
    for id in [TODO, NO_CONSOLE] {
        let account = status(&running, id).unwrap().account;
        let last = account.last_error.map(|error| error.code);
        assert_eq!((account.errors, last), (0, None), "{id}");
    }
}

/// The folder of the examples is the one of the repository: a copy of its own would grow old.
#[test]
fn qa2_the_examples_are_the_ones_of_the_sdk() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/examples");
    for id in [HELLO, TODO, NO_CONSOLE] {
        assert!(examples.join(id).join("plugin.toml").is_file(), "{id}");
    }
}

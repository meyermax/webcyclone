//! QA-2: the examples of the SDK in the application (docs/decisions/0082). The folders of `plugins/examples`, as they
//! are in the repository, are copied into the folder of the global plugins of the configuration of a test — the files
//! of `Profile`, what `WEBCYCLONE_CONFIG_DIR` gives a run — and each one's scenario runs with the keys and the
//! commands of a user, as a draft and frozen with Freeze Plugin. Then the permissions and the trust: an example that
//! asks waits for a person, a call without its permission is an error with a code that the example tells, an example
//! of a project that is not trusted runs no line; and a plugin of the tests that loops is stopped by its limits while
//! the editor takes the keys.
//!
//! These tests do not watch the disk: edits of the source with the watcher are `crates/plugin_host/tests/examples`.
//! The code of the plugins runs on the threads of the host of plugins, so the tests let the executor wait for them
//! (`allow_parking`) and look again until it is done.

use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use gpui_kit::{
    Role, TestAppContext,
    component::input::Undo,
    test::{ClickOptions, ElementSnapshot, TestWindowExt as _},
};
use webcyclone_core::api::menus::Menu;
use webcyclone_editor::{PluginDecorations, SHOW_INTENTIONS};
use webcyclone_plugin_host::lifecycle::{GrantAsked, LoadDecision, PluginState, PluginStatus};
use webcyclone_ui::tool_window_element_id;

use crate::support::{FILE, Profile, Running};

const HELLO: &str = "acme.hello";
const TODO: &str = "acme.todo";
const NO_CONSOLE: &str = "acme.no-console";
const LIST: &str = "acme.todo.list";

/// The folder of the examples in the repository.
fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/examples")
}

/// Copies a folder as a user who installs a plugin does.
fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_folder(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// Copies the example `id` into a folder of plugins.
fn install(plugins: &Path, id: &str) {
    copy_folder(&examples().join(id), &plugins.join(id));
}

/// The engine and the converter compiled once for the tests of a run.
fn cache() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("plugin-lifecycle-cache")
}

/// The application of the profile; what the plugins ask for is given, unless `decision` is the product's (`None`):
/// a person answers.
fn start(
    profile: &Rc<Profile>,
    decision: Option<Arc<dyn LoadDecision>>,
    cx: &TestAppContext,
) -> Running {
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    startup.plugins.decision = decision;
    startup.plugins.limits.command = Duration::from_secs(2);
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    running
}

fn granting() -> Option<Arc<dyn LoadDecision>> {
    Some(Arc::new(GrantAsked))
}

fn status_of(running: &Running, id: &str) -> Option<PluginStatus> {
    let mut statuses = running.app.plugins.statuses().into_iter();
    statuses.rfind(|status| status.id == id)
}

fn state_of(running: &Running, id: &str) -> Option<PluginState> {
    status_of(running, id).map(|status| status.state)
}

fn notifications_of(running: &Running) -> Vec<String> {
    let shown = running.app.services.notifications.history("en").into_iter();
    shown.map(|shown| shown.text).collect()
}

/// What the display does first: the callbacks of the frame. Before it nothing of a plugin runs (PL-3).
fn first_frame(running: &Running) {
    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
}

/// Settles until `done`, with the threads of the host working meanwhile.
fn settle_until(running: &Running, what: &str, done: impl Fn(&Running) -> bool) {
    for _ in 0..3000 {
        if done(running) {
            return;
        }
        running.settle();
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!(
        "not {what} in time: {:#?}\nnotifications {:?}\nmessages {:?}",
        running.app.plugins.statuses(),
        notifications_of(running),
        running.messages()
    );
}

/// Waits until the plugins are registered: their contributions are in the window, none of their code ran.
fn registered(running: &Running, ids: &[&str]) {
    settle_until(running, "registered", |running| {
        ids.iter()
            .all(|id| state_of(running, id) == Some(PluginState::Registered))
    });
}

/// Freezes a plugin as the window Plugins does, with its id (`ProjectPlugins::freeze`, docs/decisions/0081): the
/// command is the built-in plugin's, which a build may leave out.
fn freeze(running: &Running, id: &str) {
    let freezing = running.app.plugins.freeze(id);
    running.cx.borrow().executor().spawn(freezing).detach();
    settle_until(running, "frozen", |running| {
        status_of(running, id).is_some_and(|status| status.frozen)
    });
}

/// Unfreezes a plugin as the button of the question does.
fn unfreeze(running: &Running, id: &str) {
    let unfreezing = running.app.plugins.unfreeze(id);
    running.cx.borrow().executor().spawn(unfreezing).detach();
    settle_until(running, "unfrozen", |running| {
        status_of(running, id).is_some_and(|status| !status.frozen)
    });
}

/// The titles of Find Action.
fn actions(running: &Running) -> Vec<String> {
    let catalog = running.app.runner.catalog();
    let actions = catalog.actions(&running.context(), "en");
    actions.into_iter().map(|action| action.title).collect()
}

/// The texts of the items of the status bar.
fn status_items(running: &Running) -> Vec<String> {
    let items = running.app.services.status_items.items("en").into_iter();
    items.map(|item| item.text).collect()
}

// --- Example 1: a command ---

/// The name of the setting of `acme.hello`, in the settings of the user.
fn hello_profile() -> Rc<Profile> {
    let profile = Profile::new();
    install(&profile.plugins(), HELLO);
    std::fs::write(profile.settings(), "[acme.hello]\nname = \"Ada\"\n").unwrap();
    profile
}

/// PL-3, PL-5: what `plugin.toml` of the command example names is in the window, before a line of its code runs
/// too: Say Hello in Find Action with its keys, in the menu of the editor.
fn hello_is_seen(running: &Running) {
    assert!(
        actions(running).contains(&"Say Hello".to_owned()),
        "{:?}",
        actions(running)
    );
    let keys = running.shortcut("acme.hello.greet").to_string();
    assert_eq!(keys, "ctrl-alt-h");
    let catalog = running.app.runner.catalog();
    let menu = catalog.menu(&Menu::Editor, &running.context(), "en");
    assert!(
        menu.iter().any(|item| item.title == "Say Hello"),
        "{menu:?}"
    );
}

/// PL-5, PL-13: Say Hello by its keys twice and from Find Action: the notification greets the name of the setting and
/// counts the greetings, and the count is in the store of the plugin on the disk.
fn greet_three_times(running: &Running, profile: &Profile) {
    running.press("ctrl-alt-h");
    let said = |text: &'static str| {
        move |running: &Running| notifications_of(running).iter().any(|said| said == text)
    };
    settle_until(
        running,
        "greeted once",
        said("Hello, Ada! Greeting number 1."),
    );
    running.press("ctrl-alt-h");
    settle_until(
        running,
        "greeted twice",
        said("Hello, Ada! Greeting number 2."),
    );
    running.run_from_palette("Say Hello");
    settle_until(
        running,
        "greeted from Find Action",
        said("Hello, Ada! Greeting number 3."),
    );
    // The store writes its changes together, a moment later.
    running
        .cx
        .borrow()
        .executor()
        .advance_clock(Duration::from_secs(1));
    let store = profile
        .recent_file()
        .with_file_name("plugin-data")
        .join(HELLO)
        .join("global.toml");
    settle_until(running, "the count on the disk", |_| {
        std::fs::read_to_string(&store).is_ok_and(|text| text.contains("greetings = \"3\""))
    });
}

/// PL-3, PL-5, PL-13, QA-2: the command example as a draft.
#[gpui_kit::test]
fn pl3_pl5_pl13_qa2_the_command_example_as_a_draft_greets_by_its_keys_and_counts(
    cx: &mut TestAppContext,
) {
    let profile = hello_profile();
    let running = start(&profile, granting(), cx);
    registered(&running, &[HELLO]);
    hello_is_seen(&running);
    first_frame(&running);
    assert_eq!(
        state_of(&running, HELLO),
        Some(PluginState::Registered),
        "no line ran"
    );
    greet_three_times(&running, &profile);
    assert_eq!(state_of(&running, HELLO), Some(PluginState::Running));
}

/// PL-21, PL-5, PL-13, QA-2: the command example frozen with Freeze Plugin runs the same scenario from its snapshot;
/// an edit of its source changes nothing; Unfreeze Plugin gives the draft back with the edit.
#[gpui_kit::test]
fn pl21_qa2_the_command_example_frozen_greets_the_same_and_keeps_to_its_snapshot(
    cx: &mut TestAppContext,
) {
    let profile = hello_profile();
    let running = start(&profile, granting(), cx);
    registered(&running, &[HELLO]);
    first_frame(&running);
    freeze(&running, HELLO);
    hello_is_seen(&running);
    greet_three_times(&running, &profile);
    assert!(status_of(&running, HELLO).unwrap().frozen);

    let main = profile.plugins().join(HELLO).join("src/main.ts");
    let text = std::fs::read_to_string(&main).unwrap();
    let louder = "{ name: \"name\", value: name().toUpperCase() },";
    std::fs::write(
        &main,
        text.replace("{ name: \"name\", value: name() },", louder),
    )
    .unwrap();
    running.press("ctrl-alt-h");
    let said = |text: &'static str| {
        move |running: &Running| notifications_of(running).iter().any(|said| said == text)
    };
    settle_until(
        &running,
        "greeted from the snapshot",
        said("Hello, Ada! Greeting number 4."),
    );

    unfreeze(&running, HELLO);
    running.press("ctrl-alt-h");
    settle_until(
        &running,
        "greeted by the draft",
        said("Hello, ADA! Greeting number 5."),
    );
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

/// The rows of the list, when its window is shown.
fn list_items(running: &Running) -> Vec<ElementSnapshot> {
    let id = tool_window_element_id(LIST);
    running.update(|window, _| {
        let shown = window
            .try_find(id.clone())
            .is_some_and(|panel| panel.visible());
        match shown {
            true => window.within(id).find_all_by_role(Role::ListItem),
            false => Vec::new(),
        }
    })
}

/// The labels of the rows of the list.
fn todo_rows(running: &Running) -> Vec<String> {
    let items = list_items(running).into_iter();
    items
        .map(|item| item.label().unwrap_or_default().to_owned())
        .collect()
}

/// Double-clicks the row of the list that says `label`.
fn double_click_row(running: &Running, label: &str) {
    let items = list_items(running).into_iter();
    let mut found = items.filter(|item| item.label() == Some(label));
    let at = found.next().expect(label).bounds().center();
    running.update(|window, cx| {
        let id = tool_window_element_id(LIST);
        let offset = at - window.find(id.clone()).bounds().origin;
        let options = ClickOptions::new().with_offset(offset).with_count(2);
        window.click_with_options(id, options, cx);
    });
    running.settle();
}

/// PL-3, PL-9: the window, its commands and its item of the status bar with the text of the manifest are in the window,
/// before a line of the code runs too.
fn todo_is_seen(running: &Running) {
    let titles = actions(running);
    assert!(titles.contains(&"TODO".to_owned()), "{titles:?}");
    assert!(titles.contains(&"Refresh TODO".to_owned()), "{titles:?}");
    assert!(
        status_items(running).contains(&"TODO".to_owned()),
        "{:?}",
        status_items(running)
    );
}

/// PL-6, PL-9, PL-10: TODO from Find Action shows the marks of the files of code and their count; Enter on a row
/// opens its file at the mark; an edit that is not saved and a file written on the disk change the list; the button
/// of the window and Search Everywhere work.
fn list_the_marks(running: &Running) {
    running.run_from_palette("TODO");
    settle_until(running, "the marks listed", |running| {
        todo_rows(running).len() == 2
    });
    assert_eq!(todo_rows(running), ["TODO: say why", "FIXME: one too few"]);
    settle_until(running, "the count", |running| {
        status_items(running).contains(&"TODO: 2".to_owned())
    });

    double_click_row(running, "FIXME: one too few");
    let at = MARKED.find("FIXME").unwrap();
    settle_until(running, "the file opened at the mark", |running| {
        running.place() == Some(("src/marked.ts".to_owned(), at))
    });

    // An edit of the document, before it is saved.
    let tab = running.tab("src/marked.ts").expect("open");
    running.update(|_, cx| {
        let editor = tab.read(cx).editor().clone();
        editor.update(cx, |editor, cx| editor.set_selected_range(0..0, cx));
    });
    running.type_text("// TODO: typed\n");
    settle_until(running, "the typed mark listed", |running| {
        todo_rows(running).len() == 3
    });
    assert_eq!(todo_rows(running)[0], "TODO: typed");

    // A file another program writes: the watcher of the project tells the plugin.
    std::fs::write(
        running.project().join("src/written.ts"),
        "// FIXME: from the disk\n",
    )
    .unwrap();
    running
        .app
        .watcher
        .saw(&running.project().join("src/written.ts"), true);
    settle_until(running, "the written mark listed", |running| {
        todo_rows(running).len() == 4
    });
    assert!(todo_rows(running).contains(&"FIXME: from the disk".to_owned()));
    settle_until(running, "the count", |running| {
        status_items(running).contains(&"TODO: 4".to_owned())
    });

    // Search Everywhere, the tab of symbols: the source of the plugin.
    running.execute(webcyclone_ui::search::GO_TO_SYMBOL, Vec::new());
    running.type_text("from the disk");
    settle_until(running, "found by Search Everywhere", |running| {
        found_in_search(running).contains(&"FIXME: from the disk".to_owned())
    });
    running.press("escape");
}

/// The rows of Search Everywhere that are seen.
fn found_in_search(running: &Running) -> Vec<String> {
    let id = webcyclone_ui::search::SEARCH_EVERYWHERE_ID;
    running.update(|window, _| {
        if window.try_find(id).is_none() {
            return Vec::new();
        }
        let rows = window.within(id).find_all_by_role(Role::ListBoxOption);
        rows.iter()
            .map(|row| row.label().unwrap_or_default().to_owned())
            .collect()
    })
}

/// PL-3, PL-6, PL-9, PL-10, QA-2: the list example as a draft.
#[gpui_kit::test]
fn pl3_pl6_pl9_pl10_qa2_the_list_example_as_a_draft_lists_opens_and_follows(
    cx: &mut TestAppContext,
) {
    let profile = todo_profile();
    let running = start(&profile, granting(), cx);
    registered(&running, &[TODO]);
    todo_is_seen(&running);
    first_frame(&running);
    assert_eq!(
        state_of(&running, TODO),
        Some(PluginState::Registered),
        "no line ran"
    );
    list_the_marks(&running);
}

/// PL-21, PL-9, QA-2: the list example frozen: the same scenario from its snapshot; Unfreeze Plugin gives the draft
/// back.
#[gpui_kit::test]
fn pl21_qa2_the_list_example_frozen_lists_opens_and_follows(cx: &mut TestAppContext) {
    let profile = todo_profile();
    let running = start(&profile, granting(), cx);
    registered(&running, &[TODO]);
    first_frame(&running);
    todo_is_seen(&running);
    freeze(&running, TODO);
    // The freeze loaded the draft: its top level read the state of the project, as a woken plugin does
    // (docs/decisions/0090).
    settle_until(&running, "the marks counted at the top level", |running| {
        status_items(running).contains(&"TODO: 2".to_owned())
    });
    list_the_marks(&running);
    assert!(status_of(&running, TODO).unwrap().frozen);
    unfreeze(&running, TODO);
    running.execute("acme.todo.refresh", Vec::new());
    settle_until(&running, "the draft answers", |running| {
        state_of(running, TODO) == Some(PluginState::Running) && todo_rows(running).len() == 4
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

fn decorations_of(running: &Running) -> gpui_kit::Entity<PluginDecorations> {
    let tab = running.tab(FILE).expect("the file has a tab");
    running.update(|_, cx| tab.read(cx).plugin_decorations().clone())
}

/// PL-7, PL-8: the file with a call of `console.log` opens: a warning on it and an icon on the margin with the text of
/// the plugin; Alt+Enter on the call offers Remove console.log first, Enter removes its line, one undo brings it back.
fn fix_the_call(running: &Running) {
    running.open_file(FILE);
    settle_until(running, "the call marked", |running| {
        let published = running.app.services.diagnostics.of(FILE);
        published
            .iter()
            .map(|published| published.diagnostics.len())
            .sum::<usize>()
            == 1
    });
    let decorations = decorations_of(running);
    settle_until(running, "the icon on the margin", |running| {
        running.update(|_, cx| decorations.read(cx).icons(cx).len()) == 1
    });
    let icons = running.update(|_, cx| decorations.read(cx).icons(cx));
    let tooltip = "console.log is left in the code: click to remove its line";
    assert_eq!(icons, [(1, Some(tooltip.to_owned()))]);

    let at = LOGGED.find("console").unwrap();
    running.select(at..at);
    running.press_shortcut(SHOW_INTENTIONS);
    settle_until(running, "the quick fix offered", |running| {
        running
            .tools()
            .first()
            .is_some_and(|row| row.contains("Remove console.log"))
    });
    running.press("enter");
    settle_until(running, "the line removed", |running| {
        file_text_of(running, FILE) == FIXED
    });
    settle_until(running, "the warning gone", |running| {
        let published = running.app.services.diagnostics.of(FILE);
        published
            .iter()
            .all(|published| published.diagnostics.is_empty())
    });

    running.update(|window, cx| window.dispatch_action(Box::new(Undo), cx));
    running.settle();
    assert_eq!(file_text_of(running, FILE), LOGGED, "one step of undo");
    settle_until(running, "the warning back", |running| {
        let published = running.app.services.diagnostics.of(FILE);
        published
            .iter()
            .map(|published| published.diagnostics.len())
            .sum::<usize>()
            == 1
    });
}

/// PL-3, PL-7, PL-8, QA-2: the diagnostics example as a draft: registered and asleep until a document of its
/// languages opens.
#[gpui_kit::test]
fn pl3_pl7_pl8_qa2_the_diagnostics_example_as_a_draft_marks_fixes_and_undoes(
    cx: &mut TestAppContext,
) {
    let profile = no_console_profile();
    let running = start(&profile, granting(), cx);
    registered(&running, &[NO_CONSOLE]);
    first_frame(&running);
    assert_eq!(
        state_of(&running, NO_CONSOLE),
        Some(PluginState::Registered),
        "no line ran"
    );
    fix_the_call(&running);
}

/// PL-21, PL-7, PL-8, QA-2: the diagnostics example frozen: the same scenario from its snapshot.
#[gpui_kit::test]
fn pl21_qa2_the_diagnostics_example_frozen_marks_fixes_and_undoes(cx: &mut TestAppContext) {
    let profile = no_console_profile();
    let running = start(&profile, granting(), cx);
    registered(&running, &[NO_CONSOLE]);
    first_frame(&running);
    freeze(&running, NO_CONSOLE);
    fix_the_call(&running);
    assert!(status_of(&running, NO_CONSOLE).unwrap().frozen);
}

// --- Permissions and trust ---

/// PL-15, QA-2: with what a person answers (the product's decision), the example that asks for nothing loads, the
/// ones that ask for the files wait for the answer: not registered, no line run, the window asks with a notification.
#[gpui_kit::test]
fn pl15_qa2_the_examples_that_ask_for_permissions_wait_for_a_person(cx: &mut TestAppContext) {
    let profile = Profile::new();
    for id in [HELLO, TODO, NO_CONSOLE] {
        install(&profile.plugins(), id);
    }
    let running = start(&profile, None, cx);
    settle_until(&running, "the answer asked for", |running| {
        state_of(running, HELLO) == Some(PluginState::Registered)
            && state_of(running, TODO) == Some(PluginState::WaitsForPermissions)
            && state_of(running, NO_CONSOLE) == Some(PluginState::WaitsForPermissions)
    });
    first_frame(&running);
    assert!(running.app.registry.plugin(TODO).is_none());
    assert!(running.app.registry.plugin(NO_CONSOLE).is_none());
    let titles = actions(&running);
    assert!(titles.contains(&"Say Hello".to_owned()), "{titles:?}");
    assert!(!titles.contains(&"TODO".to_owned()), "{titles:?}");
    settle_until(&running, "the question told", |running| {
        notifications_of(running)
            .iter()
            .any(|text| text.contains("TODO") && text.contains("No console.log"))
    });
}

/// PL-14, QA-2: the list example without its `[permissions]` asks for nothing and loads, and its calls that read the
/// files end with `permissions.not-granted`: the example tells it with its notification, the code in it.
#[gpui_kit::test]
fn pl14_qa2_a_call_of_an_example_without_its_permission_is_an_error_with_a_code(
    cx: &mut TestAppContext,
) {
    let profile = todo_profile();
    let manifest = profile.plugins().join(TODO).join("plugin.toml");
    let text = std::fs::read_to_string(&manifest).unwrap();
    let asked = "[permissions]\n# It reads the files of the project to find the marks, and changes none.\n\
                 files = { read = [\"project\"] }\n";
    assert!(
        text.contains(asked),
        "the test follows the manifest of the example"
    );
    std::fs::write(&manifest, text.replace(asked, "")).unwrap();
    let running = start(&profile, None, cx);
    registered(&running, &[TODO]);
    first_frame(&running);
    running.execute("acme.todo.toggle", Vec::new());
    settle_until(&running, "the error told", |running| {
        notifications_of(running).iter().any(|text| {
            text.starts_with("TODO could not read all the files of the project")
                && text.contains("(permissions.not-granted)")
        })
    });
    assert_eq!(todo_rows(&running), [""; 0], "nothing read");
}

/// PL-20, SEC-2, QA-2: the command example copied into the plugins of a project that is not trusted runs no line: it
/// is not registered, its keys do nothing.
#[gpui_kit::test]
fn pl20_sec2_qa2_an_example_of_an_untrusted_project_runs_no_line(cx: &mut TestAppContext) {
    let profile = Profile::new();
    install(&profile.project().join(".webcyclone/plugins"), HELLO);
    let running = start(&profile, granting(), cx);
    settle_until(&running, "found in the project", |running| {
        state_of(running, HELLO) == Some(PluginState::UntrustedProject)
    });
    first_frame(&running);
    running.press("ctrl-alt-h");
    std::thread::sleep(Duration::from_millis(200));
    running.settle();
    assert!(running.app.registry.plugin(HELLO).is_none());
    assert!(!actions(&running).contains(&"Say Hello".to_owned()));
    assert_eq!(notifications_of(&running), [""; 0]);
    assert_eq!(
        state_of(&running, HELLO),
        Some(PluginState::UntrustedProject)
    );
}

// --- Limits ---

/// PL-16, AR-4: a plugin whose command loops for ever and whose handler loops at every change of a document. While
/// its command loops, the editor takes what is typed — the text is there before the limit of the call ends the loop;
/// the limit ends it with an error the window shows; the next call of the plugin answers.
#[gpui_kit::test]
fn pl16_ar4_a_plugin_that_loops_is_stopped_by_its_limit_while_the_editor_takes_the_keys(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let endless =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/application/plugins/acme.endless");
    copy_folder(&endless, &profile.plugins().join("acme.endless"));
    let running = start(&profile, granting(), cx);
    registered(&running, &["acme.endless"]);
    first_frame(&running);
    running.open_file(FILE);
    running.execute("acme.endless.spin", Vec::new());
    settle_until(&running, "spinning", |running| {
        let log = running.app.plugins.console("acme.endless", 1000);
        log.is_some_and(|log| log.iter().any(|line| line.text == "spin 1"))
    });

    running.type_text("abc");
    let typed = file_text_of(&running, FILE);
    let account = status_of(&running, "acme.endless").unwrap().account;
    assert!(typed.starts_with("abc"), "{typed}");
    // The command has not ended: no error of it yet, none shown.
    assert_eq!(
        account.errors, 0,
        "typed while the command loops: {account:?}"
    );
    assert_eq!(running.messages(), [""; 0], "typed while the command loops");

    settle_until(&running, "the loop ended by the limit", |running| {
        !running.messages().is_empty()
    });
    let messages = running.messages().join("\n");
    assert!(messages.contains("acme.endless"), "{messages}");
    running.execute("acme.endless.answer", Vec::new());
    settle_until(&running, "the next call answered", |running| {
        notifications_of(running).contains(&"Answered after 1 spins".to_owned())
    });
    assert_ne!(
        state_of(&running, "acme.endless").map(|state| matches!(state, PluginState::Failed(_))),
        Some(true)
    );
}

/// PL-16, AR-4 (criterion 4 of the plan of stage 4; review B, finding 11): the listener of every change of a document
/// loops for ever at each edit, and the editor takes the keys: what is typed is in the document while the events of
/// the plugin end by their limit, and the account of the plugin says so.
#[gpui_kit::test]
fn pl16_ar4_the_editor_takes_the_keys_while_the_listener_of_every_edit_loops(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let endless =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/application/plugins/acme.endless");
    copy_folder(&endless, &profile.plugins().join("acme.endless"));
    let running = start(&profile, granting(), cx);
    registered(&running, &["acme.endless"]);
    first_frame(&running);
    running.open_file(FILE);
    // The first edit wakes it; the next ones loop.
    running.type_text("x");
    settle_until(&running, "woken by an edit", |running| {
        state_of(running, "acme.endless") == Some(PluginState::Running)
    });
    running.type_text("abcdef");
    let typed = file_text_of(&running, FILE);
    assert!(typed.starts_with("xabcdef"), "the keys are taken: {typed}");
    settle_until(&running, "events ended by their limit", |running| {
        let account = status_of(running, "acme.endless").unwrap().account;
        account.errors > 0
    });
    let account = status_of(&running, "acme.endless").unwrap().account;
    let last = account.last_error.expect("the error of the last event");
    assert_eq!(last.code, "call.timeout", "{last}");
}

/// PL-16, QA-2, AR-4 (review B, finding 10): the list and the diagnostics examples follow typing in a file of 6000
/// lines within the limit of an event: an edit looks at the lines it touched, not at the whole text, so none of
/// their events ends by the limit, and what they show is right after the edits — a mark and a call typed in the
/// middle, a call moved down by a line typed above it.
#[gpui_kit::test]
fn pl16_qa2_ar4_the_examples_follow_typing_in_a_long_file_within_the_limit(
    cx: &mut TestAppContext,
) {
    const LONG: &str = "src/long.ts";
    let profile = Profile::new();
    install(&profile.plugins(), TODO);
    install(&profile.plugins(), NO_CONSOLE);
    let mut text = String::new();
    for line in 0..6000 {
        match line {
            100 => text.push_str("// TODO: the first mark\n"),
            5000 => text.push_str("console.log(\"late\");\n"),
            _ => text.push_str(&format!(
                "export const value{line} = {line} + 1; // a line of the file\n"
            )),
        }
    }
    std::fs::write(profile.project().join(LONG), &text).unwrap();
    let running = start(&profile, granting(), cx);
    registered(&running, &[TODO, NO_CONSOLE]);
    first_frame(&running);
    running.open_file(LONG);
    let calls = |running: &Running| -> Vec<u32> {
        let published = running.app.services.diagnostics.of(LONG).into_iter();
        let diagnostics = published.flat_map(|published| published.diagnostics.to_vec());
        diagnostics
            .map(|diagnostic| diagnostic.range.start.line)
            .collect()
    };
    settle_until(&running, "the call of the file marked", |running| {
        calls(running) == [5000]
    });
    settle_until(&running, "the mark of the file counted", |running| {
        status_items(running).contains(&"TODO: 1".to_owned())
    });

    // In the middle: a mark and a call on new lines, then more typing on a line.
    let middle = text.find("export const value3000").unwrap();
    let tab = running.tab(LONG).expect("open");
    running.update(|_, cx| {
        let editor = tab.read(cx).editor().clone();
        editor.update(cx, |editor, cx| {
            editor.set_selected_range(middle..middle, cx)
        });
    });
    running.type_text("// TODO: typed in the middle\nconsole.log(1);\n");
    running.type_text("const typed = 1; ");
    settle_until(&running, "the typed mark counted", |running| {
        status_items(running).contains(&"TODO: 2".to_owned())
    });
    settle_until(
        &running,
        "the typed call and the late one moved down",
        |running| {
            let mut lines = calls(running);
            lines.sort();
            lines == [3001, 5002]
        },
    );
    for id in [TODO, NO_CONSOLE] {
        let account = status_of(&running, id).unwrap().account;
        assert_eq!(
            (account.errors, account.last_error.map(|error| error.code)),
            (0, None),
            "{id}: its events ended by the limit while typing in a long file"
        );
    }
}

/// ED-5, PL-7, PL-21 (review B, untested combination): the quick fix of the diagnostics example in a document with
/// edits of the person that are not saved, after the plugin was reloaded in the middle: the removal joins the
/// edits of the person, the document stays not saved and the file on the disk as it was, and one undo takes back
/// only the removal.
#[gpui_kit::test]
fn ed5_pl7_pl21_a_quick_fix_keeps_the_unsaved_edits_of_the_person(cx: &mut TestAppContext) {
    let profile = no_console_profile();
    let running = start(&profile, granting(), cx);
    registered(&running, &[NO_CONSOLE]);
    first_frame(&running);
    running.open_file(FILE);
    settle_until(&running, "the call marked", |running| {
        let published = running.app.services.diagnostics.of(FILE);
        published
            .iter()
            .map(|published| published.diagnostics.len())
            .sum::<usize>()
            == 1
    });
    // The person types at the end, and does not save.
    running.select(LOGGED.len()..LOGGED.len());
    running.type_text("// mine\n");
    let typed = format!("{LOGGED}// mine\n");
    assert_eq!(file_text_of(&running, FILE), typed);

    // The plugin is reloaded meanwhile, as Reload of the window Plugins does.
    let reloading = running.app.plugins.reload(NO_CONSOLE);
    let (sender, receiver) = async_channel::bounded(1);
    running
        .cx
        .borrow()
        .executor()
        .spawn(async move {
            let _ = sender.send(reloading.await).await;
        })
        .detach();
    settle_until(&running, "reloaded", |_| !receiver.is_empty());
    assert!(matches!(receiver.try_recv(), Ok(Ok(()))));

    let at = LOGGED.find("console").unwrap();
    running.select(at..at);
    running.press_shortcut(SHOW_INTENTIONS);
    settle_until(&running, "the quick fix offered", |running| {
        running
            .tools()
            .first()
            .is_some_and(|row| row.contains("Remove console.log"))
    });
    running.press("enter");
    let fixed = format!("{FIXED}// mine\n");
    settle_until(
        &running,
        "the line removed, the edit of the person kept",
        |running| file_text_of(running, FILE) == fixed,
    );
    let modified = running
        .documents()
        .into_iter()
        .find(|(name, ..)| name == FILE)
        .map(|(_, _, modified, _)| modified);
    assert_eq!(modified, Some(true), "the document stays not saved");
    assert_eq!(
        std::fs::read_to_string(running.project().join(FILE)).unwrap(),
        LOGGED,
        "the file on the disk is as it was"
    );
    running.update(|window, cx| window.dispatch_action(Box::new(Undo), cx));
    running.settle();
    assert_eq!(
        file_text_of(&running, FILE),
        typed,
        "one undo takes back the removal only"
    );
}

fn file_text_of(running: &Running, path: &str) -> String {
    let documents = running.documents().into_iter();
    let mut found = documents
        .filter(|(name, ..)| name == path)
        .map(|(_, text, ..)| text);
    found.next().unwrap_or_default()
}

/// PL-7, QA-2 (review C, part 2, finding Б-1): the diagnostics example publishes every version it follows, also
/// after an edit that changes no call in its lines: the editor shows the diagnostics of its own version only and
/// clears the underlines at every edit, so a call stays underlined after a space typed on another line, and moves
/// with a line typed above it.
#[gpui_kit::test]
fn pl7_qa2_the_diagnostics_example_underlines_a_call_after_every_edit(cx: &mut TestAppContext) {
    const SMALL: &str = "src/small.ts";
    let profile = Profile::new();
    install(&profile.plugins(), NO_CONSOLE);
    let text = "let a = 1;\nconsole.log(\"x\");\nlet b = 2;\n";
    std::fs::write(profile.project().join(SMALL), text).unwrap();
    let running = start(&profile, granting(), cx);
    registered(&running, &[NO_CONSOLE]);
    first_frame(&running);
    running.open_file(SMALL);
    let tab = running.tab(SMALL).expect("open");
    // The rows of the underlines the editor draws now.
    let underlined = |running: &Running| -> Vec<u32> {
        running.update(|_, cx| {
            let editor = tab.read(cx).editor().clone();
            let editor = editor.read(cx);
            let text = editor.text().to_string();
            let marks = editor.diagnostics().into_iter().flat_map(|set| set.iter());
            let line_of = |offset: usize| text[..offset].matches('\n').count() as u32;
            marks.map(|mark| line_of(mark.range.start)).collect()
        })
    };
    let at = |offset: usize| {
        running.update(|_, cx| {
            let editor = tab.read(cx).editor().clone();
            editor.update(cx, |editor, cx| {
                editor.set_selected_range(offset..offset, cx)
            });
        });
    };
    settle_until(&running, "the call underlined", |running| {
        underlined(running) == [1]
    });
    // A space at the end of the first line, which has no call.
    at(10);
    running.type_text(" ");
    settle_until(&running, "the call underlined after a space", |running| {
        underlined(running) == [1]
    });
    // A line typed above the call.
    at(0);
    running.type_text("let z;\n");
    settle_until(&running, "the call underlined on its new line", |running| {
        underlined(running) == [2]
    });
}

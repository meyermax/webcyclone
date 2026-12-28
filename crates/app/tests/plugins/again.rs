//! The third-party plugins in the next run of the program (REL-3, PL-13, PL-18): the tests of `main` that were beside the set
//! of projects (`crates/app/tests/restore/plugins.rs`, `plugin_services.rs`, commit a95c65d3).

use webcyclone_core::api::tool_windows::Dock;
use webcyclone_plugin_host::lifecycle::{Origin, PluginState};
use webcyclone_ui::{
    projects::desk::{Directory, Person},
    shell::{Slot, is_tool_window_open, moving},
    testing,
    tool_windows::row_key,
};

use super::kit::{BOARD, TASKS, install};
use crate::agents::Together;

const HELLO: &str = "acme.hello";
const LOCAL: &str = "acme.no-console";
const PEOPLE: &str = "acme.board.people";

fn project() -> Directory {
    Directory::new("sample").file("a.ts", "let a = 1;\n")
}

fn start(person: &Person, named: Option<&Directory>) -> Together {
    use std::sync::Arc;
    use webcyclone_plugin_host::lifecycle::GrantAsked;
    Together::start_with(person, named, |startup| {
        startup.plugins.decision = Some(Arc::new(GrantAsked));
    })
}

/// The plugins of the project by their ids, where each is from and its state.
fn states(run: &Together, project: &Directory) -> Vec<(String, Origin, PluginState)> {
    let statuses = run.app(project).plugins.statuses().into_iter();
    let mut states: Vec<_> = statuses.map(|it| (it.id, it.origin, it.state)).collect();
    states.sort_by(|a, b| a.0.cmp(&b.0));
    states
}

fn said(run: &Together, project: &Directory) -> Vec<String> {
    let shown = run.app(project).services.notifications.history("en");
    shown.into_iter().map(|shown| shown.text).collect()
}

fn is_open(run: &Together, project: &Directory, window: &str) -> bool {
    let mut desk = run.desk();
    is_tool_window_open(&desk.project(project.root()).rt.state, window) == Some(true)
}

fn registered(run: &Together, project: &Directory, id: &str) {
    run.until("the plugin is registered", |run| {
        let is_it = |(own, _, state): &(String, _, PluginState)| {
            // An open window wakes it at once.
            own == id && matches!(state, PluginState::Registered | PluginState::Running)
        };
        states(run, project).iter().any(is_it)
    });
    run.settle();
}

fn press(run: &Together, project: &Directory, key: &str) {
    testing::click(&mut run.desk().project(project.root()).rt, key);
    run.settle();
}

/// REL-3, PL-3, PL-18, PL-20: a project opens again with its plugins — a global one and one of the trusted project — and
/// none of their code runs before something needs it; a plugin that was turned off stays off.
#[test]
fn rel3_pl3_pl18_projects_open_again_with_their_plugins_asleep_and_as_they_were_left() {
    let (person, project) = (Person::new(), project());
    let plugins = person.paths().plugins();
    install(&plugins, HELLO);
    install(&plugins, BOARD);
    install(&project.root().join(".webcyclone/plugins"), LOCAL);
    // The person trusted the project before.
    let trusted = person.paths().trusted_projects();
    std::fs::create_dir_all(trusted.parent().unwrap()).unwrap();
    std::fs::write(trusted, format!("projects = [{:?}]\n", project.root())).unwrap();
    let first = start(&person, Some(&project));
    for id in [HELLO, BOARD, LOCAL] {
        registered(&first, &project, id);
    }
    let turned_off = first.app(&project).plugins.set_enabled(BOARD, false);
    futures_lite::future::block_on(turned_off).unwrap();
    let is_off = |run: &Together| states(run, &project)[0].2 == PluginState::Disabled;
    first.until("it is off", is_off);
    let left = states(&first, &project);
    let state = |id: &str, origin, state| (id.to_owned(), origin, state);
    assert_eq!(
        left,
        [
            state(BOARD, Origin::Global, PluginState::Disabled),
            state(HELLO, Origin::Global, PluginState::Registered),
            state(LOCAL, Origin::Project, PluginState::Registered),
        ]
    );
    first.quit();

    let second = start(&person, None);
    second.until("the plugins are found again", |run| {
        states(run, &project) == left
    });
    for _ in 0..10 {
        second.settle();
    }
    assert_eq!(states(&second, &project), left, "nothing woke them");
}

/// PL-13: what a plugin keeps is written when the program ends, however soon, and its next run has it.
#[test]
fn pl13_the_data_of_a_plugin_is_there_in_the_next_run() {
    let (person, project) = (Person::new(), project());
    install(&person.paths().plugins(), HELLO);
    for (named, number) in [(Some(&project), 1), (None, 2), (None, 3)] {
        let run = start(&person, named);
        registered(&run, &project, HELLO);
        let runner = run.app(&project).runner.clone();
        runner
            .execute_by_person("acme.hello.greet".into(), Vec::new())
            .unwrap();
        let greeting = format!("Hello, world! Greeting number {number}.");
        run.until(&greeting, |run| said(run, &project).contains(&greeting));
        run.quit();
    }
}

/// REL-3, UI-2 (docs/decisions/0090, 0188): the windows of a plugin are where the person left them: one that was moved and
/// open is open there again, one that was closed stays closed.
#[test]
fn rel3_ui2_the_windows_of_a_plugin_are_as_they_were_left() {
    let (person, project) = (Person::new(), project());
    install(&person.paths().plugins(), BOARD);
    let first = start(&person, Some(&project));
    registered(&first, &project, BOARD);
    let button = webcyclone_ui::shell::stripes::button_key;
    press(&first, &project, &button(TASKS));
    let slot = Slot::first(Dock::Bottom);
    first.desk().project(project.root()).rt.update(|s, tx| {
        moving::move_window(s, TASKS, slot, None, tx);
    });
    press(&first, &project, &button(PEOPLE));
    assert!(is_open(&first, &project, PEOPLE));
    press(&first, &project, &button(PEOPLE));
    assert!(is_open(&first, &project, TASKS) && !is_open(&first, &project, PEOPLE));
    first.quit();

    let second = start(&person, None);
    registered(&second, &project, BOARD);
    second.until("the window opens again", |run| {
        is_open(run, &project, TASKS)
    });
    let place = |run: &Together| {
        let mut desk = run.desk();
        desk.project(project.root())
            .rt
            .state
            .shell
            .places
            .slot_of(TASKS)
    };
    assert_eq!(place(&second), Some(slot));
    assert!(!is_open(&second, &project, PEOPLE));
    // It has its rows: the plugin was woken for them.
    second.until("the rows", |run| {
        let mut desk = run.desk();
        desk.project(project.root())
            .rt
            .find(&row_key(TASKS, "cart"))
            .is_some()
    });
}

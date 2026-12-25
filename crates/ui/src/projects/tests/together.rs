//! Several projects of one person in one process (UI-8): each with all of its parts, and what is done in one changes
//! nothing in another. The tests are the ones of `main` (`crates/app/tests/application/projects.rs`), their requirement
//! after `rs3_`.

use std::sync::{Arc, Mutex};

use webcyclone_core::{
    Registry, TrustLevel,
    api::{
        Host,
        errors::ApiError,
        keymap::KeyBinding,
        manifest::Contribution,
        processes::{ProcessCommand, Processes as _},
    },
    testing as core_testing,
};

use super::*;
use crate::{
    plugin::{FIND_ACTION, OPEN_SETTINGS},
    projects::desk::Making,
    testing::{focused, press_keys, type_text},
};

/// The program of the plugin `programs`.
const PROCESS: &str = "programs.server";

/// A plugin that may run a program.
pub(super) fn with_a_process(registry: &Registry, _host: &Host) -> Vec<ApiError> {
    let process = core_testing::process(PROCESS).into();
    let programs = core_testing::plugin("programs", vec![process]);
    let registered = registry.register(programs, TrustLevel::BuiltIn);
    registered.err().into_iter().collect()
}

pub(super) fn command(program: &str, arguments: &[&str]) -> ProcessCommand {
    ProcessCommand {
        program: program.into(),
        arguments: arguments.iter().map(|&argument| argument.into()).collect(),
        directory: None,
        environment: Vec::new(),
        argv0: None,
        terminal: None,
    }
}

/// Makes a program of the project itself, which runs only in a trusted project (SEC-2); its path in the project.
pub(super) fn program_of(root: &Path) -> String {
    use std::os::unix::fs::PermissionsExt as _;

    let file = root.join("tools/server");
    std::fs::create_dir_all(root.join("tools")).unwrap();
    let script = "#!/bin/sh\n[ -z \"$WARM_UP\" ] || exit 0\nexec sleep 30\n";
    std::fs::write(&file, script).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    // The system may take seconds to let a new program run the first time while many others start.
    let mut warm_up = std::process::Command::new(&file);
    let warm = warm_up.env("WARM_UP", "1").status();
    assert!(warm.unwrap().success());
    "tools/server".into()
}

/// Starts the program of the plugin in the project; the error says why it does not run.
pub(super) fn start(desk: &mut Desk, root: &Path, command: ProcessCommand) -> Result<(), ApiError> {
    let project = desk.project(root).rt.state.project.as_ref().unwrap();
    let starting = project.processes.start(PROCESS.into(), command);
    futures_lite::future::block_on(starting).map(drop)
}

fn running(desk: &mut Desk, root: &Path) -> usize {
    let project = desk.project(root).rt.state.project.as_ref().unwrap();
    project.processes.running_count()
}

/// The person trusted these projects before.
fn trust(person: &Person, roots: &[&Path]) {
    let trusted = webcyclone_core::TrustedProjects::new(Some(person.paths().trusted_projects()));
    for root in roots {
        futures_lite::future::block_on(trusted.add(root)).unwrap();
    }
}

/// Registers the plugin `test` with a command of F5 in the project; the calls are written down.
fn register(desk: &mut Desk, root: &Path) -> Arc<Mutex<Vec<String>>> {
    let log = Arc::<Mutex<Vec<String>>>::default();
    let said = log.clone();
    let contributions: Vec<Contribution> = vec![
        core_testing::command("test.one").into(),
        KeyBinding {
            command: "test.one".into(),
            keys: "f5".into(),
            platforms: Vec::new(),
            context: None,
        }
        .into(),
    ];
    let mut plugin = core_testing::plugin("test", contributions);
    plugin.handlers = core_testing::handlers(move |call| {
        said.lock().unwrap().push(call);
        std::future::ready(Ok(()))
    });
    let project = desk.project(root).rt.state.project.as_ref().unwrap();
    project
        .registry
        .register(plugin, TrustLevel::BuiltIn)
        .unwrap();
    let window = desk.key_of(root);
    desk.wait("the window has the keys of the plugin", |desk| {
        let bindings = desk.window(&window).rt.state.palettes.bindings();
        let keymap = bindings.unwrap().keymap();
        let mut bindings = keymap.bindings().iter();
        bindings.any(|binding| binding.command == "test.one")
    });
    log
}

/// Presses keys in the window of a project, which comes to the front.
fn press_in(desk: &mut Desk, root: &Path, keys: &str) {
    let key = desk.key_of(root);
    desk.focus(&key);
    press_keys(&mut desk.front().rt, keys);
    desk.settle(2);
}

/// UI-8, SEC-2: three projects of one person in one process: each in a window of its own, with its own registry,
/// documents, programs and trust; one is trusted, the others are not.
#[test]
fn rs3_ui8_sec2_three_projects_live_in_one_process_each_with_all_of_its_parts() {
    let person = Person::new();
    let projects = three();
    let [a, b, c] = [0, 1, 2].map(|at| projects[at].root());
    trust(&person, &[a]);
    let making = Making {
        plugins: with_a_process,
        ..Making::default()
    };
    let mut desk = Desk::start_as(&person, Some(a), making);
    desk.open(b);
    desk.open(c);
    assert_eq!(desk.roots(), roots(&projects), "in the order they opened");
    assert_eq!(desk.windows.len(), 3);
    desk.wait("the trust of the first one is read", |desk| {
        let project = desk.project(a).rt.state.project.as_ref().unwrap();
        project.trust.is_trusted()
    });
    // Programs of the project itself run only where the person trusts it.
    let started = [a, b, c].map(|root| start(&mut desk, root, command(&program_of(root), &[])));
    assert!(started[0].is_ok(), "{:?}", started[0]);
    for refused in &started[1..] {
        let refused = refused.as_ref().expect_err("not trusted");
        assert_eq!(refused.code, "processes.untrusted", "{refused:?}");
    }
    assert_eq!([a, b, c].map(|root| running(&mut desk, root)), [1, 0, 0]);

    let log = register(&mut desk, b);
    let has_test = [a, b, c].map(|root| {
        let project = desk.project(root).rt.state.project.as_ref().unwrap();
        project.registry.plugin("test").is_some()
    });
    assert_eq!(has_test, [false, true, false]);
    let key = desk.key_of(b);
    desk.focus(&key);
    desk.open_file("f.ts");
    let documents = [a, b, c].map(|root| desk.project(root).rt.state.editor.tabs.len());
    assert_eq!(documents, [0, 1, 0]);
    for root in [a, b, c] {
        press_in(&mut desk, root, "f5");
    }
    desk.wait("the command of the plugin of one", |_| {
        log.lock().unwrap().len() == 1
    });
}

/// UI-8: keys, the palettes, the settings window, the list of projects, a card and a question of one project change
/// nothing a person could see of another one: neither its documents, nor its focus, its places, its palettes.
#[test]
fn rs3_ui8_what_is_done_in_one_project_changes_nothing_in_another() {
    let person = Person::new().settings("[editor]\nautosave = false\n");
    let projects = three();
    let [a, b] = [0, 1].map(|at| projects[at].root());
    let mut desk = Desk::start(&person, Some(b));
    desk.open_file("f.ts");
    desk.open(a);
    desk.open_file("f.ts");
    desk.settle(60);
    let seen = |desk: &mut Desk| {
        let window = desk.project(b);
        let focus = focused(&mut window.rt);
        (crate::testing::tree_text(&window.rt), focus)
    };
    let before = seen(&mut desk);
    type Step = fn(&mut Desk);
    let steps: [(&str, Step); 7] = [
        ("typing", |desk| type_text(&mut desk.front().rt, "typed ")),
        ("Find Action", |desk| desk.run(FIND_ACTION)),
        ("a query", |desk| type_text(&mut desk.front().rt, "close")),
        ("the settings window", |desk| {
            press_keys(&mut desk.front().rt, "escape");
            desk.run(OPEN_SETTINGS);
        }),
        ("the list of projects", |desk| {
            press_keys(&mut desk.front().rt, "escape");
            desk.run(RECENT_PROJECTS);
        }),
        ("a card", |desk| {
            press_keys(&mut desk.front().rt, "escape");
            let project = desk.front().rt.state.project.as_ref().unwrap();
            let error = crate::projects::directory::not_opened(Path::new("/x"), None);
            project.messages.command_failed(error);
        }),
        ("a question", |desk| {
            press_keys(&mut desk.front().rt, "cmd-w")
        }),
    ];
    let mut own = crate::testing::tree_text(&desk.front().rt);
    for (what, step) in steps {
        step(&mut desk);
        // A command may come back from a thread of the core.
        desk.wait(what, |desk| {
            crate::testing::tree_text(&desk.front().rt) != own
        });
        desk.settle(60);
        own = crate::testing::tree_text(&desk.front().rt);
        assert_eq!(seen(&mut desk), before, "{what} is seen in the other one");
    }
}

/// NAV-2, UI-8: the languages of two projects are apart: what the plugin of one answers — a list at the caret, the
/// problems — is in its window alone, and an answer that comes when the other window is in front does not come there.
#[test]
fn sa_nav2_ui8_the_languages_of_two_projects_are_apart() {
    use crate::editor::language::sample::{Answers, SampleLanguage, item};

    let person = Person::new();
    let projects = three();
    let [a, b] = [0, 1].map(|at| projects[at].root());
    let mut desk = Desk::start(&person, Some(a));
    let language = |desk: &mut Desk, root: &Path, label: &str| {
        let language = SampleLanguage::new(Answers {
            completion: vec![item(label)],
            ..Answers::default()
        });
        let registry = desk.project(root).rt.state.project.as_ref();
        let registry = registry.unwrap().registry.clone();
        language.register(&registry).expect("the provider");
        language
    };
    let of_a = language(&mut desk, a, "ofTheFirst");
    desk.open_file("f.ts");
    desk.open(b);
    let of_b = language(&mut desk, b, "ofTheSecond");
    desk.open_file("f.ts");
    let labels = |desk: &mut Desk, root: &Path| {
        let editor = &desk.project(root).rt.state.editor;
        editor.language.completion_labels()
    };

    type_text(&mut desk.front().rt, "o");
    desk.wait("the list of b", |desk| labels(desk, b) == ["ofTheSecond"]);
    assert_eq!(labels(&mut desk, a), [""; 0]);
    assert_eq!(of_a.asked(), [""; 0], "the plugin of a hears nothing of b");
    press_keys(&mut desk.front().rt, "escape");
    assert_eq!(labels(&mut desk, b), [""; 0]);

    // The person leaves while the plugin thinks.
    let key = desk.key_of(a);
    desk.focus(&key);
    of_a.hold();
    of_b.forget_the_questions();
    type_text(&mut desk.front().rt, "o");
    desk.wait("the plugin of a is asked", |_| !of_a.asked().is_empty());
    let key = desk.key_of(b);
    desk.focus(&key);
    of_a.release();
    desk.settle(60);
    assert_eq!(labels(&mut desk, b), [""; 0]);
    assert_eq!(of_b.asked(), [""; 0]);
}

/// UI-1, UI-8: a plugin gone from one project keeps its keys in the other one.
#[test]
fn rs3_ui1_ui8_a_plugin_gone_from_one_project_keeps_its_keys_in_another() {
    let person = Person::new();
    let projects = three();
    let [a, b] = [0, 1].map(|at| projects[at].root());
    let mut desk = Desk::start(&person, Some(a));
    desk.open(b);
    let logs = [register(&mut desk, a), register(&mut desk, b)];
    let calls = |log: &Arc<Mutex<Vec<String>>>| log.lock().unwrap().len();
    for root in [a, b] {
        press_in(&mut desk, root, "f5");
    }
    desk.wait("the command ran in both", |_| {
        logs.each_ref().map(calls) == [1, 1]
    });
    let project = desk.project(a).rt.state.project.as_ref().unwrap();
    project.registry.unregister("test").unwrap();
    desk.settle(5);
    for root in [a, b] {
        press_in(&mut desk, root, "f5");
    }
    desk.wait("it runs in the second one", |_| calls(&logs[1]) == 2);
    assert_eq!(calls(&logs[0]), 1, "gone from the first one");
}

/// UI-8, REL-1: closing a project ends its programs; the other project and its programs go on.
#[test]
fn rs3_ui8_rel1_closing_a_project_ends_its_programs_and_the_other_one_works() {
    let person = Person::new();
    let projects = three();
    let [a, b] = [0, 1].map(|at| projects[at].root());
    trust(&person, &[a, b]);
    let making = Making {
        plugins: with_a_process,
        ..Making::default()
    };
    let mut desk = Desk::start_as(&person, Some(b), making);
    desk.open(a);
    let mut numbers = Vec::new();
    for root in [a, b] {
        // It does not hear the end of its input and lives for a while.
        let script = "echo $$ > number; exec sleep 30";
        start(&mut desk, root, command("/bin/sh", &["-c", script])).unwrap();
        let file = root.join("number");
        desk.wait("the program runs", |_| {
            std::fs::read_to_string(&file).is_ok_and(|text| text.ends_with('\n'))
        });
        numbers.push(std::fs::read_to_string(file).unwrap().trim().to_owned());
    }
    // By its path: a name is looked for in every directory of `PATH` (docs/decisions/0123).
    let alive = |number: &String| {
        let ps = std::process::Command::new("/bin/ps")
            .args(["-o", "stat=", "-p", number])
            .output()
            .unwrap();
        let stat = String::from_utf8_lossy(&ps.stdout).trim().to_owned();
        !stat.is_empty() && !stat.starts_with('Z')
    };
    assert!(numbers.iter().all(alive), "{numbers:?}");
    desk.run(CLOSE_PROJECT);
    desk.wait("the program of the closed one ends", |desk| {
        desk.windows.len() == 1 && !alive(&numbers[0])
    });
    assert!(alive(&numbers[1]), "the other one lives");
    assert_eq!(running(&mut desk, b), 1);
    let key = desk.key_of(b);
    desk.focus(&key);
    desk.open_file("f.ts");
    type_text(&mut desk.front().rt, "still here ");
    let text = &desk.front().rt.state.editor.tabs[0].edit.text;
    assert!(text.starts_with("still here "), "{text}");
}

/// UI-8, ED-5: a project inside another one has the same file open in both: what one saves the other reads, and a change
/// of the other is never written over without a word: it is a conflict, and quitting asks about it
/// (docs/decisions/0044).
#[test]
fn rs3_ui8_ed5_a_file_of_a_project_inside_another_one_is_never_written_over_silently() {
    let person = Person::new().settings("[editor]\nautosave = false\n");
    let outer = Directory::new("outer").file("sub/f.ts", "let f;\n");
    let (a, b) = (outer.root(), outer.root().join("sub"));
    let file = b.join("f.ts");
    let mut desk = Desk::start(&person, Some(a));
    desk.open_file("sub/f.ts");
    desk.open(&b);
    desk.open_file("f.ts");
    // The desk does not watch the disk: the watcher is told, as it would hear.
    let save_in_a = |desk: &mut Desk, text: &str| {
        let key = desk.key_of(a);
        desk.focus(&key);
        type_text(&mut desk.front().rt, text);
        press_keys(&mut desk.front().rt, "cmd-s");
        desk.wait("A saves", |_| {
            std::fs::read_to_string(&file).unwrap().contains(text)
        });
        let project = desk.project(&b).rt.state.project.as_ref().unwrap();
        project.watcher.saw(&file, false);
    };
    let tab_in_b = |desk: &mut Desk| {
        let tab = &desk.project(&b).rt.state.editor.tabs[0];
        let has_conflict = tab.conflict.is_some();
        (tab.edit.text.clone(), tab.is_modified(), has_conflict)
    };
    save_in_a(&mut desk, "a1 ");
    desk.wait("B reads what A wrote", |desk| {
        tab_in_b(desk) == ("a1 let f;\n".into(), false, false)
    });

    let key = desk.key_of(&b);
    desk.focus(&key);
    type_text(&mut desk.front().rt, "b1 ");
    save_in_a(&mut desk, "a2 ");
    desk.wait("B is told of the change", |desk| tab_in_b(desk).2);
    let (text, is_modified, _) = tab_in_b(&mut desk);
    assert!(text.starts_with("b1 ") && is_modified, "{text}");
    let saved = std::fs::read_to_string(&file).unwrap();
    assert_eq!(saved, "a1 a2 let f;\n", "what A saved");
    assert!(!desk.ask_to_quit(rune::QuitReason::User));
    super::leaving::wait_for_a_question(&mut desk, &b);
}

/// PL-13, UI-8: what a plugin keeps for the person is one store of the process: a value set in one project is there in
/// another at once, and the end of one project does not write an older one over it.
#[test]
fn rs3_pl13_ui8_the_projects_of_one_process_have_one_store_of_a_plugin() {
    use webcyclone_core::api::storage::{Storage as _, Store};
    let person = Person::new();
    let [a, b, _] = three();
    let making = || Making {
        plugins: with_a_process,
        ..Making::default()
    };
    let store = |desk: &mut Desk, root: &Path| {
        let project = desk.project(root).rt.state.project.clone().unwrap();
        let store = project.own.storage.of("programs");
        core_testing::wait(store.read());
        store
    };
    let mut desk = Desk::start_as(&person, Some(a.root()), making());
    desk.open(b.root());
    let (of_a, of_b) = (store(&mut desk, a.root()), store(&mut desk, b.root()));
    let key = || "key".to_owned();
    of_a.set(Store::Global, key(), Some("from a".into()))
        .unwrap();
    assert_eq!(
        of_b.get(Store::Global, key()).unwrap().as_deref(),
        Some("from a")
    );
    of_b.set(Store::Global, key(), Some("from b".into()))
        .unwrap();
    drop((of_a, of_b));
    desk.quit();
    let mut desk = Desk::start_as(&person, None, making());
    let kept = store(&mut desk, b.root()).get(Store::Global, key());
    assert_eq!(kept.unwrap().as_deref(), Some("from b"));
}

/// REL-3, SEC-2: a project of the set that the person does not trust opens again and runs nothing of its own.
#[test]
fn rs3_rel3_sec2_a_project_of_the_set_that_is_not_trusted_runs_nothing() {
    let person = Person::new();
    let [a, b, _] = three();
    trust(&person, &[a.root()]);
    let making = || Making {
        plugins: with_a_process,
        ..Making::default()
    };
    let mut desk = Desk::start_as(&person, Some(a.root()), making());
    desk.open(b.root());
    desk.quit();
    let mut desk = Desk::start_as(&person, None, making());
    let key = desk.key_of(a.root());
    desk.program.go_to(&key);
    desk.wait("both are there", |desk| desk.built() == [true, true]);
    desk.wait("the trust of the first one is read", |desk| {
        let project = desk.project(a.root()).rt.state.project.as_ref().unwrap();
        project.trust.is_trusted()
    });
    let own = program_of(b.root());
    let refused = start(&mut desk, b.root(), command(&own, &[])).expect_err("not trusted");
    assert_eq!(refused.code, "processes.untrusted", "{refused:?}");
    assert_eq!(running(&mut desk, b.root()), 0);
    let own = program_of(a.root());
    start(&mut desk, a.root(), command(&own, &[])).expect("trusted before");
}

/// UI-8, REL-3: a directory the system opens with the program at its start (`open -a WebCyclone <directory>`) comes in front
/// of the set of the last run, one of the set comes to the front and opens once; what is not there is said, and the set is
/// there all the same. A file opens in its project of the set (U20).
#[test]
fn rs3_ui8_rel3_the_directories_of_the_system_at_the_start_open_in_front_of_the_set() {
    let projects = three();
    let [a, b, c] = [0, 1, 2].map(|at| projects[at].root());
    // The first event of a window after the start.
    let start = |path: &Path| {
        let person = Person::new();
        person.write_set(&[a, b], b);
        let mut desk = Desk::start(&person, None);
        let paths = [path.to_owned()];
        let window = &mut desk.windows[1].rt;
        window.update(move |s, _| here::opened_by_the_system(s, &paths));
        (person, desk)
    };
    let (_person, mut desk) = start(c);
    desk.wait("the third one opens", |desk| desk.windows.len() == 3);
    assert_eq!(desk.roots(), [a, b, c]);
    desk.wait("it is in front", |desk| desk.front_title() == "c");
    desk.wait("it is put together", |desk| desk.built()[2]);
    assert!(!desk.built()[0], "the one behind waits");

    let (_person, mut desk) = start(a);
    desk.wait("it is in front", |desk| desk.front_title() == "a");
    desk.wait("it is put together", |desk| desk.built() == [true, true]);
    assert_eq!(desk.roots(), [a, b], "once");

    let (_person, mut desk) = start(&b.join("nothing"));
    desk.wait("it is said", |desk| !messages(&desk.front().rt).is_empty());
    let said = messages(&desk.front().rt);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].contains("there is no such file or directory"),
        "{said:?}"
    );
    assert_eq!(desk.roots(), [a, b]);

    let (_person, mut desk) = start(&a.join("f.ts"));
    desk.wait("the file opens in its project", |desk| {
        let tabs = tabs(&desk.front().rt).1;
        desk.front_title() == "a" && tabs.as_deref() == Some("f.ts")
    });
    assert_eq!(desk.roots(), [a, b]);
}

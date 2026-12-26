//! What a person runs, in the window (R1, R2, R16, R17, docs/decisions/0201), with a terminal and programs that the tests play.

use std::{fs, path::Path};

use rune::Runtime;
use webcyclone_core::{
    api::{commands::Argument, storage::Store},
    run_configurations::{Configuration, Kind, List, Step, kept::FOLDER},
};

use super::{launch::Phase, margin::mark_key, plugin, widget, window as configurations};
use crate::{
    editor::{
        self,
        code_view::menu::{self, Line},
        menu::view as text_menu,
        test_runs::{
            runs::How,
            tests::{plays_at, with_a_terminal},
        },
    },
    palettes,
    shell::title_menu,
    testing::{
        TestProject, click, element, headless, open_file, press_keys, settle, shown_in_menu,
        type_text, wait_until,
    },
    window::{Done, State},
};

const MANIFEST: &str =
    "{\n  \"scripts\": {\n    \"build\": \"x\",\n    \"start:dev\": \"y\"\n  }\n}\n";

/// A project whose `npm` and `node` write down what they are asked.
fn project() -> TestProject {
    let project = TestProject::new()
        .file("package.json", MANIFEST)
        .file("main.js", "1;\n")
        .with_plugins(with_a_terminal, |_, _| Default::default());
    for name in ["npm", "node"] {
        plays_at(&project.root().join("bin").join(name), &[], "exit 0\n");
    }
    project
}

fn window(project: &TestProject, file: &str) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    open_file(&mut rt, file);
    rt.state.project.as_ref().unwrap().trust.set(true);
    wait_until(&mut rt, "the runs of the last time", |s| {
        matches!(s.editor.parts.runs.reading, super::Reading::Done)
    });
    settle(&mut rt, 2);
    rt
}

fn run(rt: &mut Runtime<State>, command: &'static str, args: Vec<Argument>) {
    rt.update(move |s, tx| {
        let done = editor::run(s, command, args, tx);
        assert!(matches!(done, Done::Did(Ok(()))), "{command}");
    });
    settle(rt, 2);
}

fn start(rt: &mut Runtime<State>, name: &str) {
    run(rt, plugin::START, vec![Argument::new(plugin::NAME, name)]);
}

fn caret(rt: &mut Runtime<State>, word: &'static str) {
    rt.update(move |s, _| {
        let tab = s.editor.front_mut().unwrap();
        let at = tab.snapshot.find(word).unwrap();
        tab.select(at, at);
        editor::take_focus(&mut s.editor);
        s.editor.touched();
    });
    settle(rt, 2);
}

/// The starts so far: the name of the run and how it goes.
fn launches(s: &State) -> Vec<(String, Phase)> {
    let launches = s.project.as_ref().unwrap().runs.launches.lock();
    let all = launches.all().iter();
    all.map(|it| (it.name.clone(), it.phase)).collect()
}

/// Waits until `count` runs were started and all of them are over.
fn until_over(rt: &mut Runtime<State>, count: usize) {
    wait_until(rt, "the end of the runs", move |s| {
        let all = launches(s);
        let over = all.iter().filter(|(_, it)| matches!(it, Phase::Over(_)));
        all.len() == count && over.count() == count
    });
    settle(rt, 2);
}

/// What a program of the project was asked, a line for each time.
fn asked(directory: &Path) -> Vec<String> {
    let log = fs::read_to_string(directory.join("arguments.log")).unwrap_or_default();
    log.lines().map(str::to_owned).collect()
}

fn names(s: &State) -> Vec<String> {
    let runs = s.project.as_ref().unwrap().runs.runs.lock();
    runs.list.all.iter().map(|it| it.name.clone()).collect()
}

fn selected(s: &State) -> Option<String> {
    let runs = s.project.as_ref().unwrap().runs.runs.lock();
    runs.list.selected.clone()
}

fn add(rt: &mut Runtime<State>, runs: Vec<Configuration>) {
    rt.update(|s, _| {
        let parts = &s.project.as_ref().unwrap().runs;
        parts.runs.change(|list| list.all.extend(runs));
    });
    settle(rt, 2);
}

fn command(name: &str, line: &str) -> Configuration {
    Configuration::new(name, Kind::Command { line: line.into() })
}

/// RN-02, RN-04, RN-05: the script at the caret runs with its keys and is the selected run then, which Ctrl+R runs again; with
/// none selected Ctrl+R runs the file in front, which is no run of the list.
#[test]
fn r2_rn05_the_code_at_the_caret_runs() {
    let project = project();
    let mut rt = window(&project, "package.json");
    caret(&mut rt, "start:dev");
    press_keys(&mut rt, "ctrl-shift-r");
    until_over(&mut rt, 1);
    assert_eq!(
        launches(&rt.state),
        [("start:dev".to_owned(), Phase::Over(Some(0)))]
    );
    assert_eq!(names(&rt.state), ["start:dev"]);
    press_keys(&mut rt, "ctrl-r");
    until_over(&mut rt, 2);
    assert_eq!(asked(project.root()), ["run start:dev", "run start:dev"]);

    rt.update(|s, _| {
        let parts = &s.project.as_ref().unwrap().runs;
        parts.runs.change(|list| list.selected = None);
    });
    open_file(&mut rt, "main.js");
    press_keys(&mut rt, "ctrl-r");
    until_over(&mut rt, 3);
    assert!(asked(project.root())[2].ends_with("/main.js"));
    assert_eq!(names(&rt.state), ["start:dev"]);
    assert_eq!(selected(&rt.state), None);
}

/// RN-28: tests alone do not bring the window Run, a program among the steps or in a compound does.
#[test]
fn r5_rn28_the_windows_of_a_start() {
    use super::Fills;
    let tests = |name: &str| Configuration::new(name, Kind::Tests(Default::default()));
    let compound = |name: &str, runs: &[&str]| {
        let runs = runs.iter().map(|name| (*name).to_owned()).collect();
        Configuration::new(name, Kind::Compound { runs })
    };
    let after = |step: Step, run: Configuration| Configuration {
        before: vec![step],
        ..run
    };
    let script = Step::Script {
        package: String::new(),
        script: "build".into(),
    };
    let list = List {
        all: vec![
            tests("unit"),
            command("api", "x"),
            compound("both", &["unit", "api", "both"]),
            compound("only", &["unit"]),
            after(Step::Run("api".into()), tests("late")),
            after(script, tests("built")),
        ],
        ..List::default()
    };
    let of = |name: &str| {
        let fills = Fills::of(&list, name);
        (fills.tests, fills.run)
    };
    assert_eq!(of("unit"), (true, false));
    assert_eq!(of("only"), (true, false));
    assert_eq!(of("api"), (false, true));
    for name in ["both", "late", "built"] {
        assert_eq!(of(name), (true, true), "{name}");
    }
    assert_eq!(of("none"), (false, false));
}

/// RN-06, RN-29: a run that is started again ends the one that goes on, another one runs beside it; Stop ends the last one.
#[test]
fn r1_rn06_a_run_is_stopped() {
    let project = project();
    let mut rt = window(&project, "main.js");
    add(
        &mut rt,
        vec![
            command("long", "exec sleep 60"),
            command("other", "exec sleep 61"),
        ],
    );
    let phases = |s: &State| -> Vec<bool> {
        let all = launches(s).into_iter();
        all.map(|(_, phase)| phase == Phase::Running).collect()
    };
    start(&mut rt, "long");
    wait_until(&mut rt, "the first one", |s| phases(s) == [true]);
    start(&mut rt, "long");
    wait_until(&mut rt, "the second one", |s| phases(s) == [false, true]);
    start(&mut rt, "other");
    wait_until(&mut rt, "both", |s| phases(s) == [false, true, true]);
    press_keys(&mut rt, "cmd-f2");
    wait_until(&mut rt, "the end", |s| phases(s) == [false, true, false]);
    press_keys(&mut rt, "cmd-f2");
    until_over(&mut rt, 3);
    let stopped = {
        let launches = rt.state.project.as_ref().unwrap().runs.launches.lock();
        launches.all().iter().all(|it| it.is_stopped)
    };
    assert!(stopped);
}

/// RN-16, RN-17: the steps come first, one after another, and a step that fails keeps the run from starting; a compound starts
/// its runs side by side.
#[test]
fn r17_rn16_rn17_the_steps_and_the_compound() {
    let project = project();
    let mut rt = window(&project, "main.js");
    let step = |name: &str| Step::Run(name.to_owned());
    let script = Step::Script {
        package: String::new(),
        script: "build".into(),
    };
    add(
        &mut rt,
        vec![
            command("one", "echo one >> order"),
            command("bad", "exit 3"),
            Configuration {
                before: vec![step("one"), script],
                ..command("two", "echo two >> order")
            },
            Configuration {
                before: vec![step("bad")],
                ..command("never", "echo never >> order")
            },
            Configuration::new(
                "both",
                Kind::Compound {
                    runs: vec!["one".into(), "two".into()],
                },
            ),
        ],
    );
    start(&mut rt, "two");
    until_over(&mut rt, 3);
    let order = || fs::read_to_string(project.root().join("order")).unwrap();
    assert_eq!(order(), "one\ntwo\n");
    assert_eq!(asked(project.root()), ["run build"]);
    start(&mut rt, "never");
    until_over(&mut rt, 5);
    assert_eq!(order(), "one\ntwo\n");
    let last = launches(&rt.state).pop().unwrap();
    assert_eq!(last, ("bad".to_owned(), Phase::Over(Some(3))));
    start(&mut rt, "both");
    until_over(&mut rt, 9);
    assert_eq!(order().matches("two").count(), 2);
}

/// RN-07, RN-14: the runs are there the next time; a shared one is a file of the project, and what somebody else writes there
/// comes into the list.
#[test]
fn r16_rn14_the_runs_are_there_the_next_time() {
    let project = project();
    let file = project.root().join(FOLDER).join("shared.toml");
    {
        let mut rt = window(&project, "main.js");
        let shared = Configuration {
            is_shared: true,
            ..command("shared", "ls")
        };
        add(&mut rt, vec![command("own", "pwd"), shared]);
        rt.update(|s, _| {
            let parts = &s.project.as_ref().unwrap().runs;
            parts.runs.change(|list| list.selected = Some("own".into()));
        });
        let there = file.clone();
        wait_until(&mut rt, "the file", move |_| there.is_file());
        settle(&mut rt, 5);
        let storage = rt.state.project.as_ref().unwrap().runs.host.storage.clone();
        wait_until(&mut rt, "the runs are kept", |_| {
            let kept = storage.get(Store::Project, super::kept::KEY.into());
            matches!(kept, Ok(Some(text)) if text.contains("selected"))
        });
        let closing = rt.state.project.as_ref().unwrap().close();
        futures_lite::future::block_on(closing);
    }
    let mut rt = window(&project, "main.js");
    assert_eq!(names(&rt.state), ["own", "shared"]);
    assert_eq!(selected(&rt.state).as_deref(), Some("own"));

    let new = project.root().join(FOLDER).join("new.toml");
    fs::write(&new, "name = \"new\"\nkind = \"npm\"\nscript = \"build\"\n").unwrap();
    fs::remove_file(&file).unwrap();
    let watcher = &rt.state.project.as_ref().unwrap().watcher;
    watcher.saw(&new, true);
    watcher.saw(&file, true);
    wait_until(&mut rt, "the new run", |s| names(s) == ["own", "new"]);
}

/// SEC-2: in a project that is not trusted nothing runs.
#[test]
fn r1_sec2_an_untrusted_project_runs_nothing() {
    let project = project();
    let mut rt = window(&project, "package.json");
    rt.state.project.as_ref().unwrap().trust.set(false);
    caret(&mut rt, "build");
    press_keys(&mut rt, "ctrl-shift-r");
    until_over(&mut rt, 1);
    assert_eq!(launches(&rt.state)[0].1, Phase::Over(None));
    assert!(asked(project.root()).is_empty());
}

/// RN-01, RN-07: the widget has the selected run with its state; its menu has the file in front and every run, the menu of
/// three dots keeps a temporary run and takes one away; Stop is there while something runs.
#[test]
fn r1_rn01_the_widget_of_the_title_bar() {
    let project = project();
    let mut rt = window(&project, "main.js");
    let name = |rt: &Runtime<State>| element(rt, widget::SELECTED).label.unwrap_or_default();
    assert_eq!(name(&rt), "Current File");
    assert!(rt.find(widget::STOP).is_none());
    let in_a_folder = Configuration {
        folder: "Services".into(),
        ..command("api", "exec sleep 60")
    };
    add(&mut rt, vec![command("one", "exit 0"), in_a_folder]);
    let titles = |rt: &Runtime<State>| shown_in_menu(title_menu::lines(&rt.state).unwrap());
    click(&mut rt, widget::SELECTED);
    settle(&mut rt, 2);
    let all = [
        "Current File",
        "—",
        "one",
        "Services ▸ api",
        "—",
        "Edit Configurations…",
    ];
    assert_eq!(titles(&rt), all);
    click(&mut rt, &title_menu::item_key("runs-select:one"));
    settle(&mut rt, 2);
    assert_eq!(name(&rt), "one");
    click(&mut rt, widget::RUN);
    until_over(&mut rt, 1);

    rt.update(|s, _| {
        let parts = &s.project.as_ref().unwrap().runs;
        parts
            .runs
            .change(|list| list.of_the_code(command("temporary", "exec sleep 61")));
    });
    settle(&mut rt, 2);
    click(&mut rt, widget::RUN);
    wait_until(&mut rt, "the program", |s| {
        launches(s)
            .last()
            .is_some_and(|(_, it)| *it == Phase::Running)
    });
    settle(&mut rt, 2);
    assert_eq!(name(&rt), "temporary, running");
    start(&mut rt, "api");
    wait_until(&mut rt, "both", |s| {
        let all = launches(s);
        all.iter().filter(|(_, it)| *it == Phase::Running).count() == 2
    });
    settle(&mut rt, 2);
    click(&mut rt, widget::STOP);
    settle(&mut rt, 2);
    assert_eq!(titles(&rt), ["api", "temporary", "—", "Stop All"]);
    click(&mut rt, &title_menu::item_key("runs-end-all"));
    until_over(&mut rt, 3);
    assert!(rt.find(widget::STOP).is_none());

    click(&mut rt, widget::MORE);
    settle(&mut rt, 2);
    click(&mut rt, &title_menu::item_key("runs-save"));
    settle(&mut rt, 2);
    let is_temporary = |s: &State| {
        let runs = s.project.as_ref().unwrap().runs.runs.lock();
        runs.list.get("temporary").map(|run| run.is_temporary)
    };
    assert_eq!(is_temporary(&rt.state), Some(false));
    click(&mut rt, widget::MORE);
    settle(&mut rt, 2);
    click(&mut rt, &title_menu::item_key("runs-delete"));
    settle(&mut rt, 2);
    assert_eq!(is_temporary(&rt.state), None);
    assert_eq!(names(&rt.state), ["one", "api"]);
}

/// RN-09: in the smallest window of the program the dialog is whole, its buttons too.
#[test]
fn r3_rn09_the_window_of_the_runs_fits_a_small_window() {
    let project = project();
    let mut rt = window(&project, "main.js");
    let (width, height) = crate::window::MIN_SIZE;
    rt.set_viewport((width, height), 2.);
    add(&mut rt, vec![command("one", "exit 0")]);
    run(&mut rt, plugin::EDIT, Vec::new());
    settle(&mut rt, 60);
    let card = element(&rt, configurations::CARD).rect;
    assert!(card[0] > 0. && card[0] + card[2] < width, "{card:?}");
    assert!(card[1] > 0. && card[1] + card[3] < height, "{card:?}");
    for key in [
        configurations::OK,
        configurations::CANCEL,
        configurations::TEMPLATES,
    ] {
        let button = element(&rt, key).rect;
        assert!(
            button[0] >= card[0] && button[0] + button[2] <= card[0] + card[2],
            "{key}: {button:?}"
        );
        assert!(
            button[1] >= card[1] && button[1] + button[3] <= card[1] + card[3],
            "{key}: {button:?}"
        );
    }
}

/// RN-09–RN-12: a run is made in the window: its kind, a script of the `package.json`, variables, a step before it; Cancel
/// forgets what was typed, OK keeps it, and a name that two runs have is told.
#[test]
fn r3_rn09_the_window_of_the_runs() {
    let project = project();
    let mut rt = window(&project, "main.js");
    add(&mut rt, vec![command("one", "exit 0")]);
    // The form is longer than the window.
    let reach = |rt: &mut Runtime<State>, key: String| {
        rt.update(move |_, tx| tx.scroll_into_view(key));
        settle(rt, 2);
    };
    let types = |rt: &mut Runtime<State>, field: &str, words: &'static str| {
        reach(rt, configurations::field_key(field));
        rt.click(&configurations::field_key(field));
        settle(rt, 1);
        type_text(rt, words);
        settle(rt, 1);
    };
    run(&mut rt, plugin::EDIT, Vec::new());
    assert!(rt.find(&configurations::row_key(0)).is_some());
    click(&mut rt, &configurations::add_key("npm"));
    settle(&mut rt, 2);
    for name in ["build", "start:dev"] {
        assert!(
            rt.find(&configurations::script_key(name)).is_some(),
            "{name}"
        );
    }
    click(&mut rt, configurations::CANCEL);
    settle(&mut rt, 2);
    assert!(rt.find(configurations::CARD).is_none());
    assert_eq!(names(&rt.state), ["one"]);

    run(&mut rt, plugin::EDIT, Vec::new());
    click(&mut rt, &configurations::add_key("npm"));
    settle(&mut rt, 2);
    click(&mut rt, &configurations::script_key("start:dev"));
    settle(&mut rt, 2);
    types(&mut rt, "environment", "PORT=3000");
    types(&mut rt, "arguments", "--watch");
    reach(&mut rt, configurations::other_key("one"));
    click(&mut rt, &configurations::other_key("one"));
    settle(&mut rt, 2);
    types(&mut rt, "name", "x");
    click(&mut rt, configurations::OK);
    settle(&mut rt, 2);
    assert!(rt.find(configurations::CARD).is_none());
    let made = {
        let runs = rt.state.project.as_ref().unwrap().runs.runs.lock();
        runs.list.all[1].clone()
    };
    assert_eq!(made.name, "start:devx");
    assert_eq!(made.environment, [("PORT".to_owned(), "3000".to_owned())]);
    assert_eq!(made.before, [Step::Run("one".into())]);
    let Kind::Npm {
        script, arguments, ..
    } = &made.kind
    else {
        panic!("{made:?}");
    };
    assert_eq!(
        (script.as_str(), arguments.as_str()),
        ("start:dev", "--watch")
    );

    run(&mut rt, plugin::EDIT, Vec::new());
    click(&mut rt, &configurations::row_key(1));
    settle(&mut rt, 2);
    rt.click(&configurations::field_key("name"));
    settle(&mut rt, 1);
    rt.update(|s, _| {
        let window = s.editor.parts.runs.window.as_mut().unwrap();
        window.draft.all[1].name = "one".into();
    });
    settle(&mut rt, 2);
    click(&mut rt, configurations::OK);
    settle(&mut rt, 2);
    assert!(rt.find(configurations::WRONG).is_some());
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);
    assert_eq!(names(&rt.state), ["one", "start:devx"]);
}

/// RN-11, RN-17: a run that gets another name keeps its place in the compound; only tests are measured, and nothing debugs a
/// line of the shell.
#[test]
fn r17_rn17_a_compound_follows_the_name_of_a_run() {
    let project = project();
    let mut rt = window(&project, "main.js");
    let both = Kind::Compound {
        runs: vec!["one".into()],
    };
    let runs = vec![command("one", "exit 0"), Configuration::new("all", both)];
    add(&mut rt, runs);
    run(&mut rt, plugin::EDIT, Vec::new());
    click(&mut rt, &configurations::row_key(0));
    settle(&mut rt, 2);
    rt.click(&configurations::field_key("name"));
    settle(&mut rt, 1);
    type_text(&mut rt, "x");
    settle(&mut rt, 1);
    click(&mut rt, configurations::OK);
    settle(&mut rt, 2);
    let list = {
        let runs = rt.state.project.as_ref().unwrap().runs.runs.lock();
        runs.list.clone()
    };
    assert_eq!(names(&rt.state), ["onex", "all"]);
    let all = &list.all[1].kind;
    assert!(
        matches!(all, Kind::Compound { runs } if runs == &["onex"]),
        "{all:?}"
    );

    use super::margin::Does;
    let line = &list.all[0].kind;
    assert!(Does::Start(How::Run).fits(line) && Does::Modify.fits(line));
    assert!(!Does::Start(How::Debug).fits(line) && !Does::Start(How::Cover).fits(line));
}

/// RN-25: a script has an arrow: a press runs it, its color says how it went, the right button has the rest; an edit moves it.
#[test]
fn r4_rn25_the_arrow_of_a_script() {
    let project = project();
    let mut rt = window(&project, "package.json");
    let label = |rt: &Runtime<State>, line: usize| {
        let label = element(rt, &mark_key(line)).label.clone();
        label.unwrap()
    };
    assert!(rt.find(&mark_key(1)).is_none());
    assert_eq!(label(&rt, 2), "Run “build”");
    click(&mut rt, &mark_key(2));
    until_over(&mut rt, 1);
    assert_eq!(selected(&rt.state).as_deref(), Some("build"));
    assert_eq!(label(&rt, 2), "Run “build”: passed the last time");
    assert_eq!(label(&rt, 3), "Run “start:dev”");
    plays_at(&project.root().join("bin/npm"), &[], "exit 1\n");
    click(&mut rt, &mark_key(2));
    until_over(&mut rt, 2);
    assert_eq!(label(&rt, 2), "Run “build”: failed the last time");
    assert_eq!(asked(project.root()), ["run build", "run build"]);

    let (x, y) = rt.find(&mark_key(3)).unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt, 2);
    let lines = menu::opened(&rt.state).unwrap().lines.iter();
    let titles = lines.map(|line| match line {
        Line::Item(item) => item.title.clone(),
        _ => "—".to_owned(),
    });
    let expected = [
        "Run “start:dev”",
        "Debug “start:dev”",
        "—",
        "Modify Run Configuration…",
    ];
    assert_eq!(titles.collect::<Vec<_>>(), expected);
    click(&mut rt, &menu::item_key(2));
    settle(&mut rt, 2);
    // It is a run of the list when the person says OK.
    assert_eq!(names(&rt.state), ["build"]);
    click(&mut rt, configurations::OK);
    settle(&mut rt, 2);
    assert_eq!(names(&rt.state), ["build", "start:dev"]);

    rt.update(|s, _| {
        let tab = s.editor.front_mut().unwrap();
        tab.select(0, 0);
        editor::take_focus(&mut s.editor);
    });
    type_text(&mut rt, "\n");
    settle(&mut rt, 2);
    assert_eq!(label(&rt, 4), "Run “start:dev”");
    assert!(rt.find(&mark_key(2)).is_none());
}

/// RN-05: the menu of the text names what is at the caret, and has nothing where nothing runs; the commands of a row of the window
/// Project run what the row is.
#[test]
fn r2_rn05_the_menus_name_what_runs() {
    let project = project();
    let mut rt = window(&project, "package.json");
    let menu_at = |rt: &mut Runtime<State>, word: &'static str| {
        caret(rt, word);
        rt.update(|s, _| {
            let tab = s.editor.front().unwrap().id;
            text_menu::open(s, tab, (200., 100.));
        });
        settle(rt, 2);
        let lines = {
            let open = rt.state.editor.parts.menu.open.as_ref().unwrap();
            shown_in_menu(open.lines())
        };
        press_keys(rt, "escape");
        settle(rt, 2);
        let is_of_ours = |line: &String| {
            let own = ["Run “", "Debug “", "Modify Run", "More Run"];
            own.iter().any(|start| line.starts_with(start))
        };
        lines.into_iter().filter(is_of_ours).collect::<Vec<_>>()
    };
    assert_eq!(
        menu_at(&mut rt, "start:dev"),
        [
            "Run “start:dev”",
            "Debug “start:dev”",
            "Modify Run Configuration…"
        ]
    );
    assert!(menu_at(&mut rt, "scripts").is_empty());

    let row = |path: &str| vec![Argument::new(plugin::ELEMENT, path)];
    run(&mut rt, plugin::RUN_ROW, row("main.js"));
    until_over(&mut rt, 1);
    assert_eq!(names(&rt.state), ["main.js"]);
    rt.update(move |s, tx| {
        let args = vec![Argument::new(plugin::ELEMENT, "notes.txt")];
        let done = editor::run(s, plugin::RUN_ROW, args, tx);
        assert!(matches!(done, Done::Did(Err(_))));
    });
    run(&mut rt, plugin::MODIFY_ROW, row("main.js"));
    assert!(rt.find(configurations::CARD).is_some());
    click(&mut rt, configurations::OK);
    settle(&mut rt, 2);
    assert_eq!(names(&rt.state), ["main.js"]);
}

/// RN-13, RN-15: a template is where every new run of its kind begins; a run of WebStorm is shown as its file has it, and a
/// change makes it a run of the person, which the file does not take back.
#[test]
fn r16_rn13_rn15_the_templates_and_the_runs_of_webstorm() {
    let of_webstorm = "<component name=\"ProjectRunConfigurationManager\"><configuration name=\"dev\" \
        type=\"js.build_tools.npm\"><scripts><script value=\"start:dev\" /></scripts></configuration></component>";
    let project = project().file(".idea/runConfigurations/dev.xml", of_webstorm);
    let mut rt = window(&project, "package.json");
    assert_eq!(names(&rt.state), ["dev"]);
    let types = |rt: &mut Runtime<State>, field: &str, words: &'static str| {
        rt.click(&configurations::field_key(field));
        settle(rt, 1);
        type_text(rt, words);
        settle(rt, 1);
    };
    run(&mut rt, plugin::EDIT, Vec::new());
    assert!(rt.find(configurations::NOTE).is_some());
    assert!(rt.find(configurations::REMOVE).is_none());
    click(&mut rt, configurations::TEMPLATES);
    settle(&mut rt, 2);
    assert!(rt.find(&configurations::add_key("npm")).is_none());
    // The second one is the one of npm.
    click(&mut rt, &configurations::row_key(1));
    settle(&mut rt, 2);
    assert!(rt.find(&configurations::field_key("name")).is_none());
    types(&mut rt, "environment", "PORT=3000");
    click(&mut rt, configurations::OK);
    settle(&mut rt, 2);
    let list = |rt: &Runtime<State>| {
        let runs = rt.state.project.as_ref().unwrap().runs.runs.lock();
        runs.list.clone()
    };
    let now = list(&rt);
    let kinds: Vec<&str> = now.templates.iter().map(|it| it.kind.id()).collect();
    assert_eq!(kinds, ["npm"], "the others say nothing");
    assert!(now.all[0].is_of_webstorm);
    caret(&mut rt, "build");
    run(&mut rt, plugin::RUN_HERE, Vec::new());
    until_over(&mut rt, 1);
    let made = list(&rt).get("build").unwrap().environment.clone();
    assert_eq!(made, [("PORT".to_owned(), "3000".to_owned())]);

    run(&mut rt, plugin::EDIT, Vec::new());
    click(&mut rt, &configurations::row_key(0));
    settle(&mut rt, 2);
    types(&mut rt, "arguments", "--watch");
    click(&mut rt, configurations::OK);
    settle(&mut rt, 2);
    assert!(!list(&rt).all[0].is_of_webstorm);
    fs::write(project.root().join(".idea/runConfigurations/x.xml"), "").unwrap();
    settle(&mut rt, 30);
    let own = list(&rt).get("dev").unwrap().clone();
    assert!(matches!(own.kind, Kind::Npm { arguments, .. } if arguments == "--watch"));
}

/// RN-19: the macros are the file in front and the root; what is none of them is the shell's. A run that asks starts with the
/// answer.
#[test]
fn r17_rn19_the_macros_of_a_run() {
    let project = project();
    let mut rt = window(&project, "main.js");
    // What the person types is not looked through: the quotes keep it from the shell.
    let line = "echo $FileName$ '$HOME$' '$Prompt$' > said; test $$ -gt 0";
    add(
        &mut rt,
        vec![
            command("file", "echo $FileRelativePath$ $FileExt$ > said"),
            command("asks", line),
        ],
    );
    let said = || fs::read_to_string(project.root().join("said")).unwrap_or_default();
    start(&mut rt, "file");
    until_over(&mut rt, 1);
    assert_eq!(said(), "main.js js\n");
    start(&mut rt, "asks");
    wait_until(&mut rt, "the question", |s| s.palettes.open.is_some());
    assert_eq!(launches(&rt.state).len(), 1);
    type_text(&mut rt, "$FileName$ it");
    press_keys(&mut rt, "enter");
    until_over(&mut rt, 2);
    assert_eq!(said(), "main.js $HOME$ $FileName$ it\n");
    assert_eq!(launches(&rt.state)[1].1, Phase::Over(Some(0)));
}

/// RN-22: a run that is marked starts with the project, and in a project that nobody trusts not before that.
#[test]
fn r17_rn22_the_runs_that_start_with_the_project() {
    let project = project();
    {
        let mut rt = window(&project, "main.js");
        add(
            &mut rt,
            vec![command("one", "exit 0"), command("two", "exit 0")],
        );
        run(&mut rt, plugin::EDIT, Vec::new());
        click(&mut rt, &configurations::row_key(1));
        settle(&mut rt, 2);
        click(&mut rt, configurations::AT_START);
        click(&mut rt, configurations::OK);
        settle(&mut rt, 2);
        assert!(
            launches(&rt.state).is_empty(),
            "the project is open already"
        );
        let storage = rt.state.project.as_ref().unwrap().runs.host.storage.clone();
        wait_until(&mut rt, "it is kept", |_| {
            let kept = storage.get(Store::Project, super::kept::KEY.into());
            matches!(kept, Ok(Some(text)) if text.contains("at-start"))
        });
        let closing = rt.state.project.as_ref().unwrap().close();
        futures_lite::future::block_on(closing);
    }
    let mut rt = headless(State::opening(project.startup(), None), false);
    open_file(&mut rt, "main.js");
    wait_until(&mut rt, "the runs of the last time", |s| {
        matches!(s.editor.parts.runs.reading, super::Reading::Done)
    });
    settle(&mut rt, 20);
    assert!(launches(&rt.state).is_empty());
    rt.state.project.as_ref().unwrap().trust.set(true);
    until_over(&mut rt, 1);
    assert_eq!(launches(&rt.state)[0].0, "two");
}

/// RN-27: Run Anything has the runs, the scripts and the typed line; Enter runs the row, Shift+Enter debugs it, and a line is
/// among the recent ones the next time.
#[test]
fn r15_rn27_run_anything() {
    let project = project();
    let mut rt = window(&project, "main.js");
    add(&mut rt, vec![command("api", "exit 0")]);
    let open = |rt: &mut Runtime<State>| {
        run(rt, plugin::RUN_ANYTHING, Vec::new());
        wait_until(rt, "the scripts", |s| {
            let labels = palettes::labels(s);
            labels.iter().any(|label| label == "npm run build")
        });
    };
    open(&mut rt);
    assert_eq!(
        palettes::labels(&rt.state),
        ["api", "npm run build", "npm run start:dev"]
    );
    type_text(&mut rt, "start");
    settle(&mut rt, 2);
    assert_eq!(palettes::labels(&rt.state), ["npm run start:dev", "start"]);
    press_keys(&mut rt, "enter");
    until_over(&mut rt, 1);
    assert_eq!(asked(project.root()), ["run start:dev"]);
    assert_eq!(selected(&rt.state).as_deref(), Some("start:dev"));

    open(&mut rt);
    type_text(&mut rt, "echo hi > said");
    settle(&mut rt, 2);
    press_keys(&mut rt, "enter");
    until_over(&mut rt, 2);
    let said = fs::read_to_string(project.root().join("said")).unwrap();
    assert_eq!(said, "hi\n");
    assert_eq!(names(&rt.state), ["api", "start:dev"], "a line is no run");
    open(&mut rt);
    assert_eq!(palettes::labels(&rt.state)[0], "echo hi > said");
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);
    assert!(rt.state.palettes.open.is_none());
}

/// RN-88, RN-90: what runs the files and the scripts is chosen in a list, and the next start takes it.
#[test]
fn r18_rn90_the_choice_of_a_runtime() {
    let project = project();
    let mut rt = window(&project, "main.js");
    let open = |rt: &mut Runtime<State>| {
        let runner = &rt.state.project.as_ref().unwrap().runner;
        let shown = runner.execute_by_person(plugin::CHOOSE_RUNTIME.into(), Vec::new());
        shown.unwrap();
        wait_until(rt, "the list", |s| {
            palettes::labels(s).iter().any(|label| label == "pnpm")
        });
    };
    open(&mut rt);
    let labels = palettes::labels(&rt.state);
    assert_eq!(labels[0], "The first Node.js that your shell finds");
    assert!(
        labels
            .iter()
            .any(|label| label == "By the lock file of the project")
    );
    let at = labels.iter().position(|label| label == "pnpm").unwrap();
    rt.update(move |s, tx| palettes::choose(s, at, tx));
    wait_until(&mut rt, "the setting", |s| {
        let settings = &s.project.as_ref().unwrap().settings;
        editor::code_view::settings::choice(settings, plugin::MANAGER) == "pnpm"
    });
    // The program is one that the test plays.
    plays_at(&project.root().join("bin/pnpm"), &[], "exit 0\n");
    open_file(&mut rt, "package.json");
    settle(&mut rt, 2);
    click(&mut rt, &mark_key(2));
    until_over(&mut rt, 1);
    assert_eq!(launches(&rt.state)[0].1, Phase::Over(Some(0)));
    assert_eq!(asked(project.root()), ["run build"]);
}

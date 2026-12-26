//! The tests of the project in the window (R13, R14, R23, R25, docs/decisions/0204), with a program that plays Jest: it says
//! through the file of the reporter what a test gives it, and keeps the arguments it got.

use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::PermissionsExt as _,
    path::Path,
    sync::{Arc, Mutex},
};

use rune::Runtime;
use webcyclone_core::{
    Registry, TrustLevel,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        commands::Argument,
        errors::ApiError,
        languages::{DocumentSymbol, SymbolKind},
        manifest::{Manifest, StringResource},
        processes::ProcessCommand,
        terminal_handler::TerminalHandler,
        terminals::TerminalProvider,
        text::{Position, Range},
        values::Value,
    },
    test_runs::{Counts, State as Went},
};

use super::{
    margin::coverage_key,
    plugin::{self, WINDOW},
    runs::Run,
    shown::Line,
    view::{OUTPUT, STATUS, TREE, line_key, row_key},
};
use crate::{
    editor::{
        self,
        code_view::menu,
        language::sample::{Answers, SampleLanguage},
        runs::{self, margin::mark_key},
    },
    navigation::{STRUCTURE, STRUCTURE_RUN},
    testing::{
        TestProject, click, element, headless, open_file, press_keys, rect, settle, wait_until,
    },
    tool_windows,
    window::{Done, State},
};

const TEXT: &str = "describe('Shop', () => {\n  it('adds', () => {});\n  it('fails', () => {\n    \
                    expect(1).toBe(2);\n  });\n});\nit('alone', () => {});\n";

/// Plays Jest: `events` with `ROOT` for the directory of the run, then the lines that it writes itself.
fn jest(root: &Path, events: &[&str], rest: &str) {
    plays(root, "jest", events, rest);
}

/// Plays a program of `node_modules/.bin`.
fn plays(root: &Path, name: &str, events: &[&str], rest: &str) {
    plays_at(&root.join("node_modules/.bin").join(name), events, rest);
}

/// Plays a program: it keeps its arguments, says `events`, then does the rest.
pub(in crate::editor) fn plays_at(program: &Path, events: &[&str], rest: &str) {
    let mut script = String::from(
        "#!/bin/sh\necho \"$@\" >> arguments.log\nsay() { printf '%s\\n' \"$1\" | sed \"s#ROOT#$PWD#g\" >> \"$WEBCYCLONE_TESTS\"; }\n",
    );
    for event in events {
        script += &format!("say '{event}'\n");
    }
    script += rest;
    fs::create_dir_all(program.parent().unwrap()).unwrap();
    fs::write(program, script).unwrap();
    fs::set_permissions(program, fs::Permissions::from_mode(0o755)).unwrap();
}

const EVENTS: [&str; 5] = [
    r#"{"is":"file","file":"ROOT/shop.test.ts","state":"running"}"#,
    r#"{"is":"test","file":"ROOT/shop.test.ts","names":["Shop","adds"],"state":"passed","ms":3,"line":2}"#,
    r#"{"is":"test","file":"ROOT/shop.test.ts","names":["Shop","fails"],"state":"failed","ms":5,"line":3,"failures":[{"message":"expected 2","stack":"Error: expected 2\n    at Object.<anonymous> (shop.test.ts:4:15)","expected":"2","actual":"1"}]}"#,
    r#"{"is":"test","file":"ROOT/shop.test.ts","names":["alone"],"state":"skipped","line":7}"#,
    r#"{"is":"file","file":"ROOT/shop.test.ts","state":"failed","ms":20,"output":"from the file"}"#,
];

fn project() -> TestProject {
    let project = TestProject::new()
        .file("package.json", r#"{ "devDependencies": { "jest": "29" } }"#)
        .file("shop.test.ts", TEXT);
    jest(project.root(), &EVENTS, "echo written\nexit 1\n");
    project
}

/// The window with the file of the tests in front, trusted or not.
fn window(project: &TestProject, is_trusted: bool) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    open_file(&mut rt, "shop.test.ts");
    wait_until(&mut rt, "the real root", |s| {
        s.project.as_ref().unwrap().paths.real_root().is_some()
    });
    rt.state.project.as_ref().unwrap().trust.set(is_trusted);
    wait_until(&mut rt, "the tests of the text", |s| {
        s.editor.front().unwrap().parts.test_runs.has_marks()
    });
    settle(&mut rt, 2);
    rt
}

fn run(rt: &mut Runtime<State>, command: &'static str) {
    run_with(rt, command, Vec::new());
}

fn run_with(rt: &mut Runtime<State>, command: &'static str, args: Vec<Argument>) {
    rt.update(move |s, tx| {
        let done = editor::run(s, command, args, tx);
        assert!(matches!(done, Done::Did(Ok(()))), "{command}");
    });
    settle(rt, 2);
}

fn shown(s: &State) -> Option<Run> {
    let list = s.project.as_ref()?.tests.runs.lock();
    list.shown().cloned()
}

/// Waits until the run that is newer than `after` is over, and draws it.
fn until_over(rt: &mut Runtime<State>, after: u64) -> Run {
    wait_until(rt, "the end of the run", move |s| {
        shown(s).is_some_and(|run| run.id > after && run.is_over())
    });
    settle(rt, 3);
    shown(&rt.state).unwrap()
}

/// The arguments of each run so far.
fn asked(project: &TestProject) -> Vec<String> {
    let log = fs::read_to_string(project.root().join("arguments.log")).unwrap_or_default();
    log.lines().map(str::to_owned).collect()
}

/// The names in the rows of the tree, with how they went.
fn rows(rt: &Runtime<State>) -> Vec<String> {
    let run = shown(&rt.state).unwrap();
    let own = rt.state.editor.parts.test_runs.shown.borrow();
    let rows = own.rows.iter().map(|row| {
        let node = run.results.node(row.node).unwrap();
        let name = node.names.last().map_or("the file", String::as_str);
        format!("{name} {:?}", run.results.state(row.node))
    });
    rows.collect()
}

fn selected(rt: &Runtime<State>) -> Option<String> {
    let run = shown(&rt.state)?;
    let own = rt.state.editor.parts.test_runs.shown.borrow();
    let node = run.results.node(own.selected?)?;
    Some(node.names.join(" "))
}

/// R3: a name of a test is kept in a run as a text, with what only the run knows of it.
#[test]
fn r3_the_name_of_a_test_in_a_run() {
    use webcyclone_core::test_runs::Part;
    let text = |text: &str| Part::Text(text.into());
    for (parts, name) in [
        (vec![text("adds")], "adds"),
        (
            vec![text("adds "), Part::Any, text(" and "), Part::Any],
            "adds * and *",
        ),
        (vec![text("a*b\\c")], "a\\*b\\\\c"),
    ] {
        assert_eq!(super::name_of(&parts), name);
        assert_eq!(super::parts_of(name), parts);
    }
}

/// RN-68, RN-37: the arrow stands after the number of its line, so a press on the number sets a breakpoint there and runs
/// nothing.
#[test]
fn r13_rn68_the_arrow_of_a_test_stands_after_the_number() {
    let project = project();
    let mut rt = window(&project, true);
    let id = rt.state.editor.front().unwrap().id;
    let [left, ..] = rect(&rt, &format!("editor-gutter-{id}"));
    let digits = 3. * rune::text::advance("0", rt.state.code_font.style());
    let [arrow, top, _, height] = rect(&rt, &mark_key(1));
    assert!(arrow > left + digits, "{arrow} {left} {digits}");
    let (x, y) = (left + digits - 4., top + height / 2.);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt, 2);
    let debugger = &rt.state.project.as_ref().unwrap().debugger;
    let lines: Vec<u32> = (debugger.breakpoints.lock().all().iter())
        .map(|it| it.line)
        .collect();
    assert_eq!(lines, [1]);
    assert!(!project.root().join("arguments.log").exists());
}

/// RN-68: a press on the arrow of a test runs it alone, by its names; then the arrows say how the tests went. The keys run
/// the one at the caret.
#[test]
fn r13_rn68_the_arrow_of_a_test_runs_it() {
    let project = project();
    let mut rt = window(&project, true);
    for line in [0, 1, 2, 6] {
        assert!(rt.find(&mark_key(line)).is_some(), "{line}");
    }
    assert!(rt.find(&mark_key(3)).is_none());
    click(&mut rt, &mark_key(1));
    let first = until_over(&mut rt, 0);
    assert_eq!(first.title, "adds");
    let expected = "--testNamePattern=^Shop adds$ --runTestsByPath";
    assert!(
        asked(&project)[0].contains(expected),
        "{:?}",
        asked(&project)
    );
    let counts = Counts {
        passed: 1,
        failed: 1,
        ignored: 1,
        ..Counts::default()
    };
    assert_eq!(first.results.counts(None), counts);
    let went = |rt: &Runtime<State>| {
        let tab = rt.state.editor.front().unwrap();
        tab.parts.test_runs.went.to_vec()
    };
    let states = [Went::Failed, Went::Passed, Went::Failed, Went::Skipped];
    assert_eq!(went(&rt), states.map(Some));

    rt.update(|s, _| {
        let tab = s.editor.front_mut().unwrap();
        let start = TEXT.find("expect").unwrap();
        tab.edit.set_selection(start, start);
        editor::take_focus(&mut s.editor);
        s.editor.touched();
    });
    settle(&mut rt, 2);
    press_keys(&mut rt, "ctrl-shift-r");
    let second = until_over(&mut rt, first.id);
    assert_eq!(second.title, "fails");
    assert!(asked(&project)[1].contains("^Shop fails$"));
}

/// N37, NV-87: the menu of a row of the window Structure runs the test that its symbol is.
#[test]
fn n37_nv87_a_test_runs_from_its_row_in_structure() {
    let project = project();
    let mut rt = window(&project, true);
    let symbol = |name: &str, depth: u32, line: u32, end: u32| DocumentSymbol {
        name: name.into(),
        detail: None,
        kind: SymbolKind::Function,
        depth,
        range: Range::new(Position::new(line, depth * 2), Position::new(end, 2)),
        selection: Range::at(Position::new(line, depth * 2)),
    };
    let symbols = vec![symbol("Shop", 0, 0, 5), symbol("fails", 1, 2, 4)];
    let language = SampleLanguage::new(Answers {
        symbols: [("shop.test.ts".to_owned(), symbols)].into(),
        ..Answers::default()
    });
    let registry = rt.state.project.as_ref().unwrap().registry.clone();
    language.register(&registry).expect("the provider");
    press_keys(&mut rt, "cmd-7");
    let fails = tool_windows::row_key(STRUCTURE, "Function:Shop\0Function:fails");
    let deadline = std::time::Instant::now() + crate::testing::WAIT;
    while rt.find(&fails).is_none() && std::time::Instant::now() < deadline {
        settle(&mut rt, 1);
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
    let (x, y) = rt.find(&fails).expect("the row");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt, 6);
    click(
        &mut rt,
        &tool_windows::menu_item_key(STRUCTURE, STRUCTURE_RUN),
    );
    until_over(&mut rt, 0);
    let asked = asked(&project);
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0].contains("^Shop fails$"), "{asked:?}");
}

/// R13: the program reads the disk, so what was typed is there before it starts.
#[test]
fn r13_what_is_typed_is_saved_before_the_run() {
    let project = project();
    jest(project.root(), &EVENTS, "cp shop.test.ts seen.txt\n");
    let mut rt = window(&project, true);
    rt.update(|s, _| {
        editor::take_focus(&mut s.editor);
    });
    settle(&mut rt, 1);
    crate::testing::type_text(&mut rt, "// typed\n");
    settle(&mut rt, 2);
    run(&mut rt, plugin::RUN_FILE);
    until_over(&mut rt, 0);
    let seen = fs::read_to_string(project.root().join("seen.txt")).unwrap();
    assert!(seen.starts_with("// typed\ndescribe("), "{seen}");
}

/// SEC-2: in a project that is not trusted nothing runs, whoever asks.
#[test]
fn r13_sec2_an_untrusted_project_runs_no_tests() {
    let project = project();
    let mut rt = window(&project, false);
    click(&mut rt, &mark_key(1));
    run(&mut rt, plugin::RUN_ALL);
    settle(&mut rt, 30);
    assert!(shown(&rt.state).is_none());
    assert!(asked(&project).is_empty());
}

/// RN-73, RN-75, RN-76: when the run is over the first failed test is selected with what it says; the keys go through the
/// tree, a group closes, the passed tests go out of sight; without a choice there is what the program wrote.
#[test]
fn r14_rn73_the_window_of_a_run() {
    let project = project();
    let mut rt = window(&project, true);
    run(&mut rt, plugin::RUN_FILE);
    let over = until_over(&mut rt, 0);
    assert_eq!(over.title, "shop.test.ts");
    assert!(
        asked(&project)[0].ends_with("shop.test.ts") && !asked(&project)[0].contains("Pattern")
    );
    assert_eq!(
        rows(&rt),
        [
            "the file Failed",
            "Shop Failed",
            "adds Passed",
            "fails Failed",
            "alone Skipped"
        ]
    );
    let status = element(&rt, STATUS).text.unwrap_or_default();
    assert!(
        status.starts_with("Tests failed: 1, passed: 1, left out: 1 · "),
        "{status}"
    );
    assert_eq!(selected(&rt).as_deref(), Some("Shop fails"));
    let lines = |rt: &Runtime<State>| {
        let own = rt.state.editor.parts.test_runs.shown.borrow();
        own.lines.to_vec()
    };
    assert_eq!(lines(&rt)[0], Line::Message("expected 2".into()));
    let at = lines(&rt)
        .iter()
        .position(|line| matches!(line, Line::Difference(..)));
    assert!(
        rt.find(&line_key(at.unwrap())).is_some(),
        "the link of the difference"
    );
    // The frame of the stack is a link: it leads to the line.
    let frame = lines(&rt).len() - 1;
    rt.update(|_, tx| tx.scroll_to_y(OUTPUT, 10_000.));
    settle(&mut rt, 10);
    let [_, top, _, height] = rect(&rt, OUTPUT);
    let (_, y) = rt.find(&line_key(frame)).expect("the link of the frame");
    assert!((top..top + height).contains(&y), "{y} in {top}+{height}");
    click(&mut rt, &line_key(frame));
    wait_until(&mut rt, "the failed line", |s| {
        s.editor.front().is_some_and(|tab| tab.caret_line == 3)
    });

    let node = |rt: &Runtime<State>, at: usize| {
        let own = rt.state.editor.parts.test_runs.shown.borrow();
        own.rows[at].node
    };
    let suite = node(&rt, 1);
    click(&mut rt, &row_key(suite));
    assert_eq!(selected(&rt).as_deref(), Some("Shop"));
    assert_eq!(lines(&rt)[0], Line::Title("Shop › fails".into()));
    // Into an open group, and back to it.
    press_keys(&mut rt, "right");
    settle(&mut rt, 2);
    assert_eq!(selected(&rt).as_deref(), Some("Shop adds"));
    press_keys(&mut rt, "left");
    settle(&mut rt, 2);
    assert_eq!(selected(&rt).as_deref(), Some("Shop"));
    press_keys(&mut rt, "left");
    settle(&mut rt, 2);
    assert_eq!(rows(&rt).len(), 3);
    press_keys(&mut rt, "down");
    settle(&mut rt, 2);
    assert_eq!(selected(&rt).as_deref(), Some("alone"));
    run(&mut rt, plugin::NEXT_FAILED);
    assert_eq!(
        selected(&rt).as_deref(),
        Some("Shop fails"),
        "its group is open again"
    );
    run(&mut rt, plugin::SHOW_PASSED);
    wait_until(&mut rt, "without the passed ones", |s| {
        s.editor.parts.test_runs.shown.borrow().rows.len() == 4
    });
    rt.update(|s, _| s.editor.parts.test_runs.shown.borrow_mut().select(None));
    settle(&mut rt, 3);
    assert_eq!(lines(&rt), [Line::Plain("written".into())]);
    assert!(rt.find(TREE).is_some());
}

/// RN-74: only the failed tests run again, in the tab of the whole run, which Rerun runs whole again; a run is stopped, and
/// its program ends.
#[test]
fn r14_rn74_the_failed_tests_run_again() {
    let project = project();
    let mut rt = window(&project, true);
    run(&mut rt, plugin::RUN_ALL);
    let whole = until_over(&mut rt, 0);
    run(&mut rt, plugin::RERUN_FAILED);
    let failed = until_over(&mut rt, whole.id);
    assert_eq!(failed.title, whole.title);
    assert!(asked(&project)[1].contains("--testNamePattern=^(Shop fails)$ --runTestsByPath"));
    run(&mut rt, plugin::RERUN);
    let again = until_over(&mut rt, failed.id);
    // Each run has a folder of its own for its reporter.
    let without_folder = |arguments: &str| {
        let words = arguments.split(' ').filter(|word| !word.ends_with(".cjs"));
        words.map(str::to_owned).collect::<Vec<_>>()
    };
    let all = asked(&project);
    assert_eq!(without_folder(&all[2]), without_folder(&all[0]));

    jest(project.root(), &EVENTS[..2], "sleep 60\n");
    run(&mut rt, plugin::RERUN);
    wait_until(&mut rt, "a test of the run", move |s| {
        shown(s).is_some_and(|run| run.id > again.id && run.results.counts(None).passed == 1)
    });
    run(&mut rt, plugin::STOP);
    let stopped = until_over(&mut rt, again.id);
    assert!(stopped.is_stopped);
    run(&mut rt, plugin::CLOSE_TAB);
    assert!(shown(&rt.state).is_none());
}

/// RN-77, RN-78: with auto-test a run is made again after a file of the project changes, but not after one that a run
/// writes; the snapshots of the selected test are made anew.
#[test]
fn r23_rn77_a_run_is_made_again_after_a_change() {
    let project = project().settings("\"tests.auto-test-delay\" = 0\n");
    let mut rt = window(&project, true);
    run(&mut rt, plugin::RUN_FILE);
    let first = until_over(&mut rt, 0);
    run(&mut rt, plugin::REPEAT);
    let change = |rt: &mut Runtime<State>, name: &str| {
        let file = project.root().join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "export const one = 1;\n").unwrap();
        rt.state.project.as_ref().unwrap().watcher.saw(&file, true);
    };
    change(&mut rt, "coverage/a.js");
    settle(&mut rt, 30);
    assert_eq!(shown(&rt.state).unwrap().id, first.id);
    change(&mut rt, "shop.ts");
    let second = until_over(&mut rt, first.id);
    assert!(second.repeats);
    run(&mut rt, plugin::REPEAT);

    run(&mut rt, plugin::UPDATE_SNAPSHOTS);
    until_over(&mut rt, second.id);
    let last = asked(&project).pop().unwrap();
    assert!(
        last.contains("--updateSnapshot --testNamePattern=^Shop fails$"),
        "{last}"
    );
}

/// RN-77: only the runs that the person turned it on for are made again; what a run or a build writes is no change.
#[test]
fn r23_rn77_the_other_runs_stay() {
    let project = project().settings("\"tests.auto-test-delay\" = 0\n");
    let mut rt = window(&project, true);
    run(&mut rt, plugin::RUN_FILE);
    let file = until_over(&mut rt, 0);
    click(&mut rt, &mark_key(1));
    let one = until_over(&mut rt, file.id);
    assert_ne!(one.title, file.title);
    run(&mut rt, plugin::REPEAT);
    let before = asked(&project).len();
    let changed = project.root().join("shop.ts");
    fs::write(&changed, "export const one = 1;\n").unwrap();
    let watcher = rt.state.project.as_ref().unwrap().watcher.clone();
    watcher.saw(&changed, true);
    until_over(&mut rt, one.id);
    std::thread::sleep(std::time::Duration::from_millis(100));
    settle(&mut rt, 5);
    assert_eq!(asked(&project).len(), before + 1);
    for (path, is_a_source) in [
        ("src/a.ts", true),
        ("src/a.css", false),
        ("coverage/a.js", false),
        ("node_modules/x/b.js", false),
        (".cache/a.ts", false),
    ] {
        assert_eq!(super::is_a_source(path), is_a_source, "{path}");
    }
}

/// RN-68: two tests of one line have one arrow.
#[test]
fn r13_rn68_a_line_has_one_arrow() {
    let project = project().file(
        "shop.test.ts",
        "it('one', () => {}); it('two', () => {});\nit('three', () => {});\n",
    );
    let rt = window(&project, true);
    let count = |line: usize| {
        let elements = rt.elements().into_iter();
        let marks = elements.filter(|it| it.key.as_deref() == Some(&*mark_key(line)));
        marks.count()
    };
    assert_eq!([count(0), count(1)], [1, 1]);
}

/// RN-82: the lines have a strip each after a run with coverage; an edit takes them away, as nobody knows them any more.
#[test]
fn r25_rn82_the_lines_that_the_tests_ran() {
    let project = project();
    let report = r#"{"ROOT/shop.test.ts":{"statementMap":{"0":{"start":{"line":1}},"1":{"start":{"line":4}}},"s":{"0":2,"1":0},"branchMap":{},"b":{}}}"#;
    let rest = format!(
        "for it in \"$@\"; do case \"$it\" in --coverageDirectory=*) d=\"${{it#*=}}\"; mkdir -p \"$d\"; \
         printf '%s' '{report}' | sed \"s#ROOT#$PWD#g\" > \"$d/coverage-final.json\";; esac; done\n"
    );
    jest(project.root(), &EVENTS, &rest);
    let mut rt = window(&project, true);
    run(&mut rt, plugin::COVER_HERE);
    let over = until_over(&mut rt, 0);
    assert_eq!(over.coverage.unwrap().percent(), Some(50));
    let says = |rt: &Runtime<State>, line: usize| rt.find(&coverage_key(line)).is_some();
    assert!(says(&rt, 0) && says(&rt, 3) && !says(&rt, 1));
    let status = element(&rt, STATUS).text.unwrap_or_default();
    assert!(status.contains("50% of the lines covered"), "{status}");
    rt.update(|s, _| {
        editor::take_focus(&mut s.editor);
    });
    settle(&mut rt, 1);
    crate::testing::type_text(&mut rt, "x");
    settle(&mut rt, 3);
    assert!(!says(&rt, 0));
}

/// RN-82: Mocha is measured by nyc, which gets the program of Mocha with its arguments; without it the person hears what is
/// missing.
#[test]
fn r25_rn82_the_coverage_of_mocha() {
    let project = TestProject::new()
        .file(
            "package.json",
            r#"{ "devDependencies": { "mocha": "11" } }"#,
        )
        .file("shop.test.ts", TEXT);
    plays(project.root(), "mocha", &EVENTS, "");
    let mut rt = window(&project, true);
    run(&mut rt, plugin::COVER_HERE);
    settle(&mut rt, 30);
    assert!(shown(&rt.state).is_none() && asked(&project).is_empty());

    let report = r#"{"ROOT/shop.test.ts":{"statementMap":{"0":{"start":{"line":1}}},"s":{"0":2},"branchMap":{},"b":{}}}"#;
    let rest = format!(
        "for it in \"$@\"; do case \"$it\" in --report-dir=*) d=\"${{it#*=}}\"; mkdir -p \"$d\"; \
         printf '%s' '{report}' | sed \"s#ROOT#$PWD#g\" > \"$d/coverage-final.json\";; esac; done\n"
    );
    plays(project.root(), "nyc", &EVENTS, &rest);
    run(&mut rt, plugin::COVER_HERE);
    let over = until_over(&mut rt, 0);
    assert_eq!(over.coverage.unwrap().percent(), Some(100));
    let all = asked(&project);
    assert!(
        all[0].starts_with("--reporter=json --report-dir="),
        "{all:?}"
    );
    assert!(
        all[0].contains("node_modules/.bin/mocha --reporter "),
        "{all:?}"
    );
}

/// A terminal of the tests: it runs a program as it is and says when it has ended. One without a path is looked for in the
/// folder `bin` of the project.
pub(in crate::editor) fn with_a_terminal(registry: &Registry, host: &Host) -> Vec<ApiError> {
    const ID: &str = "played-terminal";

    /// With the numbers of the processes by the ones of their runs.
    struct Terminal(Host, Mutex<BTreeMap<u32, u32>>);

    impl TerminalHandler for Terminal {
        fn run(
            &self,
            provider: String,
            run: u32,
            title: String,
            command: ProcessCommand,
        ) -> BoxFuture<'_, Result<(), ApiError>> {
            let directory = command.directory.clone().unwrap_or_default();
            let mut above = Path::new(&directory).ancestors();
            let name = &command.program;
            let own = above.find_map(|up| {
                let own = up.join("bin").join(name);
                (!name.contains('/') && own.is_file()).then_some(own)
            });
            let mut program = std::process::Command::new(own.unwrap_or_else(|| name.into()));
            program.args(&command.arguments).env("TITLE", title);
            if let Some(directory) = &command.directory {
                program.current_dir(directory);
            }
            for variable in &command.environment {
                match &variable.value {
                    Some(value) => program.env(&variable.name, value),
                    None => program.env_remove(&variable.name),
                };
            }
            let terminals = self.0.terminals.clone();
            let mut started = program.spawn().expect("the program");
            self.1.lock().unwrap().insert(run, started.id());
            std::thread::spawn(move || {
                let code = started.wait().ok().and_then(|status| status.code());
                let _ = terminals.ended(provider, run, code);
            });
            Box::pin(async { Ok(()) })
        }

        fn stop(&self, _: String, run: u32) -> BoxFuture<'_, Result<(), ApiError>> {
            Box::pin(async move {
                let id = self.1.lock().unwrap()[&run].to_string();
                let killed = std::process::Command::new("/bin/kill").arg(id).status();
                assert!(killed.is_ok_and(|status| status.success()));
                Ok(())
            })
        }
    }

    let create = || Plugin {
        manifest: Manifest {
            id: ID.into(),
            name_key: "name".into(),
            version: "0.1.0".into(),
            api_version: VERSION.into(),
            contributions: vec![
                TerminalProvider {
                    id: format!("{ID}.one"),
                }
                .into(),
            ],
            strings: vec![StringResource {
                locale: "en".into(),
                toml: "name = \"Terminal\"".into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            terminal_handler: Some(Arc::new(Terminal(
                registry.host_of(host, ID),
                Mutex::default(),
            ))),
            ..Handlers::default()
        },
    };
    let registered = registry.register_created(ID, create, TrustLevel::BuiltIn);
    registered.err().into_iter().collect()
}

/// RN-74: a test under the debugger runs in the terminal, with the debugger in every Node.js that it starts, and the window
/// has its results; Debug File of a text with tests debugs the test at the caret; the failed ones are debugged too, and
/// Rerun Failed Tests of a debugged run stays one.
#[test]
fn r14_rn74_a_test_is_debugged() {
    let project = project().with_plugins(with_a_terminal, |_, _| Default::default());
    let rest = "echo \"$TITLE $NODE_OPTIONS\" >> options.log\nexit 1\n";
    jest(project.root(), &EVENTS, rest);
    let mut rt = window(&project, true);
    rt.update(|s, _| {
        let tab = s.editor.front_mut().unwrap();
        let at = tab.snapshot.find("adds").unwrap();
        tab.select(at, at);
        editor::take_focus(&mut s.editor);
        s.editor.touched();
    });
    settle(&mut rt, 2);
    run(&mut rt, crate::editor::debugger::plugin::DEBUG_FILE);
    let first = until_over(&mut rt, 0);
    assert_eq!(first.title, "adds");
    assert_eq!(first.results.counts(None).failed, 1);
    let lines: Vec<&str> = first.output.lines.iter().map(|line| &**line).collect();
    assert_eq!(
        lines,
        ["The tests run under the debugger: what they write is in the tab of the terminal"]
    );
    let options = || fs::read_to_string(project.root().join("options.log")).unwrap();
    assert!(options().starts_with("adds "), "{}", options());
    assert!(options().contains("connector.cjs"), "{}", options());
    assert!(asked(&project)[0].contains("--runInBand --testTimeout="));

    run(&mut rt, plugin::DEBUG_FAILED);
    let failed = until_over(&mut rt, first.id);
    let last = asked(&project).pop().unwrap();
    assert!(
        last.contains("--runInBand") && last.contains("^(Shop fails)$"),
        "{last}"
    );
    run(&mut rt, plugin::RUN_FILE);
    let usual = until_over(&mut rt, failed.id);
    assert!(!asked(&project).pop().unwrap().contains("--runInBand"));

    // Stop of the window ends a debugged program too.
    jest(project.root(), &EVENTS[..2], "exec sleep 60\n");
    run(&mut rt, crate::editor::debugger::plugin::DEBUG_FILE);
    wait_until(&mut rt, "a test of the run", move |s| {
        shown(s).is_some_and(|run| run.id > usual.id && run.results.counts(None).passed == 1)
    });
    run(&mut rt, plugin::STOP);
    let stopped = until_over(&mut rt, usual.id);
    assert!(stopped.is_stopped);
}

/// R13: a file and a directory of the window Project; the setting takes the arrows away.
#[test]
fn r13_a_row_of_the_window_project() {
    let project = project().file("src/a.spec.ts", "it('a', () => {});\n");
    let mut rt = window(&project, true);
    let row = |path: &str| vec![Argument::new(runs::plugin::ELEMENT, path)];
    run_with(&mut rt, runs::plugin::RUN_ROW, row("src"));
    let first = until_over(&mut rt, 0);
    assert_eq!(first.title, "src");
    assert!(asked(&project)[0].ends_with("/src/"));
    run_with(&mut rt, runs::plugin::RUN_ROW, row("src/a.spec.ts"));
    until_over(&mut rt, first.id);
    assert!(
        asked(&project)[1].contains("--runTestsByPath")
            && asked(&project)[1].ends_with("a.spec.ts")
    );
    assert!(rt.state.shell.places.is_shown(WINDOW));

    rt.update(|s, _| {
        editor::code_view::settings::set(s, plugin::MARKS, Value::Boolean(false));
    });
    wait_until(&mut rt, "no arrows", |s| {
        !s.editor.front().unwrap().parts.test_runs.has_marks()
    });
    settle(&mut rt, 2);
    assert!(rt.find(&mark_key(1)).is_none());
    assert!(menu::opened(&rt.state).is_none());
}

/// G40, RN-81: before a commit the tests run that its files have to do with, and the ones that failed are told; without a
/// module among the files nothing runs. A run that the person chose takes their place.
#[test]
fn g40_rn81_the_tests_before_a_commit() {
    use webcyclone_core::run_configurations::{Configuration, Kind};
    let project = project();
    let mut rt = window(&project, true);
    let check = |rt: &mut Runtime<State>, files: &[&str]| -> Vec<String> {
        let desk = runs::desk(&rt.state).unwrap();
        let files: Vec<String> = files.iter().map(|file| (*file).to_owned()).collect();
        let (runtime, told) = (desk.runtime.clone(), Arc::new(Mutex::new(None)));
        let tells = told.clone();
        runtime.spawn(Box::pin(async move {
            let failed = desk.check(&files).await;
            *tells.lock().unwrap() = Some(failed);
        }));
        wait_until(rt, "the end of the tests", |_| {
            told.lock().unwrap().is_some()
        });
        let failed = told.lock().unwrap().take().unwrap().into_iter();
        let lines = failed.map(|it| format!("{}:{} {}", it.path, it.line, it.says));
        lines.collect()
    };
    assert_eq!(check(&mut rt, &["notes.md"]), [""; 0]);
    assert!(asked(&project).is_empty());
    let failed = check(&mut rt, &["src/shop.ts", "notes.md"]);
    assert_eq!(failed, ["shop.test.ts:3 Shop › fails"]);
    let said = asked(&project).remove(0);
    assert!(said.contains(" --findRelatedTests ") && said.ends_with("/src/shop.ts"));
    assert_eq!(shown(&rt.state).unwrap().title, "Tests of the Commit");
    // No test failed, and the program did not end well.
    jest(project.root(), &EVENTS[..2], "exit 2\n");
    let failed = check(&mut rt, &["src/shop.ts"]);
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert!(
        failed[0].starts_with(":0 Tests of the Commit"),
        "{failed:?}"
    );
    jest(project.root(), &EVENTS, "echo written\nexit 1\n");

    let parts = rt.state.project.as_ref().unwrap().runs.clone();
    let tests = webcyclone_core::run_configurations::Tests {
        path: "shop.test.ts".into(),
        ..Default::default()
    };
    parts.runs.change(|list| {
        list.all
            .push(Configuration::new("shop", Kind::Tests(tests)));
    });
    rt.update(|s, _| {
        let chosen = Value::Text("shop".into());
        editor::code_view::settings::set(s, runs::plugin::BEFORE_A_COMMIT, chosen);
    });
    wait_until(&mut rt, "the setting", |s| {
        let settings = &s.project.as_ref().unwrap().settings;
        editor::code_view::settings::choice(settings, runs::plugin::BEFORE_A_COMMIT) == "shop"
    });
    let failed = check(&mut rt, &["notes.md"]);
    assert_eq!(failed, ["shop.test.ts:3 Shop › fails"]);
    parts.runs.change(|list| list.remove("shop"));
    let failed = check(&mut rt, &["notes.md"]);
    assert_eq!(failed, [":0 There is no run “shop”"]);
}

/// RN-71: what Playwright leaves behind is under what the test says; its report and its trace are shown by Playwright itself, in
/// the window Run, when the person asks for them.
#[test]
fn r24_rn71_the_report_and_the_trace_of_playwright() {
    const TEXT: &str =
        "import { test } from '@playwright/test';\ntest('buys', async ({ page }) => {});\n";
    let project = TestProject::new()
        .file(
            "package.json",
            r#"{ "devDependencies": { "@playwright/test": "1" } }"#,
        )
        .file("shop.test.ts", TEXT)
        .with_plugins(with_a_terminal, |_, _| Default::default());
    let failed = r#"{"is":"test","file":"ROOT/shop.test.ts","names":["buys"],"state":"failed","ms":5,"line":2,"failures":[{"message":"no button","stack":"Error: no button\n    at step click (ROOT/shop.test.ts:2:7)"}],"attachments":[{"name":"trace","path":"ROOT/results/trace.zip"},{"name":"screenshot","path":"ROOT/results/page.png"}]}"#;
    let rest = "[ \"$1\" = test ] || exit 0\nmkdir -p \"$PLAYWRIGHT_HTML_OUTPUT_DIR\"\necho hi > \"$PLAYWRIGHT_HTML_OUTPUT_DIR/index.html\"\nexit 1\n";
    plays(project.root(), "playwright", &[failed], rest);
    let mut rt = window(&project, true);
    run(&mut rt, plugin::RUN_FILE);
    let over = until_over(&mut rt, 0);
    let report = over.report.clone().expect("the report");
    assert!(report.path().join("index.html").is_file());
    assert!(
        asked(&project)[0].contains(",html "),
        "{:?}",
        asked(&project)
    );
    let attached: Vec<String> = {
        let own = rt.state.editor.parts.test_runs.shown.borrow();
        let lines = own.lines.iter().filter_map(|line| match line {
            Line::Attached(file) => Some(file.name.clone()),
            _ => None,
        });
        lines.collect()
    };
    assert_eq!(
        attached,
        ["trace", "screenshot"],
        "the first failed test is chosen"
    );

    let is_asked = |project: &TestProject, words: &str| {
        let last = asked(project).pop().unwrap_or_default();
        last.starts_with(words)
    };
    run(&mut rt, plugin::SHOW_REPORT);
    wait_until(&mut rt, "the report", |_| {
        is_asked(&project, "show-report /")
    });
    run(&mut rt, plugin::SHOW_TRACE);
    wait_until(&mut rt, "the trace", |_| is_asked(&project, "show-trace /"));
    assert!(
        asked(&project)
            .pop()
            .unwrap()
            .ends_with("results/trace.zip")
    );

    // The report goes with the tab of its run.
    let path = report.path();
    drop((over, report));
    run(&mut rt, plugin::CLOSE_TAB);
    assert!(!path.exists());
}

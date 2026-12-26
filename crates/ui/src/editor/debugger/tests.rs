//! The debugger in the window (R7, R8, docs/decisions/0203): the breakpoints in the editors, and a program that a test
//! plays (`webcyclone_core::debugger::testing`).

use std::path::Path;

use rune::{Mods, PhysicalInput, Runtime};
use webcyclone_core::{
    api::{commands::Argument, processes::ProcessCommand},
    debugger::{
        Session, Wanted,
        testing::{Inspector, Served, wait_for},
    },
};

use super::{
    complete,
    evaluate::FIELD,
    frames::{CALLS, NOTHING, button_key, frame_key, tab_key},
    inline, list,
    margin::{inside_key, mark_key},
    model::{Breakpoint, Turned},
    opened::row_key as value_key,
    plugin::{self, ERRORS, WINDOW},
    point_key,
    variables::RESULT,
};
use crate::{
    editor::{
        self,
        code_view::menu,
        language::view::HOVER,
        refactor::intentions::list::Row,
        view::{PAD_X, PAD_Y, text_key},
    },
    key_contexts::{DEBUGGER, STANDS},
    palettes::Kind,
    shell::{context_keys, places::Focus},
    testing::{
        TestProject, click, element, headless, open_file, press_keys, rect, settle, type_text,
        wait_until,
    },
    tool_windows::row_key,
    window::{Done, State},
};

const TEXT: &str = "one\ntwo\nthree\nfour\nfive\n";

fn project() -> TestProject {
    TestProject::new().file("a.js", TEXT).file("b.js", TEXT)
}

fn window(project: &TestProject) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    open_file(&mut rt, "a.js");
    rt
}

fn run(rt: &mut Runtime<State>, command: &str, args: &[(&str, &str)]) {
    let args = args
        .iter()
        .map(|(name, value)| Argument::new(*name, *value));
    let args: Vec<Argument> = args.collect();
    let command = command.to_owned();
    rt.update(move |s, tx| {
        let done = editor::run(s, &command, args, tx);
        assert!(matches!(done, Done::Did(Ok(()))), "{command}");
    });
    settle(rt, 2);
}

fn all(rt: &Runtime<State>) -> Vec<Breakpoint> {
    let project = rt.state.project.as_ref().unwrap();
    project.debugger.breakpoints.lock().all().to_vec()
}

/// The breakpoints: the file and the line from one.
fn places(rt: &Runtime<State>) -> Vec<String> {
    let all = all(rt).into_iter();
    all.map(|it| format!("{}:{}", it.path, it.line + 1))
        .collect()
}

/// The caret goes to the start of a line, from one.
fn caret(rt: &mut Runtime<State>, line: usize) {
    rt.update(move |s, _| {
        let tab = s.editor.front_mut().unwrap();
        let start = tab.start_of(line - 1);
        tab.select(start, start);
        editor::take_focus(&mut s.editor);
        s.editor.touched();
    });
    settle(rt, 2);
}

fn caret_line(rt: &Runtime<State>) -> usize {
    rt.state.editor.front().unwrap().caret_line + 1
}

/// The point of the number of a line, from one.
fn number(rt: &Runtime<State>, line: usize) -> (f32, f32) {
    let [x, y, w, h] = rect(rt, &format!("line-{}", line - 1));
    (x + w - 30., y + h / 2.)
}

fn press_the_number(rt: &mut Runtime<State>, line: usize) {
    let (x, y) = number(rt, line);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt, 2);
}

/// The titles of the open menu with their checks.
fn menu(rt: &Runtime<State>) -> Vec<(String, bool)> {
    let menu = menu::opened(&rt.state).expect("a menu");
    let items = menu.items();
    items
        .map(|item| (item.title.clone(), item.is_checked))
        .collect()
}

fn choose(rt: &mut Runtime<State>, title: &str) {
    let at = menu(rt).iter().position(|(it, _)| it == title);
    let at = at.unwrap_or_else(|| panic!("no {title} in {:?}", menu(rt)));
    click(rt, &menu::item_key(at));
    settle(rt, 2);
}

/// R8, RN-37: Cmd+F8 sets a breakpoint at the line of the caret, a press on a number at its line; a press on the mark
/// takes it away, with Option it turns it off. The mark goes with its line.
#[test]
fn r8_rn37_a_breakpoint_before_the_text() {
    let project = project();
    let mut rt = window(&project);
    caret(&mut rt, 2);
    press_keys(&mut rt, "cmd-f8");
    settle(&mut rt, 2);
    assert_eq!(places(&rt), ["a.js:2"]);
    assert!(rt.find(&mark_key(1)).is_some());
    press_the_number(&mut rt, 4);
    assert_eq!(places(&rt), ["a.js:2", "a.js:4"]);

    let (x, y) = rt.find(&mark_key(3)).unwrap();
    rt.physical_input(PhysicalInput::Modifiers(Mods::ALT));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
    settle(&mut rt, 2);
    let is_on: Vec<bool> = all(&rt).iter().map(|it| it.is_on).collect();
    assert_eq!(is_on, [true, false]);
    click(&mut rt, &mark_key(3));
    settle(&mut rt, 2);
    assert_eq!(places(&rt), ["a.js:2"]);
    assert!(rt.find(&mark_key(3)).is_none());

    caret(&mut rt, 1);
    type_text(&mut rt, "zero");
    press_keys(&mut rt, "enter");
    settle(&mut rt, 2);
    assert_eq!(places(&rt), ["a.js:3"]);
    caret(&mut rt, 3);
    press_keys(&mut rt, "cmd-f8");
    settle(&mut rt, 2);
    assert_eq!(places(&rt), [""; 0]);
}

/// R8, RN-37: a breakpoint that is dragged to the number of another line is there, with all that the person said of it; with
/// Cmd it is on both lines. A line that has one keeps its own.
#[test]
fn r8_rn37_a_breakpoint_is_dragged() {
    let project = project();
    let mut rt = window(&project);
    press_the_number(&mut rt, 1);
    let of = [(plugin::ELEMENT, "breakpoint-1"), (plugin::TEXT, "x")];
    run(&mut rt, plugin::SET_CONDITION, &of);
    let drag = |rt: &mut Runtime<State>, from: usize, to: usize, mods: Mods| {
        rt.physical_input(PhysicalInput::Modifiers(mods));
        let (x, y) = rt.find(&mark_key(from - 1)).unwrap();
        let (_, end) = number(rt, to);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        for step in 1..=6 {
            rt.pointer_move(x, y + (end - y) * step as f32 / 6.);
            rt.frame(1. / 60.);
        }
        rt.pointer_up(x, end);
        rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
        settle(rt, 2);
    };
    drag(&mut rt, 1, 4, Mods::NONE);
    assert_eq!(places(&rt), ["a.js:4"]);
    assert_eq!(all(&rt)[0].condition, "x");
    drag(&mut rt, 4, 2, Mods::CMD);
    assert_eq!(places(&rt), ["a.js:4", "a.js:2"]);
    drag(&mut rt, 4, 2, Mods::NONE);
    assert_eq!(places(&rt), ["a.js:4", "a.js:2"]);
}

/// R8, RN-38, RN-39: the menu of the right button on a number makes a breakpoint of each kind and changes the one that is
/// there; what is asked for is typed into a field.
#[test]
fn r8_rn38_rn39_the_menu_of_a_line() {
    let project = project();
    let mut rt = window(&project);
    let opens = |rt: &mut Runtime<State>, line: usize| {
        let (x, y) = number(rt, line);
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(rt, 2);
    };
    let types = |rt: &mut Runtime<State>, text: &str| {
        let open = rt.state.palettes.open.as_ref().map(|palette| palette.kind);
        assert_eq!(open, Some(Kind::Prompt));
        type_text(rt, text);
        press_keys(rt, "enter");
        wait_until(rt, "the field closes", |s| s.palettes.open.is_none());
        settle(rt, 2);
    };
    opens(&mut rt, 2);
    choose(&mut rt, "Add Conditional Breakpoint…");
    wait_until(&mut rt, "the field", |s| s.palettes.open.is_some());
    types(&mut rt, "id > 5");
    opens(&mut rt, 4);
    choose(&mut rt, "Add Logging Breakpoint…");
    wait_until(&mut rt, "the field", |s| s.palettes.open.is_some());
    types(&mut rt, "user.name");
    let made = all(&rt);
    assert_eq!(places(&rt), ["a.js:2", "a.js:4"]);
    assert_eq!(
        (made[0].condition.as_str(), made[0].suspends),
        ("id > 5", true)
    );
    assert_eq!(
        (made[1].expression.as_str(), made[1].suspends),
        ("user.name", false)
    );

    opens(&mut rt, 2);
    let items = menu(&rt);
    let of_the_breakpoint: Vec<(&str, bool)> = items
        .iter()
        .take(9)
        .map(|(title, is_on)| (title.as_str(), *is_on))
        .collect();
    assert_eq!(
        of_the_breakpoint,
        [
            ("Enabled", true),
            ("Suspend the Program", true),
            ("Condition…", true),
            ("Log \"Breakpoint Hit\" Message", false),
            ("Log Stack Trace", false),
            ("Evaluate and Log…", false),
            ("Remove Once Hit", false),
            ("Remove Breakpoint", false),
            ("Configure Gutter Icons…", false),
        ]
    );
    choose(&mut rt, "Remove Once Hit");
    assert!(all(&rt)[0].is_once);
    opens(&mut rt, 2);
    choose(&mut rt, "Remove Breakpoint");
    assert_eq!(places(&rt), ["a.js:4"]);
}

/// R8: the next run has the breakpoints with all that the person said of them.
#[test]
fn r8_the_next_run_has_the_breakpoints() {
    let project = project();
    {
        let mut rt = window(&project);
        caret(&mut rt, 2);
        run(&mut rt, plugin::TOGGLE_TEMPORARY, &[]);
        let of = [(plugin::ELEMENT, "breakpoint-1"), (plugin::TEXT, "x")];
        run(&mut rt, plugin::SET_CONDITION, &of);
        assert_eq!(all(&rt)[0].condition, "x");
        let opened = rt.state.project.as_ref().unwrap();
        let storage = opened.debugger.host.storage.clone();
        wait_until(&mut rt, "the breakpoint is kept", |_| {
            let store = webcyclone_core::api::storage::Store::Project;
            let kept = storage.get(store, super::kept::KEY.into());
            matches!(kept, Ok(Some(text)) if text.contains("condition"))
        });
        let closing = rt.state.project.as_ref().unwrap().close();
        futures_lite::future::block_on(closing);
    }
    let mut rt = window(&project);
    wait_until(&mut rt, "the breakpoints of the last run", |s| {
        let project = s.project.as_ref().unwrap();
        !project.debugger.breakpoints.lock().all().is_empty()
    });
    let kept = &all(&rt)[0];
    assert_eq!(
        (kept.line, kept.condition.as_str(), kept.is_once),
        (1, "x", true)
    );
}

/// A program of the project that the test plays: it is started with the breakpoints that the window has.
fn program(rt: &mut Runtime<State>, root: &Path) -> Inspector {
    let place = root.join("a session");
    let opened = rt.state.project.as_ref().unwrap();
    let (said, heard) = async_channel::unbounded();
    let bell = rt.state.bell.clone();
    let session = Session::start(place.clone(), Wanted::default(), said, move || bell.ring());
    let runs = opened.debugger.runs.clone();
    runs.add("a.js".into(), session.unwrap(), heard);
    settle(rt, 2);
    let mut inspector = Inspector::announced(&place, 7, "/a.js");
    inspector.up_to("Runtime.runIfWaitingForDebugger");
    let real = opened_root(rt);
    let url = format!(
        r#"{{"scriptId": "1", "url": "file://{}/a.js"}}"#,
        real.display()
    );
    inspector.event_of("Debugger.scriptParsed", &url);
    let url = format!(
        r#"{{"scriptId": "2", "url": "file://{}/b.js"}}"#,
        real.display()
    );
    inspector.event_of("Debugger.scriptParsed", &url);
    inspector
}

fn opened_root(rt: &Runtime<State>) -> std::path::PathBuf {
    rt.state.project.as_ref().unwrap().debugger.root()
}

/// R9: what the list says when nothing is debugged goes on in the next line: nothing of it is cut off.
#[test]
fn r9_the_words_of_an_empty_window_fit_into_the_list() {
    let project = project();
    let mut rt = window(&project);
    let windows = rt.state.project.as_ref().unwrap().host.tool_windows.clone();
    windows.show(WINDOW.into(), true).unwrap();
    until_there(&mut rt, NOTHING);
    settle(&mut rt, 40);
    let [x, _, width, height] = rect(&rt, NOTHING);
    let list = rect(&rt, CALLS);
    assert!(x + width <= list[0] + list[2], "{x} {width} {list:?}");
    assert!(height > 30., "two lines: {height}");
}

/// The program stops in the script at a line, from one, in a function that was called from the line 5 of `a.js`.
fn stops(inspector: &mut Inspector, script: u32, line: u32, hits: &str) {
    let frame = |id: &str, script: u32, line: u32| {
        format!(
            r#"{{"callFrameId": "{id}", "functionName": "{id}", "functionLocation": {{"scriptId": "{script}"}},
                "location": {{"scriptId": "{script}", "lineNumber": {line}, "columnNumber": 0}}, "scopeChain": []}}"#
        )
    };
    let frames = format!(
        "[{}, {}]",
        frame("inner", script, line - 1),
        frame("outer", 1, 4)
    );
    let stop =
        format!(r#"{{"reason": "other", "hitBreakpoints": [{hits}], "callFrames": {frames}}}"#);
    inspector.event_of("Debugger.paused", &stop);
}

fn until_it_stands(rt: &mut Runtime<State>, stands: bool) {
    let what = if stands { "the stop" } else { "the run" };
    wait_until(rt, what, |s| s.editor.parts.debugger.stands() == stands);
    settle(rt, 2);
}

/// R7, RN-53: a program that stops brings its line in sight, in another file too; the keys of the steps work then, and the
/// line is not marked any more when the program runs.
#[test]
fn r7_rn53_a_program_stops_in_the_window() {
    let project = project();
    let mut rt = window(&project);
    let mut inspector = program(&mut rt, project.root());
    let debugger = |rt: &Runtime<State>| {
        let keys = context_keys(&rt.state);
        keys.values(DEBUGGER).next().map(str::to_owned)
    };
    wait_until(&mut rt, "the program", |s| {
        s.editor.parts.debugger.is_debugged
    });
    assert_eq!(debugger(&rt).as_deref(), Some("runs"));

    stops(&mut inspector, 2, 3, "");
    until_it_stands(&mut rt, true);
    assert_eq!(debugger(&rt).as_deref(), Some(STANDS));
    wait_until(&mut rt, "the file", |s| {
        s.editor.front().is_some_and(|tab| tab.name == "b.js")
    });
    settle(&mut rt, 2);
    assert_eq!(caret_line(&rt), 3);
    let id = rt.state.editor.front().unwrap().id;
    let band = rect(&rt, &point_key(id));
    let (_, y) = number(&rt, 3);
    assert!(band[1] < y && y < band[1] + band[3], "{band:?} {y}");

    for (keys, method) in [
        ("f8", "Debugger.stepOver"),
        ("f7", "Debugger.stepInto"),
        ("shift-f8", "Debugger.stepOut"),
        ("alt-cmd-r", "Debugger.resume"),
    ] {
        press_keys(&mut rt, keys);
        inspector.up_to(method);
        inspector.event_of("Debugger.resumed", "{}");
        until_it_stands(&mut rt, false);
        if method != "Debugger.resume" {
            stops(&mut inspector, 2, 4, "");
            until_it_stands(&mut rt, true);
            assert_eq!(caret_line(&rt), 4);
        }
    }
    wait_until(&mut rt, "the mark goes", |s| {
        s.editor.parts.debugger.standing.is_none()
    });
    assert!(rt.find(&point_key(id)).is_none());

    let runs = rt.state.project.as_ref().unwrap().debugger.runs.clone();
    runs.end(1);
    wait_until(&mut rt, "the end", |s| !s.editor.parts.debugger.is_debugged);
    assert_eq!(debugger(&rt), None);
}

/// R7, R8: the program gets a breakpoint that the person sets while it runs; one for a single stop goes with it. Alt+F9
/// runs to the line of the caret, and the line of the program comes back in sight with Alt+F10.
#[test]
fn r7_r8_a_running_program_gets_the_breakpoints() {
    let project = project();
    let mut rt = window(&project);
    let mut inspector = program(&mut rt, project.root());
    wait_until(&mut rt, "the program", |s| {
        s.editor.parts.debugger.is_debugged
    });
    caret(&mut rt, 2);
    run(&mut rt, plugin::TOGGLE_TEMPORARY, &[]);
    let asked = inspector.up_to("Debugger.setBreakpoint");
    assert_eq!(asked["params"]["location"]["lineNumber"], 1);
    let answer = format!(
        r#"{{"id": {}, "result": {{"breakpointId": "one", "actualLocation": {{"scriptId": "1", "lineNumber": 1, "columnNumber": 0}}}}}}"#,
        asked["id"]
    );
    inspector.say_text(&answer);
    stops(&mut inspector, 1, 2, r#""one""#);
    until_it_stands(&mut rt, true);
    assert_eq!(places(&rt), [""; 0], "it was for one stop");
    inspector.up_to("Debugger.removeBreakpoint");

    caret(&mut rt, 4);
    press_keys(&mut rt, "alt-f10");
    settle(&mut rt, 2);
    assert_eq!(caret_line(&rt), 2);
    caret(&mut rt, 4);
    press_keys(&mut rt, "alt-f9");
    let asked = inspector.up_to("Debugger.setBreakpoint");
    assert_eq!(asked["params"]["location"]["lineNumber"], 3);
    inspector.up_to("Debugger.resume");
}

/// R7: a run without a terminal is said in the window, and nothing of it is left.
#[test]
fn r7_a_run_that_does_not_start() {
    let project = project();
    let mut rt = window(&project);
    rt.update(|s, _| {
        let command = ProcessCommand::new("node", ["a.js"]);
        super::start(s, "a.js".into(), command).unwrap();
    });
    wait_until(&mut rt, "the refusal", |s| {
        !s.shell.cards.commands.is_empty()
    });
    let runs = rt.state.project.as_ref().unwrap().debugger.runs.clone();
    wait_for("the end of the run", || runs.is_empty().then_some(()));
}

/// R8, RN-42: the settings say which errors stop the program.
#[test]
fn r8_rn42_the_errors_of_the_settings() {
    let settings = format!(
        "[debugger]\n{} = \"uncaught\"\nstop-on-errors-named = [\"TypeError\"]\nstop-on-errors-if = \"id > 5\"\nskipped-files = [\"*.gen.ts\", \"\"]\n",
        ERRORS.trim_start_matches("debugger.")
    );
    let project = project().settings(&settings);
    let mut rt = window(&project);
    caret(&mut rt, 2);
    run(&mut rt, plugin::TOGGLE, &[]);
    let opened = rt.state.project.as_ref().unwrap();
    opened.debugger.breakpoints.lock().turn(1, Turned::On);
    let wanted = super::wanted(&opened.debugger, &opened.settings);
    assert_eq!(wanted.errors, webcyclone_core::debugger::Errors::Uncaught);
    assert_eq!(wanted.error_names, ["TypeError"]);
    assert_eq!(wanted.error_condition, "id > 5");
    assert_eq!(wanted.skipped.len(), 1);
    assert!(!wanted.breakpoints[0].is_on);
    assert_eq!(
        wanted.breakpoints[0].file,
        opened.debugger.root().join("a.js")
    );
}

/// The program of [`program`], whose inspector answers by itself: `order` is in the scope of the inner call, `n` in the
/// one of the outer call.
fn served(rt: &mut Runtime<State>, root: &Path) -> Served {
    let inspector = program(rt, root);
    inspector.serve(|method, params| {
        let has = |text: &str| params.contains(text);
        let answer = match method {
            "Runtime.getProperties" if has("scope of inner") => {
                r#"{"result": [
                    {"name": "order", "writable": true, "value": {"type": "object", "className": "Order", "description":
                    "Order", "objectId": "the order", "preview": {"properties": [{"name": "id", "type": "number", "value": "5"}]}}},
                    {"name": "count", "writable": true, "value": {"type": "number", "value": 1, "description": "1"}},
                    {"name": "later", "writable": true}
                ]}"#
            }
            "Runtime.getProperties" if has("the variables now") => {
                r#"{"result": [{"name": "count", "value": {"type": "number", "value": 7, "description": "7"}}]}"#
            }
            "Runtime.getProperties" if has("the order") => {
                r#"{"result": [
                    {"name": "id", "writable": true, "value": {"type": "number", "value": 5, "description": "5"}},
                    {"name": "total", "get": {"type": "function", "objectId": "get total"}}
                ]}"#
            }
            "Runtime.getProperties" => {
                r#"{"result": [{"name": "n", "value": {"type": "string", "value": "text"}}]}"#
            }
            "Runtime.callFunctionOn" if has("total") => {
                r#"{"result": {"type": "number", "value": 42, "description": "42"}}"#
            }
            "Runtime.callFunctionOn" => {
                r#"{"result": {"type": "string", "value": "{\n  \"id\": 5\n}"}}"#
            }
            "Debugger.evaluateOnCallFrame" if has("nope") => {
                r#"{"result": {"type": "object", "description": "ReferenceError: nope is not defined\n    at eval"},
                    "exceptionDetails": {}}"#
            }
            "Debugger.evaluateOnCallFrame" if has(r#""expression":"two""#) => {
                r#"{"result": {"type": "object", "className": "Order", "description": "Order", "objectId": "the order"}}"#
            }
            "Debugger.evaluateOnCallFrame" if has(r#""expression":"one""#) => {
                r#"{"result": {"type": "function", "description": "function one() {}", "objectId": "one"}}"#
            }
            "Debugger.evaluateOnCallFrame" if has("getOwnPropertyNames") => match has("})(order)") {
                true => r#"{"result": {"type": "string", "value": "id\ntotal\n0"}}"#,
                false => r#"{"result": {"type": "string", "value": "process\nconsole"}}"#,
            },
            "Debugger.evaluateOnCallFrame" if has("Object.create(null)") => {
                r#"{"result": {"type": "object", "description": "Object", "objectId": "the variables now"}}"#
            }
            "Debugger.evaluateOnCallFrame" => {
                r#"{"result": {"type": "number", "value": 7, "description": "7"}}"#
            }
            "Runtime.evaluate" => {
                r#"{"result": {"type": "number", "value": 11, "description": "11"}}"#
            }
            _ => return None,
        };
        Some(answer.to_owned())
    })
}

/// The program stops at `debugger;` in `b.js:3`, called from `a.js:5` through a library.
fn stands_with_values(inspector: &Served) {
    let library = r#"{"scriptId": "3", "url": "file:///lib/node_modules/lib/i.js"}"#;
    inspector.event_of("Debugger.scriptParsed", library);
    let frame = |id: &str, script: u32, line: u32| {
        format!(
            r#"{{"callFrameId": "{id}", "functionName": "{id}", "functionLocation": {{"scriptId": "{script}"}},
                "location": {{"scriptId": "{script}", "lineNumber": {line}, "columnNumber": 0}},
                "scopeChain": [{{"type": "local", "object": {{"type": "object", "objectId": "scope of {id}"}}}}]}}"#
        )
    };
    let frames = [
        frame("inner", 2, 2),
        frame("each", 3, 7),
        frame("run", 3, 9),
        frame("outer", 1, 4),
    ];
    let stop = format!(
        r#"{{"reason": "other", "hitBreakpoints": [], "callFrames": [{}]}}"#,
        frames.join(", ")
    );
    inspector.event_of("Debugger.paused", &stop);
}

/// The rows of the variables: the name and the value.
fn variables(rt: &Runtime<State>) -> Vec<String> {
    let texts = crate::testing::tree_text(rt);
    let rows = texts
        .lines()
        .filter(|line| line.contains(&row_key(WINDOW, "s0")));
    rows.map(|line| line.trim().to_owned()).collect()
}

fn until_row(rt: &mut Runtime<State>, node: &str) {
    let key = row_key(WINDOW, node);
    for _ in 0..2_000 {
        settle(rt, 1);
        if rt.find(&key).is_some() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("no row {node}: {:?}", variables(rt));
}

fn words(rt: &Runtime<State>, key: &str) -> String {
    element(rt, key).label.unwrap_or_default()
}

/// R9, RN-46, RN-47: a stop shows the window with the calls, the ones of a library in one line; a press on a call brings its
/// line and its variables; a press on the line of the library shows its calls.
#[test]
fn r9_rn47_the_calls_of_a_stop() {
    let project = project();
    let mut rt = window(&project);
    let inspector = served(&mut rt, project.root());
    stands_with_values(&inspector);
    until_it_stands(&mut rt, true);
    until_row(&mut rt, "s0");
    assert_eq!(words(&rt, &frame_key(0)), "inner, b.js:3");
    assert_eq!(words(&rt, &frame_key(3)), "outer, a.js:5");
    assert!(rt.find(&frame_key(1)).is_none(), "of a library");
    until_row(&mut rt, "s0/order");

    click(&mut rt, &frame_key(3));
    wait_until(&mut rt, "the file", |s| {
        s.editor.front().is_some_and(|tab| tab.name == "a.js")
    });
    assert_eq!(caret_line(&rt), 5);
    until_row(&mut rt, "s0/n");
    assert!(rt.find(&row_key(WINDOW, "s0/order")).is_none());

    click(&mut rt, "debugger-hidden-2");
    settle(&mut rt, 2);
    assert_eq!(words(&rt, &frame_key(1)), "each, i.js:8");
    click(&mut rt, &button_key(plugin::RESUME));
    wait_for("the way on", || {
        (!inspector.asked("Debugger.resume").is_empty()).then_some(())
    });
    inspector.event_of("Debugger.resumed", "{}");
    until_it_stands(&mut rt, false);
    wait_until(&mut rt, "nothing stands", |s| {
        s.editor.parts.debugger.standing.is_none()
    });
    settle(&mut rt, 2);
    assert!(rt.find(NOTHING).is_some());
}

/// R9, RN-48: an object opens, a value that a function works out comes with Enter, a variable gets another value, and what
/// the program says of a wrong expression comes back into the field.
#[test]
fn r9_rn48_the_values_of_a_call() {
    let project = project();
    let mut rt = window(&project);
    let inspector = served(&mut rt, project.root());
    stands_with_values(&inspector);
    until_it_stands(&mut rt, true);
    until_row(&mut rt, "s0/order");
    let texts = crate::testing::tree_text(&rt);
    assert!(texts.contains("no value yet"), "{texts}");
    let value = |rt: &Runtime<State>, node: &str| {
        let parts = &rt.state.project.as_ref().unwrap().debugger;
        let known = parts.looking.known(node);
        known.map(|value| super::variables::shown(&value.value))
    };
    assert_eq!(value(&rt, "s0/order").unwrap(), "Order {id: 5}");
    let windows = rt
        .state
        .project
        .as_ref()
        .unwrap()
        .debugger
        .host
        .tool_windows
        .clone();
    windows.select(WINDOW.into(), "s0/order".into()).unwrap();
    windows.show(WINDOW.into(), true).unwrap();
    settle(&mut rt, 4);
    press_keys(&mut rt, "right");
    until_row(&mut rt, "s0/order/total");
    assert_eq!(value(&rt, "s0/order/total"), None);
    windows
        .select(WINDOW.into(), "s0/order/total".into())
        .unwrap();
    settle(&mut rt, 4);
    press_keys(&mut rt, "enter");
    let looking = rt.state.project.as_ref().unwrap().debugger.looking.clone();
    wait_until(&mut rt, "the value", |_| {
        looking.known("s0/order/total").is_some()
    });
    assert_eq!(value(&rt, "s0/order/total").unwrap(), "42");

    let count = [(plugin::ELEMENT, "s0/count")];
    run(&mut rt, plugin::SET_VALUE, &count);
    wait_until(&mut rt, "the field", |s| s.palettes.open.is_some());
    let open = rt.state.palettes.open.as_ref().unwrap();
    assert_eq!((open.kind, open.query.text.as_str()), (Kind::Prompt, "1"));
    press_keys(&mut rt, "cmd-a");
    type_text(&mut rt, "nope");
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "what is wrong", |s| {
        let open = s.palettes.open.as_ref();
        open.is_some_and(|open| open.note.is_some())
    });
    let open = rt.state.palettes.open.as_ref().unwrap();
    assert_eq!(open.query.text, "nope");
    let note = open.note.clone().unwrap();
    assert!(note.contains("nope is not defined"), "{note}");
    press_keys(&mut rt, "cmd-a");
    type_text(&mut rt, "count + 6");
    press_keys(&mut rt, "enter");
    wait_for("the new value", || {
        settle(&mut rt, 1);
        inspector.asked("Debugger.setVariableValue").pop()
    });
    let set = inspector.asked("Debugger.setVariableValue").pop().unwrap();
    assert!(
        set.contains(r#""variableName":"count""#) && set.contains(r#""value":7"#),
        "{set}"
    );
    // The inspector says of the variables how they were at the stop: the program is asked for them again.
    wait_until(&mut rt, "the new value in the tree", |_| {
        let count = looking.known("s0/count");
        count.is_some_and(|count| count.value.text == "7")
    });
    let again = inspector.asked("Debugger.evaluateOnCallFrame");
    let again = again.iter().find(|it| it.contains("Object.create(null)"));
    let again = again.expect("the variables were asked for again");
    let names = r#"[\"order\", () => order], [\"count\", () => count], [\"later\", () => later]"#;
    assert!(again.contains(names), "{again}");

    until_row(&mut rt, "s0/order");
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    run(
        &mut rt,
        plugin::COPY_VALUE,
        &[(plugin::ELEMENT, "s0/order")],
    );
    let json = "{\n  \"id\": 5\n}";
    wait_for("the clipboard", || {
        settle(&mut rt, 1);
        (clipboard
            .text()
            .is_some_and(|text| text.to_string() == json))
        .then_some(())
    });
}

/// R9: a step keeps what is open in the tree: the nodes have the objects of the new stop.
#[test]
fn r9_a_step_keeps_the_open_nodes() {
    let project = project();
    let mut rt = window(&project);
    let inspector = served(&mut rt, project.root());
    stands_with_values(&inspector);
    until_it_stands(&mut rt, true);
    until_row(&mut rt, "s0/order");
    let windows = rt
        .state
        .project
        .as_ref()
        .unwrap()
        .debugger
        .host
        .tool_windows
        .clone();
    windows.select(WINDOW.into(), "s0/order".into()).unwrap();
    windows.show(WINDOW.into(), true).unwrap();
    settle(&mut rt, 4);
    press_keys(&mut rt, "right");
    until_row(&mut rt, "s0/order/id");
    let before = inspector.asked("Runtime.getProperties").len();
    press_keys(&mut rt, "f8");
    wait_for("the step", || {
        (!inspector.asked("Debugger.stepOver").is_empty()).then_some(())
    });
    inspector.event_of("Debugger.resumed", "{}");
    stands_with_values(&inspector);
    wait_until(&mut rt, "the next stop", |s| {
        let standing = s.editor.parts.debugger.standing.as_ref();
        standing.is_some_and(|standing| standing.stop.number == 2)
    });
    wait_for("the new values", || {
        settle(&mut rt, 1);
        (inspector.asked("Runtime.getProperties").len() >= before + 2).then_some(())
    });
    until_row(&mut rt, "s0/order/id");
}

/// The value of a node that was read, as a person reads it.
fn known(s: &State, node: &str) -> Option<String> {
    let project = s.project.as_ref()?;
    let value = project.debugger.looking.known(node)?;
    Some(super::variables::shown(&value.value))
}

/// R10, RN-57: Option+F8 takes the name at the caret into the field over the variables; Enter has the program work out what
/// is there, and the value is the first row of the tree, open; an expression that fails says why. The arrows bring back
/// what was typed before, Escape goes to the code.
#[test]
fn r10_rn57_an_expression_is_worked_out() {
    let project = project();
    let mut rt = window(&project);
    let inspector = served(&mut rt, project.root());
    stands_with_values(&inspector);
    until_it_stands(&mut rt, true);
    settle(&mut rt, 2);
    press_keys(&mut rt, "alt-f8");
    let field = |s: &State| s.editor.parts.debugger.evaluating.field.clone();
    wait_until(&mut rt, "the focus is in the field", |s| field(s).focused);
    assert_eq!(field(&rt.state).text, "three", "the name at the caret");
    type_text(&mut rt, "two");
    press_keys(&mut rt, "enter");
    until_row(&mut rt, &format!("{RESULT}/id"));
    assert_eq!(known(&rt.state, RESULT).as_deref(), Some("Order"));
    let last = inspector
        .asked("Debugger.evaluateOnCallFrame")
        .pop()
        .unwrap();
    assert!(last.contains(r#""callFrameId":"inner""#), "{last}");
    assert!(last.contains(r#""throwOnSideEffect":false"#), "{last}");
    let top = |rt: &Runtime<State>, node: &str| rect(rt, &row_key(WINDOW, node))[1];
    assert!(top(&rt, RESULT) < top(&rt, "s0"));

    type_text(&mut rt, "nope as any");
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "why it failed", |s| {
        known(s, RESULT).is_some_and(|said| said == "ReferenceError: nope is not defined")
    });
    let asked = inspector.asked("Debugger.evaluateOnCallFrame");
    assert!(
        asked.iter().any(|it| it.contains(r#""expression":"nope""#)),
        "{asked:?}"
    );

    press_keys(&mut rt, "up");
    assert_eq!(field(&rt.state).text, "nope as any");
    press_keys(&mut rt, "up");
    assert_eq!(field(&rt.state).text, "two");
    press_keys(&mut rt, "shift-enter");
    assert_eq!(field(&rt.state).text, "two\n");
    assert!(rect(&rt, FIELD)[3] > 0.);
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);
    assert_eq!(*rt.state.shell.places.focus(), Focus::Editors);
    assert!(!field(&rt.state).focused);
}

/// The point of a letter of the text in front: the line from one and the column from zero.
fn letter(rt: &Runtime<State>, line: usize, column: usize) -> (f32, f32) {
    let [x, y, ..] = rect(rt, &text_key(rt.state.editor.front.unwrap()));
    let style = rt.state.code_font.style();
    let digit = rune::text::advance("0", style);
    let x = x + PAD_X + (column as f32 + 0.5) * digit;
    (x, y + PAD_Y + (line as f32 - 0.5) * style.line_px())
}

fn shows_a_value(s: &State) -> bool {
    s.editor.language.has_a_value()
}

/// R10, RN-57: Quick Evaluate shows the value of the name at the caret over the code, with the keys and with a click with
/// Option; an object is open, and the arrows go through it. Escape closes it, and so does the program that goes on.
#[test]
fn r10_rn57_a_value_over_the_code() {
    let project = project();
    let mut rt = window(&project);
    let inspector = served(&mut rt, project.root());
    stands_with_values(&inspector);
    until_it_stands(&mut rt, true);
    caret(&mut rt, 2);
    press_keys(&mut rt, "alt-cmd-f8");
    wait_until(&mut rt, "the value", shows_a_value);
    let id = value_key("q/id");
    let there = |rt: &mut Runtime<State>, is_there: bool| {
        for _ in 0..2_000 {
            settle(rt, 1);
            if rt.find(&id).is_some() == is_there {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("{id}: {is_there}");
    };
    there(&mut rt, true);
    assert_eq!(words(&rt, &value_key("q")), "two = Order");
    assert_eq!(words(&rt, &id), "id = 5");
    press_keys(&mut rt, "left");
    there(&mut rt, false);
    press_keys(&mut rt, "right");
    there(&mut rt, true);
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);
    assert!(!shows_a_value(&rt.state) && rt.find(HOVER).is_none());

    let (x, y) = letter(&rt, 3, 1);
    rt.pointer_move(x, y);
    rt.physical_input(PhysicalInput::Modifiers(Mods::ALT));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
    wait_until(&mut rt, "the value of the click", shows_a_value);
    settle(&mut rt, 2);
    assert_eq!(words(&rt, &value_key("q")), "three = 7");
    assert!(!rt.state.editor.front().unwrap().edit.has_extra_carets());

    run(&mut rt, plugin::RESUME, &[]);
    inspector.event_of("Debugger.resumed", "{}");
    wait_until(&mut rt, "the program runs", |s| !shows_a_value(s));
}

/// R11, RN-58: while a program stands the pointer that rests on a name shows its value, and the program is asked so that
/// nothing changes in it; for a function there is none.
#[test]
fn r11_rn58_the_value_under_the_pointer() {
    let project = project();
    let mut rt = window(&project);
    let inspector = served(&mut rt, project.root());
    let rests = |rt: &mut Runtime<State>, line: usize| {
        let (x, y) = letter(rt, line, 1);
        rt.pointer_move(x, y);
        settle(rt, 40);
    };
    rests(&mut rt, 2);
    assert!(inspector.asked("Debugger.evaluateOnCallFrame").is_empty());
    stands_with_values(&inspector);
    until_it_stands(&mut rt, true);
    settle(&mut rt, 2);
    rests(&mut rt, 4);
    wait_until(&mut rt, "the value", shows_a_value);
    let asked = inspector
        .asked("Debugger.evaluateOnCallFrame")
        .pop()
        .unwrap();
    assert!(asked.contains(r#""expression":"four""#), "{asked}");
    assert!(asked.contains(r#""throwOnSideEffect":true"#), "{asked}");
    // Away from the name and from the popup.
    let (x, y) = letter(&rt, 1, 40);
    rt.pointer_move(x, y);
    settle(&mut rt, 30);
    assert!(!shows_a_value(&rt.state));

    rests(&mut rt, 1);
    wait_for("the question", || {
        settle(&mut rt, 1);
        let asked = inspector.asked("Debugger.evaluateOnCallFrame");
        asked
            .last()?
            .contains(r#""expression":"one""#)
            .then_some(())
    });
    settle(&mut rt, 4);
    assert!(!shows_a_value(&rt.state));
}

/// Of `b.js`, whose third line is the one where [`stands_with_values`] stops.
const CODE: &str = "function inner(order, count) {
  const id = order.id;
  return id + count;
}
";

fn until_there(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..2_000 {
        settle(rt, 1);
        if rt.find(key).is_some() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("no {key}");
}

/// R11, RN-58: the values of the variables stand after the lines of the function up to the one where the program stands; a
/// press on one opens it over its name. They follow what the person changes and go with the stop.
#[test]
fn r11_rn58_the_values_in_the_code() {
    let project = TestProject::new().file("a.js", TEXT).file("b.js", CODE);
    let mut rt = window(&project);
    let inspector = served(&mut rt, project.root());
    stands_with_values(&inspector);
    until_it_stands(&mut rt, true);
    let id = |rt: &Runtime<State>| rt.state.editor.front.unwrap();
    wait_until(&mut rt, "the file", |s| {
        s.editor.front().is_some_and(|tab| tab.name == "b.js")
    });
    let tab = id(&rt);
    let key = |line: usize, name: &str| inline::value_key(tab, line - 1, name);
    until_there(&mut rt, &key(1, "order"));
    assert_eq!(words(&rt, &key(1, "order")), "order: Order {id: 5}");
    assert_eq!(words(&rt, &key(1, "count")), "count: 1");
    assert_eq!(words(&rt, &key(2, "order")), "order: Order {id: 5}");
    assert_eq!(words(&rt, &key(3, "count")), "count: 1");
    assert!(
        rt.find(&key(3, "id")).is_none(),
        "the program has not said it"
    );
    let [x, y, ..] = rect(&rt, &key(3, "count"));
    let (end, middle) = letter(&rt, 3, "  return id + count;".len());
    assert!(
        x > end && (y - middle).abs() < 20.,
        "{x} {end} {y} {middle}"
    );

    click(&mut rt, &key(2, "order"));
    wait_until(&mut rt, "the value", shows_a_value);
    press_keys(&mut rt, "escape");
    let new = [(plugin::ELEMENT, "s0/count"), (plugin::TEXT, "count + 6")];
    run(&mut rt, plugin::SET_VALUE_TO, &new);
    for _ in 0..2_000 {
        settle(&mut rt, 1);
        if words(&rt, &key(3, "count")) == "count: 7" {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(words(&rt, &key(3, "count")), "count: 7");

    inspector.event_of("Debugger.resumed", "{}");
    wait_until(&mut rt, "nothing stands", |s| {
        s.editor.parts.debugger.standing.is_none()
    });
    settle(&mut rt, 2);
    assert!(rt.find(&key(1, "order")).is_none());
}

/// R11: without the setting the code has no values.
#[test]
fn r11_rn58_the_values_in_the_code_are_a_setting() {
    let settings = "[debugger]\nshow-values-inline = false\n";
    let project = TestProject::new()
        .file("a.js", TEXT)
        .file("b.js", CODE)
        .settings(settings);
    let mut rt = window(&project);
    let inspector = served(&mut rt, project.root());
    stands_with_values(&inspector);
    until_it_stands(&mut rt, true);
    until_row(&mut rt, "s0/order");
    settle(&mut rt, 10);
    let tab = rt.state.editor.front.unwrap();
    assert!(rt.find(&inline::value_key(tab, 0, "order")).is_none());
}

/// R21, RN-49, RN-58: a watch is worked out at the stop and stands over the variables; one in the code stands after its
/// line too. They are added from the field, paused and taken away.
#[test]
fn r21_rn49_the_watches_of_a_stop() {
    let project = project();
    let mut rt = window(&project);
    let inspector = served(&mut rt, project.root());
    stands_with_values(&inspector);
    until_it_stands(&mut rt, true);
    until_row(&mut rt, "s0/order");
    run(&mut rt, plugin::NEW_WATCH, &[]);
    wait_until(&mut rt, "the field", |s| s.palettes.open.is_some());
    type_text(&mut rt, "two");
    press_keys(&mut rt, "enter");
    until_row(&mut rt, "w1");
    assert_eq!(known(&rt.state, "w1").as_deref(), Some("Order"));
    let asked = inspector.asked("Debugger.evaluateOnCallFrame");
    let asked = asked.iter().find(|it| it.contains(r#""expression":"two""#));
    assert!(asked.unwrap().contains(r#""timeout":5000"#), "{asked:?}");
    let top = |rt: &Runtime<State>, node: &str| rect(rt, &row_key(WINDOW, node))[1];
    assert!(top(&rt, "w1") < top(&rt, "s0"));

    // In the code: the name at the caret is in the field already.
    caret(&mut rt, 4);
    run(&mut rt, plugin::INLINE_WATCH, &[]);
    wait_until(&mut rt, "the field", |s| s.palettes.open.is_some());
    let open = rt.state.palettes.open.as_ref().unwrap();
    assert_eq!(open.query.text, "four");
    press_keys(&mut rt, "enter");
    let tab = rt.state.editor.front.unwrap();
    until_there(&mut rt, &inline::value_key(tab, 3, "w2"));
    assert_eq!(words(&rt, &inline::value_key(tab, 3, "w2")), "four = 7");
    until_row(&mut rt, "w2");

    press_keys(&mut rt, "alt-f8");
    wait_until(&mut rt, "the focus is in the field", |s| {
        s.editor.parts.debugger.evaluating.field.focused
    });
    type_text(&mut rt, "nope");
    press_keys(&mut rt, "shift-cmd-enter");
    until_row(&mut rt, "w3");
    assert_eq!(
        known(&rt.state, "w3").as_deref(),
        Some("ReferenceError: nope is not defined")
    );
    let watches = |rt: &Runtime<State>| -> Vec<String> {
        let project = rt.state.project.as_ref().unwrap();
        let breakpoints = project.debugger.breakpoints.lock();
        let all = breakpoints.watches.all().iter();
        all.map(|watch| watch.expression.clone()).collect()
    };
    run(&mut rt, plugin::WATCH_UP, &[(plugin::ELEMENT, "w3")]);
    run(&mut rt, plugin::REMOVE_WATCH, &[(plugin::ELEMENT, "w1")]);
    assert_eq!(watches(&rt), ["nope", "four"]);
    run(&mut rt, plugin::EDIT_WATCH, &[(plugin::ELEMENT, "w3")]);
    wait_until(&mut rt, "the field", |s| s.palettes.open.is_some());
    press_keys(&mut rt, "cmd-a");
    type_text(&mut rt, "two");
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "another expression", |s| known(s, "w4").is_some());
    assert_eq!(watches(&rt), ["two", "four"]);

    run(&mut rt, plugin::PAUSE_WATCHES, &[]);
    for _ in 0..2_000 {
        settle(&mut rt, 1);
        if crate::testing::tree_text(&rt).contains("not evaluated") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(crate::testing::tree_text(&rt).contains("not evaluated"));
    run(&mut rt, plugin::REMOVE_WATCHES, &[]);
    assert_eq!(watches(&rt), [""; 0]);
}

/// R21, RN-50: what the program writes is in the console with its line; an object opens there. The program runs the code
/// of the field, in the call where it stands and while it runs.
#[test]
fn r21_rn50_the_console() {
    let project = project();
    let mut rt = window(&project);
    let inspector = served(&mut rt, project.root());
    stands_with_values(&inspector);
    until_it_stands(&mut rt, true);
    let stack = r#""stackTrace": {"callFrames": [{"scriptId": "2", "url": "", "lineNumber": 3, "columnNumber": 0}]}"#;
    let object = r#"{"type": "object", "description": "Order", "objectId": "the order"}"#;
    inspector.event_of(
        "Runtime.consoleAPICalled",
        &format!(r#"{{"type": "warning", "args": [{{"type": "string", "value": "careful"}}, {object}], {stack}}}"#),
    );
    let lines = |s: &State| s.editor.parts.debugger.console.words();
    wait_until(&mut rt, "the message", |s| !lines(s).is_empty());
    assert_eq!(lines(&rt.state), ["careful Order"]);
    settle(&mut rt, 2);
    click(&mut rt, tab_key(true));
    settle(&mut rt, 2);
    // The line of the message leads to the code.
    let place = format!("{}-place", super::console::line_key(1));
    assert_eq!(words(&rt, &place), "b.js:4");
    click(&mut rt, &place);
    wait_until(&mut rt, "the line", |s| {
        s.editor
            .front()
            .is_some_and(|tab| tab.name == "b.js" && tab.caret_line == 3)
    });
    let object = value_key("c1-1");
    until_there(&mut rt, &object);
    click(&mut rt, &object);
    until_there(&mut rt, &value_key("c1-1/id"));
    assert_eq!(words(&rt, &value_key("c1-1/id")), "id = 5");

    run(&mut rt, plugin::SHOW_CONSOLE, &[]);
    let field = |s: &State| s.editor.parts.debugger.evaluating.field.clone();
    wait_until(&mut rt, "the focus is in the field", |s| field(s).focused);
    type_text(&mut rt, "three");
    press_keys(&mut rt, "enter");
    assert_eq!(field(&rt.state).text, "");
    wait_until(&mut rt, "the value", |s| lines(s).len() == 3);
    assert_eq!(lines(&rt.state)[1..], ["three", "7"]);
    assert!(inspector.asked("Runtime.evaluate").is_empty());

    inspector.event_of("Debugger.resumed", "{}");
    wait_until(&mut rt, "nothing stands", |s| {
        s.editor.parts.debugger.standing.is_none()
    });
    type_text(&mut rt, "await 11");
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "the value", |s| lines(s).len() == 5);
    assert_eq!(lines(&rt.state)[3..], ["await 11", "11"]);
    let asked = inspector.asked("Runtime.evaluate").pop().unwrap();
    assert!(asked.contains(r#""awaitPromise":true"#), "{asked}");

    click(&mut rt, super::console::CLEAR);
    settle(&mut rt, 2);
    assert_eq!(lines(&rt.state), [""; 0]);
}

/// R22, RN-55: Shift+F7 lists the calls of the statement where the program stands, Enter goes into the chosen one.
#[test]
fn r22_rn55_a_step_into_a_chosen_call() {
    let code =
        "function outer(o) {\n  let a;\n  a = add(o.first(1), o.second(2));\n  return a;\n}\n";
    let project = TestProject::new().file("a.js", TEXT).file("b.js", code);
    let mut rt = window(&project);
    let inspector = served(&mut rt, project.root());
    stands_with_values(&inspector);
    until_it_stands(&mut rt, true);
    wait_until(&mut rt, "the file", |s| {
        s.editor.front().is_some_and(|tab| tab.name == "b.js")
    });
    press_keys(&mut rt, "shift-f7");
    settle(&mut rt, 2);
    let titles: Vec<String> = menu(&rt).into_iter().map(|(title, _)| title).collect();
    assert_eq!(titles, ["add(…)", "o.first(…)", "o.second(…)"]);
    press_keys(&mut rt, "down");
    press_keys(&mut rt, "enter");
    wait_for("the question", || {
        settle(&mut rt, 1);
        inspector.asked("Debugger.getPossibleBreakpoints").pop()
    });
    let asked = inspector
        .asked("Debugger.getPossibleBreakpoints")
        .pop()
        .unwrap();
    assert!(asked.contains(r#""columnNumber":12"#), "{asked}");
    wait_for("the step", || {
        (!inspector.asked("Debugger.stepInto").is_empty()).then_some(())
    });
}

/// R22, RN-44: the window of all the breakpoints: the one of the caret is chosen, the arrows go over the list, what is
/// turned and typed works at once, Backspace takes one away and Restore Breakpoint brings it back; F4 goes to the code.
#[test]
fn r22_rn44_the_window_of_all_the_breakpoints() {
    let project = project();
    let mut rt = window(&project);
    for (path, line) in [("a.js", 1), ("a.js", 3), ("b.js", 0)] {
        let opened = rt.state.project.as_ref().unwrap();
        opened.debugger.breakpoints.lock().toggle(path, line);
    }
    caret(&mut rt, 4);
    press_keys(&mut rt, "shift-cmd-f8");
    until_there(&mut rt, list::CARD);
    let selected = |rt: &Runtime<State>| {
        let dialog = rt.state.editor.parts.debugger.dialog.as_ref();
        dialog.expect("the window").selected
    };
    assert_eq!(selected(&rt), Some(2), "the one of the line of the caret");
    assert_eq!(words(&rt, &list::row_key(Some(2))), "a.js:4");
    press_keys(&mut rt, "up");
    settle(&mut rt, 2);
    assert_eq!(selected(&rt), Some(1));
    click(&mut rt, &list::turn_key(Turned::SaysHit));
    click(&mut rt, list::CONDITION);
    settle(&mut rt, 2);
    type_text(&mut rt, "id > 5");
    press_keys(&mut rt, "enter");
    settle(&mut rt, 2);
    let first = all(&rt).remove(0);
    assert!(first.says_hit && first.is_on);
    assert_eq!(first.condition, "id > 5");
    assert_eq!(words(&rt, &list::row_key(Some(1))), "a.js:2, id > 5");
    press_keys(&mut rt, "space");
    assert!(!all(&rt)[0].is_on);
    press_keys(&mut rt, "backspace");
    settle(&mut rt, 2);
    assert_eq!(places(&rt), ["a.js:4", "b.js:1"]);
    assert_eq!(selected(&rt), Some(2));
    run(&mut rt, plugin::RESTORE, &[]);
    assert_eq!(places(&rt), ["a.js:4", "b.js:1", "a.js:2"]);

    // Which errors stop the program.
    for _ in 0..4 {
        press_keys(&mut rt, "down");
    }
    settle(&mut rt, 2);
    assert_eq!(selected(&rt), None);
    press_keys(&mut rt, "space");
    let settings = rt.state.project.as_ref().unwrap().settings.clone();
    wait_until(&mut rt, "the setting", |_| {
        editor::code_view::settings::choice(&settings, ERRORS) == plugin::UNCAUGHT
    });
    click(&mut rt, list::NAMES);
    type_text(&mut rt, "TypeError, RangeError");
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "the names", |s| {
        let project = s.project.as_ref().unwrap();
        super::wanted(&project.debugger, &project.settings).error_names
            == ["TypeError", "RangeError"]
    });

    click(&mut rt, &list::row_key(Some(3)));
    press_keys(&mut rt, "f4");
    wait_until(&mut rt, "the code", |s| {
        s.editor.front().is_some_and(|tab| tab.name == "b.js")
    });
    settle(&mut rt, 2);
    assert!(rt.find(list::CARD).is_none());
}

/// R22, RN-59: with the settings the window Debug does not come at a stop and goes with the last program, a click turns a
/// breakpoint off, and the pointer shows no value.
#[test]
fn r22_rn59_the_settings_of_the_debugger() {
    let settings = "[debugger]\nshow-window-at-stop = false\nhide-window-at-end = true\n\
                    click-removes-breakpoint = false\nvalues-under-the-pointer = false\n";
    let project = project().settings(settings);
    let mut rt = window(&project);
    press_the_number(&mut rt, 2);
    click(&mut rt, &mark_key(1));
    settle(&mut rt, 2);
    assert!(!all(&rt)[0].is_on, "it is off, not away");
    let inspector = served(&mut rt, project.root());
    stands_with_values(&inspector);
    until_it_stands(&mut rt, true);
    settle(&mut rt, 4);
    let is_shown = |s: &State| s.shell.places.is_shown(WINDOW);
    assert!(!is_shown(&rt.state));
    let (x, y) = letter(&rt, 4, 1);
    rt.pointer_move(x, y);
    settle(&mut rt, 60);
    assert!(inspector.asked("Debugger.evaluateOnCallFrame").is_empty());
    run(&mut rt, plugin::EVALUATE, &[]);
    wait_until(&mut rt, "the window", is_shown);
    let opened = rt.state.project.as_ref().unwrap();
    let runs = opened.debugger.runs.clone();
    runs.end(runs.all()[0].id);
    wait_until(&mut rt, "the window is hidden", |s| !is_shown(s));
}

/// R22, RN-40: the menu of a line offers a breakpoint in each function inside of it; it stands in the text before the function
/// and goes with a click.
#[test]
fn r22_rn40_a_breakpoint_in_a_function_of_a_line() {
    let project = TestProject::new().file("a.js", "one\nlist.map((x) => x + 1);\n");
    let mut rt = window(&project);
    let opens = |rt: &mut Runtime<State>| {
        let (x, y) = number(rt, 2);
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(rt, 2);
    };
    opens(&mut rt);
    choose(&mut rt, "Add Breakpoint in (x) => …");
    let there = all(&rt).remove(0);
    assert_eq!((there.line, there.column), (1, Some(16)));
    let mark = rect(&rt, &inside_key(1));
    let (x, y) = letter(&rt, 2, 16);
    assert!(mark[0] < x && x - mark[0] < 20., "{mark:?} {x}");
    assert!(mark[1] < y && y - mark[1] < 20., "{mark:?} {y}");
    let project = rt.state.project.as_ref().unwrap();
    let wanted = super::wanted(&project.debugger, &project.settings);
    assert_eq!(wanted.breakpoints[0].at.column, 16);
    opens(&mut rt);
    let titles: Vec<String> = menu(&rt).into_iter().map(|(title, _)| title).collect();
    assert!(
        !titles
            .iter()
            .any(|title| title.starts_with("Add Breakpoint in")),
        "{titles:?}"
    );
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);
    click(&mut rt, &inside_key(1));
    assert_eq!(places(&rt), [""; 0]);
}

/// R12, RN-61, RN-62: Attach to Process lists what listens, with another port over it; the debugger waits at the port for a
/// program, and Stop leaves it.
#[test]
fn r12_rn61_the_debugger_waits_for_a_program() {
    let project = project();
    let mut rt = window(&project);
    let shown = |s: &State| s.palettes.open.as_ref().map(|open| open.kind);
    press_keys(&mut rt, "alt-shift-f5");
    wait_until(&mut rt, "the list", |s| shown(s) == Some(Kind::PickList));
    let texts = |rt: &Runtime<State>| crate::testing::tree_text(rt);
    for _ in 0..2_000 {
        settle(&mut rt, 1);
        if texts(&rt).contains("Attach to Another Port…") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        texts(&rt).contains("Attach to Another Port…"),
        "{}",
        texts(&rt)
    );
    press_keys(&mut rt, "escape");
    run(&mut rt, plugin::ANOTHER_PORT, &[]);
    wait_until(&mut rt, "the field", |s| shown(s) == Some(Kind::Prompt));
    type_text(&mut rt, "example.com:9229");
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "why not", |s| {
        s.palettes
            .open
            .as_ref()
            .is_some_and(|open| open.note.is_some())
    });
    // A port where nobody is: the system gave it a moment ago.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let to_the_port = |rt: &mut Runtime<State>| {
        press_keys(rt, "cmd-a");
        type_text(rt, &port.to_string());
        press_keys(rt, "enter");
    };
    to_the_port(&mut rt);
    wait_until(&mut rt, "the refusal", |s| {
        !s.shell.cards.commands.is_empty()
    });
    assert!(
        !rt.state.editor.parts.debugger.is_debugged,
        "the project is not trusted"
    );
    rt.state.project.as_ref().unwrap().trust.set(true);
    run(&mut rt, plugin::ANOTHER_PORT, &[]);
    wait_until(&mut rt, "the field", |s| shown(s) == Some(Kind::Prompt));
    to_the_port(&mut rt);
    wait_until(&mut rt, "the debugger waits", |s| {
        s.editor.parts.debugger.is_debugged
    });
    until_there(&mut rt, NOTHING);
    let said = format!("Waiting for a program at port {port}");
    assert_eq!(element(&rt, NOTHING).text.as_deref(), Some(said.as_str()));
    run(&mut rt, plugin::STOP, &[]);
    wait_until(&mut rt, "it is over", |s| {
        !s.editor.parts.debugger.is_debugged
    });
}

/// R21, RN-50: the names of the call come under the field with the first letter, after a dot the ones of the value; Tab and
/// Enter put the chosen one in, and Enter works out what is whole.
#[test]
fn r21_rn50_the_names_under_the_field() {
    let project = project();
    let mut rt = window(&project);
    let inspector = served(&mut rt, project.root());
    stands_with_values(&inspector);
    until_it_stands(&mut rt, true);
    until_row(&mut rt, "s0/order");
    run(&mut rt, plugin::EVALUATE, &[]);
    let own = |s: &State| s.editor.parts.debugger.evaluating.field.clone();
    wait_until(&mut rt, "the focus is in the field", |s| own(s).focused);
    type_text(&mut rt, "or");
    until_there(&mut rt, &complete::row_key(0));
    assert_eq!(words(&rt, &complete::row_key(0)), "order");
    press_keys(&mut rt, "tab");
    assert_eq!(own(&rt.state).text, "order");
    settle(&mut rt, 2);
    assert!(rt.find(complete::LIST).is_none());
    type_text(&mut rt, ".");
    until_there(&mut rt, &complete::row_key(1));
    assert_eq!(words(&rt, &complete::row_key(0)), "id");
    assert!(
        rt.find(&complete::row_key(2)).is_none(),
        "a number is no name"
    );
    press_keys(&mut rt, "down");
    press_keys(&mut rt, "enter");
    assert_eq!(own(&rt.state).text, "order.total");
    press_keys(&mut rt, "enter");
    until_row(&mut rt, RESULT);
    let asked = inspector.asked("Debugger.evaluateOnCallFrame");
    let names = asked.iter().find(|it| it.contains("getOwnPropertyNames"));
    assert!(names.unwrap().contains(r#""throwOnSideEffect":true"#));
}

/// R22, RN-45: Alt+Enter on the line of a breakpoint offers to take it away, to turn it off and to give it a condition.
#[test]
fn r22_rn45_what_can_be_done_with_the_breakpoint_of_a_line() {
    let project = project();
    let mut rt = window(&project);
    caret(&mut rt, 2);
    let titles = |rt: &Runtime<State>| -> Vec<String> {
        let rows = super::margin::rows(&rt.state.editor).into_iter();
        rows.map(|row| match row {
            Row::Command(refactoring) => refactoring.title,
            Row::Edits { title, .. } => title,
        })
        .collect()
    };
    assert_eq!(titles(&rt), [""; 0]);
    run(&mut rt, plugin::TOGGLE, &[]);
    let offered = [
        "Remove Breakpoint",
        "Disable Breakpoint",
        "Edit Condition of the Breakpoint…",
    ];
    assert_eq!(titles(&rt), offered);
    run(&mut rt, plugin::TURN, &[]);
    assert_eq!(titles(&rt)[1], "Enable Breakpoint");
}

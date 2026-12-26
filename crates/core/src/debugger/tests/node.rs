//! The debugger with the real Node.js, on a program in a folder of the test. Node.js 22 or newer has to be in `PATH`, so
//! these are not a part of the usual run: what they found is written down in the shapes of the other tests.

use std::{
    fs,
    process::{Child, Command, Stdio},
    thread,
};

use futures_lite::future::block_on;

use super::{super::testing::wait_for, *};

struct Run {
    place: tempfile::TempDir,
    root: PathBuf,
    session: Session,
    program: Option<Child>,
    heard: async_channel::Receiver<Said>,
}

impl Run {
    fn new(files: &[(&str, &str)], breakpoints: &[(&str, u32)]) -> Self {
        let place = tempfile::tempdir().unwrap();
        // The inspector tells of the real path, and the one of a temporary folder has a link in it.
        let root = place.path().canonicalize().unwrap().join("the project");
        for (name, text) in files {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let breakpoints = breakpoints.iter().enumerate();
        let breakpoints = breakpoints.map(|(id, (file, line))| {
            Breakpoint::new(id as u64, root.join(file), Spot::new(*line, 0))
        });
        let wanted = Wanted {
            root: root.clone(),
            breakpoints: breakpoints.collect(),
            ..Wanted::default()
        };
        let (said, heard) = async_channel::unbounded();
        let folder = place.path().join("a session");
        let session = Session::start(folder, wanted, said, || {}).unwrap();
        Self {
            place,
            root,
            session,
            program: None,
            heard,
        }
    }

    fn starts(&mut self, file: &str) {
        let program = Command::new("node")
            .arg(file)
            .current_dir(&self.root)
            .envs(self.session.environment(""))
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        self.program = Some(program.expect("Node.js in PATH"));
    }

    /// Waits for the next stop after the `number` first ones of a thread: the thread, and where it stands.
    fn stands(&self, number: u64) -> (ThreadKey, String) {
        wait_for("a stop", || {
            let threads = self.session.threads().into_iter();
            let mut stops = threads.filter_map(|thread| Some((thread.key, thread.stop?)));
            let (key, stop) = stops.find(|(_, stop)| stop.number == number)?;
            let Place::File(path, at) = &stop.frames[0].place else {
                panic!("{:?}", stop.frames[0]);
            };
            let path = path.strip_prefix(&self.root).unwrap_or(path);
            Some((key, format!("{}:{}", path.display(), at.line + 1)))
        })
    }

    fn ends(mut self) -> String {
        let program = self.program.take().unwrap();
        let output = program.wait_with_output().unwrap();
        assert!(self.place.path().exists());
        String::from_utf8(output.stdout).unwrap()
    }
}

const MAIN: &str = "import { add } from './b.ts';
interface Cart { items: number[] }
function total(cart: Cart): number {
  let sum = 0;
  for (const item of cart.items) sum = add(sum, item);
  return sum;
}
console.log(total({ items: [1, 2] }));
";
const ADD: &str = "export function add(a: number, b: number): number {
  const c = a + b;
  return c;
}
";

/// R7: TypeScript as Node.js runs it: a stop in a module, the steps, a value, the end of the program.
#[test]
#[ignore = "needs Node.js"]
fn r7_real_a_program_in_typescript() {
    let mut run = Run::new(
        &[
            ("a.ts", MAIN),
            ("b.ts", ADD),
            ("package.json", r#"{"type":"module"}"#),
        ],
        &[("b.ts", 1)],
    );
    run.starts("a.ts");
    let (thread, at) = run.stands(1);
    assert_eq!(at, "b.ts:2");
    let stop = run.session.threads().remove(0).stop.unwrap();
    let functions: Vec<&str> = stop
        .frames
        .iter()
        .map(|frame| frame.function.as_str())
        .collect();
    assert_eq!(functions[..2], ["add", "total"]);
    let params = json!({"callFrameId": stop.frames[0].id, "expression": "a + b * 10"});
    let value = block_on(
        run.session
            .ask(&thread, "Debugger.evaluateOnCallFrame", params),
    );
    assert_eq!(value.unwrap()["result"]["value"], 10);
    for (number, (go, expected)) in [
        (Go::Over, "b.ts:3"),
        (Go::Out, "a.ts:5"),
        // The next turn of the loop, then the call in it.
        (Go::Into, "a.ts:5"),
        (Go::Into, "b.ts:2"),
        (Go::To(run.root.join("a.ts"), Spot::new(5, 0)), "a.ts:6"),
    ]
    .into_iter()
    .enumerate()
    {
        run.session.go(&thread, go.clone());
        assert_eq!(run.stands(number as u64 + 2).1, expected, "{go:?}");
    }
    run.session.go(&thread, Go::Resume);
    assert_eq!(run.ends(), "3\n");
}

/// R7: CommonJS that a compiler made, with its map: the breakpoint is in the source; a step over a `require` comes to the
/// next line, and what was loaded has its breakpoints.
#[test]
#[ignore = "needs Node.js"]
fn r7_real_a_program_that_was_compiled() {
    let source = "enum Kind { One, Two }\n\nexport class Shop {\n  constructor(private readonly name: string) {}\n  \
        greet(kind: Kind): string {\n    const word = kind === Kind.One ? 'one' : 'two';\n    \
        return `${this.name} ${word}`;\n  }\n}\nconsole.log(new Shop('s').greet(Kind.Two));\n";
    let made = "'use strict';\nvar Kind;\n(function (Kind) { Kind[Kind[\"One\"] = 0] = \"One\"; })(Kind || (Kind = {}));\n\
        class Shop {\n    constructor(name) { this.name = name; }\n    greet(kind) {\n        \
        const word = kind === Kind.One ? 'one' : 'two';\n        return `${this.name} ${word}`;\n    }\n}\n\
        console.log(new Shop('s').greet(Kind.Two));\n//# sourceMappingURL=c.js.map\n";
    let map = r#"{"version":3,"sources":["../src/c.ts"],"names":[],"mappings":";AAAA;AAAA;AAEA;IACE;IACA;QACE;QACA;IACF;AACF;AACA;"}"#;
    let main =
        "'use strict';\nconst one = 1;\nconst c = require('./dist/c.js');\nconsole.log(one);\n";
    let files = [
        ("src/c.ts", source),
        ("dist/c.js", made),
        ("dist/c.js.map", map),
        ("main.js", main),
    ];
    let mut run = Run::new(&files, &[("main.js", 1), ("src/c.ts", 5)]);
    run.starts("main.js");
    let (thread, at) = run.stands(1);
    assert_eq!(at, "main.js:2");
    run.session.go(&thread, Go::Over);
    assert_eq!(run.stands(2).1, "main.js:3");
    run.session.go(&thread, Go::Over);
    assert_eq!(run.stands(3).1, "src/c.ts:6");
    run.session.go(&thread, Go::Resume);
    assert_eq!(run.ends(), "s two\n1\n");

    // Without the breakpoint in it the step comes to its end.
    let mut run = Run::new(&files, &[("main.js", 2), ("src/c.ts", 90)]);
    run.starts("main.js");
    let (thread, at) = run.stands(1);
    assert_eq!(at, "main.js:3");
    run.session.go(&thread, Go::Over);
    assert_eq!(run.stands(2).1, "main.js:4");
    run.session.go(&thread, Go::Resume);
    assert_eq!(run.ends(), "s two\n1\n");
}

/// R7, RN-56: a step into `emit` comes to the listener; a step into a library to the function that it was given.
#[test]
#[ignore = "needs Node.js"]
fn r7_real_a_step_into_the_code_of_others() {
    let main = "'use strict';\nconst lib = require('lib');\nconst { EventEmitter } = require('node:events');\n\
        const e = new EventEmitter();\ne.on('x', () => {\n  e.y = 1;\n});\ne.emit('x');\n\
        lib.each([1], x => {\n  e.z = x;\n});\n";
    let lib = "'use strict';\nexports.each = (list, f) => {\n  for (const x of list) f(x);\n};\n";
    let files = [("main.js", main), ("node_modules/lib/index.js", lib)];
    let mut run = Run::new(&files, &[("main.js", 7), ("main.js", 8)]);
    run.starts("main.js");
    let (thread, at) = run.stands(1);
    assert_eq!(at, "main.js:8");
    run.session.go(&thread, Go::Into);
    assert_eq!(run.stands(2).1, "main.js:6");
    run.session.go(&thread, Go::Resume);
    assert_eq!(run.stands(3).1, "main.js:9");
    run.session.go(&thread, Go::Into);
    assert_eq!(run.stands(4).1, "main.js:10");
    run.session.go(&thread, Go::Resume);
    assert_eq!(run.ends(), "");
}

/// R12, RN-63: a process that the program starts and a worker are threads of the same session.
#[test]
#[ignore = "needs Node.js"]
fn r12_real_the_processes_and_the_workers() {
    let main = "import { fork } from 'node:child_process';\nimport { Worker } from 'node:worker_threads';\n\
        const end = it => new Promise(done => it.once('exit', done));\n\
        await end(new Worker(new URL('./w.mjs', import.meta.url)));\n\
        await end(fork(new URL('./c.cjs', import.meta.url).pathname.replaceAll('%20', ' ')));\nconsole.log('end');\n";
    let files = [
        ("main.mjs", main),
        ("w.mjs", "const w = 1;\nconsole.log(w);\n"),
        ("c.cjs", "const c = 1;\nconsole.log(c);\n"),
    ];
    let mut run = Run::new(&files, &[("w.mjs", 1), ("c.cjs", 1)]);
    run.starts("main.mjs");
    let (worker, at) = run.stands(1);
    assert_eq!((at.as_str(), worker.thread.is_empty()), ("w.mjs:2", false));
    run.session.go(&worker, Go::Resume);
    let child = wait_for("the child", || {
        let threads = run.session.threads().into_iter();
        let mut stops = threads.filter(|it| it.stop.is_some() && it.key.process != worker.process);
        stops.next()
    });
    assert_eq!(child.name, "c.cjs");
    run.session.go(&child.key, Go::Resume);
    assert_eq!(run.ends(), "1\n1\nend\n");
}

/// R9, R10: the variables of a stopped program, what is in them, expressions, and another value for a variable and for a
/// part of an object.
#[test]
#[ignore = "needs Node.js"]
fn r9_r10_real_the_values_of_a_program() {
    use super::super::inspect::{Manner, Place as At};

    let main = "'use strict';
class Item { #secret = 1; constructor(n) { this.n = n; } get twice() { return this.n * 2; } }
function look(first) {
  const map = new Map([['a', 1]]);
  const item = new Item(3);
  const o = { 'a b': 1, get bad() { throw new Error('no'); } };
  let changed = 1;
  return [o['a b'], changed];
}
console.log(JSON.stringify(look('x')));
";
    let mut run = Run::new(&[("main.js", main)], &[("main.js", 7)]);
    run.starts("main.js");
    let (thread, _) = run.stands(1);
    let session = run.session.clone();
    let stop = session.threads().remove(0).stop.unwrap();
    let frame = &stop.frames[0];
    let parts = |object: &str| block_on(session.parts(&thread, object)).unwrap();
    let object_of = |remote: &Remote| remote.object.clone().unwrap();
    let scope = &frame.scopes[0];
    assert_eq!(scope.kind, "local");
    let variables = parts(&object_of(&scope.object));
    let shown = |name: &str| {
        let found = variables.iter().find(|it| it.name == name);
        let value = found.unwrap().value.clone().unwrap();
        (
            value.text.clone(),
            value.preview.clone().unwrap_or_default(),
        )
    };
    assert_eq!(shown("first"), ("x".into(), String::new()));
    assert_eq!(shown("map"), ("Map(1)".into(), r#"{"a" => 1}"#.into()));
    assert_eq!(shown("item").1, "{#secret: 1, n: 3}");
    let of = |name: &str| {
        let found = variables.iter().find(|it| it.name == name);
        object_of(found.unwrap().value.as_ref().unwrap())
    };
    let names: Vec<String> = parts(&of("item")).into_iter().map(|it| it.name).collect();
    assert_eq!(names, ["n", "#secret", "[[Prototype]]"]);
    let bad = parts(&of("o"))
        .into_iter()
        .find(|it| it.name == "bad")
        .unwrap();
    assert!(bad.value.is_none() && bad.getter.is_some());
    assert_eq!(
        block_on(session.part(&thread, &of("o"), "bad")),
        Err("Error: no".into())
    );
    assert_eq!(
        block_on(session.part(&thread, &of("item"), "twice"))
            .unwrap()
            .text,
        "6"
    );

    let evaluate = |expression: &str, manner: Manner| {
        let value = block_on(session.evaluate(&thread, Some(frame), expression, manner));
        value.map(|value| value.text)
    };
    let still = Manner {
        changes_nothing: true,
        ..Manner::default()
    };
    assert_eq!(evaluate("item.twice + changed", still), Ok("7".into()));
    assert_eq!(evaluate("{a: 1}", still), Ok("Object".into()));
    assert_eq!(
        evaluate("nope", still),
        Err("ReferenceError: nope is not defined".into())
    );
    let error = evaluate("changed = 2", still).unwrap_err();
    assert!(error.starts_with("EvalError"), "{error}");
    assert_eq!(evaluate("changed", still), Ok("1".into()));

    let set = |place: At, expression: &str| {
        block_on(session.set_value(&thread, frame, &place, expression)).map(|value| value.text)
    };
    let variable = At::Variable {
        scope: 0,
        name: "changed".into(),
    };
    assert_eq!(set(variable, "first + 'y'"), Ok("xy".into()));
    // The object of the scope says how the variable was; the program says how it is.
    let now = block_on(session.variables(&thread, frame, &["changed", "no name", "nope"]));
    let now: Vec<(String, String)> = now
        .unwrap()
        .into_iter()
        .map(|it| (it.name, it.value.unwrap().text))
        .collect();
    assert_eq!(now, [("changed".to_owned(), "xy".to_owned())]);
    let part = At::Part {
        object: of("o"),
        name: "a b".into(),
    };
    assert_eq!(set(part, "[1, 2]"), Ok("Array(2)".into()));
    session.go(&thread, Go::Resume);
    assert_eq!(run.ends(), "[[1,2],\"xy\"]\n");
}

/// R7, R8, RN-42, RN-54: an error stops the program by its name and under a condition; Force Run to Cursor passes a
/// breakpoint on its way.
#[test]
#[ignore = "needs Node.js"]
fn r8_real_the_errors_and_the_way_past_a_breakpoint() {
    let main = "'use strict';
function find(id) {
  throw id % 2 ? new TypeError('no ' + id) : new RangeError('even ' + id);
}
for (const id of [3, 6, 7]) {
  try { find(id); } catch {}
}
const one = 1;
const two = 2;
console.log(one + two);
";
    let mut run = Run::new(&[("main.js", main)], &[("main.js", 7)]);
    let breakpoint = Breakpoint::new(0, run.root.join("main.js"), Spot::new(7, 0));
    run.session.want(Wanted {
        root: run.root.clone(),
        breakpoints: vec![breakpoint],
        errors: Errors::All,
        error_names: vec!["TypeError".into()],
        error_condition: "id > 5".into(),
        ..Wanted::default()
    });
    run.starts("main.js");
    let (thread, at) = run.stands(1);
    assert_eq!(at, "main.js:3");
    let stop = run.session.threads().remove(0).stop.unwrap();
    let Why::Error(error) = &stop.why else {
        panic!("{:?}", stop.why);
    };
    assert!(error.starts_with("TypeError: no 7"), "{error}");
    let last = run.root.join("main.js");
    run.session.go(&thread, Go::OnlyTo(last, Spot::new(9, 0)));
    assert_eq!(run.stands(2).1, "main.js:10");
    run.session.go(&thread, Go::Resume);
    assert_eq!(run.ends(), "3\n");
}

/// R21, RN-50: what the program writes to its console comes once, with its line; code is worked out while the program runs,
/// and code without an end is given up in its time.
#[test]
#[ignore = "needs Node.js"]
fn r21_real_the_console() {
    use super::super::{
        console::{Piece, What},
        inspect::Manner,
    };

    let main = "'use strict';
console.log('%ca%c is %o', 'color: red', '', { b: 1 });
console.group('outer');
console.warn('careful');
console.groupEnd();
console.table([{ a: 1 }]);
console.assert(false, 'not so');
console.trace('here');
let n = 1;
debugger;
globalThis.done = () => clearInterval(timer);
const timer = setInterval(() => {}, 1000);
";
    let mut run = Run::new(&[("main.js", main)], &[]);
    run.starts("main.js");
    let (thread, _) = run.stands(1);
    let mut said = Vec::new();
    while let Ok(message) = run.heard.try_recv() {
        let Some(Place::File(path, at)) = message.message.place else {
            panic!("{:?}", message.message);
        };
        assert!(path.ends_with("main.js"), "{path:?}");
        let words = |pieces: Vec<Piece>| {
            let words = pieces.into_iter().map(|piece| match piece {
                Piece::Text(text, _) => text.lines().next().unwrap_or_default().to_owned(),
                Piece::Value(value) => value.preview.unwrap_or(value.text),
            });
            words.collect::<String>()
        };
        said.push((
            at.line + 1,
            match message.message.what {
                What::Says(level, pieces) => format!("{level:?} {}", words(pieces)),
                What::Opens(pieces, _) => format!("opens {}", words(pieces)),
                What::Closes => "closes".to_owned(),
                What::Clears => "clears".to_owned(),
            },
        ));
    }
    // The text of a table and of a stack is made by Node.js: its own line is no line of the person.
    let expected = [
        (2, "Log a is {b: 1}"),
        (3, "opens outer"),
        (4, "Warning careful"),
        (5, "closes"),
        (6, "Log ┌─────────┬───┐"),
        (7, "Error Assertion failed: not so"),
        (8, "Log Trace: here"),
    ];
    let expected: Vec<(u32, String)> = expected.map(|(line, words)| (line, words.into())).into();
    assert_eq!(said, expected);

    let session = run.session.clone();
    let stop = session.threads().remove(0).stop.unwrap();
    let frame = Some(&stop.frames[0]);
    let within = Manner {
        within: Some(std::time::Duration::from_millis(200)),
        ..Manner::default()
    };
    let endless = block_on(session.evaluate(&thread, frame, "while (true) {}", within));
    assert_eq!(endless, Err("Execution was terminated".into()));
    let after = block_on(session.evaluate(&thread, frame, "n + 1", within));
    assert_eq!(after.unwrap().text, "2");
    session.go(&thread, Go::Resume);
    let code = |code: &str| block_on(session.run_code(&thread, code)).map(|value| value.text);
    wait_for("the end of the file", || {
        (code("typeof done") == Ok("function".into())).then_some(())
    });
    assert_eq!(
        code("const own = await Promise.resolve(5); own + 1"),
        Ok("6".into())
    );
    assert_eq!(code("own"), Ok("5".into()));
    assert_eq!(code("done()"), Ok("undefined".into()));
    drop(run.ends());
}

/// R22, RN-55: a step into the outer one of two calls, into a call that is not made, and the forced steps.
#[test]
#[ignore = "needs Node.js"]
fn r22_real_the_chosen_and_the_forced_steps() {
    let main = "'use strict';
function add(a, b) { return a + b; }
const o = { f(x) { debugger; return x; } };
function run(no) {
  debugger;
  const r = add(add(1, 2), o.f(3));
  const s = no && add(4, 5);
  const next = o.f(r + s);
  return next;
}
console.log(run(0));
";
    let mut run = Run::new(&[("main.js", main)], &[]);
    run.starts("main.js");
    let (thread, _) = run.stands(1);
    let session = run.session.clone();
    let file = || run.root.join("main.js");
    session.go(&thread, Go::Over);
    assert_eq!(run.stands(2).1, "main.js:6");
    let at = |line: u32, text: &str| {
        let column = main.lines().nth(line as usize).unwrap().find(text);
        Spot::new(line, column.unwrap() as u32)
    };
    session.go(&thread, Go::IntoCall(file(), at(5, "add(add"), at(5, ";")));
    // The inner `add` and `o.f` are on the way, which the step only enters and leaves.
    assert_eq!(run.stands(3).1, "main.js:2");
    let stop = session.threads().remove(0).stop.unwrap();
    let sum = block_on(session.evaluate(
        &thread,
        Some(&stop.frames[0]),
        "a * 10 + b",
        Default::default(),
    ));
    assert_eq!(sum.unwrap().text, "33", "the outer one: 3 and 3");
    session.go(&thread, Go::Out);
    // Nothing is left to do in the line of the call.
    assert_eq!(run.stands(4).1, "main.js:7");
    session.go(&thread, Go::IntoCall(file(), at(6, "add(4"), at(6, ";")));
    assert_eq!(run.stands(5).1, "main.js:8", "the call was not made");
    session.go(&thread, Go::ForceOver);
    assert_eq!(run.stands(6).1, "main.js:9", "past `debugger;`");
    session.go(&thread, Go::Resume);
    assert_eq!(run.ends(), "6\n");
}

/// R12, RN-61: a program that runs with `--inspect`: the debugger comes to it, stops it in a file that is loaded already, leaves
/// it running, and comes to the next one at the same port by itself.
#[test]
#[ignore = "needs Node.js"]
fn r12_real_a_program_that_runs_already() {
    let place = tempfile::tempdir().unwrap();
    let root = place.path().canonicalize().unwrap();
    let main = "'use strict';
let n = 0;
function tick() {
  n += 1;
  return n;
}
setInterval(tick, 20);
";
    fs::write(root.join("main.js"), main).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let start = || {
        let program = Command::new("node")
            .arg(format!("--inspect=127.0.0.1:{port}"))
            .arg("main.js")
            .current_dir(&root)
            .stderr(Stdio::null())
            .spawn();
        program.expect("Node.js in PATH")
    };
    let mut program = start();
    let wanted = Wanted {
        root: root.clone(),
        breakpoints: vec![Breakpoint::new(1, root.join("main.js"), Spot::new(3, 0))],
        ..Wanted::default()
    };
    let (said, _heard) = async_channel::unbounded();
    let session = Session::attach(port, None, wanted.clone(), said, || {}).unwrap();
    let stands = || {
        wait_for("a stop", || {
            let thread = session.threads().into_iter().next()?;
            let place = thread.stop?.frames[0].place.clone();
            Some((thread.key, place))
        })
    };
    let (first, at) = stands();
    assert_eq!(at, Place::File(root.join("main.js"), Spot::new(3, 2)));
    assert_eq!(session.waits_at(), None);
    program.kill().unwrap();
    program.wait().unwrap();
    wait_for("the end of it", || {
        (session.waits_at() == Some(port)).then_some(())
    });
    let mut program = start();
    let (second, _) = stands();
    assert_ne!(first, second);
    session.end();
    thread::sleep(std::time::Duration::from_millis(200));
    assert!(program.try_wait().unwrap().is_none(), "it runs on");
    let there = super::super::attach::ask(port).unwrap();
    assert_eq!(there[0].title, "main.js");
    program.kill().unwrap();
    program.wait().unwrap();
}

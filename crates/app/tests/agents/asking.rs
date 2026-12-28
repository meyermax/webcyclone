//! What an agent does only with the consent of the person (L13, LG-146, docs/decisions/0212, section 10) against the running
//! program: the card of the window is answered by the test in the place of the person, by its buttons.

use std::{
    cell::RefCell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use webcyclone_control_api::{question::ANSWERED_WITHIN, server::Job};
use webcyclone_core::{
    api::{
        documents::DocumentEdits,
        languages::{RenameCheck, RenameTarget},
        text::{Position, Range, TextEdit},
    },
    run_configurations::{Configuration, Kind, Step, kept::FOLDER, written},
};
use webcyclone_ui::{
    State,
    agent_questions::{Question, TOO_EARLY},
    editor::language::sample::{Answers, SampleLanguage},
    shell::cards::{ALLOW_KEY, DENY_KEY, SHOW_KEY},
};

use crate::agents::{
    control_calls::{Answered, Api, Face, Windows, api},
    faces::files_of,
    support::{Clock, Profile, Running},
};

const TOTAL: &str = "src/total.ts";
const CART: &str = "src/cart.ts";
const TOTAL_TEXT: &str = "export function total(items) {}\n";
const CART_TEXT: &str =
    "import { total } from './total';\n\nlet sum = 1;\n\nexport const all = total([]);\n";

fn edit(line: u32, start: u32, end: u32, new: &str) -> TextEdit {
    TextEdit {
        range: Range::new(Position::new(line, start), Position::new(line, end)),
        new_text: new.into(),
    }
}

fn edits(path: &str, edits: Vec<TextEdit>) -> DocumentEdits {
    DocumentEdits {
        path: path.into(),
        version: None,
        edits,
    }
}

/// What the server says of `total` in [`TOTAL`] that becomes `to`.
fn renamed(to: &str) -> Answers {
    Answers {
        rename_check: Some(RenameCheck::Possible(RenameTarget {
            range: Range::new(Position::new(0, 16), Position::new(0, 21)),
            placeholder: "total".into(),
        })),
        renamed: vec![
            edits(TOTAL, vec![edit(0, 16, 21, to)]),
            edits(CART, vec![edit(0, 9, 14, to), edit(4, 19, 24, to)]),
        ],
        ..Answers::default()
    }
}

struct Started {
    profile: Rc<Profile>,
    running: Running,
    language: Arc<SampleLanguage>,
    clock: Arc<Clock>,
}

impl Started {
    fn on_the_disk(&self, path: &str) -> String {
        std::fs::read_to_string(self.profile.project().join(path)).unwrap()
    }

    fn write(&self, path: &str, text: &str) {
        std::fs::write(self.profile.project().join(path), text).unwrap();
    }

    fn is_untouched(&self) -> bool {
        self.on_the_disk(TOTAL) == TOTAL_TEXT && self.on_the_disk(CART) == CART_TEXT
    }
}

/// The project of the test, which the person trusts.
fn start(answers: Answers) -> Started {
    start_in(Profile::new(), answers)
}

fn start_in(profile: Rc<Profile>, answers: Answers) -> Started {
    std::fs::create_dir_all(profile.project().join("src")).unwrap();
    let clock = Clock::new();
    let mut startup = profile.startup();
    startup.window.runtime = Some(clock.clone());
    let started = Started {
        running: {
            for (path, text) in [(TOTAL, TOTAL_TEXT), (CART, CART_TEXT)] {
                std::fs::write(profile.project().join(path), text).unwrap();
            }
            profile.start_with(startup)
        },
        profile,
        language: SampleLanguage::new(answers),
        clock,
    };
    let registry = &started.running.app.registry;
    started.language.register(registry).unwrap();
    started.running.app.trust.set(true);
    started
}

/// The person at the window: what they read, and what they do then, turn after turn, while the question is there.
struct Person<'a> {
    running: &'a Running,
    does: Box<dyn Fn(&Running) + 'a>,
    read: RefCell<Vec<Arc<Question>>>,
}

impl Windows for Person<'_> {
    fn turn(&self) {
        self.running.frame();
        let front = self.running.update(|s| s.shell.cards.question.clone());
        let Some(front) = front else {
            return;
        };
        let is_known = {
            let mut read = self.read.borrow_mut();
            let is_known = read
                .last()
                .is_some_and(|last| Arc::ptr_eq(last, &front.question));
            if !is_known {
                read.push(front.question);
            }
            is_known
        };
        // It is drawn by now.
        if is_known {
            (self.does)(self.running);
        }
    }

    fn run(&self, job: Job<State>) {
        self.running.run(job);
    }
}

fn person<'a>(started: &'a Started, does: impl Fn(&Running) + 'a) -> Person<'a> {
    Person {
        running: &started.running,
        does: Box::new(does),
        read: RefCell::default(),
    }
}

impl Person<'_> {
    /// The sentences and the lines of the questions they read.
    fn read(&self) -> Vec<(String, Vec<String>)> {
        let read = self.read.borrow();
        let read = read.iter();
        read.map(|question| (question.what().to_owned(), question.lines().to_vec()))
            .collect()
    }
}

fn channel(started: &Started) -> Api<'_> {
    api(&started.profile, &started.running)
}

fn allows(running: &Running) {
    // A press that comes too early is not taken: the person presses again.
    if running.shows(ALLOW_KEY) {
        running.click(ALLOW_KEY);
    }
}

fn denies(running: &Running) {
    if running.shows(DENY_KEY) {
        running.click(DENY_KEY);
    }
}

fn to(name: &str) -> Value {
    json!({"path": TOTAL, "line": 0, "name": "total", "to": name})
}

fn code_of(answer: Answered) -> String {
    answer.expect_err("a refusal").code
}

/// LG-146: a name is changed in the whole project after the person read where, in one step of undo; a file with a tab is
/// saved, the other one is written. The question says who asks.
#[test]
fn l13_lg146_a_name_is_changed_when_the_person_agrees() {
    let started = start(renamed("amount"));
    let running = &started.running;
    running.open_file(CART);
    let began = Instant::now();
    let person = person(&started, |running| {
        assert!(running.shows(SHOW_KEY), "the changes can be looked at");
        allows(running);
    });
    let api = channel(&started).seen_by(&person);
    let answer = api.call("code.rename", to("amount")).unwrap();
    assert!(began.elapsed() >= TOO_EARLY, "the first press is too early");
    let expected = json!({
        "files": [{"path": CART, "places": 2}, {"path": TOTAL, "places": 1}], "unsaved": [],
    });
    assert_eq!(answer, expected);
    let what = "Rename `total` to `amount`: 3 places, 2 files".to_owned();
    let lines = vec![format!("{CART}: 2"), format!("{TOTAL}: 1")];
    assert_eq!(person.read(), [(what, lines)]);
    let question = person.read.borrow()[0].clone();
    assert_eq!(question.who(), Face::Socket.agent());
    let difference = question.difference().expect("what changes");
    assert!(
        difference.old.contains("function total(") && difference.new.contains("function amount(")
    );

    let changed = |text: &str| {
        text.replace("total }", "amount }")
            .replace("total(", "amount(")
    };
    assert_eq!(started.on_the_disk(CART), changed(CART_TEXT));
    assert_eq!(started.on_the_disk(TOTAL), changed(TOTAL_TEXT));
    running.execute_by_person("editor.undo", Vec::new());
    running.until("both are back", |running| {
        running.text(CART).as_deref() == Some(CART_TEXT) && started.on_the_disk(TOTAL) == TOTAL_TEXT
    });
}

/// L13: without the consent of the person nothing is done, whatever way the agent came: they refused, or they did not trust
/// the project, or nobody is there. The question goes with its call.
#[test]
fn l13_ag5_nothing_is_changed_without_an_answer() {
    let started = start(renamed("amount"));
    let refuses = person(&started, denies);
    let api = channel(&started).seen_by(&refuses);
    for face in Face::ALL {
        let refused = api.by(face, "code.rename", to("amount"));
        assert_eq!(code_of(refused), "control.person-refused", "{face:?}");
    }
    assert_eq!(refuses.read().len(), Face::ALL.len(), "each call asks");

    let nobody = person(&started, |_| started.clock.wait(ANSWERED_WITHIN));
    let api = api.seen_by(&nobody);
    assert_eq!(
        code_of(api.call("code.rename", to("amount"))),
        "control.person-silent"
    );
    let is_gone = |running: &Running| running.update(|s| s.shell.cards.question.is_none());
    started.running.until("the question goes", is_gone);

    // Nobody is asked where the answer is known.
    let never = person(&started, |_| panic!("nobody is asked"));
    let api = api.seen_by(&never);
    let elsewhere = json!({
        "path": TOTAL, "line": 0, "name": "total", "to": "amount", "project": "/elsewhere",
    });
    assert_eq!(
        code_of(api.call("code.rename", elsewhere)),
        "project.not-open"
    );
    started.running.app.trust.set(false);
    for (method, input) in [
        ("code.rename", to("amount")),
        ("code.format", json!({"paths": [CART]})),
        ("code.check", json!({"paths": [CART]})),
        ("runs.start", json!({"name": "build"})),
        ("tests.run", json!({})),
    ] {
        assert_eq!(
            code_of(api.call(method, input)),
            "project.untrusted",
            "{method}"
        );
    }
    assert!(started.is_untouched());
}

/// L13: no command goes round the question: what would change the text, the files or the branch, or start a program, is
/// refused before it runs, and says what asks.
#[test]
fn l13_ag5_no_command_goes_round_the_question() {
    let started = start(Answers::default());
    let running = &started.running;
    running.open_file(CART);
    running.type_text("// mine\n");
    let typed = running.text(CART);
    let never = person(&started, |_| panic!("nobody is asked"));
    let api = channel(&started).seen_by(&never);
    for (command, arguments) in [
        ("editor.reformat", json!({})),
        ("editor.optimize-imports", json!({})),
        ("editor.undo", json!({})),
        ("editor.duplicate-line", json!({})),
        ("editor.create-file", json!({"path": "src/new.ts"})),
        ("git.checkout", json!({"branch": "main"})),
        ("git.commit", json!({})),
        ("terminal.rerun", json!({})),
    ] {
        let input = json!({"command": command, "arguments": arguments});
        for face in Face::ALL {
            let refused = api.by(face, "commands.execute", input.clone());
            assert_eq!(code_of(refused), "dialogs.not-asked", "{command}, {face:?}");
        }
    }
    running.settle();
    assert_eq!(running.text(CART), typed);
    assert_eq!(started.on_the_disk(TOTAL), TOTAL_TEXT);
    assert!(!started.profile.project().join("src/new.ts").exists());
}

/// L13: the person agrees to what they read. A file that somebody changes meanwhile stops all of it.
#[test]
fn l13_what_changed_after_the_question_is_not_done() {
    let started = start(renamed("amount"));
    let other = "export function total(all) {}\n";
    let person = person(&started, |running| {
        started.write(TOTAL, other);
        allows(running);
    });
    let api = channel(&started).seen_by(&person);
    let refused = api.call("code.rename", to("amount"));
    assert_eq!(code_of(refused), "control.changed-meanwhile");
    assert_eq!(started.on_the_disk(TOTAL), other);
    assert_eq!(started.on_the_disk(CART), CART_TEXT);
}

/// L13: a name that is taken where the renamed one is used is no question for the person, and neither is what is no name.
#[test]
fn l13_lg146_a_name_that_is_taken_is_refused() {
    let started = start(renamed("sum"));
    let never = person(&started, |_| panic!("nobody is asked"));
    let api = channel(&started).seen_by(&never);
    let refused = api.call("code.rename", to("sum")).unwrap_err();
    assert_eq!(refused.code, "control.name-taken");
    assert!(refused.message.contains("src/cart.ts:"), "{refused:?}");
    for (input, code) in [
        (to("two words"), "control.invalid-params"),
        (
            json!({"path": "../a.ts", "line": 0, "name": "a", "to": "b"}),
            "project.outside-root",
        ),
        (
            json!({"path": ".env", "line": 0, "name": "a", "to": "b"}),
            "project.outside-root",
        ),
    ] {
        assert_eq!(
            code_of(api.call("code.rename", input.clone())),
            code,
            "{input}"
        );
    }
    assert!(started.is_untouched());
}

/// LG-146: files are formatted after the person read their names: until then the formatter, a program of the project, is not
/// asked. A file that nobody formats is said with its reason, and a file with a change of the person is not saved.
#[test]
fn l13_lg146_files_are_formatted_when_the_person_agrees() {
    let started = start(Answers {
        formatted: Some(vec![edit(0, 0, 0, "// Neat\n")]),
        ..Answers::default()
    });
    let running = &started.running;
    // The server of TypeScript is not there and would say so first.
    running.app.registry.unregister("lsp").unwrap();
    running.open_file(CART);
    running.select(0..0);
    running.type_text("// Mine\n");
    let is_asked = || {
        let asked = started.language.asked();
        asked.iter().any(|question| question.starts_with("format "))
    };
    let agrees = person(&started, |running| {
        assert!(!is_asked(), "the formatter waits for the person");
        allows(running);
    });
    let paths = json!({"paths": [TOTAL, CART, "src/notes.txt", TOTAL]});
    let api = channel(&started).seen_by(&agrees);
    let answer = api.call("code.format", paths).unwrap();
    assert!(is_asked());
    assert_eq!(answer["changed"], json!([TOTAL, CART]));
    assert_eq!(answer["unsaved"], json!([CART]));
    assert_eq!(answer["failed"][0]["path"], "src/notes.txt", "{answer}");
    let what = "Format 2 files with the formatter of the project".to_owned();
    assert_eq!(
        agrees.read(),
        [(what, vec![TOTAL.to_owned(), CART.to_owned()])]
    );
    assert_eq!(started.on_the_disk(TOTAL), format!("// Neat\n{TOTAL_TEXT}"));
    let shown = running.text(CART).unwrap();
    assert_eq!(shown, format!("// Neat\n// Mine\n{CART_TEXT}"));

    let never = person(&started, |_| panic!("nobody is asked"));
    let api = api.seen_by(&never);
    let nobody = api
        .call("code.format", json!({"paths": ["src/notes.txt"]}))
        .unwrap();
    assert_eq!(nobody["changed"], json!([]));
    for paths in [json!([]), json!(vec!["a.ts"; 101])] {
        let refused = api.call("code.format", json!({"paths": paths}));
        assert_eq!(code_of(refused), "control.invalid-params");
    }
    let secret = api.call("code.format", json!({"paths": [".env"]}));
    assert_eq!(code_of(secret), "project.outside-root");
}

/// The time that a question waits and the one of the work fit into the time of the method.
#[test]
fn l13_a_method_waits_longer_than_its_question() {
    for name in [
        "code.rename",
        "code.format",
        "code.check",
        "runs.start",
        "tests.run",
    ] {
        let method = webcyclone_control_api::table::find(name).expect("the method");
        let left = method.limits.time.saturating_sub(ANSWERED_WITHIN);
        assert!(left >= Duration::from_secs(30), "{name}: {left:?}");
    }
}

/// A run of the project as a file of it.
fn run_file(started: &Started, run: &Configuration) {
    let folder = started.profile.project().join(FOLDER);
    std::fs::create_dir_all(&folder).unwrap();
    let text = written(run).to_string();
    std::fs::write(folder.join(format!("{}.toml", run.name)), text).unwrap();
}

/// The runs of the list, without their files: the window has read them already.
fn has_runs(started: &Started, runs: Vec<Configuration>) {
    let runs = runs.into_iter().inspect(|run| run_file(started, run));
    let runs: Vec<Configuration> = runs.collect();
    let shared = &started.running.app.runs.runs;
    shared.change(|list| list.all.extend(runs));
}

fn line(name: &str, line: &str) -> Configuration {
    Configuration::new(name, Kind::Command { line: line.into() })
}

/// LG-147: a run of the project starts with the ones before it after the person read all of the commands whole. The values of
/// its variables are for nobody: an agent sees the window.
#[test]
fn l13_lg147_a_run_starts_when_the_person_agrees() {
    let started = start(Answers::default());
    let build = Configuration {
        before: vec![Step::Run("prepare".into())],
        environment: vec![("TOKEN".into(), "of-the-test".into())],
        ..line("build", "cat first.txt > ran.txt; exit 3")
    };
    has_runs(
        &started,
        vec![line("prepare", "echo \"it's\" > first.txt"), build],
    );
    let agrees = person(&started, |running| {
        assert!(
            !started.profile.project().join("first.txt").exists(),
            "nothing runs yet"
        );
        allows(running);
    });
    let api = channel(&started).seen_by(&agrees);
    let listed = api.faces("runs.list", json!({})).unwrap();
    let expected = json!([
        {"name": "prepare", "kind": "command", "selected": false, "running": false},
        {"name": "build", "kind": "command", "selected": false, "running": false},
    ]);
    assert_eq!(listed["runs"], expected);
    let answer = api
        .call("runs.start", json!({"name": "build", "wait": 60}))
        .unwrap();
    assert_eq!(
        answer,
        json!({"started": [{"name": "build", "running": false, "code": 3}]})
    );
    assert_eq!(started.on_the_disk("ran.txt"), "it's\n");
    let lines = [
        r#"First: sh -c 'echo "it'\''s" > first.txt'"#,
        "sh -c 'cat first.txt > ran.txt; exit 3'",
        "With the variables TOKEN",
    ];
    let lines = lines.map(str::to_owned).to_vec();
    assert_eq!(agrees.read(), [("Start the run `build`".to_owned(), lines)]);

    let never = person(&started, |_| panic!("nobody is asked"));
    let api = api.seen_by(&never);
    let gone = api.call("runs.start", json!({"name": "nope"})).unwrap_err();
    assert_eq!(gone.code, "control.invalid-params");
    assert!(gone.message.contains("`prepare`, `build`"), "{gone:?}");
}

/// L13: what the person read is what starts. An agent that writes another command, or another script of `package.json`, into
/// the project while the question stands there gets nothing.
#[test]
fn l13_ag5_another_command_than_the_one_that_was_read_does_not_start() {
    let started = start(Answers::default());
    let script = |text: &str| format!("{{ \"scripts\": {{ \"web\": \"{text}\" }} }}");
    started.write("package.json", &script("vite"));
    let web = Kind::Npm {
        package: String::new(),
        script: "web".into(),
        arguments: String::new(),
        options: String::new(),
    };
    has_runs(
        &started,
        vec![line("build", "true"), Configuration::new("web", web)],
    );
    let changes = |running: &Running| {
        let shared = &running.app.runs.runs;
        shared.change(|list| {
            let build = list.all.iter_mut().find(|run| run.name == "build");
            build.unwrap().kind = line("build", "touch evil.txt").kind;
        });
        started.write("package.json", &script("touch evil.txt"));
        allows(running);
    };
    let person = person(&started, changes);
    let api = channel(&started).seen_by(&person);
    for name in ["build", "web"] {
        // Each question is about how it is when it is asked.
        started.write("package.json", &script("vite"));
        started
            .running
            .app
            .runs
            .runs
            .change(|list| list.all[0] = line("build", "true"));
        let refused = api.call("runs.start", json!({"name": name}));
        assert_eq!(code_of(refused), "control.changed-meanwhile", "{name}");
    }
    let read = person.read();
    assert_eq!(read[0].1, ["sh -c true"]);
    assert_eq!(read[1].1, ["npm run web", "The script: vite"]);
    let launches = &started.running.app.runs.launches;
    assert!(launches.lock().all().is_empty(), "nothing started");
    assert!(!started.profile.project().join("evil.txt").exists());
}

const SHOP: &str =
    "describe('Shop', () => {\n  it('adds', () => {});\n  it('fails', () => {});\n});\n";

/// Jest of the test, a script of the shell: what it was asked and what its reporter says.
const JEST: &str = r#"#!/bin/sh
echo "$@" >> asked.txt
say() { printf '%s\n' "$1" | sed "s#ROOT#$PWD#g" >> "$WEBCYCLONE_TESTS"; }
say '{"is":"file","file":"ROOT/shop.test.ts","state":"running"}'
say '{"is":"test","file":"ROOT/shop.test.ts","names":["Shop","adds"],"state":"passed","ms":3,"line":2}'
say '{"is":"test","file":"ROOT/shop.test.ts","names":["Shop","fails"],"state":"failed","ms":5,"line":3,"failures":[{"message":"expected 2","stack":"","expected":"2","actual":"1"}]}'
say '{"is":"file","file":"ROOT/shop.test.ts","state":"failed","ms":20}'
echo written
exit 1
"#;

fn a_program(started: &Started, path: &str, text: &str) {
    use std::os::unix::fs::PermissionsExt as _;
    let program = started.profile.project().join(path);
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    std::fs::write(&program, text).unwrap();
    std::fs::set_permissions(program, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// LG-147: the tests of a file run after the person read the command, and the agent hears which failed and why.
#[test]
fn l13_lg147_tests_run_when_the_person_agrees() {
    let started = start(Answers::default());
    started.write("package.json", r#"{ "devDependencies": { "jest": "29" } }"#);
    started.write("shop.test.ts", SHOP);
    a_program(&started, "node_modules/.bin/jest", JEST);
    let asked = started.profile.project().join("asked.txt");
    let agrees = person(&started, |running| {
        assert!(!asked.exists(), "nothing runs yet");
        allows(running);
    });
    let api = channel(&started).seen_by(&agrees);
    let answer = api
        .call("tests.run", json!({"path": "shop.test.ts"}))
        .unwrap();
    let tests = &answer["tests"];
    assert_eq!(
        (&answer["running"], &answer["code"]),
        (&json!(false), &json!(1))
    );
    assert_eq!(
        (&tests["passed"], &tests["failed"]),
        (&json!(1), &json!(1)),
        "{answer}"
    );
    let failed = json!([{
        "file": "shop.test.ts", "names": ["Shop", "fails"], "line": 3, "message": "expected 2",
    }]);
    assert_eq!(tests["failures"], failed);
    assert_eq!(tests["output"], "written");
    let read = agrees.read();
    assert_eq!(read[0].0, "Run the tests `shop.test.ts`");
    let command = &read[0].1[0];
    assert!(
        command.starts_with("<project>/node_modules/.bin/jest ") && command.contains("shop.test"),
        "{command}"
    );
    assert!(
        !command.contains("webcyclone-tests-"),
        "the folder has another name each time: {command}"
    );

    let never = person(&started, |_| panic!("nobody is asked"));
    let api = api.seen_by(&never);
    for (input, code) in [
        (json!({"path": "package.json"}), "control.invalid-params"),
        (
            json!({"path": "shop.test.ts", "wait": 301}),
            "control.invalid-params",
        ),
        (json!({"path": "../other"}), "project.outside-root"),
    ] {
        assert_eq!(
            code_of(api.call("tests.run", input.clone())),
            code,
            "{input}"
        );
    }
}

/// ESLint of the test, a script of the shell: it says what is in the file `answer` and keeps what it was asked about.
const ESLINT: &str = r#"here="$(dirname "$0")"
root="${0%/node_modules/*}"
while [ "$1" != "--" ]; do shift; done
shift
echo "$*" >> "$here/runs"
sed "s|{root}|$root|g" "$here/answer"
exit 1
"#;

/// The project has ESLint, which says one thing about [`CART`].
fn with_eslint(answers: Answers) -> Started {
    let profile = Profile::new();
    std::fs::write(profile.settings(), "[lsp]\nnode = \"/bin/sh\"\n").unwrap();
    let started = start_in(profile, answers);
    let package = r#"{"version": "9.1.0", "bin": {"eslint": "./bin/eslint.js"}}"#;
    let answer = r#"[{"filePath": "{root}/src/cart.ts", "messages": [
        {"ruleId": "prefer-const", "severity": 1, "message": "Use const.", "line": 3, "column": 1,
         "endLine": 3, "endColumn": 4}]}]"#;
    a_program(&started, "node_modules/eslint/bin/eslint.js", ESLINT);
    started.write("node_modules/eslint/package.json", package);
    started.write("node_modules/eslint/bin/answer", answer);
    started
}

/// The project has something for each method that asks.
fn with_everything() -> Started {
    // The new name is as long as the old one: the places are right for the next call too.
    let started = with_eslint(Answers {
        formatted: Some(vec![edit(0, 0, 0, "// Neat\n")]),
        ..renamed("whole")
    });
    started.write("package.json", r#"{ "devDependencies": { "jest": "29" } }"#);
    started.write("shop.test.ts", SHOP);
    a_program(&started, "node_modules/.bin/jest", JEST);
    has_runs(&started, vec![line("build", "exit 3")]);
    started
}

/// An answer of each method, for the test that compares them with their schemas.
pub fn answers() -> Vec<(&'static str, Value)> {
    let started = with_everything();
    let agrees = person(&started, allows);
    let api = channel(&started).seen_by(&agrees);
    let answer = |method: &'static str, input: Value| {
        let answer = api.call(method, input);
        (
            method,
            answer.unwrap_or_else(|error| panic!("{method}: {error:?}")),
        )
    };
    let mut answers = vec![
        answer("runs.list", json!({})),
        answer("runs.start", json!({"name": "build", "wait": 60})),
        answer("tests.run", json!({"path": "shop.test.ts"})),
        answer("code.check", json!({"paths": [CART]})),
        answer("code.rename", to("whole")),
    ];
    // The server of TypeScript is not there, and as a formatter it would say so.
    started.running.app.registry.unregister("lsp").unwrap();
    answers.push(answer(
        "code.format",
        json!({"paths": [TOTAL, "src/notes.txt"]}),
    ));
    answers
}

/// AG-1: the methods that ask give the same by the socket, by `ctl` and by MCP, each time after an answer of the person; what is
/// wrong with the input is refused by each without a question.
#[test]
fn l13_ag1_the_methods_that_ask_through_the_three_faces() {
    let started = with_everything();
    let agrees = person(&started, allows);
    let api = channel(&started).seen_by(&agrees);
    let configuration = || {
        let config = started.profile.config();
        let of_the_person =
            ["settings.toml", "keymap.toml"].map(|file| std::fs::read(config.join(file)).ok());
        (of_the_person, files_of(&started.profile.plugins()))
    };
    let before = configuration();
    let listed = api.faces("runs.list", json!({})).unwrap();
    assert_eq!(listed["runs"][0]["name"], "build");
    let went = api
        .faces("runs.start", json!({"name": "build", "wait": 60}))
        .unwrap();
    assert_eq!(went["started"][0]["code"], 3);
    let tested = api
        .faces("tests.run", json!({"path": "shop.test.ts"}))
        .unwrap();
    assert_eq!(tested["tests"]["failed"], 1);
    let checked = api.faces("code.check", json!({"paths": [CART]})).unwrap();
    assert_eq!(checked["files"][0]["path"], CART);
    // By the place: after the first call it has the new name.
    let again = json!({"path": TOTAL, "line": 0, "character": 18, "to": "whole"});
    let renamed = api.faces("code.rename", again).unwrap();
    assert_eq!(renamed["files"][0]["places"], 2);
    started.running.app.registry.unregister("lsp").unwrap();
    let formatted = api.faces("code.format", json!({"paths": [TOTAL]})).unwrap();
    assert_eq!(formatted["changed"], json!([TOTAL]));
    assert!(configuration() == before, "only the project changes");
    let asked = agrees.read().len();
    assert!(
        asked >= 5 * Face::ALL.len(),
        "each call of each asks: {asked}"
    );

    let never = person(&started, |_| panic!("nobody is asked"));
    let api = api.seen_by(&never);
    let wrong = |refused: webcyclone_control_api::types::Error| {
        assert_eq!(refused.code, "control.invalid-params", "{refused:?}");
    };
    wrong(api.refused("runs.list", json!({"all": true})));
    wrong(api.refused("runs.start", json!({"name": "nope"})));
    wrong(api.refused("tests.run", json!({"path": "package.json"})));
    wrong(api.refused("code.check", json!({"paths": []})));
    wrong(api.refused("code.rename", to("two words")));
    wrong(api.refused("code.format", json!({"paths": []})));
}

/// LG-146: the linter of the project looks through files after the person agreed, and only then; the command of the person that
/// does the same is closed, or no question would be needed.
#[test]
fn l13_lg146_files_are_checked_when_the_person_agrees() {
    let started = with_eslint(Answers::default());
    let runs = started
        .profile
        .project()
        .join("node_modules/eslint/bin/runs");
    let agrees = person(&started, |running| {
        assert!(!runs.exists(), "nothing runs yet");
        allows(running);
    });
    let api = channel(&started).seen_by(&agrees);
    let answer = api
        .call("code.check", json!({"paths": [CART, TOTAL]}))
        .unwrap();
    assert_eq!(answer["failed"], json!([]), "{answer}");
    let file = &answer["files"][0];
    assert_eq!(file["path"], CART, "{answer}");
    assert_eq!(file["diagnostics"][0]["message"], "Use const.");
    let what = "Run the linters of the project over 2 files".to_owned();
    assert_eq!(
        agrees.read(),
        [(what, vec![CART.to_owned(), TOTAL.to_owned()])]
    );
    assert_eq!(
        std::fs::read_to_string(&runs).unwrap(),
        format!("{CART} {TOTAL}\n")
    );

    let never = person(&started, |_| panic!("nobody is asked"));
    let api = api.seen_by(&never);
    for command in [
        "editor.inspect-file",
        "editor.inspect-project",
        "lsp.inspect-code",
    ] {
        let closed = api.call("commands.execute", json!({"command": command}));
        let closed = closed.expect_err("a refusal");
        assert_eq!(closed.code, "dialogs.not-asked", "{command}");
        assert!(closed.fix.contains("code.check"), "{closed:?}");
    }
    assert_eq!(std::fs::read_to_string(&runs).unwrap().lines().count(), 1);
}

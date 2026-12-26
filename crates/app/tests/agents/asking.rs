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
use webcyclone_core::api::{
    documents::DocumentEdits,
    languages::{RenameCheck, RenameTarget},
    text::{Position, Range, TextEdit},
};
use webcyclone_ui::{
    State,
    agent_questions::{Question, TOO_EARLY},
    editor::language::sample::{Answers, SampleLanguage},
    shell::cards::{ALLOW_KEY, DENY_KEY, SHOW_KEY},
};

use crate::agents::{
    control_calls::{Answered, Api, Face, Windows, api},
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
    let profile = Profile::new();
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
    ] {
        assert_eq!(
            code_of(api.call(method, input)),
            "project.untrusted",
            "{method}"
        );
    }
    assert!(started.is_untouched());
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
    for name in ["code.rename", "code.format"] {
        let method = webcyclone_control_api::table::find(name).expect("the method");
        let left = method.limits.time.saturating_sub(ANSWERED_WITHIN);
        assert!(left >= Duration::from_secs(30), "{name}: {left:?}");
    }
}

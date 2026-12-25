//! What a commit asks of its files (G40, GT-52, GT-53, docs/decisions/0196): the command of the core and its answer to the
//! plugin `git`, which the test stands for.

use std::sync::{Arc, Mutex};

use webcyclone_core::{
    TrustLevel,
    api::{
        BoxFuture, Handlers, Plugin,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        diagnostics::Diagnostics as _,
        errors::ApiError,
        values::{Value, ValueKind},
    },
    testing::{command, plugin},
};

use super::{
    bulk::{BEFORE, BOTH, Desk, FORMATTED},
    error, place, publish,
};
use crate::{
    editor::{
        language::{sample::PROVIDER, tests::text},
        source::prepared::{
            ERRORS, FORMAT, IMPORTS, NOTES, PARTLY, PATHS, PREPARE, REQUEST, STEPS,
        },
        tests::run,
    },
    testing::{settle, type_text, wait_until},
};

/// An answer: what it names, and what was found.
type Answer = (String, Vec<String>);

/// The answers that the plugin `git` heard.
#[derive(Clone, Default)]
struct Git(Arc<Mutex<Vec<Answer>>>);

impl CommandHandler for Git {
    fn run(&self, _: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        let [Value::Text(request), Value::Texts(found)] =
            [&args[0].value, &args[1].value].map(Clone::clone)
        else {
            panic!("a name and what was found: {args:?}");
        };
        self.0.lock().unwrap().push((request, found));
        Box::pin(async { Ok(()) })
    }
}

fn desk() -> (Desk, Git) {
    let desk = Desk::new();
    let git = Git::default();
    let parameter = |name: &str, kind| Parameter {
        name: name.into(),
        kind,
        required: true,
    };
    let prepared = Command {
        parameters: vec![
            parameter("request", ValueKind::Text),
            parameter("found", ValueKind::Texts),
        ],
        ..command("git.commit-prepared")
    };
    let plugin = Plugin {
        handlers: Handlers {
            command_handler: Some(Arc::new(git.clone())),
            ..Handlers::default()
        },
        ..plugin("git", vec![prepared.into()])
    };
    let registry = &desk.rt.state.project.as_ref().expect("a project").registry;
    registry
        .register(plugin, TrustLevel::BuiltIn)
        .expect("the plugin git");
    (desk, git)
}

impl Git {
    fn ask(&self, desk: &Desk, request: &str, files: [&[&str]; 2], steps: &[&str]) {
        let texts =
            |texts: &[&str]| Value::Texts(texts.iter().map(|text| (*text).into()).collect());
        let args = vec![
            Argument::new(PATHS, texts(files[0])),
            Argument::new(PARTLY, texts(files[1])),
            Argument::new(STEPS, texts(steps)),
            Argument::new(REQUEST, request),
        ];
        run(&desk.rt, PREPARE, args);
    }

    /// Waits for one answer, which names `request`, and says what was found.
    fn answer(&self, desk: &mut Desk, request: &str) -> Vec<String> {
        wait_until(&mut desk.rt, "the answer", |_| {
            !self.0.lock().unwrap().is_empty()
        });
        settle(&mut desk.rt, 5);
        let mut answers = std::mem::take(&mut *self.0.lock().unwrap());
        assert_eq!(answers.len(), 1, "{answers:?}");
        let (named, found) = answers.remove(0);
        assert_eq!(named, request);
        found
    }
}

/// GT-52: the files that go whole get their imports and then their format, one with a tab in its tab; a file that goes in
/// part and one that nobody formats stay, and nothing is left open for the providers.
#[test]
fn g40_gt52_the_files_of_a_commit_are_put_in_order() {
    let (mut desk, git) = desk();
    let whole = ["src/a.ts", "src/b.ts", "src/notes.txt"];
    git.ask(&desk, "7", [&whole, &["lib/d.ts"]], &[IMPORTS, FORMAT]);
    assert_eq!(git.answer(&mut desk, "7"), [""; 0]);
    assert_eq!(text(&desk.rt), BOTH);
    assert!(desk.rt.state.editor.front().unwrap().is_modified());
    assert_eq!(desk.on_disk("src/b.ts"), BOTH);
    for other in ["lib/d.ts", "src/deep/c.ts", "src/notes.txt"] {
        assert_eq!(desk.on_disk(other), BEFORE, "{other}");
    }
    assert_eq!(desk.known(), ["src/a.ts"]);
    // Only what is asked for.
    git.ask(&desk, "8", [&["src/deep/c.ts"], &[]], &[FORMAT]);
    assert_eq!(git.answer(&mut desk, "8"), [""; 0]);
    assert_eq!(desk.on_disk("src/deep/c.ts"), FORMATTED);
}

/// GT-52: a file whose provider refuses is named with the reason, and the others are done.
#[test]
fn g40_gt52_what_could_not_be_done_is_said() {
    let (mut desk, git) = desk();
    desk.language
        .says(|answers| answers.format_fails = Some("no such\trule\nat all".into()));
    git.ask(&desk, "1", [&["src/b.ts"], &[]], &[IMPORTS, FORMAT]);
    let found = git.answer(&mut desk, "1");
    assert_eq!(found, ["failed\tsrc/b.ts\t0\tno such rule"]);
    assert_eq!(desk.on_disk("src/b.ts"), BEFORE);
}

/// GT-53: the notes of the files are told with their lines, also of one that goes in part; without a word about them
/// nothing is read.
#[test]
fn g40_gt53_the_notes_are_told_with_their_lines() {
    let (mut desk, git) = desk();
    let write = |path: &str, text: &str| {
        std::fs::write(desk.project.root().join(path), text).unwrap();
    };
    write("src/b.ts", "let x;\n// TODO\tlater\nlet todo;\n");
    write("lib/d.ts", "// FIXME now\n");
    let files: [&[&str]; 2] = [&["src/a.ts", "src/b.ts", "gone.ts"], &["lib/d.ts"]];
    git.ask(&desk, "1", files, &[NOTES]);
    let found = git.answer(&mut desk, "1");
    assert_eq!(
        found,
        [
            "note\tsrc/b.ts\t2\tTODO later",
            "note\tlib/d.ts\t1\tFIXME now"
        ]
    );
    git.ask(&desk, "2", files, &[ERRORS]);
    assert_eq!(git.answer(&mut desk, "2"), [""; 0]);
}

/// GT-53: the errors that are known are told, and nothing milder; the ones of the text before the last change are not
/// taken for the truth: the answer waits for what the provider says of the text as it is.
#[test]
fn g40_gt53_the_errors_are_the_ones_of_the_text_now() {
    let (mut desk, git) = desk();
    let wrong = error(place(&desk.rt, "x", 0), "2304");
    let mild = webcyclone_core::api::diagnostics::Diagnostic {
        severity: webcyclone_core::api::diagnostics::Severity::Warning,
        ..error(place(&desk.rt, "a", 0), "1")
    };
    publish(&mut desk.rt, vec![wrong, mild]);
    let ask = |desk: &Desk, request: &str| {
        git.ask(desk, request, [&["src/a.ts"], &[]], &[ERRORS]);
    };
    ask(&desk, "1");
    let found = git.answer(&mut desk, "1");
    assert_eq!(found, ["error\tsrc/a.ts\t3\tTS2304"]);

    type_text(&mut desk.rt, "y");
    ask(&desk, "2");
    settle(&mut desk.rt, 10);
    assert!(
        git.0.lock().unwrap().is_empty(),
        "it waits for the provider"
    );
    let project = desk.rt.state.project.as_ref().unwrap();
    let version = desk.rt.state.editor.front().unwrap().version;
    let diagnostics = &project.services.diagnostics;
    diagnostics
        .publish(
            PROVIDER.into(),
            "src/a.ts".into(),
            Some(version),
            Vec::new(),
        )
        .unwrap();
    assert_eq!(git.answer(&mut desk, "2"), [""; 0]);
}

/// A second question takes the place of the first one, which has no answer.
#[test]
fn g40_the_last_question_is_the_one_that_counts() {
    let (mut desk, git) = desk();
    desk.language.hold();
    git.ask(&desk, "1", [&["src/b.ts"], &[]], &[FORMAT]);
    let language = desk.language.clone();
    wait_until(&mut desk.rt, "the question", |_| {
        let asked = language.asked();
        asked.iter().any(|question| question == "format src/b.ts")
    });
    git.ask(&desk, "2", [&["lib/d.ts"], &[]], &[NOTES]);
    assert_eq!(git.answer(&mut desk, "2"), [""; 0]);
    desk.language.release();
    settle(&mut desk.rt, 20);
    assert!(git.0.lock().unwrap().is_empty());
    assert_eq!(desk.on_disk("src/b.ts"), BEFORE);
}

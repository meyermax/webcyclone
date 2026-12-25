//! What a commit asks of the files it takes (G40, GT-52, GT-53, docs/decisions/0196): their imports and their format are put
//! in order, as [`bulk`](super::bulk) does it, then the errors that are known of them and the notes in their comments are
//! told, and the tests are run (RN-81, docs/decisions/0201). The plugin `git` asks with [`PREPARE`] and waits for its own command [`ANSWER`]: a command returns at once, and a
//! server of a language may take its time. The answer goes to that command and to no other: with a name in the arguments
//! anybody could have the core run a command that is closed to them.

use std::{
    collections::VecDeque,
    sync::Arc,
    time::{Duration, Instant},
};

use rust_i18n::t;
use webcyclone_core::{
    api::{
        commands::{Argument, Command, Parameter},
        diagnostics::{Diagnostic, Severity},
        documents::Documents as _,
        languages::Feature,
        manifest::Contribution,
        values::{Value, ValueKind},
    },
    documents::DocumentStore,
};

use super::{
    Said, ask, bulk,
    prettier::may_format,
    tidy::{Parts, Step},
};
use crate::{
    editor::{
        Editor,
        kinds::{protection::is_protected, types::language_of},
        language::{
            ask::Question,
            tools::{self, Services},
        },
        plugin::SAVE_ALL,
        runs, test_runs,
        todo::{notes::notes_of, patterns::Patterns},
    },
    window::State,
};

pub const PREPARE: &str = "editor.prepare-files";
/// The files of the project, what to do with them ([`IMPORTS`] and the others), and what the answer names.
pub const PATHS: &str = "paths";
/// The files that are only read: the commit takes a part of each, and a step would move its lines.
pub const PARTLY: &str = "partly";
pub const STEPS: &str = "steps";
pub const REQUEST: &str = "request";

pub const IMPORTS: &str = "imports";
pub const FORMAT: &str = "format";
pub const ERRORS: &str = "errors";
pub const NOTES: &str = "notes";
/// The tests (RN-81), once the files are as they will be.
pub const TESTS: &str = "tests";

/// The command of the plugin `git` that hears the answer: [`REQUEST`] as it was, and [`FOUND`].
const ANSWER: &str = "git.commit-prepared";
/// What was found, each a text of four parts with a tab between them: its kind, the file, the line from one — 0: the whole
/// file — and what it says.
const FOUND: &str = "found";
const ERROR: &str = "error";
const NOTE: &str = "note";
/// A test that failed, or what was to run and did not end well.
const TEST: &str = "test";
/// A step that a file did not take.
const FAILED: &str = "failed";

/// How many files are asked about at once.
const AT_ONCE: usize = 4;
/// So long all of it takes at most, without the tests: the person waits for the commit. The tests take their time in the
/// window Tests, where they are stopped too.
const LONGEST: Duration = Duration::from_secs(60);
/// So long what the providers say of the text before the last change is not taken for the truth.
const SETTLES: Duration = Duration::from_secs(3);
const LOOKS_AGAIN: Duration = Duration::from_millis(50);
/// More errors of a file than this say nothing new.
const ERRORS_OF_A_FILE: usize = 20;

/// What the window keeps.
#[derive(Default)]
pub struct InWindow {
    running: Option<Running>,
    /// The answers that are not given yet.
    answers: Vec<Vec<Argument>>,
    /// The files whose tests are to be run: the window has what that needs.
    to_test: Option<Vec<String>>,
}

struct Running {
    request: String,
    paths: Vec<String>,
    errors: bool,
    notes: bool,
    tests: bool,
    stage: Stage,
    /// The files that wait for their steps.
    left: VecDeque<(String, Vec<Step>)>,
    questions: Vec<Question>,
    ready: Vec<bulk::Ready>,
    found: Vec<String>,
    /// Ends all of it.
    limit: Option<Question>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// The providers do the steps.
    Changing,
    Writing,
    /// The errors and the notes are read.
    Reading,
    Testing,
}

/// What the tasks say.
pub(in crate::editor) enum Found {
    Changed(bulk::Found),
    Read(Vec<String>),
    /// [`LONGEST`] is over.
    Late,
}

pub fn contribution() -> Contribution {
    let parameter = |name: &str, kind| Parameter {
        name: name.into(),
        kind,
        required: true,
    };
    Command {
        id: PREPARE.into(),
        title_key: "editor.source.commands.prepare_files".into(),
        condition: None,
        parameters: vec![
            parameter(PATHS, ValueKind::Texts),
            parameter(PARTLY, ValueKind::Texts),
            parameter(STEPS, ValueKind::Texts),
            parameter(REQUEST, ValueKind::Text),
        ],
    }
    .into()
}

fn line_of(kind: &str, path: &str, line: usize, text: &str) -> String {
    let text = text.lines().next().unwrap_or_default().replace('\t', " ");
    format!("{kind}\t{path}\t{line}\t{}", text.trim())
}

/// The command. Another one takes the place of the one before, which is not answered then.
pub(in crate::editor) fn start(editor: &mut Editor, args: &[Argument]) {
    let texts = |name: &str| {
        let argument = args.iter().find(|argument| argument.name == name);
        match argument.map(|argument| &argument.value) {
            Some(Value::Texts(texts)) => texts.clone(),
            Some(Value::Text(text)) => vec![text.clone()],
            _ => Vec::new(),
        }
    };
    let (mut paths, steps) = (texts(PATHS), texts(STEPS));
    let wants = |step: &str| steps.iter().any(|wanted| wanted == step);
    let left = paths.iter().filter_map(|path| {
        let steps = steps_of(editor, path, wants(IMPORTS), wants(FORMAT));
        (!steps.is_empty()).then(|| (path.clone(), steps))
    });
    let left = left.collect();
    paths.extend(texts(PARTLY));
    let limit = tools::services(editor).and_then(|services| {
        ask(editor, async move {
            services.runtime.timer(LONGEST).await;
            Said::Prepared(Found::Late)
        })
    });
    let running = Running {
        request: texts(REQUEST).pop().unwrap_or_default(),
        errors: wants(ERRORS),
        notes: wants(NOTES),
        tests: wants(TESTS),
        paths,
        stage: Stage::Changing,
        left,
        questions: Vec::new(),
        ready: Vec::new(),
        found: Vec::new(),
        limit,
    };
    editor.parts.source.prepared.running = Some(running);
    go_on(editor);
}

/// The steps that somebody can do with a file.
fn steps_of(editor: &Editor, path: &str, imports: bool, format: bool) -> Vec<Step> {
    let Some(services) = tools::services(editor) else {
        return Vec::new();
    };
    if is_protected(editor, path) {
        return Vec::new();
    }
    let language = language_of(editor, path);
    let can = |feature| services.calls.has_feature(&language, feature);
    let imports = (imports && can(Feature::CodeActions)).then_some(Step::Imports);
    let format = format && can(Feature::Formatting) && may_format(&language, path);
    let format = format.then_some(Step::Format(Parts::Whole));
    imports.into_iter().chain(format).collect()
}

/// The next questions, or the next stage.
fn go_on(editor: &mut Editor) {
    editor.touched();
    loop {
        let Some(running) = &mut editor.parts.source.prepared.running else {
            return;
        };
        if running.questions.len() >= AT_ONCE {
            return;
        }
        let Some((file, steps)) = running.left.pop_front() else {
            break;
        };
        let question = bulk::of_file(editor, file, steps, |found| {
            Said::Prepared(Found::Changed(found))
        });
        keep(editor, question);
    }
    let Some(services) = tools::services(editor) else {
        return end(editor, None);
    };
    let Some(running) = &mut editor.parts.source.prepared.running else {
        return;
    };
    if !running.questions.is_empty() {
        return;
    }
    let question = match running.stage {
        Stage::Changing if !running.ready.is_empty() => {
            running.stage = Stage::Writing;
            let ready = std::mem::take(&mut running.ready);
            ask(editor, async move {
                Said::Prepared(Found::Changed(bulk::write(&services, ready).await))
            })
        }
        Stage::Changing | Stage::Writing if running.errors || running.notes => {
            running.stage = Stage::Reading;
            read(editor, services)
        }
        Stage::Changing | Stage::Writing | Stage::Reading if running.tests => {
            running.stage = Stage::Testing;
            running.limit = None;
            let paths = running.paths.clone();
            editor.parts.source.prepared.to_test = Some(paths);
            return;
        }
        Stage::Changing | Stage::Writing | Stage::Reading | Stage::Testing => None,
    };
    match question {
        Some(_) => keep(editor, question),
        None => end(editor, None),
    }
}

fn keep(editor: &mut Editor, question: Option<Question>) {
    if let Some(running) = &mut editor.parts.source.prepared.running {
        running.questions.extend(question);
    }
}

/// Asks for the errors and the notes of the files as they are now.
fn read(editor: &mut Editor, services: Services) -> Option<Question> {
    let store = editor.link.as_ref()?.store.clone();
    let running = editor.parts.source.prepared.running.as_ref()?;
    let patterns = running.notes.then(|| editor.parts.todo.patterns.clone());
    let files = running.paths.iter();
    let files = files.map(|path| (path.clone(), language_of(editor, path)));
    let look = Look {
        files: files.collect(),
        errors: running.errors,
        services,
        store,
        patterns,
    };
    ask(editor, async move {
        Said::Prepared(Found::Read(look.found().await))
    })
}

/// What is looked for in the files, with their languages.
struct Look {
    files: Vec<(String, String)>,
    errors: bool,
    services: Services,
    store: DocumentStore,
    patterns: Option<Arc<Patterns>>,
}

impl Look {
    async fn found(&self) -> Vec<String> {
        let until = Instant::now() + SETTLES;
        let mut found = Vec::new();
        for (path, language) in &self.files {
            if self.errors {
                let errors = self.errors_of(path, until).await;
                let lines = errors.iter().map(|error| {
                    let line = error.range.start.line as usize + 1;
                    line_of(ERROR, path, line, &error.message)
                });
                found.extend(lines);
            }
            let Some(patterns) = &self.patterns else {
                continue;
            };
            // One that cannot be read, such as a picture, has no notes.
            let documents = &self.services.shared.documents;
            let Ok(text) = documents.read(path.clone()).await else {
                continue;
            };
            let notes = notes_of(language, &text, patterns).into_iter();
            found.extend(
                notes.map(|note| line_of(NOTE, path, note.at.line as usize + 1, &note.text)),
            );
        }
        found
    }

    /// The errors of a file. The providers say them some time after a change of the text: until then the ones they said
    /// before may be about what is right by now.
    async fn errors_of(&self, path: &str, until: Instant) -> Vec<Diagnostic> {
        loop {
            let published = self.services.shared.diagnostics.of(path);
            let now = self.store.get(path).map(|open| open.document.version);
            let is_old = now.is_some_and(|now| {
                let mut versions = published.iter().filter_map(|of| of.version);
                versions.any(|version| version < now)
            });
            if !is_old || Instant::now() >= until {
                let all = published.iter().flat_map(|of| of.diagnostics.iter());
                let errors = all.filter(|one| one.severity == Severity::Error);
                return errors.take(ERRORS_OF_A_FILE).cloned().collect();
            }
            self.services.runtime.timer(LOOKS_AGAIN).await;
        }
    }
}

/// What a task said.
pub(super) fn heard(editor: &mut Editor, id: u64, found: Found) -> bool {
    let Some(running) = &mut editor.parts.source.prepared.running else {
        return false;
    };
    if let Found::Late = found {
        let is_ours = running.limit.as_ref().is_some_and(|limit| limit.is(id));
        if is_ours {
            end(editor, Some(t!("editor.source.prepared.late").into_owned()));
        }
        return is_ours;
    }
    let had = running.questions.len();
    running.questions.retain(|question| !question.is(id));
    if running.questions.len() == had {
        return false;
    }
    let failed = |(path, why): &(String, String)| line_of(FAILED, path, 0, why);
    match found {
        Found::Changed(bulk::Found::File(_, Ok(ready))) => running.ready.extend(ready),
        Found::Changed(bulk::Found::File(path, Err(why)) | bulk::Found::Tab(path, Err(why))) => {
            running.found.push(failed(&(path, why)));
        }
        Found::Changed(bulk::Found::Written { failed: of, .. }) => {
            running.found.extend(of.iter().map(failed));
        }
        Found::Changed(bulk::Found::Tab(_, Ok(_)) | bulk::Found::Files(_)) | Found::Late => {}
        Found::Read(lines) => running.found.extend(lines),
    }
    go_on(editor);
    true
}

/// The answer is ready; `why` it is not the whole of it.
fn end(editor: &mut Editor, why: Option<String>) {
    let prepared = &mut editor.parts.source.prepared;
    let Some(mut running) = prepared.running.take() else {
        return;
    };
    running
        .found
        .extend(why.map(|why| line_of(FAILED, "", 0, &why)));
    prepared.answers.push(vec![
        Argument::new(REQUEST, running.request),
        Argument::new(FOUND, Value::Texts(running.found)),
    ]);
}

/// Runs the tests of the commit that waits for them.
fn test(s: &mut State) {
    let Some(paths) = s.editor.parts.source.prepared.to_test.take() else {
        return;
    };
    let desk = runs::desk(s).filter(|_| test_runs::add_window(s));
    // They read the disk.
    let saving = s.project.as_ref().map(|project| {
        let calls = &project.calls;
        calls.run_command_by_person(SAVE_ALL, Vec::new())
    });
    let question = desk.and_then(|desk| {
        ask(&mut s.editor, async move {
            if let Some(Ok(saving)) = saving {
                // The window has told of a text that could not be written.
                let _ = saving.await;
            }
            let failed = desk.check(&paths).await.into_iter();
            let lines = failed.map(|it| line_of(TEST, &it.path, it.line, &it.says));
            Said::Prepared(Found::Read(lines.collect()))
        })
    });
    match question {
        Some(_) => keep(&mut s.editor, question),
        None => end(&mut s.editor, None),
    }
}

/// Starts the tests that are wanted and gives the answers that are ready.
pub(super) fn answer(s: &mut State) {
    test(s);
    let answers = std::mem::take(&mut s.editor.parts.source.prepared.answers);
    let Some(project) = &s.project else {
        return;
    };
    for args in answers {
        project.runner.run_with(ANSWER, args);
    }
}

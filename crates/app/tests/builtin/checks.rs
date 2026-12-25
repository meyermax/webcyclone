//! ESLint and Prettier of the project behind the plugin `lsp` (stage E, docs/decisions/0209), with a process that the test
//! plays: it answers the lines of JSON as the script `service.cjs` does. The script itself is tried by `node` in
//! `the_script_of_the_checks`.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use serde_json::{Value, json};
use webcyclone_builtin_lsp as lsp;
use webcyclone_core::{
    TrustLevel,
    api::{
        diagnostics::Severity,
        documents::Document,
        languages::{CodeAction, CodeActionKind},
        project::{ChangeKind, FileChange, ProjectEvent},
        text::{Position, Range},
        values::Value as SettingValue,
    },
    testing::{TestHost, eventually, wait},
};

use crate::lsp::host;

const A: &str = "packages/api/src/a.ts";
const TEXT: &str = "var a = 1;\nvar b = a == 1;\n";

/// What the service answers a question with.
type Script = fn(&Value) -> Value;

/// The plugin with the process that the test plays.
struct Played {
    host: TestHost,
    asked: Arc<Mutex<Vec<Value>>>,
    is_over: Arc<AtomicBool>,
    service: Option<JoinHandle<()>>,
}

impl Played {
    fn new(script: Script) -> Self {
        let host = host();
        host.documents.add_file(A, TEXT);
        host.processes.add_program("node");
        let plugin = lsp::plugin(host.host());
        host.registry.register(plugin, TrustLevel::BuiltIn).unwrap();
        let asked = Arc::<Mutex<Vec<Value>>>::default();
        let is_over = Arc::<AtomicBool>::default();
        let service = thread::spawn({
            let (processes, asked, is_over) =
                (host.processes.clone(), asked.clone(), is_over.clone());
            move || {
                let mut unread = Vec::new();
                while !is_over.load(Ordering::SeqCst) {
                    if let Some(process) = processes.started().last() {
                        unread.extend(process.read_input());
                        while let Some(end) = unread.iter().position(|byte| *byte == b'\n') {
                            let line: Vec<u8> = unread.drain(..=end).collect();
                            let question: Value = serde_json::from_slice(&line).unwrap();
                            let mut answer = script(&question);
                            answer["id"] = question["id"].clone();
                            asked.lock().unwrap().push(question);
                            process.write(format!("{answer}\n"));
                        }
                    }
                    thread::sleep(Duration::from_millis(1));
                }
            }
        });
        Self {
            host,
            asked,
            is_over,
            service: Some(service),
        }
    }

    fn asked(&self) -> Vec<Value> {
        self.asked.lock().unwrap().clone()
    }

    /// What the store has of the document: the line, the rule and the words.
    fn problems(&self, path: &str) -> Vec<String> {
        let all = self.host.services.diagnostics.of(path).into_iter();
        let all = all.flat_map(|published| published.diagnostics.to_vec());
        let all = all.map(|problem| {
            let rule = problem.code.unwrap_or_default();
            format!(
                "{}:{rule} {}",
                problem.range.start.line + 1,
                problem.message
            )
        });
        all.collect()
    }

    fn actions(&self, document: &Document, line: u32) -> Vec<(String, CodeAction)> {
        let at = Range::at(Position::new(line, 0));
        let asked = self.host.calls.code_actions(document, at, None).unwrap();
        let answers = wait(asked).unwrap().into_iter();
        let answers = answers.filter(|answer| answer.provider == "lsp.eslint");
        answers
            .map(|answer| (answer.value.title.clone(), answer.value))
            .collect()
    }

    /// The document as it is now.
    fn document(&self) -> Document {
        self.host.host().documents.open_documents().remove(0)
    }

    fn hears(&self, event: ProjectEvent) {
        self.host.calls.project_event(event);
    }

    /// The text after an action was chosen.
    fn choose(&self, document: &Document, action: &CodeAction) -> String {
        let calls = &self.host.calls;
        let edits = calls.resolve_code_action("lsp.eslint", document, &action.data);
        for of in wait(edits.unwrap()).unwrap() {
            self.host.documents.edit(&of.path, &of.edits);
        }
        let text = self.host.host().documents.text(document.path.clone());
        text.unwrap().text.to_string()
    }
}

impl Drop for Played {
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::SeqCst);
        if let Some(service) = self.service.take() {
            let _ = service.join();
        }
    }
}

/// `no-var` for each `var`, with its fix, and `eqeqeq` with a choice; `--fix` makes `let` of every `var`.
fn checks(question: &Value) -> Value {
    let text = question["text"].as_str().unwrap();
    if question["fix"] == true {
        return json!({"messages": [], "output": text.replace("var", "let"), "version": "9.1.0"});
    }
    let mut messages = Vec::new();
    let mut start = 0;
    for (number, line) in text.split_inclusive('\n').enumerate() {
        if line.starts_with("var") {
            messages.push(
                json!({"ruleId": "no-var", "severity": 2, "message": "Unexpected var.",
                "line": number + 1, "column": 1, "endLine": number + 1, "endColumn": 4,
                "fix": {"range": [start, start + 3], "text": "let"}}),
            );
        }
        if let Some(at) = line.find("==") {
            let range = [start + at, start + at + 2];
            messages.push(
                json!({"ruleId": "eqeqeq", "severity": 1, "message": "Expected '==='.",
                "line": number + 1, "column": 1,
                "suggestions": [{"desc": "Use '==='", "fix": {"range": range, "text": "==="}}]}),
            );
        }
        start += line.len();
    }
    json!({"messages": messages, "version": "9.1.0",
        "urls": {"no-var": "https://eslint.org/docs/latest/rules/no-var"}})
}

/// L6, LG-090, NV-110: ESLint looks at an open file when it is opened and after it was changed; the problems have the names
/// of the rules and are of the text that the person sees.
#[test]
fn l6_lg090_the_open_files_have_the_problems_of_eslint() {
    let played = Played::new(checks);
    played.host.trust.set(true);
    played.host.documents.open(A);
    let first = [
        "1:no-var Unexpected var.",
        "2:no-var Unexpected var.",
        "2:eqeqeq Expected '==='.",
    ];
    eventually(|| played.problems(A) == first);
    let asked = played.asked().remove(0);
    assert_eq!(asked["file"], "/project/packages/api/src/a.ts");
    assert_eq!(
        (&asked["root"], &asked["tool"]),
        (&json!("/project"), &json!("eslint"))
    );
    assert_eq!(asked["package"], Value::Null, "the nearest one");
    played.host.documents.type_after(A, "var a = 1;\n", "\n");
    let after = [
        "1:no-var Unexpected var.",
        "3:no-var Unexpected var.",
        "3:eqeqeq Expected '==='.",
    ];
    eventually(|| played.problems(A) == after);
    played.host.documents.close(A);
    eventually(|| played.problems(A).is_empty());
    // One process for all of it.
    assert_eq!(played.host.processes.started().len(), 1);
}

/// L6, LG-091: a problem is corrected, a suggestion of the rule is chosen, everything of the file is corrected at once, the
/// description of the rule opens in the browser.
#[test]
fn l6_lg091_the_problems_are_corrected() {
    let played = Played::new(checks);
    played.host.trust.set(true);
    let document = played.host.documents.open(A);
    eventually(|| played.problems(A).len() == 3);
    let titles = |line: u32| -> Vec<String> {
        let actions = played.actions(&document, line).into_iter();
        actions.map(|(title, _)| title).collect()
    };
    let about = "ESLint: Show the description of 'no-var'";
    let of_the_file = "ESLint: Fix current file";
    assert_eq!(titles(0), ["ESLint: fix 'no-var'", of_the_file, about]);
    assert_eq!(
        titles(1),
        [
            "ESLint: fix 'no-var'",
            "ESLint: Use '==='",
            of_the_file,
            about
        ]
    );

    let actions = played.actions(&document, 1);
    let action = |title: &str| {
        let mut actions = actions.iter();
        actions.find(|(it, _)| it == title).unwrap().1.clone()
    };
    played.host.take_log();
    assert_eq!(played.choose(&document, &action(about)), TEXT);
    let log = played.host.take_log();
    assert!(
        log.contains(&"open-url https://eslint.org/docs/latest/rules/no-var".to_owned()),
        "{log:?}"
    );
    // What the action would do is only shown.
    let preview =
        played
            .host
            .calls
            .preview_code_action("lsp.eslint", &document, &action(about).data);
    assert_eq!(wait(preview.unwrap()).unwrap(), None);
    assert!(played.host.take_log().is_empty());

    let text = played.choose(&document, &action("ESLint: Use '==='"));
    assert_eq!(text, "var a = 1;\nvar b = a === 1;\n");
    eventually(|| played.problems(A).len() == 2);
    let document = played.document();
    let of_the_file = played.actions(&document, 0).remove(1).1;
    let text = played.choose(&document, &of_the_file);
    assert_eq!(text, "let a = 1;\nlet b = a === 1;\n");
    eventually(|| played.problems(A).is_empty());
}

/// SEC-2: ESLint is a program of the project: without trust nothing runs, and it looks at the open files as soon as the
/// person trusts the project. The setting turns it off.
#[test]
fn l6_sec2_eslint_runs_in_a_trusted_project_only() {
    let played = Played::new(checks);
    played.host.documents.open(A);
    thread::sleep(Duration::from_millis(600));
    assert!(played.host.processes.started().is_empty());
    played.host.trust.set(true);
    played.hears(ProjectEvent::TrustChanged(true));
    eventually(|| played.problems(A).len() == 3);

    let off = Played::new(checks);
    off.host.settings.set("lsp.eslint", "off");
    off.host.trust.set(true);
    off.host.documents.open(A);
    thread::sleep(Duration::from_millis(600));
    assert!(off.host.processes.started().is_empty());
}

/// LG-093: a project without ESLint or without its configuration is told nothing; a configuration that fails says why at the
/// first line, and another configuration starts the process anew.
#[test]
fn l6_lg093_what_eslint_cannot_do() {
    let quiet =
        Played::new(|_| json!({"error": "there is no package eslint", "code": "no-package"}));
    quiet.host.trust.set(true);
    quiet.host.documents.open(A);
    eventually(|| !quiet.asked().is_empty());
    thread::sleep(Duration::from_millis(50));
    assert_eq!(quiet.problems(A), [""; 0]);

    let broken = Played::new(
        |_| json!({"error": "Unexpected token\n    at eslint.config.js:3", "code": "failed"}),
    );
    broken.host.trust.set(true);
    broken.host.documents.open(A);
    eventually(|| broken.problems(A) == ["1: ESLint failed: Unexpected token"]);
    let published = broken.host.services.diagnostics.of(A);
    assert_eq!(published[0].diagnostics[0].severity, Severity::Warning);
    broken.hears(ProjectEvent::FilesChanged(vec![FileChange {
        path: "packages/api/eslint.config.js".into(),
        kind: ChangeKind::Changed,
    }]));
    eventually(|| broken.host.processes.started().len() == 2);
}

/// L7, LG-092: a save asks for what ESLint corrects by itself, also when it has not looked at the text yet; not in the files
/// it is not for, and nothing of a project without ESLint.
#[test]
fn l7_lg092_the_fixes_of_a_save() {
    let asked_by_a_save = |played: &Played| {
        let document = played.host.documents.open(A);
        let start = Range::at(Position::new(0, 0));
        let kind = Some(CodeActionKind::Source);
        let asked = played.host.calls.code_actions(&document, start, kind);
        let answers = wait(asked.unwrap()).unwrap().into_iter();
        let mut answers = answers.filter(|answer| answer.provider == "lsp.eslint");
        let action = answers.next().map(|answer| answer.value);
        assert!(action.iter().all(|action| action.preferred));
        action.map(|action| played.choose(&document, &action))
    };
    let played = Played::new(checks);
    assert_eq!(asked_by_a_save(&played), None, "the project is not trusted");
    played.host.trust.set(true);
    let fixed = TEXT.replace("var", "let");
    assert_eq!(asked_by_a_save(&played), Some(fixed));
    let questions = played.asked().into_iter();
    let fixes = questions.filter(|question| question["fix"] == true);
    assert_eq!(fixes.count(), 1);

    let others = Played::new(checks);
    others.host.trust.set(true);
    let masks = SettingValue::Texts(vec!["src/**/*.ts".into()]);
    others.host.settings.set("lsp.eslint-files", masks);
    assert_eq!(asked_by_a_save(&others), None);

    let without = Played::new(|_| json!({"error": "no package", "code": "no-package"}));
    without.host.trust.set(true);
    assert_eq!(asked_by_a_save(&without).as_deref(), Some(TEXT));
}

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
        BoxFuture, Handlers, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        diagnostics::Severity,
        documents::Document,
        errors::ApiError,
        languages::{CodeAction, CodeActionKind, Feature},
        manifest::{Manifest, StringResource},
        project::{ChangeKind, FileChange, ProjectEvent},
        settings::Setting,
        status_bar::StatusLevel,
        text::{Position, Range},
        texts::Label,
        values::{Value as SettingValue, ValueKind},
    },
    testing::{TestHost, command, eventually, plugin, wait},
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
        for package in ["node_modules/eslint", "node_modules/prettier"] {
            host.documents
                .add_file(&format!("{package}/package.json"), "{}");
        }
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
        // `===` is what it wants.
        if let Some(at) = line.find(" == ") {
            let range = [start + at + 1, start + at + 3];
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
    assert_eq!(asked["package"], "/project/node_modules/eslint");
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

/// L46, LG-100, LG-102, NV-114: Stylelint looks at the style sheets, and in a project without ESLint the older linters look at
/// the code; the first one that has a configuration is the one that checks.
#[test]
fn l46_the_other_linters() {
    let played = Played::new(|question| {
        let found = |rule: &str| {
            json!({"version": "1.0.0", "urls": {}, "messages": [
                {"ruleId": rule, "severity": 2, "message": "No.", "line": 1, "column": 1, "fixable": true}
            ]})
        };
        match (question["tool"].as_str().unwrap(), question["fix"] == true) {
            ("stylelint", false) => found("color-hex-length"),
            ("stylelint", true) => json!({"messages": [], "output": "a {}\n", "version": "1.0.0"}),
            ("jshint", _) => found("W117"),
            _ => json!({"error": "no configuration", "code": "no-config"}),
        }
    });
    for package in ["stylelint", "standard", "jshint", "tslint"] {
        let package = format!("node_modules/{package}/package.json");
        played.host.documents.add_file(&package, "{}");
    }
    played.host.trust.set(true);
    let css = "web/a.css";
    played.host.documents.add_file(css, "a{}\n");
    played.host.documents.add_file("web/a.js", "x\n");
    // It is a setting of ESLint only.
    played.host.settings.set("lsp.eslint-severity", "warning");
    let document = played.host.documents.open(css);
    eventually(|| played.problems(css) == ["1:color-hex-length No."]);
    let all = played.host.services.diagnostics.of(css).into_iter();
    let mut all = all.flat_map(|published| published.diagnostics.to_vec());
    assert!(all.all(|problem| problem.severity == Severity::Error));
    let actions = played.actions(&document, 0);
    let titles: Vec<&str> = actions.iter().map(|(title, _)| title.as_str()).collect();
    assert_eq!(titles, ["Stylelint: Fix current file"]);
    assert_eq!(played.choose(&document, &actions[0].1), "a {}\n");
    let asked: Vec<Value> = played.asked();
    let tools: Vec<&str> = asked.iter().filter_map(|it| it["tool"].as_str()).collect();
    assert!(tools.iter().all(|tool| *tool == "stylelint"), "{tools:?}");
    played.host.documents.close(css);
    eventually(|| played.problems(css).is_empty());

    played.host.documents.open("web/a.js");
    eventually(|| played.problems("web/a.js") == ["1:W117 No."]);
    let asked = played.asked().into_iter();
    let asked = asked.filter(|it| it["file"] == "/project/web/a.js");
    let tools: Vec<Value> = asked.map(|it| it["tool"].clone()).collect();
    assert_eq!(tools[..3], ["eslint", "standard", "jshint"]);
    played.host.settings.set("lsp.old-linters", "off");
    eventually(|| played.problems("web/a.js").is_empty());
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
    assert_eq!(titles(0), ["ESLint: fix 'no-var'", about, of_the_file]);
    assert_eq!(
        titles(1),
        [
            "ESLint: fix 'no-var'",
            "ESLint: Use '==='",
            about,
            of_the_file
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
    let mut actions = played.actions(&document, 0).into_iter();
    let action = actions.find(|(title, _)| title == of_the_file);
    let text = played.choose(&document, &action.unwrap().1);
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
    // A project that is not trusted yet is no failure of ESLint.
    assert!(played.problems(A).is_empty());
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

/// SEC-2: a rule of the project says itself where its description is, and only a page of the web is opened.
#[test]
fn l6_sec2_the_description_of_a_rule_is_a_page_of_the_web() {
    let played = Played::new(|_| {
        json!({"version": "9.1.0", "urls": {"own": "file:///project/own.command"}, "messages": [
            {"ruleId": "own", "severity": 2, "message": "No.", "line": 1, "column": 1}
        ]})
    });
    played.host.trust.set(true);
    let document = played.host.documents.open(A);
    eventually(|| played.problems(A) == ["1:own No."]);
    let mut actions = played.actions(&document, 0).into_iter();
    let about = actions.find(|(title, _)| title == "ESLint: Show the description of 'own'");
    played.host.take_log();
    assert_eq!(played.choose(&document, &about.unwrap().1), TEXT);
    let log = played.host.take_log();
    assert!(!log.iter().any(|it| it.starts_with("open-url")), "{log:?}");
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

const PACKAGE_OF_THE_API: &str = "packages/api/node_modules/prettier";

/// Prettier that puts blanks around `=`, for all it knows; it formats a part of CSS as a whole.
fn formats(question: &Value) -> Value {
    let file = question["file"].as_str().unwrap();
    let text = question["text"].as_str().unwrap();
    let formatted = text.replace('=', " = ").replace(':', ": ");
    match file.rsplit_once('.').unwrap().1 {
        "ts" | "yml" => json!({"output": formatted, "version": "3.4.0", "whole": false}),
        "css" => {
            json!({"output": formatted, "version": "3.4.0", "whole": question["range"].is_array()})
        }
        "json" => json!({"ignored": true, "version": "3.4.0"}),
        "html" => {
            json!({"error": "SyntaxError: Unexpected closing tag (1:2)\n> 1 | </p>", "code": "failed"})
        }
        _ => json!({"unknown": true, "version": "3.4.0"}),
    }
}

/// What a formatting makes of a file, by whoever formats it or by Prettier that is asked by its name.
fn formatted(
    played: &Played,
    path: &str,
    part: Option<Range>,
    by_name: bool,
) -> Result<Option<String>, String> {
    let document = played.host.documents.open(path);
    let calls = &played.host.calls;
    let edits = match by_name {
        true => wait(
            calls
                .format_by(lsp::PRETTIER_ASKED, &document, part)
                .unwrap(),
        ),
        false => {
            let answer = wait(calls.format(&document, part).unwrap());
            answer.map(|answer| answer.map(|answer| answer.value))
        }
    };
    let edits = edits.map_err(|error| error.message)?;
    Ok(edits.map(|edits| {
        played.host.documents.edit(path, &edits);
        let text = played.host.host().documents.text(path.to_owned());
        text.unwrap().text.to_string()
    }))
}

fn with_files(played: &Played) {
    for (path, text) in [
        ("packages/api/src/b.ts", "a=1\nb=2\n"),
        ("ci/.gitlab-ci.yml", "stage:test\n"),
        ("web/a.css", "a{b:c}\nd{e:f}\ng{h:i}\n"),
        ("web/a.json", "{}\n"),
        ("web/a.html", "</p>\n"),
        ("web/notes.txt", "a=1\n"),
    ] {
        played.host.documents.add_file(path, text);
    }
}

/// L8, LG-095, LG-096: Prettier formats the languages it knows, also one the editor has no name for, by the package that is
/// the nearest to the file; what the project leaves out stays as it is, and what Prettier does not know is for the others.
#[test]
fn l8_lg095_prettier_formats_every_language_of_its_own() {
    let played = Played::new(formats);
    played.host.settings.set("lsp.eslint", "off");
    played.host.trust.set(true);
    with_files(&played);
    let of_the_api = format!("{PACKAGE_OF_THE_API}/package.json");
    played.host.documents.add_file(&of_the_api, "{}");
    let by_itself = |path: &str| formatted(&played, path, None, false);
    let text = |text: &str| Ok(Some(text.to_owned()));
    assert_eq!(by_itself("packages/api/src/b.ts"), text("a = 1\nb = 2\n"));
    assert_eq!(by_itself("ci/.gitlab-ci.yml"), text("stage: test\n"));
    assert_eq!(by_itself("web/a.json"), text("{}\n"));
    assert_eq!(by_itself("web/notes.txt"), Ok(None));
    let why =
        "Prettier did not format the file: SyntaxError: Unexpected closing tag (1:2)\n> 1 | </p>";
    assert_eq!(by_itself("web/a.html"), Err(why.to_owned()));
    let packages: Vec<Value> = played
        .asked()
        .iter()
        .map(|it| it["package"].clone())
        .collect();
    assert_eq!(packages[0], format!("/project/{PACKAGE_OF_THE_API}"));
    assert_eq!(packages[1], "/project/node_modules/prettier");

    // A part: Prettier takes it in the units of JavaScript, or only the edits of its lines are made.
    let line = Range::new(Position::new(1, 0), Position::new(1, 6));
    let part = formatted(&played, "web/a.css", Some(line), false);
    assert_eq!(part, text("a{b:c}\nd{e: f}\ng{h:i}\n"));
    assert_eq!(played.asked().last().unwrap()["range"], json!([7, 13]));
}

/// L8, LG-097, NV-168: Prettier that is asked for by its name says why it does not format; the settings say whether it
/// formats by itself, which files, and which package it is.
#[test]
fn l8_lg097_when_prettier_formats() {
    let played = Played::new(formats);
    played.host.settings.set("lsp.eslint", "off");
    with_files(&played);
    let of = "Prettier did not format the file:";
    let by_name = |path: &str| formatted(&played, path, None, true);
    let refused = |why: &str| Err(format!("{of} {why}"));
    let untrusted = "the project is not trusted, and Prettier is a program of the project";
    assert_eq!(by_name("ci/.gitlab-ci.yml"), refused(untrusted));
    assert!(played.host.processes.started().is_empty());
    played.host.trust.set(true);
    let ignored = ".prettierignore or .gitignore leaves the file out";
    assert_eq!(by_name("web/a.json"), refused(ignored));
    let unknown = "it does not know files of this kind";
    assert_eq!(by_name("web/notes.txt"), refused(unknown));

    let settings = &played.host.settings;
    let css = Ok(Some("a{b: c}\nd{e: f}\ng{h: i}\n".to_owned()));
    settings.set(
        "lsp.prettier-files",
        SettingValue::Texts(vec!["**/*.{ts,yml}".into()]),
    );
    assert_eq!(formatted(&played, "web/a.css", None, false), Ok(None));
    settings.set("lsp.prettier-files", SettingValue::Texts(Vec::new()));
    settings.set("lsp.prettier", "on-request");
    assert_eq!(formatted(&played, "web/a.css", None, false), Ok(None));
    settings.set("lsp.prettier-package", "tools/prettier");
    assert_eq!(by_name("web/a.css"), css);
    let asked = played.asked();
    assert_eq!(asked.last().unwrap()["package"], "/project/tools/prettier");
    settings.set("lsp.prettier", "off");
    assert_eq!(
        by_name("web/a.css"),
        refused("it is turned off in the settings")
    );
}

/// L6, L8: a project without the packages starts no process, however many files are opened and formatted.
#[test]
fn l8_a_project_without_the_packages_runs_nothing() {
    let host = host();
    host.processes.add_program("node");
    host.documents.add_file(A, TEXT);
    host.registry
        .register(lsp::plugin(host.host()), TrustLevel::BuiltIn)
        .unwrap();
    host.trust.set(true);
    let document = host.documents.open(A);
    let asked = host.calls.format_by(lsp::PRETTIER_ASKED, &document, None);
    let error = wait(asked.unwrap()).unwrap_err();
    assert!(
        error.message.contains("npm install --save-dev prettier"),
        "{error:?}"
    );
    thread::sleep(Duration::from_millis(600));
    assert!(host.processes.started().is_empty());
}

/// L8: Prettier is asked about every language that the editor knows by itself, also about a new one.
#[test]
fn l8_prettier_is_asked_about_every_language() {
    let played = Played::new(formats);
    for language in webcyclone_core::LANGUAGES {
        let can = played.host.calls.has_feature(language, Feature::Formatting);
        assert!(can, "{language}");
    }
}

/// The rows of the list Language Services: the group, the words with what they are filled with, the detail and the command.
fn services(played: &Played) -> Vec<String> {
    let calls = &played.host.calls;
    let items = wait(calls.pick_list_items("lsp.services", None).unwrap()).unwrap();
    let items = items.into_iter().map(|item| {
        let Label::Message(words) = item.label else {
            panic!("a text of the plugin");
        };
        let filled = words.arguments.iter().map(|it| format!(" {}", it.value));
        let filled: String = filled.collect();
        let arguments = item.command.arguments.iter();
        let arguments = arguments.map(|it| match &it.value {
            SettingValue::Text(text) => format!(" {text}"),
            other => panic!("{other:?}"),
        });
        let arguments: String = arguments.collect();
        let group = item.group_key.unwrap_or_default();
        let detail = item.detail.map(|detail| format!(" ({detail})"));
        format!(
            "{group} {}{filled}{} > {}{arguments}",
            words.key,
            detail.unwrap_or_default(),
            item.command.command
        )
        .replace("services.", "")
    });
    items
        .filter(|item| !item.starts_with("typescript "))
        .collect()
}

/// L17, LG-006, LG-098, NV-169, NV-189: the list over the item of the status bar has the tools of the file in front with
/// their versions, their configuration and their settings; a trouble of theirs shows at the item, and goes when they
/// answer again.
#[test]
fn l17_the_services_of_the_status_bar() {
    let played = Played::new(|question| {
        let text = question["text"].as_str().unwrap();
        let config = "/project/packages/api/eslint.config.js";
        match (question["tool"].as_str().unwrap(), text.contains("broken")) {
            ("eslint", true) => {
                json!({"error": "no such plugin", "code": "failed", "version": "9.1.0", "config": config})
            }
            ("eslint", false) => json!({"messages": [], "version": "9.1.0", "config": config}),
            ("tslint", _) => json!({"error": "no configuration", "code": "no-config"}),
            _ => {
                json!({"error": "SyntaxError", "code": "syntax", "version": "3.4.0", "config": "/project/.prettierrc"})
            }
        }
    });
    let trouble = || {
        let mut items = played.host.services.status_items.items("en").into_iter();
        let item = items.find(|item| item.id == "lsp.status");
        item.filter(|item| item.level == StatusLevel::Warning)
            .and_then(|item| item.tooltip)
    };
    played.host.settings.set("lsp.typescript-server", false);
    // Many packages bring one with them; the project does not use it, so the list has nothing about it.
    played
        .host
        .documents
        .add_file("node_modules/tslint/package.json", "{}");
    played.host.trust.set(true);
    played.host.documents.open(A);
    eventually(|| !played.asked().is_empty());
    let of_prettier = [
        "prettier restart (node_modules/prettier) > lsp.restart-checks",
        "prettier settings > ui.open-settings prettier",
    ];
    let of_eslint = [
        "eslint restart-version 9.1.0 (node_modules/eslint) > lsp.restart-checks",
        "eslint open eslint.config.js (packages/api/eslint.config.js) > editor.open-file \
         packages/api/eslint.config.js",
        "eslint take-code-style > lsp.eslint-code-style",
        "eslint settings > ui.open-settings eslint",
    ];
    eventually(|| services(&played) == [&of_eslint[..], &of_prettier[..]].concat());
    assert_eq!(trouble(), None);

    // A mistake in a file is not a trouble of Prettier.
    let refused = formatted(&played, A, None, false);
    assert!(refused.is_err());
    assert_eq!(trouble(), None);
    let version = "prettier restart-version 3.4.0 (node_modules/prettier) > lsp.restart-checks";
    assert!(services(&played).contains(&version.to_owned()));
    // Its name says where it is.
    let at_the_root = "prettier open .prettierrc > editor.open-file .prettierrc";
    assert!(services(&played).contains(&at_the_root.to_owned()));

    played
        .host
        .documents
        .type_after(A, "var a = 1;", " // broken");
    let says = Some("ESLint failed: no such plugin".to_owned());
    eventually(|| trouble() == says);
    let why = "eslint failed no such plugin > editor.open-file packages/api/eslint.config.js";
    assert_eq!(services(&played)[0], why);

    let run = played
        .host
        .calls
        .run_command("lsp.restart-checks", Vec::new());
    let processes = played.host.processes.started().len();
    wait(run.unwrap()).unwrap();
    eventually(|| played.host.processes.started().len() > processes);
    eventually(|| trouble() == says);
    // Turned off: nothing is wrong with it any more, and the list leads to its settings.
    played.host.settings.set("lsp.eslint", "off");
    eventually(|| trouble().is_none());
    assert_eq!(
        services(&played)[0],
        "eslint settings-off > ui.open-settings eslint"
    );
}

/// L46, LG-104: the indent, the quotes and the semicolons that ESLint wants go to the command that writes them into the settings
/// of the project, and the person reads the words of the rules; without ESLint nothing is written.
#[test]
fn l46_lg104_the_code_style_of_eslint() {
    let played = Played::new(|question| match question["tool"].as_str().unwrap() {
        "style" => json!({"version": "9.1.0", "indent": 2, "tabs": false, "quotes": "single",
            "semicolons": "remove", "said": {"indent": "2", "quotes": "single"}}),
        _ => json!({"error": "no configuration", "code": "no-config"}),
    });
    let taken = Arc::<Mutex<Vec<Argument>>>::default();
    let parameter = |name: &str, kind| Parameter {
        name: name.into(),
        kind,
        required: false,
    };
    let write = Command {
        parameters: vec![
            parameter("from", ValueKind::Text),
            parameter("indent-size", ValueKind::Number),
            parameter("indent-with-tabs", ValueKind::Boolean),
            parameter("quotes", ValueKind::Text),
            parameter("semicolons", ValueKind::Text),
        ],
        ..command("editor.take-code-style")
    };
    let mut editor = plugin("editor", vec![write.into()]);
    editor.handlers.command_handler = Some(Arc::new(Taking(taken.clone())));
    let registry = &played.host.registry;
    // The one of the tests knows other commands.
    registry.unregister("editor").unwrap();
    registry.register(editor, TrustLevel::BuiltIn).unwrap();
    let ask = || {
        let calls = &played.host.calls;
        wait(
            calls
                .run_command("lsp.eslint-code-style", Vec::new())
                .unwrap(),
        )
    };
    let told = |id: &str| {
        let shown = played.host.services.notifications.shown("en").into_iter();
        let mut shown = shown.filter(|shown| shown.id == id);
        shown.next().map(|shown| shown.text)
    };
    played.host.trust.set(true);
    ask().unwrap();
    eventually(|| !taken.lock().unwrap().is_empty());
    let expected = [
        Argument::new("indent-with-tabs", false),
        Argument::new("indent-size", 2.),
        Argument::new("quotes", "single"),
        Argument::new("semicolons", "remove"),
        Argument::new("from", "ESLint"),
    ];
    assert_eq!(*taken.lock().unwrap(), expected);
    let words = told("lsp.code-style-taken").expect("a word about it");
    assert!(words.contains("indent 2, quotes single, semi —"), "{words}");

    taken.lock().unwrap().clear();
    played
        .host
        .documents
        .delete_file("node_modules/eslint/package.json");
    ask().unwrap();
    assert!(told("lsp.no-eslint").is_some());
    assert!(taken.lock().unwrap().is_empty());
}

/// Keeps what the command was run with.
struct Taking(Arc<Mutex<Vec<Argument>>>);

impl CommandHandler for Taking {
    fn run(&self, _: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        self.0.lock().unwrap().extend(args);
        Box::pin(std::future::ready(Ok(())))
    }
}

/// L6: another setting of ESLint is one at once: turned off it takes its problems with it, turned on it looks again.
#[test]
fn l6_the_settings_of_eslint_work_at_once() {
    let played = Played::new(checks);
    played.host.trust.set(true);
    played.host.documents.open(A);
    eventually(|| played.problems(A).len() == 3);
    let settings = &played.host.settings;
    settings.set("lsp.eslint", "off");
    eventually(|| played.problems(A).is_empty());
    settings.set("lsp.eslint", "automatic");
    eventually(|| played.problems(A).len() == 3);
    let masks = |mask: &str| SettingValue::Texts(vec![mask.into()]);
    settings.set("lsp.eslint-files", masks("web/**"));
    eventually(|| played.problems(A).is_empty());
    settings.set("lsp.eslint-files", masks("packages/**"));
    eventually(|| played.problems(A).len() == 3);
}

/// U57, UI-85: in Power Save Mode a linter looks at a file when it opens and when it is saved, not at every change.
#[test]
fn u57_a_linter_waits_for_a_save_in_power_save_mode() {
    let played = Played::new(checks);
    played.host.trust.set(true);
    let window = Plugin {
        manifest: Manifest {
            id: "ui".into(),
            name_key: "name".into(),
            version: "0.1.0".into(),
            api_version: VERSION.into(),
            contributions: vec![
                Setting {
                    key: "ui.power-save".into(),
                    kind: ValueKind::Boolean,
                    default: SettingValue::Boolean(false),
                    description_key: "name".into(),
                    choices: Vec::new(),
                    program: false,
                }
                .into(),
            ],
            strings: vec![StringResource {
                locale: "en".into(),
                toml: "name = \"The window\"\n".into(),
            }],
            author: None,
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers::default(),
    };
    let registry = &played.host.registry;
    registry.register(window, TrustLevel::BuiltIn).unwrap();
    played.host.settings.set("ui.power-save", true);
    played.host.documents.open(A);
    eventually(|| played.problems(A).len() == 3);
    let looks = played.asked().len();
    played
        .host
        .documents
        .type_after(A, "var a = 1;\n", "var c = 1;\n");
    thread::sleep(Duration::from_millis(600));
    assert_eq!(played.asked().len(), looks, "a change is not looked at");
    played.host.documents.save(A);
    eventually(|| played.asked().len() > looks && played.problems(A).len() == 4);
}

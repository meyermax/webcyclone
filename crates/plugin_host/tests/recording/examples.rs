//! AG-9, QA-2: the three examples of the SDK recorded by the host as the application runs them — "a minute of usual
//! work" each, the scenarios of the probe of step 1 (`prototype/stage5/recording/src/scenarios.rs`): the size of
//! each recording is printed (`--no-capture`) and its file is kept in the temporary directory of the target.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use webcyclone_core::{
    api::{
        commands::Argument,
        documents::{Document, Documents as _},
        text::{Position, Range, TextEdit},
        values::Value,
    },
    testing::wait,
};

use crate::{World, entries, read, repository, services, write};

/// Copies a folder of the repository, as a user does who installs a plugin by copying its folder.
fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        match entry.file_type().unwrap().is_dir() {
            true => copy_folder(&entry.path(), &target),
            false => write(&target, &std::fs::read_to_string(entry.path()).unwrap()),
        }
    }
}

impl World {
    pub(crate) fn example(
        id: &'static str,
        files: &'static [(&'static str, &'static str)],
    ) -> Self {
        Self::example_with(id, files, webcyclone_plugin_host::Limits::default())
    }

    /// The same with the limits of calls `limits`.
    pub(crate) fn example_with(
        id: &'static str,
        files: &'static [(&'static str, &'static str)],
        limits: webcyclone_plugin_host::Limits,
    ) -> Self {
        let world = World::with_limits(
            Box::new(move |global, project| {
                copy_folder(
                    &repository().join("plugins/examples").join(id),
                    &global.join(id),
                );
                for (path, text) in files {
                    write(&project.join(path), text);
                }
            }),
            limits,
        );
        world.ready(id);
        world
    }

    /// Waits until the calls of the plugin have stopped coming for a while: the events it gets come through the
    /// queue of the core, the commands it starts itself later.
    pub(crate) fn settle(&self, id: &str) {
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut quiet = 0;
        let mut calls = u64::MAX;
        while quiet < 20 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(15));
            let now = self.status(id).map_or(0, |status| status.account.calls);
            match now == calls {
                true => quiet += 1,
                false => quiet = 0,
            }
            calls = now;
        }
    }

    /// Types `text` at `at`, one character an edit, as a person does; `at` follows the caret.
    fn type_text(&self, path: &str, at: &mut Position, text: &str) {
        for char in text.chars() {
            self.test
                .documents
                .edit(path, &[TextEdit::new(Range::at(*at), char.to_string())]);
            if char == '\n' {
                *at = Position::new(at.line + 1, 0);
            } else {
                at.character += char.len_utf16() as u32;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    fn list(&self, window: &str) {
        let items = self.test.calls.list_items(window).expect("asked");
        wait(items).expect("the list");
    }
}

/// Records the scenario and says what the recording is.
fn record(
    id: &'static str,
    files: &'static [(&'static str, &'static str)],
    scenario: fn(&World),
) -> serde_json::Value {
    let world = World::example(id, files);
    world.start(id, Some("minute")).unwrap();
    scenario(&world);
    world.settle(id);
    let (kept, text, recording) = world.stop_and_read(id);
    let entries = entries(&recording);
    let services = services(&recording);
    let mut by_function = std::collections::BTreeMap::<String, usize>::new();
    for call in recording["calls"].as_array().into_iter().flatten() {
        for host in call["host"].as_array().into_iter().flatten() {
            *by_function
                .entry(host["fn"].as_str().unwrap_or_default().to_owned())
                .or_default() += host.to_string().len();
        }
    }
    let mut biggest: Vec<_> = by_function.into_iter().collect();
    biggest.sort_by_key(|(_, bytes)| std::cmp::Reverse(*bytes));
    biggest.truncate(3);
    println!(
        "{id}: {} bytes, {} calls into the plugin, {} calls of services; the most bytes: {biggest:?}",
        text.len(),
        entries.len(),
        services.len()
    );
    let out =
        std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{id}.minute.json"));
    let _ = std::fs::write(&out, &text);
    assert_eq!(kept.bytes, text.len() as u64);
    assert_eq!(entries[0], "activate");
    // A call in flight when the recording stops is kept as one without an answer; under load an event of the end of
    // a scenario may still be one.
    let unanswered = text.matches("\"unanswered\"").count();
    println!("{id}: {unanswered} calls in flight when the recording stopped");
    assert!(
        unanswered <= 1,
        "only the last call may be in flight:\n{text}"
    );
    let (again, _) = read(&kept.file);
    assert_eq!(again, text);
    recording
}

/// `acme.hello`: ten greetings, another name in the settings, ten more.
pub(crate) fn hello(world: &World) {
    for _ in 0..10 {
        world.run("acme.hello.greet").expect("greets");
    }
    world
        .test
        .settings
        .set("acme.hello.name", Value::Text("Ada".into()));
    world.settle("acme.hello");
    for _ in 0..10 {
        world.run("acme.hello.greet").expect("greets");
    }
}

pub(crate) const TODO_FILES: &[(&str, &str)] = &[
    (
        "src/main.ts",
        "// TODO: split the module\nexport function main() {\n  return 1; // FIXME: a real value\n}\n",
    ),
    (
        "src/util.ts",
        "export const a = 1;\n// TODO: more helpers\n",
    ),
    ("lib/old.js", "module.exports = {}; // FIXME remove\n"),
    ("README.md", "# A project\n\nTODO: write the readme\n"),
    ("package.json", "{ \"name\": \"a\" }\n"),
];

/// `acme.todo`: the window shown, its list, a file opened, a line with a mark typed, saved, a refresh, closed.
pub(crate) fn todo(world: &World) {
    world.run("acme.todo.toggle").expect("toggles");
    world.list("acme.todo.list");
    world.settle("acme.todo");
    world.test.documents.open("src/util.ts");
    world.settle("acme.todo");
    let mut at = Position::new(2, 0);
    world.type_text(
        "src/util.ts",
        &mut at,
        "// TODO: a mark typed by a person\nexport const b = 2;\n",
    );
    world.test.documents.save("src/util.ts");
    world.settle("acme.todo");
    world.list("acme.todo.list");
    world.run("acme.todo.refresh").expect("refreshes");
    world.test.documents.close("src/util.ts");
    world.settle("acme.todo");
    world.list("acme.todo.list");
}

pub(crate) const NO_CONSOLE_FILES: &[(&str, &str)] = &[(
    "src/app.ts",
    "import { run } from \"./run\";\n\nconsole.log(\"start\");\nexport function app(): number {\n  const value = run();\n  console.log(value);\n  return value;\n}\n",
)];

/// `acme.no-console`: the file opened, a minute of typing (300 characters with two calls of `console.log`), the
/// quick fix asked for and applied, the icon on the margin clicked, the file closed.
pub(crate) fn no_console(world: &World) {
    let path = "src/app.ts";
    let document = world.test.documents.open(path);
    world.settle("acme.no-console");
    let mut at = Position::new(8, 0);
    let mut typed = String::new();
    while typed.chars().count() < 300 {
        typed.push_str(
            "export function helper(a: number): number {\n  console.log(a);\n  return a * 2;\n}\n",
        );
    }
    let typed: String = typed.chars().take(300).collect();
    world.type_text(path, &mut at, &typed);
    world.settle("acme.no-console");
    let document = world
        .test
        .documents
        .text(path.into())
        .map_or(document.clone(), |text| Document {
            version: text.version,
            ..document.clone()
        });
    let range = Range::new(Position::new(2, 0), Position::new(2, 0));
    let actions = wait(
        world
            .test
            .calls
            .code_actions(&document, range, None)
            .expect("asked"),
    )
    .expect("the actions");
    let action = actions.first().expect("the quick fix of line 3");
    let data = action.value.data.clone();
    let edits = world
        .test
        .calls
        .resolve_code_action(&action.provider, &document, &data)
        .expect("asked");
    wait(edits).expect("the edits");
    world.settle("acme.no-console");
    let args = vec![
        Argument {
            name: "path".into(),
            value: Value::Text(path.into()),
        },
        Argument {
            name: "line".into(),
            value: Value::Integer(5),
        },
    ];
    world
        .run_with("acme.no-console.remove", args)
        .expect("removes");
    world.test.documents.close(path);
}

#[test]
fn ag9_qa2_hello_a_minute_is_recorded() {
    let recording = record("acme.hello", &[], hello);
    let greetings = entries(&recording)
        .iter()
        .filter(|call| *call == "command-handler.run")
        .count();
    assert_eq!(greetings, 20);
    assert!(
        entries(&recording)
            .iter()
            .any(|call| call == "settings-handler.changed")
    );
}

#[test]
fn ag9_qa2_todo_a_minute_is_recorded() {
    let recording = record("acme.todo", TODO_FILES, todo);
    let entries = entries(&recording);
    for call in [
        "tool-window-handler.list-items",
        "document-handler.event",
        "command-handler.run",
    ] {
        assert!(
            entries.iter().any(|entry| entry == call),
            "{call}: {entries:?}"
        );
    }
}

#[test]
fn ag9_qa2_no_console_a_minute_is_recorded() {
    let recording = record("acme.no-console", NO_CONSOLE_FILES, no_console);
    let entries = entries(&recording);
    for call in [
        "document-handler.event",
        "language-handler.code-actions",
        "language-handler.resolve-code-action",
    ] {
        assert!(
            entries.iter().any(|entry| entry == call),
            "{call}: {entries:?}"
        );
    }
    let published = services(&recording)
        .iter()
        .filter(|(function, ..)| function == "diagnostics.publish")
        .count();
    assert!(published > 10, "a publication on each edit: {published}");
}

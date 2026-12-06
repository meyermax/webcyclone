//! "A minute of usual work" with each example of the SDK, driven through the core as the application drives it:
//! commands, documents that open, change at the pace of typing, are saved and closed, the questions of the editor.

use std::time::{Duration, Instant};

use webcyclone_core::{
    api::{
        commands::Argument,
        documents::Documents as _,
        text::{Position, Range, TextEdit},
        values::Value,
    },
    testing::wait,
};

use crate::session::Session;

impl Session {
    /// Waits until the calls into the plugin in flight have ended, without the quiet time of `settle`.
    pub fn idle(&self) {
        let deadline = Instant::now() + Duration::from_secs(30);
        // The core may not have called the plugin yet: the event goes through its queue.
        std::thread::sleep(Duration::from_micros(300));
        while !self.recorder.is_idle() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    /// Types `text` at `at`, one character an edit, as a person does; `at` follows the caret.
    pub fn type_text(&self, path: &str, at: &mut Position, text: &str) {
        for char in text.chars() {
            self.test.documents.edit(path, &[TextEdit::new(Range::at(*at), char.to_string())]);
            if char == '\n' {
                *at = Position::new(at.line + 1, 0);
            } else {
                at.character += char.len_utf16() as u32;
            }
            self.idle();
        }
    }
}

/// `acme.hello`: ten greetings, another name in the settings, ten more.
pub fn hello(session: &Session) {
    for _ in 0..10 {
        session.command("acme.hello.greet", Vec::new()).expect("greets");
    }
    session.test.settings.set("acme.hello.name", Value::Text("Ada".into()));
    session.settle();
    for _ in 0..10 {
        session.command("acme.hello.greet", Vec::new()).expect("greets");
    }
}

/// The files of the project of `acme.todo`.
pub const TODO_FILES: &[(&str, &str)] = &[
    ("src/main.ts", "// TODO: split the module\nexport function main() {\n  return 1; // FIXME: a real value\n}\n"),
    ("src/util.ts", "export const a = 1;\n// TODO: more helpers\n"),
    ("lib/old.js", "module.exports = {}; // FIXME remove\n"),
    ("README.md", "# A project\n\nTODO: write the readme\n"),
    ("package.json", "{ \"name\": \"a\" }\n"),
];

/// `acme.todo`: the window shown, its list, a file opened, a line with a mark typed, saved, a refresh, closed.
pub fn todo(session: &Session) {
    session.command("acme.todo.toggle", Vec::new()).expect("toggles");
    let items = session.test.calls.list_items("acme.todo.list").expect("asked");
    wait(items).expect("the list");
    session.settle();
    session.test.documents.open("src/util.ts");
    session.settle();
    let mut at = Position::new(2, 0);
    session.type_text("src/util.ts", &mut at, "// TODO: a mark typed by a person\nexport const b = 2;\n");
    session.test.documents.save("src/util.ts");
    session.settle();
    let items = session.test.calls.list_items("acme.todo.list").expect("asked");
    wait(items).expect("the list");
    session.command("acme.todo.refresh", Vec::new()).expect("refreshes");
    session.test.documents.close("src/util.ts");
    session.settle();
    let items = session.test.calls.list_items("acme.todo.list").expect("asked");
    wait(items).expect("the list");
    session.settle();
}

/// The file of the project of `acme.no-console`.
pub const NO_CONSOLE_FILES: &[(&str, &str)] = &[(
    "src/app.ts",
    "import { run } from \"./run\";\n\nconsole.log(\"start\");\nexport function app(): number {\n  const value = run();\n  console.log(value);\n  return value;\n}\n",
)];

/// `acme.no-console`: the file opened, a minute of typing (300 characters with two calls of `console.log`), the
/// quick fix asked for and applied, the icon on the margin clicked, the file closed.
pub fn no_console(session: &Session) {
    let path = "src/app.ts";
    let document = session.test.documents.open(path);
    session.settle();
    let mut at = Position::new(8, 0);
    let mut typed = String::new();
    while typed.chars().count() < 300 {
        typed.push_str("export function helper(a: number): number {\n  console.log(a);\n  return a * 2;\n}\n");
    }
    let typed: String = typed.chars().take(300).collect();
    session.type_text(path, &mut at, &typed);
    session.settle();
    let document = session.test.documents.text(path.into()).map_or(document.clone(), |text| {
        webcyclone_core::api::documents::Document { version: text.version, ..document.clone() }
    });
    let range = Range::new(Position::new(2, 0), Position::new(2, 0));
    let actions = session.test.calls.code_actions(&document, range, None).expect("asked");
    let actions = wait(actions).expect("the actions");
    let action = actions.first().expect("the quick fix of line 3");
    let data = action.value.data.clone();
    let edits = session.test.calls.resolve_code_action(&action.provider, &document, &data).expect("asked");
    wait(edits).expect("the edits");
    session.settle();
    let args = vec![
        Argument { name: "path".into(), value: Value::Text(path.into()) },
        Argument { name: "line".into(), value: Value::Integer(5) },
    ];
    session.command("acme.no-console.remove", args).expect("removes");
    session.test.documents.close(path);
    session.settle();
}

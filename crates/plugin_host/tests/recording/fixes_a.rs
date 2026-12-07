//! The fixes of review A of stage 5 in the recording (docs/decisions/0101): the whole class of each finding, beyond
//! the test of the finding (`review_a.rs`). A link in the project that leads out of it, made before or after the
//! recording started, to a file or a directory, for every function whose class is `outside` (Н5); a secret and the
//! clipboard another plugin got (Н6); marks that are what the recording put and short values (О3); a call the host
//! ends before its code runs (Н7). Each looks for the value in the bytes of the file.

use std::time::Duration;

use webcyclone_core::{
    api::{
        commands::Argument,
        text::{Position, Range, TextEdit},
        values::Value,
    },
    testing::wait,
};

use crate::{World, said, services, write, write_plugin};

/// A file of a directory outside of the project that the person allowed the plugin to read and write.
struct Outside {
    _dir: tempfile::TempDir,
    real: std::path::PathBuf,
}

const NOTE: &str = "the first line of a private note\nthe second line, also private\n";

impl Outside {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let real = std::fs::canonicalize(dir.path()).unwrap();
        write(&real.join("note.ts"), NOTE);
        Self { _dir: dir, real }
    }

    /// `[permissions]` of the plugin and what follows it.
    fn permissions(&self, more: &str) -> &'static str {
        let place = self.real.display();
        let scopes = format!("[\"project\", {{ path = \"{place}\" }}]");
        Box::leak(
            format!("files = {{ read = {scopes}, write = {scopes} }}\n{more}").into_boxed_str(),
        )
    }
}

/// Every text of a file of a recording that must not be there.
fn assert_kept_out(text: &str, values: &[&str]) {
    for value in values {
        assert!(
            !text.contains(value),
            "{value:?} is in the recording:\n{text}"
        );
    }
}

fn path_argument(path: &str) -> Vec<Argument> {
    vec![Argument {
        name: "path".into(),
        value: Value::Text(path.into()),
    }]
}

/// AG-10 (review A, Н5): a file outside of the project read through a link to a directory in the project is kept out;
/// a file of the project read the same way is kept whole.
#[test]
fn ag10_a_file_outside_through_a_link_to_a_directory_is_kept_out() {
    let outside = Outside::new();
    let real = outside.real.clone();
    let world = World::new(Box::new(move |global, project| {
        write_plugin(global, outside_permissions(&real), crate::MAIN);
        write(&project.join("src/a.ts"), "export const a = 1;\n");
        std::os::unix::fs::symlink(&real, project.join("src/notes")).unwrap();
    }));
    world.ready("acme.rec");
    world.start("acme.rec", Some("directory")).unwrap();
    world
        .run_with("acme.rec.with-path", path_argument("src/notes/note.ts"))
        .unwrap();
    world
        .run_with("acme.rec.with-path", path_argument("src/a.ts"))
        .unwrap();
    let (_, text, recording) = world.stop_and_read("acme.rec");
    assert_kept_out(&text, &["private note", "the second line"]);
    let reads: Vec<String> = services(&recording)
        .into_iter()
        .filter(|(function, ..)| function == "documents.read")
        .map(|(_, _, answer)| answer["ok"].as_str().unwrap_or_default().to_owned())
        .collect();
    assert!(reads[0].starts_with("\u{27e8}outside 1: "), "{reads:?}");
    assert_eq!(
        reads[1], "export const a = 1;\n",
        "a file of the project is whole"
    );
    drop(outside);
}

fn outside_permissions(real: &std::path::Path) -> &'static str {
    let place = real.display();
    Box::leak(
        format!("files = {{ read = [\"project\", {{ path = \"{place}\" }}] }}").into_boxed_str(),
    )
}

/// AG-10 (review A, Н5): a link that came into the project after the recording started leads out of it all the same:
/// the class is decided by the real path at each call.
#[test]
fn ag10_a_link_that_came_after_the_recording_started_is_outside() {
    let outside = Outside::new();
    let real = outside.real.clone();
    let world = World::new(Box::new(move |global, project| {
        write_plugin(global, outside_permissions(&real), crate::MAIN);
        write(&project.join("src/a.ts"), "export const a = 1;\n");
    }));
    world.ready("acme.rec");
    world.start("acme.rec", Some("late-link")).unwrap();
    world
        .run_with("acme.rec.with-path", path_argument("src/a.ts"))
        .unwrap();
    std::os::unix::fs::symlink(
        outside.real.join("note.ts"),
        world.project.path().join("src/late.ts"),
    )
    .unwrap();
    world.test.documents.add_file("src/late.ts", NOTE);
    world
        .run_with("acme.rec.with-path", path_argument("src/late.ts"))
        .unwrap();
    let (_, text, _) = world.stop_and_read("acme.rec");
    assert_kept_out(&text, &["private note", "the second line"]);
    assert!(text.contains("export const a = 1;"), "{text}");
}

/// The code of `acme.rec` for an open document outside of the project through a link: what the person types into it
/// (its events), its text, the edits the plugin writes into it and the ones of its quick fix.
const LINKED_MAIN: &str = r#"import { documents, notifications, type Plugin } from "webcyclone:plugin";
function say(what: string, value: string): void {
  notifications.show("acme.rec.said", [{ name: "what", value: what }, { name: "value", value }]);
}
const at = { line: 0, character: 0 };
export default {
  documentHandler: {
    event(event) {
      if (event.tag === "changed") {
        say("typed", (event.val.edits ?? []).map((edit) => edit.newText).join(""));
      }
    },
  },
  languageHandler: {
    codeActions() {
      return [{ title: "Fix", kind: "quick-fix", preferred: true, data: "fix" }];
    },
    resolveCodeAction(_provider, document) {
      return [{ path: document.path, edits: [{ range: { start: at, end: at }, newText: "// a private header the quick fix gives\n" }] }];
    },
  },
  commandHandler: {
    async run(command) {
      if (command === "acme.rec.peek") {
        say("text", documents.text("src/link.ts")?.text ?? "nothing");
      }
      if (command === "acme.rec.write") {
        const version = documents.text("src/link.ts")?.version;
        await documents.apply([{ path: "src/link.ts", version, edits: [{ range: { start: at, end: at }, newText: "// a private line the plugin writes\n" }] }]);
      }
    },
  },
} satisfies Plugin;
"#;

/// AG-10 (review A, Н5): every function whose class is `outside` keeps out what it carries of an open document outside
/// of the project through a link in it — its text (`documents.text`), what a person types into it (the events of the
/// document), the edits the plugin writes into it (`documents.apply`) and the edits of its quick fix
/// (`language-handler.resolve-code-action`; `format` has the same class and is open to built-in plugins only).
#[test]
fn ag10_every_function_of_the_class_outside_keeps_out_a_document_through_a_link() {
    let outside = Outside::new();
    let permissions = outside.permissions(
        "\n[[document-listener]]\nlanguages = [\"typescript\"]\n\n[[language-provider]]\nid = \"acme.rec.formats\"\n\
         languages = [\"typescript\"]\nfeatures = [\"code-actions\"]",
    );
    let link_to = outside.real.join("note.ts");
    let world = World::new(Box::new(move |global, project| {
        write_plugin(global, permissions, LINKED_MAIN);
        std::fs::create_dir_all(project.join("src")).unwrap();
        std::os::unix::fs::symlink(&link_to, project.join("src/link.ts")).unwrap();
    }));
    world.ready("acme.rec");
    world.start("acme.rec", Some("linked-document")).unwrap();
    let path = "src/link.ts";
    world.test.documents.open(path);
    world.run("acme.rec.peek").unwrap();
    let typed = "a private word typed by the person";
    world.test.documents.edit(
        path,
        &[TextEdit::new(Range::at(Position::new(2, 0)), typed)],
    );
    let document = world.test.documents.open(path);
    let range = Range::at(Position::new(0, 0));
    let actions = wait(
        world
            .test
            .calls
            .code_actions(&document, range, None)
            .expect("asked"),
    )
    .expect("the actions");
    let action = actions.first().expect("the quick fix");
    let edits = world
        .test
        .calls
        .resolve_code_action(&action.provider, &document, &action.value.data)
        .expect("asked");
    wait(edits).expect("the edits");
    world.run("acme.rec.write").unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let (_, text, recording) = world.stop_and_read("acme.rec");
    let functions: Vec<String> = recording["calls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|call| call["call"].as_str().unwrap().to_owned())
        .collect();
    for function in [
        "document-handler.event",
        "language-handler.resolve-code-action",
    ] {
        assert!(
            functions.iter().any(|known| known == function),
            "{functions:?}"
        );
    }
    assert_kept_out(
        &text,
        &[
            "private note",
            "the second line",
            typed,
            "a private header the quick fix gives",
            "a private line the plugin writes",
        ],
    );
}

/// The manifest of a plugin that is not recorded and gives others what it reads: a secret and the clipboard, into the
/// text of a document of the project.
const GIVER: &str = "id = \"acme.giver\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\n\
                     implementation = \"ts\"\n\n[permissions]\nsecrets = true\nclipboard = [\"read\"]\n\
                     files = { read = [\"project\"], write = [\"project\"] }\n\n\
                     [[command]]\nid = \"acme.giver.give\"\ntitle-key = \"name\"\n";

const GIVER_MAIN: &str = r#"import { clipboard, documents, secrets, type Plugin } from "webcyclone:plugin";
const at = { line: 0, character: 0 };
export default {
  commandHandler: {
    async run() {
      const token = (await secrets.get("token")) ?? "";
      const copied = (await clipboard.readText()) ?? "";
      await documents.apply([{ path: "src/a.ts", edits: [{ range: { start: at, end: at }, newText: `// ${token} and ${copied}\n` }] }]);
    },
  },
} satisfies Plugin;
"#;

/// AG-10 (review A, Н6): a secret and the clipboard that a plugin which is not recorded got are kept out of the
/// recording of another plugin they reached — here through the text of a document, which the recorded plugin reads.
#[test]
fn ag10_a_secret_and_the_clipboard_another_plugin_got_are_kept_out() {
    const TOKEN: &str = "a-token-of-the-giver-0123456789";
    const COPIED: &str = "copied by the person: hunter2-hunter2";
    let world = World::new(Box::new(|global, project| {
        write_plugin(global, "files = { read = [\"project\"] }", crate::MAIN);
        let giver = global.join("acme.giver");
        write(&giver.join("plugin.toml"), GIVER);
        write(&giver.join("strings/en.toml"), "name = \"Giver\"\n");
        write(&giver.join("src/main.ts"), GIVER_MAIN);
        write(&project.join("src/a.ts"), "export const a = 1;\n");
    }));
    world.ready("acme.rec");
    world.ready("acme.giver");
    world.secrets.put("token", TOKEN);
    *world.clipboard.0.lock().unwrap() = Some(COPIED.to_owned());
    world.test.documents.open("src/a.ts");
    world.start("acme.rec", Some("given")).unwrap();
    world.run("acme.giver.give").unwrap();
    world.run("acme.rec.peek").unwrap();
    let (_, text, recording) = world.stop_and_read("acme.rec");
    let peeked = said(&recording);
    assert!(
        peeked
            .iter()
            .any(|(what, value)| what == "peek" && value.contains("export const a")),
        "the plugin read the document: {peeked:?}"
    );
    assert_kept_out(&text, &[TOKEN, "hunter2"]);
}

/// The code of `acme.rec` that says what a secret and the clipboard are, in texts of its own.
const SAYING_MAIN: &str = r#"import { clipboard, notifications, secrets, type Plugin } from "webcyclone:plugin";
function say(what: string, value: string): void {
  notifications.show("acme.rec.said", [{ name: "what", value: what }, { name: "value", value }]);
}
export default {
  commandHandler: {
    async run() {
      const copied = (await clipboard.readText()) ?? "";
      const pin = (await secrets.get("pin")) ?? "";
      const digit = (await secrets.get("digit")) ?? "";
      say("copied", `the clipboard is ${copied}`);
      say("pin", `PIN ${pin}.`);
      say("digit", digit);
      say("inside", `v${pin}x and a${digit}`);
    },
  },
} satisfies Plugin;
"#;

/// AG-10 (review A, О3): the clipboard that looks like a mark of the recording is withheld all the same; a secret of
/// three characters is replaced where it is a word of its own and one of one character where it is the whole text —
/// inside a longer word they stay, the boundary of docs/decisions/0101.
#[test]
fn ag10_a_clipboard_like_a_mark_and_short_secrets_are_kept_out() {
    const LIKE_A_MARK: &str = "\u{27e8}a clipboard of the person that looks like a mark\u{27e9}";
    let world = World::new(Box::new(|global, _| {
        write_plugin(
            global,
            "secrets = true\nclipboard = [\"read\"]",
            SAYING_MAIN,
        );
    }));
    world.ready("acme.rec");
    world.secrets.put("pin", "123");
    world.secrets.put("digit", "7");
    *world.clipboard.0.lock().unwrap() = Some(LIKE_A_MARK.to_owned());
    world.start("acme.rec", Some("short")).unwrap();
    world.run("acme.rec.go").unwrap();
    let (_, text, recording) = world.stop_and_read("acme.rec");
    assert_kept_out(&text, &["looks like a mark"]);
    let said: std::collections::BTreeMap<String, String> = said(&recording).into_iter().collect();
    assert_eq!(
        said["copied"],
        "the clipboard is \u{27e8}clipboard 1\u{27e9}"
    );
    assert_eq!(said["pin"], "PIN \u{27e8}secret 1\u{27e9}.");
    assert_eq!(said["digit"], "\u{27e8}secret 2\u{27e9}");
    assert_eq!(
        said["inside"], "v123x and a7",
        "a short secret inside a word stays"
    );
}

/// The code of `acme.rec` whose command waits long: commands of it pile up in flight.
const WAITING_MAIN: &str = r#"import { background, type Plugin } from "webcyclone:plugin";
let done = 0;
export default {
  commandHandler: {
    async run(command) {
      if (command === "acme.rec.sleep") {
        await background.sleep(1500);
        done += 1;
      }
    },
  },
} satisfies Plugin;
"#;

/// AG-9, AG-11 (review A, Н7): a command the host refuses before its code runs — more commands of the plugin wait than
/// it may have in flight (`call.too-many`) — is not in the recording: its code never ran, so the plugin saw nothing of
/// it, and the replay does not run it. Before the fix it was put at the end with its error, and the replay ran it.
#[test]
fn ag9_ag11_a_command_the_host_refuses_before_its_code_runs_is_not_recorded() {
    let world = World::new(Box::new(|global, _| {
        write_plugin(global, "", WAITING_MAIN);
    }));
    world.ready("acme.rec");
    world.start("acme.rec", Some("too-many")).unwrap();
    let mut started = Vec::new();
    for _ in 0..webcyclone_core::MAX_COMMANDS_IN_FLIGHT + 1 {
        let call = world
            .test
            .calls
            .run_command("acme.rec.sleep", Vec::new())
            .expect("the command starts");
        started.push(call);
        std::thread::sleep(Duration::from_millis(5));
    }
    let ended: Vec<Result<(), _>> = started.into_iter().map(wait).collect();
    let refused = ended
        .iter()
        .filter(|ended| {
            ended
                .as_ref()
                .is_err_and(|error| error.code == "call.too-many")
        })
        .count();
    assert!(refused >= 1, "{ended:?}");
    let (kept, text, _) = world.stop_and_read("acme.rec");
    assert!(!text.contains("call.too-many"), "{text}");
    assert_eq!(
        kept.calls as usize,
        1 + webcyclone_core::MAX_COMMANDS_IN_FLIGHT + 1 - refused,
        "activate and the commands whose code ran"
    );
    let tested = world.test("acme.rec", Some(&["too-many"]), 1).unwrap();
    assert!(tested.passed(), "{}", crate::replay::shown(&tested));
}

/// AG-9, REL-1 (review A, О4): the recordings of a project that end at once — the application quits — are written
/// whole, each on a thread of its own, and what waits for them gets each file.
#[test]
fn ag9_rel1_recordings_that_end_at_once_are_written_and_waited_for() {
    let world = World::new(Box::new(|global, _| {
        write_plugin(global, "", crate::MAIN);
    }));
    world.ready("acme.rec");
    world.start("acme.rec", Some("at-once")).unwrap();
    world.run("acme.rec.go").unwrap();
    world.run("acme.rec.count").unwrap();
    let writing = world
        .plugins
        .end_recordings(webcyclone_plugin_host::recording::Ended::Closed);
    assert_eq!(writing.len(), 1);
    let (written, left) = writing.wait(std::time::Instant::now() + Duration::from_secs(30));
    assert_eq!(left, 0);
    let kept = written.into_iter().next().unwrap().unwrap();
    let (_, recording) = crate::read(&kept.file);
    assert_eq!(kept.calls, 3);
    assert_eq!(recording["calls"].as_array().map(Vec::len), Some(3));
    assert!(
        world
            .plugins
            .end_recordings(webcyclone_plugin_host::recording::Ended::Closed)
            .is_empty(),
        "nothing more to end"
    );
}

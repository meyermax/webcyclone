//! The methods of the control API that read (step 4 of stage 5: AG-2, AG-6, AG-1, SEC-1, REL-1, AR-4;
//! docs/decisions/0096) against the running application, through the socket, `webcyclone ctl` and the bridge of MCP
//! (`control_calls`): the open documents with their texts and the selection, the diagnostics, the plugins and the
//! console of one — small and large, empty, refused with what to do, in `--safe-mode`, in two projects of one
//! process; reading changes nothing a person sees.

use std::{path::Path, rc::Rc};

use gpui_kit::TestAppContext;
use serde_json::{Value, json};
use webcyclone_core::{
    TrustLevel,
    api::{
        diagnostics::{Diagnostic, DiagnosticTag, Diagnostics as _, RelatedPlace, Severity},
        languages::Location,
        text::{Position, Range},
    },
};

use crate::{
    control_calls::{Face, api, api_with, schema_problems},
    support::{FILE, OTHER_FILE, Profile, Running},
};

fn start(cx: &TestAppContext) -> (Rc<Profile>, Running) {
    let profile = Profile::new();
    let running = profile.start(cx);
    (profile, running)
}

/// The root of the project of `running` as `app.info` lists it.
fn root(running: &Running) -> String {
    let root = running.app.paths.root();
    std::path::absolute(root).unwrap().display().to_string()
}

/// The parameters with the project of `running`.
fn of(running: &Running, mut params: Value) -> Value {
    params["project"] = json!(root(running));
    params
}

/// The UTF-16 position of a byte offset of `text`, as the contract of plugins counts it.
fn utf16(text: &str, offset: usize) -> Value {
    let before = &text[..offset];
    let line = before.matches('\n').count();
    let start = before.rfind('\n').map_or(0, |at| at + 1);
    let character = before[start..].encode_utf16().count();
    json!({"line": line, "character": character})
}

/// AG-2, AG-1: with nothing open the list is empty; then the open document with its version, language, the changes
/// that are not saved and the selection — in lines and UTF-16 code units, with characters of two units and of other
/// scripts — and its text as the editor has it, of the same version, by each face.
#[gpui_kit::test]
fn ag2_ag1_the_open_documents_their_selection_and_their_texts_by_each_face(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let text = "const 👋 = 'мир';\n𝄞 and x\n";
    std::fs::write(profile.project().join(FILE), text).unwrap();
    let running = profile.start(cx);
    let api = api(&profile, &running);
    assert_eq!(
        api.faces("documents.list", json!({})),
        Ok(json!({"documents": []})),
        "nothing is open"
    );
    running.open_file(FILE);
    let saved = api.faces("documents.list", json!({})).unwrap();
    let version = saved["documents"][0]["version"].clone();
    assert_eq!(
        saved["documents"],
        json!([{"path": FILE, "language": "typescript", "version": version, "modified": false}])
    );
    // From after the hand up to after the clef: units of two on both lines, letters of Cyrillic between.
    let (start, end) = (text.find(" = ").unwrap(), text.find(" and").unwrap());
    running.select(start..end);
    let listed = api.faces("documents.list", json!({})).unwrap();
    let active = &listed["active"];
    assert_eq!(active["path"], json!(FILE), "{listed}");
    assert_eq!(active["version"], version, "{listed}");
    assert_eq!(
        active["selection"],
        json!({"start": utf16(text, start), "end": utf16(text, end)})
    );
    assert_eq!(
        active["selection"]["start"],
        json!({"line": 0, "character": 8})
    );
    assert_eq!(
        active["selection"]["end"],
        json!({"line": 1, "character": 2})
    );
    assert_eq!(active["caret"], active["selection"]["end"]);
    let read = api.faces("documents.text", json!({"path": FILE})).unwrap();
    assert_eq!(
        read,
        json!({"path": FILE, "version": version, "modified": false, "text": text})
    );
    // What is not saved, as the editor has it, with its new version.
    running.input_at_once("Ω");
    let changed = api.faces("documents.list", json!({})).unwrap();
    let document = &changed["documents"][0];
    assert_eq!(document["modified"], json!(true), "{changed}");
    assert_ne!(document["version"], version, "a new version");
    let read = api.faces("documents.text", json!({"path": FILE})).unwrap();
    assert_eq!(read["version"], document["version"]);
    assert_eq!(read["modified"], json!(true));
    let shown = running.documents();
    assert_eq!(read["text"], json!(shown[0].1), "the text of the editor");
    assert!(read["text"].as_str().unwrap().contains("Ω"));
    assert_eq!(changed["active"]["version"], document["version"]);
}

/// AG-6, SEC-1: `documents.text` refuses, with what to do, a document that is not open, a path out of the project,
/// a file outside of the root open in the window — not named by `documents.list` — and a link of the project that
/// leads out of it; an absolute path of a document of the project is that document. Each refusal is the same by each
/// face.
#[gpui_kit::test]
fn ag6_sec1_documents_text_refuses_what_is_not_an_open_document_of_the_project(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let outside = tempfile::tempdir().unwrap();
    let secret = outside.path().join("secret.ts");
    std::fs::write(&secret, "export const secret = 'outside';\n").unwrap();
    std::os::unix::fs::symlink(&secret, profile.project().join("src/link.ts")).unwrap();
    // A file outside of the project open in its window by its absolute path, as a file of another project.
    let elsewhere = outside.path().join("elsewhere.ts");
    std::fs::write(&elsewhere, "export const elsewhere = 'outside';\n").unwrap();
    let running = profile.start(cx);
    let api = api(&profile, &running);
    running.open_file(FILE);
    running.open_file("src/link.ts");
    running.open_file(elsewhere.to_str().unwrap());
    let listed = api.faces("documents.list", json!({})).unwrap();
    let paths: Vec<&str> = listed["documents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|document| document["path"].as_str().unwrap())
        .collect();
    // By path; the link is a name of the project; the file outside of it is not named.
    assert_eq!(paths, ["src/link.ts", FILE], "{listed}");
    let open = running.documents();
    assert!(
        open.iter().any(|(name, ..)| Path::new(name).is_absolute()),
        "the file outside of the project is open in the window: {open:?}"
    );
    assert!(
        listed.get("active").is_none(),
        "the editor in front shows the file outside: {listed}"
    );
    let absolute = profile.project().join(FILE);
    let read = api.faces("documents.text", json!({"path": absolute}));
    assert_eq!(read.unwrap()["path"], json!(FILE));
    for (path, code, said) in [
        (
            OTHER_FILE.to_owned(),
            "documents.not-open",
            "documents.list",
        ),
        (
            "../outside.ts".to_owned(),
            "project.outside-root",
            "inside the project",
        ),
        (
            elsewhere.display().to_string(),
            "project.outside-root",
            "outside of the root",
        ),
        (
            secret.display().to_string(),
            "project.outside-root",
            "outside of the root",
        ),
        (
            "src/link.ts".to_owned(),
            "project.outside-root",
            "real path",
        ),
        ("src/\u{0}.ts".to_owned(), "project.invalid-path", "names"),
    ] {
        let refused = api
            .faces("documents.text", json!({"path": path}))
            .expect_err(&path);
        assert_eq!(refused.code, code, "{path:?}: {refused:?}");
        assert!(
            !refused.place.is_empty() && !refused.fix.is_empty(),
            "{refused:?}"
        );
        let words = format!("{} {} {}", refused.message, refused.expected, refused.fix);
        assert!(words.contains(said), "{path:?}: {refused:?}");
    }
    let all = format!("{listed}");
    assert!(
        !all.contains("outside'"),
        "no text of the file outside: {all}"
    );
}

/// AR-4, AG-6: a text over the limit of the answer is refused with its size and what to do instead — read the saved
/// file from the disk — by each face; a large text under it is given whole.
#[gpui_kit::test]
fn ar4_ag6_a_text_over_the_limit_is_refused_with_its_size(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let line = "0123456789abcdefghijklmnopqrstuvwxyz0123456789abcdefghijklmnopqrstu\n";
    let big = line.repeat(17 * 1024 * 1024 / line.len() + 1);
    std::fs::write(profile.project().join("src/big.txt"), &big).unwrap();
    let large = line.repeat(4 * 1024 * 1024 / line.len());
    std::fs::write(profile.project().join("src/large.txt"), &large).unwrap();
    let running = profile.start(cx);
    let api = api(&profile, &running);
    running.open_file("src/big.txt");
    running.open_file("src/large.txt");
    let refused = api
        .faces("documents.text", json!({"path": "src/big.txt"}))
        .unwrap_err();
    assert_eq!(refused.code, "control.answer-too-large", "{refused:?}");
    let bytes = big.len() + big.matches('\n').count() + 2;
    assert!(refused.message.contains("bytes"), "{refused:?}");
    let said: usize = refused
        .message
        .split_whitespace()
        .find_map(|word| word.parse().ok())
        .unwrap();
    assert!(said >= bytes, "{said} < {bytes}: {refused:?}");
    assert!(refused.fix.contains("disk"), "{refused:?}");
    let read = api
        .call("documents.text", json!({"path": "src/large.txt"}))
        .unwrap();
    assert_eq!(read["text"].as_str().map(str::len), Some(large.len()));
}

/// AG-2, REL-1: a document closed while `documents.text` copies its text answers with the text of the moment of the
/// call; a project closed before the main thread took the call answers `project.closed` — an answer, not silence.
#[gpui_kit::test]
fn ag2_rel1_a_document_or_a_project_closed_during_a_call_gives_an_answer(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    let other = profile.of_the_same_user();
    let second = other.open_in(&running);
    let api = api(&profile, &running);
    running.open_file(FILE);
    let text = running.documents()[0].1.clone();
    let closed = api.by_then(
        Face::Socket,
        "documents.text",
        of(&running, json!({"path": FILE})),
        || {
            let path = vec![webcyclone_core::api::commands::Argument::new("path", FILE)];
            running.execute(webcyclone_editor::CLOSE_TAB, path);
        },
    );
    assert_eq!(closed.unwrap()["text"], json!(text));
    let listed = api.call("documents.list", of(&running, json!({}))).unwrap();
    assert_eq!(listed["documents"], json!([]), "closed by now");
    let gone = api.by_before(
        Face::Socket,
        "documents.list",
        of(&second, json!({})),
        || second.execute("app.close-project", Vec::new()),
    );
    assert_eq!(gone.unwrap_err().code, "project.closed");
}

/// REL-1, AG-6: a handler of a method that reads, called for a project that is not open any more — the server took the
/// call, the project closed before its job ran — refuses with `project.closed` itself, and reads no other project.
#[gpui_kit::test]
fn rel1_ag6_a_handler_refuses_a_project_that_closed_itself(cx: &mut TestAppContext) {
    use std::{future::Future as _, task::Poll};
    use webcyclone_control_api::{Agent, Call, Face, Run};

    let (_profile, running) = start(cx);
    running.open_file(FILE);
    let handlers = webcyclone_app::control::handlers();
    for (method, params) in [
        ("documents.list", json!({})),
        ("documents.text", json!({"path": FILE})),
        ("diagnostics.list", json!({})),
        ("plugins.list", json!({})),
        ("plugins.log", json!({"plugin": "editor"})),
    ] {
        let handler = handlers.get(method).expect("a handler");
        let input = (handler.read)(params).unwrap();
        let gone = Some(std::path::PathBuf::from("/a/project/that/closed"));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let (call, _cancel) = Call::new(Agent::new("test").unwrap(), Face::Socket, gone, deadline);
        let answer = running.cx.borrow().update(|cx| match &handler.run {
            Run::Main(run) => run(cx, &call, input).map(|_| ()),
            Run::Long(run) => {
                let mut pending = run(cx, call.clone(), input);
                let mut context = std::task::Context::from_waker(std::task::Waker::noop());
                match std::pin::Pin::new(&mut pending).poll(&mut context) {
                    Poll::Ready(answer) => answer.map(|_| ()),
                    Poll::Pending => Ok(()),
                }
            }
            _ => panic!("{method} runs on the main thread"),
        });
        let Err(refused) = answer else {
            panic!("{method} answered for a project that is not open: it read another one")
        };
        assert_eq!(refused.code, "project.closed", "{method}: {refused:?}");
    }
}

/// The provider of diagnostics of the tests: a built-in plugin with a language provider for TypeScript that answers
/// nothing.
fn provide_diagnostics(running: &Running) {
    use webcyclone_core::testing::{handlers, language_provider, plugin};

    let mut plugin = plugin("lint", vec![language_provider("lint.typescript").into()]);
    plugin.handlers = handlers(|_| async { Ok(()) });
    running
        .app
        .registry
        .register(plugin, TrustLevel::BuiltIn)
        .unwrap();
    running.settle();
}

fn diagnostic(line: u32, severity: Severity, message: &str) -> Diagnostic {
    Diagnostic {
        range: Range::new(Position::new(line, 2), Position::new(line, 7)),
        severity,
        message: message.into(),
        code: None,
        source: None,
        tags: Vec::new(),
        related: Vec::new(),
    }
}

fn publish(running: &Running, path: &str, version: Option<u32>, diagnostics: Vec<Diagnostic>) {
    let store = &running.app.services.diagnostics;
    store
        .publish("lint.typescript".into(), path.into(), version, diagnostics)
        .unwrap();
}

fn count(answer: &Value) -> usize {
    let files = answer["files"].as_array().unwrap().iter();
    files
        .map(|file| file["diagnostics"].as_array().unwrap().len())
        .sum()
}

/// AG-2, AG-6, SEC-1: the diagnostics of the files of the project by file and provider, with every field the provider
/// gave, filtered by severity and path and cut at `limit` with `truncated`; nothing about a file outside of the
/// project or behind a link that leads out of it; the parameters that do not fit are refused, by each face.
#[gpui_kit::test]
fn ag2_ag6_sec1_the_diagnostics_of_the_files_of_the_project(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let outside = tempfile::tempdir().unwrap();
    let secret = outside.path().join("secret.ts");
    std::fs::write(&secret, "x").unwrap();
    std::os::unix::fs::symlink(&secret, profile.project().join("src/link.ts")).unwrap();
    let running = profile.start(cx);
    let api = api(&profile, &running);
    assert_eq!(
        api.faces("diagnostics.list", json!({})),
        Ok(json!({"files": [], "truncated": false})),
        "nothing published"
    );
    provide_diagnostics(&running);
    let full = Diagnostic {
        code: Some("2304".into()),
        source: Some("ts".into()),
        tags: vec![DiagnosticTag::Unnecessary],
        related: vec![RelatedPlace {
            location: Location {
                path: OTHER_FILE.into(),
                range: Range::new(Position::new(0, 4), Position::new(0, 5)),
            },
            message: "declared here".into(),
        }],
        ..diagnostic(0, Severity::Error, "Cannot find name 'a'.")
    };
    publish(
        &running,
        FILE,
        Some(7),
        vec![
            full,
            diagnostic(1, Severity::Warning, "unused"),
            diagnostic(2, Severity::Hint, "could be const"),
        ],
    );
    publish(
        &running,
        OTHER_FILE,
        None,
        vec![diagnostic(0, Severity::Information, "note")],
    );
    publish(
        &running,
        secret.to_str().unwrap(),
        None,
        vec![diagnostic(0, Severity::Error, "the secret")],
    );
    publish(
        &running,
        "src/link.ts",
        None,
        vec![diagnostic(0, Severity::Error, "the secret too")],
    );
    let all = api.faces("diagnostics.list", json!({})).unwrap();
    assert_eq!(all["truncated"], json!(false));
    let files: Vec<&str> = all["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["path"].as_str().unwrap())
        .collect();
    assert_eq!(files, [FILE, OTHER_FILE], "{all}");
    assert!(!all.to_string().contains("secret"), "{all}");
    assert_eq!(
        all["files"][0],
        json!({"path": FILE, "provider": "lint.typescript", "version": 7, "diagnostics": [
            {"range": {"start": {"line": 0, "character": 2}, "end": {"line": 0, "character": 7}},
             "severity": "error", "message": "Cannot find name 'a'.", "code": "2304", "source": "ts",
             "tags": ["unnecessary"], "related": [{"path": OTHER_FILE,
             "range": {"start": {"line": 0, "character": 4}, "end": {"line": 0, "character": 5}},
             "message": "declared here"}]},
            {"range": {"start": {"line": 1, "character": 2}, "end": {"line": 1, "character": 7}},
             "severity": "warning", "message": "unused"},
            {"range": {"start": {"line": 2, "character": 2}, "end": {"line": 2, "character": 7}},
             "severity": "hint", "message": "could be const"}]})
    );
    assert!(
        all["files"][1].get("version").is_none(),
        "about the file on the disk"
    );
    for (params, given, truncated) in [
        (json!({"severity": "warning"}), 2, false),
        (json!({"severity": "error"}), 1, false),
        (json!({"limit": 2}), 2, true),
        (json!({"limit": 4}), 4, false),
        (json!({"path": FILE, "severity": "information"}), 2, false),
        (
            json!({"path": profile.project().join(OTHER_FILE)}),
            1,
            false,
        ),
        (json!({"path": "src/notes.txt"}), 0, false),
    ] {
        let answer = api.faces("diagnostics.list", params.clone()).unwrap();
        assert_eq!(count(&answer), given, "{params}: {answer}");
        assert_eq!(answer["truncated"], json!(truncated), "{params}: {answer}");
    }
    for (params, code) in [
        (json!({"limit": 0}), "control.invalid-params"),
        (json!({"limit": 10001}), "control.invalid-params"),
        (json!({"severity": "fatal"}), "control.invalid-params"),
        (json!({"path": "../x.ts"}), "project.outside-root"),
        (json!({"path": secret}), "project.outside-root"),
    ] {
        let refused = api.faces("diagnostics.list", params.clone()).unwrap_err();
        assert_eq!(refused.code, code, "{params}: {refused:?}");
    }
}

/// AR-4, AG-2: tens of thousands of diagnostics are given up to `limit`, and messages too long for one answer are cut
/// at the size of the answer: `truncated` says so, the answer is within its limit.
#[gpui_kit::test]
fn ar4_ag2_many_diagnostics_are_cut_at_the_limit_and_at_the_size_of_the_answer(
    cx: &mut TestAppContext,
) {
    let (profile, running) = start(cx);
    let api = api(&profile, &running);
    provide_diagnostics(&running);
    for file in 0..3 {
        let many = (0..10_000)
            .map(|line| diagnostic(line, Severity::Warning, "w"))
            .collect();
        publish(&running, &format!("src/many{file}.ts"), None, many);
    }
    let answer = api
        .call("diagnostics.list", json!({"limit": 10000}))
        .unwrap();
    assert_eq!(count(&answer), 10_000);
    assert_eq!(answer["truncated"], json!(true));
    let long = "m".repeat(8 * 1024);
    let wordy = (0..3000)
        .map(|line| diagnostic(line, Severity::Error, &long))
        .collect();
    publish(&running, "src/wordy.ts", None, wordy);
    let answer = api
        .call(
            "diagnostics.list",
            json!({"path": "src/wordy.ts", "limit": 10000}),
        )
        .unwrap();
    assert_eq!(answer["truncated"], json!(true), "24 MiB of messages");
    let given = count(&answer);
    assert!(given > 1000 && given < 3000, "{given}");
    assert!(answer.to_string().len() <= 16 * 1024 * 1024);
}

/// AG-2, AG-6: the plugins of the project as the window Plugins shows them — the built-in ones first, then a global
/// third-party one with its folder — and the console of a plugin: empty for a built-in one, refused for an unknown one
/// and for a `count` out of its range, by each face.
#[gpui_kit::test]
fn ag2_ag6_the_plugins_of_the_project_and_their_consoles(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let folder = profile.plugins().join("acme.quiet");
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::write(
        folder.join("plugin.toml"),
        "id = \"acme.quiet\"\nname-key = \"name\"\nversion = \"0.3.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(folder.join("strings")).unwrap();
    std::fs::write(folder.join("strings/en.toml"), "name = \"Quiet\"\n").unwrap();
    std::fs::write(folder.join("src/main.ts"), "export default {};\n").unwrap();
    // A plugin whose manifest does not read: `failed` with the error and its place.
    let broken = profile.plugins().join("acme.broken");
    std::fs::create_dir_all(&broken).unwrap();
    std::fs::write(
        broken.join("plugin.toml"),
        "id = \"acme.broken\"\nversion = [\n",
    )
    .unwrap();
    let running = profile.start(cx);
    let api = api(&profile, &running);
    let listed = api.faces("plugins.list", json!({})).unwrap();
    let plugins = listed["plugins"].as_array().unwrap();
    let origins: Vec<&str> = plugins
        .iter()
        .map(|plugin| plugin["origin"].as_str().unwrap())
        .collect();
    assert!(
        origins.len() > 2 && origins[0] == "built-in",
        "the built-in plugins first: {listed}"
    );
    let first_global = origins.iter().position(|origin| *origin != "built-in");
    assert_eq!(
        first_global,
        Some(origins.len() - 2),
        "the built-in ones first: {listed}"
    );
    let built_in: Vec<&str> = plugins[..origins.len() - 2]
        .iter()
        .map(|plugin| plugin["id"].as_str().unwrap())
        .collect();
    let mut sorted = built_in.clone();
    sorted.sort_unstable();
    assert_eq!(built_in, sorted, "by id");
    for plugin in &plugins[..origins.len() - 2] {
        assert_eq!(plugin["state"], json!("running"), "{plugin}");
        assert!(plugin.get("folder").is_none(), "{plugin}");
    }
    let broken = &plugins[origins.len() - 2];
    assert_eq!(broken["id"], json!("acme.broken"), "then by id: {listed}");
    assert_eq!(broken["state"], json!("failed"), "{broken}");
    let error = &broken["error"];
    for field in ["code", "place", "message", "expected", "fix"] {
        assert!(
            error[field].as_str().is_some_and(|text| !text.is_empty()),
            "{field}: {broken}"
        );
    }
    let quiet = plugins.last().unwrap();
    assert_eq!(quiet["id"], json!("acme.quiet"));
    assert_eq!(quiet["name"], json!("Quiet"));
    assert_eq!(quiet["version"], json!("0.3.0"));
    assert_eq!(quiet["origin"], json!("global"));
    assert_eq!(quiet["folder"], json!(folder.display().to_string()));
    assert_eq!(quiet["permissions"], json!([]));
    let id = built_in[0];
    assert_eq!(
        api.faces("plugins.log", json!({"plugin": id})),
        Ok(json!({"plugin": id, "lines": []}))
    );
    assert_eq!(
        api.faces(
            "plugins.log",
            json!({"plugin": "acme.quiet", "count": 1000})
        ),
        Ok(json!({"plugin": "acme.quiet", "lines": []})),
        "its code is not loaded"
    );
    for (params, code) in [
        (json!({"plugin": "acme.nope"}), "plugin.not-found"),
        (json!({"plugin": id, "count": 0}), "control.invalid-params"),
        (
            json!({"plugin": id, "count": 1001}),
            "control.invalid-params",
        ),
        (json!({}), "control.invalid-params"),
    ] {
        let refused = api.faces("plugins.log", params.clone()).unwrap_err();
        assert_eq!(refused.code, code, "{params}: {refused:?}");
    }
}

/// AG-12, AG-17 (stage 6, docs/decisions/0125): `plugins.list` says what became of the version in Rust of each plugin
/// as the host read it from its folder — `project` with `rust/`, `none` without it and for a built-in plugin — and
/// the time of the code of a third-party plugin; a built-in plugin has none apart from the application's. One answer
/// by each face.
#[gpui_kit::test]
fn ag12_ag17_the_list_of_plugins_says_the_port_from_the_folder_and_the_time_of_the_code(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    for id in ["acme.ported", "acme.plain"] {
        let folder = profile.plugins().join(id);
        std::fs::create_dir_all(folder.join("src")).unwrap();
        std::fs::create_dir_all(folder.join("strings")).unwrap();
        std::fs::write(
            folder.join("plugin.toml"),
            format!(
                "id = \"{id}\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n\
                 implementation = \"ts\"\n"
            ),
        )
        .unwrap();
        std::fs::write(folder.join("strings/en.toml"), "name = \"Plain\"\n").unwrap();
        std::fs::write(folder.join("src/main.ts"), "export default {};\n").unwrap();
    }
    let sources = profile.plugins().join("acme.ported/rust/src");
    std::fs::create_dir_all(&sources).unwrap();
    std::fs::write(sources.join("lib.rs"), "// the port\n").unwrap();
    let running = profile.start(cx);
    let api = api(&profile, &running);
    let listed = api.faces("plugins.list", json!({})).unwrap();
    let plugins = listed["plugins"].as_array().unwrap();
    let of = |id: &str| {
        plugins
            .iter()
            .find(|plugin| plugin["id"] == json!(id))
            .unwrap_or_else(|| panic!("{id}: {listed}"))
    };
    assert_eq!(of("acme.ported")["port"], json!({"state": "project"}));
    assert_eq!(of("acme.plain")["port"], json!({"state": "none"}));
    for id in ["acme.ported", "acme.plain"] {
        assert!(
            of(id)["account"]["code_microseconds"].is_u64(),
            "{id}: {listed}"
        );
        // The measure of the threshold of a suggested port, not more than the time of its code (docs/decisions/0129).
        let busiest = of(id)["account"]["busiest_code_microseconds"].as_u64();
        let code = of(id)["account"]["code_microseconds"].as_u64();
        assert!(busiest.is_some() && busiest <= code, "{id}: {listed}");
    }
    let built_in: Vec<&Value> = plugins
        .iter()
        .filter(|plugin| plugin["origin"] == json!("built-in"))
        .collect();
    assert!(!built_in.is_empty());
    for plugin in built_in {
        assert_eq!(plugin["port"], json!({"state": "none"}), "{plugin}");
        assert!(
            plugin["account"].get("code_microseconds").is_none()
                && plugin["account"].get("busiest_code_microseconds").is_none(),
            "{plugin}"
        );
    }
}

/// AG-2, SEC-1: a project the person does not trust is read as they see it: its documents as the editor has them,
/// its plugin `untrusted-project` — nothing of it runs — with an empty console.
#[gpui_kit::test]
fn ag2_sec1_an_untrusted_project_is_read_as_the_person_sees_it(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let folder = profile.project().join(".webcyclone/plugins/acme.local");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("plugin.toml"),
        "id = \"acme.local\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n",
    )
    .unwrap();
    let running = profile.start(cx);
    assert!(!running.app.trust.is_trusted());
    let api = api(&profile, &running);
    running.open_file(FILE);
    let listed = api.faces("documents.list", json!({})).unwrap();
    assert_eq!(listed["documents"][0]["path"], json!(FILE));
    let read = api.faces("documents.text", json!({"path": FILE})).unwrap();
    assert_eq!(read["text"], json!("let a;\n"));
    let plugins = api.faces("plugins.list", json!({})).unwrap();
    let local = plugins["plugins"]
        .as_array()
        .unwrap()
        .iter()
        .find(|plugin| plugin["id"] == "acme.local")
        .cloned();
    let local = local.unwrap_or_else(|| panic!("{plugins}"));
    assert_eq!(local["origin"], json!("project"));
    assert_eq!(local["state"], json!("untrusted-project"));
    assert_eq!(
        api.faces("plugins.log", json!({"plugin": "acme.local"})),
        Ok(json!({"plugin": "acme.local", "lines": []}))
    );
}

/// AG-5, AG-2: with `--safe-mode` every method that reads answers; a global plugin is in the state `safe-mode`.
#[gpui_kit::test]
fn ag5_ag2_reading_works_in_safe_mode(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let folder = profile.plugins().join("acme.quiet");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("plugin.toml"),
        "id = \"acme.quiet\"\nname-key = \"name\"\nversion = \"0.3.0\"\napi-version = \"0.4.0\"\n",
    )
    .unwrap();
    let mut startup = profile.startup();
    startup.plugins.safe_mode = true;
    let running = profile.start_with(startup, cx);
    let api = api_with(&profile, &running, |startup| startup.safe_mode = true);
    assert_eq!(
        api.call("app.info", json!({})).unwrap()["safe_mode"],
        json!(true)
    );
    running.open_file(FILE);
    for (method, params) in [
        ("documents.list", json!({})),
        ("documents.text", json!({"path": FILE})),
        ("diagnostics.list", json!({})),
        ("plugins.list", json!({})),
        ("plugins.log", json!({"plugin": "acme.quiet"})),
        ("notifications.list", json!({})),
        ("status-bar.items", json!({})),
    ] {
        let answer = api.faces(method, params);
        assert!(answer.is_ok(), "{method}: {answer:?}");
    }
    // What a plugin shows, in a mode where no third-party plugin runs: nothing, and its window says why
    // (docs/decisions/0107).
    assert_eq!(
        api.call("status-bar.items", json!({})),
        Ok(json!({"items": []}))
    );
    let window = api.refused(
        "tool-windows.content",
        json!({"window": "acme.quiet.window"}),
    );
    assert_eq!(window.code, "plugin.not-now", "{window:?}");
    assert!(window.message.contains("--safe-mode"), "{window:?}");
    let listed = api.call("plugins.list", json!({})).unwrap();
    let quiet = listed["plugins"]
        .as_array()
        .unwrap()
        .iter()
        .find(|plugin| plugin["id"] == "acme.quiet");
    assert_eq!(
        quiet.map(|plugin| &plugin["state"]),
        Some(&json!("safe-mode")),
        "{listed}"
    );
}

/// AG-2, AG-1: two projects of one process are read each by its root and are not mixed up; without `project` the
/// call is refused as ambiguous, and a document of one is not open in the other.
#[gpui_kit::test]
fn ag2_ag1_two_projects_of_one_process_are_not_mixed_up(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    let other = profile.of_the_same_user();
    std::fs::write(other.project().join(OTHER_FILE), "let second;\n").unwrap();
    let second = other.open_in(&running);
    let api = api(&profile, &running);
    running.open_file(FILE);
    second.open_file(OTHER_FILE);
    let first = api
        .faces("documents.list", of(&running, json!({})))
        .unwrap();
    let paths = |answer: &Value| {
        answer["documents"]
            .as_array()
            .unwrap()
            .iter()
            .map(|document| document["path"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(paths(&first), [json!(FILE)]);
    let listed = api.faces("documents.list", of(&second, json!({}))).unwrap();
    assert_eq!(paths(&listed), [json!(OTHER_FILE)]);
    let read = api
        .faces("documents.text", of(&second, json!({"path": OTHER_FILE})))
        .unwrap();
    assert_eq!(read["text"], json!("let second;\n"));
    let refused = api
        .faces("documents.text", of(&running, json!({"path": OTHER_FILE})))
        .unwrap_err();
    assert_eq!(refused.code, "documents.not-open");
    let refused = api.faces("documents.list", json!({})).unwrap_err();
    assert_eq!(refused.code, "project.ambiguous");
    provide_diagnostics(&second);
    publish(
        &second,
        OTHER_FILE,
        None,
        vec![diagnostic(0, Severity::Error, "only in the second")],
    );
    assert_eq!(
        count(
            &api.call("diagnostics.list", of(&running, json!({})))
                .unwrap()
        ),
        0
    );
    assert_eq!(
        count(
            &api.call("diagnostics.list", of(&second, json!({})))
                .unwrap()
        ),
        1
    );
}

/// AG-2, AR-4: a series of reads of every method by every face changes nothing a person sees — the documents, the
/// selection and the focus, the active editor, the windows, the plugins, the notifications.
#[gpui_kit::test]
fn ag2_ar4_reading_changes_nothing_a_person_sees(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    let api = api(&profile, &running);
    running.open_file(OTHER_FILE);
    running.open_file(FILE);
    running.input_at_once("x");
    running.select(1..3);
    provide_diagnostics(&running);
    publish(
        &running,
        FILE,
        None,
        vec![diagnostic(0, Severity::Error, "e")],
    );
    let before = running.state();
    let plugins_before = running.app.plugins.statuses();
    for face in Face::ALL {
        for (method, params) in [
            ("documents.list", json!({})),
            ("documents.text", json!({"path": FILE})),
            ("documents.text", json!({"path": OTHER_FILE})),
            ("documents.text", json!({"path": "src/third.txt"})),
            ("diagnostics.list", json!({})),
            ("plugins.list", json!({})),
            ("plugins.log", json!({"plugin": "acme.nope"})),
        ] {
            let _ = api.by(face, method, params);
        }
    }
    assert_eq!(running.state(), before);
    assert_eq!(running.app.plugins.statuses(), plugins_before);
}

/// AR-4 (the lesson of docs/decisions/0066): the handlers of the methods that read start no timer, no watcher and no
/// listener: what they start ends with the answer. The text of their files says it to whoever edits them.
#[test]
fn ar4_the_methods_that_read_start_nothing_that_stays() {
    let control = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/control");
    for file in [
        "documents.rs",
        "diagnostics.rs",
        "plugins/read.rs",
        "project.rs",
        "inside.rs",
        "tool_windows.rs",
        "search.rs",
        "notifications.rs",
        "status_bar.rs",
        "shown.rs",
    ] {
        let text = std::fs::read_to_string(control.join(file)).unwrap();
        for word in [
            "subscribe(",
            "timer(",
            ".watch(",
            "observe(",
            "on_next_frame(",
            "on_release(",
            "std::thread::spawn(",
            "Builder::new(",
        ] {
            assert!(!text.contains(word), "src/control/{file} has `{word}`");
        }
    }
}

/// The engine and the converter compiled once for the tests of a run.
fn cache() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("plugin-lifecycle-cache")
}

/// A global third-party plugin in TypeScript with the command `<id>.go`, whose handler is `run`.
fn write_plugin(profile: &Profile, id: &str, permissions: &str, run: &str) {
    let folder = profile.plugins().join(id);
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::create_dir_all(folder.join("strings")).unwrap();
    let manifest = format!(
        "id = \"{id}\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\n{permissions}\n[[command]]\nid = \"{id}.go\"\ntitle-key = \"go\"\n"
    );
    std::fs::write(folder.join("plugin.toml"), manifest).unwrap();
    std::fs::write(
        folder.join("strings/en.toml"),
        "name = \"Acme\"\ngo = \"Go\"\n",
    )
    .unwrap();
    let main = format!(
        "import {{ clipboard, secrets, type Plugin }} from \"webcyclone:plugin\";\n\
         export default {{ commandHandler: {{ async run(): Promise<void> {{\n{run}\n}} }} }} satisfies Plugin;\n"
    );
    std::fs::write(folder.join("src/main.ts"), main).unwrap();
}

/// Lets the threads of the host of plugins work until `done`: the executor of the test may park meanwhile.
fn settle_until(running: &Running, what: &str, done: impl Fn() -> bool) {
    for _ in 0..4000 {
        if done() {
            return;
        }
        running.settle();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("not {what} in time: {:#?}", running.app.plugins.statuses());
}

fn registered(running: &Running, id: &str) {
    use webcyclone_plugin_host::lifecycle::PluginState;
    settle_until(running, "registered", || {
        let statuses = running.app.plugins.statuses();
        statuses
            .iter()
            .any(|status| status.id == id && status.state == PluginState::Registered)
    });
}

/// AG-1, AG-7: the real answer of every method that answers in this build fits the schema of the answer the agent
/// reads, and so does the example of its row, which names the versions the application gives — the methods of the
/// other steps too (`app.info`, `changes.*`, `recording.*`, the methods that act, `plugins.test`). A method that
/// answers and is not called here fails the test: the step that makes it adds its call.
#[gpui_kit::test]
fn ag1_ag7_every_method_answers_as_its_schema_and_its_example_say(cx: &mut TestAppContext) {
    use std::collections::BTreeMap;
    use webcyclone_control_api::table;

    let profile = Profile::new();
    std::fs::write(profile.settings(), "[editor]\nautosave = false\n").unwrap();
    write_plugin(&profile, "acme.shape", "", "console.log(\"ran\");");
    // Its port, which the gate does not turn on: its recording calls no command (step 6 of stage 6, 0131).
    std::fs::create_dir_all(profile.plugins().join("acme.shape/rust/src")).unwrap();
    std::fs::write(
        profile.plugins().join("acme.shape/rust/src/lib.rs"),
        "pub fn answer() -> u32 {\n    42\n}\n",
    )
    .unwrap();
    // A port to check (step 4 of stage 6, docs/decisions/0129).
    write_plugin(&profile, "acme.ported", "", "");
    std::fs::create_dir_all(profile.plugins().join("acme.ported/rust/src")).unwrap();
    std::fs::write(
        profile.plugins().join("acme.ported/rust/src/lib.rs"),
        "pub fn answer() -> u32 {\n    42\n}\n",
    )
    .unwrap();
    // What the person sees of a plugin (docs/decisions/0107).
    crate::visible::write_the_plugin(&profile);
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    let running = profile.start_with(startup, cx);
    let config = webcyclone_core::Paths::new(profile.settings().parent().unwrap());
    running
        .cx
        .borrow()
        .update(|cx| webcyclone_app::agent_changes::start(&config, true, cx));
    let api = api(&profile, &running).with_threads();
    // The code of a third-party plugin runs after the first frame of the window (PL-3): a freeze loads it.
    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
    registered(&running, "acme.shape");
    running.open_file(FILE);
    running.select(0..3);
    provide_diagnostics(&running);
    publish(
        &running,
        FILE,
        Some(1),
        vec![diagnostic(0, Severity::Error, "e")],
    );
    // The repository is made first; then a change of the settings for the agent to commit and roll back.
    api.call("changes.list", json!({})).expect("the history");
    std::fs::write(profile.settings(), "[editor]\nautosave = true\n").unwrap();
    let mut answers: BTreeMap<&str, Value> = BTreeMap::new();
    let mut call = |method: &'static str, params: Value| -> Value {
        let answer = api
            .call(method, params.clone())
            .unwrap_or_else(|error| panic!("{method} {params}: {error:?}"));
        answers.insert(method, answer.clone());
        answer
    };
    call("app.info", json!({}));
    call("documents.list", json!({}));
    call("documents.text", json!({"path": FILE}));
    call("diagnostics.list", json!({}));
    call("plugins.list", json!({}));
    call("plugins.log", json!({"plugin": "acme.shape"}));
    let committed = call(
        "changes.commit",
        json!({"paths": ["settings.toml"], "message": "autosave"}),
    );
    call("changes.list", json!({"limit": 5}));
    call("changes.rollback", json!({"change": committed["change"]}));
    call(
        "recording.start",
        json!({"plugin": "acme.shape", "name": "shape"}),
    );
    call("recording.list", json!({"plugin": "acme.shape"}));
    call("recording.stop", json!({"plugin": "acme.shape"}));
    // The tests of the plugin: the recording just kept, replayed (step 8 of stage 5, docs/decisions/0098).
    call("plugins.test", json!({"plugin": "acme.shape"}));
    // The contract of the plugins (step 9 of stage 5, docs/decisions/0099).
    call("contract.list", json!({}));
    call("contract.get", json!({"name": "tool-window"}));
    // The documentation for agents in the binary (step 9 of stage 5, docs/decisions/0100).
    call("docs.list", json!({}));
    call("docs.get", json!({"path": "README.md"}));
    // The methods that act (step 5 of stage 5, docs/decisions/0097).
    call("commands.list", json!({}));
    call(
        "commands.execute",
        json!({"command": "ui.select-theme", "arguments": {"theme": "themes.dark"}}),
    );
    call("settings.list", json!({"prefix": "editor."}));
    call(
        "settings.set",
        json!({"key": "editor.complete-while-typing", "value": false}),
    );
    call(
        "settings.reset",
        json!({"key": "editor.complete-while-typing"}),
    );
    call(
        "keymap.bind",
        json!({"command": "editor.duplicate-line", "keys": "ctrl-alt-shift-d"}),
    );
    call(
        "keymap.unbind",
        json!({"command": "editor.duplicate-line", "keys": "ctrl-alt-shift-d"}),
    );
    call("plugins.create", json!({"id": "acme.made"}));
    call("plugins.reload", json!({"plugin": "acme.shape"}));
    call("plugins.freeze", json!({"plugin": "acme.shape"}));
    call("plugins.port", json!({"plugin": "acme.shape"}));
    // The gate of its port and the port in detail (step 6 of stage 6, docs/decisions/0131): not turned on, the handler of
    // its command is called by no recording.
    let gate = call("plugins.port-activate", json!({"plugin": "acme.shape"}));
    assert_eq!(gate["refused"]["code"], "port.uncovered-handlers", "{gate}");
    call("plugins.port-info", json!({"plugin": "acme.shape"}));
    call("plugins.unfreeze", json!({"plugin": "acme.shape"}));
    // The check of a port needs a real toolchain of Rust (docs/decisions/0129): where the application installs its own,
    // a link to the one of the tests; without it, it is skipped.
    let mut skipped = Vec::new();
    match std::env::var_os("WEBCYCLONE_TEST_RUST_TOOLCHAIN") {
        Some(toolchain) => {
            let root = running.app.rust_toolchain.root().unwrap();
            std::fs::create_dir_all(root.parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(toolchain, &root).unwrap();
            call("plugins.port-check", json!({"plugin": "acme.ported"}));
        }
        None => {
            eprintln!(
                "SKIPPED plugins.port-check: WEBCYCLONE_TEST_RUST_TOOLCHAIN names no toolchain of Rust"
            );
            skipped.push("plugins.port-check");
        }
    }
    // What the person sees of the plugins (docs/decisions/0107).
    for (method, answer) in crate::visible::reads(&api, &running) {
        answers.insert(method, answer);
    }
    // What a person does in a tool window, told by the agent: the table `reads` opened (review B of stage 6).
    answers.insert(
        "tool-windows.event",
        api.call(
            "tool-windows.event",
            json!({"window": crate::visible::TABLE, "event": "selected", "element": "src/cart.ts"}),
        )
        .unwrap(),
    );
    let mut problems = Vec::new();
    for method in table::answering().filter(|method| !skipped.contains(&method.name)) {
        let Some(answer) = answers.get(method.name) else {
            problems.push(format!("{}: answers and is not called here", method.name));
            continue;
        };
        let schema = method.output_schema();
        for problem in schema_problems(&schema, answer) {
            problems.push(format!("{}: the answer {answer}: {problem}", method.name));
        }
        let example: Value = serde_json::from_str(&method.example.answer()).unwrap();
        for problem in schema_problems(&schema, &example) {
            problems.push(format!("{}: the example: {problem}", method.name));
        }
        for key in ["api_version", "contract_version"] {
            if example.get(key).is_some() && example.get(key) != answer.get(key) {
                problems.push(format!(
                    "{}: the example names {key} {}, the application {}",
                    method.name, example[key], answer[key]
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

/// SEC-1, AG-5, AG-2: a plugin reads its secret and the clipboard and writes only their lengths into its console: the
/// console has the lengths, and no answer of a method that reads — by any face — has the secret or the clipboard.
#[gpui_kit::test]
fn sec1_ag5_no_answer_has_a_secret_or_the_clipboard(cx: &mut TestAppContext) {
    const SECRET: &str = "s3cr3t-of-the-plugin";
    const CLIPBOARD: &str = "copied-by-the-person";
    let profile = Profile::new();
    let run = format!(
        "await secrets.set(\"token\", \"{SECRET}\");\n\
         const secret = (await secrets.get(\"token\")) ?? \"\";\n\
         const copied = (await clipboard.readText()) ?? \"\";\n\
         console.log(`secret of ${{secret.length}} characters, clipboard of ${{copied.length}}`);"
    );
    write_plugin(
        &profile,
        "acme.keeper",
        "\n[permissions]\nsecrets = true\nclipboard = [\"read\"]\n",
        &run,
    );
    // A plugin whose window, search source, status item and notification would show the secret and the clipboard, if
    // the code a read of the agent makes run got them; the person's command shows only their lengths
    // (docs/decisions/0107).
    crate::visible::write(
        &profile,
        "acme.shower",
        SHOWER,
        "name = \"Shower\"\n[status]\nsaid = \"%{what}\"\n[notes]\nsaid = \"%{what}\"\n",
        &shower_main(SECRET),
    );
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    startup.plugins.decision = Some(std::sync::Arc::new(
        webcyclone_plugin_host::lifecycle::GrantAsked,
    ));
    startup.secrets = webcyclone_core::testing::secrets_in_memory();
    let running = profile.start_with(startup, cx);
    let api = api(&profile, &running).with_threads();
    registered(&running, "acme.keeper");
    running.update(|window, cx| {
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(CLIPBOARD.into()));
        window.simulate_next_frame(cx);
    });
    running.settle();
    running.execute("acme.keeper.go", Vec::new());
    let said = format!(
        "secret of {} characters, clipboard of {}",
        SECRET.len(),
        CLIPBOARD.len()
    );
    settle_until(&running, "logged", || {
        let console = running
            .app
            .plugins
            .console("acme.keeper", 10)
            .unwrap_or_default();
        console.iter().any(|line| line.text == said)
    });
    running.open_file(FILE);
    let log = api
        .faces("plugins.log", json!({"plugin": "acme.keeper"}))
        .unwrap();
    assert_eq!(log["lines"], json!([{"level": "info", "text": said}]));
    // The person shows the window and runs the command of the shower: its secret is set, the status and the
    // notification say only lengths.
    running.execute("acme.shower.go", Vec::new());
    settle_until(&running, "the window of the shower open", || {
        let cx = running.cx.borrow();
        cx.read(|cx| {
            let main_window = running.app.main_window.read(cx);
            main_window.is_tool_window_open("acme.shower.table", cx) == Some(true)
        })
    });
    settle_until(&running, "the status of the shower", || {
        let items = running.app.services.status_items.items("en");
        items.iter().any(|item| item.id == "acme.shower.state")
    });
    for (method, params) in [
        ("documents.list", json!({})),
        ("documents.text", json!({"path": FILE})),
        ("diagnostics.list", json!({})),
        ("plugins.list", json!({})),
        (
            "plugins.log",
            json!({"plugin": "acme.keeper", "count": 1000}),
        ),
        (
            "plugins.log",
            json!({"plugin": "acme.shower", "count": 1000}),
        ),
        (
            "tool-windows.content",
            json!({"window": "acme.shower.table"}),
        ),
        (
            "search.results",
            json!({"source": "acme.shower.find", "text": "s"}),
        ),
        ("notifications.list", json!({"count": 200})),
        ("status-bar.items", json!({})),
    ] {
        let answer = api.faces(method, params.clone()).unwrap().to_string();
        assert!(!answer.contains(SECRET), "{method}: {answer}");
        assert!(!answer.contains(CLIPBOARD), "{method}: {answer}");
        if method == "tool-windows.content" || method == "search.results" {
            assert!(
                answer.contains("control.clipboard"),
                "{method} {params}: {answer}"
            );
            assert!(
                answer.contains("control.person-only"),
                "{method} {params}: {answer}"
            );
        }
    }
}

/// A plugin that would show its secret and the clipboard in what the person sees.
const SHOWER: &str = r#"id = "acme.shower"
name-key = "name"
version = "1.0.0"
api-version = "0.4.0"
implementation = "ts"

[permissions]
secrets = true
clipboard = ["read"]

[[command]]
id = "acme.shower.go"
title-key = "name"

[[tool-window]]
id = "acme.shower.table"
title-key = "name"
location = "right"
toggle-command = "acme.shower.go"
content = { table = { columns = [{ id = "what", title-key = "name", kind = "text" }] } }
open-at-start = false

[[search-source]]
id = "acme.shower.find"
kind = "actions"

[[status-item]]
id = "acme.shower.state"
side = "left"
order = 1

[[notification]]
id = "acme.shower.note"
severity = "information"
text-key = "notes.said"
actions = []
"#;

fn shower_main(secret: &str) -> String {
    format!(
        r#"import {{ clipboard, notifications, search, secrets, statusBar, toolWindows, type Plugin }} from "webcyclone:plugin";
async function said(): Promise<string> {{
  let what = "";
  try {{ what += `secret ${{await secrets.get("token")}}`; }} catch (error) {{ what += (error as {{ code: string }}).code; }}
  try {{ what += ` clipboard ${{await clipboard.readText()}}`; }} catch (error) {{ what += " " + (error as {{ code: string }}).code; }}
  return what;
}}
export default {{
  commandHandler: {{
    async run(): Promise<void> {{
      await secrets.set("token", "{secret}");
      const secret = (await secrets.get("token")) ?? "";
      const copied = (await clipboard.readText()) ?? "";
      const lengths = `${{secret.length}} and ${{copied.length}}`;
      statusBar.update("acme.shower.state", {{ text: {{ key: "status.said", arguments: [{{ name: "what", value: lengths }}] }}, level: "normal" }});
      notifications.show("acme.shower.note", [{{ name: "what", value: lengths }}]);
      toolWindows.show("acme.shower.table", false);
    }},
  }},
  toolWindowHandler: {{
    async tableRows(window, sort, first) {{
      return {{ total: 1, first, rows: [{{ id: "one", cells: [{{ tag: "label", val: {{ tag: "data", val: await said() }} }}] }}] }};
    }},
  }},
  searchHandler: {{
    async search(source, query) {{
      search.add(query.run, [{{ label: await said(), matches: [], rank: 0, target: {{ tag: "file", val: "a.ts" }} }}]);
    }},
  }},
}} satisfies Plugin;
"#
    )
}

//! AG-12 (step 3 of stage 6, docs/decisions/0125, 0130): `plugins.port` through the three faces of the running
//! application. Each face ports a draft — frozen first, `rust/` begun — and gets the task; the next face rolls the
//! change back: no snapshot, no `rust/`, a draft without a port. A port again writes over nothing; a built-in plugin,
//! an unknown one and a draft that does not load are refused alike by each face, and nothing is written.

use gpui_kit::TestAppContext;
use serde_json::{Value, json};
use webcyclone_control_api::{
    is_waiting,
    port_task::{AFTER, RULES},
};
use webcyclone_core::api::plugins::PortState;

use crate::{
    control_calls::Face,
    faces::{Back, Faces, start, status, write_counter},
};

/// The id of the plugin of these tests (`faces::write_counter`), and its name.
const ID: &str = "acme.counter";
const NAME: &str = "Acme Counter";

/// AG-1, AG-12, AG-4: each face ports a draft: one change of its agent — the snapshot and the start of the port —,
/// whose answer is the plugin, frozen with the project of its port, and the task: the snapshot and its modules, the
/// recordings (none), the handlers its contributions reach and the ones no recording calls, where the sources go,
/// what was written, the rules, and the methods that come after — only the ones that answer. `rust/` has the start
/// and the task, nothing else. The next face rolls it back: a draft again, no `rust/`, no port.
#[gpui_kit::test]
fn ag1_ag12_ag4_a_plugin_ported_by_each_face_gets_its_task_and_rolls_back(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, "# mine\n", write_counter);
    running.cx.borrow().executor().allow_parking();
    let faces = Faces::start(&profile, &running);
    let folder = profile.plugins().join(ID);
    let folder_text = folder.display().to_string();
    faces.until("acme.counter registered", || status(&running, ID).is_some());
    let next: Vec<&str> = AFTER
        .iter()
        .map(|(method, _)| *method)
        .filter(|method| !is_waiting(method))
        .collect();
    let ported = |face: Face, answer: &Value| {
        let plugin = &answer["plugin"];
        assert_eq!(plugin["frozen"], true, "{face:?}: {answer}");
        assert_eq!(plugin["port"]["state"], "project", "{face:?}: {answer}");
        let task = &answer["task"];
        assert_eq!(
            task["snapshot"],
            format!("{folder_text}/frozen"),
            "{face:?}"
        );
        assert_eq!(task["modules"], json!(["frozen/src/main.ts"]), "{face:?}");
        assert_eq!(task["recordings"], json!([]), "{face:?}");
        assert_eq!(task["handlers"], json!(["command-handler.run"]), "{face:?}");
        assert_eq!(
            task["uncovered"],
            json!(["command-handler.run"]),
            "{face:?}"
        );
        assert_eq!(
            task["sources"],
            format!("{folder_text}/rust/src"),
            "{face:?}"
        );
        assert_eq!(task["written"], json!(["lib.rs"]), "{face:?}");
        assert_eq!(task["rules"], json!(RULES), "{face:?}");
        assert_eq!(task["next"], json!(next), "{face:?}");
        let text = task["text"].as_str().unwrap();
        for words in [
            format!("Port the plugin {NAME} ({ID}) to Rust"),
            format!("{folder_text}/rust/TASK.md"),
            "record its scenarios first with `recording.start`".to_owned(),
        ] {
            assert!(text.contains(&words), "{face:?}: {words}: {text}");
        }
        let files = crate::faces::files_of(&folder.join("rust"));
        let names: Vec<&str> = files.keys().map(String::as_str).collect();
        assert_eq!(names, ["TASK.md", "src/lib.rs"], "{face:?}");
        let task_file = String::from_utf8(files["TASK.md"].clone()).unwrap();
        assert!(
            task_file.starts_with(&format!("# The port of {NAME} ({ID}) to Rust\n")),
            "{face:?}: {task_file}"
        );
        assert!(
            !task_file.contains(&folder_text),
            "{face:?}: no path of the computer"
        );
        let start = String::from_utf8(files["src/lib.rs"].clone()).unwrap();
        assert!(
            start.contains(".command_run(command_run)"),
            "{face:?}: {start}"
        );
        assert!(
            status(&running, ID).is_some_and(|status| status.port == PortState::Project),
            "{face:?}"
        );
    };
    let undone = |face: Face| {
        faces.until("acme.counter a draft without a port", || {
            status(&running, ID)
                .is_some_and(|status| !status.frozen && status.port == PortState::None)
        });
        assert!(!folder.join("frozen").exists(), "{face:?}");
        assert!(!folder.join("rust").exists(), "{face:?}");
    };
    let answers = faces.writes(
        "plugins.port",
        Back::BeforeTheCall,
        |_| json!({"plugin": ID}),
        ported,
        undone,
    );
    let subjects: Vec<Value> = faces
        .history()
        .iter()
        .filter(|change| change["method"] == "plugins.port")
        .map(|change| change["subject"].clone())
        .collect();
    assert_eq!(subjects.len(), answers.len(), "{subjects:?}");
    for subject in subjects {
        assert_eq!(
            subject,
            format!("began the port of the plugin {ID} to Rust")
        );
    }

    // A port again: the sources of the agent stay, the task is written anew — the same, so nothing to commit.
    let first = faces
        .api
        .call("plugins.port", json!({"plugin": ID}))
        .unwrap();
    assert!(first["change"].is_string(), "{first}");
    let lib = folder.join("rust/src/lib.rs");
    std::fs::write(&lib, "// ported\n").unwrap();
    let history = faces.history();
    let again = faces
        .api
        .call("plugins.port", json!({"plugin": ID}))
        .unwrap();
    assert!(again.get("change").is_none(), "nothing new: {again}");
    assert_eq!(again["task"]["written"], json!([]), "{again}");
    assert_eq!(std::fs::read_to_string(&lib).unwrap(), "// ported\n");
    assert_eq!(faces.history().len(), history.len(), "no change");
    assert_eq!(again["task"]["text"], first["task"]["text"]);
}

/// AG-12, AG-6: a built-in plugin, an unknown one and a draft that does not load are refused alike by each face with
/// their codes — the last one as `plugins.freeze` refuses it, with the place of the error —, and nothing is written.
#[gpui_kit::test]
fn ag12_ag6_a_port_is_refused_to_a_built_in_an_unknown_and_a_broken_plugin(
    cx: &mut TestAppContext,
) {
    let (profile, running) = start(cx, "# mine\n", |config| {
        write_counter(config);
        let broken = config.join("plugins/acme.broken");
        std::fs::create_dir_all(broken.join("src")).unwrap();
        std::fs::create_dir_all(broken.join("strings")).unwrap();
        std::fs::write(
            broken.join("plugin.toml"),
            "id = \"acme.broken\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n\
             implementation = \"ts\"\n",
        )
        .unwrap();
        std::fs::write(broken.join("strings/en.toml"), "name = \"Broken\"\n").unwrap();
        std::fs::write(broken.join("src/main.ts"), "export default {;\n").unwrap();
    });
    running.cx.borrow().executor().allow_parking();
    let faces = Faces::start(&profile, &running);
    faces.until("acme.broken registered", || {
        status(&running, "acme.broken").is_some()
    });
    let (history, files) = (faces.history(), faces.files());
    // A draft that does not load is not frozen, so not ported: the refusal of `plugins.freeze`, with its place.
    let frozen = faces.refused("plugins.freeze", json!({"plugin": "acme.broken"}));
    let refused = faces.refused("plugins.port", json!({"plugin": "git"}));
    assert_eq!(refused.code, "plugin.built-in", "{refused:?}");
    let refused = faces.refused("plugins.port", json!({"plugin": "acme.none"}));
    assert_eq!(refused.code, "plugin.not-found", "{refused:?}");
    let refused = faces.refused("plugins.port", json!({"plugin": "acme.broken"}));
    assert_eq!(refused.code, frozen.code, "{refused:?}");
    assert_eq!(refused.message, frozen.message, "{refused:?}");
    assert!(
        refused.source.is_some(),
        "the place of the error: {refused:?}"
    );
    assert_eq!(faces.history(), history, "a refusal commits nothing");
    assert_eq!(faces.files(), files, "a refusal writes nothing");
    assert!(!profile.plugins().join("acme.broken/rust").exists());
}

//! AG-9: what a recording has — its header, the entries `activate` and `reload`, every call into the plugin with the
//! calls of services its code made and their answers, refusals of the checks too — where it is kept, and when it
//! ends.

use std::time::Duration;

use webcyclone_core::api::{commands::Argument, values::Value};
use webcyclone_plugin_host::{
    Limits,
    lifecycle::PluginState,
    recording::{self, Ended},
};

use crate::{MAIN, World, entries, read, said, services, write, write_plugin};

fn world(permissions: &'static str) -> World {
    let world = World::new(Box::new(move |global, project| {
        write_plugin(global, permissions, MAIN);
        write(&project.join("src/a.ts"), "export const a = 1;\n");
    }));
    world.ready("acme.rec");
    world
}

/// AG-9, question 9 of docs/decisions/0091: a recording starts with a new instance — the plugin is loaded again —
/// and its first entry is `activate`, what the top level of its module did; then each command with the calls of
/// services its code made, in order, and its answer. The header names the format, the contract, the plugin and its
/// version, the name, the project, what the plugin may do and the seed; the file is `recordings/<name>.json` of its
/// folder, with no absolute path of this machine in it.
#[test]
fn ag9_a_recording_starts_with_a_new_instance_and_the_entry_activate() {
    let world = world("files = { read = [\"project\"] }");
    world.run("acme.rec.count").unwrap();
    let loads = world.status("acme.rec").unwrap().account.reloads;
    assert_eq!(
        world.start("acme.rec", Some("count-twice")),
        Ok("count-twice".to_owned())
    );
    assert_eq!(
        world.status("acme.rec").unwrap().recording.as_deref(),
        Some("count-twice")
    );
    world.run("acme.rec.count").unwrap();
    world.run("acme.rec.count").unwrap();
    let (kept, text, recording) = world.stop_and_read("acme.rec");
    assert_eq!(
        kept.file,
        recording::recording_file(&world.folder("acme.rec"), "count-twice")
    );
    assert_eq!((kept.name.as_str(), kept.calls), ("count-twice", 3));
    assert_eq!(kept.bytes, text.len() as u64);
    assert_eq!(world.status("acme.rec").unwrap().recording, None);
    assert!(
        world.status("acme.rec").unwrap().account.reloads > loads,
        "loaded again"
    );
    assert_eq!(recording["format"], "webcyclone-recording/1");
    assert_eq!(recording["api"], "0.4.0");
    assert_eq!(recording["plugin"], "acme.rec");
    assert_eq!(recording["version"], "1.2.3");
    assert_eq!(recording["name"], "count-twice");
    assert_eq!(
        recording["project"],
        world.project.path().file_name().unwrap().to_str().unwrap()
    );
    assert_eq!(
        recording["granted"],
        serde_json::json!(["files.read:project"])
    );
    assert_eq!(recording["seed"].as_str().map(str::len), Some(64), "{text}");
    assert_eq!(recording["ended"], kept.ended.as_str());
    assert_eq!(
        entries(&recording),
        ["activate", "command-handler.run", "command-handler.run"]
    );
    let activate = &recording["calls"][0];
    assert_eq!(activate["host"][0]["fn"], "settings.get", "{text}");
    assert_eq!(activate["answer"], serde_json::json!({ "ok": null }));
    // The memory of the plugin is new: the count starts again.
    assert_eq!(
        said(&recording),
        [("count".into(), "1".into()), ("count".into(), "2".into())]
    );
    let run = &recording["calls"][1];
    assert_eq!(
        run["args"],
        serde_json::json!({ "command": "acme.rec.count", "args": [] })
    );
    assert_eq!(run["answer"], serde_json::json!({ "ok": null }));
    // A call of a service is one line of the file.
    assert!(
        text.contains(
            "        {\"fn\":\"notifications.show\",\"args\":{\"notification\":\"acme.rec.said\""
        ),
        "{text}"
    );
    for place in [world.project.path(), world.config.path()] {
        let real = std::fs::canonicalize(place).unwrap();
        for spelling in [place.to_str().unwrap(), real.to_str().unwrap()] {
            assert!(!text.contains(spelling), "{spelling} in:\n{text}");
        }
    }
}

/// AG-9, decision 10 of docs/decisions/0091: the arguments of a call of a service are recorded before its check,
/// its answer after it: a refusal is what the plugin got, and so is an answer the check took a text from.
#[test]
fn ag9_a_refused_call_is_recorded_with_its_error() {
    let world = world("secrets = true");
    world.start("acme.rec", None).unwrap();
    let error = world
        .run("acme.rec.read")
        .expect_err("no permission to read");
    assert_eq!(error.code, "permissions.not-granted", "{error}");
    world.test.documents.open("src/a.ts");
    world.run("acme.rec.peek").unwrap();
    let (_, text, recording) = world.stop_and_read("acme.rec");
    let calls = services(&recording);
    let read = calls
        .iter()
        .find(|(function, ..)| function == "documents.read")
        .expect("recorded");
    assert_eq!(read.1, serde_json::json!({ "path": "src/a.ts" }));
    assert_eq!(read.2["error"]["code"], "permissions.not-granted", "{text}");
    assert_eq!(
        recording["calls"][1]["answer"]["error"]["code"], "permissions.not-granted",
        "{text}"
    );
    let peek = calls
        .iter()
        .find(|(function, ..)| function == "documents.text")
        .expect("recorded");
    assert_eq!(
        peek.2,
        serde_json::Value::Null,
        "the check took the text away: {text}"
    );
    assert!(!text.contains("export const a"), "{text}");
    assert_eq!(said(&recording), [("peek".into(), "nothing".into())]);
}

/// AG-9: a reload with the same code in the middle of a recording is the entry `reload`, then `activate` of the new
/// instance; a call that waits for a service and the time it read are kept with it.
#[test]
fn ag9_a_reload_with_the_same_code_is_the_entry_reload() {
    let world = world("");
    world.start("acme.rec", Some("reload")).unwrap();
    world.run("acme.rec.count").unwrap();
    super::wait(world.plugins.reload("acme.rec")).unwrap();
    world.run("acme.rec.count").unwrap();
    world.run("acme.rec.sleep").unwrap();
    let (_, text, recording) = world.stop_and_read("acme.rec");
    assert_eq!(
        entries(&recording),
        [
            "activate",
            "command-handler.run",
            "reload",
            "activate",
            "command-handler.run",
            "command-handler.run"
        ],
        "{text}"
    );
    assert_eq!(
        recording["calls"][2],
        serde_json::json!({ "call": "reload" })
    );
    assert_eq!(
        said(&recording)[1],
        ("count".into(), "1".into()),
        "the memory of the new instance"
    );
    let sleep = &recording["calls"][5]["host"][0];
    assert_eq!(sleep["fn"], "background.sleep");
    assert_eq!(
        sleep["args"],
        serde_json::json!({ "milliseconds": 20 }),
        "{text}"
    );
}

/// AG-9: a recording is of one code. An edit of the sources of the plugin ends it, and it is kept and told; the next
/// stop says that nothing is recorded.
#[test]
fn ag9_a_change_of_the_code_ends_the_recording_and_keeps_it() {
    let world = world("");
    world.start("acme.rec", Some("before-the-edit")).unwrap();
    world.run("acme.rec.count").unwrap();
    let main = world.folder("acme.rec").join("src/main.ts");
    write(&main, &MAIN.replace("count += 1;", "count += 2;"));
    let end = world.next_end();
    assert_eq!(
        (end.plugin.as_str(), end.why),
        ("acme.rec", Ended::CodeChanged)
    );
    let kept = end.kept.expect("written");
    assert_eq!(kept.name, "before-the-edit");
    let (_, recording) = read(&kept.file);
    assert_eq!(entries(&recording), ["activate", "command-handler.run"]);
    let error = world.stop("acme.rec").expect_err("ended");
    assert_eq!(error.code, "recording.not-on");
    world.wait_until("acme.rec", "not recorded", |status| {
        status.recording.is_none()
    });
}

/// AG-9: the new instance a trap of the instance before needs is the entry `reload` with what ended it: its memory
/// is gone there.
#[test]
fn ag9_a_new_instance_after_a_trap_is_the_entry_reload_with_what_ended_the_one_before() {
    let limits = Limits {
        command: Duration::from_millis(20),
        response_bytes: 32 << 20,
        ..Limits::default()
    };
    let world = World::with_limits(Box::new(|global, _| write_plugin(global, "", MAIN)), limits);
    world.ready("acme.rec");
    world.start("acme.rec", Some("trap")).unwrap();
    world.run("acme.rec.count").unwrap();
    let error = world
        .run("acme.rec.trap")
        .expect_err("stopped by the epoch");
    assert_eq!(error.code, "call.timeout", "{error}");
    world.run("acme.rec.count").unwrap();
    let (_, text, recording) = world.stop_and_read("acme.rec");
    assert_eq!(
        entries(&recording),
        [
            "activate",
            "command-handler.run",
            "command-handler.run",
            "reload",
            "activate",
            "command-handler.run"
        ],
        "{text}"
    );
    assert_eq!(
        recording["calls"][3],
        serde_json::json!({ "call": "reload", "after": "call.timeout" })
    );
    assert_eq!(
        recording["calls"][2]["answer"]["error"]["code"],
        "call.timeout"
    );
    assert_eq!(
        said(&recording),
        [("count".into(), "1".into()), ("count".into(), "1".into())]
    );
}

/// AG-9: the name of a recording is the name of its file — checked as one, never written over — and one plugin has
/// one recording at a time.
#[test]
fn ag9_a_name_is_checked_and_a_recording_is_never_written_over() {
    let world = world("");
    for bad in [
        "../outside",
        "with/slash",
        ".hidden",
        "Upper",
        "two words",
        "",
    ] {
        let error = world.start("acme.rec", Some(bad)).expect_err(bad);
        assert_eq!(error.code, "recording.invalid-name", "{bad}: {error}");
    }
    write(
        &recording::recording_file(&world.folder("acme.rec"), "taken"),
        "{}",
    );
    let error = world.start("acme.rec", Some("taken")).expect_err("there");
    assert_eq!(error.code, "recording.exists", "{error}");
    let name = world.start("acme.rec", None).unwrap();
    assert!(name.starts_with("20") && name.len() == 17, "{name}");
    let error = world
        .start("acme.rec", Some("again"))
        .expect_err("one at a time");
    assert_eq!(error.code, "recording.already-on");
    // A file of the same name that came meanwhile is kept: the recording gets another name.
    write(
        &recording::recording_file(&world.folder("acme.rec"), &name),
        "{\"mine\":true}",
    );
    let kept = world.stop("acme.rec").unwrap();
    assert_eq!(kept.name, format!("{name}-2"));
    let (text, _) = read(&recording::recording_file(&world.folder("acme.rec"), &name));
    assert_eq!(text, "{\"mine\":true}");
    let error = world
        .start("acme.unknown", None)
        .expect_err("no such plugin");
    assert_eq!(error.code, "plugin.not-found");
}

/// AG-9: the recordings of a plugin are listed from its folder; writing one is not a change of the plugin — it is
/// not read again, nor loaded again.
#[test]
fn ag9_recordings_are_listed_and_are_not_a_change_of_the_plugin() {
    let world = world("");
    world.run("acme.rec.count").unwrap();
    let before = world.status("acme.rec").unwrap();
    for name in ["first", "second"] {
        world.start("acme.rec", Some(name)).unwrap();
        world.run("acme.rec.count").unwrap();
        world.stop("acme.rec").unwrap();
    }
    let looked = world.plugins.looks_at_folders();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        world.plugins.looks_at_folders(),
        looked,
        "the folder of the plugin is not read again"
    );
    let listed = recording::list(&world.folder("acme.rec"));
    let names: Vec<&str> = listed
        .iter()
        .map(|recording| recording.name.as_str())
        .collect();
    assert_eq!(names, ["first", "second"]);
    assert!(
        listed
            .iter()
            .all(|recording| recording.calls == 2 && recording.ended.is_some()),
        "{listed:?}"
    );
    write(
        &world.folder("acme.rec").join("recordings/notes.txt"),
        "not a recording",
    );
    assert_eq!(recording::list(&world.folder("acme.rec")).len(), 2);
    let after = world.status("acme.rec").unwrap();
    assert_eq!(after.state, PluginState::Running);
    assert_eq!(
        after.account.reloads,
        before.account.reloads + 2,
        "the two starts, no more"
    );
}

/// AG-9: a plugin that a person turns off leaves the project: its recording ends and is kept, and so does the one of
/// a project that closes.
#[test]
fn ag9_a_recording_ends_when_the_plugin_or_the_project_goes() {
    let world = world("");
    world.start("acme.rec", Some("off")).unwrap();
    world.run("acme.rec.count").unwrap();
    super::wait(world.plugins.set_enabled("acme.rec", false)).unwrap();
    let end = world.next_end();
    assert_eq!(end.why, Ended::Removed);
    assert_eq!(end.kept.expect("written").name, "off");
    super::wait(world.plugins.set_enabled("acme.rec", true)).unwrap();
    world.ready("acme.rec");
    world.start("acme.rec", Some("closed")).unwrap();
    world.run("acme.rec.count").unwrap();
    world.plugins.close();
    let end = world.next_end();
    assert_eq!(end.why, Ended::Closed);
    let (_, recording) = read(&end.kept.expect("written").file);
    assert_eq!(entries(&recording), ["activate", "command-handler.run"]);
}

/// AG-9: a command with arguments is recorded with them, by their names in the TypeScript of the SDK.
#[test]
fn ag9_the_arguments_of_a_call_are_the_values_of_the_sdk() {
    let world = world("files = { read = [\"project\"] }");
    world.start("acme.rec", Some("arguments")).unwrap();
    let path = Argument {
        name: "path".into(),
        value: Value::Text("src/a.ts".into()),
    };
    world.run_with("acme.rec.with-path", vec![path]).unwrap();
    let (_, text, recording) = world.stop_and_read("acme.rec");
    let run = &recording["calls"][1];
    assert_eq!(
        run["args"],
        serde_json::json!({ "command": "acme.rec.with-path", "args": [{ "name": "path", "value": { "tag": "text", "val": "src/a.ts" } }] }),
        "{text}"
    );
    let read = &run["host"][0];
    assert_eq!(
        read["answer"],
        serde_json::json!({ "ok": "export const a = 1;\n" })
    );
}

/// AG-9: an absolute path of this machine is the name of its place in a recording: the project, the folder of the
/// plugin, the data, the home directory are other ones where it is replayed.
#[test]
fn ag9_absolute_paths_are_names_of_places() {
    let world = world("files = { read = [\"project\"] }");
    world.start("acme.rec", Some("paths")).unwrap();
    let absolute = world.project.path().join("src/a.ts").display().to_string();
    let path = Argument {
        name: "path".into(),
        value: Value::Text(absolute.clone()),
    };
    // What the plugin reads by the absolute path is not the subject: the arguments it got are.
    let _ = world.run_with("acme.rec.with-path", vec![path]);
    let (_, text, recording) = world.stop_and_read("acme.rec");
    assert!(
        !text.contains(&absolute),
        "the path of this machine is in the recording:\n{text}"
    );
    let given = &recording["calls"][1]["args"]["args"][0]["value"]["val"];
    assert_eq!(given, "$PROJECT/src/a.ts", "{text}");
}

/// AG-9: a recording keeps what the plugin may do in its header; when that changes — the manifest asks for another
/// permission and gets it — the recording ends and is kept.
#[test]
fn ag9_a_change_of_what_the_plugin_may_do_ends_the_recording() {
    let world = world("");
    world.start("acme.rec", Some("before")).unwrap();
    world.run("acme.rec.count").unwrap();
    let manifest = world.folder("acme.rec").join("plugin.toml");
    let text = std::fs::read_to_string(&manifest).unwrap();
    write(
        &manifest,
        &text.replacen("[permissions]\n", "[permissions]\nsecrets = true\n", 1),
    );
    let end = world.next_end();
    assert_eq!(end.why, Ended::PermissionsChanged);
    let (_, recording) = read(&end.kept.expect("written").file);
    assert_eq!(recording["granted"], serde_json::json!([]));
    assert_eq!(entries(&recording), ["activate", "command-handler.run"]);
}

/// AG-9: a plugin of the project keeps its recordings in its folder in the project; writing one reads and loads
/// nothing again either.
#[test]
fn ag9_a_plugin_of_the_project_keeps_its_recordings_in_its_folder() {
    use webcyclone_plugin_host::lifecycle::Origin;
    let world = World::new(Box::new(|_, project| {
        write_plugin(&project.join(".webcyclone/plugins"), "", MAIN);
    }));
    let of_project = |world: &World| {
        let mut statuses = world.plugins.statuses().into_iter();
        statuses.find(|status| status.id == "acme.rec" && status.origin == Origin::Project)
    };
    for _ in 0..6000 {
        if of_project(&world).is_some_and(|status| status.state == PluginState::Registered) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    world.plugins.first_frame();
    world.start("acme.rec", Some("local")).unwrap();
    world.run("acme.rec.count").unwrap();
    let kept = world.stop("acme.rec").unwrap();
    let folder = world.project.path().join(".webcyclone/plugins/acme.rec");
    assert_eq!(kept.file, recording::recording_file(&folder, "local"));
    let (looked, reloads) = (
        world.plugins.looks_at_folders(),
        of_project(&world).unwrap().account.reloads,
    );
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(
        world.plugins.looks_at_folders(),
        looked,
        "the folder of the plugin is not read again"
    );
    assert_eq!(of_project(&world).unwrap().account.reloads, reloads);
    let (_, recording) = read(&kept.file);
    assert_eq!(entries(&recording), ["activate", "command-handler.run"]);
}

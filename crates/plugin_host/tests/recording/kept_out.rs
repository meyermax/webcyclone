//! AG-10: what a recording keeps out — secrets, the clipboard, what a person types into a window of the plugin, the
//! content of files outside of the project — wherever the plugin sent it; the limits of a text and of a recording.
//! Each test looks for the value in the bytes of the file. What is not caught — a part of a value the plugin made by
//! itself — is shown as such.

use sha2::{Digest, Sha256};
use webcyclone_core::api::{commands::Argument, values::Value};
use webcyclone_plugin_host::recording::{Ended, KEY_FILE, LONGEST_RECORDING};

use crate::{MAIN, World, entries, read, said, services, write, write_plugin};

const TOKEN: &str = "s3cr3t-token-of-the-test-0123456789";

fn world(permissions: &'static str) -> World {
    let world = World::new(Box::new(move |global, _| {
        write_plugin(global, permissions, MAIN)
    }));
    world.ready("acme.rec");
    world
}

/// AG-10: a secret is a placeholder where it came — the answer of `secrets.get` — and wherever the plugin sent it:
/// a notification, the store of the plugin, the message of an error it threw. The plugin works as without the
/// recording. What it made of the secret by itself — its first four characters — is not caught.
#[test]
fn ag10_a_secret_is_withheld_wherever_it_goes() {
    let world = world("secrets = true");
    world.secrets.put("token", TOKEN);
    world.start("acme.rec", Some("secret")).unwrap();
    world.run("acme.rec.secret").unwrap();
    let error = world.run("acme.rec.throw").expect_err("thrown");
    assert!(
        error.message.contains(TOKEN),
        "the plugin got the secret: {error}"
    );
    let (_, text, recording) = world.stop_and_read("acme.rec");
    assert!(
        !text.contains(TOKEN),
        "the secret is in the recording:\n{text}"
    );
    let get = services(&recording)
        .into_iter()
        .find(|(function, ..)| function == "secrets.get")
        .unwrap();
    assert_eq!(
        get.2,
        serde_json::json!({ "ok": "\u{27e8}secret 1\u{27e9}" })
    );
    assert_eq!(
        said(&recording)[0],
        (
            "authorization".into(),
            "Bearer \u{27e8}secret 1\u{27e9}".into()
        )
    );
    let stored = services(&recording)
        .into_iter()
        .find(|(function, ..)| function == "storage.set")
        .unwrap();
    assert_eq!(stored.1["value"], "\u{27e8}secret 1\u{27e9}");
    let thrown = &recording["calls"][2]["answer"]["error"]["message"];
    assert_eq!(
        thrown, "the token \u{27e8}secret 1\u{27e9} is refused",
        "{text}"
    );
    assert_eq!(
        world.storage.global("copy of the token").as_deref(),
        Some(TOKEN)
    );
    // Not caught: a part of the value that the plugin made by itself.
    assert_eq!(
        said(&recording)[1],
        ("its first four characters".into(), "s3cr".into())
    );
}

/// AG-10: a secret the plugin sets is withheld in the arguments of `secrets.set`.
#[test]
fn ag10_a_secret_the_plugin_sets_is_withheld() {
    let world = world("secrets = true");
    world.start("acme.rec", None).unwrap();
    world.run("acme.rec.set-secret").unwrap();
    let (_, text, recording) = world.stop_and_read("acme.rec");
    assert!(!text.contains("a-new-token-made-by-the-plugin"), "{text}");
    let set = services(&recording)
        .into_iter()
        .find(|(function, ..)| function == "secrets.set")
        .unwrap();
    assert_eq!(
        set.1,
        serde_json::json!({ "name": "token", "value": "\u{27e8}secret 1\u{27e9}" })
    );
}

/// AG-10: the clipboard is withheld wherever it goes, read and written: neither the text nor the text the plugin
/// wrote back in capitals is in the recording.
#[test]
fn ag10_the_clipboard_is_withheld_wherever_it_goes() {
    const COPIED: &str = "a text a person copied, with a password in it: hunter2hunter2";
    let world = world("clipboard = [\"read\", \"write\"]");
    *world.clipboard.0.lock().unwrap() = Some(COPIED.to_owned());
    world.start("acme.rec", None).unwrap();
    world.run("acme.rec.clipboard").unwrap();
    let (_, text, recording) = world.stop_and_read("acme.rec");
    for kept_out in [COPIED, &COPIED.to_uppercase(), "hunter2"] {
        assert!(!text.contains(kept_out), "{kept_out} in:\n{text}");
    }
    let calls = services(&recording);
    let write = calls
        .iter()
        .find(|(function, ..)| function == "clipboard.write-text")
        .unwrap();
    assert_eq!(
        write.1,
        serde_json::json!({ "text": "\u{27e8}clipboard 2\u{27e9}" })
    );
    assert_eq!(
        said(&recording)[0].1,
        "61 characters: \u{27e8}clipboard 1\u{27e9}"
    );
    assert_eq!(
        world.clipboard.0.lock().unwrap().as_deref(),
        Some(COPIED.to_uppercase().as_str())
    );
}

/// HMAC-SHA-256 in hex, as RFC 2104 says.
fn hmac(key: &[u8], message: &[u8]) -> String {
    let mut inner = [0x36u8; 64];
    let mut outer = [0x5cu8; 64];
    for (index, byte) in key.iter().enumerate() {
        inner[index] ^= byte;
        outer[index] ^= byte;
    }
    let inner = Sha256::new()
        .chain_update(inner)
        .chain_update(message)
        .finalize();
    let outer = Sha256::new()
        .chain_update(outer)
        .chain_update(inner)
        .finalize();
    outer.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// AG-10: the content of a file outside of the project is its length and a fingerprint keyed with the key of the
/// installation, which is in the data of the application — not in the recording, not in the folder of the
/// configuration; each of its lines is replaced wherever the plugin sent it.
#[test]
fn ag10_a_file_outside_of_the_project_is_a_length_and_a_keyed_fingerprint() {
    let outside = tempfile::tempdir().unwrap();
    let note = outside.path().join("note.txt");
    let content = "the first line of a private note\nthe second line, also private\n";
    write(&note, content);
    let real = std::fs::canonicalize(outside.path()).unwrap();
    let permissions: &'static str = Box::leak(
        format!(
            "files = {{ read = [\"project\", {{ path = \"{}\" }}] }}",
            real.display()
        )
        .into_boxed_str(),
    );
    let world = world(permissions);
    world
        .test
        .documents
        .add_file(&real.join("note.txt").to_string_lossy(), content);
    world.start("acme.rec", Some("outside")).unwrap();
    let path = Argument {
        name: "path".into(),
        value: Value::Text(real.join("note.txt").display().to_string()),
    };
    world.run_with("acme.rec.with-path", vec![path]).unwrap();
    let (_, text, recording) = world.stop_and_read("acme.rec");
    for kept_out in ["private note", "the second line"] {
        assert!(!text.contains(kept_out), "{kept_out} in:\n{text}");
    }
    let key = std::fs::read(world.data().join(KEY_FILE)).expect("the key of the installation");
    assert_eq!(key.len(), 32);
    let fingerprint = &hmac(&key, content.as_bytes())[..16];
    let read = services(&recording)
        .into_iter()
        .find(|(function, ..)| function == "documents.read")
        .unwrap();
    let expected = format!("\u{27e8}outside 1: 63 characters, hmac {fingerprint}\u{27e9}");
    assert_eq!(read.2, serde_json::json!({ "ok": expected }));
    assert_eq!(said(&recording)[1].1, "\u{27e8}outside 1, line 1\u{27e9}");
    let key_hex: String = key.iter().map(|byte| format!("{byte:02x}")).collect();
    assert!(!text.contains(&key_hex), "the key is not in the recording");
    let in_configuration = walk(&world.config.path().join("plugins"));
    assert!(
        in_configuration
            .iter()
            .all(|file| !file.ends_with(KEY_FILE)),
        "{in_configuration:?}"
    );
}

fn walk(folder: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        match entry.path().is_dir() {
            true => found.extend(walk(&entry.path())),
            false => found.push(entry.path()),
        }
    }
    found
}

/// AG-10, question 6 of docs/decisions/0091: what a person types into a text prompt of the plugin comes to the
/// command of the prompt as its argument `text`; it is withheld there and wherever the plugin sends it.
#[test]
fn ag10_what_a_person_types_into_a_window_of_the_plugin_is_withheld() {
    const TYPED: &str = "my password is correct-horse";
    let world = world("");
    world.start("acme.rec", None).unwrap();
    let typed = Argument {
        name: "text".into(),
        value: Value::Text(TYPED.into()),
    };
    world.run_with("acme.rec.named", vec![typed]).unwrap();
    let (_, text, recording) = world.stop_and_read("acme.rec");
    assert!(!text.contains("correct-horse"), "{text}");
    let run = &recording["calls"][1];
    assert_eq!(
        run["args"]["args"][0]["value"]["val"], "\u{27e8}typed 1\u{27e9}",
        "{text}"
    );
    assert_eq!(said(&recording)[0].1, "you typed \u{27e8}typed 1\u{27e9}");
}

/// AG-10, question 5 of docs/decisions/0091: a text longer than 256 KiB is a mark with its length and fingerprint;
/// a recording that reaches 4 MiB ends on its own, is kept, and the person is told.
#[test]
fn ag10_a_long_text_is_a_mark_and_a_full_recording_ends_on_its_own() {
    let line = "0123456789 a line of a big file of the project that a plugin reads whole\n";
    let big = line.repeat(300 * 1024 / line.len());
    let world = World::new(Box::new({
        let big = big.clone();
        move |global, project| {
            write_plugin(global, "files = { read = [\"project\"] }", MAIN);
            write(&project.join("big.txt"), &big);
        }
    }));
    world.ready("acme.rec");
    world.start("acme.rec", Some("big")).unwrap();
    world.run("acme.rec.big").unwrap();
    let mut runs = 1;
    // The recording ends on its own once it is full; it is written on a thread of its own, then told.
    while world
        .status("acme.rec")
        .and_then(|status| status.recording)
        .is_some()
    {
        assert!(runs < 40, "the recording did not end");
        world.run("acme.rec.big").unwrap();
        runs += 1;
    }
    let end = world.next_end();
    assert_eq!(end.why, Ended::Full);
    let kept = end.kept.expect("written");
    let (text, recording) = read(&kept.file);
    let read_answer = services(&recording)
        .into_iter()
        .find(|(function, ..)| function == "documents.read")
        .unwrap();
    let mark = read_answer.2["ok"].as_str().unwrap_or_default().to_owned();
    assert!(
        mark.starts_with(&format!("\u{27e8}text 1: {} characters, hmac ", big.len())),
        "{mark}"
    );
    assert!(
        said(&recording)
            .iter()
            .all(|(_, value)| value.len() == 250_000),
        "a text under the limit is whole"
    );
    println!(
        "the recording ended after {runs} commands: {} bytes, {} entries",
        text.len(),
        entries(&recording).len()
    );
    assert!(
        text.len() > LONGEST_RECORDING && text.len() < LONGEST_RECORDING + 600 * 1024,
        "{}",
        text.len()
    );
    world.wait_until("acme.rec", "not recorded", |status| {
        status.recording.is_none()
    });
    assert_eq!(
        world.stop("acme.rec").expect_err("ended").code,
        "recording.not-on"
    );
}

/// AG-10: ways out of a secret, each tried. Caught: a key of the store, a path a service is asked about, bytes that
/// are not text, the message of an error (`ag10_a_secret_is_withheld_wherever_it_goes`). Not caught — the plugin
/// made another value of it: the secret backwards, in capitals, cut in two.
#[test]
fn ag10_ways_out_of_a_secret_are_tried() {
    let world = world("secrets = true\nprocesses = [\"lint\"]");
    world.secrets.put("token", TOKEN);
    world.start("acme.rec", Some("leak")).unwrap();
    world.run("acme.rec.leak").unwrap();
    let (_, text, recording) = world.stop_and_read("acme.rec");
    let calls = services(&recording);
    let stored = calls
        .iter()
        .find(|(function, ..)| function == "storage.set")
        .unwrap();
    assert_eq!(stored.1["key"], "key \u{27e8}secret 1\u{27e9}");
    let read = calls
        .iter()
        .find(|(function, ..)| function == "documents.read")
        .unwrap();
    assert_eq!(read.1["path"], "/nowhere/\u{27e8}secret 1\u{27e9}");
    let bytes = calls
        .iter()
        .find(|(function, ..)| function == "processes.write")
        .unwrap();
    assert_eq!(
        bytes.1["data"], "\u{27e8}bytes with secret 1\u{27e9}",
        "{text}"
    );
    assert!(!text.contains(TOKEN), "{text}");
    let said = said(&recording);
    let reversed: String = TOKEN.chars().rev().collect();
    assert_eq!(said[0], ("reversed".into(), reversed.clone()), "not caught");
    assert_eq!(
        said[1],
        ("upper".into(), TOKEN.to_uppercase()),
        "not caught"
    );
    assert_eq!(
        said[2].1,
        format!("{} / {}", &TOKEN[..10], &TOKEN[10..]),
        "not caught"
    );
    assert!(
        text.contains(&reversed),
        "what is not caught is in the file"
    );
}

/// AG-10: a copy of a secret the plugin kept before the recording started — in its store — is not caught: the
/// recording never saw the value come from the secrets.
#[test]
fn ag10_a_copy_of_a_secret_kept_before_the_recording_is_not_caught() {
    let world = world("secrets = true");
    world.secrets.put("token", TOKEN);
    world.run("acme.rec.secret").unwrap();
    world.start("acme.rec", Some("copy")).unwrap();
    world.run("acme.rec.copy").unwrap();
    let (_, text, recording) = world.stop_and_read("acme.rec");
    assert_eq!(
        said(&recording)[0],
        ("copy".into(), TOKEN.into()),
        "not caught"
    );
    assert!(text.contains(TOKEN), "what is not caught is in the file");
}

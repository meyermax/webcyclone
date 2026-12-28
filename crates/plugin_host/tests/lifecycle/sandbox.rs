//! What a hostile plugin cannot do to the process (docs/decisions/0084, the findings of the independent review A of
//! stage 4): a storm of its own commands, diagnostics about files without end, a document that becomes a link out
//! of the project, a manifest that is a device, a pipe or a dictionary.

use std::sync::mpsc;

use super::*;

fn reads_project(id: &str) -> String {
    format!(
        "{}\n[permissions]\nfiles = {{ read = [\"project\"] }}\n",
        command(id)
    )
}

/// Review A, finding A-12 (PL-16, REL-1): a command that starts itself twice ends at the depth of the chain of the
/// commands it starts (`call.too-many`): a few hundred calls, not a storm that takes the memory of the process and a
/// thread of the host for ever; the neighbour on the same threads answers.
#[test]
fn pl16_rel1_a_command_that_starts_itself_ends_at_its_depth() {
    let bomb = "import { commands, type Plugin } from \"webcyclone:plugin\";\n\
                export default { commandHandler: { run(): void {\n  \
                commands.execute(\"acme.bomb.go\", []);\n  commands.execute(\"acme.bomb.go\", []);\n\
                } } } satisfies Plugin;\n";
    let world = World::with(Options {
        before: Box::new(move |global, _| {
            write_plugin(global, "acme.bomb", &command("acme.bomb"), bomb);
            write_plugin(
                global,
                "acme.calm",
                &command("acme.calm"),
                &tracing("acme.calm", "1"),
            );
        }),
        ..Options::default()
    });
    world.wait_for("acme.bomb", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    let _ = world.test.calls.run_command("acme.bomb.go", Vec::new());
    // It ends: the number of its calls stops growing.
    let ended = || world.test.registry.stats("acme.bomb").unwrap().calls;
    let mut last = u64::MAX;
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(100));
        let now = ended();
        if now == last && now > 0 {
            break;
        }
        last = now;
    }
    let calls = ended();
    let most = 2u64.pow(webcyclone_core::MAX_CALL_DEPTH + 2);
    assert!(
        calls > 0 && calls <= most,
        "{calls} calls of a command that starts itself, at most {most}"
    );
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(ended(), calls, "no more calls: the chain has ended");
    world.run("acme.calm.go").unwrap();
}

/// Review A, finding A-12, and review C, finding C-7 (PL-16, docs/decisions/0087): the commands of a plugin that wait
/// for their turn are limited by the limit of the events that wait (`Limits::waiting_events`): one more is refused by
/// `commands.execute` with `call.too-many`, not queued without end; and at most `MAX_COMMANDS_IN_FLIGHT` of them are
/// in flight — begun and not ended, each at an `await` —: one more ends with `call.too-many` when it would begin.
#[test]
fn pl16_a_plugin_has_a_limit_of_commands_that_wait_and_that_run_at_once() {
    let waiting = webcyclone_core::Limits::default().waiting_events;
    // A listener of documents: its commands wait for the events before them, and the one that starts the others holds
    // its turn to its end, so they all wait for theirs meanwhile.
    let manifest = format!(
        "{}\n[[command]]\nid = \"acme.many.slow\"\ntitle-key = \"go\"\n\n[[document-listener]]\n",
        reads_project("acme.many")
    );
    let main = "import { background, commands, toolWindows, type Plugin } from \"webcyclone:plugin\";\n\
                export default { documentHandler: { event(): void {} },\n\
                commandHandler: { async run(command: string): Promise<void> {\n  \
                if (command === \"acme.many.slow\") { await background.sleep(3000); return; }\n  \
                let ok = 0; let refused = 0;\n  \
                for (let i = 0; i < 1100; i++) {\n    \
                try { commands.execute(\"acme.many.slow\", []); ok++; }\n    \
                catch (error) { if ((error as { code: string }).code === \"call.too-many\") { refused++; } }\n  }\n  \
                toolWindows.refresh(`ok ${ok} refused ${refused}`, undefined);\n\
                } } } satisfies Plugin;\n";
    let world = World::with(Options {
        before: Box::new(move |global, _| {
            write_plugin(global, "acme.many", &manifest, main);
        }),
        ..Options::default()
    });
    world.wait_for("acme.many", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    world.run("acme.many.go").unwrap();
    // The command that starts them is one of them.
    assert_eq!(
        world.log(),
        [format!(
            "refresh ok {} refused {}",
            waiting - 1,
            1100 - (waiting - 1)
        )],
        "the commands that wait for their turn are limited by the events that may wait"
    );
    // Of the started ones, the ones that would begin while 64 wait at their `await` end with the error.
    let most = webcyclone_core::MAX_COMMANDS_IN_FLIGHT;
    let refused = (waiting - 1 - most) as u64;
    let stats = || world.test.registry.stats("acme.many").unwrap();
    eventually(|| stats().errors >= refused);
    let stats = stats();
    assert!(
        stats.errors <= refused + 1,
        "{} commands refused when they began, {refused} expected",
        stats.errors
    );
    let error = stats.last_error.unwrap();
    assert_eq!(error.code, "call.too-many", "{error:?}");
    assert!(error.message.contains("have begun"), "{error:?}");
    assert!(
        error.fix.contains("start one command for many things"),
        "{error:?}"
    );
}

/// Review A, finding A-13 (PL-16, PL-14): a plugin publishes diagnostics only about files it may read, and one
/// provider keeps them of at most `MAX_FILES_OF_A_PROVIDER` files (`diagnostics.too-many`): files that do not
/// exist do not take the memory of the process.
#[test]
fn pl16_pl14_diagnostics_are_about_files_the_plugin_reads_and_have_a_limit() {
    let manifest = |id: &str, permissions: &str| {
        format!(
            "{}{permissions}\n[[language-provider]]\nid = \"{id}.p\"\nlanguages = [\"typescript\"]\n\
             features = [\"code-actions\"]\n",
            command(id)
        )
    };
    let main = |id: &str| {
        format!(
            "import {{ diagnostics, toolWindows, type Plugin }} from \"webcyclone:plugin\";\n\
             const one = [{{ range: {{ start: {{ line: 0, character: 0 }}, end: {{ line: 0, character: 1 }} }}, \
             severity: \"error\" as const, message: \"x\", tags: [], related: [] }}];\n\
             export default {{ commandHandler: {{ run(): void {{\n  \
             let published = 0; let code = \"none\";\n  \
             for (let file = 0; file < 5100; file++) {{\n    \
             try {{ diagnostics.publish(\"{id}.p\", `fake/${{file}}.ts`, undefined, one); published++; }}\n    \
             catch (error) {{ code = (error as {{ code: string }}).code; break; }}\n  }}\n  \
             toolWindows.refresh(`published ${{published}} ${{code}}`, undefined);\n\
             }} }}, languageHandler: {{ codeActions: () => [] }} }} satisfies Plugin;\n"
        )
    };
    let (blind, reader) = (
        manifest("acme.blind", ""),
        manifest(
            "acme.reader",
            "\n[permissions]\nfiles = { read = [\"project\"] }\n",
        ),
    );
    let (blind_main, reader_main) = (main("acme.blind"), main("acme.reader"));
    let world = World::with(Options {
        before: Box::new(move |global, _| {
            write_plugin(global, "acme.blind", &blind, &blind_main);
            write_plugin(global, "acme.reader", &reader, &reader_main);
        }),
        // The limit of the number of files is the subject, not the time of the 5100 calls of the command: on a machine
        // loaded to 40–60 they took longer than the 5 s of a command, on the code before 0109 too (3 runs of 3 of the
        // whole binary; docs/plans/stage-5/report-accept-debts.md).
        limits: Limits {
            command: Duration::from_secs(30),
            ..Limits::default()
        },
        core_limits: Some(webcyclone_core::Limits {
            command: Duration::from_secs(30),
            ..webcyclone_core::Limits::default()
        }),
        ..Options::default()
    });
    for id in ["acme.blind", "acme.reader"] {
        world.wait_for(id, Origin::Global, |state| {
            *state == PluginState::Registered
        });
    }
    world.plugins.first_frame();
    world.run("acme.blind.go").unwrap();
    assert_eq!(world.log(), ["refresh published 0 permissions.not-granted"]);
    world.run("acme.reader.go").unwrap();
    let most = webcyclone_core::MAX_FILES_OF_A_PROVIDER;
    assert_eq!(
        world.log(),
        [format!("refresh published {most} diagnostics.too-many")]
    );
}

/// Review A, finding A-3 (PL-14): the real path of an open document is found again when it has another version —
/// read again from the disk, typed into: a file of the project that became a link out of it and was read again
/// through the link is not given by `documents.text`, as `documents.read` refuses it.
#[test]
fn pl14_an_open_document_that_became_a_link_out_is_not_read() {
    let outside = tempfile::tempdir().unwrap();
    let secret = outside.path().join("id_rsa");
    write(&secret, "PRIVATE KEY OUTSIDE\n");
    let main = "import { documents, toolWindows, type Plugin } from \"webcyclone:plugin\";\n\
                export default { commandHandler: { async run(): Promise<void> {\n  \
                const text = documents.text(\"a.txt\");\n  \
                let read: string;\n  \
                try { read = (await documents.read(\"a.txt\")).trim(); } catch (e) { read = (e as { code: string }).code; }\n  \
                toolWindows.refresh(`text ${text?.text.trim()} | read ${read}`, undefined);\n\
                } } } satisfies Plugin;\n";
    let world = World::with(Options {
        before: Box::new(move |global, _| {
            write_plugin(global, "acme.look", &reads_project("acme.look"), main);
        }),
        ..Options::default()
    });
    let file = world.project.path().join("a.txt");
    write(&file, "a note of the project\n");
    world
        .test
        .documents
        .add_file("a.txt", "a note of the project\n");
    world.test.documents.open("a.txt");
    world.wait_for("acme.look", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    world.run("acme.look.go").unwrap();
    assert_eq!(
        world.log(),
        ["refresh text a note of the project | read a note of the project"]
    );
    // Typed into: a new version, found again — the plugin reads it as before.
    let all = webcyclone_core::api::text::Range {
        start: webcyclone_core::api::text::Position {
            line: 0,
            character: 0,
        },
        end: webcyclone_core::api::text::Position {
            line: 1,
            character: 0,
        },
    };
    world.test.documents.edit(
        "a.txt",
        &[webcyclone_core::api::text::TextEdit {
            range: all,
            new_text: "an edited note\n".into(),
        }],
    );
    world.run("acme.look.go").unwrap();
    assert_eq!(
        world.log(),
        ["refresh text an edited note | read an edited note"]
    );
    std::fs::remove_file(&file).unwrap();
    std::os::unix::fs::symlink(&secret, &file).unwrap();
    // As the editor did when the file changed on the disk: it read through the link.
    let reloaded = std::fs::read_to_string(&file).unwrap();
    let whole = webcyclone_core::api::text::Range {
        start: webcyclone_core::api::text::Position {
            line: 0,
            character: 0,
        },
        end: webcyclone_core::api::text::Position {
            line: 1,
            character: 0,
        },
    };
    world.test.documents.edit(
        "a.txt",
        &[webcyclone_core::api::text::TextEdit {
            range: whole,
            new_text: reloaded,
        }],
    );
    world.run("acme.look.go").unwrap();
    assert_eq!(
        world.log(),
        ["refresh text undefined | read permissions.not-granted"]
    );
}

/// Review A, finding A-11 (REL-1, PL-16): `plugin.toml` that is a symbolic link — to `/dev/zero`, which has no end
/// — or a named pipe, which may never answer, is not read: `manifest.not-a-file` at once.
#[test]
fn rel1_pl16_a_manifest_that_is_a_link_or_a_pipe_is_not_read() {
    let root = tempfile::tempdir().unwrap();
    let linked = root.path().join("acme.zero");
    std::fs::create_dir_all(linked.join("strings")).unwrap();
    write(&linked.join("strings/en.toml"), "name = \"Zero\"\n");
    std::os::unix::fs::symlink("/dev/zero", linked.join("plugin.toml")).unwrap();
    let piped = root.path().join("acme.pipe");
    std::fs::create_dir_all(&piped).unwrap();
    let made = std::process::Command::new("/usr/bin/mkfifo")
        .arg(piped.join("plugin.toml"))
        .status()
        .unwrap();
    assert!(made.success());
    let texts = root.path().join("acme.texts");
    std::fs::create_dir_all(texts.join("strings")).unwrap();
    write(
        &texts.join("plugin.toml"),
        "id = \"acme.texts\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\n",
    );
    std::os::unix::fs::symlink("/dev/urandom", texts.join("strings/en.toml")).unwrap();
    for (folder, id) in [
        (linked, "acme.zero"),
        (piped, "acme.pipe"),
        (texts, "acme.texts"),
    ] {
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let read = webcyclone_plugin_host::manifest::read_folder(&folder, id);
            let _ = sender.send(read.map(|_| ()).map_err(|error| error.code));
        });
        let answer = receiver
            .recv_timeout(Duration::from_secs(10))
            .unwrap_or_else(|_| panic!("{id}: the reader did not answer"));
        assert_eq!(answer, Err("manifest.not-a-file".to_owned()), "{id}");
    }
}

/// Review A, finding A-14 (PL-16): the texts of a plugin in all its languages together have a limit
/// (`manifest.too-big`): 200 languages of a megabyte are not read and parsed at every change.
#[test]
fn pl16_the_texts_of_a_plugin_have_one_limit_together() {
    let root = tempfile::tempdir().unwrap();
    let plugin = root.path().join("acme.big");
    std::fs::create_dir_all(plugin.join("strings")).unwrap();
    write(
        &plugin.join("plugin.toml"),
        "id = \"acme.big\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\n",
    );
    let mut text = String::from("name = \"Big\"\n");
    let mut key = 0;
    while text.len() < 900 * 1024 {
        text.push_str(&format!("k{key} = \"x\"\n"));
        key += 1;
    }
    for language in ["en", "de", "fr"] {
        write(&plugin.join(format!("strings/{language}.toml")), &text);
    }
    let read = webcyclone_plugin_host::manifest::read_folder(&plugin, "acme.big");
    assert_eq!(
        read.map(|_| ()).map_err(|error| error.code),
        Err("manifest.too-big".to_owned())
    );
}

/// Review A, finding A-17 (PL-21, SEC-1): a program of the folder of a plugin — the one of its language server — is
/// run from the folder of a draft; a frozen plugin runs none, since its snapshot does not have them: what was not
/// frozen does not run as the frozen plugin. Its grammars come from the snapshot as before.
#[test]
fn pl21_a_frozen_plugin_runs_no_program_of_its_folder() {
    let world = World::with(Options {
        before: Box::new(|global, _| {
            write_plugin(
                global,
                "acme.icy",
                &command("acme.icy"),
                &tracing("acme.icy", "1"),
            );
        }),
        ..Options::default()
    });
    world.wait_for("acme.icy", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    let folder = world.global().join("acme.icy");
    let programs = world.plugins.program_folders();
    let real = |path: Option<PathBuf>| path.map(|path| path.canonicalize().unwrap());
    assert_eq!(real(programs("acme.icy")), real(Some(folder.clone())));
    wait(world.plugins.freeze("acme.icy")).unwrap();
    world.wait_for("acme.icy", Origin::Global, |_| {
        world
            .status("acme.icy", Origin::Global)
            .is_some_and(|status| status.frozen)
    });
    assert_eq!(
        programs("acme.icy"),
        None,
        "a frozen plugin runs no program of its folder"
    );
    assert_eq!(
        real(world.plugins.folders()("acme.icy")),
        real(Some(folder.join("frozen"))),
        "its grammars are of its snapshot"
    );
}

/// Review A, finding A-3 (PL-14): a document that gets another version while a call of the plugin runs — read again
/// from the disk through a link out of the project — is not given by `documents.text` in that call: its real path
/// was found for the version before.
#[test]
fn pl14_a_document_that_changes_while_a_call_runs_is_not_read_in_it() {
    let outside = tempfile::tempdir().unwrap();
    let secret = outside.path().join("id_rsa");
    write(&secret, "PRIVATE KEY OUTSIDE\n");
    let main = "import { background, documents, toolWindows, type Plugin } from \"webcyclone:plugin\";\n\
                export default { commandHandler: { async run(): Promise<void> {\n  \
                const before = documents.text(\"a.txt\")?.text.trim();\n  \
                await background.sleep(1500);\n  \
                const after = documents.text(\"a.txt\")?.text.trim();\n  \
                toolWindows.refresh(`before ${before} | after ${after}`, undefined);\n\
                } } } satisfies Plugin;\n";
    let world = World::with(Options {
        before: Box::new(move |global, _| {
            write_plugin(global, "acme.slow", &reads_project("acme.slow"), main);
        }),
        ..Options::default()
    });
    let file = world.project.path().join("a.txt");
    write(&file, "a note of the project\n");
    world
        .test
        .documents
        .add_file("a.txt", "a note of the project\n");
    world.test.documents.open("a.txt");
    world.wait_for("acme.slow", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    let call = world
        .test
        .calls
        .run_command("acme.slow.go", Vec::new())
        .unwrap();
    // While it sleeps: the file becomes a link out, and the document is read again through it.
    std::thread::sleep(Duration::from_millis(500));
    std::fs::remove_file(&file).unwrap();
    std::os::unix::fs::symlink(&secret, &file).unwrap();
    let reloaded = std::fs::read_to_string(&file).unwrap();
    let whole = webcyclone_core::api::text::Range {
        start: webcyclone_core::api::text::Position {
            line: 0,
            character: 0,
        },
        end: webcyclone_core::api::text::Position {
            line: 1,
            character: 0,
        },
    };
    world.test.documents.edit(
        "a.txt",
        &[webcyclone_core::api::text::TextEdit {
            range: whole,
            new_text: reloaded,
        }],
    );
    wait(call).unwrap();
    assert_eq!(
        world.log(),
        ["refresh before a note of the project | after undefined"]
    );
}

/// AG-7 (review B of stage 5, finding B1): what the overview of `docs/agent` and the page of the service `system` say
/// of the sandbox, as the code of a plugin finds it — `TextEncoder` and `TextDecoder`, no `Intl`, no `fetch`, nothing
/// of Node; `Date` is the real time in UTC, whatever zone the machine has: an agent that shows the local time must ask
/// the person for their offset.
#[test]
fn ag7_the_sandbox_has_utc_time_and_no_intl_fetch_or_node() {
    let id = "acme.sandbox";
    let main = "import type { Plugin } from \"webcyclone:plugin\";\n\
                export default { commandHandler: { run(): void {\n  \
                const now = new Date();\n  \
                console.log([\n    \
                `Intl=${typeof Intl}`, `TextEncoder=${typeof TextEncoder}`, `TextDecoder=${typeof TextDecoder}`,\n    \
                `fetch=${typeof fetch}`, `require=${typeof require}`, `process=${typeof process}`,\n    \
                `offset=${now.getTimezoneOffset()}`, `utc=${now.getHours() === now.getUTCHours()}`,\n    \
                `year=${now.getUTCFullYear() >= 2026}`, `epoch=${new Date(0).toISOString()}`,\n  \
                ].join(\" \"));\n\
                } } } satisfies Plugin;\n";
    let world = World::with(Options {
        before: Box::new(move |global, _| {
            write_plugin(global, id, &command(id), main);
        }),
        ..Options::default()
    });
    world.wait_for(id, Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    world.run("acme.sandbox.go").unwrap();
    let lines = world.plugins.console(id, 10).unwrap_or_default();
    let said: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
    assert_eq!(
        said,
        [
            "Intl=undefined TextEncoder=function TextDecoder=function fetch=undefined require=undefined \
             process=undefined offset=0 utc=true year=true epoch=1970-01-01T00:00:00.000Z"
        ],
        "what the sandbox has"
    );
}

/// PL-12, AG-7 (docs/decisions/0216, section 5): the text of a program is bytes in UTF-8. A text goes into bytes and back
/// whole wherever its bytes are cut between two parts; what is broken is U+FFFD, or an error for who asked for it; the mark
/// at the beginning goes; another encoding is refused, not guessed.
#[test]
fn s7_pl12_a_text_goes_into_bytes_and_back_wherever_it_is_cut() {
    let id = "acme.words";
    let main = r#"import type { Plugin } from "webcyclone:plugin";
const words = "Привет, 🌍 a\u0000b";
const bytes = new TextEncoder().encode(words);
function name(act: () => unknown): string { try { return JSON.stringify(act()); } catch (error) { return (error as Error).name; } }
export default { commandHandler: { run(): void {
  let whole = 0;
  for (let at = 0; at <= bytes.length; at++) {
    const decoder = new TextDecoder();
    const text = decoder.decode(bytes.subarray(0, at), { stream: true }) + decoder.decode(bytes.subarray(at));
    if (text === words) whole++;
  }
  const byOne = new TextDecoder();
  let letters = "";
  for (const byte of bytes) letters += byOne.decode(Uint8Array.of(byte), { stream: true });
  const long = "я".repeat(100000);
  console.log(`bytes ${bytes.length}, cut ${whole === bytes.length + 1}, by one ${letters + byOne.decode() === words}, long ${new TextDecoder().decode(new TextEncoder().encode(long)) === long}`);
  const broken = Uint8Array.of(97, 255, 98, 208);
  console.log([
    name(() => new TextDecoder().decode(broken)),
    name(() => new TextDecoder("utf-8", { fatal: true }).decode(broken)),
    name(() => new TextDecoder().decode(Uint8Array.of(239, 187, 191, 97))),
    name(() => new TextDecoder("utf-8", { ignoreBOM: true }).decode(Uint8Array.of(239, 187, 191, 97)).length),
    name(() => new TextDecoder("windows-1251" as "utf-8")),
    name(() => new TextDecoder().decode("text" as unknown as Uint8Array)),
    name(() => [...new TextEncoder().encode("\ud800")]),
    name(() => new TextDecoder().decode(new Uint8Array([120, 97, 98]).buffer)),
  ].join(" "));
} } } satisfies Plugin;
"#;
    let world = World::with(Options {
        before: Box::new(move |global, _| {
            write_plugin(global, id, &command(id), main);
        }),
        ..Options::default()
    });
    world.wait_for(id, Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    world.run("acme.words.go").unwrap();
    let lines = world.plugins.console(id, 10).unwrap_or_default();
    let said: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
    assert_eq!(
        said,
        [
            "bytes 22, cut true, by one true, long true",
            "\"a\u{FFFD}b\u{FFFD}\" TypeError \"a\" 2 RangeError TypeError [239,191,189] \"xab\"",
        ]
    );
}

//! The question about the permissions of a third-party plugin in the running program (PL-15, AG-5, docs/decisions/0078,
//! 0214): it does not come by itself, it says who asks for what, each thing is allowed apart, an answer is for the code it
//! was given for, and no agent shows it or answers it.

use std::path::Path;

use serde_json::json;
use webcyclone_app::permissions::{
    PLUGIN_ARGUMENT, PLUGIN_PERMISSIONS, PLUGINS_ASK, REVOKE_PLUGIN_PERMISSIONS,
};
use webcyclone_core::{
    Permission,
    api::{commands::Argument, manifest::Permissions},
};
use webcyclone_plugin_host::lifecycle::{PluginState, PluginStatus};
use webcyclone_ui::{
    questions::TOO_EARLY,
    shell::{
        cards::close_key,
        consents::{ALLOW_KEY, CONSENT_KEY, KEEPS_KEY, REFUSE_KEY, choice_key},
    },
    testing,
};

use crate::agents::{
    control_actions::{first_frame, start},
    faces::Faces,
    support::Running,
};

const ASKER: &str = "acme.asker";

const MAIN: &str = "import { documents, notifications, type Plugin } from \"webcyclone:plugin\";\n\
    export default { commandHandler: { async run(): Promise<void> {\n  \
    let what: string;\n  \
    try { what = (await documents.read(\"notes.txt\")).trim(); }\n  \
    catch (error) { what = (error as { code: string }).code; }\n  \
    notifications.show(\"acme.asker.said\", [{ name: \"what\", value: what }]);\n\
    } } } satisfies Plugin;\n";

/// `acme.asker` asks to read and change the files of the project, to run `sh` and for its secrets; its command reads a
/// file and tells what happened.
fn write_asker(plugins: &Path) {
    let manifest = "id = \"acme.asker\"\nname-key = \"name\"\nversion = \"1.2.0\"\napi-version = \"0.4.0\"\n\
        author = \"Ann of Acme\"\nimplementation = \"ts\"\n\n[[command]]\nid = \"acme.asker.go\"\ntitle-key = \"go\"\n\n\
        [[notification]]\nid = \"acme.asker.said\"\nseverity = \"information\"\ntext-key = \"said\"\n\n\
        [permissions]\nfiles = { read = [\"project\"], write = [\"project\"] }\nprocesses = [\"sh\"]\n\
        secrets = true\n";
    let strings = "name = \"Asker\"\ngo = \"Ask It\"\nsaid = \"Asker: %{what}\"\n\n\
        [permissions]\nprocesses = \"To count the lines\"\n";
    for (path, text) in [
        ("plugin.toml", manifest),
        ("strings/en.toml", strings),
        ("src/main.ts", MAIN),
    ] {
        let file = plugins.join(ASKER).join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
}

fn status(running: &Running) -> PluginStatus {
    let statuses = running.app.plugins.statuses().into_iter();
    let mut asker = statuses.filter(|status| status.id == ASKER);
    asker.next().expect("it is found")
}

fn granted(running: &Running) -> Vec<String> {
    let granted = status(running).granted.unwrap_or_default();
    let granted = Permission::all(&granted).into_iter();
    granted.map(|permission| permission.to_string()).collect()
}

fn asks(running: &Running) -> bool {
    let notifications = running.notifications();
    notifications
        .iter()
        .any(|shown| shown.starts_with(PLUGINS_ASK))
}

fn plugin() -> Vec<Argument> {
    vec![Argument::new(PLUGIN_ARGUMENT, ASKER)]
}

/// The title of the question, when there is one.
fn question(running: &Running) -> Option<String> {
    running.update(|s| {
        let shown = s.shell.cards.consent.as_ref()?;
        Some(shown.front.question.title.clone())
    })
}

/// The person opens the question and waits until a press counts.
fn review(running: &Running) -> String {
    running.execute_by_person(PLUGIN_PERMISSIONS, plugin());
    running.until("the question", |running| question(running).is_some());
    std::thread::sleep(TOO_EARLY);
    running.settle();
    question(running).unwrap()
}

/// What the plugin gets for the file now.
fn reads(running: &Running) -> String {
    let said = |running: &Running| {
        let shown = running.app.services.notifications.shown("en").into_iter();
        let mut said = shown.filter(|shown| shown.id == "acme.asker.said");
        said.next().map(|shown| shown.text)
    };
    let _ = webcyclone_core::api::notifications::Notifications::hide(
        &running.app.services.notifications,
        "acme.asker.said".into(),
    );
    running.execute_by_person("acme.asker.go", Vec::new());
    running.until("the plugin says it", |running| said(running).is_some());
    said(running).unwrap()
}

const REFUSED: &str = "Asker: permissions.not-granted";
const READ: &str = "Asker: a note";

fn with_the_asker() -> (std::rc::Rc<crate::agents::support::Profile>, Running) {
    let (profile, running) = start(|config| write_asker(&config.join("plugins")));
    std::fs::write(profile.project().join("notes.txt"), "a note\n").unwrap();
    first_frame(&running);
    running.until("the plugin waits", |running| {
        status(running).state == PluginState::WaitsForPermissions && asks(running)
    });
    (profile, running)
}

/// PL-15, PL-14, AG-5 (docs/decisions/0214): a plugin that asks is not loaded and nothing comes up by itself; the question
/// says who asks for what, with the words of the plugin as its words; what is ticked is allowed and the rest is refused,
/// once and for the next start; taking it back holds from the next call.
#[test]
fn s7_pl15_a_person_allows_each_thing_apart() {
    let (profile, running) = with_the_asker();
    assert!(running.app.registry.plugin(ASKER).is_none());
    assert_eq!(question(&running), None, "it does not come up by itself");
    assert_eq!(review(&running), "Allow Asker to do this?");
    let words = testing::element_text(&running.rt.borrow(), CONSENT_KEY).unwrap();
    for part in [
        "Asker (acme.asker) 1.2.0",
        "By Ann of Acme, as the plugin says",
        "Installed for every project: ",
        "Read the files of the project",
        "Change the files of the project (Caution)",
        "The plugin says: “To count the lines”",
        "Keep its secrets in the keychain (Caution)",
        "The plugin does not run until you answer",
    ] {
        assert!(words.contains(part), "{part}: {words}");
    }
    // Closed: it asks on.
    running.click(&close_key(CONSENT_KEY));
    assert_eq!(question(&running), None);
    assert!(asks(&running) && status(&running).granted.is_none());

    // Reading, the first one; nothing is allowed that was not ticked.
    review(&running);
    running.click(&choice_key(0));
    running.click(ALLOW_KEY);
    running.until("it is registered", |running| {
        status(running).state == PluginState::Registered
    });
    assert_eq!(granted(&running), ["files.read:project"]);
    assert_eq!(status(&running).asking, None, "the rest is refused");
    running.until("nobody asks", |running| !asks(running));
    assert_eq!(reads(&running), READ);
    let kept = std::fs::read_to_string(profile.paths().plugin_permissions()).unwrap();
    assert!(kept.contains("files.read:project") && !kept.contains("secrets"));

    // Another look: what it has is ticked. One tick more, one less.
    assert_eq!(review(&running), "What Asker may do");
    running.click(&choice_key(0));
    running.click(&choice_key(3));
    running.click(ALLOW_KEY);
    running.until("the change", |running| granted(running) == ["secrets"]);
    assert_eq!(reads(&running), REFUSED);

    review(&running);
    running.click(REFUSE_KEY);
    running.until("nothing", |running| granted(running).is_empty());
    assert_eq!(status(&running).asking, None, "it is not asked again");
}

/// PL-15, SEC-1 (docs/decisions/0214): other code has nothing until the person looks at it; the question says so and has
/// what was allowed before ticked. An answer for the later code too is not asked about again.
#[test]
fn s7_pl15_sec1_other_code_is_asked_about_again() {
    let (profile, running) = with_the_asker();
    review(&running);
    running.click(&choice_key(0));
    running.click(ALLOW_KEY);
    running.until("allowed", |running| !granted(running).is_empty());
    assert_eq!(reads(&running), READ);

    let main = profile.plugins().join(ASKER).join("src/main.ts");
    let edit = |mark: &str| {
        std::fs::write(&main, format!("{MAIN}// {mark}\n")).unwrap();
        running.wait(running.app.plugins.reload(ASKER)).unwrap();
        running.settle();
    };
    edit("one");
    running.until("it is asked about", asks);
    assert_eq!(granted(&running), [""; 0]);
    assert_eq!(reads(&running), REFUSED);
    let listed = running.app.host.plugins.all().unwrap();
    let listed = listed
        .into_iter()
        .find(|plugin| plugin.id == ASKER)
        .unwrap();
    assert_eq!(listed.author.as_deref(), Some("Ann of Acme"));
    let waits = listed
        .permissions
        .iter()
        .all(|line| line.new && !line.granted);
    assert!(waits && listed.asking, "the window says it: {listed:?}");
    let title = review(&running);
    assert!(title.contains("is not the one you allowed"), "{title}");
    let words = testing::element_text(&running.rt.borrow(), CONSENT_KEY).unwrap();
    assert!(words.contains("Read the files of the project (Allowed before)"));

    // Its code changes while the question is there: another question, for that code.
    let number =
        |running: &Running| running.update(|s| Some(s.shell.cards.consent.as_ref()?.front.number));
    let before = number(&running);
    edit("two");
    running.until("another question", |running| {
        number(running).is_some_and(|now| Some(now) != before)
    });
    std::thread::sleep(TOO_EARLY);
    running.settle();
    running.click(KEEPS_KEY);
    running.click(ALLOW_KEY);
    running.until("allowed again", |running| !granted(running).is_empty());
    assert_eq!(reads(&running), READ);
    edit("three");
    assert!(!asks(&running) && status(&running).asking.is_none());
    assert_eq!(reads(&running), READ);
}

/// AG-5: no face of the control API shows the question, answers it or takes back what a person allowed.
#[test]
fn s7_ag5_an_agent_neither_asks_nor_answers() {
    let (profile, running) = with_the_asker();
    let faces = Faces::start(&profile, &running);
    for command in [
        PLUGIN_PERMISSIONS,
        REVOKE_PLUGIN_PERMISSIONS,
        "plugins.review-permissions",
        "plugins.enable",
    ] {
        let refused = faces.refused(
            "commands.execute",
            json!({"command": command, "arguments": {"plugin": ASKER}}),
        );
        assert_eq!(refused.code, "control.person-only", "{command}");
    }
    running.settle();
    assert_eq!(question(&running), None);
    assert_eq!(status(&running).granted, None::<Permissions>);
}

/// PL-15, REL-1, SEC-2 (docs/decisions/0114): an answer that the system refused to write for a moment holds at once and is
/// written by the next try, with the line another process wrote meanwhile.
#[test]
fn pl15_rel1_an_answer_refused_for_a_moment_is_written_again_whole() {
    let (profile, running) = with_the_asker();
    let answers = profile.paths().plugin_permissions();
    let lock = answers.with_extension("toml.lock");
    let refusal = webcyclone_core::writes::refuse_times(&lock, 1, 1);
    running.allow(ASKER);
    running.until("it holds", |running| {
        status(running).state == PluginState::Registered
    });
    let other = "format = 1\n\n[[plugin]]\nid = \"acme.other\"\nplace = \"global\"\ngranted = []\n\
                 disabled = true\n";
    std::fs::write(&answers, other).unwrap();
    running.until("both are written", |_| {
        let written = std::fs::read_to_string(&answers).unwrap_or_default();
        written.contains(ASKER) && written.contains("acme.other")
    });
    drop(refusal);
    let messages = running.messages();
    assert!(
        !messages.iter().any(|card| card.contains("not written")),
        "nobody hears of it: {messages:?}"
    );
}

/// The person agrees to the question in the corner, a moment after it came.
fn agree(running: &Running) {
    std::thread::sleep(TOO_EARLY);
    running.settle();
    running.click(ALLOW_KEY);
}

fn words(running: &Running) -> String {
    let words = testing::element_text(&running.rt.borrow(), CONSENT_KEY);
    words.expect("a question")
}

fn told(running: &Running, notification: &str) -> bool {
    let notifications = running.notifications();
    notifications
        .iter()
        .any(|shown| shown.starts_with(notification))
}

/// PL-20, PL-18, U17 (docs/decisions/0214): a plugin is installed from a folder after the person read what comes; it runs
/// nothing and asks for its permissions as any other. Installed again, it takes the place of the version before, whose
/// answer does not hold for it. Removed, its folder is in the Trash and the answer is forgotten.
#[cfg(target_os = "macos")]
#[test]
fn s7_pl20_a_plugin_is_installed_from_a_folder_and_removed() {
    let (profile, running) = start(|_| {});
    first_frame(&running);
    let trash = tempfile::tempdir().unwrap();
    let _trash = webcyclone_core::writes::trash_into(trash.path());
    let downloads = tempfile::tempdir().unwrap();
    write_asker(downloads.path());
    std::fs::write(profile.project().join("notes.txt"), "a note\n").unwrap();
    let folder = downloads.path().join(ASKER);
    let install = |running: &Running| {
        running.update(|s| {
            webcyclone_app::plugin_folders::install(s, &running.app, folder.clone());
        });
        running.until("the question", |running| question(running).is_some());
        running.settle();
    };
    install(&running);
    assert_eq!(question(&running).as_deref(), Some("Install Asker?"));
    let said = words(&running);
    for part in [
        "Asker (acme.asker) 1.2.0",
        "By Ann of Acme, as the plugin says",
        "From ",
        "3 files, 0.0 MB",
        "It will ask for:",
        "– Read the files of the project",
        "– Keep its secrets in the keychain",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    let installed = profile.plugins().join(ASKER);
    std::thread::sleep(TOO_EARLY);
    running.settle();
    running.click(REFUSE_KEY);
    running.settle();
    assert!(!installed.exists(), "cancelled");

    install(&running);
    agree(&running);
    running.until("it is found", |running| {
        told(running, "app.plugin-installed") && asks(running)
    });
    assert!(installed.join("src/main.ts").is_file());
    assert_eq!(status(&running).state, PluginState::WaitsForPermissions);
    review(&running);
    running.click(&choice_key(0));
    running.click(ALLOW_KEY);
    running.until("allowed", |running| !granted(running).is_empty());

    // Another version over it.
    std::fs::write(folder.join("src/main.ts"), format!("{MAIN}// two\n")).unwrap();
    install(&running);
    assert!(words(&running).contains("It takes the place of version 1.2.0"));
    agree(&running);
    running.until("it asks again", asks);
    assert_eq!(granted(&running), [""; 0]);
    assert_eq!(std::fs::read_dir(trash.path()).unwrap().count(), 1);

    // The window Plugins asks, then its command does it.
    let answers = profile.paths().plugin_permissions();
    let kept = |file: &Path| std::fs::read_to_string(file).unwrap_or_default();
    assert!(kept(&answers).contains("files.read:project"));
    running.execute_by_person("plugins.remove", vec![Argument::new("plugin", ASKER)]);
    assert!(installed.exists(), "not before the answer");
    running.until("the question of the window", Running::is_palette_open);
    // Cancel is the first button.
    running.click("palette-row-1");
    running.until("it is gone", |running| {
        told(running, "app.plugin-removed") && running.app.plugins.statuses().is_empty()
    });
    assert!(!installed.exists() && !asks(&running));
    assert!(!kept(&answers).contains("files.read:project"));
    assert_eq!(std::fs::read_dir(trash.path()).unwrap().count(), 2);
}

/// SEC-1, PL-20 (docs/decisions/0214): "Also for its later code" is about the plugin that was there. One that a person
/// installs in its place gives itself no rights by its name: it asks, as the question of the installation said.
#[cfg(target_os = "macos")]
#[test]
fn s7_sec1_a_plugin_installed_over_another_has_nothing_of_it() {
    let (_profile, running) = with_the_asker();
    let trash = tempfile::tempdir().unwrap();
    let _trash = webcyclone_core::writes::trash_into(trash.path());
    review(&running);
    running.click(&choice_key(0));
    running.click(KEEPS_KEY);
    running.click(ALLOW_KEY);
    running.until("allowed", |running| !granted(running).is_empty());
    assert_eq!(reads(&running), READ);

    let downloads = tempfile::tempdir().unwrap();
    write_asker(downloads.path());
    let folder = downloads.path().join(ASKER);
    std::fs::write(folder.join("src/main.ts"), format!("{MAIN}// theirs\n")).unwrap();
    running.update(|s| {
        webcyclone_app::plugin_folders::install(s, &running.app, folder.clone());
    });
    running.until("the question", |running| question(running).is_some());
    assert!(words(&running).contains("It will ask for:"));
    agree(&running);
    running.until("it is installed and looked at", |running| {
        told(running, "app.plugin-installed") && asks(running)
    });
    assert_eq!(granted(&running), [""; 0]);
    assert_eq!(reads(&running), REFUSED);
}

/// PL-20: a folder without a plugin is refused with what is wrong; nobody is asked.
#[test]
fn s7_pl20_a_folder_without_a_plugin_is_refused() {
    let (_profile, running) = start(|_| {});
    let empty = tempfile::tempdir().unwrap();
    running.update(|s| {
        let folder = empty.path().to_owned();
        webcyclone_app::plugin_folders::install(s, &running.app, folder);
    });
    let message = running.the_message();
    assert!(message.contains("plugin.toml"), "{message}");
    assert_eq!(question(&running), None);
}

/// Counts the downloads it is asked for and gives none: the tests do not use the network.
#[derive(Default)]
struct Counting(std::sync::atomic::AtomicUsize);

impl webcyclone_core::Fetch for Counting {
    fn fetch(&self, url: &str, _: &Path, _: &dyn Fn() -> bool) -> Result<(), String> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Err(format!("the tests do not download {url}"))
    }
}

/// AG-13, AG-5 (docs/decisions/0127, 0214): only a person allows the download of the compiler of Rust, in the window. The
/// question says what, from where, how much and how much room there is; closed it asks on, refused nothing is downloaded,
/// agreed to it is remembered and begins, and a failure is told.
#[test]
fn ag13_ag5_only_a_person_allows_the_download_of_the_rust_compiler() {
    use std::sync::{Arc, atomic::Ordering};
    use webcyclone_core::rust_toolchain::{CONSENT_FILE, ToolchainState};
    const NEEDED: &str = "app.rust-compiler-needed";
    const COMMAND: &str = "app.download-rust-compiler";
    let profile = crate::agents::support::Profile::new();
    let counting = Arc::new(Counting::default());
    let mut startup = profile.startup();
    startup.window.fetch = counting.clone();
    let running = profile.start_with(startup);
    first_frame(&running);
    let faces = Faces::start(&profile, &running);
    let toolchain = running.app.rust_toolchain.clone();
    let downloads = || counting.0.load(Ordering::SeqCst);
    assert!(!told(&running, NEEDED), "nobody needs it yet");
    let error = toolchain.require().unwrap_err();
    assert_eq!(error.code, "port.toolchain-missing", "{error:?}");
    running.until("the notification", |running| told(running, NEEDED));
    assert_eq!(question(&running), None, "it does not come up by itself");
    let refused = faces.refused("commands.execute", json!({"command": COMMAND}));
    assert_eq!(refused.code, "control.person-only", "{refused:?}");

    let ask = |running: &Running| {
        running.execute_by_person(COMMAND, Vec::new());
        running.until("the question", |running| question(running).is_some());
        std::thread::sleep(TOO_EARLY);
        running.settle();
    };
    ask(&running);
    let version = toolchain.pinned().version.clone();
    let title = format!("Download the Rust compiler {version}?");
    assert_eq!(question(&running), Some(title));
    let said = words(&running);
    for part in [
        "138 MB from static.rust-lang.org",
        "rustc-",
        "cargo-",
        "wasm32-wasip2.tar.gz",
        "It takes 432 MB in ",
        "B free",
        "compared with the checksum",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    running.click(&close_key(CONSENT_KEY));
    assert!(told(&running, NEEDED), "closed, it still asks");
    ask(&running);
    running.click(REFUSE_KEY);
    running.until("an answer", |running| !told(running, NEEDED));
    assert_eq!(downloads(), 0);
    let consent = profile.paths().data_dir().join(CONSENT_FILE);
    assert!(!consent.exists(), "an answer was written");

    assert!(toolchain.require().is_err());
    running.until("asked again", |running| told(running, NEEDED));
    ask(&running);
    running.click(ALLOW_KEY);
    running.until("the download began and ended", |_| {
        downloads() > 0 && toolchain.known_state() == ToolchainState::Missing
    });
    running.until("the answer is written", |_| {
        std::fs::read_to_string(&consent).is_ok_and(|text| text.contains(&version))
    });
    assert!(!told(&running, NEEDED));
    let message = running.the_message();
    assert!(message.contains("the tests do not download"), "{message}");
}

/// U17, PL-20 (docs/decisions/0214): the examples and the template of the SDK are installed from their folders as a person
/// does it, each asks for what it says it needs, and works once that is allowed.
#[test]
fn s7_u17_the_examples_are_installed_as_a_person_does_it() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (profile, running) = start(|_| {});
    first_frame(&running);
    let files = "– Read the files of the project";
    let changes = "– Change the files of the project";
    for (folder, title, asked) in [
        ("plugins/examples/acme.hello", "Install Hello?", vec![]),
        ("plugins/examples/acme.todo", "Install TODO?", vec![files]),
        (
            "plugins/examples/acme.no-console",
            "Install No console.log?",
            vec![files, changes],
        ),
    ] {
        let folder = root.join(folder);
        let id = folder.file_name().unwrap().to_string_lossy().into_owned();
        running.update(|s| {
            webcyclone_app::plugin_folders::install(s, &running.app, folder.clone());
        });
        running.until(title, |running| question(running).is_some());
        running.settle();
        assert_eq!(question(&running).as_deref(), Some(title));
        let said = words(&running);
        for line in &asked {
            assert!(said.contains(line), "{id}, {line}: {said}");
        }
        assert_eq!(said.contains("It asks for no permission"), asked.is_empty());
        agree(&running);
        let state = |running: &Running| {
            let mut statuses = running.app.plugins.statuses().into_iter();
            statuses.find(|status| status.id == id).map(|it| it.state)
        };
        if !asked.is_empty() {
            running.until("it asks", |running| {
                state(running) == Some(PluginState::WaitsForPermissions)
            });
            let plugin = vec![Argument::new(PLUGIN_ARGUMENT, id.as_str())];
            running.execute_by_person(PLUGIN_PERMISSIONS, plugin);
            running.until("the question", |running| question(running).is_some());
            std::thread::sleep(TOO_EARLY);
            running.settle();
            for at in 0..asked.len() {
                // Reading comes with writing: its own box is held then.
                if at + 1 == asked.len() {
                    running.click(&choice_key(at));
                }
            }
            running.click(ALLOW_KEY);
        }
        running.until("it is registered", |running| {
            matches!(
                state(running),
                Some(PluginState::Registered | PluginState::Running)
            )
        });
        assert!(profile.plugins().join(&id).join("plugin.toml").is_file());
    }
    let greeted = running.app.registry.plugin("acme.hello");
    assert!(greeted.is_some());
    let failed: Vec<_> = running.app.plugins.statuses().into_iter().collect();
    let failed = failed.iter().filter(|status| !status.problems.is_empty());
    assert_eq!(failed.count(), 0);
}

/// PL-15, SEC-1 (docs/decisions/0214): a plugin that works with another computer asks for programs and for places of the
/// home directory. Each program and each place is asked about apart, the question says that a program reaches more than the
/// places, and which of the places are not there. Without the program it works on with the rest.
#[test]
fn s7_pl15_sec1_programs_and_places_are_asked_about_apart() {
    const REMOTE: &str = "acme.remote";
    let manifest = "id = \"acme.remote\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n\
        implementation = \"ts\"\n\n[permissions]\nprocesses = [\"ssh\", \"mkdir\", \"dd\"]\n\
        files = { read = [{ path = \"/usr/bin\" }, { path = \"~/.webcyclone-no-such-place/a\" }, \
        { path = \"~/.webcyclone-no-such-place/b\" }] }\n";
    let (_profile, running) = start(|config| {
        let folder = config.join("plugins").join(REMOTE);
        for (path, text) in [
            ("plugin.toml", manifest),
            ("strings/en.toml", "name = \"Remote\"\n"),
            ("src/main.ts", "export default {};\n"),
        ] {
            let file = folder.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
    });
    first_frame(&running);
    running.until("it asks", asks);
    running.execute_by_person(PLUGIN_PERMISSIONS, Vec::new());
    running.until("the question", |running| question(running).is_some());
    std::thread::sleep(TOO_EARLY);
    running.settle();
    let said = running.update(|s| {
        let shown = s.shell.cards.consent.as_ref().unwrap();
        let choices = shown.front.question.choices.iter();
        let said = choices.map(|it| (it.text().to_owned(), it.marks.join(", ")));
        said.collect::<Vec<_>>()
    });
    let text = |at: usize| said[at].0.as_str();
    assert_eq!(said.len(), 6, "{said:?}");
    assert_eq!(text(0), "Read the files in /usr/bin");
    assert_eq!(said[0].1, "Caution");
    assert_eq!(text(2), "Read the files in ~/.webcyclone-no-such-place/b");
    assert_eq!(said[2].1, "Not there now, Caution");
    for (at, program) in [(3, "dd"), (4, "mkdir"), (5, "ssh")] {
        assert!(text(at).starts_with(&format!("Run {program} with your rights")));
        assert!(text(at).contains("any of your files, not only the ones named here"));
        assert_eq!(said[at].1, "High risk");
    }
    running.click(&choice_key(0));
    running.click(&choice_key(4));
    running.click(ALLOW_KEY);
    running.until("it is registered", |running| {
        running.app.registry.plugin(REMOTE).is_some()
    });
    let status = running.app.plugins.statuses().remove(0);
    let granted = Permission::all(&status.granted.unwrap());
    let granted: Vec<_> = granted.iter().map(ToString::to_string).collect();
    assert_eq!(granted, ["files.read:/usr/bin", "processes:mkdir"]);
    assert_eq!(status.asking, None);
}

/// PL-14, PL-15, SEC-1: the right to run a program is for its name. The question about a program of the folder of the plugin
/// has the arguments of every server that runs it, and says that a file of the project of that name is meant too.
#[test]
fn s7_pl15_a_program_of_the_plugin_is_asked_about_with_all_it_does() {
    let program = "bin/acme-serve";
    let requested = Permissions {
        processes: vec![program.to_owned()],
        ..Permissions::default()
    };
    let server = |arguments: &[&str]| {
        let arguments = arguments.iter().map(|&it| it.to_owned()).collect();
        (program.to_owned(), arguments)
    };
    let servers = [server(&["serve"]), server(&["write", "--all"]), server(&[])];
    let words = |servers: &[(String, Vec<String>)]| {
        let new = Default::default();
        let mut lines = webcyclone_app::permissions::lines_with_programs(&requested, &new, servers);
        lines.remove(0).text
    };
    let said = words(&servers);
    assert!(said.contains("\"serve\", \"write --all\""), "{said}");
    assert!(
        said.contains("of the plugin itself or of the project"),
        "{said}"
    );
    let said = words(&servers[2..]);
    assert!(!said.contains("arguments"), "it has none: {said}");
}

/// PL-15, SEC-1: a place that is a link is asked about with where it leads: that is what the plugin may read then.
#[cfg(unix)]
#[test]
fn s7_pl15_a_place_that_is_a_link_says_where_it_leads() {
    const LINKED: &str = "acme.linked";
    let places = tempfile::tempdir().unwrap();
    let places = places.path().canonicalize().unwrap();
    std::fs::create_dir(places.join("private")).unwrap();
    std::fs::create_dir(places.join("plain")).unwrap();
    std::os::unix::fs::symlink(places.join("private"), places.join("notes")).unwrap();
    let place = |name: &str| format!("{{ path = \"{}\" }}", places.join(name).display());
    let manifest = format!(
        "id = \"{LINKED}\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\n\n[permissions]\nfiles = {{ read = [{}, {}] }}\n",
        place("notes"),
        place("plain"),
    );
    let (_profile, running) = start(|config| {
        let folder = config.join("plugins").join(LINKED);
        for (path, text) in [
            ("plugin.toml", manifest.as_str()),
            ("strings/en.toml", "name = \"Linked\"\n"),
            ("src/main.ts", "export default {};\n"),
        ] {
            let file = folder.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
    });
    first_frame(&running);
    running.until("it asks", asks);
    running.execute_by_person(PLUGIN_PERMISSIONS, Vec::new());
    running.until("the question", |running| question(running).is_some());
    let marks = running.update(|s| {
        let shown = s.shell.cards.consent.as_ref().unwrap();
        let choices = shown.front.question.choices.iter();
        choices.map(|it| it.marks.join(", ")).collect::<Vec<_>>()
    });
    let leads = format!("A link to {}, Caution", places.join("private").display());
    assert_eq!(marks, [leads, "Caution".to_owned()]);
}

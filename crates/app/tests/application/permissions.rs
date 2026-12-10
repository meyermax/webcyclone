//! PL-15, AG-5 (docs/decisions/0078): a third-party plugin that asks for permissions waits for a person; the
//! question does not jump up by itself — a notification with a button does — and says who asks and what for, the
//! dangerous lines marked; "Don't Allow" is the default and Return presses it, "Allow" is only a click or Tab to it
//! and Space; the answer holds from the next call, is kept in the data directory and is asked again only on
//! purpose; taking back is a command.

use std::time::Duration;

use gpui_kit::{TestAppContext, test::TestWindowExt as _};
use webcyclone_app::{
    PERMISSIONS_ALLOW_ID, PERMISSIONS_LINE_ID, PERMISSIONS_QUESTION_ID, PERMISSIONS_WHO_ID,
    PLUGIN_ARGUMENT, PLUGIN_PERMISSIONS, REVOKE_PLUGIN_PERMISSIONS,
};
use webcyclone_core::{
    GRANTS_FILE, Paths,
    api::{commands::Argument, manifest::Permissions},
};
use webcyclone_plugin_host::lifecycle::PluginState;

use crate::support::{Profile, Running};

/// The engine and the converter compiled once for the tests of a run.
fn cache() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("plugin-lifecycle-cache")
}

/// `<folder>/acme.asker`: it asks to read and change the files of the project, to run `sh` and for its secrets; its
/// command reads a file and tells what happened with a notification of its own.
fn write_asker(folder: &std::path::Path) {
    let plugin = folder.join("acme.asker");
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    std::fs::create_dir_all(plugin.join("strings")).unwrap();
    let manifest = "id = \"acme.asker\"\nname-key = \"name\"\nversion = \"1.2.0\"\napi-version = \"0.4.0\"\n\
                    implementation = \"ts\"\n\n[[command]]\nid = \"acme.asker.go\"\ntitle-key = \"go\"\n\n\
                    [[notification]]\nid = \"acme.asker.said\"\nseverity = \"information\"\ntext-key = \"said\"\n\n\
                    [permissions]\nfiles = { read = [\"project\"], write = [\"project\"] }\nprocesses = [\"sh\"]\n\
                    secrets = true\n";
    std::fs::write(plugin.join("plugin.toml"), manifest).unwrap();
    std::fs::write(
        plugin.join("strings/en.toml"),
        "name = \"Asker\"\ngo = \"Ask It\"\nsaid = \"Asker: %{what}\"\n",
    )
    .unwrap();
    let main = "import { documents, notifications, type Plugin } from \"webcyclone:plugin\";\n\
                export default { commandHandler: { async run(): Promise<void> {\n  \
                let what: string;\n  \
                try { what = (await documents.read(\"notes.txt\")).trim(); }\n  \
                catch (error) { what = (error as { code: string }).code; }\n  \
                notifications.show(\"acme.asker.said\", [{ name: \"what\", value: what }]);\n\
                } } } satisfies Plugin;\n";
    std::fs::write(plugin.join("src/main.ts"), main).unwrap();
}

fn notifications(running: &Running) -> Vec<String> {
    let shown = running.app.services.notifications.shown("en").into_iter();
    shown.map(|shown| shown.text).collect()
}

fn status_of(running: &Running) -> webcyclone_plugin_host::lifecycle::PluginStatus {
    let mut statuses = running.app.plugins.statuses().into_iter();
    statuses
        .rfind(|status| status.id == "acme.asker")
        .expect("found")
}

fn settle_until(running: &Running, done: impl Fn(&Running) -> bool) {
    for _ in 0..2000 {
        if done(running) {
            return;
        }
        running.settle();
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!(
        "not done in time: {:?}; notifications {:?}",
        running.app.plugins.statuses(),
        notifications(running)
    );
}

impl Running {
    /// The question about permissions, if it is open.
    fn permissions_question(&self) -> Option<String> {
        self.update(|window, _| {
            let question = window.try_find(PERMISSIONS_QUESTION_ID)?;
            Some(question.label().unwrap_or_default().to_owned())
        })
    }

    /// Who asks, and the lines of what it asks for, with their marks.
    pub(crate) fn permissions_lines(&self) -> (String, Vec<String>) {
        self.update(|window, _| {
            let who = window.try_find(PERMISSIONS_WHO_ID);
            let who = who
                .and_then(|who| who.label().map(str::to_owned))
                .unwrap_or_default();
            let lines = (0..20).map_while(|number| {
                let line = window.try_find(format!("{PERMISSIONS_LINE_ID}-{number}"))?;
                Some(line.label().unwrap_or_default().to_owned())
            });
            (who, lines.collect())
        })
    }

    fn click_allow(&self) {
        self.update(|window, cx| window.click(PERMISSIONS_ALLOW_ID, cx));
        self.settle();
    }
}

fn plugin(id: &str) -> Vec<Argument> {
    vec![Argument::new(PLUGIN_ARGUMENT, id)]
}

/// PL-15, PL-14: the first time it asks, the plugin is not loaded; the window says so with a notification and asks
/// nothing by itself; the question names the plugin and lists what it asks for, the dangerous lines marked; no key
/// typed while it appears allows — Return is "Don't Allow", remembered and not asked again; asked again on purpose,
/// Tab to "Allow" and Space allows, and the plugin reads the file; taken back, its next call is refused.
#[gpui_kit::test]
fn pl15_a_person_answers_in_the_window_and_only_on_purpose(cx: &mut TestAppContext) {
    let profile = Profile::new();
    write_asker(&profile.plugins());
    std::fs::write(profile.project().join("notes.txt"), "a note\n").unwrap();
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    let answers_file = startup
        .paths
        .as_ref()
        .map(Paths::plugin_permissions)
        .unwrap();
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    settle_until(&running, |running| {
        running
            .app
            .plugins
            .statuses()
            .iter()
            .any(|status| status.state == PluginState::WaitsForPermissions)
    });
    assert!(
        running.app.registry.plugin("acme.asker").is_none(),
        "not registered first"
    );
    settle_until(&running, |running| !notifications(running).is_empty());
    assert_eq!(
        notifications(&running),
        ["Plugins ask for permissions: Asker (acme.asker)"]
    );
    assert_eq!(
        running.permissions_question(),
        None,
        "it does not jump up by itself"
    );

    running.execute(PLUGIN_PERMISSIONS, Vec::new());
    assert_eq!(
        running.permissions_question().as_deref(),
        Some("Allow Asker to do this?"),
        "the button of the notification asks"
    );
    let (who, lines) = running.permissions_lines();
    assert_eq!(who, "Asker (acme.asker) 1.2.0");
    assert_eq!(
        lines,
        [
            "Read the files of the project (New)",
            "Change the files of the project (New, Caution)",
            "Run sh with your rights: it runs whatever the plugin passes to it (New, Caution)",
            "Keep its secrets in the keychain (New, Caution)",
        ]
    );
    // Keys that leave the question without an answer.
    for keys in ["space", "a b c", "escape"] {
        if running.permissions_question().is_none() {
            running.execute(PLUGIN_PERMISSIONS, Vec::new());
        }
        running.press(keys);
        assert_eq!(
            status_of(&running).state,
            PluginState::WaitsForPermissions,
            "{keys}"
        );
    }
    if running.permissions_question().is_some() {
        running.press("escape");
    }
    assert!(!answers_file.exists(), "no answer yet");

    // Return: "Don't Allow". The plugin runs with nothing, and the same request is not asked again.
    running.execute(PLUGIN_PERMISSIONS, Vec::new());
    running.press("enter");
    assert_eq!(running.permissions_question(), None);
    settle_until(&running, |running| {
        status_of(running).state == PluginState::Registered
    });
    assert_eq!(status_of(&running).asking, None, "not asked again");
    assert_eq!(status_of(&running).granted, Some(Permissions::default()));
    settle_until(&running, |running| notifications(running).is_empty());
    let kept = std::fs::read_to_string(&answers_file).unwrap();
    assert!(kept.contains("refused = "), "{kept}");
    assert!(
        !answers_file.starts_with(profile.plugins()),
        "not with the plugin"
    );

    // No key typed while the question appears allows: Return also when "Allow" has the focus.
    for keys in [
        "enter",
        "space",
        "tab space",
        "tab enter",
        "shift-tab enter",
        "cmd-enter",
        "tab tab enter",
    ] {
        running.execute(PLUGIN_PERMISSIONS, plugin("acme.asker"));
        assert!(
            running.permissions_question().is_some(),
            "{keys}: asked again on purpose"
        );
        running.press(keys);
        if running.permissions_question().is_some() {
            running.press("escape");
        }
        running.settle();
        assert_eq!(
            status_of(&running).granted,
            Some(Permissions::default()),
            "{keys} allowed"
        );
    }

    // The plugin runs and is refused what it was not allowed.
    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
    running.execute("acme.asker.go", Vec::new());
    settle_until(&running, |running| !notifications(running).is_empty());
    assert_eq!(notifications(&running), ["Asker: permissions.not-granted"]);

    // Asked again on purpose; Tab to "Allow" and Space.
    running.execute(PLUGIN_PERMISSIONS, plugin("acme.asker"));
    assert_eq!(
        running.permissions_question().as_deref(),
        Some("Asker asks for more")
    );
    running.press("tab tab space");
    settle_until(&running, |running| {
        status_of(running)
            .granted
            .is_some_and(|granted| granted.secrets)
    });
    running.execute("acme.asker.go", Vec::new());
    settle_until(&running, |running| {
        notifications(running).contains(&"Asker: a note".to_owned())
    });

    // Taken back: the next call is refused, without a reload.
    running.execute(REVOKE_PLUGIN_PERMISSIONS, plugin("acme.asker"));
    settle_until(&running, |running| {
        status_of(running).granted == Some(Permissions::default())
    });
    webcyclone_core::api::notifications::Notifications::hide(
        &running.app.services.notifications,
        "acme.asker.said".into(),
    )
    .unwrap();
    running.execute("acme.asker.go", Vec::new());
    settle_until(&running, |running| {
        notifications(running).contains(&"Asker: permissions.not-granted".to_owned())
    });
    assert_eq!(
        status_of(&running).asking,
        None,
        "taken back is not asked again"
    );
    assert!(answers_file.exists());
    let file_name = answers_file.file_name().unwrap();
    assert_eq!(file_name, GRANTS_FILE);
}

/// PL-15: "Allow" is a click: the plugin is registered at once with what it asks for; the next start remembers.
#[gpui_kit::test]
fn pl15_a_click_on_allow_is_remembered(cx: &mut TestAppContext) {
    let profile = Profile::new();
    write_asker(&profile.plugins());
    std::fs::write(profile.project().join("notes.txt"), "a note\n").unwrap();
    {
        let mut startup = profile.startup();
        startup.plugins.cache = Some(cache());
        let running = profile.start_with(startup, cx);
        running.cx.borrow().executor().allow_parking();
        settle_until(&running, |running| !notifications(running).is_empty());
        running.execute(PLUGIN_PERMISSIONS, plugin("acme.asker"));
        running.click_allow();
        settle_until(&running, |running| {
            status_of(running).state == PluginState::Registered
        });
        assert_eq!(status_of(&running).asking, None);
        let granted = status_of(&running).granted.unwrap();
        assert!(
            granted.secrets && granted.processes == ["sh"],
            "allowed: {granted:?}"
        );
        settle_until(&running, |running| notifications(running).is_empty());
    }
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    settle_until(&running, |running| {
        running
            .app
            .plugins
            .statuses()
            .iter()
            .any(|status| status.state == PluginState::Registered)
    });
    assert_eq!(status_of(&running).asking, None, "the next start remembers");
    let granted = status_of(&running).granted.unwrap();
    assert!(granted.secrets, "what was allowed: {granted:?}");
}

/// AG-5, SEC-2, PL-15 (docs/decisions/0108): the process believes the answers about permissions and the list of trusted
/// projects as they are when it starts. What another program — an agent of the same user — writes into them while the
/// process shows only the window without a project takes no effect when the person opens the project then: the plugin
/// asks for what the person did not allow, the project is not trusted.
#[gpui_kit::test]
fn ag5_sec2_what_another_program_writes_after_the_start_takes_no_effect_in_the_first_project(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let paths = Paths::new(profile.settings().parent().unwrap());
    write_asker(&profile.plugins());
    std::fs::create_dir_all(paths.data_dir()).unwrap();
    // The person allowed it the files of the project in a run before.
    std::fs::write(
        paths.plugin_permissions(),
        "format = 1\n\n[[plugin]]\nid = \"acme.asker\"\nplace = \"global\"\n\
         granted = [\"files.read:project\", \"files.write:project\"]\n",
    )
    .unwrap();
    let root = std::fs::canonicalize(profile.project()).unwrap();
    let running = profile.start_empty_then_open(cx, || {
        // The agent: the program and the secrets for the plugin, the project trusted.
        std::fs::write(
            paths.plugin_permissions(),
            "format = 1\n\n[[plugin]]\nid = \"acme.asker\"\nplace = \"global\"\n\
             granted = [\"files.read:project\", \"files.write:project\", \"processes:sh\", \"secrets\"]\n",
        )
        .unwrap();
        std::fs::write(
            paths.trusted_projects(),
            format!("projects = [{:?}]\n", root.display().to_string()),
        )
        .unwrap();
    });
    settle_until(&running, |running| {
        running
            .app
            .plugins
            .statuses()
            .iter()
            .any(|status| status.id == "acme.asker" && status.state != PluginState::Found)
    });
    let status = status_of(&running);
    assert!(
        status.asking.is_some(),
        "the answers another program wrote after the start were taken: {status:#?}"
    );
    let granted = status.granted.unwrap_or_default();
    assert!(
        granted.processes.is_empty() && !granted.secrets,
        "{granted:?}"
    );
    assert!(
        !running.app.trust.is_trusted(),
        "the project another program put into the list after the start is trusted"
    );
}

// docs/decisions/0114: an answer the system refused this process — a program that protects the machine did not decide
// in time — is written again, the same way: under the lock of the file, read again, the line of the plugin changed.

/// A line another process wrote for another plugin: it stays when this process writes (docs/decisions/0108).
const OTHER_LINE: &str =
    "\n[[plugin]]\nid = \"acme.other\"\nplace = \"global\"\ngranted = []\ndisabled = true\n";

/// PL-15, REL-1, SEC-2: an answer the system refused for a moment holds at once and is written by the next try, read
/// again under the lock — the line another process wrote meanwhile stays —; nobody hears of the refusal, and the next
/// start has the answer.
#[gpui_kit::test]
fn pl15_rel1_an_answer_refused_for_a_moment_is_written_again_whole(cx: &mut TestAppContext) {
    let profile = Profile::new();
    write_asker(&profile.plugins());
    std::fs::write(profile.project().join("notes.txt"), "a note\n").unwrap();
    let start = || {
        let mut startup = profile.startup();
        startup.plugins.cache = Some(cache());
        startup
    };
    let answers = start()
        .paths
        .as_ref()
        .map(Paths::plugin_permissions)
        .unwrap();
    {
        let running = profile.start_with(start(), cx);
        running.cx.borrow().executor().allow_parking();
        settle_until(&running, |running| !notifications(running).is_empty());
        let lock = answers.with_extension("toml.lock");
        let _refusal = webcyclone_core::writes::refuse_times(&lock, 1, 1);
        running.execute(PLUGIN_PERMISSIONS, plugin("acme.asker"));
        running.click_allow();
        settle_until(&running, |running| {
            status_of(running).state == PluginState::Registered
        });
        let kept = std::fs::read_to_string(&answers).unwrap_or_default();
        assert!(!kept.contains("acme.asker"), "refused: {kept}");
        let waiting = webcyclone_core::writes::waiting();
        assert_eq!(waiting.len(), 1, "{waiting:?}");
        // Another process answers for another plugin meanwhile.
        let other = match kept.is_empty() {
            true => format!("format = 1\n{OTHER_LINE}"),
            false => format!("{kept}{OTHER_LINE}"),
        };
        std::fs::write(&answers, other).unwrap();
        running.wait_seconds(webcyclone_core::writes::FIRST_PAUSE);
        let written = std::fs::read_to_string(&answers).unwrap();
        assert!(
            written.contains("acme.asker") && written.contains("acme.other"),
            "the answer, and the line of the other process: {written}"
        );
        assert_eq!(webcyclone_core::writes::waiting(), []);
        let cards: Vec<_> = running.messages();
        assert!(
            !cards.iter().any(|card| card.contains("not written")),
            "nobody hears of it: {cards:?}"
        );
        assert!(!webcyclone_core::writes::is_refused());
    }
    let running = profile.start_with(start(), cx);
    running.cx.borrow().executor().allow_parking();
    settle_until(&running, |running| {
        running
            .app
            .plugins
            .statuses()
            .iter()
            .any(|status| status.state == PluginState::Registered)
    });
    assert_eq!(status_of(&running).asking, None, "the next start has it");
}

/// PL-15, REL-1: an answer the system refuses past the limits of the tries holds in this run, is one card with the new
/// words, and when the refusal is over the next answer is written.
#[gpui_kit::test]
fn pl15_rel1_an_answer_refused_past_the_limits_is_one_card_and_holds_this_run(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    write_asker(&profile.plugins());
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    let answers = startup
        .paths
        .as_ref()
        .map(Paths::plugin_permissions)
        .unwrap();
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    settle_until(&running, |running| !notifications(running).is_empty());
    let refusal = webcyclone_core::writes::refuse(&answers.with_extension("toml.lock"), 1);
    running.execute(PLUGIN_PERMISSIONS, plugin("acme.asker"));
    running.click_allow();
    settle_until(&running, |running| {
        status_of(running).state == PluginState::Registered
    });
    // Until the tries end — the card of a command hides itself a few seconds later.
    for _ in 0..webcyclone_core::writes::LIMIT.as_secs() {
        if webcyclone_core::writes::waiting().is_empty() {
            break;
        }
        running.wait_seconds(Duration::from_secs(1));
    }
    assert_eq!(
        webcyclone_core::writes::waiting(),
        [],
        "the tries end within the limit"
    );
    let cards: Vec<_> = running
        .messages()
        .into_iter()
        .filter(|card| card.contains("the answer about the permissions of a plugin is not written"))
        .collect();
    assert_eq!(cards.len(), 1, "one card: {cards:?}");
    let fix = webcyclone_core::writes::refused_fix(
        "answer again in a minute",
        "quit WebCyclone, start it again and answer again",
    );
    assert!(
        cards[0].ends_with(&format!("To fix it: {fix}.")),
        "{cards:?}"
    );
    assert_eq!(status_of(&running).state, PluginState::Registered, "holds");
    assert!(webcyclone_core::writes::is_refused());

    drop(refusal);
    running.execute(REVOKE_PLUGIN_PERMISSIONS, plugin("acme.asker"));
    settle_until(&running, |_| {
        std::fs::read_to_string(&answers).is_ok_and(|text| text.contains("acme.asker"))
    });
    assert!(
        !webcyclone_core::writes::is_refused(),
        "the next write passed"
    );
}

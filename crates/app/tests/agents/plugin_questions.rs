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
        implementation = \"ts\"\n\n[[command]]\nid = \"acme.asker.go\"\ntitle-key = \"go\"\n\n\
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

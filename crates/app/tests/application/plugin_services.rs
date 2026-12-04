//! The services of step 6 of stage 4 in the application put together (docs/decisions/0073): the data of a
//! plugin between the runs, the clipboard through the main thread, the secrets of a plugin in the store of the
//! build, the confirmation of the core with the name of a third-party plugin, the marks before the project
//! closes or the application quits, and the clean environment of what a third-party plugin runs.

use std::{
    cell::RefCell,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use gpui_kit::{AppContext as _, ClipboardItem, TestAppContext, test::TestWindowExt as _};
use webcyclone_app::{CLOSE_PROJECT, QUIT, Startup};
use webcyclone_core::{
    Paths, Registry, SecretService, TrustLevel,
    api::{
        BoxFuture, Handlers, Host, Plugin,
        command_handler::CommandHandler,
        commands::Argument,
        errors::ApiError,
        manifest::{Contribution, StringResource},
        processes::{EnvironmentVariable, ProcessCommand},
        storage::Store,
        texts::{Message, MessageArgument},
    },
    testing::{
        confirmation, pick_list, plugin, secrets_in_memory, text_command, text_prompt, wait,
    },
};
use webcyclone_editor::{
    KEEP_WORKING_ID, LEAVE_ANYWAY_ID, QUIT_MARKS_ID, QUIT_QUESTION_TITLE_ID, SAVE_AND_QUIT_ID,
};
use webcyclone_ui::pick_lists::{
    ASKED_BY_ID, CONFIRM_CANCEL_ID, CONFIRM_DO_ID, CONFIRM_TEXT_ID, CONFIRM_TITLE_ID,
};

use crate::support::{FILE, Profile, Running};

/// A built-in plugin of the tests: it asks, marks, keeps data.
const KEEPER: &str = "keeper";
/// A third-party plugin of the tests.
const CLEANER: &str = "acme.cleaner";

thread_local! {
    /// The hosts the plugins of the test were created with, and the commands they ran with their arguments.
    static HOSTS: RefCell<Vec<(String, Host)>> = const { RefCell::new(Vec::new()) };
    static RAN: Arc<Mutex<Vec<String>>> = Arc::default();
}

fn host_of(plugin: &str) -> Host {
    HOSTS.with(|hosts| {
        let hosts = hosts.borrow();
        let found = hosts.iter().rev().find(|(id, _)| id == plugin);
        found
            .map(|(_, host)| host.clone())
            .expect("the plugin is registered")
    })
}

fn ran() -> Vec<String> {
    RAN.with(|ran| std::mem::take(&mut *ran.lock().unwrap()))
}

/// Writes down a command with the values of its arguments: `keeper.forget what=all`.
struct Commands(Arc<Mutex<Vec<String>>>);

impl CommandHandler for Commands {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        let values = args
            .iter()
            .map(|arg| format!(" {}={:?}", arg.name, arg.value));
        let line = format!("{command}{}", values.collect::<String>());
        self.0.lock().unwrap().push(line);
        Box::pin(async { Ok(()) })
    }
}

fn texts(name: &str) -> String {
    format!(
        "title = \"{name}\"\nask = \"Forget everything?\"\nforget = \"%{{what}} is forgotten for good.\"\n\
         button = \"Forget\"\nbusy = \"Syncing the notes\"\nlist = \"Notes\"\nname = \"The name of the note\""
    )
}

/// A plugin that asks whether to forget, shows a list and asks for a name.
fn asking(id: &str, name: &str) -> Plugin {
    let ask = Contribution::from(webcyclone_core::api::dialogs::Confirmation {
        title_key: "ask".into(),
        text_key: "forget".into(),
        confirm_key: "button".into(),
        ..confirmation(&format!("{id}.ask"), &format!("{id}.forget"))
    });
    let contributions = vec![
        text_command(&format!("{id}.forget"), &[("what", true)]).into(),
        ask,
        pick_list(&format!("{id}.notes")).into(),
        text_command(&format!("{id}.named"), &[("text", true)]).into(),
        text_prompt(&format!("{id}.name"), &format!("{id}.named")).into(),
    ];
    let mut plugin = plugin(id, contributions);
    plugin.manifest.strings = vec![StringResource {
        locale: "en".into(),
        toml: texts(name),
    }];
    let ran = RAN.with(Clone::clone);
    plugin.handlers = Handlers {
        command_handler: Some(Arc::new(Commands(ran))),
        ..webcyclone_core::testing::handlers(|_| std::future::ready(Ok(())))
    };
    plugin
}

/// The plugins of the build, then the two of the test, each with the host the registry makes for it.
fn with_the_plugins_of_the_test(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let mut errors = webcyclone_app::register_builtin_plugins(registry, host);
    for (id, name, trust) in [
        (KEEPER, "Keeper", TrustLevel::BuiltIn),
        (CLEANER, "Cleaner", TrustLevel::ThirdParty),
    ] {
        let own = registry.host_of(host, id);
        HOSTS.with(|hosts| hosts.borrow_mut().push((id.to_owned(), own)));
        errors.extend(registry.register(asking(id, name), trust).err());
    }
    errors
}

fn startup(profile: &Profile) -> Startup {
    Startup {
        register_plugins: with_the_plugins_of_the_test,
        secrets: secrets_in_memory(),
        ..profile.startup()
    }
}

impl Running {
    fn press_on(&self, id: &'static str) {
        self.update(|window, cx| window.click(id, cx));
        self.settle();
    }

    fn shown_label(&self, id: &'static str) -> Option<String> {
        self.update(|window, _| {
            let found = window.try_find(id)?;
            Some(found.label().unwrap_or_default().to_owned())
        })
    }

    fn project_is_open(&self) -> bool {
        let mut cx = self.cx.borrow_mut();
        cx.update_window(self.app.window, |_, _, _| ()).is_ok()
    }

    /// Runs what a plugin awaits, on the executor of the test: the clipboard is answered in the main thread.
    fn answer_of<T: Send + 'static>(&self, future: impl Future<Output = T> + Send + 'static) -> T {
        let (sent, received) = async_channel::bounded(1);
        self.cx
            .borrow()
            .background_spawn(async move {
                let _ = sent.send(future.await).await;
            })
            .detach();
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            self.settle();
            if let Ok(value) = received.try_recv() {
                return value;
            }
            assert!(Instant::now() < deadline, "the call never ended");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Runs the tasks of the application until `condition`: the disk is written by them.
fn eventually(running: &Running, what: &str, condition: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        running.cx.borrow().run_until_parked();
        if condition() {
            return;
        }
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// PL-13: what a plugin sets is written when its project closes, and its next run in the same project has it;
/// the global store is the one of the user, the store of the project is of the project.
#[gpui_kit::test]
fn pl13_the_data_of_a_plugin_is_written_when_its_project_closes(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start_with(startup(&profile), cx);
    let keeper = host_of(KEEPER);
    // The stores are read by tasks of the executor of the application, at the registration.
    keeper
        .storage
        .set(Store::Global, "layout".into(), Some("unified".into()))
        .unwrap();
    keeper
        .storage
        .set(Store::Project, "query".into(), Some("todo".into()))
        .unwrap();
    let cleaner = host_of(CLEANER);
    assert_eq!(
        cleaner.storage.get(Store::Global, "layout".into()).unwrap(),
        None,
        "its own"
    );

    running.app.runner.run(CLOSE_PROJECT, &running.context());
    running.settle();
    assert!(!running.project_is_open());
    let data = Paths::new(profile.startup().paths.unwrap().data_dir()).plugin_data();
    let global = data.join("keeper/global.toml");
    eventually(
        &running,
        "the data is written when the project closes",
        || std::fs::read_to_string(&global).is_ok_and(|text| text.contains("unified")),
    );
    let of_project = || {
        let files = std::fs::read_dir(data.join("keeper/projects")).ok()?;
        let texts = files.filter_map(|file| std::fs::read_to_string(file.ok()?.path()).ok());
        texts.into_iter().find(|text| text.contains("todo"))
    };
    eventually(&running, "the store of the project is written too", || {
        of_project().is_some()
    });
    let real = profile.project().canonicalize().unwrap();
    let root = real.to_string_lossy().replace('\\', "\\\\");
    assert!(
        of_project()
            .unwrap()
            .contains(&format!("project = \"{root}\"")),
        "for people"
    );

    let again = profile.start_with(startup(&profile), cx);
    let keeper = host_of(KEEPER);
    assert_eq!(
        keeper
            .storage
            .get(Store::Global, "layout".into())
            .unwrap()
            .as_deref(),
        Some("unified")
    );
    assert_eq!(
        keeper
            .storage
            .get(Store::Project, "query".into())
            .unwrap()
            .as_deref(),
        Some("todo")
    );
    drop(again);
    drop(running);
}

/// PL-14, AR-4: a plugin reads and writes the clipboard of the system at an `await`; the main thread answers.
#[gpui_kit::test]
fn pl14_the_clipboard_of_a_plugin_goes_through_the_main_thread(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start_with(startup(&profile), cx);
    let cleaner = host_of(CLEANER);
    let clipboard = cleaner.clipboard.clone();
    running
        .answer_of(async move { clipboard.write_text("copied by a plugin".into()).await })
        .unwrap();
    assert_eq!(running.clipboard().as_deref(), Some("copied by a plugin"));
    running.update(|_, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string("copied by the user".into()))
    });
    let clipboard = cleaner.clipboard.clone();
    let read = running
        .answer_of(async move { clipboard.read_text().await })
        .unwrap();
    assert_eq!(read.as_deref(), Some("copied by the user"));
    let clipboard = cleaner.clipboard.clone();
    let big = "x".repeat(webcyclone_core::CLIPBOARD_TEXT_LIMIT + 1);
    let error = running
        .answer_of(async move { clipboard.write_text(big).await })
        .unwrap_err();
    assert_eq!(error.code, "clipboard.too-big");
}

/// PL-14: a plugin keeps its secrets in the store the build gives; the builds of the tests never reach the
/// keychain of the user: the store of the system says that it is not there.
#[gpui_kit::test]
fn pl14_the_secrets_of_a_plugin_are_its_own(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start_with(startup(&profile), cx);
    let (keeper, cleaner) = (host_of(KEEPER), host_of(CLEANER));
    wait(cleaner.secrets.set("token".into(), "s3cr3t".into())).unwrap();
    assert_eq!(
        wait(cleaner.secrets.get("token".into()))
            .unwrap()
            .as_deref(),
        Some("s3cr3t")
    );
    assert_eq!(
        wait(keeper.secrets.get("token".into())).unwrap(),
        None,
        "its own"
    );
    drop(running);

    let system = Startup::new(profile.project().to_owned()).secrets;
    let test_plugin = system.of(CLEANER, Arc::new(webcyclone_core::testing::ThreadRuntime));
    let error = wait(webcyclone_core::api::secrets::Secrets::get(
        &test_plugin,
        "token".into(),
    ));
    assert_eq!(
        error.unwrap_err().code,
        "secrets.unsupported",
        "a test build has no keychain"
    );
    let _: SecretService = system;
}

/// PL-9, questions 41 and 59 of 0050, question 13 of 0069: a confirmation shows the title, the text and the
/// button of the plugin and, for a third-party plugin, its name. No key typed while it appears runs the
/// command: Return and Escape close it, Space and letters do nothing, the first Tab reaches Cancel; only Tab
/// to the button and Space there, or a click, runs it with the arguments of the question.
#[gpui_kit::test]
fn pl9_a_confirmation_runs_its_command_only_from_its_button(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start_with(startup(&profile), cx);
    let cleaner = host_of(CLEANER);
    let ask = |running: &Running| {
        let texts = vec![MessageArgument {
            name: "what".into(),
            value: "The list".into(),
        }];
        let arguments = vec![Argument::new("what", "all")];
        cleaner
            .dialogs
            .confirm(format!("{CLEANER}.ask"), texts, arguments)
            .unwrap();
        running.settle();
    };
    ask(&running);
    assert_eq!(
        running.shown_label(CONFIRM_TITLE_ID).as_deref(),
        Some("Forget everything?")
    );
    assert_eq!(
        running.shown_label(CONFIRM_TEXT_ID).as_deref(),
        Some("The list is forgotten for good.")
    );
    assert_eq!(
        running.shown_label(ASKED_BY_ID).as_deref(),
        Some("Asked by the plugin Cleaner (acme.cleaner)"),
        "a third-party plugin does not pass for the application"
    );
    for keys in [
        "enter",
        "space",
        "a b c",
        "escape",
        "tab enter",
        "tab space",
        "shift-tab enter",
        "cmd-enter",
        "tab tab enter",
    ] {
        if running.shown_label(CONFIRM_TITLE_ID).is_none() {
            ask(&running);
        }
        running.press(keys);
        assert_eq!(ran(), Vec::<String>::new(), "{keys} ran the command");
        if running.shown_label(CONFIRM_TITLE_ID).is_some() {
            running.press_on(CONFIRM_CANCEL_ID);
        }
        assert_eq!(running.shown_label(CONFIRM_TITLE_ID), None, "{keys}");
    }
    ask(&running);
    running.press("tab tab space");
    assert_eq!(
        ran(),
        ["acme.cleaner.forget what=Text(\"all\")"],
        "Tab to the button, then Space"
    );
    ask(&running);
    running.press_on(CONFIRM_DO_ID);
    assert_eq!(ran(), ["acme.cleaner.forget what=Text(\"all\")"]);
    assert_eq!(running.shown_label(CONFIRM_TITLE_ID), None);

    // A built-in plugin is the application: no name under its question.
    let keeper = host_of(KEEPER);
    keeper
        .dialogs
        .confirm(format!("{KEEPER}.ask"), Vec::new(), Vec::new())
        .unwrap();
    running.settle();
    assert_eq!(
        running.shown_label(CONFIRM_TITLE_ID).as_deref(),
        Some("Forget everything?")
    );
    assert_eq!(running.shown_label(ASKED_BY_ID), None);
    // A second question takes the place of the first one.
    ask(&running);
    assert!(running.shown_label(ASKED_BY_ID).is_some());
    running.press_on(CONFIRM_CANCEL_ID);
    assert_eq!(
        running.shown_label(CONFIRM_TITLE_ID),
        None,
        "one question at a time"
    );
}

/// Question 13 of 0069: a list and a prompt of a third-party plugin name the plugin; those of a built-in one
/// do not.
#[gpui_kit::test]
fn pl9_a_list_and_a_prompt_of_a_third_party_plugin_name_it(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start_with(startup(&profile), cx);
    let shown = |plugin: &str| {
        let host = host_of(plugin);
        let anchor = webcyclone_core::api::pick_lists::PickAnchor::Center;
        host.pick_lists
            .show(format!("{plugin}.notes"), None, anchor)
            .unwrap();
        running.settle();
        let list = running.cx.borrow().read(|cx| {
            let list = running.app.main_window.read(cx).pick_list()?;
            Some(list.read(cx).asked_by().map(str::to_owned))
        });
        let list = list.expect("the list is shown");
        host.dialogs
            .ask_text(format!("{plugin}.name"), String::new(), None, Vec::new())
            .unwrap();
        running.settle();
        let prompt = running.cx.borrow().read(|cx| {
            let prompt = running.app.main_window.read(cx).text_prompt()?;
            Some(prompt.read(cx).asked_by().map(str::to_owned))
        });
        (list, prompt.expect("the prompt is shown"))
    };
    let named = Some("Asked by the plugin Cleaner (acme.cleaner)".to_owned());
    assert_eq!(shown(CLEANER), (named.clone(), named));
    assert_eq!(shown(KEEPER), (None, None));
}

/// Question 51 of 0050, AR-4: closing a project while a plugin would lose something asks first, in one
/// question with every mark; Return and Cancel keep the project, the button closes it. No plugin is called.
#[gpui_kit::test]
fn ar4_closing_a_project_asks_about_what_a_plugin_would_lose(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start_with(startup(&profile), cx);
    let (keeper, cleaner) = (host_of(KEEPER), host_of(CLEANER));
    keeper.leaving.mark(Some(Message::new("busy"))).unwrap();
    cleaner.leaving.mark(Some(Message::new("busy"))).unwrap();
    for answer in ["enter", "escape"] {
        running.app.runner.run(CLOSE_PROJECT, &running.context());
        running.settle();
        assert!(
            running.project_is_open(),
            "{answer}: the project closed without asking about the marks"
        );
        assert_eq!(
            running.shown_label(QUIT_QUESTION_TITLE_ID).as_deref(),
            Some("Close the project while something is running?")
        );
        assert_eq!(
            running.shown_label(QUIT_MARKS_ID).as_deref(),
            Some("Keeper: Syncing the notes\nCleaner: Syncing the notes")
        );
        running.press(answer);
        assert!(running.project_is_open(), "{answer} keeps the project");
        assert_eq!(running.shown_label(QUIT_MARKS_ID), None, "{answer}");
    }
    running.app.runner.run(CLOSE_PROJECT, &running.context());
    running.settle();
    running.press_on(KEEP_WORKING_ID);
    assert!(running.project_is_open());
    // Over: nothing is asked.
    cleaner.leaving.mark(None).unwrap();
    keeper.leaving.mark(Some(Message::new("busy"))).unwrap();
    running.app.runner.run(CLOSE_PROJECT, &running.context());
    running.settle();
    assert_eq!(
        running.shown_label(QUIT_MARKS_ID).as_deref(),
        Some("Keeper: Syncing the notes")
    );
    running.press_on(LEAVE_ANYWAY_ID);
    assert!(!running.project_is_open(), "the button closes it");
}

/// Question 51 of 0050: quitting with a document that is not saved and a mark asks one question about both;
/// its answer is the answer about the marks too.
#[gpui_kit::test]
fn ar4_quitting_asks_once_about_the_documents_and_the_marks(cx: &mut TestAppContext) {
    let profile = Profile::new();
    std::fs::write(profile.settings(), "[editor]\nautosave = false\n").unwrap();
    let running = profile.start_with(startup(&profile), cx);
    running.open_file(FILE);
    running.type_text("// changed\n");
    host_of(KEEPER)
        .leaving
        .mark(Some(Message::new("busy")))
        .unwrap();
    running.app.runner.run(QUIT, &running.context());
    running.settle();
    assert_eq!(running.quit_question().as_deref(), Some(FILE));
    assert_eq!(
        running.shown_label(QUIT_MARKS_ID).as_deref(),
        Some("This is stopped too:\nKeeper: Syncing the notes")
    );
    running.press_on(SAVE_AND_QUIT_ID);
    assert_eq!(running.quits.get(), 1, "one question");
    assert_eq!(running.shown_label(QUIT_MARKS_ID), None);
}

/// How often the terminal looks at what runs in its tabs; a build without it has nothing that looks (AR-1).
#[cfg(feature = "builtin-terminal")]
const LEAVING_INTERVAL: Duration = webcyclone_builtin_terminal::views::LEAVING_INTERVAL;
#[cfg(not(feature = "builtin-terminal"))]
const LEAVING_INTERVAL: Duration = Duration::from_millis(500);

/// Question 51 of 0050: the terminal marks a program in the foreground of a tab, so closing the project asks;
/// the mark ends when the shell waits for a command again.
#[cfg_attr(
    not(feature = "builtin-terminal"),
    ignore = "needs the built-in plugin terminal"
)]
#[gpui_kit::test]
fn ar4_a_program_in_the_terminal_is_asked_about_before_the_project_closes(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start_with(startup(&profile), cx);
    running.execute(crate::support::TOGGLE_TERMINAL, Vec::new());
    let look = |running: &Running| {
        running
            .cx
            .borrow()
            .executor()
            .advance_clock(LEAVING_INTERVAL);
        running.settle();
    };
    look(&running);
    assert!(
        running.app.own.leaving.is_empty(),
        "the shell waits for a command"
    );
    crate::played_shells::played().set_foreground(Some("vim"));
    look(&running);
    let marks = running.app.own.leaving.shown("en");
    let lines: Vec<_> = marks
        .iter()
        .map(|mark| format!("{}: {}", mark.name, mark.doing))
        .collect();
    assert_eq!(lines, ["Terminal: vim running in a tab"]);
    running.app.runner.run(CLOSE_PROJECT, &running.context());
    running.settle();
    assert_eq!(
        running.shown_label(QUIT_MARKS_ID).as_deref(),
        Some("Terminal: vim running in a tab")
    );
    running.press_on(KEEP_WORKING_ID);
    crate::played_shells::played().set_foreground(None);
    look(&running);
    assert!(
        running.app.own.leaving.is_empty(),
        "over when the program is"
    );
    running.app.runner.run(CLOSE_PROJECT, &running.context());
    running.settle();
    assert!(!running.project_is_open(), "nothing to ask about");
}

/// PL-12, SEC-1: what a third-party plugin runs in a tab of the terminal gets a clean environment; the run of
/// a built-in plugin gets the changes it gives, as before.
#[cfg_attr(
    not(feature = "builtin-terminal"),
    ignore = "needs the built-in plugin terminal"
)]
#[gpui_kit::test]
fn pl12_a_run_of_a_third_party_plugin_in_the_terminal_gets_a_clean_environment(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let running = profile.start_with(startup(&profile), cx);
    running.app.trust.set(true);
    let own = vec![EnvironmentVariable::set("ACME_MODE", "strict")];
    for plugin in [CLEANER, KEEPER] {
        let terminals = host_of(plugin).terminals.clone();
        let command = ProcessCommand {
            environment: own.clone(),
            ..ProcessCommand::new("make", ["lint"])
        };
        running
            .answer_of(async move { terminals.run("lint".into(), command).await })
            .unwrap();
    }
    let started = crate::played_shells::played().running();
    // The provider runs the program through the shell of the user, with the environment of the run.
    let runs: Vec<_> = started
        .iter()
        .filter(|(command, _)| command.arguments.iter().any(|argument| argument == "lint"))
        .collect();
    assert_eq!(runs.len(), 2, "{started:?}");
    let (third_party, built_in) = (&runs[0].0, &runs[1].0);
    assert!(built_in.environment.ends_with(&own));
    assert!(
        !built_in
            .environment
            .iter()
            .any(|variable| variable.value.is_none() && variable.name == "CARGO")
    );
    let (last, removed) = third_party.environment.split_last().unwrap();
    assert_eq!(last, &own[0]);
    for (name, _) in std::env::vars() {
        let kept = webcyclone_core::KEPT_VARIABLES.contains(&name.as_str())
            || ["COLORTERM", "TERM_PROGRAM", "TERM_PROGRAM_VERSION"].contains(&name.as_str());
        let is_removed = removed
            .iter()
            .any(|variable| variable.name == name && variable.value.is_none());
        assert_eq!(is_removed, !kept, "{name}");
    }
}

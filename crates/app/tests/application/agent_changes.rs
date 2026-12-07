//! The repository of the configuration in the application (stage 5, step 6: AG-3, AG-4, AG-5, AG-6, UI-1;
//! docs/decisions/0094): the methods `changes.*` called as the server calls them, without the socket; a change of a
//! method through the service of the settings of the application; what the person sees and does; the saves of the
//! editor; the life of a plugin after a rollback (the cases 6a–6d of the probe of the repository). The repository
//! runs on a thread of its own and the plugins on the threads of the host, so these tests let the executor wait for
//! them (`allow_parking`) and look again until it is done.

use std::{
    cell::RefCell,
    future::Future,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::TestAppContext;
use serde_json::{Value, json};
use webcyclone_app::agent_changes::{
    self, AGENT_CHANGED, AGENT_CHANGES_LISTED, AGENT_CHANGES_MADE_AGAIN, AGENT_CHANGES_ROLLED_BACK,
    CONFIGURATION_REPOSITORY, NO_AGENT_CHANGES, NOTHING_TO_REDO, NOTHING_TO_ROLL_BACK,
    NOTHING_TO_UNDO, REDO_AGENT_CHANGES, ROLL_BACK_AGENT_CHANGE, SHOW_AGENT_CHANGES,
    UNDO_AGENT_CHANGES,
};
use webcyclone_app::control::{self, ControlStartup};
use webcyclone_config_repository::{Applied, Changes, Layout, Repository, Written};
use webcyclone_control_api::{Agent, Call, Face, Run};
use webcyclone_core::{
    ErrorCode, Paths, SettingsLayer,
    api::{errors::ApiError, values::Value as SettingValue},
    testing::wait as block_on,
};
use webcyclone_plugin_host::lifecycle::{PluginState, PluginStatus};

use crate::support::{Profile, Running};

/// The engine and the converter compiled once for the tests of a run.
fn cache() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("plugin-lifecycle-cache")
}

fn config_of(profile: &Profile) -> PathBuf {
    profile.settings().parent().unwrap().to_owned()
}

/// The folder of an example of the SDK.
fn example(id: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins/examples")
        .join(id)
}

/// Copies a folder without its hidden names, replacing `from` with `to` in the texts.
fn copy(from: &Path, to: &Path, rename: Option<(&str, &str)>) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let target = to.join(&name);
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target, rename);
        } else {
            let bytes = std::fs::read(entry.path()).unwrap();
            let bytes = match rename {
                Some((old, new)) => String::from_utf8_lossy(&bytes)
                    .replace(old, new)
                    .into_bytes(),
                None => bytes,
            };
            std::fs::write(target, bytes).unwrap();
        }
    }
}

/// An application with the repository of the configuration started, as when the control API starts; `before`
/// writes into the directory of the settings first.
fn start(cx: &TestAppContext, before: impl FnOnce(&Path)) -> (Rc<Profile>, Running) {
    let profile = Profile::new();
    std::fs::write(profile.settings(), "# mine\n[editor]\nautosave = false\n").unwrap();
    before(&config_of(&profile));
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    let paths = Paths::new(config_of(&profile));
    running.cx.borrow().update(|cx| {
        agent_changes::start(&paths, true, cx);
    });
    // The repository is made in the background before any call of an agent, as when the control API starts: a list
    // waits in the queue behind it.
    call(&running, "changes.list", json!({})).unwrap();
    (profile, running)
}

/// Runs `future` on the executor of the test while the threads of the repository and of the host work.
fn wait<T: 'static>(running: &Running, future: impl Future<Output = T> + 'static) -> T {
    let slot = Rc::new(RefCell::new(None));
    let put = slot.clone();
    running.cx.borrow().update(|cx| {
        cx.spawn(async move |_| *put.borrow_mut() = Some(future.await))
            .detach();
    });
    for _ in 0..4000 {
        running.settle();
        if let Some(value) = slot.borrow_mut().take() {
            return value;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("no answer in 20 s");
}

/// A call of the agent `test-agent`.
fn agent_call() -> Call {
    let agent = Agent::new("test-agent").unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    Call::new(agent, Face::Socket, None, deadline).0
}

/// Calls a method of the control API as the server does, without the socket, and waits for its answer.
fn call(running: &Running, method: &str, params: Value) -> Result<Value, ApiError> {
    let handlers = webcyclone_app::control::handlers();
    let handler = handlers.get(method).expect("the method has a handler");
    let input = (handler.read)(params)?;
    let Run::Long(run) = &handler.run else {
        panic!("{method} runs long");
    };
    let pending = running
        .cx
        .borrow()
        .update(|cx| run(cx, agent_call(), input));
    let answer = wait(running, pending)?;
    answer.into_value()
}

/// `settings.set` as step 5 makes it with the interface of step 6: the service of the settings of the project
/// writes, and its text is the commit.
fn set_through_the_service(running: &Running, key: &str, value: bool) -> Applied {
    let store = running.app.settings.clone();
    let key_of_write = key.to_owned();
    let pending = running.cx.borrow().update(|cx| {
        agent_changes::change(
            cx,
            &agent_call(),
            "settings.set",
            &format!("{key} = {value}"),
            vec!["settings.toml".to_owned()],
            move |_root| {
                let call = store.set_written(SettingsLayer::User, &key_of_write, value)?;
                let written = block_on(call)?;
                Ok(written
                    .map(|text| Written {
                        path: "settings.toml".to_owned(),
                        bytes: Some(text.into_bytes()),
                    })
                    .into_iter()
                    .collect())
            },
        )
    });
    wait(running, pending).expect("the change of the agent")
}

/// The notifications on the screen: `id: text [buttons]`.
fn notifications(running: &Running) -> Vec<String> {
    let shown = running.app.services.notifications.shown("en").into_iter();
    shown
        .map(|shown| {
            let buttons: Vec<String> = shown
                .actions
                .into_iter()
                .map(|action| action.title)
                .collect();
            format!("{}: {} {buttons:?}", shown.id, shown.text)
        })
        .collect()
}

fn notification(running: &Running, id: &str) -> Option<String> {
    let prefix = format!("{id}: ");
    notifications(running)
        .into_iter()
        .find(|shown| shown.starts_with(&prefix))
}

/// Runs a command of the window as a person does from Find Action or a button, and waits for what it shows.
fn run_command(running: &Running, command: &str, until: impl Fn(&Running) -> bool) {
    running.execute(command, Vec::new());
    settle_until(running, command, until);
}

fn settle_until(running: &Running, what: &str, done: impl Fn(&Running) -> bool) {
    for _ in 0..4000 {
        if done(running) {
            return;
        }
        running
            .cx
            .borrow()
            .executor()
            .advance_clock(Duration::from_millis(100));
        running.settle();
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!(
        "not done in time: {what}; notifications {:?}; statuses {:?}",
        notifications(running),
        running.app.plugins.statuses()
    );
}

fn status(running: &Running, id: &str) -> Option<PluginStatus> {
    running
        .app
        .plugins
        .statuses()
        .into_iter()
        .rfind(|status| status.id == id)
}

/// What the display does first: before it nothing of a plugin runs (PL-3).
fn first_frame(running: &Running) {
    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
}

fn texts(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|text| text.as_str().unwrap().to_owned())
        .collect()
}

/// AG-3, AG-4, UI-1: a setting an agent changes through the service of the settings of the project is a commit of
/// the bytes the service wrote and a notification with Undo and Show Changes; a second change within the pause joins
/// it; Show Changes lists both; Undo rolls both back as the person and offers Redo, which makes them again.
#[gpui_kit::test]
fn ag3_ag4_ui1_changes_of_an_agent_are_one_notification_and_undo_rolls_them_back(
    cx: &mut TestAppContext,
) {
    let (profile, running) = start(cx, |_| {});
    let before = std::fs::read_to_string(profile.settings()).unwrap();
    let first = set_through_the_service(&running, "editor.autosave", true);
    let file = std::fs::read_to_string(profile.settings()).unwrap();
    assert_ne!(file, before);
    assert!(first.commit.is_some(), "{first:?}");
    assert_eq!(
        running.setting("editor.autosave"),
        SettingValue::Boolean(true)
    );
    settle_until(&running, "the notification", |running| {
        notification(running, AGENT_CHANGED).is_some()
    });
    assert_eq!(
        notification(&running, AGENT_CHANGED).unwrap(),
        format!(
            "{AGENT_CHANGED}: test-agent changed the settings or plugins: editor.autosave = true \
             [\"Undo\", \"Show Changes\"]"
        )
    );
    set_through_the_service(&running, "app.reopen-projects", false);
    let after_both = std::fs::read_to_string(profile.settings()).unwrap();
    settle_until(&running, "the series", |running| {
        notification(running, AGENT_CHANGED).is_some_and(|text| text.contains("2 changes"))
    });
    assert_eq!(
        notifications(&running)
            .iter()
            .filter(|shown| shown.starts_with(AGENT_CHANGED))
            .count(),
        1
    );

    run_command(&running, SHOW_AGENT_CHANGES, |running| {
        notification(running, AGENT_CHANGES_LISTED).is_some()
    });
    let listed = notification(&running, AGENT_CHANGES_LISTED).unwrap();
    assert!(
        listed.contains("test-agent: editor.autosave = true")
            && listed.contains("test-agent: app.reopen-projects = false")
            && listed.ends_with("[\"Undo\"]"),
        "{listed}"
    );

    run_command(&running, UNDO_AGENT_CHANGES, |running| {
        notification(running, AGENT_CHANGES_ROLLED_BACK).is_some()
    });
    assert_eq!(std::fs::read_to_string(profile.settings()).unwrap(), before);
    assert!(notification(&running, AGENT_CHANGED).is_none());
    assert!(notification(&running, AGENT_CHANGES_LISTED).is_none());
    let rolled_back = notification(&running, AGENT_CHANGES_ROLLED_BACK).unwrap();
    assert!(
        rolled_back.contains("Rolled back: Roll back 2 changes")
            && rolled_back.ends_with("[\"Redo\"]"),
        "{rolled_back}"
    );

    run_command(&running, REDO_AGENT_CHANGES, |running| {
        notification(running, AGENT_CHANGES_MADE_AGAIN).is_some()
    });
    assert_eq!(
        std::fs::read_to_string(profile.settings()).unwrap(),
        after_both
    );
    let history = call(&running, "changes.list", json!({"limit": 10})).unwrap();
    let kinds: Vec<(&str, &str)> = history["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|change| {
            (
                change["kind"].as_str().unwrap(),
                change["by"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        &kinds[..4],
        [
            ("rollback", "person"),
            ("rollback", "person"),
            ("agent", "agent"),
            ("agent", "agent")
        ]
    );
}

/// AG-4, AG-6: `changes.commit` takes the files the agent changed in the folder of a plugin; `changes.list` names
/// it with the agent and the method; `changes.rollback` writes the files back and names the plugin; an input that
/// names nothing to commit, or two targets, is refused before anything is done.
#[gpui_kit::test]
fn ag4_ag6_the_methods_of_the_repository_answer_through_their_handlers(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, |config| {
        copy(
            &example("acme.hello"),
            &config.join("plugins/acme.hello"),
            None,
        );
    });
    let readme = config_of(&profile).join("plugins/acme.hello/README.md");
    let original = std::fs::read_to_string(&readme).unwrap();
    std::fs::write(&readme, format!("{original}\nOne more line.\n")).unwrap();
    let committed = call(
        &running,
        "changes.commit",
        json!({"plugin": "acme.hello", "message": "one more line"}),
    )
    .unwrap();
    assert_eq!(texts(&committed["paths"]), ["plugins/acme.hello/README.md"]);
    assert_eq!(texts(&committed["found"]), [""; 0]);
    let change = committed["change"].as_str().unwrap().to_owned();

    let list = call(&running, "changes.list", json!({"limit": 2})).unwrap();
    let newest = &list["changes"][0];
    assert_eq!(newest["id"], change);
    assert_eq!(newest["kind"], "agent");
    assert_eq!(newest["agent"], "test-agent");
    assert_eq!(newest["method"], "changes.commit");
    assert_eq!(newest["subject"], "one more line");
    assert!(newest["time"].as_str().unwrap().ends_with('Z'), "{newest}");
    assert_eq!(list["changes"][1]["kind"], "initial");

    let rolled = call(&running, "changes.rollback", json!({"change": change})).unwrap();
    assert_eq!(texts(&rolled["rolled_back"]), std::slice::from_ref(&change));
    assert_eq!(texts(&rolled["plugins"]), ["acme.hello"]);
    assert_eq!(std::fs::read_to_string(&readme).unwrap(), original);

    for (params, code) in [
        (
            json!({"message": "nothing named"}),
            ErrorCode::ControlInvalidParams,
        ),
        (
            json!({"plugin": "acme.hello", "paths": ["settings.toml"], "message": "both"}),
            ErrorCode::ControlInvalidParams,
        ),
        (
            json!({"plugin": "acme.hello", "message": "two\nlines"}),
            ErrorCode::ControlInvalidParams,
        ),
        (
            json!({"plugin": "acme.hello", "message": "nothing changed"}),
            ErrorCode::ChangesNothing,
        ),
        (
            json!({"plugin": "acme.nope", "message": "no such plugin"}),
            ErrorCode::PluginNotFound,
        ),
        (
            json!({"paths": ["plugin-permissions.toml"], "message": "the answers of a person"}),
            ErrorCode::ChangesNotConfiguration,
        ),
    ] {
        let error = call(&running, "changes.commit", params.clone()).unwrap_err();
        assert_eq!(error.code, code.as_str(), "{params}: {error}");
    }
    let error = call(
        &running,
        "changes.rollback",
        json!({"change": change, "since": change}),
    )
    .unwrap_err();
    assert_eq!(
        error.code,
        ErrorCode::ControlInvalidParams.as_str(),
        "{error}"
    );
}

/// UI-1: without a repository — the control API did not start it — the commands of the person say at once that
/// there is nothing to do, each its own words.
#[gpui_kit::test]
fn ui1_without_a_repository_the_commands_say_there_is_nothing_to_do(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    for (command, said) in [
        (ROLL_BACK_AGENT_CHANGE, NOTHING_TO_ROLL_BACK),
        (UNDO_AGENT_CHANGES, NOTHING_TO_UNDO),
        (REDO_AGENT_CHANGES, NOTHING_TO_REDO),
        (SHOW_AGENT_CHANGES, NO_AGENT_CHANGES),
    ] {
        running.execute(command, Vec::new());
        assert!(
            notification(&running, said).is_some(),
            "{command}: {:?}",
            notifications(&running)
        );
    }
    assert_eq!(
        notification(&running, NOTHING_TO_ROLL_BACK).unwrap(),
        format!("{NOTHING_TO_ROLL_BACK}: No change of an agent to roll back. []")
    );
}

/// AG-6, UI-1: a repository in the middle of a merge of somebody else refuses an action of the agent with the
/// advice, and the person sees one notification with it — only once the agent tried; the list reads meanwhile.
/// Without `git` (`git.path` that names none) the same: the action is refused, the list of a repository that is not
/// there is empty.
#[gpui_kit::test]
fn ag6_ui1_a_repository_that_does_not_work_is_told_once_after_an_agent_tried(
    cx: &mut TestAppContext,
) {
    let (profile, running) = start(cx, |_| {});
    // `start` waited for the repository.
    let git_dir = config_of(&profile).join("configuration.git");
    let list = call(&running, "changes.list", json!({})).unwrap();
    assert_eq!(list["changes"][0]["kind"], "initial");
    std::fs::write(
        git_dir.join("MERGE_HEAD"),
        "0123456789012345678901234567890123456789\n",
    )
    .unwrap();
    // The person's command fails as a command, and the notification is not shown.
    running.execute(ROLL_BACK_AGENT_CHANGE, Vec::new());
    settle_until(&running, "the error of the command", |running| {
        !running.messages().is_empty()
    });
    assert!(notification(&running, CONFIGURATION_REPOSITORY).is_none());
    let list = call(&running, "changes.list", json!({})).unwrap();
    assert_eq!(list["changes"][0]["kind"], "initial", "reading works");
    assert!(
        notification(&running, CONFIGURATION_REPOSITORY).is_none(),
        "reading tells nothing"
    );
    std::fs::write(profile.settings(), "[editor]\nautosave = true\n").unwrap();
    for _ in 0..2 {
        let error = call(
            &running,
            "changes.commit",
            json!({"paths": ["settings.toml"], "message": "autosave"}),
        )
        .unwrap_err();
        assert_eq!(
            error.code,
            ErrorCode::ChangesInTheMiddle.as_str(),
            "{error}"
        );
        assert!(error.fix.contains("--git-dir"), "{error}");
    }
    let told: Vec<String> = notifications(&running)
        .into_iter()
        .filter(|shown| shown.starts_with(CONFIGURATION_REPOSITORY))
        .collect();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(
        told[0].contains("a merge") && told[0].contains("--git-dir"),
        "{told:?}"
    );

    // No git at all: the person names one that is not there, in WebCyclone — the repository takes `git.path` when the
    // person saved the settings there, not when the file changed otherwise (docs/decisions/0102).
    std::fs::remove_file(git_dir.join("MERGE_HEAD")).unwrap();
    std::fs::write(profile.settings(), "[git]\npath = \"/nowhere/git\"\n").unwrap();
    running.cx.borrow().update(|cx| {
        let queue = webcyclone_app::agent_changes::queue(cx).expect("the queue");
        queue.saved_by_person(&profile.settings());
    });
    let error = call(
        &running,
        "changes.commit",
        json!({"paths": ["settings.toml"], "message": "git.path"}),
    )
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::ChangesNoGit.as_str(), "{error}");
    assert!(error.fix.contains("git.path"), "{error}");
    let told = notification(&running, CONFIGURATION_REPOSITORY).unwrap();
    assert!(told.contains("/nowhere/git"), "{told}");
}

/// AG-4: a file of a plugin the person saved in the editor of WebCyclone is theirs: `changes.commit` of the
/// plugin takes the file the agent changed and names the saved one as found.
#[gpui_kit::test]
fn ag4_a_file_of_the_settings_saved_in_the_editor_is_the_persons(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let config = config_of(&profile);
    copy(
        &example("acme.hello"),
        &config.join("plugins/acme.mine"),
        Some(("acme.hello", "acme.mine")),
    );
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    // The person opened the directory of the settings as a project.
    startup.project = config.clone();
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    let paths = Paths::new(&config);
    running.cx.borrow().update(|cx| {
        agent_changes::start(&paths, true, cx);
    });
    // Made in the background: a list waits in the queue behind it (`HEAD` is there before the first commit).
    call(&running, "changes.list", json!({})).unwrap();
    let main = "plugins/acme.mine/src/main.ts";
    running.open_file(main);
    running.input_at_once("// the person\n");
    running.execute(webcyclone_editor::SAVE, Vec::new());
    settle_until(&running, "the save", |_| {
        std::fs::read_to_string(config.join(main))
            .unwrap()
            .starts_with("// the person")
    });
    let readme = config.join("plugins/acme.mine/README.md");
    std::fs::write(&readme, "# the agent\n").unwrap();
    let committed = call(
        &running,
        "changes.commit",
        json!({"plugin": "acme.mine", "message": "a readme"}),
    )
    .unwrap();
    assert_eq!(texts(&committed["paths"]), ["plugins/acme.mine/README.md"]);
    assert_eq!(texts(&committed["found"]), [main]);
    // The rollback of the agent's change leaves the person's save.
    call(&running, "changes.rollback", json!({})).unwrap();
    assert!(
        std::fs::read_to_string(config.join(main))
            .unwrap()
            .starts_with("// the person")
    );
}

/// AG-4 (6a): a plugin an agent created is registered and its command runs; rolled back by the person, its folder,
/// its registration and its command are gone.
#[gpui_kit::test]
fn ag4_a_plugin_created_by_an_agent_and_rolled_back_is_gone(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, |_| {});
    first_frame(&running);
    let files = {
        let scratch = tempfile::tempdir().unwrap();
        copy(
            &example("acme.hello"),
            scratch.path(),
            Some(("acme.hello", "acme.made")),
        );
        let mut files = Vec::new();
        collect(scratch.path(), "", &mut files);
        files
    };
    let pending = running.cx.borrow().update(|cx| {
        agent_changes::change(
            cx,
            &agent_call(),
            "plugins.create",
            "plugin acme.made",
            vec!["plugins/acme.made/".to_owned()],
            move |root| {
                files
                    .iter()
                    .map(|(path, bytes)| {
                        webcyclone_config_repository::write_file(
                            root,
                            &format!("plugins/acme.made/{path}"),
                            bytes,
                        )
                    })
                    .collect()
            },
        )
    });
    wait(&running, pending).unwrap();
    settle_until(&running, "acme.made registered", |running| {
        status(running, "acme.made").is_some_and(|status| {
            matches!(status.state, PluginState::Registered | PluginState::Running)
        })
    });
    let greeted =
        running
            .app
            .runner
            .catalog()
            .run("acme.made.greet", Vec::new(), &Default::default());
    let greeted = wait(&running, greeted.expect("the command is there"));
    assert!(greeted.is_ok(), "{greeted:?}");

    run_command(&running, ROLL_BACK_AGENT_CHANGE, |running| {
        notification(running, AGENT_CHANGES_ROLLED_BACK).is_some()
    });
    settle_until(&running, "acme.made gone", |running| {
        status(running, "acme.made").is_none()
    });
    assert!(!config_of(&profile).join("plugins/acme.made").exists());
    assert!(
        running
            .app
            .runner
            .catalog()
            .run("acme.made.greet", Vec::new(), &Default::default())
            .is_err()
    );
}

/// AG-4, PL-21 (6b): a freeze an agent made, rolled back by the person, leaves the plugin a draft that runs.
#[gpui_kit::test]
fn ag4_pl21_a_freeze_rolled_back_is_a_draft_again(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, |config| {
        copy(
            &example("acme.hello"),
            &config.join("plugins/acme.hello"),
            None,
        );
    });
    first_frame(&running);
    settle_until(&running, "acme.hello registered", |running| {
        status(running, "acme.hello").is_some()
    });
    // `plugins.freeze` as step 5 makes it: the freeze of the host, its snapshot the commit.
    let plugins = running.app.plugins.clone();
    let pending = running.cx.borrow().update(|cx| {
        agent_changes::change(
            cx,
            &agent_call(),
            "plugins.freeze",
            "freeze acme.hello",
            vec!["plugins/acme.hello/".to_owned()],
            move |root| {
                block_on(plugins.freeze("acme.hello"))?;
                let frozen = root.join("plugins/acme.hello/frozen");
                let mut files = Vec::new();
                collect(&frozen, "", &mut files);
                Ok(files
                    .into_iter()
                    .map(|(path, bytes)| Written {
                        path: format!("plugins/acme.hello/frozen/{path}"),
                        bytes: Some(bytes),
                    })
                    .collect())
            },
        )
    });
    let frozen = wait(&running, pending).unwrap();
    assert!(
        frozen
            .paths
            .iter()
            .any(|path| path.ends_with("frozen/frozen.toml")),
        "{frozen:?}"
    );
    settle_until(&running, "acme.hello frozen", |running| {
        status(running, "acme.hello").is_some_and(|status| status.frozen)
    });

    run_command(&running, ROLL_BACK_AGENT_CHANGE, |running| {
        notification(running, AGENT_CHANGES_ROLLED_BACK).is_some()
    });
    settle_until(&running, "acme.hello a draft", |running| {
        status(running, "acme.hello").is_some_and(|status| !status.frozen)
    });
    assert!(
        !config_of(&profile)
            .join("plugins/acme.hello/frozen")
            .exists()
    );
    let greeted =
        running
            .app
            .runner
            .catalog()
            .run("acme.hello.greet", Vec::new(), &Default::default());
    let greeted = wait(&running, greeted.expect("the command is there"));
    assert!(greeted.is_ok(), "{greeted:?}");
}

/// The permissions a person gave `acme.todo` before, in the data directory (docs/decisions/0078).
const GRANTED: &str = "format = 1\n\n[[plugin]]\nid = \"acme.todo\"\nplace = \"global\"\n\
                       granted = [\"files.read:project\"]\n";

fn asks_to_read_files(status: &PluginStatus) -> bool {
    format!("{:?}", status.requested)
        .to_lowercase()
        .contains("project")
}

/// AG-4, AG-5 (6c, 6d): an agent narrows what `acme.todo` asks for in `plugin.toml` and commits it; its rollback
/// brings back what the person gave before, without a question. An agent widens it: the person is asked; the
/// rollback takes the question away and gives nothing new.
#[gpui_kit::test]
fn ag4_ag5_a_rollback_of_plugin_toml_gives_nothing_a_person_did_not(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, |config| {
        copy(
            &example("acme.todo"),
            &config.join("plugins/acme.todo"),
            None,
        );
        std::fs::write(config.join("plugin-permissions.toml"), GRANTED).unwrap();
    });
    first_frame(&running);
    settle_until(
        &running,
        "acme.todo registered with what it asks",
        |running| {
            status(running, "acme.todo")
                .is_some_and(|status| asks_to_read_files(&status) && status.asking.is_none())
        },
    );
    let manifest = config_of(&profile).join("plugins/acme.todo/plugin.toml");
    let wide = std::fs::read_to_string(&manifest).unwrap();

    // 6c: narrowed.
    let narrow: String = wide
        .lines()
        .filter(|line| !line.starts_with("files ="))
        .map(|line| format!("{line}\n"))
        .collect();
    std::fs::write(&manifest, &narrow).unwrap();
    call(
        &running,
        "changes.commit",
        json!({"plugin": "acme.todo", "message": "ask for less"}),
    )
    .unwrap();
    settle_until(&running, "acme.todo narrowed", |running| {
        status(running, "acme.todo").is_some_and(|status| !asks_to_read_files(&status))
    });
    let rolled = call(&running, "changes.rollback", json!({})).unwrap();
    assert_eq!(texts(&rolled["plugins"]), ["acme.todo"]);
    settle_until(&running, "acme.todo wide again", |running| {
        status(running, "acme.todo").is_some_and(|status| asks_to_read_files(&status))
    });
    let back = status(&running, "acme.todo").unwrap();
    assert!(back.asking.is_none(), "no question: {back:?}");
    assert_eq!(std::fs::read_to_string(&manifest).unwrap(), wide);

    // 6d: widened.
    let widened = wide.replace(
        "files = { read = [\"project\"] }",
        "files = { read = [\"project\"] }\nprocesses = [\"sh\"]",
    );
    assert_ne!(widened, wide);
    std::fs::write(&manifest, &widened).unwrap();
    call(
        &running,
        "changes.commit",
        json!({"plugin": "acme.todo", "message": "ask for sh"}),
    )
    .unwrap();
    settle_until(&running, "acme.todo asks", |running| {
        status(running, "acme.todo").is_some_and(|status| status.asking.is_some())
    });
    call(&running, "changes.rollback", json!({})).unwrap();
    settle_until(&running, "acme.todo asks no more", |running| {
        status(running, "acme.todo").is_some_and(|status| status.asking.is_none())
    });
    let after = status(&running, "acme.todo").unwrap();
    assert!(
        !format!("{:?}", after.granted).contains("sh"),
        "nothing new is granted: {after:?}"
    );
    assert_eq!(
        std::fs::read_to_string(config_of(&profile).join("plugin-permissions.toml")).unwrap(),
        GRANTED,
        "the answers of the person are as they were"
    );
}

/// The files of a folder, relative, without hidden names.
fn collect(folder: &Path, prefix: &str, into: &mut Vec<(String, Vec<u8>)>) {
    for entry in std::fs::read_dir(folder).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let relative = format!("{prefix}{name}");
        if entry.file_type().unwrap().is_dir() {
            collect(&entry.path(), &format!("{relative}/"), into);
        } else {
            into.push((relative, std::fs::read(entry.path()).unwrap()));
        }
    }
}

/// The time of the processor this process used so far, as the system says it (`ps`).
fn processor_time() -> Duration {
    let output = std::process::Command::new("/bin/ps")
        .args(["-o", "time=", "-p", &std::process::id().to_string()])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    // `m:ss.cc` or `h:mm:ss.cc`.
    let seconds = text.split(':').fold(0.0, |total, part| {
        total * 60.0 + part.parse::<f64>().unwrap_or(0.0)
    });
    Duration::from_secs_f64(seconds)
}

/// AR-4, AG-4 (the lesson of docs/decisions/0066): with the watcher of the system on the folder of the global
/// plugins and the watch of the settings files as the product has them, a hundred runs of `git status` and a hundred
/// commits of the repository read no folder of a plugin and no settings file again — in both places of the
/// directory of git (`configuration.git` in the data directory, and in the directory of the settings as with
/// `WEBCYCLONE_CONFIG_DIR`); then the process rests: nothing is read and the processor is not used.
#[test]
fn ar4_ag4_commits_and_statuses_wake_no_watcher_and_the_process_rests() {
    use std::sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    };
    use webcyclone_config_repository::{Actor, Changes, Layout, Repository, Scope};
    use webcyclone_core::{
        Runtime, SettingsFiles, SettingsStore, WATCH_INTERVAL,
        testing::{TestHost, ThreadRuntime, eventually},
    };
    use webcyclone_plugin_host::{
        Settings,
        lifecycle::{
            GrantAsked, PAUSE, ProcessPlugins, ProcessSettings, ProjectParts, ProjectPlugins,
        },
    };

    for merged in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(root.path()).unwrap();
        let (config, project) = (base.join("settings"), base.join("project"));
        let data = if merged {
            config.clone()
        } else {
            base.join("data")
        };
        for dir in [&config, &project, &data] {
            std::fs::create_dir_all(dir).unwrap();
        }
        copy(
            &example("acme.hello"),
            &config.join("plugins/acme.hello"),
            None,
        );
        std::fs::write(config.join("settings.toml"), "a = 1\n").unwrap();
        let process = ProcessPlugins::new(ProcessSettings {
            global: Some(config.join("plugins")),
            cache: Some(cache()),
            safe_mode: false,
            watch_the_disk: true,
            host: Settings {
                cache: None,
                threads: 1,
                limits: Default::default(),
            },
            data: Some(data.clone()),
        });
        let runtime: Arc<dyn Runtime> = Arc::new(ThreadRuntime);
        let test = TestHost::at(&project, runtime.clone());
        let plugins = ProjectPlugins::start(
            &process,
            ProjectParts {
                calls: test.calls.clone(),
                services: test.host(),
                runtime: runtime.clone(),
                root: project.clone(),
                trust: test.trust.clone(),
                changes: None,
                decision: Arc::new(GrantAsked),
                tell: Arc::new(|_| {}),
                withdraw: Arc::new(|_| {}),
            },
        );
        eventually(|| {
            plugins
                .statuses()
                .iter()
                .any(|status| status.id == "acme.hello")
        });
        let settings = SettingsStore::new(
            test.calls.clone(),
            runtime.clone(),
            SettingsFiles {
                user: Some(config.join("settings.toml")),
                project: None,
            },
        );
        block_on(settings.reload()).unwrap();
        settings.watch(WATCH_INTERVAL);
        let readings = Arc::new(AtomicU64::new(0));
        let mut files = settings.subscribe_files();
        let counting = readings.clone();
        std::thread::spawn(move || {
            while block_on(files.next()).is_some() {
                counting.fetch_add(1, Ordering::SeqCst);
            }
        });
        let changes = Changes::start(Repository::searching(
            Layout::separate(&config, &data),
            std::env::var_os("PATH"),
        ));
        block_on(changes.ensure()).unwrap();
        let settled = || std::thread::sleep(PAUSE * 4 + WATCH_INTERVAL * 2);
        settled();
        let (looks, read) = (plugins.looks_at_folders(), readings.load(Ordering::SeqCst));
        let agent = || Actor::Agent("test-agent".into());

        // A hundred runs of `git status`: nothing of the agent to commit.
        for _ in 0..100 {
            let nothing = block_on(changes.commit(
                agent(),
                "nothing",
                "",
                Scope::Paths(vec!["keymap.toml".into()]),
            ));
            assert!(nothing.is_err());
        }
        // A hundred commits of what the agent wrote into a file of the configuration that no watcher reads.
        for number in 0..100 {
            let text = format!("\"cmd-{number}\" = \"x\"\n");
            block_on(changes.change(
                agent(),
                "keymap.bind",
                "a key",
                vec!["keymap.toml".into()],
                move |root| {
                    Ok(vec![webcyclone_config_repository::write_file(
                        root,
                        "keymap.toml",
                        text.as_bytes(),
                    )?])
                },
            ))
            .unwrap();
        }
        settled();
        let what = if merged {
            "in the directory of the settings"
        } else {
            "in the data directory"
        };
        assert_eq!(
            plugins.looks_at_folders(),
            looks,
            "{what}: a folder of a plugin was read again"
        );
        assert_eq!(
            readings.load(Ordering::SeqCst),
            read,
            "{what}: the settings were read again"
        );

        // At rest: nothing wakes the process.
        let before = processor_time();
        std::thread::sleep(Duration::from_secs(3));
        let used = processor_time().saturating_sub(before);
        assert_eq!(plugins.looks_at_folders(), looks, "{what}: looked at rest");
        assert_eq!(
            readings.load(Ordering::SeqCst),
            read,
            "{what}: read at rest"
        );
        assert!(
            used < Duration::from_millis(60),
            "{what}: {used:?} of the processor in 3 s at rest"
        );
        // The watchers see: an edit of a file of a plugin and of the settings is read.
        std::fs::write(config.join("plugins/acme.hello/README.md"), "# edited\n").unwrap();
        eventually(|| plugins.looks_at_folders() > looks);
        std::fs::write(config.join("settings.toml"), "a = 2\n").unwrap();
        eventually(|| readings.load(Ordering::SeqCst) > read);
        plugins.close();
    }
}

/// AG-4: a setting the person changed — the window Settings and the commands write with the service of the
/// settings — is theirs: the agent's `changes.commit` of `settings.toml` finds it and takes nothing.
#[gpui_kit::test]
fn ag4_a_setting_the_person_changed_is_theirs(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, |_| {});
    let call_set = running
        .app
        .settings
        .set(SettingsLayer::User, "editor.autosave", true)
        .unwrap();
    wait(&running, call_set).unwrap();
    assert!(
        std::fs::read_to_string(profile.settings())
            .unwrap()
            .contains("autosave = true")
    );
    let error = call(
        &running,
        "changes.commit",
        json!({"paths": ["settings.toml"], "message": "autosave"}),
    )
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::ChangesNothing.as_str(), "{error}");
    assert!(error.message.contains("settings.toml"), "{error}");
    let list = call(&running, "changes.list", json!({"limit": 1})).unwrap();
    assert_eq!(list["changes"][0]["kind"], "found");
}

/// Waits until `done` while the threads of the host and of the repository work, the clock of the test moved as much
/// as the real one: a limit of the core — 5 s for a command of the window Plugins — is as long as for a person.
/// [`settle_until`] moves it 100 ms a round of 5 ms, and a freeze that took half a second of a busy machine was
/// ended by the limit of its command (step 10 of stage 5: the card "the handler did not answer within 5000 ms").
#[cfg(feature = "builtin-plugins")]
fn settle_in_real_time(
    running: &Running,
    what: &str,
    limit: Duration,
    done: impl Fn(&Running) -> bool,
) {
    let started = Instant::now();
    let mut moved = Duration::ZERO;
    while !done(running) {
        let now = started.elapsed();
        assert!(
            now < limit,
            "not done in {limit:?}: {what}; notifications {:?}; messages {:?}; statuses {:?}",
            notifications(running),
            running.messages(),
            running.app.plugins.statuses()
        );
        running.cx.borrow().executor().advance_clock(now - moved);
        moved = now;
        running.settle();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// AG-4: the person froze a plugin in the window Plugins while an agent edited it: `frozen/` is the person's, the
/// agent's commit is its own file, and its rollback leaves the plugin frozen.
#[cfg(feature = "builtin-plugins")]
#[gpui_kit::test]
fn ag4_a_freeze_of_the_person_is_theirs(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, |config| {
        copy(
            &example("acme.hello"),
            &config.join("plugins/acme.hello"),
            None,
        );
    });
    first_frame(&running);
    settle_until(&running, "acme.hello registered", |running| {
        status(running, "acme.hello").is_some()
    });
    // The person used the plugin before: its code is loaded. The engine compiled the first time — seconds in a debug
    // build, minutes when every test compiles at once — is not the subject here, and a freeze that waits for it longer
    // than the limit of the command of the window is told the person as a failed action.
    running.execute("acme.hello.greet", Vec::new());
    settle_in_real_time(
        &running,
        "acme.hello loaded",
        Duration::from_secs(300),
        |running| {
            status(running, "acme.hello").is_some_and(|status| status.state == PluginState::Running)
        },
    );
    let folder = config_of(&profile).join("plugins/acme.hello");
    std::fs::write(folder.join("README.md"), "# the agent\n").unwrap();
    let plugin = vec![webcyclone_core::api::commands::Argument::new(
        webcyclone_builtin_plugins::PLUGIN,
        "acme.hello",
    )];
    running.execute("plugins.freeze", plugin);
    settle_in_real_time(
        &running,
        "acme.hello frozen",
        Duration::from_secs(60),
        |running| status(running, "acme.hello").is_some_and(|status| status.frozen),
    );
    let committed = call(
        &running,
        "changes.commit",
        json!({"plugin": "acme.hello", "message": "a readme"}),
    )
    .unwrap();
    assert_eq!(texts(&committed["paths"]), ["plugins/acme.hello/README.md"]);
    let found = texts(&committed["found"]);
    assert!(
        !found.is_empty()
            && found
                .iter()
                .all(|path| path.starts_with("plugins/acme.hello/frozen/")),
        "{found:?}"
    );
    call(&running, "changes.rollback", json!({})).unwrap();
    assert!(folder.join("frozen/frozen.toml").exists());
}

/// The directory of git of the repository of the configuration of a profile (docs/decisions/0094).
fn git_dir(profile: &Profile) -> PathBuf {
    webcyclone_config_repository::Layout::of(&Paths::new(config_of(profile))).git_dir
}

/// The channel of the control API as the product starts it: with the repository of the configuration of the files of
/// the user (`ControlStartup::configuration`).
fn start_control(running: &Running, profile: &Profile, safe_mode: bool) {
    let paths = Paths::new(config_of(profile));
    let data = paths.data_dir().to_owned();
    let mut startup = ControlStartup::new(data, Some(paths.settings()), safe_mode);
    startup.configuration = Some(paths);
    let task = running.cx.borrow().update(|cx| control::start(startup, cx));
    task.detach();
    running.settle();
}

fn socket_of(running: &Running) -> Option<PathBuf> {
    running.cx.borrow().read(control::socket_path)
}

/// The start of the application opens the repository that is there, without making one (`application::run`).
fn open_as_the_application_does(running: &Running, profile: &Profile) {
    let paths = Paths::new(config_of(profile));
    running.cx.borrow().update(|cx| {
        agent_changes::start(&paths, false, cx);
    });
}

/// AG-4: the repository of the configuration is made when the server of the control API starts, before an agent can
/// change anything: its job is the first of the queue, so a list behind it sees the first commit.
#[gpui_kit::test]
fn ag4_the_repository_is_made_when_the_control_api_starts(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx);
    running.cx.borrow().executor().allow_parking();
    open_as_the_application_does(&running, &profile);
    let listed = call(&running, "changes.list", json!({})).unwrap();
    assert_eq!(listed, json!({"changes": []}));
    assert!(!git_dir(&profile).exists(), "nothing before the server");
    start_control(&running, &profile, false);
    assert!(socket_of(&running).is_some(), "the server runs");
    let listed = call(&running, "changes.list", json!({})).unwrap();
    assert!(
        git_dir(&profile).join("HEAD").exists(),
        "the server made the repository: {listed}"
    );
    assert_eq!(listed["changes"][0]["kind"], "initial", "{listed}");
}

/// AG-4, AG-5: with `--safe-mode` the server runs and reads, and no repository is made (question 8 of the report of
/// step 6).
#[gpui_kit::test]
fn ag4_ag5_with_safe_mode_the_control_api_makes_no_repository(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx);
    running.cx.borrow().executor().allow_parking();
    open_as_the_application_does(&running, &profile);
    start_control(&running, &profile, true);
    assert!(
        socket_of(&running).is_some(),
        "the server runs in safe mode"
    );
    let listed = call(&running, "changes.list", json!({})).unwrap();
    assert_eq!(listed, json!({"changes": []}));
    assert!(
        !git_dir(&profile).exists(),
        "--safe-mode makes no repository"
    );
}

/// AG-4: with `app.control-api = false` no repository is made, and turning the setting on without a restart makes it
/// together with the server.
#[gpui_kit::test]
fn ag4_with_the_control_api_off_no_repository_is_made_and_turning_it_on_makes_it(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    std::fs::write(profile.settings(), "[app]\ncontrol-api = false\n").unwrap();
    let running = profile.start(cx);
    running.cx.borrow().executor().allow_parking();
    open_as_the_application_does(&running, &profile);
    start_control(&running, &profile, false);
    assert_eq!(socket_of(&running), None, "off");
    let listed = call(&running, "changes.list", json!({})).unwrap();
    assert_eq!(listed, json!({"changes": []}));
    assert!(!git_dir(&profile).exists(), "off: no repository");

    std::fs::write(profile.settings(), "[app]\ncontrol-api = true\n").unwrap();
    running.read_files_again();
    settle_until(&running, "the server runs", |running| {
        socket_of(running).is_some()
    });
    let listed = call(&running, "changes.list", json!({})).unwrap();
    assert!(git_dir(&profile).join("HEAD").exists(), "{listed}");
    assert_eq!(listed["changes"][0]["kind"], "initial", "{listed}");
}

/// AG-4: with the control API off, a repository that is there is opened and read — the person rolls back what agents
/// did before — and nothing is made.
#[gpui_kit::test]
fn ag4_with_the_control_api_off_a_repository_that_is_there_is_read(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let paths = Paths::new(config_of(&profile));
    let made = Changes::start(Repository::searching(
        Layout::of(&paths),
        std::env::var_os("PATH"),
    ));
    block_on(made.ensure()).unwrap();
    drop(made);
    std::fs::write(profile.settings(), "[app]\ncontrol-api = false\n").unwrap();
    let running = profile.start(cx);
    running.cx.borrow().executor().allow_parking();
    open_as_the_application_does(&running, &profile);
    start_control(&running, &profile, false);
    assert_eq!(socket_of(&running), None, "off");
    let listed = call(&running, "changes.list", json!({})).unwrap();
    assert_eq!(listed["changes"][0]["kind"], "initial", "{listed}");
}

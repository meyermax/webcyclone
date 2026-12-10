//! What a person does to a third-party plugin in the window Plugins while its code is loaded longer than the limit of a
//! command (the debts of the acceptance of stage 5, finding 2, docs/decisions/0109): the command of the built-in plugin
//! `plugins` holds its limit while it waits for the code of the other plugin, as a handler of the host does
//! (docs/decisions/0104). The action happens once the code is loaded, or is refused with what it waited for — never
//! with "do less work in the handler", and never done after the person was told it was not.
//!
//! The loading is made longer by the seam of the host (`ProjectPlugins::delay_loading`) on the clock of the test, which
//! the core's limits share: the clock jumps past the limit of a command at once, then follows the time of the wall
//! while the threads of the host load the plugin (step 10 of stage 5: a clock faster than the wall ends real work).

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use gpui_kit::TestAppContext;
use webcyclone_core::api::commands::Argument;
use webcyclone_plugin_host::lifecycle::{PluginState, PluginStatus};

use crate::support::{Profile, Running};

const ID: &str = "acme.slow";

/// How much later each version of the plugin is made: longer than the limit of a command (5 s).
const LOADING: Duration = Duration::from_secs(7);

fn cache() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("plugin-lifecycle-cache")
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A global plugin with one command; it asks for nothing.
fn plugin(config: &Path) {
    let folder = config.join("plugins").join(ID);
    write(
        &folder.join("plugin.toml"),
        &format!(
            "id = \"{ID}\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\nimplementation = \
             \"ts\"\nmain = \"src/main.ts\"\n[[command]]\nid = \"{ID}.go\"\ntitle-key = \"go\"\n"
        ),
    );
    write(
        &folder.join("strings/en.toml"),
        "name = \"Slow\"\ngo = \"Slow: Go\"\n",
    );
    write(
        &folder.join("src/main.ts"),
        "import type { Plugin } from \"webcyclone:plugin\";\n\
         export default { commandHandler: { run() { console.log(\"went\"); } } } satisfies Plugin;\n",
    );
}

/// The application with the plugin registered and the first frame drawn; `waking`: the limit of the host for the
/// loading. Show Plugin Folder shows nothing: the tests see what it would show.
fn start(cx: &TestAppContext, waking: Duration) -> (Arc<Mutex<Vec<PathBuf>>>, Running) {
    let profile = Profile::new();
    plugin(profile.settings().parent().unwrap());
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    startup.plugins.limits.waking = waking;
    let revealed = Arc::<Mutex<Vec<PathBuf>>>::default();
    let showing = revealed.clone();
    startup.plugins.reveal = Some(Arc::new(move |folder: &Path| {
        showing.lock().unwrap().push(folder.to_owned());
    }));
    let running = profile.start_with(startup, &cx.clone());
    running.cx.borrow().executor().allow_parking();
    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
    in_real_time(&running, "registered", Duration::from_secs(60), |running| {
        status(running).is_some_and(|status| status.state == PluginState::Registered)
    });
    (revealed, running)
}

fn status(running: &Running) -> Option<PluginStatus> {
    let statuses = running.app.plugins.statuses().into_iter();
    statuses.into_iter().find(|status| status.id == ID)
}

/// What the person is shown: the cards of the window and the notifications.
fn shown(running: &Running) -> Vec<String> {
    let mut shown = running.messages();
    let notifications = running.app.services.notifications.shown("en");
    shown.extend(
        notifications
            .into_iter()
            .map(|notification| notification.text),
    );
    shown
}

/// The person runs a command of the window Plugins on the plugin, as its button does; the answer of the question of
/// Unfreeze, as its button does.
fn act(running: &Running, command: &str) {
    let plugin = vec![Argument::new(webcyclone_builtin_plugins::PLUGIN, ID)];
    match command {
        "plugins.unfreeze-confirmed" => {
            running
                .app
                .runner
                .run_confirmed("plugins.confirm-unfreeze", plugin);
            running.settle();
        }
        _ => running.execute(command, plugin),
    }
}

/// Waits until `done` while the threads of the host work, the clock of the test moved as much as the one of the wall.
fn in_real_time(running: &Running, what: &str, limit: Duration, done: impl Fn(&Running) -> bool) {
    let started = Instant::now();
    let mut moved = Duration::ZERO;
    while !done(running) {
        let now = started.elapsed();
        assert!(
            now < limit,
            "not done in {limit:?}: {what}; shown {:?}; status {:?}",
            shown(running),
            status(running)
        );
        running.cx.borrow().executor().advance_clock(now - moved);
        moved = now;
        running.settle();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The clock of the test jumps by `by` at once: past the limit of a command and the loading of the seam together.
fn jump(running: &Running, by: Duration) {
    running.cx.borrow().executor().advance_clock(by);
    running.settle();
}

/// What the person was told that blames the handler of the window Plugins.
fn blamed(running: &Running) -> Vec<String> {
    let shown = shown(running).into_iter();
    shown
        .filter(|text| text.contains("do less work") || text.contains("did not answer within"))
        .collect()
}

/// PL-3, AG-6, UI-1 (docs/decisions/0109): the person freezes a plugin whose code is loaded for 7 s — longer than the
/// limit of a command of the window Plugins, 5 s —: the freeze happens once the code is loaded, and the person is
/// told nothing about the limit of a handler. Before 0109 the card said "the handler did not answer within 5000 ms. To
/// fix it: do less work in the handler", and the plugin was not frozen.
#[cfg(feature = "builtin-plugins")]
#[gpui_kit::test]
fn pl3_ag6_ui1_a_freeze_of_the_person_while_the_plugin_loads_longer_than_a_command_happens(
    cx: &mut TestAppContext,
) {
    let (_, running) = start(cx, Duration::from_secs(60));
    running.app.plugins.delay_loading(Some(LOADING));
    act(&running, "plugins.freeze");
    jump(&running, LOADING + Duration::from_millis(100));
    in_real_time(&running, "frozen", Duration::from_secs(120), |running| {
        status(running).is_some_and(|status| status.frozen) || !blamed(running).is_empty()
    });
    assert_eq!(
        blamed(&running),
        Vec::<String>::new(),
        "the wait is not the handler's"
    );
    assert!(status(&running).unwrap().frozen);
}

/// PL-3, AG-6, UI-1, REL-1 (docs/decisions/0109): with the limit of the loading of the host by default — 5 s —, the
/// same freeze is refused by the host with what it waited for, `plugin.loading` and its advice, not with the limit of
/// a handler; and once the person was told so, the freeze does not happen later, when the loading is over.
#[cfg(feature = "builtin-plugins")]
#[gpui_kit::test]
fn pl3_ag6_ui1_rel1_a_freeze_refused_while_the_plugin_loads_says_why_and_does_not_happen_later(
    cx: &mut TestAppContext,
) {
    let (_, running) = start(cx, Duration::from_secs(5));
    running.app.plugins.delay_loading(Some(LOADING));
    act(&running, "plugins.freeze");
    jump(&running, LOADING + Duration::from_millis(100));
    let refused = |running: &Running| {
        shown(running).into_iter().find(|text| {
            text.contains("still being loaded") || text.contains("did not answer within")
        })
    };
    in_real_time(&running, "refused", Duration::from_secs(60), |running| {
        refused(running).is_some()
    });
    let refusal = refused(&running).unwrap();
    assert!(
        refusal.contains("still being loaded") && refusal.contains("run it again in a moment"),
        "{refusal}"
    );
    assert_eq!(blamed(&running), Vec::<String>::new());
    // The loading goes on and ends: the plugin runs, and it is still not frozen.
    in_real_time(&running, "loaded", Duration::from_secs(120), |running| {
        status(running).is_some_and(|status| status.state == PluginState::Running)
    });
    let since = Instant::now();
    in_real_time(&running, "a while", Duration::from_secs(60), |_| {
        since.elapsed() > Duration::from_secs(3)
    });
    jump(&running, Duration::from_secs(30));
    assert!(!status(&running).unwrap().frozen, "{:?}", shown(&running));
}

/// REL-1, UI-1 (docs/decisions/0109): a freeze that waits longer than the net of the core — the loading takes 40 s, the
/// limit of the host for it is 120 s — ends with the net's card, which does not blame the handler; the work the host
/// goes on with after that writes nothing: the plugin is not frozen when the loading is over.
#[cfg(feature = "builtin-plugins")]
#[gpui_kit::test]
fn rel1_ui1_a_freeze_ended_by_the_net_of_the_core_does_not_happen_later(cx: &mut TestAppContext) {
    // The limit of the loading of the host is past the net and the loading together: the freeze goes on after the net.
    let (_, running) = start(cx, Duration::from_secs(120));
    let loading = Duration::from_secs(40);
    running.app.plugins.delay_loading(Some(loading));
    act(&running, "plugins.freeze");
    jump(
        &running,
        webcyclone_core::PREPARING_LIMIT + Duration::from_millis(100),
    );
    let ended = |running: &Running| {
        shown(running).into_iter().find(|text| {
            text.contains("waited longer than") || text.contains("did not answer within")
        })
    };
    in_real_time(
        &running,
        "ended by the net",
        Duration::from_secs(60),
        |running| ended(running).is_some(),
    );
    let card = ended(&running).unwrap();
    assert!(
        card.contains("waited longer than") && !card.contains("less work"),
        "{card}"
    );
    jump(&running, loading);
    in_real_time(&running, "loaded", Duration::from_secs(120), |running| {
        status(running).is_some_and(|status| status.state == PluginState::Running)
    });
    let since = Instant::now();
    in_real_time(&running, "a while", Duration::from_secs(60), |_| {
        since.elapsed() > Duration::from_secs(3)
    });
    assert!(!status(&running).unwrap().frozen, "{:?}", shown(&running));
    let folder = running
        .app
        .plugins
        .statuses()
        .into_iter()
        .find(|status| status.id == ID);
    let frozen = folder.unwrap().folder.join("frozen");
    assert!(!frozen.exists(), "nothing of the freeze is written");
}

/// PL-3, AG-6 (docs/decisions/0109), a guard by the table of the permissions of the core (`PERMISSION_RULES`): every
/// function of the service `plugins` — the service through which a built-in plugin acts on a third-party one — is
/// either one that a command of the window Plugins runs, and is run here on a plugin whose code is loaded for 7 s,
/// without a word about the limit of a handler, or one that answers from what the host knows, said here why. A
/// function added to the service fails this test until it is one or the other.
#[cfg(feature = "builtin-plugins")]
#[gpui_kit::test]
fn pl3_ag6_every_function_of_the_service_plugins_waits_without_the_limit_of_a_command(
    cx: &mut TestAppContext,
) {
    // The command of the window Plugins that runs the function, in the order the test runs them; `None`: why the
    // function does not wait for the code of a plugin.
    let run_by = |function: &str| -> Result<Vec<&'static str>, &'static str> {
        match function {
            "plugins.reload" => Ok(vec!["plugins.reload"]),
            "plugins.freeze" => Ok(vec!["plugins.freeze"]),
            "plugins.unfreeze" => Ok(vec!["plugins.unfreeze-confirmed"]),
            "plugins.start-recording" => Ok(vec!["plugins.record"]),
            "plugins.stop-recording" => Ok(vec!["plugins.stop-recording"]),
            "plugins.set-enabled" => Ok(vec!["plugins.disable", "plugins.enable"]),
            "plugins.show-folder" => Ok(vec!["plugins.show-folder"]),
            "plugins.all" | "plugins.console" => Err("answers from the statuses the host keeps"),
            "plugins.changed" => {
                Err("waits for a change of a status, in the background task of the window")
            }
            "plugins.agent-session" => Err(
                "writes a folder of the data directory; no code of a third-party plugin runs for it",
            ),
            other => panic!(
                "{other} is a new function of the service plugins: run it here with the command that uses it, or say \
                 why it does not wait for the code of a plugin (docs/decisions/0109)"
            ),
        }
    };
    let rules = webcyclone_core::PERMISSION_RULES.iter();
    let functions: Vec<&str> = rules
        .map(|(function, _)| *function)
        .filter(|function| function.starts_with("plugins."))
        .collect();
    let mut commands = Vec::new();
    for function in &functions {
        if let Ok(run) = run_by(function) {
            commands.extend(run);
        }
    }
    // Freeze first: unfreeze needs a frozen plugin; the recording before the reload is ended by it.
    let order = [
        "plugins.freeze",
        "plugins.unfreeze-confirmed",
        "plugins.reload",
        "plugins.record",
        "plugins.stop-recording",
        "plugins.show-folder",
        "plugins.disable",
        "plugins.enable",
    ];
    commands.sort_by_key(|command| order.iter().position(|known| known == command));
    assert_eq!(commands.len(), order.len(), "{commands:?}");

    let (revealed, running) = start(cx, Duration::from_secs(60));
    running.app.plugins.delay_loading(Some(LOADING));
    for command in commands {
        act(&running, command);
        jump(&running, LOADING + Duration::from_millis(100));
        let done = |running: &Running| match command {
            "plugins.freeze" => status(running).is_some_and(|status| status.frozen),
            "plugins.unfreeze-confirmed" => status(running).is_some_and(|status| !status.frozen),
            "plugins.reload" => {
                status(running).is_some_and(|status| status.state == PluginState::Running)
            }
            "plugins.record" => status(running).is_some_and(|status| status.recording.is_some()),
            "plugins.stop-recording" => {
                status(running).is_some_and(|status| status.recording.is_none())
            }
            "plugins.show-folder" => !revealed.lock().unwrap().is_empty(),
            "plugins.disable" => {
                status(running).is_some_and(|status| status.state == PluginState::Disabled)
            }
            _ => status(running).is_some_and(|status| status.state != PluginState::Disabled),
        };
        in_real_time(&running, command, Duration::from_secs(120), |running| {
            done(running) || !blamed(running).is_empty()
        });
        assert_eq!(blamed(&running), Vec::<String>::new(), "{command}");
    }
}

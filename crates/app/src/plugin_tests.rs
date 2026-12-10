//! Run Plugin Tests (AG-11, UI-1, docs/decisions/0098): a person replays the recordings of a plugin of the project —
//! the one named by the argument `plugin`, or each third-party plugin of the project that has recordings — against its
//! current code, and a notification says how many passed and where the first difference is. No window of results:
//! the agent reads every difference with the method `plugins.test`.
//!
//! The command is not one only a person runs (`core::PERSON_ONLY_COMMANDS`): a replay changes nothing and gives
//! nothing out — no service runs, nothing is written —, and an agent has the same through `plugins.test`.

use std::time::{Duration, Instant};

use gpui_kit::{App, WindowId};
use rust_i18n::t;
use webcyclone_core::api::{
    commands::Argument, errors::ApiError, notifications::Notifications as _,
    texts::MessageArgument, values::Value,
};
use webcyclone_plugin_host::{
    lifecycle::{PluginState, PluginStatus, ProjectPlugins, Tested},
    recording::replay::Bounds,
};
use webcyclone_ui::commands;

use crate::{Application, projects};

/// The command of Find Action; the argument `plugin` names one plugin.
pub const RUN_PLUGIN_TESTS: &str = "app.run-plugin-tests";
/// Every recording of the plugins tested passed.
pub const PLUGIN_TESTS_PASSED: &str = "app.plugin-tests-passed";
/// A recording did not pass, or could not be replayed: the first difference.
pub const PLUGIN_TESTS_FAILED: &str = "app.plugin-tests-failed";
/// No plugin to test has recordings.
pub const NO_PLUGIN_TESTS: &str = "app.no-plugin-tests";

/// The time the tests of all the plugins of the project take at most.
const LIMIT: Duration = Duration::from_secs(300);

/// The command of the window of the project.
pub(crate) fn add_commands(here: WindowId, cx: &mut App) {
    commands::add_window_command(
        here,
        RUN_PLUGIN_TESTS,
        move |args: Vec<Argument>, _, cx: &mut App| {
            run(here, &args, cx);
            Ok(())
        },
        cx,
    );
}

/// What one plugin gave.
enum Outcome {
    Tested(String, Tested),
    /// It has no recordings: not said when the person did not name it.
    Nothing,
    Refused(String, ApiError),
}

fn run(here: WindowId, args: &[Argument], cx: &mut App) {
    let Some(project) = projects::project_of(here, cx) else {
        return;
    };
    let named = args
        .iter()
        .find(|arg| arg.name == "plugin")
        .and_then(|arg| match &arg.value {
            Value::Text(id) => Some(id.clone()),
            _ => None,
        });
    let statuses = project.plugins.statuses();
    let plugins: Vec<(String, String)> = match &named {
        Some(id) => vec![(id.clone(), name_of(&statuses, id))],
        None => testable(&statuses),
    };
    // Without a plugin to test, the answer comes at once: nothing runs.
    if plugins.is_empty() {
        say_none(&project);
        return;
    }
    let tests = project.plugins.clone();
    let asked = named.is_some();
    let operations = project.registry.operations();
    cx.spawn(async move |_| {
        let outcomes = test_each(&tests, plugins, asked, operations).await;
        tell(&project, outcomes);
    })
    .detach();
}

/// The third-party plugins whose code may run, each once — the global one where both are (PL-20) — by id.
fn testable(statuses: &[PluginStatus]) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    let mut statuses: Vec<&PluginStatus> = statuses.iter().collect();
    statuses.sort_by(|a, b| (&a.id, a.origin).cmp(&(&b.id, b.origin)));
    for status in statuses {
        let off = matches!(
            status.state,
            PluginState::Disabled | PluginState::SafeMode | PluginState::UntrustedProject
        );
        if off || found.iter().any(|(id, _)| *id == status.id) {
            continue;
        }
        let name = status.name.clone().unwrap_or_else(|| status.id.clone());
        found.push((status.id.clone(), name));
    }
    found
}

fn name_of(statuses: &[PluginStatus], id: &str) -> String {
    let status = statuses.iter().find(|status| status.id == id);
    status
        .and_then(|status| status.name.clone())
        .unwrap_or_else(|| id.to_owned())
}

async fn test_each(
    plugins: &ProjectPlugins,
    each: Vec<(String, String)>,
    asked: bool,
    operations: Option<webcyclone_core::Operations>,
) -> Vec<Outcome> {
    let deadline = Instant::now() + LIMIT;
    // The sender lives as long as the tests, unless the person stops them with the button of their operation (UI-10):
    // then every test ends where it is, as with a closed caller (`Bounds::stop`).
    let (waiting, stop) = async_channel::bounded::<()>(1);
    let waiting = std::sync::Arc::new(std::sync::Mutex::new(Some(waiting)));
    let mut outcomes = Vec::new();
    for (id, name) in each {
        let _operation = operations.as_ref().map(|operations| {
            let title = webcyclone_core::CoreText::TestingPlugin { name: name.clone() };
            let operation = operations.begin(webcyclone_core::OperationText::Core(title));
            let stopping = waiting.clone();
            operation.set_stop(Some(std::sync::Arc::new(move || {
                let stopped = stopping
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .take();
                drop(stopped);
            })));
            operation
        });
        let bounds = Bounds {
            deadline,
            stop: stop.clone(),
            differences: 200,
        };
        let outcome = match plugins.test(&id, None, bounds, 1).await {
            Ok(tested) => Outcome::Tested(name, tested),
            Err(error) if error.code == "recording.none" && !asked => Outcome::Nothing,
            Err(error) => Outcome::Refused(name, error),
        };
        outcomes.push(outcome);
    }
    outcomes
}

fn tell(project: &Application, outcomes: Vec<Outcome>) {
    let mut summary = Vec::new();
    let mut first = None;
    let mut failed = false;
    for outcome in outcomes {
        match outcome {
            Outcome::Nothing => {}
            Outcome::Tested(plugin, tested) => {
                let total = tested.recordings.len();
                let passed = tested
                    .recordings
                    .iter()
                    .filter(|replayed| replayed.passed())
                    .count();
                failed |= !tested.passed();
                let failing = tested.recordings.iter().find_map(|replayed| {
                    let difference = replayed
                        .differences
                        .iter()
                        .find(|difference| difference.kind.fails())?;
                    Some((difference.place.clone(), difference.message.clone()))
                });
                if first.is_none()
                    && let Some((place, message)) = failing
                {
                    first = Some(first_text(&plugin, &place, &message));
                }
                summary.push(of_plugin(&plugin, passed, total));
            }
            Outcome::Refused(plugin, error) => {
                failed = true;
                let message = format!("{}: {}", error.code, error.message);
                if first.is_none() {
                    first = Some(first_text(&plugin, &error.place, &message));
                }
                summary.push(not_run(&plugin, &message));
            }
        }
    }
    if summary.is_empty() {
        say_none(project);
        return;
    }
    let summary = summary.join("; ");
    let told = match failed {
        false => project.services.notifications.show(
            PLUGIN_TESTS_PASSED.into(),
            vec![argument("summary", summary)],
        ),
        true => project.services.notifications.show(
            PLUGIN_TESTS_FAILED.into(),
            vec![
                argument("summary", summary),
                argument("first", first.unwrap_or_default()),
            ],
        ),
    };
    if let Err(error) = told {
        project.messages.not_used(vec![error]);
    }
}

fn of_plugin(plugin: &str, passed: usize, total: usize) -> String {
    let (p, n, a) = (plugin, passed.to_string(), total.to_string());
    t!("plugin_tests.of", plugin = p, passed = n, total = a).into_owned()
}

fn not_run(plugin: &str, message: &str) -> String {
    let (p, m) = (plugin, message);
    t!("plugin_tests.not_run", plugin = p, message = m).into_owned()
}

fn first_text(plugin: &str, place: &str, message: &str) -> String {
    let (p, at, m) = (plugin, place, message);
    t!("plugin_tests.first", plugin = p, place = at, message = m).into_owned()
}

fn say_none(project: &Application) {
    let root = project.paths.root();
    let name = root.file_name().map_or_else(
        || root.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    let told = project
        .services
        .notifications
        .show(NO_PLUGIN_TESTS.into(), vec![argument("project", name)]);
    if let Err(error) = told {
        project.messages.not_used(vec![error]);
    }
}

fn argument(name: &str, value: String) -> MessageArgument {
    MessageArgument {
        name: name.into(),
        value,
    }
}

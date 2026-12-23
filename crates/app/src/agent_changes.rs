//! The repository of the configuration in the application (stage 5, step 6: AG-4, AG-5, UI-1;
//! docs/decisions/0094): the queue of the process, what a person sees of the changes agents make, and how they undo
//! them.
//!
//! - **The queue** ([`start`]): one for the process, over the directory of the settings of the user; the repository
//!   is made in the background when the control API starts, before an agent can change anything. Every operation
//!   runs on its thread (`config_repository::Changes`); the main thread only shows what came back (AR-4).
//! - **A change of an agent** ([`change`], the interface of the methods that act, step 5; `changes.commit` and
//!   `changes.rollback` of `control::changes`): a commit, then a notification in the project in front — "<agent>
//!   changed the configuration: …" with Undo and Show Changes. Changes within [`SERIES_PAUSE`] of each other while it
//!   is on the screen are one notification; Undo rolls back all of them, as the person.
//! - **The person**: Find Action has Roll Back Last Agent Change, the buttons run Undo, Redo and Show; a rollback
//!   says what it did, with Redo. The three that roll back are the person's only (`core::PERSON_ONLY_COMMANDS`): an
//!   agent or a plugin that ran them would roll back as the person. Without a repository started the commands say so
//!   at once.
//! - **A repository that does not work** — no `git`, a merge in the middle, `index.lock`, broken: one notification
//!   with the advice, only when an agent tried to change something.
//! - **Plugins follow a rollback**: the host of plugins is told the folders written, at once, also where the system
//!   does not tell it (the tests).
//! - **The saves of the editor** ([`saves`]): a file of the configuration the editor of WebCyclone saved is the
//!   person's until the next commit, also when it is in the scope of `changes.commit`.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use rust_i18n::t;
use webcyclone_config_repository::{
    Actor, Applied, Changes, Layout, Repository, Target, Written, rules,
};
use webcyclone_control_api::{Call, Pending};
use webcyclone_core::{
    ErrorCode, Paths,
    api::{errors::ApiError, notifications::Notifications as _, texts::MessageArgument},
};
use webcyclone_ui::State;

use crate::{
    program,
    projects::{self, active_project, project_of},
};

/// Hears of a file of the person that was written.
pub(crate) type SavedFile = Arc<dyn Fn(&Path) + Send + Sync>;

/// Rolls back the last change of an agent that is in effect, as the person (Find Action).
pub const ROLL_BACK_AGENT_CHANGE: &str = "app.roll-back-agent-change";
/// Rolls back the changes of the notification on the screen, as the person (its button Undo).
pub const UNDO_AGENT_CHANGES: &str = "app.undo-agent-changes";
/// Rolls back the last rollback of the person (the button Redo).
pub const REDO_AGENT_CHANGES: &str = "app.redo-agent-changes";
/// Lists the changes of the notification on the screen (the button Show Changes).
pub const SHOW_AGENT_CHANGES: &str = "app.show-agent-changes";
/// The commands above that roll back as the person.
pub const ROLLING_BACK: [&str; 3] = [
    ROLL_BACK_AGENT_CHANGE,
    UNDO_AGENT_CHANGES,
    REDO_AGENT_CHANGES,
];

/// "<agent> changed the configuration: …", with Undo and Show Changes.
pub const AGENT_CHANGED: &str = "app.agent-changed";
/// The changes of the series, one a line, with Undo.
pub const AGENT_CHANGES_LISTED: &str = "app.agent-changes-listed";
/// "Rolled back: …", with Redo.
pub const AGENT_CHANGES_ROLLED_BACK: &str = "app.agent-changes-rolled-back";
/// "Made again: …": Redo was done.
pub const AGENT_CHANGES_MADE_AGAIN: &str = "app.agent-changes-made-again";
/// What the commands say when there is nothing to do, each its own.
pub const NOTHING_TO_ROLL_BACK: &str = "app.agent-changes-nothing-to-roll-back";
pub const NOTHING_TO_UNDO: &str = "app.agent-changes-nothing-to-undo";
pub const NOTHING_TO_REDO: &str = "app.agent-changes-nothing-to-redo";
pub const NO_AGENT_CHANGES: &str = "app.agent-changes-none";
/// The repository does not work, and what to do.
pub const CONFIGURATION_REPOSITORY: &str = "app.configuration-repository";

/// How long after the last change of a series the next one still joins its notification.
pub const SERIES_PAUSE: Duration = Duration::from_secs(60);

/// The codes of a repository that does not work: the person is told, the agent gets the error.
const NOT_WORKING: [ErrorCode; 7] = [
    ErrorCode::ChangesNoGit,
    ErrorCode::ChangesGitFailed,
    ErrorCode::ChangesGitTimeout,
    ErrorCode::ChangesIndexLocked,
    ErrorCode::ChangesInTheMiddle,
    ErrorCode::ChangesBrokenRepository,
    ErrorCode::ChangesForeignRepository,
];

/// What the process knows: the queue once it is started, the series on the screen, the rollback to redo.
#[derive(Default)]
pub(crate) struct Changing {
    changes: Option<Changes>,
    /// The same queue for who tells of the saves from another thread.
    for_saves: Arc<Mutex<Option<Changes>>>,
    series: Option<Series>,
    redo: Option<Redo>,
}

impl Changing {
    /// The queue, if it was started.
    pub(crate) fn queue(&self) -> Option<Changes> {
        self.changes.clone()
    }

    /// What is told of a write of the person — the settings, a freeze: the repository takes the file as the person's.
    /// Waits for nothing; nothing happens before the queue is started.
    pub(crate) fn saves(&self) -> SavedFile {
        let slot = self.for_saves.clone();
        Arc::new(move |path: &Path| {
            let changes = slot.lock().unwrap_or_else(PoisonError::into_inner).clone();
            if let Some(changes) = changes {
                changes.saved_by_person(path);
            }
        })
    }
}

/// The changes of agents one notification tells about.
struct Series {
    /// The project in whose window it is shown.
    project: PathBuf,
    /// The commit before the first one: Undo rolls back what agents did after it.
    mark: String,
    /// Who and what, the oldest first.
    items: Vec<(String, String)>,
    last: Instant,
}

/// The last rollback of the person.
struct Redo {
    rollback: String,
    what: String,
}

/// Starts the queue of the repository of the configuration of the files of the user; `create`: makes the
/// repository in the background if there is none, as the server of the control API does when it starts
/// (docs/decisions/0094; question 3 of 0091 to the owner). The start of the application opens it without `create`:
/// with the API off or `--safe-mode` none is made, and the person still rolls back what is there. Returns at once.
pub fn start(paths: &Paths, create: bool, cx: &mut State) -> Changes {
    start_for(&program::of_window(cx), paths, create)
}

pub(crate) fn start_for(program: &program::Program, paths: &Paths, create: bool) -> Changes {
    // Once a process: a second start (the control API after the start of the application) makes it if asked.
    let started = program.changes().queue();
    if let Some(changes) = started {
        if create {
            changes.ensure_in_the_background();
        }
        return changes;
    }
    let changes = Changes::start(Repository::searching(
        Layout::of(paths),
        std::env::var_os("PATH"),
    ));
    if create {
        changes.ensure_in_the_background();
    }
    let mut state = program.changes();
    state.changes = Some(changes.clone());
    *state
        .for_saves
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(changes.clone());
    drop(state);
    changes
}

/// The queue for a call of an agent: the one started, else one over the files of the user of the process.
pub fn queue(cx: &mut State) -> Option<Changes> {
    if let Some(changes) = started(cx) {
        return Some(changes);
    }
    let paths = program::of_window(cx).user.clone()?;
    Some(start(&paths, false, cx))
}

/// The queue, if it was started.
fn started(cx: &State) -> Option<Changes> {
    program::of(cx)?.changes().queue()
}

/// A change of an action method of an agent — the interface of the methods of step 5 (AG-3, AG-4): `write` writes
/// the files of the configuration on the thread of the repository and says what it wrote, which is the commit;
/// `declared` are the paths it may write (`table::Effect::configuration`), one that leads out of the directory is
/// refused before anything is written. The edits found on the disk are committed before it. The answer is the
/// change; the person is told.
pub fn change<W>(
    cx: &mut State,
    call: &Call,
    method: &str,
    subject: &str,
    declared: Vec<String>,
    write: W,
) -> Pending<Applied>
where
    W: FnOnce(&Path) -> Result<Vec<Written>, ApiError> + Send + 'static,
{
    let Some(changes) = queue(cx) else {
        return Pending::ready(Err(no_settings()));
    };
    let agent = call.agent().name().to_owned();
    let writes = agent_writes(cx);
    close_settings(&changes, cx);
    // What the write makes run — the plugins told of a setting, of a file — is the agent's (docs/decisions/0102).
    let asked = changes.change(
        Actor::Agent(agent.clone()),
        method,
        subject,
        declared,
        move |root: &Path| webcyclone_core::for_agent(|| write(root)),
    );
    finish_with(asked, Some(agent), writes, cx)
}

/// Before an operation of an agent is queued: the settings only a person changes, as the open projects describe them —
/// the ones of `policy::CLOSED_SETTINGS` and every one whose description names a program (`program`) —, so that the
/// repository refuses a `changes.commit` or a rollback of an agent that would change one in `settings.toml`
/// (docs/decisions/0102).
pub(crate) fn close_settings(changes: &Changes, cx: &State) {
    let mut keys: std::collections::BTreeSet<String> =
        webcyclone_control_api::policy::CLOSED_SETTINGS
            .iter()
            .map(|closed| closed.key.to_owned())
            .collect();
    for app in projects::projects_in_open_order(cx) {
        let settings = app
            .registry
            .all::<webcyclone_core::api::settings::Setting>();
        keys.extend(
            settings
                .iter()
                .filter(|entry| entry.value.program)
                .map(|entry| entry.value.key.clone()),
        );
    }
    changes.close_settings(keys);
}

/// Before an operation of an agent is queued: what changes in the folder of the global plugins until it is followed
/// loads as the agent's, also when the system tells of a file first (docs/decisions/0102).
pub(crate) fn agent_writes(
    cx: &mut State,
) -> Option<webcyclone_plugin_host::lifecycle::AgentWrites> {
    program::of(cx)?.plugins()?.agent_writes()
}

/// Awaits an operation of an agent (`agent`) or of the person (`None`) off the main thread, then tells the host of
/// plugins and the person on the main thread, then answers.
pub(crate) fn finish(
    asked: webcyclone_config_repository::queue::Answer<Applied>,
    agent: Option<String>,
    cx: &mut State,
) -> Pending<Applied> {
    finish_with(asked, agent, None, cx)
}

/// [`finish`] of an operation of an agent; `writes` ([`agent_writes`]) drops when the plugins have followed it.
pub(crate) fn finish_with(
    asked: webcyclone_config_repository::queue::Answer<Applied>,
    agent: Option<String>,
    writes: Option<webcyclone_plugin_host::lifecycle::AgentWrites>,
    cx: &mut State,
) -> Pending<Applied> {
    let code_of_agent = agent.is_some();
    finish_code(asked, agent, writes, code_of_agent, cx)
}

/// [`finish_with`]; `code_of_agent`: the code of the plugins it wrote is an agent's — a change or a rollback of an
/// agent, the Redo of the person —, so they lose the clipboard and the secrets until the person answers again, before
/// they are loaded anew (part 2 of finding 1 of review A, docs/decisions/0102).
fn finish_code(
    asked: webcyclone_config_repository::queue::Answer<Applied>,
    agent: Option<String>,
    writes: Option<webcyclone_plugin_host::lifecycle::AgentWrites>,
    code_of_agent: bool,
    cx: &mut State,
) -> Pending<Applied> {
    let program = program::of_window(cx);
    let (answers, main) = (program.answers.clone(), program.main.clone());
    let (reply, pending) = Pending::reply();
    program.spawn(async move {
        let result = asked.await;
        if let (Ok(applied), true) = (&result, code_of_agent) {
            // The files of the answers, off the main thread (AR-4).
            for id in code_written(applied) {
                let _ = answers.code_changed_by_agent(&id, &webcyclone_core::GrantPlace::Global);
            }
        }
        // What an agent's change makes run — its plugins loaded again, the settings read again and told — is the
        // agent's; what the person's rollback does is theirs (docs/decisions/0102).
        let by_agent = agent.is_some();
        let shown = result.clone();
        let read_again = main.update(move |cx, _| match &shown {
            Ok(applied) => {
                let read_again = match by_agent {
                    true => webcyclone_core::for_agent(|| follow(applied, cx)),
                    false => follow(applied, cx),
                };
                if let Some(agent) = &agent {
                    agent_changed(agent, applied, cx);
                }
                read_again
            }
            Err(error) => {
                if agent.is_some() {
                    not_working(error, cx);
                }
                Vec::new()
            }
        });
        // A window that is gone has nothing to read again.
        let read_again = read_again.await.unwrap_or_default();
        // The answer comes when the settings and the keys of every project are what the files say: the agent that
        // reads them next sees the change, a rollback too (item 8 of the fixes of review A, docs/decisions/0102).
        for reading in read_again {
            reading.await;
        }
        // The plugins were told of what it wrote; the system tells later only of the same content (`core::Seen`).
        drop(writes);
        reply.send(result);
    });
    pending
}

/// The stores of the settings and of the keymap of every open project read again the files a change or a rollback
/// wrote, on their own threads: nothing else tells them where the system does not (the tests), and the system tells
/// later than the answer. Returns what to wait for.
fn follow(
    applied: &Applied,
    cx: &mut State,
) -> Vec<std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>> {
    follow_plugins(applied, cx);
    read_files_again(applied, cx)
}

fn read_files_again(
    applied: &Applied,
    cx: &State,
) -> Vec<std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>> {
    let wrote = |file: &str| applied.paths.iter().any(|path| path == file);
    let (settings, keymap) = (wrote("settings.toml"), wrote("keymap.toml"));
    let mut readings: Vec<std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>> =
        Vec::new();
    if !settings && !keymap {
        return readings;
    }
    for app in projects::projects_in_open_order(cx) {
        if settings {
            let reading = app.settings.reload();
            readings.push(Box::pin(async move {
                let _ = reading.await;
            }));
        }
        if keymap {
            let reading = app.keymap.reload();
            readings.push(Box::pin(async move {
                let _ = reading.await;
            }));
        }
    }
    readings
}

/// The ids of the global plugins whose code the change wrote: every file of their folders but the recordings and the
/// frozen snapshot, which a freeze makes of the code there is.
fn code_written(applied: &Applied) -> Vec<String> {
    let mut ids: Vec<String> = applied
        .paths
        .iter()
        .filter(|path| {
            let inside = path.splitn(3, '/').nth(2).unwrap_or_default();
            !inside.starts_with("recordings/") && !inside.starts_with("frozen/")
        })
        .filter_map(|path| rules::plugin_of(path).map(str::to_owned))
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

/// The ids of the global plugins whose folders the change wrote.
pub(crate) fn plugins_of(applied: &Applied) -> Vec<String> {
    let mut ids: Vec<String> = applied
        .paths
        .iter()
        .filter_map(|path| rules::plugin_of(path).map(str::to_owned))
        .collect();
    ids.dedup();
    ids
}

/// Tells the host of plugins what a change wrote in the folders of the global plugins: a created plugin is
/// registered, a removed one goes, a frozen one is a draft again, at once (the watcher of the system tells it too).
fn follow_plugins(applied: &Applied, cx: &mut State) {
    let Some(changes) = started(cx) else {
        return;
    };
    let Some(plugins) = program::of(cx).and_then(|program| program.plugins()) else {
        return;
    };
    let root = changes.layout().work_tree.clone();
    for path in &applied.paths {
        if rules::plugin_of(path).is_some() {
            plugins.saw(&root.join(path));
        }
    }
}

/// The person is told of a change of an agent: a new notification, or the one of the series on the screen.
fn agent_changed(agent: &str, applied: &Applied, cx: &mut State) {
    if applied.commit.is_none() {
        return;
    }
    let Some(project) = active_project(cx) else {
        return;
    };
    let shown = is_shown(&project, &[AGENT_CHANGED, AGENT_CHANGES_LISTED]);
    let now = Instant::now();
    let program = program::of_window(cx);
    let mut state = program.changes();
    let goes_on = state.series.as_ref().is_some_and(|series| {
        series.project == project.root && shown && now.duration_since(series.last) < SERIES_PAUSE
    });
    if !goes_on {
        state.series = Some(Series {
            project: project.root.clone(),
            mark: applied.before.clone(),
            items: Vec::new(),
            last: now,
        });
    }
    let Some(series) = state.series.as_mut() else {
        return;
    };
    series
        .items
        .push((agent.to_owned(), applied.subject.clone()));
    series.last = now;
    let text = series_text(series);
    drop(state);
    let shown = project
        .services
        .notifications
        .show(AGENT_CHANGED.into(), vec![argument("text", text)]);
    if let Err(error) = shown {
        project.messages.not_used(vec![error]);
    }
}

fn series_text(series: &Series) -> String {
    let (agent, last) = series.items.last().cloned().unwrap_or_default();
    let count = series.items.len().to_string();
    let one_agent = series.items.iter().all(|(other, _)| *other == agent);
    match (series.items.len(), one_agent) {
        (1, _) => t!("agent_changes.changed", agent = agent, what = last).into_owned(),
        (_, true) => t!(
            "agent_changes.changed_many",
            agent = agent,
            count = count,
            what = last
        )
        .into_owned(),
        (_, false) => t!(
            "agent_changes.changed_by_agents",
            count = count,
            what = last
        )
        .into_owned(),
    }
}

/// One notification with the advice, when an agent tried to change something and the repository does not work.
fn not_working(error: &ApiError, cx: &mut State) {
    if !NOT_WORKING.iter().any(|code| code.as_str() == error.code) {
        return;
    }
    let Some(project) = active_project(cx) else {
        return;
    };
    let told = project.services.notifications.show(
        CONFIGURATION_REPOSITORY.into(),
        vec![
            argument("reason", error.message.clone()),
            argument("fix", error.fix.clone()),
        ],
    );
    if let Err(error) = told {
        project.messages.not_used(vec![error]);
    }
}

fn is_shown(project: &projects::Application, ids: &[&str]) -> bool {
    let shown = project.services.notifications.shown("en");
    shown
        .iter()
        .any(|notification| ids.contains(&notification.id.as_str()))
}

fn argument(name: &str, value: String) -> MessageArgument {
    MessageArgument {
        name: name.into(),
        value,
    }
}

/// Runs a command of the person in the window of the project `here`. `None`: it is not one of the changes of agents.
pub(crate) fn run(here: &Path, command: &str, cx: &mut State) -> Option<()> {
    match command {
        ROLL_BACK_AGENT_CHANGE => roll_back(here, Some(Target::Last), NOTHING_TO_ROLL_BACK, cx),
        UNDO_AGENT_CHANGES => {
            let mark = program::of_window(cx)
                .changes()
                .series
                .as_ref()
                .map(|series| series.mark.clone());
            roll_back(here, mark.map(Target::Since), NOTHING_TO_UNDO, cx);
        }
        REDO_AGENT_CHANGES => redo(here, cx),
        SHOW_AGENT_CHANGES => show(here, cx),
        _ => return None,
    }
    Some(())
}

/// What a command says in the window of the project.
fn say(here: &Path, notification: &str, arguments: Vec<MessageArgument>, cx: &State) {
    let Some(project) = project_of(here, cx) else {
        return;
    };
    let said = project
        .services
        .notifications
        .show(notification.into(), arguments);
    if let Err(error) = said {
        project.messages.not_used(vec![error]);
    }
}

/// Rolls back `target` as the person; `nothing`: the notification when there is nothing to roll back.
fn roll_back(here: &Path, target: Option<Target>, nothing: &'static str, cx: &mut State) {
    let (Some(changes), Some(target)) = (started(cx), target) else {
        say(here, nothing, Vec::new(), cx);
        return;
    };
    let asked = finish(changes.rollback(Actor::Person, target), None, cx);
    let (program, here) = (program::of_window(cx), here.to_owned());
    let main = program.main.clone();
    program.spawn(async move {
        let result = asked.await;
        let told = main.update(move |cx, _| match result {
            Ok(applied) => {
                let program = program::of_window(cx);
                let mut state = program.changes();
                state.series = None;
                if let Some(rollback) = applied.commit.clone() {
                    state.redo = Some(Redo {
                        rollback,
                        what: applied.subject.clone(),
                    });
                }
                drop(state);
                if let Some(project) = project_of(&here, cx) {
                    for done in [AGENT_CHANGED, AGENT_CHANGES_LISTED] {
                        let _ = project.services.notifications.hide(done.into());
                    }
                }
                let what = vec![argument("what", applied.subject)];
                say(&here, AGENT_CHANGES_ROLLED_BACK, what, cx);
            }
            Err(error) if error.code == ErrorCode::ChangesNothingToRollBack.as_str() => {
                say(&here, nothing, Vec::new(), cx);
            }
            Err(error) => {
                if let Some(project) = project_of(&here, cx) {
                    project.messages.command_failed(error);
                }
            }
        });
        let _ = told.await;
    });
}

/// Rolls back the last rollback of the person, as the person.
fn redo(here: &Path, cx: &mut State) {
    let changes = started(cx);
    let redo = program::of_window(cx)
        .changes()
        .redo
        .as_ref()
        .map(|redo| (redo.rollback.clone(), redo.what.clone()));
    let (Some(changes), Some((rollback, what))) = (changes, redo) else {
        say(here, NOTHING_TO_REDO, Vec::new(), cx);
        return;
    };
    let target = Target::Changes(vec![rollback]);
    // Redo gives back what agents wrote: the code of their plugins too.
    let asked = finish_code(
        changes.rollback(Actor::Person, target),
        None,
        None,
        true,
        cx,
    );
    let (program, here) = (program::of_window(cx), here.to_owned());
    let main = program.main.clone();
    program.spawn(async move {
        let result = asked.await;
        let told = main.update(move |cx, _| match result {
            Ok(_) => {
                program::of_window(cx).changes().redo = None;
                if let Some(project) = project_of(&here, cx) {
                    let notifications = &project.services.notifications;
                    let _ = notifications.hide(AGENT_CHANGES_ROLLED_BACK.into());
                }
                let what = vec![argument("what", what)];
                say(&here, AGENT_CHANGES_MADE_AGAIN, what, cx);
            }
            Err(error) => {
                if let Some(project) = project_of(&here, cx) {
                    project.messages.command_failed(error);
                }
            }
        });
        let _ = told.await;
    });
}

/// Lists the changes of the series, one a line, with Undo.
fn show(here: &Path, cx: &mut State) {
    let lines = program::of_window(cx)
        .changes()
        .series
        .as_ref()
        .map(|series| {
            let lines = series.items.iter().map(|(agent, what)| {
                t!("agent_changes.line", agent = agent, what = what).into_owned()
            });
            lines.collect::<Vec<_>>().join("\n")
        });
    let Some(lines) = lines else {
        say(here, NO_AGENT_CHANGES, Vec::new(), cx);
        return;
    };
    let text = t!("agent_changes.listed", lines = lines).into_owned();
    say(here, AGENT_CHANGES_LISTED, vec![argument("text", text)], cx);
}

/// No directory of the settings: nothing to commit into.
pub(crate) fn no_settings() -> ApiError {
    ErrorCode::PathsNoConfigDirectory.error(
        t!("agent_changes.no_settings_place"),
        t!("agent_changes.no_settings"),
        t!("agent_changes.no_settings_expected"),
        t!("agent_changes.no_settings_fix"),
    )
}

#[cfg(test)]
mod tests {
    use webcyclone_core::PERSON_ONLY_COMMANDS;

    use super::{ROLLING_BACK, SHOW_AGENT_CHANGES};

    /// AG-5: the commands that roll back as the person are the person's only — no plugin names them and no agent
    /// runs them, or its rollback would be written as the person's; the one that only shows is not.
    #[test]
    fn ag5_the_commands_that_roll_back_as_the_person_are_the_persons_only() {
        for command in ROLLING_BACK {
            assert!(PERSON_ONLY_COMMANDS.contains(&command), "{command}");
        }
        assert!(!PERSON_ONLY_COMMANDS.contains(&SHOW_AGENT_CHANGES));
    }
}

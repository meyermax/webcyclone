//! What a person runs, in the window (R1–R5, docs/decisions/0201). The runs with their names and the programs they are are the
//! core's (`webcyclone_core::run_configurations`).
//!
//! - [`plugin`]: the commands with their keys, the settings.
//! - [`kept`]: where the runs are: the store of the person, the files of the project.
//! - [`anything`]: the field that runs everything.
//! - [`by_an_agent`]: what an agent runs with the consent of the person.
//! - [`code`]: the runs that the code has by itself: a test, a script, a file.
//! - [`commit`]: what runs before a commit.
//! - [`launch`]: the one start of them all, and what goes on.
//! - [`margin`]: the arrows before the lines, and what their menus do.
//! - [`runtimes`]: what may run a file.
//! - [`widget`]: the selected run in the title bar, with its buttons.
//! - [`window`]: Run/Debug Configurations.
//!
//! Here is what the window does with them, on its main thread: the commands, and what it follows between two frames.

pub mod anything;
pub mod by_an_agent;
pub mod code;
pub mod commit;
pub mod kept;
pub mod launch;
pub mod margin;
pub mod plugin;
pub mod runtimes;
pub mod widget;
pub mod window;

use std::{collections::BTreeSet, sync::Arc};

use rune::Tx;
use rust_i18n::t;
use webcyclone_core::{
    ErrorCode, ProjectChanges,
    api::{
        commands::Argument,
        errors::ApiError,
        icons::{ActionIcon, Icon},
        storage::Store,
        tool_windows::{ContentKind, Dock, NativeContent, ToolWindow},
        values::Value,
    },
    run_configurations::{Configuration, Kind, List, Step},
};

use self::{
    kept::{Files, Kept},
    launch::{Desk, Launch},
    margin::Does,
    plugin::Parts,
};
use super::{
    bookmarks::plugin::{PROJECT_WINDOW, text_of},
    code_view::settings,
    follow_the_front,
    plugin::SAVE_ALL,
    services,
    test_runs::{self, runs::How},
};
use crate::{
    bell::{Bell, Inbox, answer_of, forward},
    project::Project,
    shell, tool_windows,
    window::State,
};

#[cfg(all(test, unix))]
mod tests;

/// The window Run, which the plugin `terminal` draws, and its command.
pub const WINDOW: &str = "terminal.run";
const TOGGLE_WINDOW: &str = "terminal.toggle-run";

/// What the window keeps for the runs of its project.
#[derive(Default)]
pub struct InWindow {
    reading: Reading,
    /// The version of the list that is kept.
    saved: u64,
    /// The runs that are files, as the disk has them.
    files: Files,
    /// The files are read again.
    looking: Option<Inbox<Files>>,
    changes: Option<Inbox<Arc<ProjectChanges>>>,
    /// The version of the starts that the window shows.
    seen: u64,
    /// The window Run is there.
    has_its_window: bool,
    /// The runs that start with the project (RN-22), until it is trusted.
    at_start: Vec<String>,
    /// What Run Anything knows.
    pub anything: anything::Known,
    /// Run/Debug Configurations, while it is open.
    pub window: Option<Box<window::Window>>,
}

/// How far the window is with the runs of the last time.
#[derive(Default)]
enum Reading {
    #[default]
    NotAsked,
    Asked(Inbox<Result<(Option<String>, Files), ApiError>>),
    /// They are there, and new ones are kept.
    Done,
    /// The ones of the person cannot be kept: a newer program wrote them, or the store cannot be read.
    NotKept,
}

fn parts(s: &State) -> Option<&Parts> {
    s.project.as_ref().map(|project| &project.runs)
}

/// What a start needs; `None`: there is no project.
pub fn desk(s: &State) -> Option<Desk> {
    let project = s.project.as_ref()?;
    Some(Desk {
        parts: project.runs.clone(),
        debugger: project.debugger.clone(),
        tests: project.tests.clone(),
        runtime: project.runtime.clone(),
        bell: s.bell.clone(),
        messages: project.messages.clone(),
        prompt: String::new(),
        is_behind: false,
    })
}

fn nothing_to_run() -> ApiError {
    ErrorCode::ProcessesCannotStart.error(
        "runs",
        t!("editor.runs.wrong.nothing").into_owned(),
        "a test, a script of package.json, or a file of JavaScript, TypeScript or the shell",
        t!("editor.runs.wrong.nothing_fix").into_owned(),
    )
}

/// Which windows get something from a start, in the end or on the way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Fills {
    tests: bool,
    run: bool,
}

impl Fills {
    fn of(list: &List, name: &str) -> Self {
        let mut fills = Self::default();
        let mut left = vec![name];
        let mut seen = BTreeSet::new();
        while let Some(at) = left.pop() {
            let Some(run) = list.get(at).filter(|_| seen.insert(at)) else {
                continue;
            };
            match &run.kind {
                Kind::Tests(_) => fills.tests = true,
                Kind::Compound { runs } => left.extend(runs.iter().map(String::as_str)),
                _ => fills.run = true,
            }
            for step in &run.before {
                match step {
                    Step::Run(name) => left.push(name),
                    Step::Script { .. } => fills.run = true,
                }
            }
        }
        fills
    }
}

/// The window Run is one of the windows of the project from the first program on: tests have their own. Its view is the terminal's
/// (`webcyclone_builtin_terminal`): a build without it has neither.
fn has_the_window(s: &mut State) {
    const PLUGIN: &str = "terminal";
    let own = &mut s.editor.parts.runs;
    let Some(project) = s.project.as_ref().filter(|_| !own.has_its_window) else {
        return;
    };
    own.has_its_window = true;
    let window = ToolWindow {
        id: WINDOW.into(),
        title_key: "tool_windows.run".into(),
        location: Dock::Bottom,
        icon: Some(Icon::Action(ActionIcon::Run)),
        toggle_command: TOGGLE_WINDOW.into(),
        content: ContentKind::Native(NativeContent {
            key_context: Some(PLUGIN.into()),
        }),
        open_at_start: false,
        actions: Vec::new(),
    };
    // Without the plugin the runs have no terminal either, and they say so.
    let _ = project.registry.contribute(PLUGIN, window);
}

/// What a person starts.
enum Wanted {
    /// A run of the list.
    Named(String),
    /// One that is not in it.
    Own(Box<Configuration>),
}

/// Starts a run by its name. One that asks for something is started when the person has typed it: the answer comes with the
/// command [`plugin::START`].
pub fn start(s: &mut State, name: &str, how: How) {
    let Some(parts) = parts(s) else {
        return;
    };
    let asks = {
        let runs = parts.runs.lock();
        let started = runs.list.started_by(name).unwrap_or_default();
        started.iter().any(|run| run.asks())
    };
    if asks {
        let arguments = vec![
            Argument::new(plugin::NAME, name),
            Argument::new(plugin::HOW, word_of(how)),
        ];
        let dialogs = &parts.host.dialogs;
        let asked = dialogs.ask_text(plugin::PROMPT.into(), String::new(), None, arguments);
        if let Err(error) = asked {
            shell::said(s, error);
        }
        return;
    }
    begin(s, Wanted::Named(name.to_owned()), how, String::new());
}

/// Starts it with everything written before that. What keeps it from starting is said in the window. `prompt`: what the
/// person typed for it.
fn begin(s: &mut State, wanted: Wanted, how: How, prompt: String) {
    let Some(desk) = desk(s) else {
        return;
    };
    // Services says itself how each goes: the output comes when the person asks for it.
    let is_behind = s.shell.places.is_used(services::plugin::WINDOW);
    let desk = Desk {
        prompt,
        is_behind,
        ..desk
    };
    let fills = match &wanted {
        Wanted::Named(name) => Fills::of(&desk.parts.runs.lock().list, name),
        Wanted::Own(run) => {
            let tests = matches!(run.kind, Kind::Tests(_));
            Fills { tests, run: !tests }
        }
    };
    if fills.tests {
        match is_behind {
            true => drop(test_runs::add_window(s)),
            false => test_runs::show_the_window(s),
        }
    }
    if fills.run {
        has_the_window(s);
        if is_behind {
            tool_windows::make_behind(s, WINDOW);
        }
    }
    let Some(project) = &s.project else {
        return;
    };
    // The programs read the disk.
    let is_trusted = project.trust.is_trusted();
    let saving = is_trusted.then(|| project.calls.run_command_by_person(SAVE_ALL, Vec::new()));
    project.runtime.spawn(Box::pin(async move {
        let saved = match saving {
            Some(Ok(saving)) => saving.await,
            Some(Err(error)) => Err(error),
            None => Ok(()),
        };
        // It runs all the same: the person hears which text it does not have.
        if let Err(error) = saved {
            desk.messages.command_failed(error);
        }
        let started = match wanted {
            Wanted::Named(name) => desk.start(&name, how).await.map(drop),
            Wanted::Own(run) => desk.start_unlisted(&run, how).await.map(drop),
        };
        if let Err(error) = started {
            desk.messages.command_failed(error);
        }
        desk.bell.ring();
    }));
}

/// Starts again what was started once: as it is in the list now, else as it was.
pub fn again(s: &mut State, before: &Launch, how: How) {
    let is_there = parts(s).is_some_and(|parts| {
        let runs = parts.runs.lock();
        runs.list.get(&before.name).is_some()
    });
    if is_there {
        return start(s, &before.name, how);
    }
    let run = Box::new((*before.run).clone());
    begin(s, Wanted::Own(run), how, String::new());
}

/// Runs a line of the program itself, such as the report of Playwright, in a tab of the window Run with this name. It comes into
/// no list; a second one with the name takes its place.
pub fn once(s: &mut State, name: String, line: String) {
    let run = Configuration::new(name, Kind::Command { line });
    begin(s, Wanted::Own(Box::new(run)), How::Run, String::new());
}

/// Starts the run of the code: it is one of the list from now on, and the selected one.
pub fn start_the_code(s: &mut State, run: Configuration, how: How) {
    let name = parts(s).map(|parts| parts.runs.change(|list| list.of_the_code(run)));
    if let Some(name) = name {
        start(s, &name, how);
    }
}

/// Does with a run of the code what a menu says.
fn does(s: &mut State, run: Configuration, does: Does) {
    match does {
        Does::Start(how) => start_the_code(s, run, how),
        Does::Modify => window::open(s, Some(run)),
    }
}

fn word_of(how: How) -> &'static str {
    match how {
        How::Run => "run",
        How::Debug => "debug",
        How::Cover => "cover",
    }
}

fn how_of(args: &[Argument]) -> How {
    match text_of(args, plugin::HOW) {
        Some("debug") => How::Debug,
        Some("cover") => How::Cover,
        _ => How::Run,
    }
}

/// Does a command of the plugin; `None`: it is not one of them.
pub fn run(
    s: &mut State,
    command: &str,
    args: &[Argument],
    tx: &mut Tx,
) -> Option<Result<(), ApiError>> {
    if !plugin::is_window_command(command) {
        return None;
    }
    if let Some(wanted) = plugin::does_of(command) {
        let run = match plugin::is_of_a_row(command) {
            true => of_a_row(s, text_of(args, plugin::ELEMENT).unwrap_or_default()),
            false => {
                follow_the_front(&mut s.editor);
                s.editor.front().and_then(code::at_the_caret)
            }
        };
        let run = run.filter(|run| wanted.fits(&run.kind));
        return Some(match run {
            Some(run) => {
                does(s, run, wanted);
                Ok(())
            }
            None => Err(nothing_to_run()),
        });
    }
    let parts = parts(s)?.clone();
    match command {
        plugin::RUN | plugin::DEBUG => {
            let how = match command {
                plugin::DEBUG => How::Debug,
                _ => How::Run,
            };
            let selected = parts.runs.lock().list.selected().map(|it| it.name.clone());
            match selected {
                Some(name) => start(s, &name, how),
                None => return Some(run_the_front(s, how)),
            }
        }
        plugin::EDIT => window::open(s, None),
        plugin::RUN_ANYTHING => anything::open(s, tx),
        plugin::USE_RUNTIME | plugin::USE_MANAGER => {
            let setting = match command {
                plugin::USE_RUNTIME => plugin::NODE,
                _ => plugin::MANAGER,
            };
            let program = text_of(args, plugin::PROGRAM).unwrap_or_default();
            settings::set(s, setting, Value::Text(program.to_owned()));
        }
        plugin::RUN_SCRIPT => {
            let of = |name: &str| text_of(args, name).unwrap_or_default();
            let manifest = format!("{}/package.json", of(plugin::PACKAGE));
            let manifest = manifest.trim_start_matches('/');
            let run = code::of_a_script(manifest, of(plugin::SCRIPT));
            start_the_code(s, run, how_of(args));
        }
        plugin::RUN_LINE => {
            let line = text_of(args, plugin::LINE).unwrap_or_default().trim();
            if !line.is_empty() {
                parts.runs.change(|list| list.typed(line));
                let line = line.to_owned();
                let run = Configuration::new(line.clone(), Kind::Command { line });
                begin(s, Wanted::Own(Box::new(run)), how_of(args), String::new());
            }
        }
        plugin::RERUN => {
            let number = text_of(args, plugin::TERMINAL).and_then(|number| number.parse().ok());
            let before = parts.launches.lock().in_the_terminal(number).cloned();
            if let Some(before) = before {
                again(s, &before, before.how);
            }
        }
        plugin::START => {
            let name = text_of(args, plugin::NAME).unwrap_or_default().to_owned();
            match text_of(args, plugin::TEXT) {
                Some(typed) => begin(s, Wanted::Named(name), how_of(args), typed.to_owned()),
                None => start(s, &name, how_of(args)),
            }
        }
        plugin::STOP => {
            let which = text_of(args, plugin::LAUNCH).and_then(|id| id.parse().ok());
            return Some(stop(s, &parts, which));
        }
        _ => {}
    }
    Some(Ok(()))
}

/// Ends a start, or the last one that goes on; without one the tests or the program that were started otherwise: from the window Tests,
/// by attaching the debugger.
fn stop(s: &mut State, parts: &Parts, which: Option<u64>) -> Result<(), ApiError> {
    let last = || parts.launches.lock().running().next().map(|it| it.id);
    match (which.or_else(last), desk(s)) {
        (Some(last), Some(desk)) => desk.stop(last),
        _ if test_runs::stop_the_last(s) => {}
        _ => return super::debugger::stop(s),
    }
    Ok(())
}

/// The run of a row of the window Project.
fn of_a_row(s: &State, element: &str) -> Option<Configuration> {
    let is_directory = s.tool_windows.is_a_directory(PROJECT_WINDOW, element);
    code::of_a_row(element, is_directory)
}

/// Runs the file in front. It is no run of the list (RN-04): it is another one with every tab.
fn run_the_front(s: &mut State, how: How) -> Result<(), ApiError> {
    follow_the_front(&mut s.editor);
    let run = s.editor.front().and_then(code::of_the_whole_file);
    let run = run.ok_or_else(nothing_to_run)?;
    begin(s, Wanted::Own(Box::new(run)), how, String::new());
    Ok(())
}

// What the window follows.

/// The files of the project, on a thread of the core.
fn look(project: &Project, bell: &Bell) -> Inbox<Files> {
    let root = project.root.clone();
    answer_of(project, bell, async move { kept::read_the_files(&root) })
}

fn ask(project: &Project, bell: &Bell) -> Reading {
    let storage = project.runs.host.storage.clone();
    let root = project.root.clone();
    let asked = async move {
        // The store answers from memory once it was read: a flush waits for it.
        storage.flush(Store::Project).await?;
        let text = storage.get(Store::Project, kept::KEY.into())?;
        Ok((text, kept::read_the_files(&root)))
    };
    Reading::Asked(answer_of(project, bell, asked))
}

fn newer() -> ApiError {
    ApiError {
        code: "runs.newer".into(),
        place: "the runs of the project".into(),
        message:
            "a newer version of the program wrote them: this one neither shows nor changes them"
                .into(),
        expected: "runs of this version or of an older one".into(),
        fix: "open the project with the newer version".into(),
        source: None,
    }
}

/// The start of a frame: the runs of the last time come, new ones are kept, the files of the project are followed. Whether
/// the window has to be built again.
pub fn poll(s: &mut State, _: f64, _: &mut Tx) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let runs = &project.runs.runs;
    let own = &mut s.editor.parts.runs;
    if let Reading::NotAsked = own.reading {
        own.reading = ask(project, &s.bell);
        own.changes = Some(forward(
            &*project.runtime,
            &s.bell,
            project.watcher.subscribe(),
            |changes| Box::pin(changes.next()),
        ));
    }
    let mut has_new_files = false;
    if let Reading::Asked(inbox) = &own.reading
        && let Some(answer) = inbox.drain().pop()
    {
        own.reading = match answer {
            Ok((text, files)) => {
                own.files = files;
                has_new_files = true;
                match kept::of_the_store(text.as_deref()) {
                    Kept::Nothing => Reading::Done,
                    Kept::Read(kept) => {
                        own.at_start.clone_from(&kept.at_start);
                        runs.change(|list| *list = kept);
                        Reading::Done
                    }
                    Kept::Newer => {
                        project.messages.command_failed(newer());
                        Reading::NotKept
                    }
                }
            }
            Err(error) => {
                project.messages.command_failed(error);
                Reading::NotKept
            }
        };
    }
    let news = own.changes.as_ref().map(Inbox::drain).unwrap_or_default();
    let mut changed_files = news.iter().flat_map(|changes| &changes.files);
    if changed_files.any(|file| kept::is_a_file(&file.path)) {
        own.looking = Some(look(project, &s.bell));
    }
    let read = own.looking.as_ref().and_then(|inbox| inbox.drain().pop());
    if let Some(files) = read {
        own.looking = None;
        project
            .messages
            .withdraw(std::mem::take(&mut own.files.errors));
        has_new_files = own.files != files || !files.errors.is_empty();
        own.files = files;
    }
    if has_new_files {
        project.messages.not_used(own.files.errors.clone());
        runs.change(|list| own.files.put_into(list));
    }
    let version = runs.lock().version;
    let is_new = own.saved != version;
    if is_new && !matches!(own.reading, Reading::NotAsked | Reading::Asked(_)) {
        own.saved = version;
        keep(project, own);
    }
    let started = project.runs.launches.lock().version;
    let is_news = is_new | (std::mem::replace(&mut own.seen, started) != started);
    // The files are in the list now, and a run of theirs may be one of these.
    let at_start = match project.trust.is_trusted() {
        true => std::mem::take(&mut own.at_start),
        false => Vec::new(),
    };
    for name in at_start {
        start(s, &name, How::Run);
    }
    is_news | margin::follow(&mut s.editor.tabs) | anything::poll(s)
}

/// The runs of the person go into the store, the ones for everybody into their files.
fn keep(project: &Project, own: &mut InWindow) {
    let list = project.runs.runs.lock().list.clone();
    if matches!(own.reading, Reading::Done) {
        let storage = &project.runs.host.storage;
        let text = kept::for_the_store(&list);
        if let Err(error) = storage.set(Store::Project, kept::KEY.into(), Some(text)) {
            project.messages.command_failed(error);
        }
    }
    let changes = own.files.follow(&project.root, &list);
    if !changes.is_empty() {
        let messages = project.messages.clone();
        project.runtime.spawn(Box::pin(async move {
            if let Err(error) = kept::write(changes).await {
                messages.command_failed(error);
            }
        }));
    }
}

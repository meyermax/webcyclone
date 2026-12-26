//! The tests of the project in its window (R13, R14, R23, R24, R25, docs/decisions/0204). What a framework is asked and what
//! its reporter says is the core's (`webcyclone_core::test_runs`).
//!
//! - [`runs`]: the programs that run, and what comes from them.
//! - [`plugin`]: the commands with their keys, the settings.
//! - [`margin`]: the arrows before the tests of a text.
//! - [`shown`], [`view`]: the tool window Tests, which is there from the first run on.
//!
//! Here is what the window does with them, on its main thread: the commands, and what it follows between two frames.

pub mod margin;
pub mod plugin;
pub mod runs;
pub mod shown;
pub mod view;

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use rune::Tx;
use rust_i18n::t;
use webcyclone_core::{
    ErrorCode, ProjectChanges, SettingsStore,
    api::{
        commands::Argument,
        errors::ApiError,
        icons::{ActionIcon, Icon},
        languages::Location,
        settings::Settings as _,
        text::{Position, Range},
        tool_windows::{ContentKind, Dock, NativeContent, ToolWindow},
        values::Value,
    },
    run_configurations::{Configuration, Kind, Tests},
    test_runs::{
        Attachment, Found, Framework, Package, Part, Place, Scope, Shows, State as Went, at_line,
        coverage::Coverage, framework_of, frameworks::is_named_as_tests, names, own_place,
        tests_of,
    },
};

use self::{
    plugin::Parts,
    runs::{Asked, Debugging, How, What},
    shown::Shown,
};
use super::{
    caret_of,
    code_view::settings::{self, choice, is_on},
    debugger, follow_the_front,
    language::windows::open_arguments,
    plugin::{OPEN_FILE, SAVE_ALL},
};
use crate::{
    bell::{Inbox, answer_of, forward},
    commands::CommandRunner,
    project::Project,
    window::State,
};

#[cfg(all(test, unix))]
pub(super) mod tests;

/// Opens the difference of two texts: the command of the plugin git.
const COMPARE_TEXT: &str = "git.compare-text";

/// What the window keeps for the tests of its project.
#[derive(Default)]
pub struct InWindow {
    /// What the tool window shows; its view has the same.
    pub shown: Rc<RefCell<Shown>>,
    /// The tool window is one of the windows of the project.
    is_there: bool,
    /// The version of the runs that the margins of the texts have.
    seen: u64,
    /// What changes on the disk, from the first run on, and when the runs with auto-test are made again (R23).
    changes: Option<Inbox<Arc<ProjectChanges>>>,
    due: Option<f64>,
}

/// What the window keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {
    /// The tests of the text, and how each went the last time.
    pub(crate) found: Rc<Vec<Found>>,
    pub(crate) went: Rc<Vec<Option<Went>>>,
    /// Which lines the last measured run went through, and the version of the text that they are of: after an edit nobody
    /// knows it any more.
    pub(crate) covered: Option<(u32, Arc<Coverage>)>,
    /// The version of the text that they are of, and the one that is looked through.
    version: Option<u32>,
    asking: Option<(u32, Inbox<Vec<Found>>)>,
}

impl InTab {
    /// Whether the text has a place for the arrows.
    pub(crate) fn has_marks(&self) -> bool {
        !self.found.is_empty()
    }
}

/// What is asked for, before it is known what it is.
enum Wanted {
    Known(Box<Asked>),
    /// A test of a text.
    InText {
        file: PathBuf,
        text: Arc<str>,
        line: Option<usize>,
        how: How,
    },
    /// The tests of a run that the person has a name for (R3).
    Configured {
        tests: Tests,
        environment: Vec<(String, String)>,
        how: How,
    },
    /// A file or a directory; the root: everything.
    Path {
        path: PathBuf,
        how: How,
    },
}

fn parts(s: &State) -> Option<&Parts> {
    s.project.as_ref().map(|project| &project.tests)
}

fn nothing_to_run(message: String) -> ApiError {
    ErrorCode::ProcessesCannotStart.error(
        "tests",
        message,
        "a text with tests, and a framework of tests in package.json",
        "add a framework of tests to the project, or go to a file with tests",
    )
}

/// Runs the test of a line of a tab; `None`: all of its tests.
fn run_here(s: &mut State, tab: u64, line: Option<usize>, how: How) {
    let Some(root) = parts(s).map(Parts::root) else {
        return;
    };
    let Some(tab) = s.editor.tab(tab) else {
        return;
    };
    // The run has a name from now on, and the keys run it again (R2).
    if let Some((name, tests)) = tests_at(tab, line.unwrap_or(usize::MAX)) {
        let run = Configuration::new(name, Kind::Tests(tests));
        super::runs::start_the_code(s, run, how);
        return;
    }
    let wanted = Wanted::InText {
        file: root.join(&tab.name),
        text: tab.snapshot.clone(),
        line,
        how,
    };
    begin(s, wanted);
}

/// Runs the test at a line of an open file, or the tests of the suite there (N37).
pub(crate) fn run_at(s: &mut State, path: &str, line: usize) {
    let tab = s.editor.front().filter(|tab| tab.name == path);
    if let Some(tab) = tab.map(|tab| tab.id) {
        run_here(s, tab, Some(line), How::Run);
    }
}

/// Debugs the test at the caret of the text in front, or all of its tests when the caret is at none of them. `false`: the
/// text has no tests.
pub(super) fn debug_at_the_caret(s: &mut State) -> bool {
    follow_the_front(&mut s.editor);
    let front = s
        .editor
        .front()
        .filter(|tab| tab.parts.test_runs.has_marks());
    let here = front.map(|tab| (tab.id, caret_of(tab).line as usize));
    if let Some((tab, line)) = here {
        run_here(s, tab, Some(line), How::Debug);
    }
    here.is_some()
}

/// Shows the window and runs what is wanted.
fn begin(s: &mut State, wanted: Wanted) {
    show_the_window(s);
    run_wanted(s, wanted);
}

fn run_wanted(s: &State, wanted: Wanted) {
    let Some(project) = &s.project else {
        return;
    };
    let (parts, runtime) = (project.tests.clone(), project.runtime.clone());
    let (bell, messages) = (s.bell.clone(), project.messages.clone());
    let debugging = Debugging {
        parts: project.debugger.clone(),
        wanted: debugger::wanted(&project.debugger, &project.settings),
    };
    // The program reads the disk. A run that nobody asked for comes after a save already.
    let is_quiet = matches!(&wanted, Wanted::Known(asked) if asked.is_quiet);
    let is_saved_first = !is_quiet && project.trust.is_trusted();
    let saving = is_saved_first.then(|| project.calls.run_command_by_person(SAVE_ALL, Vec::new()));
    project.runtime.spawn(Box::pin(async move {
        let saved = match saving {
            Some(Ok(saving)) => saving.await,
            Some(Err(error)) => Err(error),
            None => Ok(()),
        };
        // The tests run all the same: the person hears which text they do not have.
        if let Err(error) = saved {
            messages.command_failed(error);
        }
        let started = match plan(&parts, wanted) {
            Ok(asked) => runs::start(parts, debugging, runtime, bell, asked)
                .await
                .map(drop),
            Err(error) => Err(error),
        };
        if let Err(error) = started {
            messages.command_failed(error);
        }
    }));
}

/// Finds out what is run: the package of a file and its framework. Reads the disk: not on the thread that draws.
fn plan(parts: &Parts, wanted: Wanted) -> Result<Asked, ApiError> {
    let root = parts.root();
    let no_framework = || nothing_to_run(t!("editor.tests.no_framework").into_owned());
    let no_tests = || nothing_to_run(t!("editor.tests.no_tests").into_owned());
    let of_a_text = |file: PathBuf, text: &str, line: Option<usize>, how: How| {
        let package = Package::of(&file, &root).ok_or_else(no_framework)?;
        let framework = framework_of(&file.to_string_lossy(), text, &package.frameworks);
        let framework = framework.ok_or_else(|| match package.frameworks.is_empty() {
            true => no_framework(),
            false => no_tests(),
        })?;
        let found = tests_of(text);
        let at = line.and_then(|line| at_line(&found, line));
        let scope = match at {
            Some(at) => Scope::Named {
                file,
                names: names(&found, at),
                is_suite: found[at].kind == webcyclone_core::test_runs::Kind::Suite,
                line: u32::try_from(found[at].lines.start + 1).ok(),
            },
            None => Scope::File(file),
        };
        let what = What {
            how,
            ..What::new(framework, package, scope)
        };
        Ok(Asked::from(what))
    };
    match wanted {
        Wanted::Known(asked) => Ok(*asked),
        Wanted::Configured {
            tests,
            environment,
            how,
        } => {
            let path = root.join(&tests.path);
            let mut asked = plan(parts, Wanted::Path { path, how })?;
            asked.what.environment = environment;
            if let Scope::File(file) = &asked.what.scope
                && !tests.names.is_empty()
            {
                let names_of: Vec<_> = tests.names.iter().map(|name| parts_of(name)).collect();
                let text = std::fs::read(file).unwrap_or_default();
                let found = tests_of(&String::from_utf8_lossy(&text));
                let mut all = 0..found.len();
                let at = all.find(|at| names(&found, *at) == names_of);
                let line = at.and_then(|at| u32::try_from(found[at].lines.start + 1).ok());
                asked.what.scope = Scope::Named {
                    file: file.clone(),
                    names: names_of,
                    is_suite: tests.is_suite,
                    line,
                };
            }
            Ok(asked)
        }
        Wanted::InText {
            file,
            text,
            line,
            how,
        } => of_a_text(file, &text, line, how),
        Wanted::Path { path, how } if path.is_file() => {
            let text = std::fs::read(&path).unwrap_or_default();
            of_a_text(path, &String::from_utf8_lossy(&text), None, how)
        }
        Wanted::Path { path, how } => {
            let package = Package::of(&path, &root).ok_or_else(no_framework)?;
            // The tests of the pages are run when they are asked for by themselves.
            let mut all = package.frameworks.iter().copied();
            let first = all.find(|framework| *framework != Framework::Playwright);
            let framework = first.or(package.frameworks.first().copied());
            let framework = framework.ok_or_else(no_framework)?;
            let scope = match path == package.directory || path == root {
                true => Scope::All,
                false => Scope::Directory(path),
            };
            let what = What {
                how,
                ..What::new(framework, package, scope)
            };
            Ok(Asked::from(what))
        }
    }
}

/// A name of a test as a run keeps it: `*` for what only the run knows of it.
pub(super) fn name_of(parts: &[Part]) -> String {
    let parts = parts.iter().map(|part| match part {
        Part::Text(text) => text.replace('\\', "\\\\").replace('*', "\\*"),
        Part::Any => "*".to_owned(),
    });
    parts.collect()
}

/// The parts of a name that [`name_of`] wrote.
fn parts_of(name: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut text = String::new();
    let mut letters = name.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '\\' => text.extend(letters.next()),
            '*' => {
                if !text.is_empty() {
                    parts.push(Part::Text(std::mem::take(&mut text)));
                }
                parts.push(Part::Any);
            }
            _ => text.push(letter),
        }
    }
    if !text.is_empty() {
        parts.push(Part::Text(text));
    }
    parts
}

/// The tests at a line of a tab, for a run with a name: the ones of the file when none is at the line. `None`: the text has
/// no tests.
pub(super) fn tests_at(tab: &super::Tab, line: usize) -> Option<(String, Tests)> {
    let own = &tab.parts.test_runs;
    if !own.has_marks() {
        return None;
    }
    Some(among(&tab.name, &own.found, Some(line)))
}

/// The same of a text without a tab (L13); without a line the tests of the whole file.
pub(super) fn tests_in(path: &str, text: &str, line: Option<usize>) -> Option<(String, Tests)> {
    let found = tests_of(text);
    (!found.is_empty()).then(|| among(path, &found, line))
}

fn among(path: &str, found: &[Found], line: Option<usize>) -> (String, Tests) {
    let file = path.rsplit('/').next().unwrap_or(path).to_owned();
    let path = path.to_owned();
    match line.and_then(|line| at_line(found, line)) {
        Some(at) => {
            let tests = Tests {
                path,
                names: names(found, at).iter().map(|name| name_of(name)).collect(),
                is_suite: found[at].kind == webcyclone_core::test_runs::Kind::Suite,
            };
            (found[at].title(), tests)
        }
        None => {
            let tests = Tests {
                path,
                ..Tests::default()
            };
            (file, tests)
        }
    }
}

/// The names of the variables that the person gives to all of the tests.
pub(super) fn variables(parts: &Parts) -> Vec<String> {
    let words = webcyclone_core::test_runs::words(&choice(&parts.settings, plugin::ENVIRONMENT));
    let names = words.iter().filter_map(|word| word.split_once('='));
    names.map(|(name, _)| name.to_owned()).collect()
}

/// The program that the tests of a run would start (L13), with [`runs::RESULTS`] in the place of the folder of its results.
/// Reads the disk.
pub(super) async fn described(
    parts: &Parts,
    tests: Tests,
    environment: Vec<(String, String)>,
) -> Result<webcyclone_core::api::processes::ProcessCommand, ApiError> {
    let wanted = Wanted::Configured {
        tests,
        environment,
        how: How::Run,
    };
    let asked = plan(parts, wanted)?;
    runs::described(parts, &asked.what).await
}

/// The window is there and comes in sight: before the tests of a run start on another thread.
pub(super) fn show_the_window(s: &mut State) {
    if add_window(s)
        && let Some(project) = &s.project
    {
        // It is one of the windows of the project now.
        let _ = project.host.tool_windows.show(plugin::WINDOW.into(), false);
    }
}

/// Starts the tests of a run that has a name (R3): the number of the run in the list of the tests. Reads the disk.
pub(super) async fn start_configured(
    parts: Parts,
    debugging: Debugging,
    runtime: Arc<dyn webcyclone_core::Runtime>,
    bell: crate::bell::Bell,
    (tests, environment, how): (Tests, Vec<(String, String)>, How),
) -> Result<u64, ApiError> {
    let wanted = Wanted::Configured {
        tests,
        environment,
        how,
    };
    let asked = plan(&parts, wanted)?;
    runs::start(parts, debugging, runtime, bell, asked).await
}

/// The tests that these files have to do with (G40), a run for each package that has some. Reads the disk.
pub(super) fn about(parts: &Parts, files: &[String]) -> Vec<Asked> {
    let root = parts.root();
    let mut found: Vec<(Package, Framework, Vec<PathBuf>)> = Vec::new();
    for file in files {
        let path = root.join(file);
        let Some(package) = Package::of(&path, &root) else {
            continue;
        };
        // The tests of the pages take minutes: nobody waits for them before a commit.
        let mut all = package.frameworks.iter().copied();
        let Some(framework) = all.find(|framework| *framework != Framework::Playwright) else {
            continue;
        };
        let is_wanted = match framework.knows_what_is_about() {
            true => is_a_module(file),
            false => is_named_as_tests(file),
        };
        if !is_wanted {
            continue;
        }
        let of_the_package = found
            .iter_mut()
            .find(|(known, ..)| known.directory == package.directory);
        match of_the_package {
            Some((.., files)) => files.push(path),
            None => found.push((package, framework, vec![path])),
        }
    }
    let asked = found.into_iter().map(|(package, framework, files)| Asked {
        several: t!("editor.tests.of_the_commit").into_owned(),
        ..Asked::from(What::new(framework, package, Scope::About(files)))
    });
    asked.collect()
}

/// Whether a test can import a file.
fn is_a_module(path: &str) -> bool {
    let extension = path.rsplit_once('.').map(|(_, extension)| extension);
    matches!(
        extension,
        Some("js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" | "vue" | "json")
    )
}

/// The tool window is one of the windows of the project from now on. Whether it is.
pub(super) fn add_window(s: &mut State) -> bool {
    if s.editor.parts.test_runs.is_there {
        return true;
    }
    let Some(project) = &s.project else {
        return false;
    };
    let window = ToolWindow {
        id: plugin::WINDOW.into(),
        title_key: "editor.tests.title".into(),
        location: Dock::Bottom,
        icon: Some(Icon::Action(ActionIcon::Run)),
        toggle_command: plugin::TOGGLE_WINDOW.into(),
        content: ContentKind::Native(NativeContent { key_context: None }),
        open_at_start: false,
        actions: Vec::new(),
    };
    let added = project.registry.contribute(plugin::PLUGIN, window);
    // A refusal is a mistake of this module: the tests see it.
    debug_assert!(added.is_ok(), "{:?}", added.err());
    let (parts, shown) = (
        project.tests.clone(),
        s.editor.parts.test_runs.shown.clone(),
    );
    let changes = forward(
        &*project.runtime,
        &s.bell,
        project.watcher.subscribe(),
        |changes| Box::pin(changes.next()),
    );
    s.tool_windows.native_views.push(view::views(parts, shown));
    let own = &mut s.editor.parts.test_runs;
    own.is_there = true;
    own.changes = Some(changes);
    true
}

/// What of the tree the person wants to see.
pub(super) fn shows(settings: &SettingsStore) -> Shows {
    Shows {
        passed: is_on(settings, plugin::HAS_PASSED),
        ignored: is_on(settings, plugin::HAS_IGNORED),
        order: shown::order_of(&choice(settings, plugin::ORDER)),
    }
}

/// Does a command of the plugin; `None`: it is not one of them.
pub fn run(
    s: &mut State,
    command: &str,
    _: &[Argument],
    _: &mut Tx,
) -> Option<Result<(), ApiError>> {
    if !plugin::is_window_command(command) {
        return None;
    }
    let parts = parts(s)?.clone();
    match command {
        plugin::TOGGLE_WINDOW => {
            if add_window(s) {
                return Some(parts.host.tool_windows.toggle(plugin::WINDOW.into()));
            }
        }
        plugin::RUN_HERE | plugin::COVER_HERE | plugin::DEBUG_HERE | plugin::RUN_FILE => {
            follow_the_front(&mut s.editor);
            let how = match command {
                plugin::COVER_HERE => How::Cover,
                plugin::DEBUG_HERE => How::Debug,
                _ => How::Run,
            };
            let here = s.editor.front().map(|tab| {
                let line = (command != plugin::RUN_FILE).then(|| caret_of(tab).line as usize);
                (tab.id, line)
            });
            if let Some((tab, line)) = here {
                run_here(s, tab, line, how);
            }
        }
        plugin::RUN_ALL => {
            let path = parts.root();
            begin(
                s,
                Wanted::Path {
                    path,
                    how: How::Run,
                },
            );
        }
        plugin::HIDE_COVERAGE => {
            let mut list = parts.runs.lock();
            list.runs.iter_mut().for_each(|run| run.coverage = None);
            list.version += 1;
        }
        plugin::SHOW_PASSED => settings::toggle(s, plugin::HAS_PASSED),
        plugin::SHOW_IGNORED => settings::toggle(s, plugin::HAS_IGNORED),
        plugin::SORT_BY_NAME | plugin::SORT_BY_DURATION => {
            let wanted = match command {
                plugin::SORT_BY_NAME => plugin::BY_NAME,
                _ => plugin::BY_DURATION,
            };
            // Pressed again, it takes the order back.
            let next = match choice(&parts.settings, plugin::ORDER) == wanted {
                true => plugin::BY_RUN,
                false => wanted,
            };
            settings::set(s, plugin::ORDER, Value::Text(next.into()));
        }
        _ => about_the_run(s, &parts, command),
    }
    Some(Ok(()))
}

/// The commands of the run that the window shows, and of its selected test.
fn about_the_run(s: &mut State, parts: &Parts, command: &str) {
    let shows = shows(&parts.settings);
    let own = s.editor.parts.test_runs.shown.clone();
    let mut shown = own.borrow_mut();
    let list = parts.runs.lock();
    let Some(run) = list.shown() else {
        return;
    };
    let (id, what) = (run.id, run.what.clone());
    let results = &run.results;
    let selected = shown.selected;
    match command {
        plugin::EXPAND_ALL => shown.close_all(Default::default()),
        plugin::COLLAPSE_ALL => shown.close_all(results.groups()),
        plugin::NEXT_FAILED | plugin::PREVIOUS_FAILED => {
            let forward = command == plugin::NEXT_FAILED;
            if let Some(next) = results.next_failed(shows, selected, forward) {
                shown.show(results, next);
            }
        }
        plugin::STOP => {
            drop(list);
            end(s, parts, parts.runs.stop(id));
        }
        plugin::CLOSE_TAB => {
            drop(list);
            end(s, parts, parts.runs.close(id));
        }
        plugin::REPEAT => {
            drop(list);
            parts.runs.change(id, |run| run.repeats = !run.repeats);
        }
        plugin::RERUN => {
            drop((list, shown));
            begin(s, Wanted::Known(Box::new(what.into())));
        }
        plugin::RERUN_FAILED | plugin::DEBUG_FAILED => {
            let chosen = results.chosen(&results.failed(Shows::default()));
            drop((list, shown));
            if !chosen.is_empty() {
                let now = What {
                    scope: Scope::Several(chosen),
                    how: match command {
                        plugin::DEBUG_FAILED => How::Debug,
                        _ => what.how,
                    },
                    ..what.clone()
                };
                begin(s, known(what, now));
            }
        }
        plugin::RERUN_SELECTED | plugin::DEBUG_SELECTED => {
            let scope = selected.and_then(|at| scope_of(results, at));
            drop((list, shown));
            if let Some(scope) = scope {
                let mut now = What::new(what.framework, what.package, scope);
                if command == plugin::DEBUG_SELECTED {
                    now.how = How::Debug;
                }
                begin(s, Wanted::Known(Box::new(now.into())));
            }
        }
        plugin::UPDATE_SNAPSHOTS => {
            // Of the selected test, or of all the tests of the run whose snapshots are old.
            let selected = selected.and_then(|at| scope_of(results, at));
            let old = results.failed(Shows::default()).into_iter().filter(|at| {
                let node = results.node(*at);
                node.is_some_and(|node| shown::is_about_a_snapshot(node.snapshots, &node.failures))
            });
            let old: Vec<usize> = old.collect();
            let all = (!old.is_empty()).then(|| Scope::Several(results.chosen(&old)));
            drop((list, shown));
            if let Some(scope) = selected.or(all).filter(|_| what.framework.has_snapshots()) {
                let now = What {
                    scope,
                    how: How::Run,
                    updates_snapshots: true,
                    ..what.clone()
                };
                begin(s, known(what, now));
            }
        }
        plugin::OPEN_SOURCE => {
            let place = selected.and_then(|at| {
                let node = results.node(at)?;
                let exact = |name: &String| vec![Part::Text(name.clone())];
                Some((
                    node.file.clone(),
                    node.line,
                    node.names.iter().map(exact).collect(),
                ))
            });
            drop((list, shown));
            if let (Some((file, line, names)), Some(project)) = (place, &s.project) {
                open_test(project, file, line, names);
            }
        }
        plugin::OPEN_FAILURE => {
            let root = parts.root();
            let place = selected.and_then(|at| {
                let mut failures = results.node(at)?.failures.iter();
                failures.find_map(|failure| own_place(&failure.stack, &root))
            });
            drop((list, shown));
            if let Some(place) = place {
                open_written(s, &place);
            }
        }
        plugin::SHOW_REPORT => {
            let report = run.report.as_ref().map(|report| report.path());
            drop((list, shown));
            if let Some(report) = report {
                playwright_shows(s, parts, &what, "show-report", &report);
            }
        }
        plugin::SHOW_TRACE => {
            let trace = selected.and_then(|at| {
                let mut files = results.node(at)?.attachments.iter();
                files.find(|file| file.is_trace()).cloned()
            });
            drop((list, shown));
            if let Some(trace) = trace {
                playwright_shows(s, parts, &what, "show-trace", &trace.path);
            }
        }
        plugin::SHOW_DIFFERENCE => {
            drop((list, shown));
            if let Some(node) = selected {
                show_difference(s, node, 0);
            }
        }
        _ => {}
    }
}

/// A command of Playwright that shows something in a browser of its own, in the window Run, where the person ends it.
fn playwright_shows(s: &mut State, parts: &Parts, what: &What, command: &str, file: &Path) {
    let Some(program) = what.package.program(what.framework, &parts.root()) else {
        return;
    };
    let quoted = |path: &Path| {
        let path = path.to_string_lossy();
        match cfg!(windows) {
            true => format!("\"{path}\""),
            false => format!("'{}'", path.replace('\'', "'\\''")),
        }
    };
    let line = format!("{} {command} {}", quoted(&program), quoted(file));
    crate::editor::runs::once(s, format!("playwright {command}"), line);
}

/// Shows a file that a test left behind: a trace by Playwright, anything else in the editor.
pub(super) fn show_attached(s: &mut State, file: &Attachment) {
    let Some(parts) = parts(s).cloned() else {
        return;
    };
    let what = {
        let list = parts.runs.lock();
        list.shown().map(|run| run.what.clone())
    };
    match (file.is_trace(), what, &s.project) {
        (true, Some(what), _) => playwright_shows(s, &parts, &what, "show-trace", &file.path),
        (false, _, Some(project)) => open_place(project, &file.path, 1, None),
        _ => {}
    }
}

/// Ends the program of a run, if there is one.
fn end(s: &State, parts: &Parts, program: Option<runs::Program>) {
    if let (Some(program), Some(project)) = (program, &s.project) {
        runs::end(parts, &project.debugger, program);
    }
}

/// What runs now in the tab of something bigger.
fn known(what: What, now: What) -> Wanted {
    Wanted::Known(Box::new(Asked {
        what,
        now: Some(now),
        several: t!("editor.tests.several").into_owned(),
        is_quiet: false,
    }))
}

/// A node of the tree as what a run is asked for.
fn scope_of(results: &webcyclone_core::test_runs::Results, at: usize) -> Option<Scope> {
    let node = results.node(at)?;
    if node.is_file() {
        return Some(Scope::File(node.file.clone()));
    }
    // The browser of Playwright is no suite of the file.
    let own = node.names.iter().filter(|name| {
        let is_a_browser = name.starts_with('[') && name.ends_with(']');
        !is_a_browser || Some(*name) != node.names.first()
    });
    Some(Scope::Named {
        file: node.file.clone(),
        names: own.map(|name| vec![Part::Text(name.clone())]).collect(),
        is_suite: node.is_group(),
        line: node.line,
    })
}

/// Opens the values of a failure side by side (RN-76).
pub(super) fn show_difference(s: &State, node: usize, failure: usize) {
    let Some(project) = &s.project else {
        return;
    };
    let values = {
        let list = project.tests.runs.lock();
        let node = list.shown().and_then(|run| run.results.node(node));
        let failure = node.and_then(|node| {
            // The first one that compared something, when it is not this one.
            let own = node.failures.get(failure).filter(|it| it.values.is_some());
            own.or(node.failures.iter().find(|it| it.values.is_some()))
        });
        failure.and_then(|failure| failure.values.clone())
    };
    let Some(values) = values else {
        return;
    };
    let arguments = vec![
        Argument::new("text", values.expected),
        Argument::new("title", t!("editor.tests.window.expected").into_owned()),
        Argument::new("new-text", values.actual),
        Argument::new("new-title", t!("editor.tests.window.actual").into_owned()),
    ];
    let shown = project
        .runner
        .execute_by_person(COMPARE_TEXT.into(), arguments);
    if let Err(error) = shown {
        crate::shell::said(s, error);
    }
}

/// Makes the snapshots of a test of the shown run anew (RN-78).
pub(super) fn update_snapshot(s: &mut State, node: usize) {
    let known = parts(s).and_then(|parts| {
        let list = parts.runs.lock();
        let run = list.shown()?;
        let now = What {
            scope: scope_of(&run.results, node)?,
            how: How::Run,
            updates_snapshots: true,
            ..run.what.clone()
        };
        Some(known(run.what.clone(), now))
    });
    if let Some(known) = known {
        begin(s, known);
    }
}

/// Opens a file at a line, from one.
pub(super) fn open_place(project: &Project, path: &Path, line: u32, column: Option<u32>) {
    open_in(&project.runner, &project.tests.root(), path, line, column);
}

fn open_in(runner: &CommandRunner, root: &Path, path: &Path, line: u32, column: Option<u32>) {
    let path = path.strip_prefix(root).unwrap_or(path);
    let at = Position {
        line: line.saturating_sub(1),
        character: column.unwrap_or(1).saturating_sub(1),
    };
    let location = Location {
        path: path.to_string_lossy().into_owned(),
        range: Range { start: at, end: at },
    };
    runner.run_with(OPEN_FILE, open_arguments(&location));
}

/// Opens the text of a test: at the line that the framework told, else where the text has its name.
fn open_test(project: &Project, file: PathBuf, line: Option<u32>, names_of: Vec<Vec<Part>>) {
    if let Some(line) = line {
        open_place(project, &file, line, None);
        return;
    }
    let (runner, root) = (project.runner.clone(), project.tests.root());
    project.runtime.spawn(Box::pin(async move {
        let text = std::fs::read(&file).unwrap_or_default();
        let found = tests_of(&String::from_utf8_lossy(&text));
        let mut all = 0..found.len();
        let at = all.find(|at| names(&found, *at) == names_of);
        let line = at.map_or(1, |at| found[at].lines.start as u32 + 1);
        open_in(&runner, &root, &file, line, None);
    }));
}

/// Opens a place that the shown run wrote: a path that is not whole begins where the run was.
pub(super) fn open_written(s: &State, place: &Place) {
    let Some(project) = &s.project else {
        return;
    };
    let path = {
        let list = project.tests.runs.lock();
        let run = list.shown();
        run.map(|run| run.what.package.directory.join(&place.path))
    };
    if let Some(path) = path {
        open_place(project, &path, place.line, place.column);
    }
}

/// Ends the last run that goes on, wherever it was started. Whether there is one.
pub(super) fn stop_the_last(s: &State) -> bool {
    let Some(parts) = parts(s) else {
        return false;
    };
    let running = {
        let list = parts.runs.lock();
        let mut running = list.runs.iter().filter(|run| !run.is_over());
        running.next_back().map(|run| run.id)
    };
    if let Some(id) = running {
        end(s, parts, parts.runs.stop(id));
    }
    running.is_some()
}

/// The next failed test of the window, for the keys that go through the places of every list. Whether there is one.
pub(crate) fn go_to_failed(s: &mut State, forward: bool) -> bool {
    let Some(parts) = parts(s).cloned() else {
        return false;
    };
    let command = match forward {
        true => plugin::NEXT_FAILED,
        false => plugin::PREVIOUS_FAILED,
    };
    let has_failed = {
        let list = parts.runs.lock();
        let run = list.shown();
        run.is_some_and(|run| run.results.counts(None).failed > 0)
    };
    if has_failed {
        about_the_run(s, &parts, command);
    }
    has_failed
}

/// A file whose change may change how a test goes: a source, not what a run or a build writes.
fn is_a_source(path: &str) -> bool {
    const MADE: [&str; 7] = [
        "node_modules",
        "coverage",
        "dist",
        "build",
        "test-results",
        "__snapshots__",
        "tmp",
    ];
    let mut parts = path.split('/');
    let extension = path.rsplit_once('.').map_or("", |(_, extension)| extension);
    let is_code = [
        "ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs", "json", "vue",
    ]
    .contains(&extension);
    is_code && parts.all(|part| !part.starts_with('.') && !MADE.contains(&part))
}

/// Auto-test (RN-77): the runs that the person turned it on for are made again, some seconds after the last change.
fn repeat(s: &mut State, now: f64, tx: &mut Tx) {
    let Some(project) = &s.project else {
        return;
    };
    let own = &mut s.editor.parts.test_runs;
    let news = own.changes.as_ref().map(Inbox::drain).unwrap_or_default();
    let mut files = news.iter().flat_map(|changes| &changes.files);
    if files.any(|file| is_a_source(&file.path)) {
        let delay = match project.settings.get(plugin::DELAY.into()) {
            Ok(Value::Integer(seconds)) => seconds.clamp(0, 3_600) as f64,
            _ => 2.,
        };
        own.due = Some(now + delay);
    }
    let Some(due) = own.due else {
        return;
    };
    if now < due {
        tx.wake_at(due);
        return;
    }
    own.due = None;
    let again: Vec<What> = {
        let list = project.tests.runs.lock();
        // One that still runs has the change already, or is made again after the next one.
        let wanted = list.runs.iter().filter(|run| run.repeats && run.is_over());
        wanted.map(|run| run.what.clone()).collect()
    };
    for what in again {
        // Nobody sits at the debugger when a file changes.
        let now = (what.how == How::Debug).then(|| What {
            how: How::Run,
            ..what.clone()
        });
        let asked = Asked {
            now,
            is_quiet: true,
            ..Asked::from(what)
        };
        run_wanted(s, Wanted::Known(Box::new(asked)));
    }
}

/// The start of a frame: the tests of the texts and how they went are followed. Whether something changed.
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    repeat(s, now, tx);
    let Some(project) = &s.project else {
        return false;
    };
    let mut changed = false;
    let has_marks = is_on(&project.settings, plugin::MARKS);
    let list = project.tests.runs.lock();
    let own = &mut s.editor.parts.test_runs;
    let is_news = std::mem::replace(&mut own.seen, list.version) != list.version;
    changed |= is_news;
    let root = project.tests.root();
    let measured = list.runs.iter().filter(|run| run.coverage.is_some());
    let measured = measured.max_by_key(|run| run.id);
    let coverage = measured.and_then(|run| run.coverage.clone());
    for tab in &mut s.editor.tabs {
        let of_tests = &mut tab.parts.test_runs;
        let known = of_tests.covered.as_ref().map(|(_, coverage)| coverage);
        let is_known = match (known, &coverage) {
            (Some(known), Some(coverage)) => Arc::ptr_eq(known, coverage),
            (None, None) => true,
            _ => false,
        };
        if !is_known {
            of_tests.covered = coverage.clone().map(|coverage| (tab.version, coverage));
            changed = true;
        }
        if !has_marks || !is_a_language_of_tests(&tab.language) {
            changed |= !of_tests.found.is_empty();
            (of_tests.found, of_tests.version) = (Rc::default(), None);
            continue;
        }
        let mut is_new = false;
        let answer = of_tests
            .asking
            .as_ref()
            .and_then(|(version, inbox)| Some((*version, inbox.drain().pop()?)));
        if let Some((version, found)) = answer {
            of_tests.asking = None;
            of_tests.version = Some(version);
            is_new = *of_tests.found != found;
            of_tests.found = Rc::new(found);
        }
        if of_tests.version != Some(tab.version) && of_tests.asking.is_none() {
            let (text, file) = (tab.snapshot.clone(), root.join(&tab.name));
            let inbox = answer_of(project, &s.bell, look_for(root.clone(), file, text));
            of_tests.asking = Some((tab.version, inbox));
        }
        if (is_new || is_news) && of_tests.has_marks() {
            let file = root.join(&tab.name);
            let went = margin::how_they_went(&list, &file, &of_tests.found);
            is_new |= *of_tests.went != went;
            of_tests.went = Rc::new(went);
        }
        changed |= is_new;
    }
    changed
}

fn is_a_language_of_tests(language: &str) -> bool {
    language.starts_with("typescript") || language.starts_with("javascript")
}

/// The tests of a text, when its file is one of a framework. Reads the disk.
async fn look_for(root: PathBuf, file: PathBuf, text: Arc<str>) -> Vec<Found> {
    let frameworks = Package::of(&file, &root).map(|package| package.frameworks);
    let frameworks = frameworks.unwrap_or_default();
    match framework_of(&file.to_string_lossy(), &text, &frameworks) {
        Some(_) => tests_of(&text),
        None => Vec::new(),
    }
}

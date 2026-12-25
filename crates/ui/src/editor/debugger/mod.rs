//! The debugger in the window (R7, R8, docs/decisions/0203): the breakpoints of the project in the editors, the debugged runs,
//! and the line where a program stands. The protocol is the core's (`webcyclone_core::debugger`).
//!
//! - [`model`], [`kept`]: the breakpoints and how they are kept; they go with the edits and the names of the files, as
//!   the bookmarks do (`editor::history`).
//! - [`margin`]: the breakpoints before the text and their menu.
//! - [`runs`]: a program in a tab of the terminal with its session of the debugger.
//! - [`plugin`]: the commands with their keys, the settings, the fields.
//!
//! Here is what the window does with them, on its main thread: the commands, and what it follows between two frames.

pub mod kept;
pub mod margin;
pub mod model;
pub mod plugin;
pub mod runs;

use std::{
    collections::{BTreeMap, HashMap},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use rune::{El, Tx, el};
use webcyclone_core::{
    SettingsStore,
    api::{
        commands::Argument, errors::ApiError, processes::ProcessCommand, settings::Settings as _,
        storage::Store, text::Position, values::Value,
    },
    debugger::{Errors, Frame, Go, Place, Set, Spot, Stop, ThreadKey, Wanted, Why, places},
};
use webcyclone_view_api::Look;

use crate::{
    bell::Bell,
    editor::{
        Editor, Tab,
        bookmarks::plugin::text_of,
        caret_of,
        code_view::{rows::Rows, settings::choice},
        follow_the_front,
        history::{self, places::Place as Spotted},
        test_runs,
        view::PAD_Y,
    },
    project::Project,
    window::State,
};
use kept::Kept;
use model::{Breakpoint, Turned};
use plugin::Parts;

#[cfg(test)]
mod tests;

/// How long the line where the program stood stays marked after it went on: a step comes to the next line sooner, and
/// the mark goes there without a frame between them.
const LINGERS: Duration = Duration::from_millis(150);

/// What the window keeps for the debugger of its project.
#[derive(Default)]
pub struct InWindow {
    reading: Reading,
    /// The version of the breakpoints that the store has.
    saved: u64,
    /// The one that was last seen.
    shown: u64,
    /// What the programs were told to stop at.
    told: Option<Wanted>,
    /// The versions of the sessions that the window has seen, by their runs.
    seen: HashMap<u64, u64>,
    /// The stops that the person was led to, by their threads: the number of each.
    led: HashMap<(u64, ThreadKey), u64>,
    /// Where the person looks at a program.
    pub standing: Option<Standing>,
    /// Where the running programs have the breakpoints.
    pub(crate) set: Rc<BTreeMap<u64, Set>>,
    pub(crate) is_debugged: bool,
}

/// How far the window is with the breakpoints of the last run.
#[derive(Default)]
enum Reading {
    #[default]
    NotAsked,
    Asked(async_channel::Receiver<Result<Option<String>, ApiError>>),
    /// They are there, and new ones are kept.
    Done,
    /// They cannot be kept: a newer program wrote them, or the store cannot be read.
    NotKept,
}

/// A program that stands, and the frame that the person looks at.
#[derive(Clone)]
pub struct Standing {
    pub run: u64,
    pub thread: ThreadKey,
    pub stop: Arc<Stop>,
    /// The number of the frame, the innermost first.
    pub frame: usize,
    /// It went on then: the mark of its line goes soon.
    gone: Option<Instant>,
}

impl Standing {
    pub fn frame(&self) -> Option<&Frame> {
        self.stop.frames.get(self.frame)
    }
}

impl InWindow {
    /// Whether a program stands where the person looks.
    pub fn stands(&self) -> bool {
        let standing = self.standing.as_ref();
        standing.is_some_and(|standing| standing.gone.is_none())
    }
}

/// What a press on a breakpoint, on the number of a line or on an item of their menu does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Button {
    /// The file and the line.
    Add(String, u32),
    AddConditional(String, u32),
    AddLogging(String, u32),
    Toggle(String, u32),
    RunTo(String, u32),
    Turn(u64, Turned),
    Condition(u64),
    Expression(u64),
    Remove(u64),
}

/// What a field was asked for: a breakpoint that is there, or a new one at a line.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Of {
    There(u64),
    New(String, u32),
}

impl Of {
    fn id(&self) -> String {
        match self {
            Self::There(id) => format!("breakpoint-{id}"),
            Self::New(path, line) => format!("line-{line}/{path}"),
        }
    }

    fn read(id: &str) -> Option<Self> {
        if let Some(id) = id.strip_prefix("breakpoint-") {
            return id.parse().ok().map(Self::There);
        }
        let (line, path) = id.strip_prefix("line-")?.split_once('/')?;
        Some(Self::New(path.to_owned(), line.parse().ok()?))
    }
}

/// A press; what it cannot do is said in the window.
pub fn press(s: &mut State, button: Button) {
    let Some(project) = &s.project else {
        return;
    };
    let parts = project.debugger.clone();
    let mut breakpoints = parts.breakpoints.lock();
    let asked = match button {
        Button::Add(path, line) => {
            breakpoints.add(Breakpoint::new(&path, line));
            None
        }
        Button::Toggle(path, line) => {
            breakpoints.toggle(&path, line);
            None
        }
        Button::Turn(id, what) => {
            breakpoints.turn(id, what);
            None
        }
        Button::Remove(id) => {
            breakpoints.remove(id);
            None
        }
        Button::AddConditional(path, line) => Some((plugin::CONDITION, Of::New(path, line))),
        Button::AddLogging(path, line) => Some((plugin::EXPRESSION, Of::New(path, line))),
        Button::Condition(id) => Some((plugin::CONDITION, Of::There(id))),
        Button::Expression(id) => Some((plugin::EXPRESSION, Of::There(id))),
        Button::RunTo(path, line) => {
            drop(breakpoints);
            run_to(s, &path, line);
            return;
        }
    };
    let Some((field, of)) = asked else {
        return;
    };
    let now = match &of {
        Of::There(id) => breakpoints.get(*id).map(|breakpoint| match field {
            plugin::CONDITION => breakpoint.condition.clone(),
            _ => breakpoint.expression.clone(),
        }),
        Of::New(..) => Some(String::new()),
    };
    drop(breakpoints);
    let Some(now) = now else {
        return;
    };
    let args = vec![Argument::new(plugin::ELEMENT, of.id())];
    let shown = parts.host.dialogs.ask_text(field.into(), now, None, args);
    if let Err(error) = shown {
        crate::shell::said(s, error);
    }
}

/// The line of the caret of the person, with what was typed until now.
fn here(editor: &mut Editor) -> Option<(String, u32)> {
    follow_the_front(editor);
    let tab = editor.front()?;
    Some((tab.name.clone(), caret_of(tab).line))
}

/// Does a command of the plugin; `None`: it is not one of them.
pub fn run(s: &mut State, command: &str, args: &[Argument]) -> Option<Result<(), ApiError>> {
    if !plugin::is_window_command(command) {
        return None;
    }
    let parts = s.project.as_ref()?.debugger.clone();
    let button = match command {
        plugin::TOGGLE => here(&mut s.editor).map(|(path, line)| Button::Toggle(path, line)),
        plugin::TOGGLE_TEMPORARY => {
            if let Some((path, line)) = here(&mut s.editor) {
                let mut breakpoints = parts.breakpoints.lock();
                match breakpoints.at(&path, line).map(|breakpoint| breakpoint.id) {
                    Some(id) => breakpoints.remove(id),
                    None => {
                        let once = Breakpoint {
                            is_once: true,
                            ..Breakpoint::new(&path, line)
                        };
                        breakpoints.add(once);
                    }
                }
            }
            None
        }
        plugin::TURN => here(&mut s.editor).and_then(|(path, line)| {
            let breakpoints = parts.breakpoints.lock();
            let there = breakpoints.at(&path, line)?;
            Some(Button::Turn(there.id, Turned::On))
        }),
        plugin::CONDITIONAL | plugin::LOGGING => here(&mut s.editor).map(|(path, line)| {
            let breakpoints = parts.breakpoints.lock();
            let there = breakpoints.at(&path, line).map(|breakpoint| breakpoint.id);
            match (command, there) {
                (plugin::CONDITIONAL, Some(id)) => Button::Condition(id),
                (plugin::CONDITIONAL, None) => Button::AddConditional(path, line),
                (_, Some(id)) => Button::Expression(id),
                (_, None) => Button::AddLogging(path, line),
            }
        }),
        plugin::MUTE => {
            let mut breakpoints = parts.breakpoints.lock();
            let is_muted = breakpoints.is_muted();
            breakpoints.mute(!is_muted);
            None
        }
        plugin::CLEAR => {
            parts.breakpoints.lock().clear(None);
            None
        }
        plugin::CLEAR_FILE => {
            if let Some((path, _)) = here(&mut s.editor) {
                parts.breakpoints.lock().clear(Some(&path));
            }
            None
        }
        plugin::SET_CONDITION | plugin::SET_EXPRESSION => {
            let of = text_of(args, plugin::ELEMENT).and_then(Of::read);
            let text = text_of(args, plugin::TEXT).unwrap_or_default();
            if let Some(of) = of {
                typed(&parts, command == plugin::SET_CONDITION, of, text);
            }
            None
        }
        plugin::DEBUG_FILE => return Some(debug_the_file(s)),
        plugin::STOP => return Some(stop(s)),
        plugin::SHOW_POINT => return Some(show_the_point(s)),
        plugin::TO_CURSOR => here(&mut s.editor).map(|(path, line)| Button::RunTo(path, line)),
        plugin::RESUME => {
            go(s, Go::Resume);
            None
        }
        plugin::PAUSE => {
            pause(s);
            None
        }
        plugin::OVER => {
            go(s, Go::Over);
            None
        }
        plugin::INTO => {
            go(s, Go::Into);
            None
        }
        plugin::OUT => {
            go(s, Go::Out);
            None
        }
        _ => return None,
    };
    if let Some(button) = button {
        press(s, button);
    }
    Some(Ok(()))
}

/// What the person typed into a field: a breakpoint gets it, a new one comes with it. An empty condition is none; a field
/// for a new breakpoint that stays empty makes a plain one.
fn typed(parts: &Parts, is_a_condition: bool, of: Of, text: &str) {
    let mut breakpoints = parts.breakpoints.lock();
    match (of, is_a_condition) {
        (Of::There(id), true) => breakpoints.set_condition(id, text),
        (Of::There(id), false) => breakpoints.set_expression(id, text),
        (Of::New(path, line), true) => {
            if let Some(id) = breakpoints.add(Breakpoint::new(&path, line)) {
                breakpoints.set_condition(id, text);
            }
        }
        (Of::New(path, line), false) => {
            breakpoints.add(Breakpoint::logging(&path, line, text));
        }
    }
}

// The programs.

/// Goes on with the program where the person looks.
fn go(s: &mut State, go: Go) {
    let standing = s.editor.parts.debugger.standing.as_ref();
    let standing = standing.filter(|standing| standing.gone.is_none());
    let run = standing.and_then(|standing| {
        let run = s.project.as_ref()?.debugger.runs.get(standing.run)?;
        Some((run, standing.thread.clone()))
    });
    if let Some((run, thread)) = run {
        run.session.go(&thread, go);
    }
}

fn run_to(s: &mut State, path: &str, line: u32) {
    let Some(project) = &s.project else {
        return;
    };
    let file = project.debugger.root().join(path);
    go(s, Go::To(file, Spot::new(line, 0)));
}

/// Every thread that runs stops at its next statement.
fn pause(s: &State) {
    let Some(project) = &s.project else {
        return;
    };
    for run in project.debugger.runs.all() {
        for thread in run.session.threads() {
            run.session.go(&thread.key, Go::Pause);
        }
    }
}

/// Ends the program that the person looks at, or the last one that was started.
fn stop(s: &State) -> Result<(), ApiError> {
    let Some(project) = &s.project else {
        return Ok(());
    };
    let runs = project.debugger.runs.all();
    let looked_at = s.editor.parts.debugger.standing.as_ref();
    let looked_at = looked_at.and_then(|standing| runs.iter().find(|run| run.id == standing.run));
    let run = looked_at.or(runs.last());
    match run.and_then(|run| run.terminal) {
        Some(terminal) => project.debugger.host.terminals.stop(terminal),
        None => Ok(()),
    }
}

/// The line where the program stands comes in sight, whatever is in front.
fn show_the_point(s: &mut State) -> Result<(), ApiError> {
    let place = s.editor.parts.debugger.standing.as_ref();
    let place = place.and_then(|standing| standing.frame());
    let place = place.and_then(|frame| named(s.project.as_ref()?, &frame.place));
    match place {
        Some(place) => history::go_to(&mut s.editor, &place),
        None => Ok(()),
    }
}

/// The place of a frame as the documents name it; `None`: a script without a file.
pub fn named(project: &Project, place: &Place) -> Option<Spotted> {
    let Place::File(path, at) = place else {
        return None;
    };
    let name = match path.strip_prefix(project.debugger.root()) {
        Ok(name) => name.to_string_lossy().into_owned(),
        Err(_) => path.to_string_lossy().into_owned(),
    };
    Some(Spotted::new(name, Position::new(at.line, at.column)))
}

/// Runs the file in front under the debugger, with everything written before that.
fn debug_the_file(s: &mut State) -> Result<(), ApiError> {
    // A file of tests is no program: its tests are debugged (R14).
    if test_runs::debug_at_the_caret(s) {
        return Ok(());
    }
    let Some((path, _)) = here(&mut s.editor) else {
        return Ok(());
    };
    // The one that the shell of the person finds; another one is chosen with the runs (R18).
    let command = ProcessCommand::new("node", [path.as_str()]);
    let title = path.rsplit('/').next().unwrap_or(&path).to_owned();
    start(s, title, command)
}

/// Runs a program under the debugger, in a tab of the terminal: for a file, a script of npm, a test. The documents are
/// written first. What keeps it from starting is said in the window.
pub fn start(s: &mut State, title: String, command: ProcessCommand) -> Result<(), ApiError> {
    let Some(project) = &s.project else {
        return Ok(());
    };
    let wanted = wanted(&project.debugger, &project.settings);
    let runtime = project.runtime.clone();
    let (parts, bell, messages) = (
        project.debugger.clone(),
        s.bell.clone(),
        project.messages.clone(),
    );
    let written = s.editor.tabs.iter().filter(|tab| tab.is_modified());
    let written: Vec<String> = written.map(|tab| tab.name.clone()).collect();
    let documents = project.debugger.host.documents.clone();
    project.runtime.spawn(Box::pin(async move {
        let started = match documents.save(written).await {
            Ok(()) => runs::start(parts, wanted, runtime, bell.clone(), title, command)
                .await
                .map(drop),
            Err(error) => Err(error),
        };
        if let Err(error) = started {
            messages.command_failed(error);
        }
        bell.ring();
    }));
    Ok(())
}

/// What stops the programs, by the breakpoints and the settings.
pub(super) fn wanted(parts: &Parts, settings: &SettingsStore) -> Wanted {
    let root = parts.root();
    let texts = |key: &str| match settings.get(key.into()) {
        Ok(Value::Texts(texts)) => texts,
        _ => Vec::new(),
    };
    let errors = match choice(settings, plugin::ERRORS).as_str() {
        plugin::ALL => Errors::All,
        plugin::UNCAUGHT => Errors::Uncaught,
        _ => Errors::None,
    };
    let breakpoints = parts.breakpoints.lock();
    let all = breakpoints.all().iter();
    Wanted {
        breakpoints: all.map(|it| it.for_the_program(&root)).collect(),
        is_muted: breakpoints.is_muted(),
        errors,
        error_names: texts(plugin::ERROR_NAMES),
        skipped: texts(plugin::SKIPPED)
            .iter()
            .filter_map(|mask| places::pattern_of_a_mask(mask))
            .collect(),
        root,
    }
}

// What the window follows.

/// Asks for the breakpoints of the last run, on a thread of the core.
fn ask(project: &Project, bell: &Bell) -> Reading {
    let (sender, answer) = async_channel::bounded(1);
    let (storage, bell) = (project.debugger.host.storage.clone(), bell.clone());
    project.runtime.spawn(Box::pin(async move {
        // The store answers from memory once it was read: a flush waits for it.
        let read = match storage.flush(Store::Project).await {
            Ok(()) => storage.get(Store::Project, kept::KEY.into()),
            Err(error) => Err(error),
        };
        let _ = sender.try_send(read);
        bell.ring();
    }));
    Reading::Asked(answer)
}

fn newer() -> ApiError {
    ApiError {
        code: "debugger.newer".into(),
        place: "the breakpoints of the project".into(),
        message:
            "a newer version of the program wrote them: this one neither shows nor changes them"
                .into(),
        expected: "breakpoints of this version or of an older one".into(),
        fix: "open the project with the newer version".into(),
        source: None,
    }
}

/// The start of a frame: the breakpoints of the last run come and new ones are kept, the programs get what changed, and a
/// program that stopped has the person at its line. Whether the window has to be built again.
pub fn poll(s: &mut State, tx: &mut Tx) -> bool {
    keep(s);
    let changed = follow(s, tx);
    let Some(project) = &s.project else {
        return false;
    };
    let version = project.debugger.breakpoints.lock().version();
    let own = &mut s.editor.parts.debugger;
    changed | (std::mem::replace(&mut own.shown, version) != version)
}

/// The breakpoints and the store.
fn keep(s: &mut State) {
    let Some(project) = &s.project else {
        return;
    };
    let Parts {
        breakpoints, host, ..
    } = &project.debugger;
    let own = &mut s.editor.parts.debugger;
    if let Reading::NotAsked = own.reading {
        own.reading = ask(project, &s.bell);
    }
    let mut breakpoints = breakpoints.lock();
    if let Reading::Asked(answer) = &own.reading
        && let Ok(answer) = answer.try_recv()
    {
        let text = answer.map(|text| kept::read(text.as_deref()));
        own.reading = match text {
            Ok(Kept::Nothing) => Reading::Done,
            Ok(Kept::Read(kept)) => {
                breakpoints.put_back(kept);
                Reading::Done
            }
            Ok(Kept::Newer) => {
                project.messages.command_failed(newer());
                Reading::NotKept
            }
            Err(error) => {
                project.messages.command_failed(error);
                Reading::NotKept
            }
        };
    }
    if breakpoints.version() != own.saved && matches!(own.reading, Reading::Done) {
        own.saved = breakpoints.version();
        let text = kept::written(&breakpoints);
        let kept = host
            .storage
            .set(Store::Project, kept::KEY.into(), Some(text));
        if let Err(error) = kept {
            project.messages.command_failed(error);
        }
    }
}

/// The programs: they get what the person changed, and the window sees where they stand.
fn follow(s: &mut State, tx: &mut Tx) -> bool {
    let Some(project) = s.project.clone() else {
        return false;
    };
    let parts = &project.debugger;
    let runs = parts.runs.all();
    let own = &mut s.editor.parts.debugger;
    if runs.is_empty() && !own.is_debugged {
        return false;
    }
    let mut changed = own.is_debugged == runs.is_empty();
    own.is_debugged = !runs.is_empty();
    let wanted = wanted(parts, &project.settings);
    if own.told.as_ref() != Some(&wanted) {
        for run in &runs {
            run.session.want(wanted.clone());
        }
        own.told = Some(wanted);
    }
    let versions = runs.iter().map(|run| (run.id, run.session.version()));
    let versions: HashMap<u64, u64> = versions.collect();
    let is_news = own.seen != versions;
    own.seen = versions;
    let mut leads_to = None;
    if is_news {
        changed = true;
        let mut set = BTreeMap::new();
        let mut stops = Vec::new();
        for run in &runs {
            for (id, place) in run.session.set() {
                let known = set.entry(id).or_insert(place);
                if *known == Set::Nowhere {
                    *known = place;
                }
            }
            let threads = run.session.threads().into_iter();
            stops.extend(threads.filter_map(|thread| Some((run.id, thread.key, thread.stop?))));
        }
        own.set = Rc::new(set);
        own.led
            .retain(|(run, thread), _| stops.iter().any(|(id, key, _)| id == run && key == thread));
        // Where the person looks: there still, or gone on.
        if let Some(standing) = &mut own.standing {
            let now = stops
                .iter()
                .find(|(run, thread, _)| *run == standing.run && *thread == standing.thread);
            match now {
                Some((.., stop)) if stop.number == standing.stop.number => standing.gone = None,
                _ => standing.gone = standing.gone.or_else(|| Some(Instant::now())),
            }
        }
        for (run, thread, stop) in stops {
            let place = (run, thread.clone());
            if own.led.get(&place) == Some(&stop.number) {
                continue;
            }
            own.led.insert(place, stop.number);
            once(parts, &stop);
            // A program that stops while the person looks at another one does not take them away.
            let looks = own.standing.as_ref();
            let looks_elsewhere = looks.is_some_and(|standing| {
                standing.gone.is_none() && (standing.run, &standing.thread) != (run, &thread)
            });
            if looks_elsewhere {
                continue;
            }
            let own_frame =
                |frame: &Frame| !frame.is_library && named(&project, &frame.place).is_some();
            let frame = stop.frames.iter().position(own_frame).unwrap_or(0);
            let standing = Standing {
                run,
                thread,
                stop: Arc::new(stop),
                frame,
                gone: None,
            };
            leads_to = standing
                .frame()
                .and_then(|frame| named(&project, &frame.place));
            own.standing = Some(standing);
        }
    }
    // The line of a program that went on is marked a little longer.
    let gone = own.standing.as_ref().and_then(|standing| standing.gone);
    if let Some(since) = gone {
        match LINGERS.checked_sub(since.elapsed()) {
            Some(left) if !runs.is_empty() => tx.wake_after(left),
            _ => {
                own.standing = None;
                changed = true;
            }
        }
    }
    if let Some(place) = leads_to {
        // The person is where they were when the file does not open.
        if let Err(error) = history::go_to(&mut s.editor, &place) {
            project.messages.command_failed(error);
        }
    }
    changed
}

/// The breakpoints that are for one stop go with it.
fn once(parts: &Parts, stop: &Stop) {
    let Why::Breakpoints(ids) = &stop.why else {
        return;
    };
    let mut breakpoints = parts.breakpoints.lock();
    for id in ids {
        if breakpoints.get(*id).is_some_and(|it| it.is_once) {
            breakpoints.remove(*id);
        }
    }
}

// The line where the program stands.

pub fn point_key(id: u64) -> String {
    format!("editor-execution-point-{id}")
}

/// The line of a text where the program stands, behind the text: the innermost frame stronger than one that waits for a
/// call.
pub(crate) fn point(s: &State, tab: &Tab, rows: &Rows, look: &Look, line: f32) -> Option<El> {
    let standing = s.editor.parts.debugger.standing.as_ref()?;
    let place = named(s.project.as_ref()?, &standing.frame()?.place)?;
    let at = place.position.line as usize;
    if place.path != tab.name || at >= tab.lines {
        return None;
    }
    let strength = if standing.frame == 0 { 0.32 } else { 0.16 };
    let row = rows.of(rows.shown(at));
    Some(
        el().key(point_key(tab.id))
            .pin(Some(0.), Some(PAD_Y + row as f32 * line), Some(0.), None)
            .h(rows.height_of(at) as f32 * line)
            .fill(look.accent().alpha(strength))
            .a11y_hidden(),
    )
}

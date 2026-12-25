//! The debugger in the window (R7, R8, docs/decisions/0203): the breakpoints of the project in the editors, the debugged runs,
//! and the line where a program stands. The protocol is the core's (`webcyclone_core::debugger`).
//!
//! - [`model`], [`kept`]: the breakpoints and how they are kept; they go with the edits and the names of the files, as
//!   the bookmarks do (`editor::history`).
//! - [`margin`]: the breakpoints before the text and their menu.
//! - [`runs`]: a program in a tab of the terminal with its session of the debugger.
//! - [`attach`]: a program that runs already (R12).
//! - [`variables`], [`frames`]: the window Debug (R9): the tree of the values of a call, and beside it the calls, the
//!   threads and the buttons.
//! - [`expression`], [`evaluate`], [`quick`]: what the code at a place is for the program, the field that works an
//!   expression out, and the popup with a value over the code (R10, R11).
//! - [`complete`]: the names under the field of an expression (R21).
//! - [`inline`]: the values after the lines of the code (R11).
//! - [`watches`]: the expressions that every stop works out (R21).
//! - [`console`]: what the programs write to their console, and the code that they run for the person (R21).
//! - [`opened`]: a value that opens where it stands.
//! - [`list`]: the window of all the breakpoints (R22).
//! - [`smart`]: the calls of a statement that a step may go into (R22).
//! - [`plugin`]: the commands with their keys, the settings, the fields.
//!
//! Here is what the window does with them, on its main thread: the commands, and what it follows between two frames.

pub mod attach;
pub mod complete;
pub mod console;
pub mod evaluate;
pub mod expression;
pub mod frames;
pub mod inline;
pub mod kept;
pub mod list;
pub mod margin;
pub mod model;
pub mod opened;
pub mod plugin;
pub mod quick;
pub mod runs;
pub mod smart;
pub mod variables;
pub mod watches;

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use rune::{El, Tx, el};
use rust_i18n::t;
use webcyclone_core::{
    ContextKeys, SettingsStore,
    api::{
        commands::Argument, errors::ApiError, processes::ProcessCommand, settings::Settings as _,
        storage::Store, text::Position, texts::Message, values::Value,
    },
    debugger::{
        Errors, Frame, Go, Place, Set, Spot, Stop, ThreadKey, ThreadShown, Wanted, Why, places,
    },
};
use webcyclone_view_api::Look;

use crate::{
    bell::Bell,
    editor::{
        Editor, Tab,
        bookmarks::plugin::text_of,
        caret_of,
        code_view::{
            menu,
            rows::Rows,
            settings::{choice, is_on},
        },
        follow_the_front,
        history::{self, places::Place as Spotted},
        test_runs,
        view::PAD_Y,
    },
    key_contexts,
    project::Project,
    shell::moving,
    window::State,
};
use kept::Kept;
use model::{Breakpoint, Turned};
use plugin::Parts;
use variables::At;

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
    /// The threads of the runs, in the order they came.
    pub(crate) threads: Vec<(u64, ThreadShown)>,
    /// The calls of the libraries are in the list too.
    pub(crate) shows_libraries: bool,
    /// Where the running programs have the breakpoints.
    pub(crate) set: Rc<BTreeMap<u64, Set>>,
    pub(crate) is_debugged: bool,
    /// The field over the variables, and the popup with a value over the code.
    pub evaluating: evaluate::Evaluating,
    pub complete: complete::Complete,
    pub quick: quick::Quick,
    /// The values after the lines of the code.
    pub inline: inline::Inline,
    pub console: console::Console,
    /// The window of all the breakpoints, while it is open.
    pub dialog: Option<Box<list::Dialog>>,
    /// The version of the watches that the tree has.
    watched: u64,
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

    /// The pointer rests at a place of the text in front. Whether a program stands that may say what is there.
    pub(in crate::editor) fn points_at(&mut self, at: usize) -> bool {
        let stands = self.stands();
        if stands {
            self.quick.pointed = Some(at);
        }
        stands
    }
}

/// What a press on a breakpoint, on the number of a line or on an item of their menu does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Button {
    /// The file and the line.
    Add(String, u32),
    AddConditional(String, u32),
    AddLogging(String, u32),
    /// Into a function inside of the line: the file, the line and the first statement of the function.
    AddInside(String, u32, u32),
    Toggle(String, u32),
    RunTo(String, u32),
    /// Into a call of the statement, or into a function that it gives to somebody ([`smart`]).
    Into(String, smart::Goal),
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
        Button::AddInside(path, line, column) => {
            breakpoints.add(Breakpoint {
                column: Some(column),
                ..Breakpoint::new(&path, line)
            });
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
            run_to(s, &path, line, Go::To);
            return;
        }
        Button::Into(path, goal) => {
            drop(breakpoints);
            let file = parts.root().join(path);
            let spot = |at: Position| Spot::new(at.line, at.character);
            go(
                s,
                match goal.end {
                    Some(end) => Go::IntoCall(file, spot(goal.at), spot(end)),
                    None => Go::OnlyTo(file, spot(goal.at)),
                },
            );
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
pub fn run(
    s: &mut State,
    command: &str,
    args: &[Argument],
    tx: &mut Tx,
) -> Option<Result<(), ApiError>> {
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
        plugin::ALL_BREAKPOINTS => {
            list::open(s, tx);
            None
        }
        plugin::RESTORE => {
            parts.breakpoints.lock().restore();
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
        plugin::ANOTHER_PORT => return Some(attach::ask(&parts, None)),
        plugin::ATTACH_TO => {
            let typed = text_of(args, plugin::TEXT).unwrap_or_default();
            let project = s.project.as_ref()?;
            return Some(attach::attach_to(project, &s.bell, typed));
        }
        plugin::SHOW_POINT => return Some(show_the_point(s)),
        plugin::ONLY_TO_CURSOR => {
            if let Some((path, line)) = here(&mut s.editor) {
                run_to(s, &path, line, Go::OnlyTo);
            }
            None
        }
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
        plugin::SMART_INTO => {
            go_into_a_chosen_call(s, tx);
            None
        }
        plugin::FORCE_INTO => {
            go(s, Go::ForceInto);
            None
        }
        plugin::FORCE_OVER => {
            go(s, Go::ForceOver);
            None
        }
        plugin::LIBRARIES => {
            let own = &mut s.editor.parts.debugger;
            own.shows_libraries = !own.shows_libraries;
            None
        }
        plugin::EVALUATE => {
            evaluate::open(s);
            None
        }
        plugin::QUICK_EVALUATE => {
            quick::ask(s);
            None
        }
        plugin::SHOW_CONSOLE => {
            s.editor.parts.debugger.console.is_shown = true;
            evaluate::show(s);
            None
        }
        plugin::ADD_WATCH => {
            let code = match text_of(args, plugin::ELEMENT) {
                Some(_) => value_of(s, args).map(|(.., value)| value.path),
                None => evaluate::pointed_at(s),
            };
            if let Some(code) = code {
                parts.breakpoints.lock().watches.add(&code, None);
                return Some(parts.host.tool_windows.show(plugin::WINDOW.into(), false));
            }
            None
        }
        plugin::NEW_WATCH | plugin::INLINE_WATCH | plugin::EDIT_WATCH => {
            return Some(ask_for_a_watch(s, &parts, command, args));
        }
        plugin::SET_WATCH => {
            let of = text_of(args, plugin::ELEMENT).unwrap_or_default();
            let code = text_of(args, plugin::TEXT).unwrap_or_default();
            let mut breakpoints = parts.breakpoints.lock();
            let watches = &mut breakpoints.watches;
            match (variables::watch_of(of), Of::read(of)) {
                (Some(id), _) => watches.set(id, code),
                (None, Some(Of::New(path, line))) => drop(watches.add(code, Some((path, line)))),
                (None, _) => drop(watches.add(code, None)),
            }
            None
        }
        plugin::REMOVE_WATCH | plugin::WATCH_UP | plugin::WATCH_DOWN => {
            let id = text_of(args, plugin::ELEMENT).and_then(variables::watch_of);
            let mut breakpoints = parts.breakpoints.lock();
            let watches = &mut breakpoints.watches;
            match (id, command) {
                (Some(id), plugin::REMOVE_WATCH) => watches.remove(id),
                (Some(id), _) => watches.shift(id, command == plugin::WATCH_DOWN),
                (None, _) => {}
            }
            None
        }
        plugin::REMOVE_WATCHES => {
            parts.breakpoints.lock().watches.clear();
            None
        }
        plugin::PAUSE_WATCHES => {
            let mut breakpoints = parts.breakpoints.lock();
            let watches = &mut breakpoints.watches;
            watches.pause(!watches.is_paused());
            None
        }
        plugin::SET_VALUE => return Some(ask_for_a_value(s, args, None)),
        plugin::SET_VALUE_TO => {
            set_a_value(s, args);
            None
        }
        plugin::COPY_VALUE | plugin::COPY_NAME => {
            copy(s, args, command == plugin::COPY_NAME);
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

/// Smart Step Into: the person chooses among the calls of the statement where the program stands; the only one needs no
/// choice, and without one it is an ordinary step.
fn go_into_a_chosen_call(s: &mut State, tx: &mut Tx) {
    let own = &s.editor.parts.debugger;
    // A step goes from where the program is, whichever call the person looks at.
    let frame = own.standing.as_ref().and_then(|it| it.stop.frames.first());
    let place = frame.and_then(|frame| named(s.project.as_ref()?, &frame.place));
    let tab = place.as_ref().and_then(|place| {
        let mut tabs = s.editor.tabs.iter();
        tabs.find(|tab| tab.name == place.path)
    });
    let Some((place, tab)) = place.as_ref().zip(tab) else {
        return go(s, Go::Into);
    };
    let mut goals = smart::goals(&tab.language, &tab.snapshot, place.position);
    let (path, id) = (place.path.clone(), tab.id);
    if goals.len() < 2 {
        return match goals.pop() {
            Some(goal) => press(s, Button::Into(path, goal)),
            None => go(s, Go::Into),
        };
    }
    let title = t!("editor.debugger.menu.step_into").into_owned();
    let items = goals.into_iter().map(|goal| {
        menu::Line::Item(menu::Item {
            title: goal.title.clone(),
            is_checked: false,
            act: menu::Act::Debugger(Button::Into(path.clone(), goal)),
        })
    });
    let lines = std::iter::once(menu::Line::Title(title)).chain(items);
    let mut menu = menu::Menu::new(menu::Place::Under(step_key(id)), lines.collect());
    menu.highlighted = Some(0);
    if let Err(error) = show_the_point(s) {
        crate::shell::said(s, error);
    }
    menu::open_over_the_window(s, menu, tx);
}

fn run_to(s: &mut State, path: &str, line: u32, how: fn(PathBuf, Spot) -> Go) {
    let Some(project) = &s.project else {
        return;
    };
    let file = project.debugger.root().join(path);
    go(s, how(file, Spot::new(line, 0)));
}

/// The person looks at another call of the program: its line comes in sight, and its variables.
pub(crate) fn look_at(s: &mut State, frame: usize) {
    if let Some(standing) = &mut s.editor.parts.debugger.standing {
        standing.frame = frame;
    }
    show_the_variables(s);
    if let Err(error) = show_the_point(s) {
        crate::shell::said(s, error);
    }
}

/// The person looks at another thread, if it stands.
pub(crate) fn look_at_a_thread(s: &mut State, run: u64, key: &ThreadKey) {
    let own = &mut s.editor.parts.debugger;
    let mut threads = own.threads.iter();
    let thread = threads.find(|(id, thread)| *id == run && thread.key == *key);
    let Some(stop) = thread.and_then(|(_, thread)| thread.stop.clone()) else {
        return;
    };
    let Some(project) = &s.project else {
        return;
    };
    let frame = first_own(project, &stop);
    own.standing = Some(Standing {
        run,
        thread: key.clone(),
        stop: Arc::new(stop),
        frame,
        gone: None,
    });
    look_at(s, frame);
}

/// The innermost call of the person, which is what they want to see of a stop in a library.
fn first_own(project: &Project, stop: &Stop) -> usize {
    let is_own = |frame: &Frame| !frame.is_library && named(project, &frame.place).is_some();
    stop.frames.iter().position(is_own).unwrap_or(0)
}

/// The tree of the window Debug has the variables of the call that the person looks at. While a program goes from one stop
/// to the next one it keeps the ones it had, so what is open in it stays open.
fn show_the_variables(s: &mut State) {
    let Some(project) = s.project.clone() else {
        return;
    };
    let parts = &project.debugger;
    let at = match &s.editor.parts.debugger.standing {
        Some(standing) if standing.gone.is_some() => return,
        Some(standing) => parts.runs.get(standing.run).map(|run| At {
            session: run.session,
            thread: standing.thread.clone(),
            stop: standing.stop.clone(),
            frame: standing.frame,
        }),
        None => None,
    };
    if parts.looking.look(at) {
        quick::close(s);
        // Another call has other names.
        s.editor.parts.debugger.complete.close();
        // A window that was never shown has nothing to read again.
        let _ = parts.host.tool_windows.refresh(plugin::WINDOW.into(), None);
    }
}

/// The field for a watch: for a new one, for one in the code at the line of the caret, or for another expression in the
/// place of one.
fn ask_for_a_watch(
    s: &mut State,
    parts: &Parts,
    command: &str,
    args: &[Argument],
) -> Result<(), ApiError> {
    let (of, now) = match command {
        plugin::NEW_WATCH => ("new".to_owned(), String::new()),
        plugin::INLINE_WATCH => {
            let code = evaluate::pointed_at(s).unwrap_or_default();
            let Some((path, line)) = here(&mut s.editor) else {
                return Ok(());
            };
            (Of::New(path, line).id(), code)
        }
        _ => {
            let node = text_of(args, plugin::ELEMENT).unwrap_or_default();
            let breakpoints = parts.breakpoints.lock();
            let id = variables::watch_of(node);
            let watch = id.and_then(|id| breakpoints.watches.get(id));
            let Some(watch) = watch else {
                return Ok(());
            };
            (node.to_owned(), watch.expression.clone())
        }
    };
    let args = vec![Argument::new(plugin::ELEMENT, of)];
    let dialogs = &parts.host.dialogs;
    dialogs.ask_text(plugin::WATCH_FIELD.into(), now, None, args)
}

/// The key of the selected row of the window Debug, for the conditions of the commands.
pub(crate) fn add_the_row(window: &str, row: Option<&str>, keys: &mut ContextKeys) {
    if window == plugin::WINDOW && row.and_then(variables::watch_of).is_some() {
        keys.set(key_contexts::DEBUGGER_ROW, key_contexts::WATCH);
    }
}

/// The value at the row that a command is about.
fn value_of(s: &State, args: &[Argument]) -> Option<(Parts, String, variables::Value)> {
    let node = text_of(args, plugin::ELEMENT)?;
    let parts = s.project.as_ref()?.debugger.clone();
    let value = parts.looking.known(node)?;
    Some((parts, node.to_owned(), value))
}

/// The field for another value (RN-48), with the one that is there; after a wrong expression with it and why.
fn ask_for_a_value(
    s: &State,
    args: &[Argument],
    wrong: Option<(String, String)>,
) -> Result<(), ApiError> {
    let Some((parts, node, value)) = value_of(s, args) else {
        return Ok(());
    };
    if value.place.is_none() {
        return Ok(());
    }
    ask_again(&parts, node, value.value.as_code(), wrong)
}

fn ask_again(
    parts: &Parts,
    node: String,
    now: String,
    wrong: Option<(String, String)>,
) -> Result<(), ApiError> {
    let (now, error) = match wrong {
        Some((typed, reason)) => {
            let reason = Message::new("editor.debugger.wrong_value").with("reason", reason);
            (typed, Some(reason))
        }
        None => (now, None),
    };
    let args = vec![Argument::new(plugin::ELEMENT, node)];
    let dialogs = &parts.host.dialogs;
    dialogs.ask_text(plugin::NEW_VALUE.into(), now, error, args)
}

/// Gives a variable the value of the expression that the person typed. The program works it out.
fn set_a_value(s: &State, args: &[Argument]) {
    let (Some(project), Some((parts, node, value))) = (&s.project, value_of(s, args)) else {
        return;
    };
    let (Some(at), Some(place)) = (parts.looking.at(), value.place) else {
        return;
    };
    let typed = text_of(args, plugin::TEXT).unwrap_or_default().to_owned();
    let messages = project.messages.clone();
    project.runtime.spawn(Box::pin(async move {
        let Some(frame) = at.stop.frames.get(at.frame) else {
            return;
        };
        let set = at
            .session
            .set_value(&at.thread, frame, &place, &typed)
            .await;
        let said = match set {
            Ok(_) => {
                parts.looking.forget();
                let windows = &parts.host.tool_windows;
                windows.refresh(plugin::WINDOW.into(), None)
            }
            Err(reason) => ask_again(&parts, node, String::new(), Some((typed, reason))),
        };
        if let Err(error) = said {
            messages.command_failed(error);
        }
    }));
}

/// The value of a row, an object as JSON, or its name goes to the clipboard.
fn copy(s: &State, args: &[Argument], is_the_name: bool) {
    let (Some(project), Some((parts, _, value))) = (&s.project, value_of(s, args)) else {
        return;
    };
    let messages = project.messages.clone();
    project.runtime.spawn(Box::pin(async move {
        let text = match (is_the_name, &value.value.object, parts.looking.at()) {
            (true, ..) => value.name,
            (false, Some(object), Some(at)) => {
                let json = at.session.json_of(&at.thread, object).await;
                json.unwrap_or_else(|| variables::shown(&value.value))
            }
            (false, ..) => value.value.text,
        };
        if let Err(error) = parts.host.clipboard.write_text(text).await {
            messages.command_failed(error);
        }
    }));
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
pub(super) fn stop(s: &State) -> Result<(), ApiError> {
    let Some(project) = &s.project else {
        return Ok(());
    };
    let runs = project.debugger.runs.all();
    let looked_at = s.editor.parts.debugger.standing.as_ref();
    let looked_at = looked_at.and_then(|standing| runs.iter().find(|run| run.id == standing.run));
    let run = looked_at.or(runs.last());
    if let Some(run) = run.filter(|run| run.is_attached) {
        project.debugger.runs.end(run.id);
        s.bell.ring();
        return Ok(());
    }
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
        error_condition: choice(settings, plugin::ERROR_CONDITION),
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
    follow_the_watches(s);
    let of_the_program = follow(s, tx) | quick::poll(s) | inline::poll(s) | console::poll(s);
    let changed = of_the_program | list::poll(s, tx) | complete::poll(s);
    evaluate::poll(s, tx);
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

/// The tree works out the watches that the person has now.
fn follow_the_watches(s: &mut State) {
    let Some(project) = &s.project else {
        return;
    };
    let parts = &project.debugger;
    let breakpoints = parts.breakpoints.lock();
    let watches = &breakpoints.watches;
    let own = &mut s.editor.parts.debugger;
    let is_sorted = is_on(&project.settings, plugin::SORTS);
    let was = std::mem::replace(&mut own.watched, watches.version());
    if was == watches.version() && !parts.looking.sort(is_sorted) {
        return;
    }
    let all = watches.all().iter();
    let all = all.map(|watch| (watch.id, watch.expression.clone()));
    parts.looking.watch(all.collect(), watches.is_paused());
    if own.stands() {
        // A window that was never shown has nothing to read again.
        let _ = parts.host.tool_windows.refresh(plugin::WINDOW.into(), None);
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
    let hides_the_window = runs.is_empty() && is_on(&project.settings, plugin::HIDES_THE_WINDOW);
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
    let mut shows_the_window = false;
    if is_news {
        changed = true;
        let mut set = BTreeMap::new();
        let mut threads = Vec::new();
        for run in &runs {
            for (id, place) in run.session.set() {
                let known = set.entry(id).or_insert(place);
                if *known == Set::Nowhere {
                    *known = place;
                }
            }
            threads.extend(run.session.threads().into_iter().map(|it| (run.id, it)));
        }
        let stops = threads.iter();
        let stops = stops.filter_map(|(run, thread)| {
            let stop = thread.stop.clone()?;
            Some((*run, thread.key.clone(), stop))
        });
        let stops: Vec<(u64, ThreadKey, Stop)> = stops.collect();
        own.threads = threads;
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
            shows_the_window |= !matches!(stop.why, Why::Asked);
            let frame = first_own(&project, &stop);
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
    if changed {
        show_the_variables(s);
    }
    if hides_the_window {
        moving::press(s, moving::Press::Hide(plugin::WINDOW.into()), tx);
    }
    if shows_the_window && is_on(&project.settings, plugin::SHOWS_THE_WINDOW) {
        // A step does not bring back a window that the person has hidden.
        let shown = parts.host.tool_windows.show(plugin::WINDOW.into(), false);
        if let Err(error) = shown {
            project.messages.command_failed(error);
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

/// What the list of the calls hangs under.
fn step_key(id: u64) -> String {
    format!("editor-execution-step-{id}")
}

/// The line of a text where the program stands, behind the text: the innermost frame stronger than one that waits for a
/// call.
pub(crate) fn point(
    s: &State,
    tab: &Tab,
    rows: &Rows,
    look: &Look,
    line: f32,
    left: f32,
) -> Option<El> {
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
            .child(el().key(step_key(tab.id)).absolute(left, 0.).w(1.).h(line))
            .a11y_hidden(),
    )
}

//! One thread of a debugged program: the main one of a process of Node.js, or a worker (R7, docs/decisions/0203). It is a
//! machine without a connection and without a disk: it takes the messages of the inspector and gives the ones to send,
//! so every way of it is a test.
//!
//! How a breakpoint gets into a file that is not loaded yet. The person marks a line of `src/a.ts`; which script it goes
//! into, and at which line, only the map of the script says, and it is known when the script is there. So the program
//! stops for a moment at the first line of every file of the project ([`Isolate::entry`]), reads the map, sets the
//! breakpoints of the file and goes on. The inspector has a stop of its own for this
//! (`beforeScriptWithSourceMapExecution`), but in Node.js it does not work for CommonJS, which is what Nest makes. Only
//! files that may need it are stopped at; without breakpoints there are none.
//!
//! How a step does not go into the code of others (RN-56). The inspector passes over the scripts of the patterns
//! ([`LIBRARIES`]), and stops in the function that the person gave to a library. The code of Node.js itself it does not
//! pass over, whatever the pattern, so [`Isolate::steps_on`] does. Steps out of it, one call after another, are no way:
//! at some calls the inspector loses the step and the program runs away. So the program is let go with a breakpoint at
//! every place of the function of the person where it may come back ([`Landing`]).

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::{Path, PathBuf},
    sync::Arc,
};

use serde_json::{Value, json};

use super::{
    breakpoints::Breakpoint,
    console::{self, Console, Message},
    places::{self, LIBRARIES, is_of_a_library, path_of},
    source_map::{MapPlace, SourceMap, Spot, place_of},
    values::{Remote, text_of},
};

/// The disk, for the maps. A test has one of its own.
pub trait Files: Send + Sync {
    /// The bytes of a file; `None`: there is none, or it cannot be read.
    fn read(&self, path: &Path) -> Option<Vec<u8>>;
    fn is_there(&self, path: &Path) -> bool;
}

/// Which errors stop the program.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Errors {
    #[default]
    None,
    /// The ones that nobody catches.
    Uncaught,
    All,
}

/// What a thread is started with, and what changes for it later.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    /// The root of the project.
    pub root: PathBuf,
    pub breakpoints: Vec<Breakpoint>,
    /// All of them are off for now.
    pub is_muted: bool,
    pub errors: Errors,
    /// The names of the errors that stop it; empty: every one.
    pub error_names: Vec<String>,
    /// An error stops it only while this expression is true where it was thrown (RN-42); empty: always.
    pub error_condition: String,
    /// Regular expressions of the scripts that a step does not go into, besides [`LIBRARIES`].
    pub skipped: Vec<String>,
}

/// How a thread is when the debugger comes to it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Start {
    /// The program runs already, with the files that it has loaded (R12).
    pub is_attached: bool,
    /// The stop at its first line is one like others: it waits there for the person (`--inspect-brk`).
    pub stays: bool,
    /// Where the root of the project is for the program, when it sees other files, as in a container.
    pub root: Option<PathBuf>,
}

/// How the person goes on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Go {
    Resume,
    Over,
    Into,
    Out,
    /// Stops at the next statement.
    Pause,
    /// To a line of a file.
    To(PathBuf, Spot),
    /// The same past every breakpoint on the way (RN-54).
    OnlyTo(PathBuf, Spot),
    /// Into one of the calls of the statement (RN-55): the name that is called and the end of the call, in a file.
    IntoCall(PathBuf, Spot, Spot),
    /// Into the code of a library and of Node.js too.
    ForceInto,
    /// Past every breakpoint in what the line calls.
    ForceOver,
}

/// Why the program stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// At these breakpoints.
    Breakpoints(Vec<u64>),
    /// After a step, a pause, or at the line that the person ran to.
    Asked,
    /// `debugger;` in the code.
    Statement,
    /// An error, as its text says.
    Error(String),
    Other(String),
}

/// The program stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
    /// The values of an older stop are gone.
    pub number: u64,
    pub why: Why,
    /// The innermost first; never empty.
    pub frames: Vec<Frame>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    /// The id for the inspector; `None`: a frame that waited for what came later (`await`), it has no values any more.
    pub id: Option<String>,
    /// The name of the function; empty for the code of a file itself.
    pub function: String,
    pub place: Place,
    /// Of a library or of Node.js.
    pub is_library: bool,
    pub scopes: Vec<Scope>,
    pub this: Option<Remote>,
    /// What the function gives back, when the program stands at its end.
    pub returned: Option<Remote>,
}

/// Where a frame is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    File(PathBuf, Spot),
    /// A script without a file, by its name: `node:events`.
    Script(String, Spot),
}

/// The variables of a part of a frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Scope {
    /// `local`, `closure`, `block`, `module`, `global`… as the inspector says it.
    pub kind: String,
    pub name: Option<String>,
    pub object: Remote,
}

/// Whether a breakpoint is in the program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Set {
    /// At this place of the file: a line without a code gives the next one that has it.
    At(Spot),
    /// Its file is loaded, but there is no place for it.
    Nowhere,
}

/// What a message changed.
#[derive(Debug, PartialEq)]
pub enum News {
    /// The program has stopped, or goes on: [`Isolate::stop`].
    State,
    /// Where the breakpoints are: [`Isolate::set`].
    Breakpoints,
    /// `console.…` of the program, or an error that nobody caught.
    Console(Message),
    /// A thread of the program: the id of its session and its name.
    Worker(String, String),
    /// A message of a thread.
    OfWorker(String, String),
    WorkerEnded(String),
    /// The program has ended and waits for the debugger to leave.
    Ended,
}

/// The answer to a question: the result, or what the inspector says is wrong.
pub type Answer = Result<Value, String>;

struct Script {
    url: String,
    path: Option<PathBuf>,
    /// Where its map is, as the script says.
    map_url: String,
    /// `None`: not looked for yet.
    map: Option<Option<Arc<SourceMap>>>,
}

/// What an answer is for.
enum Asked {
    Nothing,
    /// The debugger is on.
    Enabled,
    /// The breakpoint of the person in a script.
    Breakpoint {
        of: u64,
        script: String,
    },
    /// The stop at the first lines of the files of the pattern.
    Entry(String),
    /// The line that the person runs to, in a script.
    Target(String),
    /// Whether an error stops the program: the condition for the ones that do.
    Error,
    /// The places of the call that the person chose to step into.
    Call,
    /// The places where a step may come back to the code of the person.
    Places(Back),
    /// The breakpoint at one of them.
    Landing,
    /// Whether the condition of the breakpoints at the first line of a file is true.
    Condition(Vec<u64>),
    Reply(async_channel::Sender<Answer>),
}

/// The function that a step comes back to.
struct Back {
    /// The number of the frames there.
    depth: usize,
    /// The place of the call that the program is in.
    call: Value,
    /// The calls in it are places too: a step into the code goes into the next one of the line.
    with_calls: bool,
    /// What the program does once the breakpoints are there.
    then: &'static str,
}

/// So many places of a function a step comes back to at most.
const MOST_PLACES: usize = 1_000;

/// A breakpoint of the person that the inspector has.
struct There {
    of: u64,
    /// What it was made of: another breakpoint with the same number is made anew.
    made_of: Breakpoint,
    script: String,
    /// The id for the inspector and the place in the script, once it has answered.
    known: Option<(String, Spot)>,
}

/// A step that is not at its end yet: a stop at the first line of a file breaks it off, or it is in the code of others.
struct Step {
    go: Go,
    /// The breakpoints in what it passes over do not count.
    is_forced: bool,
    /// Where it began.
    from: Standing,
    /// How many steps it made in the code of Node.js.
    in_node: u32,
}

/// The call of a statement that a step goes into (RN-55). The inspector goes into the first call it comes to, and the
/// arguments of a call have calls of their own: out of each other one the step goes, and into the next one. So it never
/// leaves the statement, also when the call is not made.
struct Chosen {
    /// How deep the program stands at the statement, and the lines of the script that it may be at.
    depth: usize,
    lines: (u32, u32),
    /// Where the call is, as the inspector says it.
    call: Value,
    turns: u32,
}

/// So many other calls a step goes into and out of at most.
const MOST_TURNS: u32 = 60;

/// Where a step comes back to the code of the person from the one of others: breakpoints at the places of a function.
struct Landing {
    /// The number of the frames there: another call of the same function is not the one.
    depth: usize,
    ids: Vec<String>,
}

/// The number of the frames and the function of the innermost one.
#[derive(Clone)]
struct Standing {
    depth: usize,
    function: Value,
    /// Where the program is in it.
    script: String,
    at: Spot,
}

pub struct Isolate {
    wanted: Wanted,
    next: u64,
    asked: HashMap<u64, Asked>,
    outgoing: Vec<String>,
    scripts: BTreeMap<String, Script>,
    there: Vec<There>,
    /// The pattern of the files that the program stops at the first line of, and the id of these stops for the inspector.
    entry: Option<(Option<String>, String)>,
    /// All the ids that they had: one of them may be on its way when the pattern changes.
    entries: Vec<String>,
    /// The line that the person runs to, until the program stands anywhere.
    target: Option<Target>,
    step: Option<Step>,
    chosen: Option<Chosen>,
    /// The inspector passes over nobody's code until the program stands.
    is_open: bool,
    landing: Option<Landing>,
    /// How many times a step went on by itself.
    skipped: u32,
    /// The person asked to stop at the next statement.
    is_pausing: bool,
    /// The stop at the first line of a file, while its breakpoints are being set.
    at_entry: Option<AtEntry>,
    /// The stop at an error, while its condition is worked out.
    at_error: Option<Value>,
    stop: Option<Stop>,
    standing: Option<Standing>,
    stops: u64,
    start: Start,
    console: Console,
}

struct Target {
    file: PathBuf,
    at: Spot,
    /// The breakpoints on the way do not count.
    is_only: bool,
    /// Its breakpoints: the id for the inspector, the script and the place in it.
    set: Vec<(String, String, Spot)>,
}

struct AtEntry {
    params: Value,
    script: String,
    /// So many breakpoints have no answer yet.
    waiting: usize,
}

/// A step does not go on by itself for ever.
const MOST_SKIPPED: u32 = 400;
/// So many steps into the code of Node.js look for a function of the person in it: `emit` calls its listeners after some
/// tens of them.
const MOST_IN_NODE: u32 = 120;
/// How many calls back over `await` the stack goes.
const ASYNC_DEPTH: u32 = 32;

impl Isolate {
    /// The machine of a thread that waits for the debugger, with the first messages to send.
    pub fn new(wanted: Wanted, is_a_worker: bool, start: Start) -> Self {
        let mut isolate = Self {
            wanted,
            next: 0,
            asked: HashMap::new(),
            outgoing: Vec::new(),
            scripts: BTreeMap::new(),
            there: Vec::new(),
            entry: None,
            entries: Vec::new(),
            target: None,
            step: None,
            chosen: None,
            is_open: false,
            landing: None,
            skipped: 0,
            is_pausing: false,
            at_entry: None,
            at_error: None,
            stop: None,
            standing: None,
            stops: 0,
            start,
            console: Console::default(),
        };
        isolate.tell("Runtime.enable", json!({}));
        // The answer comes after all the files that the program has loaded.
        isolate.send("Debugger.enable", json!({}), Asked::Enabled);
        let depth = json!({"maxDepth": ASYNC_DEPTH});
        isolate.tell("Debugger.setAsyncCallStackDepth", depth);
        isolate.tell_the_skipped();
        isolate.tell_the_errors();
        isolate.set_entry();
        // The process speaks for its workers: one that waits for the debugger to leave would never end.
        if !is_a_worker {
            isolate.tell("NodeWorker.enable", json!({"waitForDebuggerOnStart": true}));
            let told = json!({"enabled": true});
            isolate.tell("NodeRuntime.notifyWhenWaitingForDisconnect", told);
        }
        isolate.tell("Runtime.runIfWaitingForDebugger", json!({}));
        isolate
    }

    /// The messages to send, in their order.
    pub fn outgoing(&mut self) -> Vec<String> {
        std::mem::take(&mut self.outgoing)
    }

    /// Where the program stands; `None`: it runs.
    pub fn stop(&self) -> Option<&Stop> {
        self.stop.as_ref()
    }

    /// The breakpoints that are in the program, by their numbers. One in several scripts is at the first of its places.
    pub fn set(&self) -> BTreeMap<u64, Set> {
        let mut set = BTreeMap::new();
        for there in &self.there {
            let place = there.known.as_ref().and_then(|(_, at)| {
                let script = self.scripts.get(&there.script)?;
                Some(match script.original(*at) {
                    Some((_, at)) => at,
                    None => *at,
                })
            });
            let Some(place) = place else {
                continue;
            };
            set.entry(there.of).or_insert(Set::At(place));
        }
        for script in self.scripts.values() {
            let of_the_script = self.wanted.breakpoints.iter();
            for breakpoint in of_the_script.filter(|it| self.is_on(it) && script.has(&it.file)) {
                if script.place_for(&breakpoint.file, breakpoint.at).is_none() {
                    set.entry(breakpoint.id).or_insert(Set::Nowhere);
                }
            }
        }
        set
    }

    // What the person does.

    /// Goes on. What does not fit the state — a step while the program runs — is nothing.
    pub fn go(&mut self, go: Go) {
        if go == Go::Pause {
            if self.stop.is_none() {
                self.is_pausing = true;
                self.tell("Debugger.pause", json!({}));
            }
            return;
        }
        // Until the program says that it goes on, a second press does nothing.
        let Some(from) = self.standing.take() else {
            return;
        };
        self.skipped = 0;
        let is_forced = go == Go::ForceOver;
        let step = match go {
            Go::Over | Go::ForceOver => Some(Go::Over),
            Go::Into | Go::Out => Some(go.clone()),
            _ => None,
        };
        self.step = step.map(|go| Step {
            go,
            is_forced,
            from: from.clone(),
            in_node: 0,
        });
        let method = go.method();
        match go {
            Go::To(file, at) => self.run_to(file, at, false),
            Go::OnlyTo(file, at) => self.run_to(file, at, true),
            Go::IntoCall(file, at, end) => {
                self.choose(&from, &file, at, end);
                return;
            }
            Go::ForceInto => {
                self.is_open = true;
                self.tell_the_skipped();
            }
            _ => {}
        }
        self.tell(method, json!({}));
    }

    /// The person has other breakpoints, or other errors stop the program.
    pub fn want(&mut self, wanted: Wanted) {
        if self.wanted.errors != wanted.errors {
            self.wanted.errors = wanted.errors;
            self.tell_the_errors();
        }
        if self.wanted.skipped != wanted.skipped {
            self.wanted.skipped = wanted.skipped.clone();
            self.tell_the_skipped();
        }
        self.wanted = wanted;
        // The ones that are not wanted any more, or are others now.
        let (stay, gone): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.there)
                .into_iter()
                .partition(|there| {
                    let same = self.wanted.breakpoints.iter();
                    let mut same = same.filter(|it| self.is_on(it));
                    same.any(|it| *it == there.made_of)
                });
        self.there = stay;
        for (id, _) in gone.into_iter().filter_map(|there| there.known) {
            self.forget(&id);
        }
        self.set_entry();
        let scripts: Vec<String> = self.scripts.keys().cloned().collect();
        for script in scripts {
            self.set_in(&script);
        }
    }

    /// Asks the inspector; the answer comes once, or the channel closes with the connection.
    pub fn ask(&mut self, method: &str, params: Value) -> async_channel::Receiver<Answer> {
        let (reply, answer) = async_channel::bounded(1);
        self.send(method, params, Asked::Reply(reply));
        answer
    }

    /// Sends a message of the debugger to a thread of the program.
    pub fn to_worker(&mut self, session: &str, message: &str) {
        let params = json!({"sessionId": session, "message": message});
        self.tell("NodeWorker.sendMessageToWorker", params);
    }

    // The messages.

    fn send(&mut self, method: &str, params: Value, asked: Asked) {
        self.next += 1;
        let message = json!({"id": self.next, "method": method, "params": params});
        self.asked.insert(self.next, asked);
        self.outgoing.push(message.to_string());
    }

    fn tell(&mut self, method: &str, params: Value) {
        self.send(method, params, Asked::Nothing);
    }

    fn tell_the_skipped(&mut self) {
        let own = self.wanted.skipped.iter().map(String::as_str);
        let all = LIBRARIES.into_iter().chain(own);
        let patterns: Vec<&str> = all.filter(|_| !self.is_open).collect();
        let params = json!({"patterns": patterns});
        self.tell("Debugger.setBlackboxPatterns", params);
    }

    fn tell_the_errors(&mut self) {
        let state = match self.wanted.errors {
            Errors::None => "none",
            Errors::Uncaught => "uncaught",
            Errors::All => "all",
        };
        let params = json!({"state": state});
        self.tell("Debugger.setPauseOnExceptions", params);
    }

    fn forget(&mut self, id: &str) {
        self.tell("Debugger.removeBreakpoint", json!({"breakpointId": id}));
    }

    fn is_on(&self, breakpoint: &Breakpoint) -> bool {
        breakpoint.is_on && !self.wanted.is_muted
    }

    /// Takes a message of the inspector.
    pub fn receive(&mut self, message: &str, files: &dyn Files) -> Vec<News> {
        let message = serde_json::from_str::<Value>(message).ok();
        let Some(mut message) = message.filter(Value::is_object) else {
            return Vec::new();
        };
        if let Some(id) = message.get("id").and_then(Value::as_u64) {
            let Some(asked) = self.asked.remove(&id) else {
                return Vec::new();
            };
            let answer = match message.get("error") {
                Some(error) => Err(text_of(error, "message").unwrap_or_default().to_owned()),
                None => Ok(message["result"].take()),
            };
            if let Asked::Enabled = asked {
                self.look_at_what_is_loaded(files);
                return Vec::new();
            }
            return self.answered(asked, answer);
        }
        let params = message["params"].take();
        let text = |name: &str| text_of(&params, name).unwrap_or_default().to_owned();
        match text_of(&message, "method").unwrap_or_default() {
            "Debugger.scriptParsed" => {
                self.parsed(&params);
                Vec::new()
            }
            "Debugger.paused" => self.paused(params, files),
            "Debugger.resumed" => {
                // The stops that the person did not see have no end either.
                self.at_entry = None;
                self.at_error = None;
                let was = self.stop.take();
                was.map(|_| News::State).into_iter().collect()
            }
            "Runtime.consoleAPICalled" => {
                let what = self.console.read(&params);
                let place = self.own_place(&params["stackTrace"]);
                let message = what.map(|what| Message { what, place });
                message.map(News::Console).into_iter().collect()
            }
            "Runtime.exceptionThrown" => vec![News::Console(Message {
                what: console::thrown(&params),
                place: self.own_place(&params["exceptionDetails"]["stackTrace"]),
            })],
            "NodeWorker.attachedToWorker" => {
                let title = params.pointer("/workerInfo/title").and_then(Value::as_str);
                let title = title.unwrap_or_default().to_owned();
                vec![News::Worker(text("sessionId"), title)]
            }
            "NodeWorker.receivedMessageFromWorker" => {
                vec![News::OfWorker(text("sessionId"), text("message"))]
            }
            "NodeWorker.detachedFromWorker" => vec![News::WorkerEnded(text("sessionId"))],
            "NodeRuntime.waitingForDisconnect" => vec![News::Ended],
            _ => Vec::new(),
        }
    }

    fn answered(&mut self, asked: Asked, answer: Answer) -> Vec<News> {
        match asked {
            Asked::Nothing | Asked::Enabled => Vec::new(),
            Asked::Reply(reply) => {
                let _ = reply.try_send(answer);
                Vec::new()
            }
            Asked::Entry(pattern) => {
                let id = answer.ok();
                let id = id.and_then(|it| text_of(&it, "breakpointId").map(str::to_owned));
                if let Some(id) = id {
                    self.entries.push(id.clone());
                    match &mut self.entry {
                        Some((of, now)) if *now == pattern => *of = Some(id),
                        // Another pattern came before the answer.
                        _ => self.forget(&id),
                    }
                }
                Vec::new()
            }
            Asked::Target(script) => {
                let set = answer.ok().and_then(|answer| {
                    let id = text_of(&answer, "breakpointId")?.to_owned();
                    let at = answer.get("actualLocation").and_then(spot_of);
                    Some((id, at.unwrap_or_default()))
                });
                match (&mut self.target, set) {
                    (Some(target), Some((id, at))) => target.set.push((id, script.clone(), at)),
                    // The program stopped somewhere else before the answer.
                    (None, Some((id, _))) => self.forget(&id),
                    (_, None) => {}
                }
                self.is_set_at_entry(&script)
            }
            Asked::Error => {
                let value = answer.ok();
                let value = value
                    .as_ref()
                    .and_then(|value| value.pointer("/result/value"));
                let is_true = value.and_then(Value::as_bool) == Some(true);
                let Some(params) = self.at_error.take() else {
                    return Vec::new();
                };
                if is_true {
                    let error = Remote::of(&params["data"]);
                    return self.stands(&params, Why::Error(error.text));
                }
                self.goes_past_an_error();
                Vec::new()
            }
            Asked::Places(back) => {
                self.land(back, answer);
                Vec::new()
            }
            Asked::Call => {
                let places = answer.ok().map(|mut answer| answer["locations"].take());
                let places = places.as_ref().and_then(Value::as_array);
                let mut places = places.into_iter().flatten();
                let call = places.find(|place| text_of(place, "type") == Some("call"));
                match (&mut self.chosen, call) {
                    (Some(chosen), Some(call)) => {
                        chosen.call = call.clone();
                        // As the place of a frame is written, without what kind of a place it is.
                        if let Some(call) = chosen.call.as_object_mut() {
                            call.remove("type");
                        }
                    }
                    _ => self.chosen = None,
                }
                self.tell("Debugger.stepInto", json!({}));
                Vec::new()
            }
            Asked::Landing => {
                let id = answer.ok();
                let id = id.and_then(|it| text_of(&it, "breakpointId").map(str::to_owned));
                match (&mut self.landing, id) {
                    (Some(landing), Some(id)) => landing.ids.push(id),
                    // The program stopped somewhere else before the answer.
                    (None, Some(id)) => self.forget(&id),
                    (_, None) => {}
                }
                Vec::new()
            }
            Asked::Breakpoint { of, script } => {
                let known = answer.ok().and_then(|answer| {
                    let id = text_of(&answer, "breakpointId")?.to_owned();
                    Some((id, spot_of(answer.get("actualLocation")?)?))
                });
                let mut there = self.there.iter();
                let there = there.position(|it| it.of == of && it.script == script);
                match (there, known) {
                    (Some(there), Some(known)) => self.there[there].known = Some(known),
                    (Some(there), None) => drop(self.there.remove(there)),
                    // It was taken away before the answer.
                    (None, Some((id, _))) => self.forget(&id),
                    (None, None) => {}
                }
                let mut news = vec![News::Breakpoints];
                news.extend(self.is_set_at_entry(&script));
                news
            }
            Asked::Condition(of) => {
                let value = answer.ok();
                let value = value
                    .as_ref()
                    .and_then(|value| value.pointer("/result/value"));
                match (self.at_entry.take(), value) {
                    (Some(at_entry), Some(Value::Bool(true))) => {
                        self.stands(&at_entry.params, Why::Breakpoints(of))
                    }
                    (Some(at_entry), _) => {
                        self.goes_on(&at_entry.params);
                        Vec::new()
                    }
                    (None, _) => Vec::new(),
                }
            }
        }
    }

    /// One of the breakpoints of a script has its answer. The program that stands at the first line of the script for them
    /// is looked at after the last one.
    fn is_set_at_entry(&mut self, script: &str) -> Vec<News> {
        let Some(at_entry) = self.at_entry.as_mut().filter(|it| it.script == script) else {
            return Vec::new();
        };
        at_entry.waiting = at_entry.waiting.saturating_sub(1);
        match at_entry.waiting {
            0 => self.entered(),
            _ => Vec::new(),
        }
    }

    fn parsed(&mut self, params: &Value) {
        let Some(id) = text_of(params, "scriptId") else {
            return;
        };
        let url = text_of(params, "url").unwrap_or_default().to_owned();
        let script = Script {
            path: path_of(&url).map(|path| self.here(path)),
            url,
            map_url: text_of(params, "sourceMapURL")
                .unwrap_or_default()
                .to_owned(),
            map: None,
        };
        self.scripts.insert(id.to_owned(), script);
    }

    /// The file of this computer that the program sees at a path.
    fn here(&self, path: PathBuf) -> PathBuf {
        let root = self.start.root.as_ref();
        match root.and_then(|root| path.strip_prefix(root).ok()) {
            Some(rest) => self.wanted.root.join(rest),
            None => path,
        }
    }

    /// The path at which the program sees a file of this computer.
    fn there(&self, path: &Path) -> PathBuf {
        let rest = path.strip_prefix(&self.wanted.root).ok();
        match self.start.root.as_ref().zip(rest) {
            Some((root, rest)) => root.join(rest),
            None => path.to_owned(),
        }
    }

    /// A program that runs already has loaded its files: the ones of the project get their breakpoints at once.
    fn look_at_what_is_loaded(&mut self, files: &dyn Files) {
        if !self.start.is_attached {
            return;
        }
        let root = &self.wanted.root;
        let own = self.scripts.iter().filter(|(_, script)| {
            let path = script.path.as_deref();
            path.is_some_and(|path| path.starts_with(root) && !is_of_a_library(path))
        });
        let own: Vec<String> = own.map(|(id, _)| id.clone()).collect();
        for id in own {
            self.read_map(&id, files);
            self.set_in(&id);
        }
    }

    // The breakpoints.

    /// The files that a stop at the first line is for: the ones with the breakpoints, and every file of the project while
    /// one of them may be made of something else than its own text.
    fn entry_pattern(&self) -> Option<String> {
        let on = self.wanted.breakpoints.iter().filter(|it| self.is_on(it));
        let mut files: BTreeSet<&Path> = on.map(|it| it.file.as_path()).collect();
        if let Some(target) = &self.target {
            files.insert(&target.file);
        }
        if files.is_empty() {
            return None;
        }
        let is_plain = |file: &&Path| {
            let extension = file.extension().and_then(|extension| extension.to_str());
            matches!(extension, Some("js" | "cjs" | "mjs"))
        };
        Some(match files.iter().all(is_plain) {
            true => {
                let files: Vec<PathBuf> = files.into_iter().map(|it| self.there(it)).collect();
                places::pattern_of(files.iter().map(PathBuf::as_path))
            }
            false => {
                // A library that the person marked is not among the files of the project.
                let libraries = files.into_iter().filter(|file| is_of_a_library(file));
                let libraries: Vec<PathBuf> = libraries.map(|file| self.there(file)).collect();
                let root = self.start.root.as_ref().unwrap_or(&self.wanted.root);
                let project = places::pattern_of_the_project(root);
                match libraries.is_empty() {
                    true => project,
                    false => format!(
                        "{project}|{}",
                        places::pattern_of(libraries.iter().map(PathBuf::as_path))
                    ),
                }
            }
        })
    }

    fn set_entry(&mut self) {
        let pattern = self.entry_pattern();
        if self.entry.as_ref().map(|(_, pattern)| pattern) == pattern.as_ref() {
            return;
        }
        if let Some((Some(id), _)) = self.entry.take() {
            self.forget(&id);
        }
        if let Some(pattern) = pattern {
            let params = json!({"lineNumber": 0, "columnNumber": 0, "urlRegex": pattern});
            self.entry = Some((None, pattern.clone()));
            self.send("Debugger.setBreakpointByUrl", params, Asked::Entry(pattern));
        }
    }

    /// Sets the breakpoints of a script that are not there yet; how many.
    fn set_in(&mut self, id: &str) -> usize {
        let Some(script) = self.scripts.get(id) else {
            return 0;
        };
        let mut set = Vec::new();
        for breakpoint in &self.wanted.breakpoints {
            let is_there = self.there.iter();
            let mut is_there = is_there.filter(|it| it.script == id);
            if !self.is_on(breakpoint) || is_there.any(|it| it.of == breakpoint.id) {
                continue;
            }
            if let Some(at) = script.place_for(&breakpoint.file, breakpoint.at) {
                set.push((breakpoint.clone(), at));
            }
        }
        let count = set.len();
        for (breakpoint, at) in set {
            let mut params = json!({"location": location(id, at)});
            if let Some(condition) = breakpoint.expression() {
                params["condition"] = condition.into();
            }
            let asked = Asked::Breakpoint {
                of: breakpoint.id,
                script: id.to_owned(),
            };
            self.there.push(There {
                of: breakpoint.id,
                made_of: breakpoint,
                script: id.to_owned(),
                known: None,
            });
            self.send("Debugger.setBreakpoint", params, asked);
        }
        count
    }

    fn run_to(&mut self, file: PathBuf, at: Spot, is_only: bool) {
        self.target = Some(Target {
            file,
            at,
            is_only,
            set: Vec::new(),
        });
        self.set_entry();
        let scripts: Vec<String> = self.scripts.keys().cloned().collect();
        for script in scripts {
            self.set_target_in(&script);
        }
    }

    /// Whether the script has the line.
    fn set_target_in(&mut self, id: &str) -> bool {
        // A file that is loaded once more has it anew; the same script has it already.
        let is_there = |target: &Target| target.set.iter().any(|(_, script, _)| script == id);
        if self.target.as_ref().is_some_and(is_there) {
            return false;
        }
        let place = self.target.as_ref().and_then(|target| {
            let script = self.scripts.get(id)?;
            script.place_for(&target.file, target.at)
        });
        if let Some(at) = place {
            let params = json!({"location": location(id, at)});
            self.send(
                "Debugger.setBreakpoint",
                params,
                Asked::Target(id.to_owned()),
            );
        }
        place.is_some()
    }

    /// Reads the map of a script, once.
    fn read_map(&mut self, id: &str, files: &dyn Files) {
        let root = self.wanted.root.clone();
        let there = self.start.root.clone();
        let Some(script) = self.scripts.get_mut(id) else {
            return;
        };
        if script.map.is_some() {
            return;
        }
        let read = || {
            let path = script.path.as_deref()?;
            let place = place_of(&script.map_url, path)?;
            let folder = |path: &Path| path.parent().map(Path::to_owned);
            let (json, folder) = match place {
                MapPlace::File(map) => (files.read(&map)?, folder(&map)?),
                MapPlace::Here(json) => (json, folder(path)?),
            };
            SourceMap::read(&json, &folder, &root)
        };
        script.map = Some(read().map(|mut map| {
            // The compiler ran in the container and wrote the paths of there.
            if let Some(there) = &there {
                map.relocate(|source| Some(root.join(source.strip_prefix(there).ok()?)));
            }
            // What was built elsewhere leads to files that are not here: then the script itself is shown.
            map.retain(|source| files.is_there(source));
            Arc::new(map)
        }));
    }

    // The stops.

    fn paused(&mut self, params: Value, files: &dyn Files) -> Vec<News> {
        let frames = params["callFrames"].as_array();
        let ids: Vec<String> = frames
            .into_iter()
            .flatten()
            .filter_map(|frame| text_of(frame.get("location")?, "scriptId"))
            .map(str::to_owned)
            .collect();
        for id in &ids {
            self.read_map(id, files);
        }
        let Some(script) = ids.first().cloned() else {
            self.tell("Debugger.resume", json!({}));
            return Vec::new();
        };
        let hits: Vec<&str> = params["hitBreakpoints"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let is_of_an_entry = |hit: &&str| self.entries.iter().any(|entry| entry == hit);
        let reason = text_of(&params, "reason").unwrap_or_default();
        let is_start = reason == "Break on start" && !self.start.stays;
        let is_entry = is_start || !hits.is_empty() && hits.iter().all(is_of_an_entry);
        let waiting = match is_entry {
            true => usize::from(self.set_target_in(&script)) + self.set_in(&script),
            false => 0,
        };
        if is_entry && !self.has_come(&params) {
            self.at_entry = Some(AtEntry {
                params,
                script,
                waiting,
            });
            return match waiting {
                0 => self.entered(),
                _ => Vec::new(),
            };
        }
        let hit = |id: &str| hits.contains(&id);
        let landing = self.landing.as_ref();
        let landing = landing.filter(|landing| landing.ids.iter().any(|id| hit(id)));
        // Another call of the function, inside of what the step passes over.
        let is_too_deep = landing.is_some_and(|landing| ids.len() > landing.depth);
        let is_landing = landing.is_some();
        let own: Vec<u64> = self
            .there
            .iter()
            .filter(|there| there.known.as_ref().is_some_and(|(id, _)| hit(id)))
            .map(|there| there.of)
            .collect();
        let target = self.target.as_ref();
        let is_target = target.is_some_and(|target| target.set.iter().any(|(id, ..)| hit(id)));
        let is_only = target.is_some_and(|target| target.is_only);
        let is_a_statement = reason == "other" && hits.is_empty() && !self.is_pausing;
        // A step that comes to `debugger;` has two reasons at once.
        let reasons = params.pointer("/data/reasons").and_then(Value::as_array);
        let mut reasons = reasons.into_iter().flatten();
        let is_at_a_statement = is_a_statement
            || reason == "ambiguous" && reasons.any(|one| text_of(one, "reason") == Some("other"));
        let is_passed = self.step.as_ref().is_some_and(|step| {
            let stops = !own.is_empty() || is_at_a_statement;
            step.is_forced && step.from.is_under(&params) && stops
        });
        if is_passed && !is_target {
            match is_landing {
                true => self.tell("Debugger.resume", json!({})),
                false => self.goes_on(&params),
            }
            return Vec::new();
        }
        let why = match reason {
            _ if is_only && !is_target && !own.is_empty() => {
                self.tell("Debugger.resume", json!({}));
                return Vec::new();
            }
            _ if !own.is_empty() && !is_only => Why::Breakpoints(own),
            _ if is_target => Why::Asked,
            _ if is_too_deep => {
                self.tell("Debugger.resume", json!({}));
                return Vec::new();
            }
            _ if is_landing => Why::Asked,
            "exception" | "promiseRejection" => {
                let error = Remote::of(&params["data"]);
                if !self.is_wanted(&error) {
                    self.goes_past_an_error();
                    return Vec::new();
                }
                let condition = self.wanted.error_condition.trim();
                if !condition.is_empty() {
                    let asked = json!({
                        "callFrameId": params.pointer("/callFrames/0/callFrameId"),
                        "expression": format!("!!({condition}\n)"), "silent": true, "returnByValue": true,
                    });
                    self.send("Debugger.evaluateOnCallFrame", asked, Asked::Error);
                    self.at_error = Some(params);
                    return Vec::new();
                }
                Why::Error(error.text)
            }
            // `debugger;` has no reason of its own, nor has a pause.
            "other" if is_a_statement => Why::Statement,
            "other" | "step" | "ambiguous" | "Break on start" => Why::Asked,
            other => Why::Other(other.to_owned()),
        };
        if why == Why::Asked && self.goes_into_the_chosen(&params) {
            return Vec::new();
        }
        if why == Why::Asked && !is_target && !is_landing && self.steps_on(&params, &script) {
            return Vec::new();
        }
        self.stands(&params, why)
    }

    /// Asks where a call of the statement is for the inspector; the step begins with the answer.
    fn choose(&mut self, from: &Standing, file: &Path, at: Spot, end: Spot) {
        let script = self.scripts.get(&from.script);
        let place = script.and_then(|script| script.place_for(file, at));
        let last = script.and_then(|script| script.place_for(file, end));
        let Some(at) = place else {
            // The code has no such place: an ordinary step.
            return self.tell("Debugger.stepInto", json!({}));
        };
        let last = last.map_or(at.line, |last| last.line.max(at.line));
        self.chosen = Some(Chosen {
            depth: from.depth,
            lines: (from.at.line.min(at.line), last),
            call: Value::Null,
            turns: 0,
        });
        let params = json!({
            "start": location(&from.script, at), "end": location(&from.script, Spot::new(last + 1, 0)),
        });
        self.send("Debugger.getPossibleBreakpoints", params, Asked::Call);
    }

    /// Whether the program is on its way into the call that the person chose, and goes on by itself.
    fn goes_into_the_chosen(&mut self, params: &Value) -> bool {
        let Some(chosen) = &mut self.chosen else {
            return false;
        };
        let frames = params["callFrames"].as_array();
        let frames = frames.map(Vec::as_slice).unwrap_or_default();
        let at = |frame: usize| frames.get(frame).map(|frame| &frame["location"]);
        chosen.turns += 1;
        let is_there = frames.len() == chosen.depth + 1 && at(1) == Some(&chosen.call);
        if is_there || frames.len() < chosen.depth || chosen.turns > MOST_TURNS {
            return false;
        }
        let is_in_another = frames.len() > chosen.depth;
        let line = at(0).and_then(spot_of).map_or(0, |at| at.line);
        let (first, last) = chosen.lines;
        // The statement is over: the call was not made, or it cannot be gone into.
        if !is_in_another && !(first..=last).contains(&line) {
            return false;
        }
        let step = match is_in_another {
            true => "Debugger.stepOut",
            false => "Debugger.stepInto",
        };
        self.tell(step, json!({}));
        true
    }

    /// The line that the person ran to is a place like others again.
    fn leave_the_target(&mut self) {
        let Some(target) = self.target.take() else {
            return;
        };
        for (id, ..) in target.set {
            self.forget(&id);
        }
        self.set_entry();
    }

    /// An error that does not stop the program does not end a step either.
    fn goes_past_an_error(&mut self) {
        let step = self.step.as_ref();
        let on = step.map_or("Debugger.resume", |step| step.go.method());
        self.tell(on, json!({}));
    }

    /// Whether an error stops the program: by the name of its class, or the one that its text begins with.
    fn is_wanted(&self, error: &Remote) -> bool {
        let names = &self.wanted.error_names;
        let of_the_text = error.text.split([':', '\n']).next().unwrap_or_default();
        names.is_empty()
            || names.iter().any(|name| {
                let name = name.trim();
                error.class.as_deref() == Some(name) || of_the_text == name
            })
    }

    /// Whether a step into the code came to the first line of a file by itself.
    fn has_come(&self, params: &Value) -> bool {
        let step = self.step.as_ref();
        step.is_some_and(|step| step.go == Go::Into && step.from.is_under(params))
    }

    /// The breakpoints of the file are set while the program stands at its first line: whether one of them is there.
    fn entered(&mut self) -> Vec<News> {
        let Some(at_entry) = &self.at_entry else {
            return Vec::new();
        };
        let here = at_entry
            .params
            .pointer("/callFrames/0/location")
            .and_then(spot_of);
        let is_here = |target: &Target| {
            let mut set = target.set.iter();
            set.any(|(_, script, at)| *script == at_entry.script && Some(*at) == here)
        };
        let is_the_target = self.target.as_ref().is_some_and(is_here);
        let is_only = self.target.as_ref().is_some_and(|target| target.is_only);
        let mut always = Vec::new();
        let mut maybe = Vec::new();
        let there = self.there.iter().filter(|_| !is_only);
        for there in there.filter(|it| it.script == at_entry.script) {
            if there.known.as_ref().map(|(_, at)| *at) != here {
                continue;
            }
            match there.made_of.expression() {
                None => always.push(there.of),
                Some(expression) => maybe.push((there.of, expression)),
            }
        }
        if is_the_target || !always.is_empty() {
            let Some(at_entry) = self.at_entry.take() else {
                return Vec::new();
            };
            let why = match is_the_target {
                true => Why::Asked,
                false => Why::Breakpoints(always),
            };
            return self.stands(&at_entry.params, why);
        }
        if maybe.is_empty() {
            if let Some(at_entry) = self.at_entry.take() {
                self.goes_on(&at_entry.params);
            }
            return Vec::new();
        }
        let frame = at_entry
            .params
            .pointer("/callFrames/0/callFrameId")
            .cloned();
        let (of, expressions): (Vec<u64>, Vec<String>) = maybe.into_iter().unzip();
        // Each of them is worked out: one may write.
        let whole = expressions
            .iter()
            .map(|expression| {
                format!(
                    "(() => {{ try {{ return !!({expression}\n) }} catch {{ return false }} }})()"
                )
            })
            .collect::<Vec<_>>()
            .join(" | ");
        let params = json!({
            "callFrameId": frame, "expression": format!("!!({whole})"), "silent": true, "returnByValue": true,
        });
        self.send("Debugger.evaluateOnCallFrame", params, Asked::Condition(of));
        Vec::new()
    }

    /// Goes on from the first line of a file: the step that it broke off, when the file was loaded by it, comes to its end
    /// where the call returns. A file that comes with `await import()` has another stack: the step ends there, the
    /// program runs on.
    fn goes_on(&mut self, params: &Value) {
        let step = self.step.as_ref();
        let is_of_the_step = step.is_some_and(|step| step.from.is_under(params));
        if is_of_the_step && self.landing.is_none() {
            if self.comes_back(params, "Debugger.resume") {
                return;
            }
            self.step = None;
        } else if !is_of_the_step {
            self.step = None;
        }
        self.tell("Debugger.resume", json!({}));
    }

    /// Asks where the program comes back to the code of the person, and goes on with `then` once it is held up there.
    /// `false`: nobody of the person waits for the calls that the program is in.
    fn comes_back(&mut self, params: &Value, then: &'static str) -> bool {
        let Some(step) = &self.step else {
            return false;
        };
        let frames = params["callFrames"].as_array();
        let frames = frames.map(Vec::as_slice).unwrap_or_default();
        let is_own = |frame: &Value| {
            let script = frame.get("location").and_then(|at| text_of(at, "scriptId"));
            script.is_some_and(|script| !self.is_of_others(script))
        };
        // A step out leaves the function where it began, the others end in it.
        let first = match step.from.over(params) {
            Some(over) if step.go == Go::Out => over + 1,
            Some(over) => over,
            None => 0,
        };
        let later = frames.iter().enumerate().skip(first);
        // The innermost frame is where the program is now, not one that it comes back to.
        let mut later = later.filter(|(at, frame)| *at > 0 && is_own(frame));
        let Some((at, frame)) = later.next() else {
            return false;
        };
        let back = Back {
            depth: frames.len() - at,
            call: frame["location"].clone(),
            with_calls: step.go == Go::Into,
            then,
        };
        let params = json!({"start": frame["functionLocation"], "restrictToFunction": true});
        self.send(
            "Debugger.getPossibleBreakpoints",
            params,
            Asked::Places(back),
        );
        true
    }

    /// Sets the breakpoints where a step comes back, and goes on.
    fn land(&mut self, back: Back, answer: Answer) {
        let places = answer
            .ok()
            .and_then(|mut answer| match answer["locations"].take() {
                Value::Array(places) => Some(places),
                _ => None,
            });
        let is_wanted = |place: &Value| {
            let is_a_call = text_of(place, "type") == Some("call");
            let script = text_of(place, "scriptId").and_then(|id| self.scripts.get(id));
            let at = spot_of(place);
            let is_added = script
                .zip(at)
                .is_some_and(|(script, at)| script.is_added(at));
            at != spot_of(&back.call) && !is_added && (back.with_calls || !is_a_call)
        };
        let places = places.unwrap_or_default().into_iter().filter(is_wanted);
        // The ones after the call come first, when there are too many: the program goes down more often than up.
        let (before, after): (Vec<Value>, Vec<Value>) =
            places.partition(|place| spot_of(place) < spot_of(&back.call));
        self.landing = Some(Landing {
            depth: back.depth,
            ids: Vec::new(),
        });
        for place in after.into_iter().chain(before).take(MOST_PLACES) {
            let at = spot_of(&place).unwrap_or_default();
            let script = text_of(&place, "scriptId").unwrap_or_default();
            let params = json!({"location": location(script, at)});
            self.send("Debugger.setBreakpoint", params, Asked::Landing);
        }
        self.tell(back.then, json!({}));
    }

    /// Whether a step is not at its end yet, and goes on by itself.
    fn steps_on(&mut self, params: &Value, script: &str) -> bool {
        if self.skipped >= MOST_SKIPPED {
            return false;
        }
        let at = params.pointer("/callFrames/0/location").and_then(spot_of);
        let at = at.unwrap_or_default();
        let is_of_others = self.is_of_others(script);
        let is_added = self.scripts.get(script).is_some_and(|it| it.is_added(at));
        let has_a_landing = self.landing.is_some();
        let Some(step) = &mut self.step else {
            return false;
        };
        self.skipped += 1;
        if is_of_others {
            let is_under = step.from.is_under(params);
            let next = if step.go == Go::Into && is_under && step.in_node < MOST_IN_NODE {
                step.in_node += 1;
                "Debugger.stepInto"
            } else {
                "Debugger.resume"
            };
            if !has_a_landing && self.comes_back(params, next) {
                return true;
            }
            if !has_a_landing {
                // The code of the person has ended: Node.js waits for something.
                self.step = None;
                self.tell("Debugger.resume", json!({}));
                return true;
            }
            self.tell(next, json!({}));
            return true;
        }
        let next = if step.in_node > 0 && step.from.is_at(params) {
            // It came back out of Node.js without a function of the person.
            step.in_node = 0;
            "Debugger.stepInto"
        } else if is_added {
            match step.go {
                Go::Into => "Debugger.stepInto",
                _ => "Debugger.stepOver",
            }
        } else {
            return false;
        };
        self.tell(next, json!({}));
        true
    }

    /// Whether a script is of a library or of Node.js.
    fn is_of_others(&self, script: &str) -> bool {
        self.place(script, "", Spot::default()).1
    }

    /// The program stands, and the person sees it.
    fn stands(&mut self, params: &Value, why: Why) -> Vec<News> {
        self.step = None;
        self.skipped = 0;
        self.is_pausing = false;
        self.standing = Standing::of(params);
        for id in self.landing.take().map_or_else(Vec::new, |it| it.ids) {
            self.forget(&id);
        }
        self.leave_the_target();
        self.chosen = None;
        if std::mem::take(&mut self.is_open) {
            self.tell_the_skipped();
        }
        self.stops += 1;
        let frames = params["callFrames"].as_array().into_iter().flatten();
        let mut frames: Vec<Frame> = frames.map(|frame| self.frame(frame)).collect();
        let mut before = params.get("asyncStackTrace");
        while let Some(trace) = before {
            let earlier = trace["callFrames"].as_array().into_iter().flatten();
            frames.extend(earlier.map(|frame| self.earlier_frame(frame)));
            before = trace.get("parent");
        }
        self.stop = Some(Stop {
            number: self.stops,
            why,
            frames,
        });
        vec![News::State]
    }

    fn frame(&self, frame: &Value) -> Frame {
        let location = &frame["location"];
        let script = text_of(location, "scriptId").unwrap_or_default();
        let at = spot_of(location).unwrap_or_default();
        let scopes = frame["scopeChain"].as_array().into_iter().flatten();
        let scopes = scopes.map(|scope| Scope {
            kind: text_of(scope, "type").unwrap_or_default().to_owned(),
            name: text_of(scope, "name").map(str::to_owned),
            object: Remote::of(&scope["object"]),
        });
        let value = |name: &str| frame.get(name).map(Remote::of);
        let (place, is_library) = self.place(script, "", at);
        Frame {
            id: text_of(frame, "callFrameId").map(str::to_owned),
            function: text_of(frame, "functionName")
                .unwrap_or_default()
                .to_owned(),
            place,
            is_library,
            scopes: scopes.collect(),
            this: value("this").filter(|this| this.kind != "undefined"),
            returned: value("returnValue"),
        }
    }

    fn earlier_frame(&self, frame: &Value) -> Frame {
        let script = text_of(frame, "scriptId").unwrap_or_default();
        let url = text_of(frame, "url").unwrap_or_default();
        let (place, is_library) = self.place(script, url, spot_of(frame).unwrap_or_default());
        Frame {
            id: None,
            function: text_of(frame, "functionName")
                .unwrap_or_default()
                .to_owned(),
            place,
            is_library,
            scopes: Vec::new(),
            this: None,
            returned: None,
        }
    }

    /// The innermost place of a stack that is of the person.
    fn own_place(&self, stack: &Value) -> Option<Place> {
        let mut frames = stack["callFrames"].as_array()?.iter();
        frames.find_map(|frame| {
            let script = text_of(frame, "scriptId").unwrap_or_default();
            let (place, is_library) = self.place(script, "", spot_of(frame)?);
            (!is_library && matches!(place, Place::File(..))).then_some(place)
        })
    }

    /// Where a place of a script is for the person, and whether it is a code of others.
    fn place(&self, script: &str, url: &str, at: Spot) -> (Place, bool) {
        let Some(script) = self.scripts.get(script) else {
            return (Place::Script(url.to_owned(), at), true);
        };
        if let Some((path, at)) = script.original(at) {
            return (Place::File(path.to_owned(), at), is_of_a_library(path));
        }
        match &script.path {
            Some(path) => (Place::File(path.clone(), at), is_of_a_library(path)),
            // A code of `eval` is of the program.
            None => {
                let is_library = script.url.starts_with("node:");
                (Place::Script(script.url.clone(), at), is_library)
            }
        }
    }
}

impl Script {
    fn known_map(&self) -> Option<&SourceMap> {
        self.map.as_ref()?.as_deref()
    }

    fn original(&self, at: Spot) -> Option<(&Path, Spot)> {
        self.known_map()?.original(at)
    }

    /// Whether the compiler added the place: it is of no source.
    fn is_added(&self, at: Spot) -> bool {
        let map = self.known_map();
        map.is_some_and(|map| map.original(at).is_none() && map.sources().next().is_some())
    }

    /// Whether the script is the file or was made of it.
    fn has(&self, file: &Path) -> bool {
        match self.known_map() {
            Some(map) if map.sources().any(|source| source == file) => true,
            // `a.js` beside its map is still there for a person who marks it.
            _ => self.path.as_deref() == Some(file),
        }
    }

    /// Where the script has a place of the file.
    fn place_for(&self, file: &Path, at: Spot) -> Option<Spot> {
        if let Some(map) = self.known_map()
            && map.sources().any(|source| source == file)
        {
            return map.made_of(file, at).map(|(made, _)| made);
        }
        (self.path.as_deref() == Some(file)).then_some(at)
    }
}

impl Go {
    fn method(&self) -> &'static str {
        match self {
            Self::Over | Self::ForceOver => "Debugger.stepOver",
            Self::Into | Self::ForceInto => "Debugger.stepInto",
            Self::Out => "Debugger.stepOut",
            Self::IntoCall(..) => "Debugger.stepInto",
            Self::Resume | Self::Pause | Self::To(..) | Self::OnlyTo(..) => "Debugger.resume",
        }
    }
}

impl Standing {
    fn of(params: &Value) -> Option<Self> {
        let frames = params["callFrames"].as_array()?;
        let frame = frames.first()?;
        let place = frame.get("location")?;
        Some(Self {
            depth: frames.len(),
            function: frame.get("functionLocation")?.clone(),
            script: text_of(place, "scriptId")?.to_owned(),
            at: spot_of(place)?,
        })
    }

    /// The number of the frames over this one, when it is still there.
    fn over(&self, params: &Value) -> Option<usize> {
        let frames = params["callFrames"].as_array()?;
        let over = frames.len().checked_sub(self.depth)?;
        (frames.get(over)?.get("functionLocation") == Some(&self.function)).then_some(over)
    }

    /// Whether the program stands in something that the frame has called.
    fn is_under(&self, params: &Value) -> bool {
        self.over(params).is_some_and(|over| over > 0)
    }

    fn is_at(&self, params: &Value) -> bool {
        self.over(params) == Some(0)
    }
}

fn location(script: &str, at: Spot) -> Value {
    json!({"scriptId": script, "lineNumber": at.line, "columnNumber": at.column})
}

/// The place of a location of the inspector; a column that it leaves out is the first one.
fn spot_of(location: &Value) -> Option<Spot> {
    let number = |name: &str| {
        let number = location.get(name).and_then(Value::as_u64)?;
        u32::try_from(number).ok()
    };
    let column = number("columnNumber").unwrap_or_default();
    Some(Spot::new(number("lineNumber")?, column))
}

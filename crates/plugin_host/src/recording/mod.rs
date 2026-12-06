//! The recording of the calls of a plugin at the border of the contract (AG-9, AG-10, docs/decisions/0095).
//!
//! What a plugin got, what it answered and what it asked the services with their answers, in order: a session from
//! a new instance, whose first entry is `activate` (what the top level of its module did), then every call into
//! the plugin with the calls of services its code made — attributed by the call whose code runs
//! (`calls.current` of the instance), not by a thread — and their answers, a refusal of a check too. A reload with
//! the same code is the entry `reload`, and so is the new instance after a trap (`after` says what ended the one
//! before); a change of the code ends the recording. The readings of the clocks of WASI are kept with the call that
//! read them, the bytes `wasi:random` repeats to the instances as `seed`: what a plugin computes of the time and of
//! `Math.random` comes back at a replay (step 8 of stage 5).
//!
//! The bridge of the host (`generated.rs` of the crate) calls this from every function; while a plugin is not
//! recorded that is one check of an `Option`. The core and `webcyclone-plugin-api` know nothing of it (AR-1).
//!
//! A recording is kept in memory and written when it ends, on a thread of its own (AR-4): what it keeps out
//! ([`marks`]), the names of the places instead of absolute paths ([`places`]), the file ([`file`]). It is at most
//! [`LONGEST_RECORDING`]: past it the recording ends and is kept, and the person is told.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::SystemTime,
};

use serde_json::{Map, Value as Json, json};
use webcyclone_core::api::errors::ApiError;

mod clock;
mod file;
mod functions;
mod generated;
mod json;
mod marks;
mod places;
pub mod replay;

pub use clock::Clock;
pub use file::{
    FORMAT, KEY_FILE, LONGEST_NAME, RECORDINGS, RecordingFile, check_name, existing_key,
    is_recording_path, list, name_of_time, recording_file, recordings_folder, rfc3339,
};
pub use marks::LONGEST_TEXT;

pub(crate) use clock::configure as configure_clocks;
pub(crate) use file::key;
pub(crate) use json::ToJson;

use crate::lock;
use functions::{Function, function};
use marks::{Marks, Side};
use places::Places;

/// The longest recording, in bytes of its file, about: past it the recording ends and is kept (question 5 of
/// docs/decisions/0091).
pub const LONGEST_RECORDING: usize = 4 * 1024 * 1024;

/// The arguments of a call by their names in the TypeScript of the SDK.
pub(crate) type Args = Vec<(&'static str, Json)>;

/// Why a recording ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// A person or an agent stopped it.
    Stopped,
    /// The code of the plugin changed — an edit of its sources, a freeze, an unfreeze: a recording is of one code.
    CodeChanged,
    /// What the plugin may do changed.
    PermissionsChanged,
    /// It reached [`LONGEST_RECORDING`].
    Full,
    /// The plugin left the project: removed, turned off, the project no longer trusted.
    Removed,
    /// The project closed.
    Closed,
}

/// A recording that ended and is kept in its file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub plugin: String,
    /// The name it got: the one asked for, or `<name>-2` when a recording of that name was there.
    pub name: String,
    pub file: PathBuf,
    /// The calls into the plugin it has.
    pub calls: u32,
    pub bytes: u64,
    /// RFC 3339, UTC.
    pub ended: String,
}

/// A recording being made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordingNow {
    pub name: String,
    /// The calls into the plugin recorded so far.
    pub calls: u32,
    /// Its values so far, about: the file is a little bigger.
    pub bytes: u64,
}

/// The end of a recording: why, and the file, or why it could not be written.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordingEnd {
    pub plugin: String,
    pub why: Ended,
    pub kept: Result<Kept, ApiError>,
}

/// What a recording says of itself before its calls.
#[derive(Clone, Debug)]
pub(crate) struct Header {
    pub(crate) plugin: String,
    pub(crate) version: String,
    pub(crate) name: String,
    /// The name of the directory of the project where it was made, not its path.
    pub(crate) project: String,
    /// What the plugin may do, as `core::Permission` says it: `files.read:project`.
    pub(crate) granted: Vec<String>,
}

/// Where a recording is made.
#[derive(Clone, Debug)]
pub(crate) struct Where {
    pub(crate) project: PathBuf,
    pub(crate) plugin_folder: PathBuf,
    pub(crate) data: Option<PathBuf>,
}

/// A recording being made of one plugin in one project, for all its versions and instances.
pub(crate) struct Recorder {
    header: Header,
    places: Places,
    plugin_folder: PathBuf,
    seed: [u8; 32],
    tape: Mutex<Tape>,
    /// Told once, when the recording is full: the life of the plugin ends it.
    on_full: Box<dyn Fn() + Send + Sync>,
}

#[derive(Default)]
struct Tape {
    entries: Vec<Entry>,
    /// The entry of each call of each instance.
    by_call: BTreeMap<(u32, u64), usize>,
    /// The calls whose code ended in their instance, before or after their answers reach the recording.
    done: BTreeSet<(u32, u64)>,
    instances: u32,
    /// The bytes of the values so far.
    bytes: usize,
    full: bool,
    /// Ended: nothing more is recorded.
    ended: bool,
    /// The code the recording is of.
    fingerprint: Option<String>,
    marks: Option<Marks>,
}

/// A call into the plugin.
struct Entry {
    /// `<interface>.<function>`, `activate` or `reload`.
    call: &'static str,
    function: Option<&'static Function>,
    /// For `reload`: the code of what ended the instance before.
    after: Option<String>,
    /// The calls of the same instance in flight when it began, each with the call of a service it waited for —
    /// the one begun last and not answered, else its last one when that one waits: where a replay starts it
    /// (docs/decisions/0098).
    during: Vec<(usize, usize)>,
    args: Option<Json>,
    /// The readings of the clocks of WASI by its code: `wall` in microseconds since 1970, `monotonic` in nanoseconds.
    time: Vec<(&'static str, u64)>,
    host: Vec<Service>,
    answer: Option<Json>,
    /// Services that wait, called by it, without an answer yet.
    pending: usize,
}

/// A call of a service by the code of the plugin.
struct Service {
    function: &'static Function,
    args: Json,
    answer: Option<Json>,
    /// Begun while a service that waits, called by the same call, had not answered: its place among the calls that
    /// follow that answer depends on the time the service took.
    concurrent: bool,
    /// Made when the call it is put with had answered: code of the call that runs after its answer.
    late: bool,
}

/// What a recording calls `activate`: the first entry of an instance.
const ACTIVATE: &str = "activate";
const RELOAD: &str = "reload";

/// The call of the instance that loads the plugin (`instance.rs`).
pub(crate) const LOAD_CALL: u64 = 1;

impl Recorder {
    pub(crate) fn new(
        header: Header,
        at: &Where,
        key: [u8; 32],
        typed: BTreeMap<String, BTreeSet<String>>,
        on_full: Box<dyn Fn() + Send + Sync>,
    ) -> Arc<Self> {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let places = Places::new(
            &at.project,
            &at.plugin_folder,
            at.data.as_deref(),
            home.as_deref(),
        );
        Arc::new(Self {
            header,
            places,
            plugin_folder: at.plugin_folder.clone(),
            seed: file::random_bytes(),
            tape: Mutex::new(Tape {
                marks: Some(Marks::new(key, typed)),
                ..Tape::default()
            }),
            on_full,
        })
    }

    pub(crate) fn name(&self) -> &str {
        &self.header.name
    }

    /// The calls into the plugin recorded so far and their bytes, about.
    pub(crate) fn progress(&self) -> (usize, usize) {
        let tape = lock(&self.tape);
        (tape.entries.len(), tape.bytes)
    }

    /// What the plugin may do, as the header of the recording says it.
    pub(crate) fn granted(&self) -> &[String] {
        &self.header.granted
    }

    /// The bytes `wasi:random` repeats to every instance of the recording.
    pub(crate) fn seed(&self) -> [u8; 32] {
        self.seed
    }

    /// A version of the code of the plugin is made: whether the recording goes on with it. The first one is where
    /// it starts; one of the same code is a reload, the entry `reload`; another code ends it.
    pub(crate) fn version(&self, fingerprint: &str) -> bool {
        let mut tape = lock(&self.tape);
        if tape.ended {
            return false;
        }
        match &tape.fingerprint {
            None => {
                tape.fingerprint = Some(fingerprint.to_owned());
                true
            }
            Some(known) if known == fingerprint => {
                tape.push(Entry::marker(RELOAD, None));
                true
            }
            Some(_) => false,
        }
    }

    /// A new instance of a version of the plugin. `after`: what ended the instance before it of the same version,
    /// whose memory is gone: the entry `reload` with it.
    pub(crate) fn instance(self: &Arc<Self>, after: Option<String>) -> InstanceRecording {
        let mut tape = lock(&self.tape);
        tape.instances += 1;
        let instance = tape.instances;
        if let Some(after) = after
            && !tape.ended
        {
            tape.push(Entry::marker(RELOAD, Some(after)));
        }
        InstanceRecording {
            recorder: self.clone(),
            instance,
            current: Arc::new(AtomicU64::new(0)),
        }
    }

    /// The core calls a handler of the plugin: an entry, placed when the call starts in an instance.
    pub(crate) fn handler(self: &Arc<Self>, name: &'static str, args: Args) -> Opened {
        let Some(function) = function(name) else {
            return Opened::Off;
        };
        let mut args = object(args);
        let mut tape = lock(&self.tape);
        if tape.ended || tape.full {
            return Opened::Off;
        }
        let condition = args.clone();
        tape.keep_out(function, &self.places, &condition, Side::Args, &mut args);
        drop(tape);
        Opened::Recorded(Arc::new(OpenedCall {
            recorder: self.clone(),
            function,
            args: Mutex::new(Some(args)),
            entry: Mutex::new(None),
            answered: AtomicBool::new(false),
        }))
    }

    /// A service is called by the code of the call `call` of `instance`.
    fn service(
        self: &Arc<Self>,
        instance: u32,
        call: Option<u64>,
        name: &'static str,
        args: Args,
    ) -> Option<Begun> {
        let function = function(name)?;
        let mut args = object(args);
        let mut tape = lock(&self.tape);
        if tape.ended || tape.full {
            return None;
        }
        let entry = tape.entry_of(instance, call)?;
        let condition = args.clone();
        tape.keep_out(function, &self.places, &condition, Side::Args, &mut args);
        // The line of the call in the file: `{"fn":…,"args":…,"answer":…}` and its indentation.
        let size = size(&args) + function.name.len() + LINE;
        let late = tape.entries[entry].answer.is_some();
        let concurrent = tape.entries[entry].pending > 0;
        if function.is_async {
            tape.entries[entry].pending += 1;
        }
        let host = &mut tape.entries[entry].host;
        host.push(Service {
            function,
            args,
            answer: None,
            concurrent,
            late,
        });
        let service = host.len() - 1;
        let full = tape.grow(size);
        drop(tape);
        if full {
            (self.on_full)();
        }
        Some(Begun {
            recorder: self.clone(),
            entry,
            service,
            done: false,
        })
    }

    fn service_end(&self, entry: usize, service: usize, mut answer: Json) {
        let mut tape = lock(&self.tape);
        let Some(called) = tape
            .entries
            .get(entry)
            .and_then(|entry| entry.host.get(service))
        else {
            return;
        };
        let (function, condition) = (called.function, called.args.clone());
        if function.is_async {
            let pending = &mut tape.entries[entry].pending;
            *pending = pending.saturating_sub(1);
        }
        if tape.ended {
            return;
        }
        tape.keep_out(
            function,
            &self.places,
            &condition,
            Side::Answer,
            &mut answer,
        );
        let full = tape.grow(size(&answer));
        tape.entries[entry].host[service].answer = Some(answer);
        drop(tape);
        if full {
            (self.on_full)();
        }
    }

    /// A clock of WASI was read by the code of the call `call` of `instance`.
    fn reading(&self, instance: u32, call: u64, clock: &'static str, value: u64) {
        let mut tape = lock(&self.tape);
        if tape.ended || tape.full {
            return;
        }
        let call = (call != 0).then_some(call);
        if let Some(entry) = tape.entry_of(instance, call) {
            tape.entries[entry].time.push((clock, value));
        }
    }

    /// Ends the recording: nothing more is recorded. What it is now, to be written by [`Finished::write`] on a
    /// thread of its own; `None` when it had ended before.
    pub(crate) fn finish(&self) -> Option<Finished> {
        let mut tape = lock(&self.tape);
        if tape.ended {
            return None;
        }
        tape.ended = true;
        let entries = std::mem::take(&mut tape.entries);
        let marks = tape.marks.take()?;
        drop(tape);
        Some(Finished {
            header: self.header.clone(),
            places: self.places.clone(),
            plugin_folder: self.plugin_folder.clone(),
            seed: self.seed,
            entries,
            marks,
            ended: SystemTime::now(),
        })
    }
}

impl Tape {
    fn push(&mut self, entry: Entry) -> usize {
        self.entries.push(entry);
        self.entries.len() - 1
    }

    /// The calls into the plugin of `instance` in flight now: each with the call of a service it waits for, the one
    /// begun last that has not answered, else its last one when that one waits, else the number past its calls.
    fn in_flight(&self, instance: u32) -> Vec<(usize, usize)> {
        let mut flying: Vec<(usize, usize)> = self
            .by_call
            .iter()
            .filter(|(call, _)| call.0 == instance && !self.done.contains(call))
            .map(|(_, entry)| *entry)
            .filter_map(|entry| {
                let call = self.entries.get(entry)?;
                if call.function.is_none() || call.answer.is_some() {
                    return None;
                }
                // The call of a service that waits it waits for; else the last one it made, when that one waits — its
                // answer came and its code has not gone on; else none (the number past its calls).
                let host = &call.host;
                let waits = host
                    .iter()
                    .rposition(|service| service.answer.is_none() && service.function.is_async)
                    .or_else(|| {
                        host.len()
                            .checked_sub(1)
                            .filter(|last| host[*last].function.is_async)
                    });
                Some((entry, waits.unwrap_or(host.len())))
            })
            .collect();
        flying.sort_unstable();
        flying
    }

    /// The entry of the call whose code runs; a call that is not known — code that runs after every call of the
    /// instance ended — is put with the last entry.
    fn entry_of(&self, instance: u32, call: Option<u64>) -> Option<usize> {
        let known = call.and_then(|call| self.by_call.get(&(instance, call)));
        known.copied().or_else(|| self.entries.len().checked_sub(1))
    }

    fn keep_out(
        &mut self,
        function: &Function,
        places: &Places,
        condition: &Json,
        side: Side,
        value: &mut Json,
    ) {
        let Some(marks) = &mut self.marks else {
            return;
        };
        marks.keep_out(function, places, condition, side, value);
        marks.shorten(value);
    }

    /// Whether the recording became full by `size` more bytes: it is then, once.
    fn grow(&mut self, size: usize) -> bool {
        self.bytes = self.bytes.saturating_add(size);
        if self.full || self.bytes <= LONGEST_RECORDING {
            return false;
        }
        self.full = true;
        true
    }
}

impl Entry {
    fn marker(call: &'static str, after: Option<String>) -> Self {
        Self {
            call,
            function: None,
            after,
            during: Vec::new(),
            args: None,
            time: Vec::new(),
            host: Vec::new(),
            answer: None,
            pending: 0,
        }
    }

    fn json(&self) -> Json {
        let mut map = Map::new();
        map.insert("call".into(), Json::String(self.call.to_owned()));
        if let Some(after) = &self.after {
            map.insert("after".into(), Json::String(after.clone()));
        }
        if self.call == RELOAD {
            return Json::Object(map);
        }
        if !self.during.is_empty() {
            let during = self.during.iter().map(|(entry, host)| json!([entry, host]));
            map.insert("during".into(), Json::Array(during.collect()));
        }
        if let Some(args) = &self.args {
            map.insert("args".into(), args.clone());
        }
        if !self.time.is_empty() {
            let time = self.time.iter().map(|(clock, value)| json!([clock, value]));
            map.insert("time".into(), Json::Array(time.collect()));
        }
        let hosts = self.host.iter().map(|host| {
            let mut map = Map::new();
            map.insert("fn".into(), Json::String(host.function.name.to_owned()));
            map.insert("args".into(), host.args.clone());
            let answer = host.answer.clone();
            map.insert(
                "answer".into(),
                answer.unwrap_or_else(|| json!({ "unanswered": true })),
            );
            if host.concurrent {
                map.insert("concurrent".into(), Json::Bool(true));
            }
            if host.late {
                map.insert("late".into(), Json::Bool(true));
            }
            Json::Object(map)
        });
        map.insert("host".into(), Json::Array(hosts.collect()));
        let answer = self.answer.clone();
        map.insert(
            "answer".into(),
            answer.unwrap_or_else(|| json!({ "unanswered": true })),
        );
        Json::Object(map)
    }
}

fn object(args: Args) -> Json {
    Json::Object(
        args.into_iter()
            .filter(|(_, value)| !value.is_null())
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    )
}

/// The bytes of the file around a call of a service, besides its values: the keys, the quotes, the indentation.
const LINE: usize = 40;
/// The same around a call into the plugin.
const ENTRY: usize = 80;

/// The bytes a value takes in the file, about.
fn size(value: &Json) -> usize {
    match value {
        Json::String(text) => text.len() + 2,
        Json::Array(items) => items.iter().map(size).sum::<usize>() + items.len() + 2,
        Json::Object(map) => {
            map.iter()
                .map(|(key, value)| key.len() + 4 + size(value))
                .sum::<usize>()
                + 2
        }
        _ => 8,
    }
}

/// The recording of one instance of a plugin: what its bridge records with, and the call whose code runs, which the
/// clocks of WASI read.
#[derive(Clone)]
pub(crate) struct InstanceRecording {
    recorder: Arc<Recorder>,
    instance: u32,
    /// The call whose code runs in the instance; 0: none.
    current: Arc<AtomicU64>,
}

impl InstanceRecording {
    pub(crate) fn recorder(&self) -> &Arc<Recorder> {
        &self.recorder
    }

    pub(crate) fn instance(&self) -> u32 {
        self.instance
    }

    /// The call `call` ended in the instance: it is no longer in flight for the calls that begin after it.
    pub(crate) fn ended(&self, call: u64) {
        lock(&self.recorder.tape).done.insert((self.instance, call));
    }

    /// The engine said that the code of `call` runs.
    pub(crate) fn runs(&self, call: u64) {
        self.current.store(call, Ordering::Relaxed);
    }

    /// A service is called by the code of `call`.
    pub(crate) fn service(
        &self,
        call: Option<u64>,
        function: &'static str,
        args: Args,
    ) -> Option<Begun> {
        self.recorder.service(self.instance, call, function, args)
    }

    /// The module of the plugin is loaded: what its top level calls is the entry `activate`.
    pub(crate) fn activate(&self) {
        let mut tape = lock(&self.recorder.tape);
        if tape.ended || tape.full {
            return;
        }
        let entry = tape.push(Entry::marker(ACTIVATE, None));
        tape.by_call.insert((self.instance, LOAD_CALL), entry);
    }

    /// The module loaded, or did not: the answer of `activate`.
    pub(crate) fn activated(&self, answer: Result<(), ApiError>) {
        let mut tape = lock(&self.recorder.tape);
        if let Some(&entry) = tape.by_call.get(&(self.instance, LOAD_CALL))
            && let Some(entry) = tape.entries.get_mut(entry)
        {
            entry.answer = Some(answer.to_json());
        }
    }

    fn reading(&self, clock: &'static str, value: u64) {
        let call = self.current.load(Ordering::Relaxed);
        self.recorder.reading(self.instance, call, clock, value);
    }
}

/// A call of a service being recorded; dropped without an answer, it is recorded as cancelled: the plugin stopped
/// waiting for it.
pub(crate) struct Begun {
    recorder: Arc<Recorder>,
    entry: usize,
    service: usize,
    done: bool,
}

impl Drop for Begun {
    fn drop(&mut self) {
        if !self.done {
            self.recorder
                .service_end(self.entry, self.service, json!({ "cancelled": true }));
        }
    }
}

/// The answer of a service: the one the plugin gets, after its check.
pub(crate) fn answered<T: ToJson>(recorded: Option<Begun>, answer: &T) {
    if let Some(mut begun) = recorded {
        begun.done = true;
        begun
            .recorder
            .service_end(begun.entry, begun.service, answer.to_json());
    }
}

/// A call of a service its check refused: the plugin gets the error.
pub(crate) fn refused(recorded: Option<Begun>, error: &ApiError) {
    if let Some(mut begun) = recorded {
        begun.done = true;
        let answer = json!({ "error": error.to_json() });
        begun
            .recorder
            .service_end(begun.entry, begun.service, answer);
    }
}

/// What the bridge does with a call of a service by the plugin, which it asks first (`State::record`): nothing, record
/// it, or — at a replay — give the answer of the recording before the check and the service (AG-11).
pub(crate) enum Hook {
    Off,
    Record(Begun),
    Answer(replay::Given),
}

impl Hook {
    /// The call being recorded, if it is.
    pub(crate) fn begun(self) -> Option<Begun> {
        match self {
            Self::Record(begun) => Some(begun),
            Self::Off | Self::Answer(_) => None,
        }
    }
}

/// A call of a handler being recorded: placed in the recording when it starts in an instance, answered when it
/// ends; at a replay, the recorded call it replays.
#[derive(Clone)]
pub(crate) enum Opened {
    /// Nothing is recorded.
    Off,
    Recorded(Arc<OpenedCall>),
    /// The recorded call at this index of the recording.
    Replayed(Arc<replay::Player>, usize),
}

pub(crate) struct OpenedCall {
    recorder: Arc<Recorder>,
    function: &'static Function,
    args: Mutex<Option<Json>>,
    entry: Mutex<Option<usize>>,
    answered: AtomicBool,
}

impl Opened {
    /// Nothing is recorded.
    pub(crate) fn none() -> Self {
        Self::Off
    }

    /// The call starts in `instance` as its call `call`: its entry is placed now, after the ones that started before.
    pub(crate) fn place(&self, instance: u32, call: u64) {
        let opened = match self {
            Self::Off => return,
            Self::Replayed(player, entry) => return player.place(*entry, instance, call),
            Self::Recorded(opened) => opened,
        };
        let mut tape = lock(&opened.recorder.tape);
        if tape.ended || tape.full {
            return;
        }
        let Some(args) = lock(&opened.args).take() else {
            return;
        };
        let full = tape.grow(size(&args) + opened.function.name.len() + ENTRY);
        let mut entry = Entry::marker(opened.function.name, None);
        entry.function = Some(opened.function);
        entry.during = tape.in_flight(instance);
        entry.args = Some(args);
        let index = tape.push(entry);
        tape.by_call.insert((instance, call), index);
        *lock(&opened.entry) = Some(index);
        drop(tape);
        if full {
            (opened.recorder.on_full)();
        }
    }

    /// The answer of the call, the plugin's — or the host's, for a call that never started.
    pub(crate) fn answer<T: ToJson>(&self, answer: &T) {
        if let Self::Recorded(opened) = self {
            opened.answered.store(true, Ordering::SeqCst);
            opened.end(answer.to_json());
        }
    }

    /// The core stopped waiting: a call that started is recorded as cancelled, one that did not is not recorded.
    pub(crate) fn dropped(&self) {
        if let Self::Recorded(opened) = self
            && !opened.answered.swap(true, Ordering::SeqCst)
            && lock(&opened.entry).is_some()
        {
            opened.end(json!({ "cancelled": true }));
        }
    }
}

impl OpenedCall {
    fn end(&self, mut answer: Json) {
        let recorder = &self.recorder;
        let mut tape = lock(&recorder.tape);
        if tape.ended {
            return;
        }
        let condition = tape_args(&tape, *lock(&self.entry)).or_else(|| lock(&self.args).clone());
        let condition = condition.unwrap_or(Json::Null);
        tape.keep_out(
            self.function,
            &recorder.places,
            &condition,
            Side::Answer,
            &mut answer,
        );
        if self.function.name == FORM
            && let Some(marks) = &mut tape.marks
        {
            marks.learn_form(&answer);
        }
        let full = tape.grow(size(&answer));
        let index = match *lock(&self.entry) {
            Some(index) => index,
            // The host answered without starting it — the instance was lost, too many commands wait: what the core
            // got is an answer of the plugin all the same.
            None if !tape.full || full => {
                let Some(args) = lock(&self.args).take() else {
                    return;
                };
                let mut entry = Entry::marker(self.function.name, None);
                entry.function = Some(self.function);
                entry.args = Some(args);
                tape.push(entry)
            }
            None => return,
        };
        if let Some(entry) = tape.entries.get_mut(index) {
            entry.answer = Some(answer);
        }
        drop(tape);
        if full {
            (recorder.on_full)();
        }
    }
}

/// The handler whose answers name the typed arguments of a command: the form of a window.
const FORM: &str = "tool-window-handler.form";

fn tape_args(tape: &Tape, entry: Option<usize>) -> Option<Json> {
    tape.entries.get(entry?)?.args.clone()
}

/// A recording that ended, to be written.
pub(crate) struct Finished {
    header: Header,
    places: Places,
    plugin_folder: PathBuf,
    seed: [u8; 32],
    entries: Vec<Entry>,
    marks: Marks,
    ended: SystemTime,
}

impl Finished {
    /// The recording as its file has it, with the name `name`.
    fn json(&mut self, name: &str) -> Json {
        let calls: Vec<Json> = self.entries.iter().map(Entry::json).collect();
        let header = &self.header;
        let mut recording = Map::new();
        recording.insert("format".into(), json!(FORMAT));
        recording.insert("api".into(), json!(webcyclone_plugin_api::VERSION));
        recording.insert("plugin".into(), json!(header.plugin));
        recording.insert("version".into(), json!(header.version));
        recording.insert("name".into(), json!(name));
        recording.insert("project".into(), json!(header.project));
        recording.insert("ended".into(), json!(rfc3339(self.ended)));
        recording.insert("granted".into(), json!(header.granted));
        let seed: String = self.seed.iter().map(|byte| format!("{byte:02x}")).collect();
        recording.insert("seed".into(), json!(seed));
        // What was kept out of each call is kept out wherever the plugin sent it.
        let mut calls = Json::Array(calls);
        self.marks.redact(&mut calls);
        self.places.hide_all(&mut calls);
        recording.insert("calls".into(), calls);
        Json::Object(recording)
    }

    /// Writes the file: on a thread of its own, never on one that draws (AR-4).
    pub(crate) fn write(mut self) -> Result<Kept, ApiError> {
        let calls = u32::try_from(self.entries.len()).unwrap_or(u32::MAX);
        let folder = self.plugin_folder.clone();
        let wanted = self.header.name.clone();
        let (name, file, bytes) =
            file::write(&folder, &wanted, |name| file::text(&self.json(name)))?;
        Ok(Kept {
            plugin: self.header.plugin.clone(),
            name,
            file,
            calls,
            bytes,
            ended: rfc3339(self.ended),
        })
    }

    /// The text of the file, for the tests.
    #[cfg(test)]
    pub(crate) fn text(mut self) -> String {
        let name = self.header.name.clone();
        file::text(&self.json(&name))
    }
}

/// Whether a recording of this name of this plugin is there.
pub(crate) fn exists(plugin_folder: &Path, name: &str) -> bool {
    recording_file(plugin_folder, name).exists()
}

#[cfg(test)]
mod tests;

//! The recording side: every call into the plugin with the calls of services it made, in memory until the
//! recording ends; then the marks of AG-10, the names of the places, and the file.
//!
//! The probe wraps the services and the handlers from outside the host, so it sees two things the bridge of the
//! product would not: the calls of services that the host itself makes for a call (`Bridge::call` and the filter
//! of the permissions ask for the open documents before the code of the plugin runs) and the calls the
//! permissions refused, which never reach the services. The first are told apart by the thread: the code of a
//! plugin calls services from the threads of the host, `plugins N`. The open documents the host saw are kept with
//! the call (`open`): the replay gives them to the same checks.

use std::{
    collections::BTreeMap,
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::{
    generated::{API_VERSION, FUNCTIONS},
    places::{Places, strings},
    tap::{Args, Function, Tap},
};

/// The version of the format of a recording.
pub const FORMAT: &str = "webcyclone-recording/1";
/// A withheld or a marked value starts with this character: `⟨secret 1⟩`.
pub const MARK: char = '\u{27e8}';

/// Whether the current thread runs the code of a plugin: one of the threads of the host of plugins.
pub fn on_plugin_thread() -> bool {
    std::thread::current().name().is_some_and(|name| name.starts_with("plugins "))
}

pub fn function(name: &str) -> Option<&'static Function> {
    FUNCTIONS.iter().find(|function| function.name == name)
}

/// Whether a function of the contract is `async`: the plugin may call others before it answers.
fn function_waits(name: &str) -> bool {
    function(name).is_some_and(|function| function.is_async)
}

/// What the recorder keeps of a recording besides the calls.
#[derive(Clone, Debug)]
pub struct Header {
    pub plugin: String,
    pub version: String,
    pub name: String,
    /// The permissions the plugin had, as `Permissions` of the manifest in JSON.
    pub granted: Value,
    /// The bytes `wasi:random` repeated for the instance, in hex: `None` without `patched/host.diff`.
    pub seed: Option<String>,
}

/// How a recording keeps texts.
#[derive(Clone, Debug)]
pub struct Options {
    /// The key of the fingerprints of marked values: a secret of the installation, kept in its data and never in a
    /// recording, so that a fingerprint of a short value cannot be found by trying every value (AG-10).
    pub key: [u8; 32],
    /// A text longer than this is a mark: `⟨text 3: 5242880 characters, hmac …⟩`. `None`: every text whole.
    pub longest_text: Option<usize>,
    /// A withheld value at least this long is replaced wherever it is in the recording, not only where it came.
    pub shortest_redacted: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            key: [7; 32],
            longest_text: None,
            shortest_redacted: 4,
        }
    }
}

struct Call {
    function: &'static str,
    args: Value,
    host: Vec<Host>,
    /// `None` until it ends; `Some(None)`: cancelled.
    answer: Option<Option<Value>>,
    /// The open documents the host saw for the call, before its code ran.
    open: Option<Value>,
    overlapped: bool,
    took: Duration,
    began: Instant,
    /// What the clocks of WASI said to the code of the call, in order: `wall` in microseconds since 1970,
    /// `monotonic` in nanoseconds.
    time: Vec<(&'static str, u64)>,
    /// Services that wait, called by the call, without an answer yet.
    pending: usize,
}

struct Host {
    function: &'static str,
    args: Value,
    answer: Option<Value>,
    /// Another call into the plugin was in flight: which one made it is a guess.
    overlapped: bool,
    /// Made after the call it is put with had ended.
    late: bool,
    /// Begun while a service that waits, called by the same call, had not answered: its place among the calls
    /// that follow that answer depends on the time the service took.
    concurrent: bool,
}

enum Slot {
    Plugin(usize, usize),
    Open(usize),
}

#[derive(Default)]
struct State {
    calls: Vec<Call>,
    in_flight: Vec<usize>,
    slots: BTreeMap<u64, Slot>,
    next: u64,
}

/// Counters of what the recorder could not be sure of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Doubts {
    /// Calls of services made while more than one call into the plugin was in flight.
    pub overlapped: usize,
    /// Calls of services made after the last call into the plugin had ended.
    pub late: usize,
}

/// One recording of one plugin.
pub struct Recorder {
    header: Mutex<Header>,
    places: Places,
    options: Options,
    state: Mutex<State>,
    /// Calls of services that the host itself made: not recorded.
    pub host_own: AtomicU64,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Recorder {
    pub fn new(header: Header, places: Places, options: Options) -> Self {
        Self {
            header: Mutex::new(header),
            places,
            options,
            state: Mutex::default(),
            host_own: AtomicU64::new(0),
        }
    }

    pub fn set_name(&self, name: &str) {
        lock(&self.header).name = name.to_owned();
    }

    /// A clock of WASI was read by the code of the plugin: kept with the call in flight.
    pub fn reading(&self, clock: &'static str, value: u64) {
        let mut state = lock(&self.state);
        let index = state.in_flight.last().copied().or_else(|| state.calls.len().checked_sub(1));
        if let Some(index) = index {
            state.calls[index].time.push((clock, value));
        }
    }

    /// The plugin is loaded again: a new instance, whose memory is empty, takes the calls after this entry.
    pub fn reload(&self) {
        let call = self.call_begin("reload", Vec::new());
        self.call_end(call, None);
    }

    /// The module of the plugin is loaded now: what its top level calls is the first entry, `activate`.
    pub fn activation(&self) -> u64 {
        self.call_begin("activate", Vec::new())
    }

    pub fn doubts(&self) -> Doubts {
        let state = lock(&self.state);
        let hosts = state.calls.iter().flat_map(|call| call.host.iter());
        let (overlapped, late) = hosts.fold((0, 0), |(overlapped, late), host| {
            (overlapped + usize::from(host.overlapped), late + usize::from(host.late))
        });
        Doubts { overlapped, late }
    }

    /// Whether every call into the plugin has ended.
    pub fn is_idle(&self) -> bool {
        lock(&self.state).in_flight.is_empty()
    }

    pub fn calls(&self) -> usize {
        lock(&self.state).calls.len()
    }

    /// The time each call into the plugin took, by function.
    pub fn times(&self) -> Vec<(&'static str, Duration)> {
        lock(&self.state).calls.iter().map(|call| (call.function, call.took)).collect()
    }

    /// The recording as it is written to `recordings/<name>.json`.
    pub fn finish(&self) -> Value {
        let header = lock(&self.header).clone();
        let state = lock(&self.state);
        let mut calls: Vec<Value> = state.calls.iter().map(call_json).collect();
        drop(state);
        let mut masks = Masks::new(&self.options, &self.places);
        for call in &mut calls {
            masks.apply(call);
            if let Some(Value::Array(hosts)) = call.get_mut("host") {
                for host in hosts {
                    masks.apply(host);
                }
            }
        }
        let mut granted = header.granted.clone();
        let mut recording = json!({
            "format": FORMAT,
            "api": API_VERSION,
            "plugin": header.plugin,
            "version": header.version,
            "name": header.name,
            "granted": granted.take(),
            "calls": calls,
        });
        if let Some(seed) = &header.seed {
            recording.as_object_mut().expect("an object").insert("seed".into(), Value::String(seed.clone()));
            let calls = recording.as_object_mut().expect("an object").shift_remove("calls").expect("calls");
            recording.as_object_mut().expect("an object").insert("calls".into(), calls);
        }
        masks.redact(&mut recording);
        if let Some(longest) = self.options.longest_text {
            masks.shorten(&mut recording, longest);
        }
        self.places.hide_all(&mut recording);
        recording
    }
}

fn call_json(call: &Call) -> Value {
    let mut map = Map::new();
    map.insert("call".into(), Value::String(call.function.to_owned()));
    if call.function == "reload" {
        return Value::Object(map);
    }
    if call.function != "activate" {
        map.insert("args".into(), call.args.clone());
    }
    if let Some(open) = call.open.as_ref().filter(|open| open.as_array().is_none_or(|open| !open.is_empty())) {
        map.insert("open".into(), open.clone());
    }
    if !call.time.is_empty() {
        let time = call.time.iter().map(|(clock, value)| json!([clock, value]));
        map.insert("time".into(), Value::Array(time.collect()));
    }
    let hosts = call.host.iter().map(|host| {
        let mut map = Map::new();
        map.insert("fn".into(), Value::String(host.function.to_owned()));
        map.insert("args".into(), host.args.clone());
        map.insert("answer".into(), host.answer.clone().unwrap_or(json!({ "unanswered": true })));
        if host.overlapped {
            map.insert("overlapped".into(), Value::Bool(true));
        }
        if host.late {
            map.insert("late".into(), Value::Bool(true));
        }
        if host.concurrent {
            map.insert("concurrent".into(), Value::Bool(true));
        }
        Value::Object(map)
    });
    map.insert("host".into(), Value::Array(hosts.collect()));
    {
        let answer = match &call.answer {
            Some(Some(answer)) => answer.clone(),
            Some(None) => json!({ "cancelled": true }),
            None => json!({ "unanswered": true }),
        };
        map.insert("answer".into(), answer);
    }
    if call.overlapped {
        map.insert("overlapped".into(), Value::Bool(true));
    }
    Value::Object(map)
}

fn object(args: Args) -> Value {
    Value::Object(args.into_iter().map(|(name, value)| (name.to_owned(), value)).collect())
}

impl Tap for Recorder {
    fn call_begin(&self, function: &'static str, args: Args) -> u64 {
        let mut state = lock(&self.state);
        let index = state.calls.len();
        let overlapped = !state.in_flight.is_empty();
        if overlapped {
            for &other in &state.in_flight.clone() {
                state.calls[other].overlapped = true;
            }
        }
        state.calls.push(Call {
            function,
            args: object(args),
            host: Vec::new(),
            answer: None,
            open: None,
            overlapped,
            took: Duration::ZERO,
            began: Instant::now(),
            time: Vec::new(),
            pending: 0,
        });
        state.in_flight.push(index);
        index as u64
    }

    fn call_end(&self, call: u64, answer: Option<Value>) {
        let mut state = lock(&self.state);
        let index = call as usize;
        state.in_flight.retain(|other| *other != index);
        if let Some(call) = state.calls.get_mut(index) {
            call.took = call.began.elapsed();
            call.answer = Some(answer);
        }
    }

    fn host_begin(&self, function: &'static str, args: &dyn Fn() -> Args) -> Option<u64> {
        let plugin = on_plugin_thread();
        if !plugin && function != "documents.open-documents" {
            self.host_own.fetch_add(1, Ordering::Relaxed);
            return None;
        }
        let mut state = lock(&self.state);
        let newest = state.in_flight.last().copied();
        let (index, late) = match newest {
            Some(index) => (index, false),
            None => (state.calls.len().checked_sub(1)?, true),
        };
        let slot = if plugin {
            let overlapped = state.in_flight.len() > 1;
            let call = &mut state.calls[index];
            let concurrent = call.pending > 0;
            if function_waits(function) {
                call.pending += 1;
            }
            call.host.push(Host {
                function,
                args: object(args()),
                answer: None,
                overlapped,
                late,
                concurrent,
            });
            Slot::Plugin(index, call.host.len() - 1)
        } else {
            self.host_own.fetch_add(1, Ordering::Relaxed);
            // The open documents for the checks of the call, once.
            if state.calls[index].open.is_some() || late {
                return None;
            }
            Slot::Open(index)
        };
        state.next += 1;
        let id = state.next;
        state.slots.insert(id, slot);
        Some(id)
    }

    fn host_end(&self, host: u64, answer: Value) {
        let mut state = lock(&self.state);
        match state.slots.remove(&host) {
            Some(Slot::Plugin(call, index)) => {
                let call = &mut state.calls[call];
                if function_waits(call.host[index].function) {
                    call.pending = call.pending.saturating_sub(1);
                }
                call.host[index].answer = Some(answer);
            }
            Some(Slot::Open(call)) => state.calls[call].open = Some(answer),
            None => {}
        }
    }
}

/// The marks of AG-10 and the texts they replace.
struct Masks<'a> {
    options: &'a Options,
    places: &'a Places,
    /// A value that is replaced wherever it is, and what replaces it; the longest first when applied.
    redacted: Vec<(String, String)>,
    counts: BTreeMap<&'static str, usize>,
    /// The placeholders of the values seen so far: the same value is the same placeholder.
    known: BTreeMap<(String, String), String>,
}

impl<'a> Masks<'a> {
    fn new(options: &'a Options, places: &'a Places) -> Self {
        Self {
            options,
            places,
            redacted: Vec::new(),
            counts: BTreeMap::new(),
            known: BTreeMap::new(),
        }
    }

    /// The class of the function of an entry (`call` or `fn`): its parts get their marks.
    fn apply(&mut self, entry: &mut Value) {
        let name = entry.get("call").or_else(|| entry.get("fn")).and_then(Value::as_str).unwrap_or_default().to_owned();
        let Some(function) = function(&name) else {
            return;
        };
        if function.class == "whole" {
            return;
        }
        if function.kind == "outside" && !self.names_outside(entry) {
            return;
        }
        for part in function.parts {
            for text in select(entry, part) {
                if text.starts_with(MARK) {
                    continue;
                }
                let placeholder = self.placeholder(function, text);
                *text = placeholder;
            }
        }
    }

    /// Whether the arguments name a path outside the project.
    fn names_outside(&self, entry: &Value) -> bool {
        let mut outside = false;
        if let Some(args) = entry.get("args") {
            paths(args, &mut |path| outside |= self.places.is_outside(path));
        }
        outside
    }

    fn placeholder(&mut self, function: &Function, value: &str) -> String {
        let kind = function.kind;
        let known = (kind.to_owned(), value.to_owned());
        if let Some(placeholder) = self.known.get(&known) {
            return placeholder.clone();
        }
        let count = self.counts.entry(kind).or_default();
        *count += 1;
        let number = *count;
        let placeholder = match function.class {
            "marked" => {
                let characters = value.chars().count();
                let hmac = hmac(&self.options.key, value.as_bytes());
                // Every line of it too: a plugin that shows a line of the file shows a part of it.
                for (line, text) in value.lines().enumerate() {
                    if text.trim().chars().count() >= 8 {
                        self.redacted.push((text.trim().to_owned(), format!("\u{27e8}{kind} {number}, line {}\u{27e9}", line + 1)));
                    }
                }
                format!("\u{27e8}{kind} {number}: {characters} characters, hmac {}\u{27e9}", &hmac[..16])
            }
            _ => format!("\u{27e8}{kind} {number}\u{27e9}"),
        };
        if value.chars().count() >= self.options.shortest_redacted {
            self.redacted.push((value.to_owned(), placeholder.clone()));
        }
        self.known.insert(known, placeholder.clone());
        placeholder
    }

    /// Every withheld or marked value, wherever it is in the recording.
    fn redact(&mut self, recording: &mut Value) {
        self.redacted.sort_by_key(|(value, _)| std::cmp::Reverse(value.len()));
        let redacted = &self.redacted;
        strings(recording, &mut |text| {
            if text.starts_with(MARK) && text.ends_with('\u{27e9}') {
                return;
            }
            for (value, placeholder) in redacted {
                if text.contains(value.as_str()) {
                    *text = text.replace(value.as_str(), placeholder);
                }
            }
        });
    }

    /// Texts longer than `longest` are marks: the recording does not grow with the files of the project.
    fn shorten(&mut self, recording: &mut Value, longest: usize) {
        let key = self.options.key;
        let mut count = 0;
        strings(recording, &mut |text| {
            if text.len() > longest {
                count += 1;
                let hmac = hmac(&key, text.as_bytes());
                *text = format!("\u{27e8}text {count}: {} characters, hmac {}\u{27e9}", text.chars().count(), &hmac[..16]);
            }
        });
    }
}

/// The strings of an entry at a part: `answer.ok`, `args.edits.*.edits.*.newText`.
pub fn select<'v>(entry: &'v mut Value, part: &str) -> Vec<&'v mut String> {
    let mut found = Vec::new();
    let keys: Vec<&str> = part.split('.').collect();
    walk(entry, &keys, &mut found);
    found
}

fn walk<'v>(value: &'v mut Value, keys: &[&str], found: &mut Vec<&'v mut String>) {
    let Some((first, rest)) = keys.split_first() else {
        if let Value::String(text) = value {
            found.push(text);
        }
        return;
    };
    match (*first, value) {
        ("*", Value::Array(items)) => {
            for item in items {
                walk(item, rest, found);
            }
        }
        (key, Value::Object(map)) => {
            if let Some(inner) = map.get_mut(key) {
                walk(inner, rest, found);
            }
        }
        _ => {}
    }
}

/// The strings at the keys `path` and in the lists at `paths`.
pub fn paths(value: &Value, found: &mut dyn FnMut(&str)) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                match (key.as_str(), inner) {
                    ("path", Value::String(path)) => found(path),
                    ("paths", Value::Array(items)) => items.iter().filter_map(Value::as_str).for_each(&mut *found),
                    _ => paths(inner, found),
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| paths(item, found)),
        _ => {}
    }
}

/// HMAC-SHA-256 (RFC 2104) in hex.
pub fn hmac(key: &[u8; 32], message: &[u8]) -> String {
    let mut inner_key = [0x36u8; 64];
    let mut outer_key = [0x5cu8; 64];
    for (index, byte) in key.iter().enumerate() {
        inner_key[index] ^= byte;
        outer_key[index] ^= byte;
    }
    let inner = Sha256::new().chain_update(inner_key).chain_update(message).finalize();
    let outer = Sha256::new().chain_update(outer_key).chain_update(inner).finalize();
    outer.iter().map(|byte| format!("{byte:02x}")).collect()
}

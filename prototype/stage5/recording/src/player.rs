//! The replaying side: the services answer from the recording, and every difference between what the plugin
//! does now and what it did is a divergence with its place in the recording (AG-11, AG-6).

use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::{Map, Value, json};

use crate::{
    places::Places,
    recorder::{MARK, on_plugin_thread},
    tap::{Answers, Args},
};

/// How the calls of services within one call into the plugin are matched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Matching {
    /// In the recorded order: the next one, or it is a divergence.
    Strict,
    /// In the recorded order, looking ahead: the ones passed over are missing, one found behind is out of order.
    /// The ones recorded as `concurrent` (begun while a service that waits had not answered) in any order.
    Ordered,
    /// The first unused one with the same function and arguments, in any order; then the first with the same
    /// function.
    ByCall,
}

/// What a replay found different.
#[derive(Clone, Debug, PartialEq)]
pub struct Divergence {
    /// `different-answer`, `different-arguments`, `extra-call`, `missing-call`, `bad-answer`, `no-handler`.
    pub code: &'static str,
    /// Where in the recording: `recordings/greet.json: calls[2] command-handler.run, host[1] storage.set`.
    pub place: String,
    pub message: String,
    pub expected: Option<Value>,
    pub got: Option<Value>,
    pub fix: String,
}

impl std::fmt::Display for Divergence {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(formatter, "replay.{} at {}: {}", self.code, self.place, self.message)?;
        if let Some(expected) = &self.expected {
            writeln!(formatter, "  expected: {}", short(expected))?;
        }
        if let Some(got) = &self.got {
            writeln!(formatter, "  got:      {}", short(got))?;
        }
        write!(formatter, "  fix: {}", self.fix)
    }
}

fn short(value: &Value) -> String {
    let text = value.to_string();
    match text.char_indices().nth(300) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text,
    }
}

struct Entry {
    function: String,
    args: Value,
    answer: Value,
    concurrent: bool,
}

struct Current {
    index: usize,
    function: String,
    open: Value,
    hosts: Vec<Entry>,
    used: Vec<bool>,
    /// Marks the plugin got instead of values: its behaviour after them may differ.
    got_marks: Vec<String>,
    /// The first divergence of this call in the list.
    first_divergence: usize,
    /// After the last one matched in order (`Ordered`).
    cursor: usize,
    /// The readings of the clocks recorded for the call, and how many of each are given.
    time: Vec<(String, u64)>,
    given: std::collections::BTreeMap<String, usize>,
}

#[derive(Default)]
struct State {
    /// The last reading of each clock: what a replay gives when the call reads more than was recorded.
    last: std::collections::BTreeMap<String, u64>,
    current: Option<Current>,
    divergences: Vec<Divergence>,
    out_of_order: usize,
    matched: usize,
}

/// One replay of one recording.
pub struct Player {
    file: String,
    places: Places,
    matching: Matching,
    /// The key of the fingerprints of the installation: a marked value is compared by its fingerprint.
    key: [u8; 32],
    state: Mutex<State>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn object(args: Args) -> Value {
    Value::Object(args.into_iter().map(|(name, value)| (name.to_owned(), value)).collect())
}

/// What the plugin did, as a recording keeps it: errors without their places, which are of the code of this
/// run (a line of JavaScript, the id of the plugin), and with only the code for the errors of the engine and of
/// the host (`plugin.*`, `call.*`), whose messages say what the engine saw.
pub fn comparable(value: &Value) -> Value {
    match value {
        Value::Object(map) if map.contains_key("error") && map.len() == 1 => {
            let error = &map["error"];
            let code = error.get("code").and_then(Value::as_str).unwrap_or_default();
            let mut kept = Map::new();
            kept.insert("code".into(), Value::String(code.to_owned()));
            if !(code.starts_with("plugin.") || code.starts_with("call.") || code.starts_with("replay.")) {
                for key in ["message", "expected", "fix"] {
                    if let Some(text) = error.get(key) {
                        kept.insert(key.into(), text.clone());
                    }
                }
            }
            json!({ "error": Value::Object(kept) })
        }
        Value::Object(map) => Value::Object(map.iter().map(|(key, value)| (key.clone(), comparable(value))).collect()),
        Value::Array(items) => Value::Array(items.iter().map(comparable).collect()),
        other => other.clone(),
    }
}

impl Player {
    pub fn new(file: &str, places: Places, matching: Matching, key: [u8; 32]) -> Self {
        Self {
            file: file.to_owned(),
            places,
            matching,
            key,
            state: Mutex::default(),
        }
    }

    /// The arguments of a call as they are compared: a withheld value is not (the recording does not have it), a
    /// marked one by its fingerprint (AG-10).
    fn comparable_args(&self, function: &str, recorded: &Value, got: &Value) -> (Value, Value) {
        let Some(info) = crate::recorder::function(function).filter(|info| info.class != "whole") else {
            return (recorded.clone(), got.clone());
        };
        let mut recorded = json!({ "args": recorded });
        let mut got = json!({ "args": got });
        for part in info.parts.iter().filter(|part| part.starts_with("args.")) {
            let marks: Vec<String> = crate::recorder::select(&mut recorded, part).into_iter().map(|text| text.clone()).collect();
            for (text, mark) in crate::recorder::select(&mut got, part).into_iter().zip(marks.iter().chain(std::iter::repeat(&String::new()))) {
                *text = match info.class {
                    "marked" if mark.starts_with(MARK) => {
                        let hmac = crate::recorder::hmac(&self.key, text.as_bytes());
                        if mark.contains(&hmac[..16]) { mark.clone() } else { format!("{MARK}a value with the fingerprint {}\u{27e9}", &hmac[..16]) }
                    }
                    "withheld" => "\u{27e8}withheld\u{27e9}".to_owned(),
                    _ => text.clone(),
                };
            }
            if info.class == "withheld" {
                for text in crate::recorder::select(&mut recorded, part) {
                    *text = "\u{27e8}withheld\u{27e9}".to_owned();
                }
            }
        }
        (recorded["args"].take(), got["args"].take())
    }

    fn place(&self, current: &Current, host: Option<(usize, &str)>) -> String {
        let call = format!("{}: calls[{}] {}", self.file, current.index, current.function);
        match host {
            Some((index, function)) => format!("{call}, host[{index}] {function}"),
            None => call,
        }
    }

    /// A recorded call into the plugin begins: its calls of services are what the services answer now.
    pub fn begin(&self, index: usize, call: &Value) {
        let hosts: Vec<Entry> = call
            .get("host")
            .and_then(Value::as_array)
            .map(|hosts| {
                hosts
                    .iter()
                    .map(|host| Entry {
                        function: host.get("fn").and_then(Value::as_str).unwrap_or_default().to_owned(),
                        args: host.get("args").cloned().unwrap_or(Value::Null),
                        answer: host.get("answer").cloned().unwrap_or(Value::Null),
                        concurrent: host.get("concurrent").and_then(Value::as_bool).unwrap_or(false),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut open = call.get("open").cloned().unwrap_or_else(|| json!([]));
        self.places.show_all(&mut open);
        let used = vec![false; hosts.len()];
        let mut state = lock(&self.state);
        let first_divergence = state.divergences.len();
        state.current = Some(Current {
            index,
            function: call.get("call").and_then(Value::as_str).unwrap_or_default().to_owned(),
            open,
            hosts,
            used,
            got_marks: Vec::new(),
            first_divergence,
            cursor: 0,
            time: call
                .get("time")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|reading| Some((reading.get(0)?.as_str()?.to_owned(), reading.get(1)?.as_u64()?)))
                .collect(),
            given: std::collections::BTreeMap::new(),
        });
    }

    /// The call into the plugin ended with `answer` (`None`: it could not be made): what was not called is
    /// missing, and the answer is compared.
    pub fn end(&self, recorded: Option<&Value>, answer: Option<Value>) {
        let mut state = lock(&self.state);
        let Some(current) = state.current.take() else {
            return;
        };
        let mut found = Vec::new();
        for (index, entry) in current.hosts.iter().enumerate() {
            if !current.used[index] {
                found.push(Divergence {
                    code: "missing-call",
                    place: self.place(&current, Some((index, &entry.function))),
                    message: format!("the plugin did not call {} as it did when it was recorded", entry.function),
                    expected: Some(json!({ "fn": entry.function, "args": entry.args })),
                    got: None,
                    fix: format!(
                        "if the plugin is right not to call it now, remove host[{index}] from calls[{}]; else find why the \
                         plugin does not call it",
                        current.index
                    ),
                });
            }
        }
        if let (Some(recorded), Some(mut answer)) = (recorded, answer) {
            self.places.hide_all(&mut answer);
            if comparable(recorded) != comparable(&answer) {
                found.push(Divergence {
                    code: "different-answer",
                    place: format!("{}, answer", self.place(&current, None)),
                    message: "the plugin answers the call differently".into(),
                    expected: Some(recorded.clone()),
                    got: Some(answer),
                    fix: format!(
                        "if the new answer is right, write it into calls[{}].answer or record the scenario again; else \
                         change the plugin",
                        current.index
                    ),
                });
            }
        }
        state.divergences.extend(found);
        if !current.got_marks.is_empty() {
            for divergence in &mut state.divergences[current.first_divergence..] {
                divergence.message.push_str(&format!(
                    "; the plugin got marks instead of values in this call ({}): the recording does not keep them \
                     (AG-10), so what the plugin does with them cannot be checked — put a value for the test in place \
                     of the mark",
                    current.got_marks.join(", ")
                ));
            }
        }
    }

    /// A divergence that is not about a call of a service: the handler is missing, its arguments are not valid.
    pub fn diverge(&self, code: &'static str, index: usize, function: &str, message: String, fix: String) {
        lock(&self.state).divergences.push(Divergence {
            code,
            place: format!("{}: calls[{index}] {function}", self.file),
            message,
            expected: None,
            got: None,
            fix,
        });
    }

    /// The next recorded reading of a clock for the current call; past the recorded ones, the last one.
    pub fn reading(&self, clock: &str) -> u64 {
        let mut state = lock(&self.state);
        let State { last, current, .. } = &mut *state;
        let recorded = current.as_mut().and_then(|current| {
            let given = current.given.entry(clock.to_owned()).or_default();
            let reading = current.time.iter().filter(|(kind, _)| kind == clock).nth(*given).map(|(_, value)| *value);
            *given += 1;
            reading
        });
        let value = recorded.or_else(|| last.get(clock).copied()).unwrap_or(0);
        last.insert(clock.to_owned(), value);
        value
    }

    pub fn divergences(&self) -> Vec<Divergence> {
        lock(&self.state).divergences.clone()
    }

    /// How many calls of services matched one that was not the next in the recorded order.
    pub fn out_of_order(&self) -> usize {
        lock(&self.state).out_of_order
    }

    pub fn matched(&self) -> usize {
        lock(&self.state).matched
    }
}

impl Answers for Player {
    fn host(&self, function: &'static str, args: &dyn Fn() -> Args) -> Option<Value> {
        let mut state = lock(&self.state);
        let State { current, divergences, out_of_order, matched, .. } = &mut *state;
        let current = current.as_mut()?;
        if !on_plugin_thread() {
            // The checks of the host ask for the open documents before the code of the plugin runs.
            return (function == "documents.open-documents").then(|| current.open.clone());
        }
        let mut args = object(args());
        self.places.hide_all(&mut args);
        let unused: Vec<usize> = (0..current.hosts.len()).filter(|index| !current.used[*index]).collect();
        let same = |index: usize| {
            let entry = &current.hosts[index];
            entry.function == function && {
                let (recorded, got) = self.comparable_args(function, &entry.args, &args);
                recorded == got
            }
        };
        let same_function = |index: usize| current.hosts[index].function == function;
        let cursor = current.cursor;
        let mut behind = None;
        let (exact, near) = match self.matching {
            Matching::Strict => {
                let next = unused.first().copied();
                (next.filter(|&index| same(index)), next.filter(|&index| same_function(index)))
            }
            Matching::Ordered => {
                let concurrent = unused.iter().copied().find(|&index| current.hosts[index].concurrent && same(index));
                let ahead = unused.iter().copied().find(|&index| index >= cursor && same(index));
                behind = unused.iter().copied().find(|&index| index < cursor && same(index));
                let near = unused.iter().copied().find(|&index| index >= cursor && same_function(index));
                (concurrent.or(ahead).or(behind), near)
            }
            Matching::ByCall => (
                unused.iter().copied().find(|&index| same(index)),
                unused.iter().copied().find(|&index| same_function(index)),
            ),
        };
        let found = exact.or(near);
        let Some(index) = found else {
            divergences.push(Divergence {
                code: "extra-call",
                place: self.place(current, None),
                message: format!("the plugin calls {function}, which it did not call here when it was recorded"),
                expected: None,
                got: Some(json!({ "fn": function, "args": args })),
                fix: format!(
                    "if the call is right, add it with its answer to calls[{}].host or record the scenario again; else \
                     find why the plugin makes it",
                    current.index
                ),
            });
            return None;
        };
        if exact.is_none() {
            divergences.push(Divergence {
                code: "different-arguments",
                place: self.place(current, Some((index, function))),
                message: format!("the plugin calls {function} with other arguments"),
                expected: Some(current.hosts[index].args.clone()),
                got: Some(args.clone()),
                fix: format!(
                    "if the new arguments are right, write them into calls[{}].host[{index}].args or record the \
                     scenario again; else change the plugin",
                    current.index
                ),
            });
        }
        if unused.first() != Some(&index) {
            *out_of_order += 1;
        }
        if self.matching == Matching::Ordered {
            if exact.is_some() && exact == behind && !current.hosts[index].concurrent {
                divergences.push(Divergence {
                    code: "out-of-order",
                    place: self.place(current, Some((index, function))),
                    message: format!("the plugin calls {function} later than it did when it was recorded"),
                    expected: None,
                    got: Some(json!({ "fn": function, "args": args })),
                    fix: format!(
                        "if the new order is right, move host[{index}] of calls[{}] to its new place or record the \
                         scenario again; else change the plugin",
                        current.index
                    ),
                });
            }
            if !current.hosts[index].concurrent {
                current.cursor = current.cursor.max(index + 1);
            }
        }
        current.used[index] = true;
        *matched += 1;
        let mut answer = current.hosts[index].answer.clone();
        crate::places::strings(&mut answer, &mut |text| {
            if text.starts_with(MARK) && (text.contains("outside") || text.starts_with("\u{27e8}text")) {
                current.got_marks.push(text.clone());
            }
        });
        self.places.show_all(&mut answer);
        Some(answer)
    }

    fn bad_answer(&self, function: &'static str, problem: String) {
        let mut state = lock(&self.state);
        let place = match &state.current {
            Some(current) => self.place(current, None),
            None => self.file.clone(),
        };
        state.divergences.push(Divergence {
            code: "bad-answer",
            place,
            message: format!("the recorded answer of {function} is not a value of its type: {problem}"),
            expected: None,
            got: None,
            fix: "correct the answer in the recording: its type is in webcyclone.d.ts".into(),
        });
    }
}


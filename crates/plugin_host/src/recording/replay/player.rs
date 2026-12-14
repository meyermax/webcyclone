//! What answers a plugin at a replay and finds where it differs from its recording (AG-11, docs/decisions/0098).
//!
//! The calls of services of one call into the plugin are matched in the recorded order, looking ahead: the next
//! recorded call with the same function and arguments, from after the last one matched; the ones passed over and never
//! made are missing; one found behind is out of order; the ones recorded as `concurrent` — begun while another service
//! of the call had not answered, whose order followed the time the services took — in any order (decision 12 of
//! docs/decisions/0091). A call of the same function with other arguments where the recording has the next one is the
//! call with other arguments; a call the recording does not have is an extra one, and gets an empty value or the error
//! `replay.not-recorded`. Each difference has its place: the file and its line, the call into the plugin, the call of
//! the service.
//!
//! What a recording keeps out (AG-10) comes back to the plugin as the mark: what the plugin makes of a mark — its
//! length, a part of it, another case — is not what it made of the value, so a difference in a call where the plugin
//! got a mark, or in a value with a mark, is `not-comparable`, not a difference of the plugin. A withheld argument
//! is not compared; a marked one is compared by its keyed fingerprint.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use serde_json::{Map, Value as Json, json};
use webcyclone_core::{ErrorCode, api::errors::ApiError};

use super::read::{Answer, Called, Reading, Recorded};
use crate::{
    lock,
    recording::{
        Args, Clock,
        functions::{Class, Function, Kind},
        json::{FromJson, Zero},
        marks::{MARK, hmac, walk},
        places::{Places, strings},
    },
};

/// The kind of a difference between a replay and its recording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DifferenceKind {
    /// The plugin answered a call into it with another value or another error.
    OtherAnswer,
    /// It called a service the recording has here with other arguments.
    OtherArguments,
    /// It called a service where the recording has no such call.
    ExtraCall,
    /// It did not make a call of a service the recording has.
    MissingCall,
    /// It made a recorded call later than calls the recording has after it.
    OutOfOrder,
    /// It got a value the recording keeps out (AG-10), a mark instead: what it made of it cannot be compared.
    NotComparable,
    /// The replay stopped here: the rest of the recording was not replayed.
    Stopped,
}

impl DifferenceKind {
    /// As the control API and a person read it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OtherAnswer => "other-answer",
            Self::OtherArguments => "other-arguments",
            Self::ExtraCall => "extra-call",
            Self::MissingCall => "missing-call",
            Self::OutOfOrder => "out-of-order",
            Self::NotComparable => "not-comparable",
            Self::Stopped => "stopped",
        }
    }

    /// Whether it fails the test: one that is not comparable does not.
    pub fn fails(self) -> bool {
        self != Self::NotComparable
    }
}

/// Where the plugin did something other than its recording has.
#[derive(Clone, Debug, PartialEq)]
pub struct Difference {
    pub kind: DifferenceKind,
    /// `recordings/greet.json:14: calls[3] command-handler.run acme.hello.greet, host[2] notifications.show`.
    pub place: String,
    /// The number of the call into the plugin in `calls`, from 0.
    pub call: u32,
    /// The number of the call of a service in its `host`, from 0, when the difference is one.
    pub host: Option<u32>,
    /// The line of the file where the call begins, from 1.
    pub line: Option<u32>,
    /// What the recording has; none for a call it does not have.
    pub expected: Option<Json>,
    /// What the plugin did; none for a call it did not make.
    pub found: Option<Json>,
    pub message: String,
    pub fix: String,
}

impl Difference {
    /// The same with each text of `expected` and `found` longer than `longest` bytes cut, `…` at its end: the file of
    /// the recording has them whole.
    pub fn with_texts_cut(mut self, longest: usize) -> Self {
        for value in [&mut self.expected, &mut self.found].into_iter().flatten() {
            strings(value, &mut |text| {
                if text.len() > longest {
                    let mut end = longest;
                    while !text.is_char_boundary(end) {
                        end -= 1;
                    }
                    text.truncate(end);
                    text.push('…');
                }
            });
        }
        self
    }

    /// About the bytes it takes in an answer.
    pub fn size(&self) -> usize {
        let value =
            |value: &Option<Json>| value.as_ref().map_or(0, |value| value.to_string().len());
        self.place.len()
            + self.message.len()
            + self.fix.len()
            + value(&self.expected)
            + value(&self.found)
            + 64
    }
}

/// The state of a recorded call into the plugin at the replay.
#[derive(Default)]
struct Played {
    /// Which of its calls of services were matched.
    used: Vec<bool>,
    /// After the last one matched in order.
    cursor: usize,
    /// The marks the plugin got in this call.
    marks: Vec<String>,
    /// How many readings of each clock were given.
    given: [usize; 2],
    /// Its answer came; its missing calls were said.
    ended: bool,
}

/// The answer of a recorded call of a service that a later call into the plugin began during: held until that call
/// began, so that the calls run at the replay as they ran when they were recorded.
struct Gate {
    /// Closed when it is let go.
    open: async_channel::Sender<()>,
    shut: async_channel::Receiver<()>,
    /// The plugin made the call and waits for its answer.
    reached: bool,
    /// The calls into the plugin that began during it: it is let go when each has ended or waits for a service.
    users: Vec<usize>,
}

#[derive(Default)]
struct State {
    played: Vec<Played>,
    /// The call into the plugin being started now.
    dispatching: Option<usize>,
    /// What ends each call into the plugin that waits for a call of a service the recording has as cancelled.
    cuts: BTreeMap<usize, async_channel::Sender<()>>,
    /// By the recorded call into the plugin and the number of its call of a service.
    gates: BTreeMap<(usize, usize), Gate>,
    /// The recorded calls into the plugin that ended or wait for a service: other code of the plugin may run.
    yielded: std::collections::BTreeSet<usize>,
    /// The recorded call of each call of each instance.
    by_call: BTreeMap<(u32, u64), usize>,
    instances: u32,
    /// The call whose code runs, as the instance said.
    current: (u32, u64),
    /// The last reading of each clock, and when it was given: past the readings a call has, the clock goes on from
    /// there by the time that passed.
    last: [u64; 2],
    given_at: [Option<std::time::Instant>; 2],
    differences: Vec<Difference>,
}

/// One replay of one recording.
pub(crate) struct Player {
    recorded: Arc<Recorded>,
    places: Places,
    /// The key of the fingerprints of the installation: a marked argument is compared by it.
    key: [u8; 32],
    state: Mutex<State>,
    /// A signal for each gate the plugin reaches.
    reached: (async_channel::Sender<()>, async_channel::Receiver<()>),
}

impl Player {
    pub(crate) fn new(recorded: Arc<Recorded>, places: Places, key: [u8; 32]) -> Arc<Self> {
        let played = recorded
            .entries
            .iter()
            .map(|entry| Played {
                used: vec![false; entry.host.len()],
                ..Played::default()
            })
            .collect();
        // Only a call that waits can be held: one that does not answers before the plugin goes on.
        let mut gates: BTreeMap<(usize, usize), Gate> = BTreeMap::new();
        for (index, entry) in recorded.entries.iter().enumerate() {
            for &(call, host) in &entry.during {
                let waits = recorded
                    .entries
                    .get(call)
                    .and_then(|call| call.host.get(host))
                    .is_some_and(|service| service.function.is_async);
                if waits {
                    let gate = gates.entry((call, host)).or_insert_with(|| {
                        let (open, shut) = async_channel::bounded(1);
                        Gate {
                            open,
                            shut,
                            reached: false,
                            users: Vec::new(),
                        }
                    });
                    gate.users.push(index);
                }
            }
        }
        Arc::new(Self {
            recorded,
            places,
            key,
            state: Mutex::new(State {
                played,
                gates,
                ..State::default()
            }),
            reached: async_channel::unbounded(),
        })
    }

    pub(crate) fn places(&self) -> &Places {
        &self.places
    }

    /// The call into the plugin at `entry` is being started: the channel is closed when it is to end where it ended
    /// when it was recorded.
    pub(crate) fn dispatching(&self, entry: usize) -> async_channel::Receiver<()> {
        let (sender, receiver) = async_channel::bounded(1);
        let mut state = lock(&self.state);
        state.dispatching = Some(entry);
        state.cuts.insert(entry, sender);
        // The marks the plugin gets as arguments: what a person typed into its window.
        let mut args = self.recorded.entries[entry].args.clone();
        let mut marks = Vec::new();
        collect_marks(&mut args, &mut marks);
        state.played[entry].marks.extend(marks);
        receiver
    }

    /// The entry being dispatched: what the bridge puts the call it starts with.
    pub(crate) fn dispatched(&self) -> Option<usize> {
        lock(&self.state).dispatching
    }

    /// A new instance: its number.
    pub(crate) fn instance(&self) -> u32 {
        let mut state = lock(&self.state);
        state.instances += 1;
        state.instances
    }

    /// The call `call` of `instance` is the recorded call `entry`: it begins now.
    pub(crate) fn place(&self, entry: usize, instance: u32, call: u64) {
        lock(&self.state).by_call.insert((instance, call), entry);
    }

    /// The recorded call `entry` ended, or waits for a service: other code of the plugin may run now. A held answer
    /// goes once every call that began during it got so far — as the answer came when they were recorded.
    fn yields(state: &mut State, entry: usize) {
        state.yielded.insert(entry);
        let yielded = &state.yielded;
        for gate in state.gates.values() {
            if gate.users.iter().all(|user| yielded.contains(user)) {
                gate.open.close();
            }
        }
    }

    /// The instance says the code of `call` runs.
    pub(crate) fn runs(&self, instance: u32, call: u64) {
        lock(&self.state).current = (instance, call);
    }

    /// The recorded call of the code that runs: by the call the instance said, else the one being dispatched.
    fn entry_of(state: &State, instance: u32, call: Option<u64>) -> Option<usize> {
        let known = call.and_then(|call| state.by_call.get(&(instance, call)).copied());
        known.or(state.dispatching)
    }

    /// The plugin calls a service: what the recording answers.
    pub(crate) fn service(
        self: &Arc<Self>,
        instance: u32,
        call: Option<u64>,
        function: &'static str,
        args: Args,
    ) -> Given {
        let mut args = object(args);
        self.places.hide_all(&mut args);
        let mut state = lock(&self.state);
        let Some(entry) = Self::entry_of(&state, instance, call) else {
            return Given::missing(function);
        };
        let recorded = &self.recorded.entries[entry];
        let comparable = |index: usize| -> bool {
            let service = &recorded.host[index];
            service.function.name == function
                && self.comparable_args(service.function, &service.args, &args)
        };
        let played = &state.played[entry];
        let unused: Vec<usize> = (0..recorded.host.len())
            .filter(|index| !played.used[*index])
            .collect();
        let cursor = played.cursor;
        let concurrent = unused
            .iter()
            .copied()
            .find(|&index| recorded.host[index].concurrent && comparable(index));
        let ahead = unused
            .iter()
            .copied()
            .find(|&index| index >= cursor && comparable(index));
        let behind = unused
            .iter()
            .copied()
            .find(|&index| index < cursor && comparable(index));
        // The same function with other arguments is that call changed only where it was expected next — the next one in
        // order, or one of those that run at once; elsewhere it is a call the recording does not have, and the recorded
        // one stays for a call that comes later.
        let same_function = |index: &usize| recorded.host[*index].function.name == function;
        let next = unused.iter().copied().find(|&index| index >= cursor);
        let near = next.filter(same_function).or_else(|| {
            unused
                .iter()
                .copied()
                .find(|&index| recorded.host[index].concurrent && same_function(&index))
        });
        let exact = concurrent.or(ahead).or(behind);
        let Some(index) = exact.or(near) else {
            let difference = self.difference(
                &state,
                DifferenceKind::ExtraCall,
                entry,
                None,
                None,
                Some(json!({ "fn": function, "args": args })),
                format!("the plugin calls {function}, which it did not call here when it was recorded"),
                format!(
                    "if the call is right, add it with its answer to calls[{entry}].host, or record the scenario \
                     again; else find why the plugin makes it"
                ),
            );
            state.differences.push(difference);
            return Given::missing(function);
        };
        let service = &recorded.host[index];
        if exact.is_none() {
            let difference = self.difference(
                &state,
                DifferenceKind::OtherArguments,
                entry,
                Some(index),
                Some(service.args.clone()),
                Some(args.clone()),
                format!("the plugin calls {function} with other arguments"),
                format!(
                    "if the new arguments are right, write them into calls[{entry}].host[{index}].args, or record \
                     the scenario again; else change the plugin"
                ),
            );
            state.differences.push(difference);
        } else if exact == behind && !service.concurrent {
            let difference = self.difference(
                &state,
                DifferenceKind::OutOfOrder,
                entry,
                Some(index),
                None,
                Some(json!({ "fn": function, "args": args })),
                format!("the plugin calls {function} later than it did when it was recorded"),
                format!(
                    "if the new order is right, move calls[{entry}].host[{index}] to its new place, or record the \
                     scenario again; else change the plugin"
                ),
            );
            state.differences.push(difference);
        }
        let played = &mut state.played[entry];
        played.used[index] = true;
        if !service.concurrent {
            played.cursor = played.cursor.max(index + 1);
        }
        // A later call into the plugin began while this one waited for it: it waits until that one began.
        let gate = state.gates.get_mut(&(entry, index)).and_then(|gate| {
            let held = !gate.open.is_closed();
            gate.reached = true;
            held.then(|| gate.shut.clone())
        });
        if gate.is_some() {
            let _ = self.reached.0.try_send(());
        }
        if service.function.is_async {
            Self::yields(&mut state, entry);
        }
        match &service.answer {
            Answer::Given(answer) => {
                let mut answer = answer.clone();
                let mut marks = Vec::new();
                collect_marks(&mut answer, &mut marks);
                state.played[entry].marks.extend(marks);
                self.places.show_all(&mut answer);
                Given {
                    function,
                    answer: Some(answer),
                    gate,
                    cut: None,
                    waits: false,
                }
            }
            // The plugin stopped waiting for it when it was recorded, or it was in flight when the recording ended: it
            // never answers now. The call into the plugin is ended there when it ended there then — the call of the
            // service was cancelled, or the call into the plugin has no answer either.
            Answer::Cancelled | Answer::Unanswered => {
                let ends = service.answer == Answer::Cancelled
                    || !matches!(recorded.answer, Answer::Given(_));
                Given {
                    function,
                    answer: None,
                    gate,
                    cut: ends.then(|| (self.clone(), entry)),
                    waits: true,
                }
            }
        }
    }

    /// The arguments as they are compared: a withheld value is not (the recording does not have it), a marked one
    /// by its fingerprint (AG-10).
    fn comparable_args(&self, function: &Function, recorded: &Json, got: &Json) -> bool {
        if function.class == Class::Whole || function.kind == Some(Kind::Typed) {
            return recorded == got;
        }
        let mut recorded = json!({ "args": recorded });
        let mut got = json!({ "args": got });
        for part in function
            .parts
            .iter()
            .filter(|part| part.starts_with("args."))
        {
            let keys: Vec<&str> = part.split('.').collect();
            let none = Default::default();
            let mut marks = Vec::new();
            walk(&mut recorded, &keys, &none, &mut marks);
            let marks: Vec<String> = marks.into_iter().map(|mark| mark.clone()).collect();
            let mut values = Vec::new();
            walk(&mut got, &keys, &none, &mut values);
            for (value, mark) in values.into_iter().zip(marks.iter()) {
                *value = match function.class {
                    Class::Withheld => mark.clone(),
                    _ if *value == *mark => mark.clone(),
                    _ => {
                        let fingerprint = hmac(&self.key, value.as_bytes());
                        match mark.contains(&fingerprint[..16]) {
                            true => mark.clone(),
                            false => value.clone(),
                        }
                    }
                };
            }
        }
        recorded == got
    }

    /// The call into the plugin at `entry` answered `answer` (as a recording keeps it): compared with the recorded
    /// one, unless that one was cancelled or never came. Then the calls it did not make are missing — the ones made
    /// after its answer only at the end of the replay.
    pub(crate) fn answered(&self, entry: usize, answer: Option<Json>) {
        let recorded = &self.recorded.entries[entry];
        let mut state = lock(&self.state);
        if let (Answer::Given(expected), Some(mut answer)) = (&recorded.answer, answer) {
            self.places.hide_all(&mut answer);
            if comparable(expected) != comparable(&answer) {
                let difference = self.difference(
                    &state,
                    DifferenceKind::OtherAnswer,
                    entry,
                    None,
                    Some(expected.clone()),
                    Some(answer),
                    "the plugin answers the call differently".to_owned(),
                    format!(
                        "if the new answer is right, write it into calls[{entry}].answer, or record the scenario \
                         again; else change the plugin"
                    ),
                );
                state.differences.push(difference);
            }
        }
        state.played[entry].ended = true;
        Self::yields(&mut state, entry);
        self.missing(&mut state, entry, false);
    }

    /// The calls of services of `entry` the plugin did not make; `late`: also the ones the recording has after the
    /// answer of the call.
    fn missing(&self, state: &mut State, entry: usize, late: bool) {
        let recorded = &self.recorded.entries[entry];
        let mut found = Vec::new();
        for (index, service) in recorded.host.iter().enumerate() {
            if state.played[entry].used[index] || service.late != late {
                continue;
            }
            state.played[entry].used[index] = true;
            found.push(self.difference(
                state,
                DifferenceKind::MissingCall,
                entry,
                Some(index),
                Some(json!({ "fn": service.function.name, "args": service.args })),
                None,
                format!(
                    "the plugin did not call {} as it did when it was recorded",
                    service.function.name
                ),
                format!(
                    "if the plugin is right not to call it now, remove calls[{entry}].host[{index}]; else find why \
                     the plugin does not call it"
                ),
            ));
        }
        state.differences.extend(found);
    }

    /// The replay ended: the calls of services the recording has after the answers of their calls, which never
    /// came, of every call that was replayed.
    pub(crate) fn finish(&self) {
        let mut state = lock(&self.state);
        for entry in 0..self.recorded.entries.len() {
            if state.played[entry].ended {
                self.missing(&mut state, entry, true);
            }
        }
    }

    /// The replay stops at `entry`: why, and what to do.
    pub(crate) fn stop(&self, entry: usize, message: String, fix: String) {
        let mut state = lock(&self.state);
        let difference = self.difference(
            &state,
            DifferenceKind::Stopped,
            entry,
            None,
            None,
            None,
            message,
            fix,
        );
        state.differences.push(difference);
    }

    /// A difference at `entry` and maybe a call of a service of it; one in a call where the plugin got a mark, or
    /// with a mark in a value, cannot be compared.
    #[allow(clippy::too_many_arguments)]
    fn difference(
        &self,
        state: &State,
        kind: DifferenceKind,
        entry: usize,
        host: Option<usize>,
        expected: Option<Json>,
        found: Option<Json>,
        message: String,
        fix: String,
    ) -> Difference {
        let recorded = &self.recorded.entries[entry];
        let line = match host {
            Some(host) => recorded.host.get(host).and_then(|service| service.line),
            None => recorded.line,
        };
        let mut place = match line {
            Some(line) => format!(
                "{}:{line}: calls[{entry}] {}",
                self.recorded.file, recorded.name
            ),
            None => format!("{}: calls[{entry}] {}", self.recorded.file, recorded.name),
        };
        if let Some(command) = recorded.args.get("command").and_then(Json::as_str)
            && matches!(recorded.called, Called::Handler(_))
        {
            place.push(' ');
            place.push_str(command);
        }
        if let Some(host) = host
            && let Some(service) = recorded.host.get(host)
        {
            place.push_str(&format!(", host[{host}] {}", service.function.name));
        }
        let marks = &state.played[entry].marks;
        let has_mark = |value: &Option<Json>| {
            value
                .as_ref()
                .is_some_and(|value| value.to_string().contains(MARK))
        };
        let (kind, message, fix) = if kind != DifferenceKind::Stopped
            && (!marks.is_empty() || has_mark(&expected) || has_mark(&found))
        {
            let got = match marks.is_empty() {
                true => "a value of it has a mark".to_owned(),
                false => format!(
                    "the plugin got marks instead of values in this call ({})",
                    marks.join(", ")
                ),
            };
            (
                DifferenceKind::NotComparable,
                format!(
                    "{message} ({}); {got}: the recording keeps the values out (AG-10), so what the plugin made of \
                     them cannot be compared",
                    kind.as_str()
                ),
                format!(
                    "to check it, put a value for the test in place of each mark in calls[{entry}] and wherever the \
                     plugin sent it on"
                ),
            )
        } else {
            (kind, message, fix)
        };
        Difference {
            kind,
            place,
            call: u32::try_from(entry).unwrap_or(u32::MAX),
            host: host.and_then(|host| u32::try_from(host).ok()),
            line,
            expected,
            found,
            message,
            fix,
        }
    }

    /// The call into the plugin at `entry` waits for a service the recording has as cancelled: it ends here.
    fn cut(&self, entry: usize) {
        if let Some(cut) = lock(&self.state).cuts.remove(&entry) {
            cut.close();
        }
    }

    /// The call into the plugin at `entry` is to begin, and the calls in flight now that were not in flight when it
    /// began (`during`) end before it. Their held answers go when the calls that began during them yield; one that a
    /// call after `entry` waits for — a recording that does not agree with itself — goes now, or nothing would end.
    pub(crate) fn release_for(
        &self,
        entry: usize,
        during: &[(usize, usize)],
        in_flight: &std::collections::BTreeSet<usize>,
    ) {
        let state = lock(&self.state);
        for ((call, _), gate) in &state.gates {
            let ends_first =
                in_flight.contains(call) && !during.iter().any(|(flying, _)| flying == call);
            if ends_first && gate.users.iter().any(|user| *user >= entry) {
                gate.open.close();
            }
        }
    }

    /// Every held answer goes.
    pub(crate) fn release_all(&self) {
        let state = lock(&self.state);
        for gate in state.gates.values() {
            gate.open.close();
        }
    }

    /// Whether the call `entry` waits at its call of a service `host` — or cannot be held there: a call that does
    /// not wait, a number past its calls (it was in flight waiting for no service): then the next call begins as it
    /// may.
    pub(crate) fn waits_at(&self, entry: usize, host: usize) -> bool {
        let state = lock(&self.state);
        state
            .gates
            .get(&(entry, host))
            .is_none_or(|gate| gate.reached)
    }

    /// The call into the plugin at `entry` starts in the bridge now: what it records is its own.
    pub(crate) fn starts(&self, entry: usize) {
        lock(&self.state).dispatching = Some(entry);
    }

    /// A signal each time the plugin reaches a held answer.
    pub(crate) fn reaching(&self) -> async_channel::Receiver<()> {
        self.reached.1.clone()
    }

    pub(crate) fn differences(&self) -> Vec<Difference> {
        lock(&self.state).differences.clone()
    }

    /// How many differences fail the test so far.
    pub(crate) fn failing(&self) -> usize {
        let state = lock(&self.state);
        state
            .differences
            .iter()
            .filter(|difference| difference.kind.fails())
            .count()
    }

    /// The next reading of a clock by the code that runs; past the recorded ones, the clock goes on as it does in the
    /// work of the plugin: the last reading and the time since it was given, in the unit of the clock. A clock that
    /// stood still past the recording would tell the code that it is replayed, and a version in Rust could do in its
    /// work what no replay sees (review A of stage 6, finding 1).
    fn reading(&self, clock: Reading) -> u64 {
        let mut state = lock(&self.state);
        let slot = match clock {
            Reading::Wall => 0,
            Reading::Monotonic => 1,
        };
        let (instance, call) = state.current;
        let entry = Self::entry_of(&state, instance, (call != 0).then_some(call));
        let recorded = entry.and_then(|entry| {
            let given = state.played[entry].given[slot];
            let readings = self.recorded.entries[entry].time.iter();
            let mut of_clock = readings.filter(|(kind, _)| *kind == clock);
            let value = of_clock.nth(given).map(|(_, value)| *value);
            state.played[entry].given[slot] += 1;
            value
        });
        let value = recorded.unwrap_or_else(|| {
            let passed = state.given_at[slot].map_or(std::time::Duration::ZERO, |at| at.elapsed());
            let passed = match clock {
                Reading::Wall => passed.as_micros(),
                Reading::Monotonic => passed.as_nanos(),
            };
            state.last[slot].saturating_add(u64::try_from(passed).unwrap_or(u64::MAX))
        });
        state.last[slot] = value;
        state.given_at[slot] = Some(std::time::Instant::now());
        value
    }
}

impl Clock for Player {
    fn wall(&self) -> Duration {
        Duration::from_micros(self.reading(Reading::Wall))
    }

    fn monotonic(&self) -> u64 {
        self.reading(Reading::Monotonic)
    }

    fn seed(&self) -> Vec<u8> {
        self.recorded.seed.clone()
    }
}

/// What a replay gives the plugin for a call of a service: the recorded answer, none when the recording has no such
/// call, or a wait that never ends for a call the recording has as cancelled.
pub(crate) struct Given {
    function: &'static str,
    answer: Option<Json>,
    /// Closed when the answer may come.
    gate: Option<async_channel::Receiver<()>>,
    /// The call into the plugin to end when the plugin waits for this one.
    cut: Option<(Arc<Player>, usize)>,
    /// It never answers.
    waits: bool,
}

impl Given {
    fn missing(function: &'static str) -> Self {
        Self {
            function,
            answer: None,
            gate: None,
            cut: None,
            waits: false,
        }
    }

    /// The answer of a function with an error: the recorded one, else `replay.not-recorded`.
    pub(crate) fn result<T: FromJson>(self) -> Result<T, ApiError> {
        match self.answer {
            Some(answer) => Result::<T, ApiError>::from_json(&answer, "answer")
                .unwrap_or_else(|problem| Err(not_recorded(self.function, Some(&problem)))),
            None => Err(not_recorded(self.function, None)),
        }
    }

    /// The answer of a function without an error: the recorded one, else an empty value.
    pub(crate) fn value<T: FromJson + Zero>(self) -> T {
        self.answer
            .and_then(|answer| T::from_json(&answer, "answer").ok())
            .unwrap_or_else(T::zero)
    }

    pub(crate) async fn wait_result<T: FromJson>(self) -> Result<T, ApiError> {
        self.wait().await;
        self.result()
    }

    pub(crate) async fn wait_value<T: FromJson + Zero>(self) -> T {
        self.wait().await;
        self.value()
    }

    /// Until the calls into the plugin that began during this one began; a call the recording has as cancelled: the
    /// call into the plugin is ended where it was, and this never answers.
    async fn wait(&self) {
        if let Some(gate) = &self.gate {
            let _ = gate.recv().await;
        }
        if let Some((player, entry)) = &self.cut {
            player.cut(*entry);
        }
        if self.waits {
            std::future::pending::<()>().await;
        }
    }
}

/// The error of a call of a service the recording does not have.
fn not_recorded(function: &str, problem: Option<&str>) -> ApiError {
    let message = match problem {
        Some(problem) => {
            format!("the recorded answer of {function} is not a value of its type: {problem}")
        }
        None => format!("the recording has no such call of {function} here"),
    };
    ErrorCode::ReplayNotRecorded.error(
        format!("replay, {function}"),
        message,
        "a call of a service the recording has",
        "this is a replay of a recording: add the call with its answer to the recording, or record again",
    )
}

/// What the plugin did, as it is compared: an error without its place and its source, which are of the code of this
/// run (a line of JavaScript, the id of the plugin); an error of the engine or of the host (`plugin.*`, `call.*`,
/// `replay.*`) by its code only, whose message says what the engine saw.
pub(crate) fn comparable(value: &Json) -> Json {
    match value {
        Json::Object(map) if map.len() == 1 && map.contains_key("error") => {
            let error = &map["error"];
            let code = error.get("code").and_then(Json::as_str).unwrap_or_default();
            let mut kept = Map::new();
            kept.insert("code".into(), Json::String(code.to_owned()));
            let of_engine = ["plugin.", "call.", "replay."]
                .iter()
                .any(|prefix| code.starts_with(prefix));
            if !of_engine {
                for key in ["message", "expected", "fix"] {
                    if let Some(text) = error.get(key) {
                        kept.insert(key.into(), text.clone());
                    }
                }
            }
            json!({ "error": Json::Object(kept) })
        }
        Json::Object(map) => Json::Object(
            map.iter()
                .map(|(key, value)| (key.clone(), comparable(value)))
                .collect(),
        ),
        Json::Array(items) => Json::Array(items.iter().map(comparable).collect()),
        other => other.clone(),
    }
}

/// The marks in a value: what a recording keeps out, which the plugin gets instead (AG-10).
fn collect_marks(value: &mut Json, marks: &mut Vec<String>) {
    strings(value, &mut |text| {
        if text.contains(MARK) && !marks.contains(text) {
            marks.push(text.clone());
        }
    });
}

fn object(args: Args) -> Json {
    Json::Object(
        args.into_iter()
            .filter(|(_, value)| !value.is_null())
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    )
}

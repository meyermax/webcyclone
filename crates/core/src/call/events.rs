//! The events of a plugin: in order, one at a time.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use crate::{lock, registry::PluginRecord};

/// The events of one plugin. The next one starts when nothing is left of the handler of the last one:
/// it returned or, after its time was up, it was dropped. A handler that blocks its thread does
/// neither, so the events after it wait without a thread and, when it is too long, are refused.
#[derive(Default)]
pub(crate) struct Events(Mutex<State>);

#[derive(Default)]
struct State {
    waiting: VecDeque<Box<dyn Event>>,
    /// The number of the event whose turn it is.
    current: Option<u64>,
    last: u64,
    /// The one whose turn it is takes too long.
    is_stuck: bool,
    is_starting: bool,
    /// The plugin is removed.
    is_closed: bool,
}

/// An event that is not started yet.
pub(crate) trait Event: Send {
    fn start(self: Box<Self>, turn: Turn);
    fn refuse(self: Box<Self>, why: Refusal);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    Removed,
    Stuck,
}

/// The turn of an event. Dropping it starts the next one.
pub(crate) struct Turn {
    record: Arc<PluginRecord>,
    number: u64,
}

/// The events that were waiting when their plugin was removed.
pub(crate) struct Closed(VecDeque<Box<dyn Event>>);

impl Events {
    pub(super) fn add(record: &Arc<PluginRecord>, event: Box<dyn Event>) {
        let mut state = lock(&record.events.0);
        let refusal = match (state.is_closed, state.is_stuck) {
            (true, _) => Some(Refusal::Removed),
            (false, true) => Some(Refusal::Stuck),
            (false, false) => None,
        };
        match refusal {
            Some(why) => {
                drop(state);
                event.refuse(why);
            }
            None => {
                state.waiting.push_back(event);
                drop(state);
                Self::start_next(record);
            }
        }
    }

    fn start_next(record: &Arc<PluginRecord>) {
        loop {
            let mut state = lock(&record.events.0);
            // Starting an event may end it too: whoever is starting goes on with the next one.
            if state.is_starting || state.current.is_some() {
                return;
            }
            let Some(event) = state.waiting.pop_front() else {
                return;
            };
            state.last += 1;
            state.current = Some(state.last);
            state.is_starting = true;
            let turn = Turn {
                record: record.clone(),
                number: state.last,
            };
            drop(state);
            event.start(turn);
            lock(&record.events.0).is_starting = false;
        }
    }

    /// Refuses the events after the one with this number if it still has its turn.
    pub(super) fn give_up(&self, number: u64) {
        let mut state = lock(&self.0);
        if state.current != Some(number) {
            return;
        }
        state.is_stuck = true;
        let waiting = std::mem::take(&mut state.waiting);
        drop(state);
        for event in waiting {
            event.refuse(Refusal::Stuck);
        }
    }

    /// The plugin is removed: nothing starts from now on. Dropping the result ends what was waiting;
    /// it wakes tasks.
    pub(crate) fn close(&self) -> Closed {
        let mut state = lock(&self.0);
        state.is_closed = true;
        Closed(std::mem::take(&mut state.waiting))
    }

    pub(super) fn is_closed(&self) -> bool {
        lock(&self.0).is_closed
    }
}

impl Turn {
    pub(super) fn number(&self) -> u64 {
        self.number
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut state = lock(&self.record.events.0);
        state.current = None;
        state.is_stuck = false;
        drop(state);
        Events::start_next(&self.record);
    }
}

impl Drop for Closed {
    fn drop(&mut self) {
        for event in self.0.drain(..) {
            event.refuse(Refusal::Removed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::settings::Setting,
        point::TrustLevel,
        registry::Registry,
        testing::{plugin, setting},
    };

    /// What happened to the events, and the turns of the ones that were started.
    #[derive(Clone, Default)]
    struct Log(Arc<Mutex<(Vec<String>, Vec<Turn>)>>);

    struct Logged(&'static str, Log);

    impl Event for Logged {
        fn start(self: Box<Self>, turn: Turn) {
            let mut log = lock(&self.1.0);
            log.0.push(format!("{} started", self.0));
            log.1.push(turn);
        }

        fn refuse(self: Box<Self>, why: Refusal) {
            let what = format!("{} {why:?}", self.0);
            lock(&self.1.0).0.push(what);
        }
    }

    impl Log {
        fn add(&self, record: &Arc<PluginRecord>, event: &'static str) {
            Events::add(record, Box::new(Logged(event, self.clone())));
        }

        fn take(&self) -> Vec<String> {
            std::mem::take(&mut lock(&self.0).0)
        }

        /// The turn of the event that was started first.
        fn turn(&self) -> Turn {
            lock(&self.0).1.remove(0)
        }
    }

    fn record() -> Arc<PluginRecord> {
        let registry = Registry::new();
        let plugin = plugin("a", vec![setting("a.setting", 1).into()]);
        registry.register(plugin, TrustLevel::BuiltIn).unwrap();
        registry.look_up::<Setting>("a.setting").unwrap().record
    }

    #[test]
    fn ar4_an_event_starts_when_the_turn_of_the_last_one_is_over() {
        let (record, log) = (record(), Log::default());
        for event in ["first", "second", "third"] {
            log.add(&record, event);
        }
        assert_eq!(log.take(), ["first started"]);
        drop(log.turn());
        assert_eq!(log.take(), ["second started"]);
        drop(log.turn());
        assert_eq!(log.take(), ["third started"]);
        drop(log.turn());
        log.add(&record, "fourth");
        assert_eq!(log.take(), ["fourth started"]);
    }

    /// It is too late to give up an event that is over: there is another one now.
    #[test]
    fn rel1_giving_up_an_event_refuses_the_ones_behind_it() {
        let (record, log) = (record(), Log::default());
        for event in ["first", "second", "third"] {
            log.add(&record, event);
        }
        let first = log.turn();
        let number = first.number();
        drop(first);
        record.events.give_up(number);
        log.add(&record, "fourth");
        assert_eq!(log.take(), ["first started", "second started"]);

        let second = log.turn();
        record.events.give_up(second.number());
        assert_eq!(log.take(), ["third Stuck", "fourth Stuck"]);
        log.add(&record, "fifth");
        assert_eq!(log.take(), ["fifth Stuck"]);
        drop(second);
        log.add(&record, "sixth");
        assert_eq!(log.take(), ["sixth started"]);
    }

    #[test]
    fn ar3_the_events_of_a_removed_plugin_are_refused() {
        let (record, log) = (record(), Log::default());
        for event in ["first", "second"] {
            log.add(&record, event);
        }
        let waiting = record.events.close();
        assert_eq!(log.take(), ["first started"]);
        drop(waiting);
        assert_eq!(log.take(), ["second Removed"]);
        log.add(&record, "third");
        assert_eq!(log.take(), ["third Removed"]);
        record.events.give_up(1);
        log.add(&record, "fourth");
        drop(log.turn());
        assert_eq!(log.take(), ["fourth Removed"]);
    }
}

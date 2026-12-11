//! One start of a heavy program at a time in the whole process, and only for a project on the screen (NAV-1, REL-1,
//! AR-4; docs/decisions/0119). A language server reads the files of its project and the types of its packages when it
//! starts: four of them at once, for the projects of the last run, kept the machine and its agent of protection busy
//! for minutes (docs/decisions/0113). A running background task takes the turn before such a start
//! (`background.take-turn`); the application says which projects are on the screen and which one is active.
//!
//! The rules, the same for every task of every project:
//!
//! - one task of the process holds the turn at a time;
//! - a task may get it while its project is on the screen, or once somebody waits for what it starts (`want-turn`,
//!   [`ProjectTurns::want_all`]); a task of a project that is not on the screen keeps no place;
//! - the one of the active project first, then the others in the order they became able to get it;
//! - the turn ends when its [`Turn`] is dropped — `end-turn`, the end of the task, its plugin or its project gone —,
//!   or after [`TURN_LIMIT`], whatever the task does: one taken and never given back cannot be;
//! - nothing runs while nobody holds the turn: the timer of the limit lives as long as the turn and no longer.

use std::{
    collections::BTreeMap,
    future::poll_fn,
    pin::Pin,
    sync::{Arc, Mutex, Weak},
    task::{Context, Poll, Waker},
    time::Duration,
};

use futures_lite::future;

use crate::{lock, runtime::Runtime};

/// How long a task holds the turn at most: then the next one starts, whether the first is over or not. Half of the
/// minute in which a language server has to answer `initialize` (docs/decisions/0025), so that a server that says
/// nothing does not keep the others waiting until it is killed; longer than the start of TypeScript 7 on the big
/// project of the benchmark (docs/decisions/0119).
pub const TURN_LIMIT: Duration = Duration::from_secs(30);

/// The turns of the process: one for it, a [`ProjectTurns`] for each project. A clone is the same queue.
#[derive(Clone)]
pub struct Turns(Arc<Shared>);

struct Shared {
    runtime: Arc<dyn Runtime>,
    limit: Duration,
    queue: Mutex<Queue>,
}

#[derive(Default)]
struct Queue {
    /// The numbers of projects, tickets, turns and arrivals.
    last: u64,
    projects: BTreeMap<u64, Place>,
    tickets: BTreeMap<u64, Ticket>,
    holder: Option<Holder>,
    /// Who waits for a project to have nothing that waits for the turn or holds it.
    settling: Vec<Waker>,
}

/// What the application said of a project.
struct Place {
    shown: bool,
    active: bool,
}

/// A task that waits for the turn.
struct Ticket {
    project: u64,
    /// Somebody waits for what it starts: its turn comes as if its project were on the screen.
    wanted: bool,
    /// Since when it may get the turn; `None` while it may not.
    since: Option<u64>,
    waker: Option<Waker>,
    /// The turn it got, until its future takes it.
    given: Option<u64>,
}

struct Holder {
    turn: u64,
    project: u64,
    /// Dropped with the holder: the timer of the limit ends then.
    _limit: async_channel::Sender<()>,
}

impl Turns {
    pub fn new(runtime: Arc<dyn Runtime>) -> Self {
        Self::with_limit(runtime, TURN_LIMIT)
    }

    /// With another limit, for the tests.
    pub fn with_limit(runtime: Arc<dyn Runtime>, limit: Duration) -> Self {
        Self(Arc::new(Shared {
            runtime,
            limit,
            queue: Mutex::default(),
        }))
    }

    /// A project of the process, on the screen as `shown` says until the application says otherwise.
    pub fn of_project(&self, shown: bool) -> ProjectTurns {
        let project = {
            let mut queue = lock(&self.0.queue);
            queue.last += 1;
            let project = queue.last;
            queue.projects.insert(
                project,
                Place {
                    shown,
                    active: false,
                },
            );
            project
        };
        ProjectTurns(Arc::new(Handle {
            turns: self.clone(),
            project,
        }))
    }

    /// Whether a task holds the turn now.
    pub fn is_held(&self) -> bool {
        lock(&self.0.queue).holder.is_some()
    }

    /// Changes the queue and gives the turn if it is free.
    fn change(&self, change: impl FnOnce(&mut Queue)) {
        let mut queue = lock(&self.0.queue);
        change(&mut queue);
        self.settle(&mut queue);
    }

    /// The arrivals of the tickets that may get the turn now, the turn to the first of them, and the news to whoever
    /// waits for a project to settle. Under the lock: the runtime only queues what is spawned and woken.
    fn settle(&self, queue: &mut Queue) {
        let mut arriving: Vec<u64> = Vec::new();
        for (number, ticket) in &mut queue.tickets {
            if ticket.given.is_some() {
                continue;
            }
            let place = queue.projects.get(&ticket.project);
            let may = place.is_some_and(|place| place.shown || ticket.wanted);
            match (may, ticket.since) {
                (true, None) => arriving.push(*number),
                (false, Some(_)) => ticket.since = None,
                _ => {}
            }
        }
        for number in arriving {
            queue.last += 1;
            let since = queue.last;
            if let Some(ticket) = queue.tickets.get_mut(&number) {
                ticket.since = Some(since);
            }
        }
        if queue.holder.is_none() {
            let projects = &queue.projects;
            let next = queue
                .tickets
                .iter()
                .filter(|(_, ticket)| ticket.given.is_none())
                .filter_map(|(number, ticket)| {
                    let since = ticket.since?;
                    let active = projects.get(&ticket.project)?.active;
                    Some((!active, since, *number))
                })
                .min();
            if let Some((_, _, number)) = next {
                queue.last += 1;
                let turn = queue.last;
                let ticket = queue
                    .tickets
                    .get_mut(&number)
                    .expect("the ticket was found");
                ticket.given = Some(turn);
                if let Some(waker) = ticket.waker.take() {
                    waker.wake();
                }
                let project = ticket.project;
                queue.holder = Some(Holder {
                    turn,
                    project,
                    _limit: self.limit(turn),
                });
            }
        }
        for waker in queue.settling.drain(..) {
            waker.wake();
        }
    }

    /// The timer of the limit of `turn`: it ends when the sender is dropped, with the holder.
    fn limit(&self, turn: u64) -> async_channel::Sender<()> {
        let (sender, dropped) = async_channel::bounded::<()>(1);
        let timer = self.0.runtime.timer(self.0.limit);
        let shared: Weak<Shared> = Arc::downgrade(&self.0);
        self.0.runtime.spawn(Box::pin(async move {
            let over = async {
                timer.await;
                true
            };
            let given_back = async {
                // Nothing is sent: the channel closes with the holder.
                let _ = dropped.recv().await;
                false
            };
            if future::or(over, given_back).await
                && let Some(shared) = shared.upgrade()
            {
                Turns(shared).end(turn);
            }
        }));
        sender
    }

    /// The turn `turn` is over, if it is the one held.
    fn end(&self, turn: u64) {
        self.change(|queue| {
            if queue
                .holder
                .as_ref()
                .is_some_and(|holder| holder.turn == turn)
            {
                queue.holder = None;
            }
        });
    }
}

/// The turns of one project: what the application says of its window, and the tasks of its plugins. When the last
/// clone goes, or [`ProjectTurns::close`] is called, the project leaves the queue with its tasks and its turn.
#[derive(Clone)]
pub struct ProjectTurns(Arc<Handle>);

struct Handle {
    turns: Turns,
    project: u64,
}

impl Drop for Handle {
    fn drop(&mut self) {
        close(&self.turns, self.project);
    }
}

fn close(turns: &Turns, project: u64) {
    turns.change(|queue| {
        queue.projects.remove(&project);
        // Woken, their futures find that nothing is given to them: they wait until they are dropped.
        let gone: Vec<u64> = queue
            .tickets
            .iter()
            .filter(|(_, ticket)| ticket.project == project)
            .map(|(number, _)| *number)
            .collect();
        for number in gone {
            if let Some(ticket) = queue.tickets.remove(&number)
                && let Some(waker) = ticket.waker
            {
                waker.wake();
            }
        }
        if queue
            .holder
            .as_ref()
            .is_some_and(|holder| holder.project == project)
        {
            queue.holder = None;
        }
    });
}

impl ProjectTurns {
    fn project(&self) -> u64 {
        self.0.project
    }

    fn turns(&self) -> &Turns {
        &self.0.turns
    }

    /// Whether the project is on the screen: its window, or its tab of a window, is shown.
    pub fn set_shown(&self, shown: bool) {
        let project = self.project();
        self.turns().change(|queue| {
            if let Some(place) = queue.projects.get_mut(&project) {
                place.shown = shown;
            }
        });
    }

    /// Whether its window is the active one: its tasks get the turn before the ones of other projects.
    pub fn set_active(&self, active: bool) {
        let project = self.project();
        self.turns().change(|queue| {
            if let Some(place) = queue.projects.get_mut(&project) {
                place.active = active;
            }
        });
    }

    pub fn is_shown(&self) -> bool {
        let queue = lock(&self.turns().0.queue);
        let place = queue.projects.get(&self.project());
        place.is_some_and(|place| place.shown)
    }

    /// Somebody waits for what every task of the project starts, such as an agent for the diagnostics: their turns
    /// come as if the project were on the screen.
    pub fn want_all(&self) {
        let project = self.project();
        self.turns().change(|queue| {
            for ticket in queue.tickets.values_mut() {
                if ticket.project == project {
                    ticket.wanted = true;
                }
            }
        });
    }

    /// Whether a task of the project waits for the turn or holds it.
    pub fn is_starting(&self) -> bool {
        is_starting(&lock(&self.turns().0.queue), self.project())
    }

    /// Completes when no task of the project waits for the turn or holds it.
    pub fn settled(&self) -> impl Future<Output = ()> + Send + 'static + use<> {
        let (turns, project) = (self.turns().clone(), self.project());
        poll_fn(move |cx| {
            let mut queue = lock(&turns.0.queue);
            if !is_starting(&queue, project) {
                return Poll::Ready(());
            }
            queue.settling.push(cx.waker().clone());
            Poll::Pending
        })
    }

    /// Whether the project settles within `limit`. The timer of the limit goes with the future: whoever waits starts
    /// nothing that stays (a method of the control API that reads, docs/decisions/0096).
    pub fn settled_within(
        &self,
        limit: Duration,
    ) -> impl Future<Output = bool> + Send + 'static + use<> {
        let settled = self.settled();
        let late = self.turns().0.runtime.timer(limit);
        future::or(
            async move {
                settled.await;
                true
            },
            async move {
                late.await;
                false
            },
        )
    }

    /// The project is closed: it leaves the queue with what waits and with its turn.
    pub fn close(&self) {
        close(self.turns(), self.project());
    }

    /// Waits for the turn of a task of the project; `wanted` when somebody waits for what it starts.
    pub(crate) fn take(&self, wanted: bool) -> Taking {
        let project = self.project();
        let turns = self.turns().clone();
        let mut queue = lock(&turns.0.queue);
        queue.last += 1;
        let ticket = queue.last;
        // A project that is closed gives no turn: its tasks are about to go.
        if queue.projects.contains_key(&project) {
            queue.tickets.insert(
                ticket,
                Ticket {
                    project,
                    wanted,
                    since: None,
                    waker: None,
                    given: None,
                },
            );
            turns.settle(&mut queue);
        }
        drop(queue);
        Taking { turns, ticket }
    }

    /// Somebody waits for what the task of `ticket` starts.
    pub(crate) fn want(&self, ticket: u64) {
        self.turns().change(|queue| {
            if let Some(ticket) = queue.tickets.get_mut(&ticket) {
                ticket.wanted = true;
            }
        });
    }
}

fn is_starting(queue: &Queue, project: u64) -> bool {
    let holds = queue
        .holder
        .as_ref()
        .is_some_and(|holder| holder.project == project);
    holds
        || queue
            .tickets
            .values()
            .any(|ticket| ticket.project == project)
}

/// The wait for a turn: it completes with the [`Turn`]; dropped before, it leaves the queue.
pub(crate) struct Taking {
    turns: Turns,
    ticket: u64,
}

impl Taking {
    pub(crate) fn ticket(&self) -> u64 {
        self.ticket
    }
}

impl Future for Taking {
    type Output = Turn;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Turn> {
        let mut queue = lock(&self.turns.0.queue);
        let Some(ticket) = queue.tickets.get_mut(&self.ticket) else {
            // The project closed: nothing comes.
            return Poll::Pending;
        };
        match ticket.given {
            Some(turn) => {
                queue.tickets.remove(&self.ticket);
                Poll::Ready(Turn {
                    turns: self.turns.clone(),
                    turn,
                })
            }
            None => {
                ticket.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

impl Drop for Taking {
    fn drop(&mut self) {
        let number = self.ticket;
        self.turns.change(|queue| {
            let Some(ticket) = queue.tickets.remove(&number) else {
                return;
            };
            // Given and never taken: given back.
            if let Some(turn) = ticket.given
                && queue
                    .holder
                    .as_ref()
                    .is_some_and(|holder| holder.turn == turn)
            {
                queue.holder = None;
            }
        });
    }
}

/// The turn a task holds: dropped, it is over.
pub struct Turn {
    turns: Turns,
    turn: u64,
}

impl Turn {
    /// Whether it is still the turn: the limit did not end it.
    pub fn is_held(&self) -> bool {
        let queue = lock(&self.turns.0.queue);
        queue
            .holder
            .as_ref()
            .is_some_and(|holder| holder.turn == self.turn)
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.turns.end(self.turn);
    }
}

impl std::fmt::Debug for Turn {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Turn({})", self.turn)
    }
}

#[cfg(test)]
mod tests;

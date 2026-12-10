//! Writes the system refused this process, done again (docs/decisions/0114).
//!
//! A program that protects the machine may not decide about a call of this process in time — when many files open at
//! once, its queue overflows for a minute or two — and the system then answers "not permitted" (EPERM) although the
//! permissions let the user write ([`Failure::RefusedToProcess`]). Such a write is done again by this process, the same
//! way — every call of it, from the partial file to the rename, a read under the lock of the file too — after a pause,
//! up to [`MOST_TRIES`] tries and [`LIMIT`] since the first one. Nothing goes around the refusal: no other process, no
//! write in place instead of the rename, no other path (docs/decisions/0046).
//!
//! Every write of a file of the application goes through [`write`]: the files of the data, the settings, the documents
//! of the person, the files plugins write through the services. The writes of one file are tried one at a time and in
//! the order they came; a write of the whole file takes the place of the older ones that wait ([`Kind::Whole`]), which
//! are not tried again, a change of what the file has comes after them ([`Kind::Change`]).
//!
//! While a write waits, the refusal of the process (`writes::is_refused`, docs/decisions/0047) is not set: it is set
//! when the tries of a write end refused. In between nothing runs: one pause, one timer — a thread of its own with the
//! real clock, a timer of the runtime given to [`begin`] with the clock of a test — and only while something waits.

use std::{
    cell::Cell,
    collections::{HashMap, VecDeque},
    error::Error,
    fmt, io,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    task::{Context, Poll, Waker},
    time::{Duration, Instant},
};

use super::{Failure, Place, WriteFailed};
use crate::{
    lock,
    runtime::Runtime,
    updates::{Subscribers, Updates},
};

/// The pause after the first refused try. A refusal that is no storm passes by then.
pub const FIRST_PAUSE: Duration = Duration::from_secs(5);
/// The pause doubles up to this: when the storm is over, a write waits at most this long, and during it the tries add
/// little to what the program that protects the machine has to decide about.
pub const LONGEST_PAUSE: Duration = Duration::from_secs(30);
/// No try starts later than this after the first one: a storm lasts a minute or two, and a refused call may itself
/// hang about 10 s.
pub const LIMIT: Duration = Duration::from_secs(180);
/// At most this many tries of one write, the first one too: 0, 5, 15, 35, 65, 95, 125 and 155 s when each refusal
/// comes at once; with calls that hang 10 s, six tries end at 155 s.
pub const MOST_TRIES: u32 = 8;

/// How a write of a file stands with the earlier ones of the same file that wait.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The whole file from what the process holds now: the earlier writes that wait are not tried again — they end
    /// [`is_replaced`] —, this one is tried at once.
    Whole,
    /// A change of what the file has, read under the lock of the file: it comes after the earlier ones, which stay.
    Change,
}

/// How long a refused write waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Patience {
    /// Tried again, up to the limits.
    Again,
    /// Tried once: somebody decides right after it — the question when a project closes or the application quits —
    /// or tries again at a pace of their own.
    Once,
}

/// A write that waits for its next try.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub file: PathBuf,
    pub place: Place,
    /// The tries so far.
    pub tries: u32,
}

/// Said to [`write`] by whoever may want a write to end before its next try: a newer write of the same file comes. A
/// clone is the same.
#[derive(Clone, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    pub fn new() -> Self {
        Self::default()
    }

    /// The write is not tried again: if it waits, it ends now [`is_replaced`]; if it is being tried, after the try.
    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
        let ended = {
            let mut retrier = retrier();
            let mut ended = Vec::new();
            for queue in retrier.queues.values_mut() {
                let (stopped, kept) = std::mem::take(&mut queue.waiting)
                    .into_iter()
                    .partition(|entry: &Entry| entry.is_stopped());
                queue.waiting = kept;
                ended.extend(stopped);
            }
            if !ended.is_empty() {
                retrier.subscribers.notify([()]);
            }
            ended
        };
        for entry in ended {
            (entry.end)(Ended::Replaced);
        }
    }

    fn is_stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// The end of a [`write`]: a future, which a task may wait for. Dropping it does not stop the write.
#[must_use = "a write is told by its end"]
pub struct Written<T> {
    slot: Arc<Mutex<Slot<T>>>,
}

struct Slot<T> {
    result: Option<io::Result<T>>,
    /// The error of the last refused try: the end when the tries end.
    last: Option<io::Error>,
    waker: Option<Waker>,
    /// Gets the end instead of the future.
    then: Option<Then<T>>,
}

type Then<T> = Box<dyn FnOnce(io::Result<T>) + Send>;

impl<T> Written<T> {
    /// The end if it is there, without waiting.
    pub fn now(&mut self) -> Option<io::Result<T>> {
        lock(&self.slot).result.take()
    }

    /// `then` gets the end, now if it is there, else when it comes: on the thread that tries the write, so it only
    /// sends. For a writer that has no task to wait in.
    pub fn then(self, then: impl FnOnce(io::Result<T>) + Send + 'static) {
        let mut slot = lock(&self.slot);
        match slot.result.take() {
            Some(result) => {
                drop(slot);
                then(result);
            }
            None => slot.then = Some(Box::new(then)),
        }
    }

    fn set(slot: &Mutex<Slot<T>>, result: io::Result<T>) {
        let mut held = lock(slot);
        if let Some(then) = held.then.take() {
            drop(held);
            return then(result);
        }
        held.result = Some(result);
        let waker = held.waker.take();
        drop(held);
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

impl<T> Future for Written<T> {
    type Output = io::Result<T>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut slot = lock(&self.slot);
        match slot.result.take() {
            Some(result) => Poll::Ready(result),
            None => {
                slot.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

/// The error of a write that a newer write of the same file took the place of, or that [`Stop::stop`] ended.
#[derive(Debug)]
struct Replaced;

impl fmt::Display for Replaced {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a newer write of the file took the place of this one")
    }
}

impl Error for Replaced {}

/// Whether a write ended because a newer write of the same file took its place: nothing failed, the newer one tells.
pub fn is_replaced(error: &io::Error) -> bool {
    error.get_ref().is_some_and(|inner| inner.is::<Replaced>())
}

/// Writes `file` in `place`: `attempt` does every call of one write and is done now, on this thread — it waits for the
/// disk, so not on the thread that draws (AR-4) —, unless earlier writes of the file wait: then it comes after them
/// ([`Kind::Change`]) or takes their place ([`Kind::Whole`]). When the system refuses this process
/// ([`Failure::RefusedToProcess`], which the error of `attempt` carries: [`Failure::found_in`]), it is done again with
/// [`Patience::Again`] after a pause that grows, up to the limits, in the background; the end is the end of the last
/// try. A write that `stop` stops, or a newer whole one replaces, ends [`is_replaced`].
pub fn write<T: Send + 'static>(
    file: &Path,
    place: Place,
    kind: Kind,
    patience: Patience,
    stop: Option<&Stop>,
    mut attempt: impl FnMut() -> io::Result<T> + Send + 'static,
) -> Written<T> {
    let slot = Arc::new(Mutex::new(Slot {
        result: None,
        last: None,
        waker: None,
        then: None,
    }));
    let tried = slot.clone();
    let once: Try = Box::new(move || match attempt() {
        Err(error) if Failure::found_in(&error) == Some(Failure::RefusedToProcess) => {
            lock(&tried).last = Some(error);
            Tried::Refused
        }
        result => {
            Written::set(&tried, result);
            Tried::Done
        }
    });
    let ending = slot.clone();
    let file_name = file.to_owned();
    let end: End = Box::new(move |ended| {
        let error = match ended {
            Ended::Replaced => io::Error::other(Replaced),
            Ended::GivenUp => lock(&ending)
                .last
                .take()
                .unwrap_or_else(|| refused(&file_name)),
        };
        Written::set(&ending, Err(error));
    });
    let entry = Entry {
        place,
        once,
        end,
        stop: stop.cloned(),
        since: now(),
        tries: 0,
    };
    submit(file, kind, patience, entry);
    Written { slot }
}

/// Writes `file` in `place` once, now, as [`write`] with [`Kind::Whole`] and [`Patience::Once`] does, for a writer that
/// waits for the end on its thread: the writes of the file that wait end [`is_replaced`], and a refusal of the process
/// is not tried again — whoever called decides what comes next. `attempt` may borrow.
pub fn write_once<T>(
    file: &Path,
    place: Place,
    attempt: impl FnOnce() -> io::Result<T>,
) -> io::Result<T> {
    let turn = turn_of(file);
    let held = lock(&turn);
    let replaced: Vec<_> = {
        let mut retrier = retrier();
        let replaced: Vec<Entry> = retrier
            .queues
            .remove(file)
            .map(|queue| queue.waiting.into_iter().collect())
            .unwrap_or_default();
        if !replaced.is_empty() {
            retrier.subscribers.notify([()]);
        }
        replaced
    };
    for old in replaced {
        (old.end)(Ended::Replaced);
    }
    let mut attempt = Some(attempt);
    let mut result = None;
    let mut once: Box<dyn FnMut() -> Tried + '_> = Box::new(|| {
        let ended = attempt.take().map(|attempt| attempt());
        let refused = ended
            .as_ref()
            .is_some_and(|ended| matches!(ended, Err(error) if Failure::found_in(error) == Some(Failure::RefusedToProcess)));
        result = ended;
        match refused {
            true => Tried::Refused,
            false => Tried::Done,
        }
    });
    let tried = trying_borrowed(&mut once);
    drop(once);
    forget_turn(&mut retrier(), file, &turn);
    drop(held);
    if let Tried::Refused = tried {
        super::failed(place, Failure::RefusedToProcess);
    }
    result.unwrap_or_else(|| Err(io::Error::other("the write was not tried")))
}

/// The error of a write whose turn did not come before the tries of an earlier one of the file ended refused.
fn refused(file: &Path) -> io::Error {
    let error = io::Error::from_raw_os_error(super::EPERM);
    let failed = WriteFailed {
        failure: Failure::RefusedToProcess,
        error: io::Error::other(format!(
            "{}: an earlier write of the file was refused: {error}",
            file.display()
        )),
    };
    io::Error::new(io::ErrorKind::PermissionDenied, failed)
}

/// The writes that wait now, each file in the order its writes came.
pub fn waiting() -> Vec<Waiting> {
    let retrier = retrier();
    let mut waiting = Vec::new();
    let mut files: Vec<_> = retrier.queues.iter().collect();
    files.sort_by_key(|(_, queue)| queue.number);
    for (file, queue) in files {
        let trying = queue.trying.iter().copied();
        let entries = queue.waiting.iter().map(|entry| (entry.place, entry.tries));
        for (place, tries) in trying.chain(entries) {
            waiting.push(Waiting {
                file: file.clone(),
                place,
                tries,
            });
        }
    }
    waiting
}

/// Whenever [`waiting`] changes: a write starts to wait, is tried again or ends.
pub fn subscribe_waiting() -> Updates<()> {
    retrier().subscribers.add()
}

/// The application starts: the writes are tried again with the clock of `runtime` — a thread of the core waits with
/// the real one, a timer of `runtime` with the clock of a test —, and [`finish`] is over.
pub fn begin(runtime: Arc<dyn Runtime>) {
    let mut retrier = retrier();
    retrier.runtime = Some(runtime);
    retrier.finishing = false;
}

/// The application quits: every write that waits is tried once more now, and when it is refused again its tries end;
/// a write that comes from now on is tried once. Nothing waits for that, so quitting does not wait longer than it did.
pub fn finish() {
    let mut retrier = retrier();
    retrier.finishing = true;
    if retrier
        .queues
        .values()
        .any(|queue| !queue.waiting.is_empty())
    {
        wake(&mut retrier);
    }
}

// Inside.

/// One try of a write. The end of the write is set by the try when it is not a refusal.
type Try = Box<dyn FnMut() -> Tried + Send>;
/// Sets the end of a write that is not tried again.
type End = Box<dyn FnOnce(Ended) + Send>;

enum Tried {
    Done,
    Refused,
}

enum Ended {
    GivenUp,
    Replaced,
}

struct Entry {
    place: Place,
    once: Try,
    end: End,
    stop: Option<Stop>,
    /// When it came.
    since: Instant,
    /// Its own tries, for [`waiting`].
    tries: u32,
}

impl Entry {
    fn is_stopped(&self) -> bool {
        self.stop.as_ref().is_some_and(Stop::is_stopped)
    }
}

#[derive(Default)]
struct Queue {
    /// In the order of the first write of the file: for [`waiting`].
    number: u64,
    waiting: VecDeque<Entry>,
    /// The place and the tries of the write that is tried now.
    trying: Option<(Place, u32)>,
    /// When the next try is due.
    due: Option<Instant>,
    /// The pause after the next refused try.
    pause: Duration,
    /// Since when the writes of the file are refused, and how many tries were refused since: a newer write that takes
    /// the place of a waiting one goes on with them, so a file written again and again — the set of open projects
    /// each minute — still ends its tries, and the refusal of the process is not hidden (docs/decisions/0047).
    since: Option<Instant>,
    tries: u32,
}

impl Queue {
    /// The tries of the file are over: [`LIMIT`] would pass before the next one, or it had [`MOST_TRIES`].
    fn is_over(&self, now: Instant) -> bool {
        let late = self
            .since
            .is_some_and(|since| now + self.pause > since + LIMIT);
        self.tries >= MOST_TRIES || late
    }
}

#[derive(Default)]
struct Retrier {
    /// The files whose writes wait or are being tried.
    queues: HashMap<PathBuf, Queue>,
    /// One try of a write of a file at a time: held by every try.
    turns: HashMap<PathBuf, Arc<Mutex<()>>>,
    runtime: Option<Arc<dyn Runtime>>,
    finishing: bool,
    driver: Driver,
    subscribers: Subscribers<()>,
}

/// What waits for the next due try.
#[derive(Default)]
enum Driver {
    #[default]
    None,
    /// A thread of the core, woken by [`WOKEN`].
    Thread,
    /// A task of the runtime of a test clock, with its number and what wakes it.
    Task(u64, async_channel::Sender<()>),
}

static RETRIER: LazyLock<Mutex<Retrier>> = LazyLock::new(Mutex::default);
/// Wakes the thread of the driver: a write came, a stop or the end of the application.
static WOKEN: Condvar = Condvar::new();

fn retrier() -> MutexGuard<'static, Retrier> {
    lock(&RETRIER)
}

fn now() -> Instant {
    clock(&retrier())
}

fn clock(retrier: &Retrier) -> Instant {
    retrier
        .runtime
        .as_ref()
        .map_or_else(Instant::now, |runtime| runtime.now())
}

thread_local! {
    /// Whether this thread is in a try of [`write`]: a refusal of the process in it is not the refusal of
    /// docs/decisions/0047 yet.
    static TRYING: Cell<bool> = const { Cell::new(false) };
}

/// Whether the write that fails now is a try of [`write`] that may be done again.
pub(super) fn is_trying() -> bool {
    TRYING.with(Cell::get)
}

fn trying(once: &mut Try) -> Tried {
    trying_borrowed(once)
}

fn trying_borrowed(once: &mut (dyn FnMut() -> Tried + '_)) -> Tried {
    struct Over;
    impl Drop for Over {
        fn drop(&mut self) {
            TRYING.with(|trying| trying.set(false));
        }
    }
    TRYING.with(|trying| trying.set(true));
    let _over = Over;
    once()
}

/// The lock of the turns of a file, made when it is not there.
fn turn_of(file: &Path) -> Arc<Mutex<()>> {
    retrier().turns.entry(file.to_owned()).or_default().clone()
}

/// Forgets the turns of a file nothing waits for and nobody holds.
fn forget_turn(retrier: &mut Retrier, file: &Path, turn: &Arc<Mutex<()>>) {
    let idle = !retrier.queues.contains_key(file);
    // The map and the caller hold it.
    if idle && Arc::strong_count(turn) <= 2 {
        retrier.turns.remove(file);
    }
}

fn submit(file: &Path, kind: Kind, patience: Patience, mut entry: Entry) {
    let turn = turn_of(file);
    let held = lock(&turn);
    let replaced = {
        let mut retrier = retrier();
        let mut replaced = Vec::new();
        if let Some(queue) = retrier.queues.get_mut(file) {
            if kind == Kind::Whole {
                replaced.extend(queue.waiting.drain(..));
            }
            if !queue.waiting.is_empty() {
                // After the earlier changes of the file, in their turn.
                queue.waiting.push_back(entry);
                retrier.subscribers.notify([()]);
                wake(&mut retrier);
                return;
            }
        }
        replaced
    };
    if !replaced.is_empty() {
        retrier().subscribers.notify([()]);
    }
    for old in replaced {
        (old.end)(Ended::Replaced);
    }
    let tried = trying(&mut entry.once);
    entry.tries = 1;
    let mut retrier = retrier();
    let now = clock(&retrier);
    let once = patience == Patience::Once || retrier.finishing;
    // The tries of the file so far, this one too.
    let episode = match retrier.queues.get(file) {
        Some(queue) => Queue {
            since: queue.since.or(Some(entry.since)),
            tries: queue.tries + 1,
            pause: queue.pause,
            ..Queue::default()
        },
        None => Queue {
            since: Some(entry.since),
            tries: 1,
            pause: FIRST_PAUSE,
            ..Queue::default()
        },
    };
    let waits =
        matches!(tried, Tried::Refused) && !once && !entry.is_stopped() && !episode.is_over(now);
    if !waits {
        if retrier
            .queues
            .get(file)
            .is_some_and(|queue| queue.waiting.is_empty() && queue.trying.is_none())
        {
            retrier.queues.remove(file);
            retrier.subscribers.notify([()]);
        }
        forget_turn(&mut retrier, file, &turn);
        drop(retrier);
        drop(held);
        if let Tried::Refused = tried {
            end(entry);
        }
        return;
    }
    let number = NUMBERS.fetch_add(1, Ordering::Relaxed);
    let queue = retrier
        .queues
        .entry(file.to_owned())
        .or_insert_with(|| Queue {
            number,
            pause: FIRST_PAUSE,
            ..Queue::default()
        });
    queue.since = episode.since;
    queue.tries = episode.tries;
    queue.due = Some(now + queue.pause);
    queue.pause = (queue.pause * 2).min(LONGEST_PAUSE);
    queue.waiting.push_back(entry);
    retrier.subscribers.notify([()]);
    wake(&mut retrier);
}

static NUMBERS: AtomicU64 = AtomicU64::new(0);

/// Ends a refused write that is not tried again: stopped, or its tries are over — then the process is refused
/// (docs/decisions/0047).
fn end(entry: Entry) {
    if entry.is_stopped() {
        return (entry.end)(Ended::Replaced);
    }
    super::failed(entry.place, Failure::RefusedToProcess);
    (entry.end)(Ended::GivenUp)
}

/// What the driver does next: under the lock, so that a write that comes meanwhile starts a driver of its own.
enum Next {
    Round(PathBuf),
    Until(Instant),
    Nothing,
}

fn next(retrier: &mut Retrier, now: Instant) -> Next {
    let due = retrier
        .queues
        .iter()
        .filter(|(_, queue)| !queue.waiting.is_empty())
        .map(|(file, queue)| (queue.due.unwrap_or(now), file))
        .min();
    match due {
        None => {
            retrier.driver = Driver::None;
            Next::Nothing
        }
        Some((due, file)) if retrier.finishing || due <= now => Next::Round(file.clone()),
        Some((due, _)) => Next::Until(due),
    }
}

/// Wakes the driver, or starts one.
fn wake(retrier: &mut Retrier) {
    match &retrier.driver {
        Driver::Thread => WOKEN.notify_all(),
        Driver::Task(_, wake) => {
            let _ = wake.try_send(());
        }
        Driver::None => match retrier.runtime.clone() {
            Some(runtime) if !runtime.is_real_time() => {
                static TASKS: AtomicU64 = AtomicU64::new(0);
                let number = TASKS.fetch_add(1, Ordering::Relaxed);
                let (wake, woken) = async_channel::bounded(1);
                retrier.driver = Driver::Task(number, wake);
                runtime
                    .clone()
                    .spawn(Box::pin(drive(runtime, number, woken)));
            }
            _ => {
                let started = std::thread::Builder::new()
                    .name("webcyclone writes again".into())
                    .spawn(run);
                // Without a thread the writes that wait are tried with the next write that comes.
                if started.is_ok() {
                    retrier.driver = Driver::Thread;
                }
            }
        },
    }
}

/// The driver with the real clock: a thread that lives while something waits.
fn run() {
    let mut retrier = retrier();
    loop {
        let now = clock(&retrier);
        match next(&mut retrier, now) {
            Next::Nothing => return,
            Next::Until(due) => {
                retrier = WOKEN
                    .wait_timeout(retrier, due.saturating_duration_since(now))
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
            }
            Next::Round(file) => {
                drop(retrier);
                round(&file);
                retrier = self::retrier();
            }
        }
    }
}

/// The driver with the clock of a test: a task of its runtime.
async fn drive(runtime: Arc<dyn Runtime>, number: u64, woken: async_channel::Receiver<()>) {
    /// A task that is dropped before it ends leaves the next write to start another one.
    struct Gone(u64);
    impl Drop for Gone {
        fn drop(&mut self) {
            let mut retrier = retrier();
            if matches!(retrier.driver, Driver::Task(number, _) if number == self.0) {
                retrier.driver = Driver::None;
            }
        }
    }
    let _gone = Gone(number);
    loop {
        let now = runtime.now();
        let next = next(&mut retrier(), now);
        match next {
            Next::Nothing => return,
            Next::Until(due) => {
                let timer = runtime.timer(due.saturating_duration_since(now));
                futures_lite::future::or(timer, async {
                    let _ = woken.recv().await;
                })
                .await;
            }
            Next::Round(file) => round(&file),
        }
    }
}

/// Tries the writes of a file that wait, in their order, until one is refused again.
fn round(file: &Path) {
    let turn = turn_of(file);
    let held = lock(&turn);
    loop {
        let taken = {
            let mut retrier = retrier();
            let finishing = retrier.finishing;
            let Some(queue) = retrier.queues.get_mut(file) else {
                break;
            };
            let Some(entry) = queue.waiting.pop_front() else {
                break;
            };
            queue.trying = Some((entry.place, entry.tries));
            (entry, finishing)
        };
        let (mut entry, finishing) = taken;
        if entry.is_stopped() {
            clear_trying(file);
            (entry.end)(Ended::Replaced);
            continue;
        }
        let tried = trying(&mut entry.once);
        entry.tries += 1;
        let mut retrier = retrier();
        let now = clock(&retrier);
        let Some(queue) = retrier.queues.get_mut(file) else {
            break;
        };
        queue.trying = None;
        match tried {
            Tried::Done => {
                retrier.subscribers.notify([()]);
            }
            Tried::Refused => {
                queue.tries += 1;
                let pause = queue.pause;
                if finishing || entry.is_stopped() {
                    // The writes behind it are tried once more now when the application quits.
                    retrier.subscribers.notify([()]);
                    drop(retrier);
                    end(entry);
                    continue;
                }
                if queue.is_over(now) {
                    // The tries of the file are over: the writes behind it end with it.
                    let behind: Vec<_> = queue.waiting.drain(..).collect();
                    retrier.queues.remove(file);
                    retrier.subscribers.notify([()]);
                    drop(retrier);
                    end(entry);
                    for entry in behind {
                        end(entry);
                    }
                    break;
                }
                queue.due = Some(now + pause);
                queue.pause = (pause * 2).min(LONGEST_PAUSE);
                queue.waiting.push_front(entry);
                retrier.subscribers.notify([()]);
                break;
            }
        }
    }
    let mut retrier = retrier();
    if retrier
        .queues
        .get(file)
        .is_some_and(|queue| queue.waiting.is_empty() && queue.trying.is_none())
    {
        retrier.queues.remove(file);
        retrier.subscribers.notify([()]);
    }
    forget_turn(&mut retrier, file, &turn);
    drop(retrier);
    drop(held);
}

fn clear_trying(file: &Path) {
    if let Some(queue) = retrier().queues.get_mut(file) {
        queue.trying = None;
    }
}

#[cfg(test)]
#[path = "again_tests.rs"]
mod tests;

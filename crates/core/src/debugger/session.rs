//! A debugged run: the processes that the program starts, each with a connection of its own, and what the person does
//! with their threads (R7, docs/decisions/0203).
//!
//! The run gets [`Session::environment`]: with it every Node.js of the run loads `connector.cjs`, which writes where its
//! inspector listens into the folder of the session and waits. A thread of the session finds it there and connects. So it
//! works for a file, for a script of npm, for a test, and for the processes that any of them starts, and nobody has to
//! know a port.
//!
//! Every connection has two threads: one reads, one writes. The functions of the session only take a short lock and put
//! messages into a queue, so the thread that draws may call them (AR-4).

use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

use super::{
    attach,
    breakpoints::Breakpoint,
    console,
    isolate::{Answer, Files, Go, Isolate, News, Set, Start, Stop, Wanted},
    process::{Process, ThreadId},
    socket::{self, Address, Message, Reader, Writer},
    values::text_of,
};
use crate::{lock, writes};

const CONNECTOR: &str = include_str!("connector.cjs");
const CONNECTOR_NAME: &str = "connector.cjs";
/// How often a port is looked at for the next program.
const AT_A_PORT: Duration = Duration::from_millis(250);
/// How often the folder of the session is looked at: soon after a process began, and later, when a server runs.
const OFTEN: Duration = Duration::from_millis(20);
const SELDOM: Duration = Duration::from_millis(150);
const OFTEN_FOR: Duration = Duration::from_secs(10);

/// A thread of the run.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ThreadKey {
    pub process: u32,
    pub thread: ThreadId,
}

/// A thread as the person sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreadShown {
    pub key: ThreadKey,
    /// The file that the process runs, or the name of the worker.
    pub name: String,
    /// The number of its process for the system.
    pub pid: u32,
    pub stop: Option<Stop>,
}

/// What came from the program for its console.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub thread: ThreadKey,
    pub message: console::Message,
}

/// A clone is the same session.
#[derive(Clone)]
pub struct Session {
    inner: Arc<Inner>,
}

struct Inner {
    folder: Option<PathBuf>,
    /// The port of the program that the person attached to.
    port: Option<u16>,
    files: Box<dyn Files>,
    state: Mutex<State>,
    /// Grows with every change that a person sees.
    version: AtomicU64,
    is_over: AtomicBool,
    /// Called after a change, on a thread of a connection: wakes the window.
    wake: Box<dyn Fn() + Send + Sync>,
    said: async_channel::Sender<Said>,
}

#[derive(Default)]
struct State {
    wanted: Wanted,
    processes: BTreeMap<u32, Connected>,
    last: u32,
}

struct Connected {
    name: String,
    pid: u32,
    process: Process,
    outbox: mpsc::Sender<Sent>,
    /// Where the breakpoints were when the process heard of them first: it runs the text of then, whatever the person
    /// writes over them now. A process that starts later has the new lines.
    first: BTreeMap<u64, Breakpoint>,
}

enum Sent {
    Text(String),
    Pong(Vec<u8>),
    Close,
}

/// What a process says of itself.
#[derive(Debug, PartialEq, Eq)]
struct Announced {
    address: Address,
    pid: u32,
    program: String,
}

impl Announced {
    fn read(json: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(json).ok()?;
        Some(Self {
            address: Address::parse(text_of(&value, "url")?)?,
            pid: u32::try_from(value.get("pid")?.as_u64()?).ok()?,
            program: text_of(&value, "program")?.to_owned(),
        })
    }

    /// The name of the file that the process runs.
    fn name(&self) -> String {
        let name = Path::new(&self.program).file_name();
        let name = name.map(|name| name.to_string_lossy().into_owned());
        name.unwrap_or_else(|| "node".into())
    }
}

/// The disk of this computer.
pub struct Disk;

impl Files for Disk {
    fn read(&self, path: &Path) -> Option<Vec<u8>> {
        fs::read(path).ok()
    }

    fn is_there(&self, path: &Path) -> bool {
        path.is_file()
    }
}

impl Session {
    /// A session for a run that is about to start. `folder`: a folder of its own, which it makes and removes. What the
    /// program writes to its console goes into `said`; `wake` is called after every change, on another thread.
    pub fn start(
        folder: PathBuf,
        wanted: Wanted,
        said: async_channel::Sender<Said>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Self> {
        // Whoever writes there says where the program connects to.
        writes::create_dir_all(&folder, Some(0o700))?;
        let connector = folder.join(CONNECTOR_NAME);
        writes::write_once(&connector, writes::Place::Data, || {
            writes::create(&connector)?.write_all(CONNECTOR.as_bytes())
        })?;
        let session = Self::of(Some(folder.clone()), None, wanted, said, wake);
        let watched = Arc::downgrade(&session.inner);
        let watching = thread::Builder::new().name("debugger".into());
        watching.spawn(move || watch(&watched, &folder))?;
        Ok(session)
    }

    /// A session with the program that listens at a port of this computer, and with the next one there when it is over: a
    /// tool such as `nest start --watch` starts it again at each change. `root`: where the root of the project is for the
    /// program; without it the file that it runs says it. The program runs on when the session ends.
    pub fn attach(
        port: u16,
        root: Option<PathBuf>,
        wanted: Wanted,
        said: async_channel::Sender<Said>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let session = Self::of(None, Some(port), wanted, said, wake);
        let watched = Arc::downgrade(&session.inner);
        let watching = thread::Builder::new().name("debugger".into());
        watching.spawn(move || stay_at(&watched, port, root.as_deref()))?;
        Ok(session)
    }

    /// The port where the session waits for a program; `None`: it has one, or it is not attached.
    pub fn waits_at(&self) -> Option<u16> {
        let is_empty = lock(&self.inner.state).processes.is_empty();
        self.inner.port.filter(|_| is_empty)
    }

    fn of(
        folder: Option<PathBuf>,
        port: Option<u16>,
        wanted: Wanted,
        said: async_channel::Sender<Said>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let state = State {
            wanted,
            ..State::default()
        };
        let inner = Arc::new(Inner {
            folder,
            port,
            files: Box::new(Disk),
            state: Mutex::new(state),
            version: AtomicU64::new(0),
            is_over: AtomicBool::new(false),
            wake: Box::new(wake),
            said,
        });
        Self { inner }
    }

    /// The variables that make every Node.js of the run wait for this session. `options`: the `NODE_OPTIONS` that the run
    /// has anyway.
    pub fn environment(&self, options: &str) -> Vec<(String, String)> {
        let Some(folder) = &self.inner.folder else {
            return Vec::new();
        };
        let connector = folder.join(CONNECTOR_NAME);
        // As Node.js reads the variable: a value with spaces is between quotes.
        let quoted = connector.to_string_lossy().replace('\\', "\\\\");
        let quoted = quoted.replace('"', "\\\"");
        // The second option keeps the address of the inspector out of the output of the program.
        let own = format!("--require \"{quoted}\" --inspect-publish-uid=http");
        let options = match options.trim() {
            "" => own,
            others => format!("{others} {own}"),
        };
        vec![
            ("NODE_OPTIONS".into(), options),
            (
                "WEBCYCLONE_DEBUGGER".into(),
                folder.to_string_lossy().into_owned(),
            ),
            (
                "WEBCYCLONE_DEBUGGER_PID".into(),
                std::process::id().to_string(),
            ),
        ]
    }

    /// Grows with every change.
    pub fn version(&self) -> u64 {
        self.inner.version.load(Ordering::Acquire)
    }

    /// The threads of all the processes, in the order they came.
    pub fn threads(&self) -> Vec<ThreadShown> {
        let state = lock(&self.inner.state);
        let of_the_process = |(number, connected): (&u32, &Connected)| {
            let threads = connected.process.threads();
            let shown = threads.map(|(id, name, isolate)| ThreadShown {
                key: ThreadKey {
                    process: *number,
                    thread: id.to_owned(),
                },
                name: match name {
                    "" => connected.name.clone(),
                    name => name.to_owned(),
                },
                pid: connected.pid,
                stop: isolate.stop().cloned(),
            });
            shown.collect::<Vec<_>>()
        };
        state.processes.iter().flat_map(of_the_process).collect()
    }

    /// The breakpoints that are in the program, by their numbers: one that a process has a place for is there.
    pub fn set(&self) -> BTreeMap<u64, Set> {
        let state = lock(&self.inner.state);
        let mut whole = BTreeMap::new();
        for connected in state.processes.values() {
            for (_, _, isolate) in connected.process.threads() {
                for (id, set) in isolate.set() {
                    let known = whole.entry(id).or_insert(set);
                    if *known == Set::Nowhere {
                        *known = set;
                    }
                }
            }
        }
        whole
    }

    pub fn go(&self, thread: &ThreadKey, go: Go) {
        self.with(thread, |isolate| isolate.go(go));
    }

    /// The breakpoints and the rest of what stops the program, from now on.
    pub fn want(&self, wanted: Wanted) {
        let mut state = lock(&self.inner.state);
        if state.wanted == wanted {
            return;
        }
        for connected in state.processes.values_mut() {
            let own = connected.wanted(&wanted);
            connected.process.want(&own);
            connected.send();
        }
        state.wanted = wanted;
        drop(state);
        self.inner.changed();
    }

    /// Asks the inspector of a thread; the answer fails when the thread has ended.
    pub fn ask(
        &self,
        thread: &ThreadKey,
        method: &str,
        params: Value,
    ) -> impl Future<Output = Answer> + Send + 'static + use<> {
        let answer = self.with(thread, |isolate| isolate.ask(method, params));
        async move {
            let gone = || "the program has ended".to_owned();
            answer.ok_or_else(gone)?.recv().await.map_err(|_| gone())?
        }
    }

    fn with<T>(&self, thread: &ThreadKey, does: impl FnOnce(&mut Isolate) -> T) -> Option<T> {
        let mut state = lock(&self.inner.state);
        let connected = state.processes.get_mut(&thread.process)?;
        let done = does(connected.process.thread(&thread.thread)?);
        connected.send();
        Some(done)
    }

    /// The debugger leaves: the processes run on without it, and new ones do not wait for it.
    pub fn end(&self) {
        self.inner.end();
    }
}

impl Connected {
    /// What the person wants, with the lines that this process knows.
    fn wanted(&mut self, wanted: &Wanted) -> Wanted {
        let mut own = wanted.clone();
        self.first
            .retain(|id, _| own.breakpoints.iter().any(|it| it.id == *id));
        for breakpoint in &mut own.breakpoints {
            let first = self.first.entry(breakpoint.id);
            let first = first.or_insert_with(|| breakpoint.clone());
            breakpoint.at = first.at;
        }
        own
    }

    /// Puts the messages of the process into the queue of its writer.
    fn send(&mut self) {
        for message in self.process.outgoing() {
            // The writer has ended with the connection.
            let _ = self.outbox.send(Sent::Text(message));
        }
    }
}

impl Inner {
    fn changed(&self) {
        self.version.fetch_add(1, Ordering::AcqRel);
        (self.wake)();
    }

    fn end(&self) {
        if self.is_over.swap(true, Ordering::AcqRel) {
            return;
        }
        let processes = std::mem::take(&mut lock(&self.state).processes);
        for connected in processes.into_values() {
            // A program that stands goes on: the inspector lets it go with the connection.
            let _ = connected.outbox.send(Sent::Close);
        }
        self.changed();
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.end();
    }
}

/// Looks for the processes of the run until the session ends.
fn watch(session: &Weak<Inner>, folder: &Path) {
    let mut last = Instant::now();
    loop {
        let Some(inner) = session.upgrade() else {
            break;
        };
        if inner.is_over.load(Ordering::Acquire) {
            break;
        }
        for announced in announced(folder) {
            last = Instant::now();
            // A process that ended meanwhile, or whose inspector refuses, runs without the debugger.
            let _ = connect(&inner, &announced, Start::default());
        }
        let often = last.elapsed() < OFTEN_FOR;
        drop(inner);
        thread::sleep(if often { OFTEN } else { SELDOM });
    }
    // From now on nobody finds the folder. Who told of itself just before is let go.
    let gone = folder.with_extension("gone");
    if writes::rename(folder, &gone).is_ok() {
        for announced in announced(&gone) {
            let _ = let_go(&announced.address);
        }
        let _ = fs::remove_dir_all(&gone);
    }
}

/// Connects to the program at a port whenever there is none, until the session ends.
fn stay_at(session: &Weak<Inner>, port: u16, root: Option<&Path>) {
    let mut last: Option<Address> = None;
    loop {
        let Some(inner) = session.upgrade() else {
            return;
        };
        if inner.is_over.load(Ordering::Acquire) {
            return;
        }
        let (is_empty, project) = {
            let state = lock(&inner.state);
            (state.processes.is_empty(), state.wanted.root.clone())
        };
        let found = match is_empty {
            true => attach::ask(port).unwrap_or_default().into_iter().next(),
            false => None,
        };
        // The one that has just ended may still answer.
        if let Some(found) = found.filter(|found| last.as_ref() != Some(&found.address)) {
            let program = found.program.unwrap_or_default();
            let guessed = || attach::root_there(&program, &project, |path| path.is_file());
            let start = Start {
                is_attached: true,
                stays: true,
                root: root.map(Path::to_owned).or_else(guessed),
            };
            last = Some(found.address.clone());
            let announced = Announced {
                address: found.address,
                pid: 0,
                program: program.to_string_lossy().into_owned(),
            };
            if connect(&inner, &announced, start).is_err() {
                last = None;
            }
        }
        drop(inner);
        thread::sleep(AT_A_PORT);
    }
}

/// The processes that told of themselves since the last look.
fn announced(folder: &Path) -> Vec<Announced> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let told = entries.map(|entry| entry.path());
    let told = told.filter(|path| {
        path.extension()
            .is_some_and(|extension| extension == "json")
    });
    told.filter_map(|path| {
        let read = fs::read_to_string(&path);
        let _ = fs::remove_file(&path);
        Announced::read(&read.ok()?)
    })
    .collect()
}

/// Lets a process that waits run without a debugger.
fn let_go(address: &Address) -> io::Result<()> {
    let (_reader, mut writer) = socket::connect(address)?;
    writer.text(r#"{"id":1,"method":"Runtime.runIfWaitingForDebugger"}"#)?;
    writer.close();
    Ok(())
}

/// Connects to a process and starts its threads.
fn connect(inner: &Arc<Inner>, announced: &Announced, start: Start) -> io::Result<()> {
    let (reader, writer) = socket::connect(&announced.address)?;
    let (outbox, inbox) = mpsc::channel();
    let write = thread::Builder::new().name("debugger writes".into());
    write.spawn(move || write_all(writer, &inbox))?;
    let number = {
        let mut state = lock(&inner.state);
        state.last += 1;
        let number = state.last;
        let mut connected = Connected {
            name: announced.name(),
            pid: announced.pid,
            process: Process::new(state.wanted.clone(), start),
            outbox,
            first: BTreeMap::new(),
        };
        connected.wanted(&state.wanted);
        connected.send();
        state.processes.insert(number, connected);
        number
    };
    let session = Arc::downgrade(inner);
    let read = thread::Builder::new().name("debugger reads".into());
    let started = read.spawn(move || read_all(&session, number, reader));
    if started.is_err() {
        lock(&inner.state).processes.remove(&number);
    }
    inner.changed();
    started.map(drop)
}

fn write_all(mut writer: Writer, inbox: &mpsc::Receiver<Sent>) {
    // The queue ends when the process is forgotten.
    while let Ok(sent) = inbox.recv() {
        let written = match sent {
            Sent::Text(text) => writer.text(&text),
            Sent::Pong(data) => writer.pong(&data),
            Sent::Close => break,
        };
        if written.is_err() {
            break;
        }
    }
    writer.close();
}

fn read_all(session: &Weak<Inner>, number: u32, mut reader: Reader) {
    while let Ok(Some(message)) = reader.read() {
        let Some(inner) = session.upgrade() else {
            return;
        };
        let mut state = lock(&inner.state);
        let Some(connected) = state.processes.get_mut(&number) else {
            return;
        };
        let text = match message {
            Message::Text(text) => text,
            Message::Ping(data) => {
                let _ = connected.outbox.send(Sent::Pong(data));
                continue;
            }
        };
        let news = connected.process.receive(&text, &*inner.files);
        connected.send();
        let (mut is_seen, mut is_said) = (false, false);
        let mut has_ended = false;
        for (thread, news) in news {
            match news {
                News::Console(message) => {
                    let thread = ThreadKey {
                        process: number,
                        thread,
                    };
                    let _ = inner.said.try_send(Said { thread, message });
                    is_said = true;
                }
                News::Ended => has_ended = true,
                _ => is_seen = true,
            }
        }
        if has_ended {
            let _ = connected.outbox.send(Sent::Close);
        }
        drop(state);
        if is_seen {
            inner.changed();
        } else if is_said {
            (inner.wake)();
        }
    }
    if let Some(inner) = session.upgrade() {
        let was = lock(&inner.state).processes.remove(&number);
        if was.is_some() {
            inner.changed();
        }
    }
}

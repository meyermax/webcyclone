//! The module of a grammar under wasmtime (SEC-1, PL-16, REL-1): a core module of `wasm32-wasip1`, a WASI
//! command that serves requests on stdin until stdin ends.
//!
//! - Imports: only functions of `wasi_snapshot_preview1`, the host writes the ones the guest needs here:
//!   stdin is the next request (the call waits for it), stdout the answer, stderr a short buffer, the
//!   environment empty, the clock stands, the random bytes are zeros. Any other function of WASI the module
//!   imports traps when it is called, with its name; an import of anything else is refused before an instance
//!   is made: a grammar has no files, no network, no processes.
//! - Limits: the time of each request (an epoch deadline, the epoch moves only while a request runs), the
//!   linear memory of the instance, the stack of WASM; the size of an answer and of what it writes to stderr.

use std::{
    fmt,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::{self, Thread},
    time::{Duration, Instant},
};

use wasmtime::{
    Caller, Config, Engine, Extern, ExternType, Linker, Memory, Module, ResourceLimiter, Trap,
    UpdateDeadline,
};

/// The stack of WASM of an instance, as the engine of the plugins has it (docs/decisions/0071). The stack of
/// Rust and C in the linear memory of a module that `plugin-sdk/build-grammar.sh` builds is 16 MiB: this one
/// runs out first, and a recursion too deep is the trap `StackOverflow`.
pub(crate) const WASM_STACK: usize = 2 << 20;

/// The thread that runs an instance: WASM runs on it, and wasmtime and the host need room past [`WASM_STACK`].
pub(crate) const THREAD_STACK: usize = WASM_STACK + (4 << 20);

/// How often the epoch moves while a request runs: how late a deadline may be noticed.
const TICK: Duration = Duration::from_millis(1);

pub(crate) const WASI: &str = "wasi_snapshot_preview1";

/// The engine of the grammars, with epochs, the stack and the cache of compiled code.
pub(crate) fn engine(cache: Option<&std::path::Path>) -> Result<Engine, String> {
    let mut config = Config::new();
    config.epoch_interruption(true);
    config.max_wasm_stack(WASM_STACK);
    if let Some(directory) = cache {
        let mut settings = wasmtime::CacheConfig::new();
        settings.with_directory(directory);
        let cache = wasmtime::Cache::new(settings).map_err(|error| {
            format!(
                "the cache of compiled grammars in {}: {error:#}",
                directory.display()
            )
        })?;
        config.cache(Some(cache));
    }
    Engine::new(&config).map_err(|error| format!("the engine of WASM: {error:#}"))
}

/// Why a module cannot be a grammar, before it runs.
pub(crate) enum NotAGrammar {
    /// Not WebAssembly that wasmtime takes.
    Invalid(String),
    /// It imports what a grammar is not given.
    Imports(Vec<String>),
    /// It has no `_start` or no `memory`.
    Exports(String),
}

/// Compiles a module and checks what it imports and exports.
pub(crate) fn compile(engine: &Engine, bytes: &[u8]) -> Result<Module, NotAGrammar> {
    let module =
        Module::new(engine, bytes).map_err(|error| NotAGrammar::Invalid(format!("{error:#}")))?;
    let foreign: Vec<String> = module
        .imports()
        .filter(|import| import.module() != WASI || !matches!(import.ty(), ExternType::Func(_)))
        .map(|import| format!("{}::{}", import.module(), import.name()))
        .collect();
    if !foreign.is_empty() {
        return Err(NotAGrammar::Imports(foreign));
    }
    let start = module.get_export("_start");
    if !matches!(start, Some(ExternType::Func(ref ty)) if ty.params().len() == 0 && ty.results().len() == 0)
    {
        return Err(NotAGrammar::Exports(
            "a function `_start` of a WASI command".to_owned(),
        ));
    }
    if !matches!(module.get_export("memory"), Some(ExternType::Memory(_))) {
        return Err(NotAGrammar::Exports("a memory `memory`".to_owned()));
    }
    Ok(module)
}

/// What an instance has: its next request, its answer, its limits.
pub(crate) struct State {
    pub limiter: Limiter,
    /// The bytes of the request the guest reads now.
    pub input: Vec<u8>,
    pub read: usize,
    /// What the guest wrote since the request.
    pub output: Vec<u8>,
    pub output_limit: usize,
    pub stderr: Vec<u8>,
    /// When the request that runs must be answered.
    pub deadline: Option<Instant>,
    /// Gives the next request when the guest asks for it, after taking the answer to the one before: `None`
    /// ends stdin. Errors of the host itself end the instance.
    pub next: Next,
    pub ticker: Arc<Ticker>,
    /// Whether the epoch is moved for this instance now.
    pub busy: bool,
}

/// Takes the answer to the request before and gives the next request with its limit; `None` ends stdin.
pub(crate) type Next =
    Box<dyn FnMut(&mut Exchange) -> Result<Option<(Vec<u8>, Duration)>, String> + Send>;

/// What [`State::next`] gets: the answer the guest wrote.
pub(crate) struct Exchange {
    pub answer: Vec<u8>,
}

impl State {
    pub(crate) fn set_busy(&mut self, busy: bool) {
        if busy != self.busy {
            self.busy = busy;
            self.ticker.busy(busy);
        }
    }
}

impl Drop for State {
    fn drop(&mut self) {
        self.set_busy(false);
    }
}

/// `proc_exit` of the guest: the end of the run, not an error of the host.
#[derive(Debug)]
pub(crate) struct Exit(pub i32);

impl fmt::Display for Exit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the grammar exited with {}", self.0)
    }
}

impl std::error::Error for Exit {}

/// The host could not go on with the instance: what the module answered is broken, or a function it may not
/// call was called.
#[derive(Debug)]
pub(crate) struct Refused(pub String);

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refused {}

/// The instance is gone: its memory is not of its plugin any more.
impl Drop for Limiter {
    fn drop(&mut self) {
        self.of_plugin
            .fetch_sub(self.mine, std::sync::atomic::Ordering::SeqCst);
    }
}

/// The memory of an instance, and whether the guest asked for more than it.
pub(crate) struct Limiter {
    pub memory_bytes: usize,
    pub refused: bool,
    /// What the instances of the grammars of its plugin take together, this one too, and how much they may take
    /// (docs/decisions/0084).
    pub of_plugin: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    pub plugin_memory_bytes: usize,
    /// What this instance takes, counted in `of_plugin`.
    pub mine: usize,
}

impl ResourceLimiter for Limiter {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        _: Option<usize>,
    ) -> wasmtime::Result<bool> {
        use std::sync::atomic::Ordering;
        if desired > self.memory_bytes {
            self.refused = true;
            return Ok(false);
        }
        let more = desired.saturating_sub(current.max(self.mine));
        let before = self.of_plugin.fetch_add(more, Ordering::SeqCst);
        if before.saturating_add(more) > self.plugin_memory_bytes {
            self.of_plugin.fetch_sub(more, Ordering::SeqCst);
            self.refused = true;
            return Ok(false);
        }
        self.mine += more;
        Ok(true)
    }

    fn table_growing(
        &mut self,
        _: usize,
        desired: usize,
        _: Option<usize>,
    ) -> wasmtime::Result<bool> {
        Ok(desired <= 1 << 16)
    }

    fn instances(&self) -> usize {
        1
    }

    fn tables(&self) -> usize {
        1
    }

    fn memories(&self) -> usize {
        1
    }
}

/// The deadline of the request that runs, checked at every tick of the epoch.
pub(crate) fn watch_the_time(store: &mut wasmtime::Store<State>) {
    store.set_epoch_deadline(1);
    store.epoch_deadline_callback(|context| {
        Ok(match context.data().deadline {
            Some(deadline) if Instant::now() >= deadline => UpdateDeadline::Interrupt,
            _ => UpdateDeadline::Continue(1),
        })
    });
}

// The errors of WASI preview 1 that the functions return.
const SUCCESS: i32 = 0;
const BADF: i32 = 8;
const FAULT: i32 = 21;
const INVAL: i32 = 28;

/// What the guest may write to stderr: a message of a panic.
const STDERR_LIMIT: usize = 16 << 10;

/// What one call of `fd_read` or `fd_write` may name: Rust names one or two buffers.
const MAX_BUFFERS: u32 = 64;

/// The functions of WASI the host writes for a grammar.
const GIVEN: [&str; 10] = [
    "fd_read",
    "fd_write",
    "environ_sizes_get",
    "environ_get",
    "proc_exit",
    "random_get",
    "clock_time_get",
    "fd_close",
    "fd_seek",
    "fd_fdstat_get",
];

/// The functions of WASI a grammar is given, and a trap with its name for every other one it imports.
pub(crate) fn linker(engine: &Engine, module: &Module) -> wasmtime::Result<Linker<State>> {
    let mut linker = Linker::new(engine);
    linker.func_wrap(WASI, "fd_read", fd_read)?;
    linker.func_wrap(WASI, "fd_write", fd_write)?;
    linker.func_wrap(
        WASI,
        "environ_sizes_get",
        |mut caller: Caller<'_, State>, count: i32, size: i32| {
            Ok(match memory(&mut caller) {
                Some(memory) => {
                    let data = memory.data_mut(&mut caller);
                    if put_u32(data, count, 0) && put_u32(data, size, 0) {
                        SUCCESS
                    } else {
                        FAULT
                    }
                }
                None => FAULT,
            })
        },
    )?;
    linker.func_wrap(
        WASI,
        "environ_get",
        |_: Caller<'_, State>, _: i32, _: i32| Ok(SUCCESS),
    )?;
    linker.func_wrap(
        WASI,
        "proc_exit",
        |_: Caller<'_, State>, code: i32| -> wasmtime::Result<()> {
            Err(wasmtime::Error::new(Exit(code)))
        },
    )?;
    // The keys of hash maps of Rust: the same every time, the module has nothing to hide them from.
    linker.func_wrap(
        WASI,
        "random_get",
        |mut caller: Caller<'_, State>, at: i32, length: i32| {
            let Some(memory) = memory(&mut caller) else {
                return Ok(FAULT);
            };
            let data = memory.data_mut(&mut caller);
            let range =
                (at as u32 as usize)..(at as u32 as usize).saturating_add(length as u32 as usize);
            Ok(match data.get_mut(range) {
                Some(bytes) => {
                    bytes.fill(0);
                    SUCCESS
                }
                None => FAULT,
            })
        },
    )?;
    // The clock of tree-sitter for the limit of a parse, which the host keeps itself: it stands.
    linker.func_wrap(
        WASI,
        "clock_time_get",
        |mut caller: Caller<'_, State>, _: i32, _: i64, at: i32| {
            let Some(memory) = memory(&mut caller) else {
                return Ok(FAULT);
            };
            let data = memory.data_mut(&mut caller);
            let at = at as u32 as usize;
            Ok(match data.get_mut(at..at.saturating_add(8)) {
                Some(bytes) => {
                    bytes.fill(0);
                    SUCCESS
                }
                None => FAULT,
            })
        },
    )?;
    // The streams of C that the module may link but has no files for.
    linker.func_wrap(WASI, "fd_close", |_: Caller<'_, State>, _: i32| Ok(BADF))?;
    linker.func_wrap(
        WASI,
        "fd_seek",
        |_: Caller<'_, State>, _: i32, _: i64, _: i32, _: i32| Ok(BADF),
    )?;
    linker.func_wrap(
        WASI,
        "fd_fdstat_get",
        |_: Caller<'_, State>, _: i32, _: i32| Ok(BADF),
    )?;
    for import in module.imports() {
        let ExternType::Func(ty) = import.ty() else {
            continue;
        };
        if GIVEN.contains(&import.name()) {
            continue;
        }
        let name = import.name().to_owned();
        linker.func_new(WASI, import.name(), ty, move |_, _, _| {
            Err(wasmtime::Error::new(Refused(format!(
                "the grammar called `{name}` of WASI, which a grammar is not given: it has no files, no \
                 network, no processes"
            ))))
        })?;
    }
    Ok(linker)
}

/// `fd_read` of stdin: the rest of the request, or the next request once the guest has read the one before
/// and written its answer. The call waits for it; no code of the module runs meanwhile.
fn fd_read(
    mut caller: Caller<'_, State>,
    fd: i32,
    buffers: i32,
    count: i32,
    read: i32,
) -> wasmtime::Result<i32> {
    let Some(memory) = memory(&mut caller) else {
        return Ok(FAULT);
    };
    if fd != 0 {
        return Ok(BADF);
    }
    let (data, state) = memory.data_and_store_mut(&mut caller);
    let buffers = match buffers_of(data, buffers, count) {
        Ok(buffers) => buffers,
        Err(errno) => return Ok(errno),
    };
    if state.read >= state.input.len() {
        state.deadline = None;
        state.set_busy(false);
        let mut exchange = Exchange {
            answer: std::mem::take(&mut state.output),
        };
        match (state.next)(&mut exchange).map_err(|error| wasmtime::Error::new(Refused(error)))? {
            None => {
                state.input.clear();
                state.read = 0;
                return Ok(if put_u32(data, read, 0) {
                    SUCCESS
                } else {
                    FAULT
                });
            }
            Some((request, limit)) => {
                state.input = request;
                state.read = 0;
                state.deadline = Some(Instant::now() + limit);
                state.set_busy(true);
            }
        }
    }
    let mut total = 0usize;
    for (at, length) in buffers {
        let rest = &state.input[state.read..];
        let n = length.min(rest.len());
        let Some(target) = data.get_mut(at..at + n) else {
            return Ok(FAULT);
        };
        target.copy_from_slice(&rest[..n]);
        state.read += n;
        total += n;
    }
    Ok(if put_u32(data, read, total as u32) {
        SUCCESS
    } else {
        FAULT
    })
}

/// `fd_write` of stdout, the answer, and of stderr, kept short.
fn fd_write(
    mut caller: Caller<'_, State>,
    fd: i32,
    buffers: i32,
    count: i32,
    written: i32,
) -> wasmtime::Result<i32> {
    let Some(memory) = memory(&mut caller) else {
        return Ok(FAULT);
    };
    let (data, state) = memory.data_and_store_mut(&mut caller);
    let buffers = match buffers_of(data, buffers, count) {
        Ok(buffers) => buffers,
        Err(errno) => return Ok(errno),
    };
    let mut total = 0usize;
    for (at, length) in buffers {
        let Some(bytes) = data.get(at..at + length) else {
            return Ok(FAULT);
        };
        match fd {
            1 => {
                if state.output.len() + length > state.output_limit {
                    return Err(wasmtime::Error::new(Refused(format!(
                        "the grammar answered more than {} bytes",
                        state.output_limit
                    ))));
                }
                state.output.extend_from_slice(bytes);
            }
            // What is past the limit is dropped: it is only for the message of a failure.
            2 => {
                let room = STDERR_LIMIT.saturating_sub(state.stderr.len());
                state.stderr.extend_from_slice(&bytes[..length.min(room)]);
            }
            _ => return Ok(BADF),
        }
        total += length;
    }
    Ok(if put_u32(data, written, total as u32) {
        SUCCESS
    } else {
        FAULT
    })
}

fn memory(caller: &mut Caller<'_, State>) -> Option<Memory> {
    caller.get_export("memory").and_then(Extern::into_memory)
}

/// The buffers `(offset, length)` of a list of `iovec` in the memory of the guest, each inside of it.
fn buffers_of(data: &[u8], at: i32, count: i32) -> Result<Vec<(usize, usize)>, i32> {
    let count = u32::try_from(count)
        .ok()
        .filter(|count| *count <= MAX_BUFFERS)
        .ok_or(INVAL)?;
    (0..count)
        .map(|index| {
            let entry = (at as u32 as usize).checked_add(index as usize * 8)?;
            let offset = get_u32(data, entry)? as usize;
            let length = get_u32(data, entry + 4)? as usize;
            (offset.checked_add(length)? <= data.len()).then_some((offset, length))
        })
        .collect::<Option<_>>()
        .ok_or(FAULT)
}

fn get_u32(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

fn put_u32(data: &mut [u8], at: i32, value: u32) -> bool {
    let at = at as u32 as usize;
    match data.get_mut(at..at.saturating_add(4)) {
        Some(bytes) => {
            bytes.copy_from_slice(&value.to_le_bytes());
            true
        }
        None => false,
    }
}

/// How a trap of an instance reads for the user.
pub(crate) enum Stopped {
    TooSlow,
    TooDeep,
    TooBig,
    Refused(String),
    Exited(i32),
    Trap(String),
}

pub(crate) fn stopped(error: &wasmtime::Error, limiter: &Limiter) -> Stopped {
    if let Some(Refused(message)) = error.downcast_ref::<Refused>() {
        return Stopped::Refused(message.clone());
    }
    if let Some(Exit(code)) = error.downcast_ref::<Exit>() {
        return Stopped::Exited(*code);
    }
    // A refused growth ends in an `abort` of the allocator, in a store through a null pointer, or in a loop
    // that asks again: the memory is the reason whatever the trap.
    if limiter.refused {
        return Stopped::TooBig;
    }
    match error.downcast_ref::<Trap>() {
        Some(Trap::Interrupt) => Stopped::TooSlow,
        Some(Trap::StackOverflow) => Stopped::TooDeep,
        _ => Stopped::Trap(format!("{error:#}")),
    }
}

/// Moves the epoch of the engine of the grammars every [`TICK`] while some request runs; sleeps otherwise.
pub(crate) struct Ticker {
    busy: AtomicUsize,
    stop: AtomicBool,
    thread: Thread,
}

impl Ticker {
    pub(crate) fn start(engine: &Engine) -> Result<Arc<Self>, String> {
        let engine = engine.clone();
        let (sender, receiver) = std::sync::mpsc::channel::<Arc<Ticker>>();
        let thread = thread::Builder::new()
            .name("grammar epoch".into())
            .spawn(move || {
                let Ok(ticker) = receiver.recv() else {
                    return;
                };
                let ticker = Arc::downgrade(&ticker);
                loop {
                    let Some(alive) = ticker.upgrade() else {
                        return;
                    };
                    if alive.stop.load(Ordering::SeqCst) {
                        return;
                    }
                    let busy = alive.busy.load(Ordering::SeqCst) > 0;
                    drop(alive);
                    if busy {
                        thread::sleep(TICK);
                        engine.increment_epoch();
                    } else {
                        thread::park();
                    }
                }
            })
            .map_err(|error| format!("no thread for the epoch of the grammars: {error}"))?;
        let ticker = Arc::new(Ticker {
            busy: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
            thread: thread.thread().clone(),
        });
        let _ = sender.send(ticker.clone());
        Ok(ticker)
    }

    fn busy(&self, busy: bool) {
        if busy {
            if self.busy.fetch_add(1, Ordering::SeqCst) == 0 {
                self.thread.unpark();
            }
        } else {
            self.busy.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

impl Drop for Ticker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.thread.unpark();
    }
}

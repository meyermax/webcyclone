//! The module of the converter under wasmtime (SEC-1, PL-16, REL-1).
//!
//! - The module is a core module of `wasm32-wasip1`, a WASI command. It imports five functions and the
//!   host gives exactly these, written here: stdin is the source of one file, stdout and stderr are
//!   buffers with a limit, the environment is empty, `proc_exit` ends the run. No files, no clock, no
//!   randomness, no network exist for it: a module that imported more would not instantiate.
//! - A new instance for every file: the memory of a conversion goes away with it, and a trap ends one
//!   file, not the host.
//! - Limits: the linear memory of an instance ([`Limits::memory_bytes`]), the stack of WASM
//!   ([`WASM_STACK`], the thread that runs it has more), the time (an epoch deadline at the end of the
//!   conversion of the whole plugin, moved by a watchdog thread).

use std::{
    fmt,
    path::Path,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use wasmtime::{
    Cache, CacheConfig, Caller, Config, Engine, Extern, InstancePre, Linker, Memory, Module,
    ResourceLimiter, Store, Trap, UpdateDeadline,
};

/// The module, built by `scripts/build-plugin-typescript.sh` from `guest/`.
pub(crate) const MODULE: &[u8] = include_bytes!("../module/typescript.wasm");

/// The stack of WASM of an instance, as the host of plugins has it (docs/plans/stage-4/report-step-1-engine.md,
/// question 4). The parser of oxc recurses on nesting: this takes brackets nested 3848 deep, `?:` 6885, calls
/// 2043, arrows 5030 (`examples/measure.rs`); a deeper source is the error `plugin.too-deep`, not a crash. The
/// stack of Rust in the linear memory of the module is 16 MiB (`scripts/build-plugin-typescript.sh`), so this one
/// runs out first.
pub const WASM_STACK: usize = 2 << 20;

/// The stack of the thread that runs the module: WASM runs on it, and wasmtime needs room past
/// [`WASM_STACK`] for itself and for the host.
pub(crate) const THREAD_STACK: usize = WASM_STACK + (4 << 20);

/// The limits of one conversion of a plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The size of a file.
    pub file_bytes: usize,
    /// The size of all the files of the plugin.
    pub plugin_bytes: usize,
    /// The number of files of the plugin.
    pub files: usize,
    /// The linear memory of the instance that converts one file.
    pub memory_bytes: usize,
    /// The whole conversion of the plugin.
    pub time: Duration,
}

impl Default for Limits {
    /// A plugin of a thousand files of 10 000 lines each would pass; a source that is no plugin does not:
    /// 10 000 lines take 0.3–0.4 MB and 6 MB of memory to convert.
    fn default() -> Self {
        Self {
            file_bytes: 4 << 20,
            plugin_bytes: 16 << 20,
            files: 1000,
            memory_bytes: 256 << 20,
            time: Duration::from_secs(10),
        }
    }
}

/// How a run of the module on one file ended.
#[derive(Debug)]
pub(crate) enum Run {
    /// The bytes the guest wrote to stdout.
    Answer(Vec<u8>),
    /// The stack of WASM is exhausted.
    TooDeep,
    /// The deadline passed.
    TooSlow,
    /// The memory of the instance is exhausted.
    TooBig,
    /// Anything else: a defect of the converter. What it wrote to stderr is part of the text.
    Failed(String),
}

/// The engine of wasmtime with the module compiled for it.
pub(crate) struct Sandbox {
    engine: Engine,
    pre: InstancePre<State>,
}

/// `proc_exit` of the guest: not an error of the host, the end of the run.
#[derive(Debug)]
struct Exit(i32);

impl fmt::Display for Exit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the converter exited with {}", self.0)
    }
}

impl std::error::Error for Exit {}

struct State {
    input: Vec<u8>,
    read: usize,
    stdout: Vec<u8>,
    stdout_limit: usize,
    stderr: Vec<u8>,
    limiter: Limiter,
}

/// What the guest may write to stderr: a panic message.
const STDERR_LIMIT: usize = 16 << 10;

/// What one call of `fd_read` or `fd_write` may name: Rust names one or two buffers.
const MAX_BUFFERS: u32 = 64;

/// The memory of an instance, and whether the guest asked for more than it.
struct Limiter {
    memory_bytes: usize,
    refused: bool,
}

impl ResourceLimiter for Limiter {
    fn memory_growing(
        &mut self,
        _current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        if desired > self.memory_bytes {
            self.refused = true;
            return Ok(false);
        }
        Ok(true)
    }

    fn table_growing(
        &mut self,
        _current: usize,
        desired: usize,
        _maximum: Option<usize>,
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

// The errors of WASI preview 1 that the five functions return.
const SUCCESS: i32 = 0;
const BADF: i32 = 8;
const FAULT: i32 = 21;
const INVAL: i32 = 28;
const NOSPC: i32 = 51;

const WASI: &str = "wasi_snapshot_preview1";

impl Sandbox {
    /// Compiles the module, or takes the compiled code from the cache in `cache`. The first compilation
    /// takes a fraction of a second: call it in the background (AR-4).
    pub fn new(cache: Option<&Path>) -> Result<Self, String> {
        let mut config = Config::new();
        config.epoch_interruption(true);
        config.max_wasm_stack(WASM_STACK);
        if let Some(directory) = cache {
            let mut cache = CacheConfig::new();
            cache.with_directory(directory);
            let cache = Cache::new(cache).map_err(|error| {
                format!(
                    "the cache of compiled code in {}: {error}",
                    directory.display()
                )
            })?;
            config.cache(Some(cache));
        }
        let engine =
            Engine::new(&config).map_err(|error| format!("the engine of WASM: {error}"))?;
        let module = Module::new(&engine, MODULE)
            .map_err(|error| format!("the module of the converter: {error}"))?;
        let pre = linker(&engine)
            .and_then(|linker| linker.instantiate_pre(&module))
            .map_err(|error| format!("the imports of the module of the converter: {error}"))?;
        Ok(Self { engine, pre })
    }

    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// Runs the converter on the bytes of one file in a new instance. Call it on a thread with
    /// [`THREAD_STACK`] of stack.
    pub fn run(&self, input: &[u8], memory_bytes: usize, deadline: Instant) -> Run {
        // A deadline that passed already is no check here: the instance is interrupted by the epoch at the
        // next tick of the watchdog, the one way a conversion ends on time.
        let mut store = Store::new(
            &self.engine,
            State {
                input: input.to_vec(),
                read: 0,
                stdout: Vec::new(),
                // The JavaScript is not longer than the source; the imports and the problems take less
                // than the source again, and the guest stops at a hundred problems.
                stdout_limit: input.len().saturating_mul(2).saturating_add(1 << 20),
                stderr: Vec::new(),
                limiter: Limiter {
                    memory_bytes,
                    refused: false,
                },
            },
        );
        store.limiter(|state| &mut state.limiter);
        store.set_epoch_deadline(1);
        store.epoch_deadline_callback(move |_| {
            Ok(if Instant::now() >= deadline {
                UpdateDeadline::Interrupt
            } else {
                UpdateDeadline::Continue(1)
            })
        });
        let result = self
            .pre
            .instantiate(&mut store)
            .and_then(|instance| instance.get_typed_func::<(), ()>(&mut store, "_start"))
            .and_then(|start| start.call(&mut store, ()));
        let state = store.into_data();
        let stderr = String::from_utf8_lossy(&state.stderr).trim().to_owned();
        let error = match result {
            Ok(()) => return Run::Answer(state.stdout),
            Err(error) => error,
        };
        if let Some(Exit(code)) = error.downcast_ref::<Exit>() {
            return if *code == 0 {
                Run::Answer(state.stdout)
            } else {
                Run::Failed(format!("the converter exited with {code}: {stderr}"))
            };
        }
        match error.downcast_ref::<Trap>() {
            Some(Trap::StackOverflow) => return Run::TooDeep,
            Some(Trap::Interrupt) => return Run::TooSlow,
            _ => {}
        }
        // A refused growth ends in an `abort` of the allocator of Rust: a trap `unreachable`.
        if state.limiter.refused {
            return Run::TooBig;
        }
        Run::Failed(if stderr.is_empty() {
            format!("{error:#}")
        } else {
            format!("{error:#}: {stderr}")
        })
    }
}

/// The five imports of the module and nothing else.
fn linker(engine: &Engine) -> wasmtime::Result<Linker<State>> {
    let mut linker = Linker::new(engine);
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
        |_: Caller<'_, State>, _environ: i32, _buffer: i32| Ok(SUCCESS),
    )?;
    linker.func_wrap(
        WASI,
        "proc_exit",
        |_: Caller<'_, State>, code: i32| -> wasmtime::Result<()> {
            Err(wasmtime::Error::new(Exit(code)))
        },
    )?;
    linker.func_wrap(
        WASI,
        "fd_read",
        |mut caller: Caller<'_, State>, fd: i32, buffers: i32, count: i32, read: i32| {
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
        },
    )?;
    linker.func_wrap(
        WASI,
        "fd_write",
        |mut caller: Caller<'_, State>, fd: i32, buffers: i32, count: i32, written: i32| {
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
                        if state.stdout.len() + length > state.stdout_limit {
                            return Ok(NOSPC);
                        }
                        state.stdout.extend_from_slice(bytes);
                    }
                    // What is past the limit of stderr is dropped: it is only for the message of a failure.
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
        },
    )?;
    Ok(linker)
}

fn memory(caller: &mut Caller<'_, State>) -> Option<Memory> {
    caller.get_export("memory").and_then(Extern::into_memory)
}

/// The buffers `(offset, length)` of a list of `iovec` in the memory of the guest, each inside of it; the
/// error of WASI otherwise.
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
    match data.get_mut(at..at + 4) {
        Some(target) => {
            target.copy_from_slice(&value.to_le_bytes());
            true
        }
        None => false,
    }
}

/// Moves the epoch of the engine once the deadline passed, and then every few milliseconds until it is
/// dropped: the deadline callback of every store of the engine compares the time with its own deadline.
/// Without a conversion nothing wakes up.
pub(crate) struct Watchdog {
    stop: Option<mpsc::Sender<()>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Watchdog {
    pub fn start(engine: &Engine, deadline: Instant) -> Self {
        let (stop, stopped) = mpsc::channel::<()>();
        let engine = engine.clone();
        let thread = thread::Builder::new()
            .name("typescript-watchdog".to_owned())
            .spawn(move || {
                let mut wait = deadline.saturating_duration_since(Instant::now());
                while let Err(mpsc::RecvTimeoutError::Timeout) = stopped.recv_timeout(wait) {
                    engine.increment_epoch();
                    wait = Duration::from_millis(5);
                }
            })
            .ok();
        Self {
            stop: Some(stop),
            thread,
        }
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        self.stop.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

//! What every variant shares: the engine of wasmtime, the thread that moves the epoch, the measures.

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use wasmtime::{Cache, CacheConfig, Config, Engine};

/// The root of the probe: `prototype/stage4/engine`.
pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("the probe has a root").to_path_buf()
}

/// Where the probe keeps what it builds and caches: outside of the repository.
pub fn scratch() -> PathBuf {
    let directory = std::env::var_os("PROBE_SCRATCH")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("webcyclone-stage4-engine-probe"));
    std::fs::create_dir_all(&directory).expect("a scratch directory");
    directory
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// The cache of compiled code of wasmtime in `scratch()/cache`.
    pub cache: bool,
    /// Fuel instead of epochs alone (question 4: what it costs).
    pub fuel: bool,
    /// Epoch checks in the compiled code.
    pub epochs: bool,
    /// `Config::max_wasm_stack`, 0: the default (512 KiB); the stack of a fiber is 1 MiB more.
    pub wasm_stack: usize,
}

pub fn engine(options: Options) -> Engine {
    let mut config = Config::new();
    config.epoch_interruption(options.epochs);
    config.consume_fuel(options.fuel);
    if options.wasm_stack > 0 {
        config.max_wasm_stack(options.wasm_stack);
        config.async_stack_size(options.wasm_stack + (1 << 20));
    }
    if options.cache {
        let mut cache = CacheConfig::new();
        cache.with_directory(scratch().join("cache"));
        config.cache(Some(Cache::new(cache).expect("a cache")));
    }
    Engine::new(&config).expect("an engine")
}

/// Moves the epoch of the engine every `period` while it lives (question 4: who moves it).
pub struct Ticker {
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Ticker {
    pub fn start(engine: &Engine, period: Duration) -> Ticker {
        let stop = Arc::new(AtomicBool::new(false));
        let thread = thread::Builder::new()
            .name("epoch".into())
            .spawn({
                let engine = engine.clone();
                let stop = stop.clone();
                move || {
                    while !stop.load(Ordering::Relaxed) {
                        thread::sleep(period);
                        engine.increment_epoch();
                    }
                }
            })
            .expect("a thread");
        Ticker { stop, thread: Some(thread) }
    }
}

impl Drop for Ticker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The resident memory of this process, KiB, as `ps` says (no `unsafe` for `task_info`).
pub fn rss_kib() -> u64 {
    let output = Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&output.stdout).trim().parse().expect("a number from ps")
}

/// Durations of repeated runs: median and worst.
#[derive(Default)]
pub struct Samples {
    values: Vec<Duration>,
}

impl Samples {
    pub fn add(&mut self, value: Duration) {
        self.values.push(value);
    }

    pub fn time<R>(&mut self, work: impl FnOnce() -> R) -> R {
        let start = Instant::now();
        let result = work();
        self.add(start.elapsed());
        result
    }

    pub fn median(&self) -> Duration {
        let mut sorted = self.values.clone();
        sorted.sort();
        sorted.get(sorted.len() / 2).copied().unwrap_or_default()
    }

    pub fn worst(&self) -> Duration {
        self.values.iter().max().copied().unwrap_or_default()
    }

    pub fn best(&self) -> Duration {
        self.values.iter().min().copied().unwrap_or_default()
    }

    pub fn line(&self, what: &str) -> String {
        format!(
            "{what}: median {}, worst {}, best {} ({} runs)",
            ms(self.median()),
            ms(self.worst()),
            ms(self.best()),
            self.values.len()
        )
    }
}

pub fn ms(duration: Duration) -> String {
    format!("{:.3} ms", duration.as_secs_f64() * 1000.0)
}

/// The files of a plugin directory, paths relative to it with `/`.
pub fn plugin_files(directory: &Path) -> Vec<(String, String)> {
    fn walk(root: &Path, directory: &Path, files: &mut Vec<(String, String)>) {
        let mut entries: Vec<_> = std::fs::read_dir(directory)
            .expect("a plugin directory")
            .map(|entry| entry.expect("an entry").path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(root, &path, files);
            } else if path.extension().is_some_and(|extension| extension == "js") {
                let relative = path.strip_prefix(root).expect("inside").to_string_lossy().replace('\\', "/");
                files.push((relative, std::fs::read_to_string(&path).expect("a text file")));
            }
        }
    }
    let mut files = Vec::new();
    walk(directory, directory, &mut files);
    files
}

pub fn block_on<F: std::future::Future>(future: F) -> F::Output {
    futures_lite::future::block_on(future)
}

/// The size of a file, bytes.
pub fn size(path: &Path) -> u64 {
    std::fs::metadata(path).map(|metadata| metadata.len()).unwrap_or(0)
}

/// A timer without a runtime: a thread and a channel, like the watchdog of the core.
pub async fn sleep(duration: Duration) -> Option<()> {
    let (sender, receiver) = async_channel::bounded(1);
    std::thread::spawn(move || {
        std::thread::sleep(duration);
        let _ = sender.send_blocking(());
    });
    receiver.recv().await.ok()
}

//! The converter of TypeScript of third-party plugins (PL-1, PL-16, SEC-1, docs/decisions/0072).
//!
//! The draft of a third-party plugin is TypeScript; QuickJS runs JavaScript. Types become blanks: every line
//! and every UTF-16 column of the JavaScript is the one of the TypeScript, no source map is needed, and a
//! place in the stack of QuickJS is a place in the source ([`position::of_engine`]). What is more than types
//! is refused with its place.
//!
//! The source is hostile input, and a parser that recurses on it overflows any stack of a thread and aborts
//! the process (docs/decisions/0069). So the parser runs in a WASM module of its own — `module/typescript.wasm`,
//! built from `guest/` by `scripts/build-plugin-typescript.sh` — under wasmtime, a new instance for every file,
//! with limits of time, memory and stack ([`Limits`], [`WASM_STACK`]). A trap is an error with a code; the
//! next conversion works.
//!
//! Everything that waits runs on a thread of its own and the caller gets a future (AR-4): the compilation of
//! the module ([`Converter::start`]) and every conversion ([`Converter::convert`],
//! [`Converter::convert_folder`]).
//!
//! Not here: the watcher of the folders of plugins, the pause and the gluing of edits (step 4), the frozen
//! plugin (step 10, [`fingerprint`] is for it), the engine that runs the JavaScript (`plugin_host`).

mod answer;
mod fingerprint;
mod folder;
mod graph;
pub mod position;
mod problem;
mod sandbox;

use std::{collections::BTreeMap, path::PathBuf, sync::Arc, thread, time::Instant};

pub use fingerprint::fingerprint;
pub use folder::{MAX_ENTRIES, read_folder};
pub use graph::{Converted, ConvertedFile, Import, ImportKind, SDK_MODULE};
pub use problem::{Code, Place, Problem};
pub use sandbox::{Limits, WASM_STACK};

/// The module compiled for its engine. Cheap to clone; every conversion has instances of its own.
#[derive(Clone)]
pub struct Converter {
    sandbox: Arc<sandbox::Sandbox>,
}

impl Converter {
    /// Compiles the module on a thread of its own (AR-4): 0.1–0.5 s the first time, a few milliseconds when
    /// the compiled code is in `cache`, a directory the caller owns. `None`: no cache, a compilation every
    /// time.
    pub fn start(
        cache: Option<PathBuf>,
    ) -> impl Future<Output = Result<Converter, Vec<Problem>>> + Send + 'static {
        in_background(move || {
            sandbox::Sandbox::new(cache.as_deref())
                .map(|sandbox| Converter {
                    sandbox: Arc::new(sandbox),
                })
                .map_err(|error| {
                    vec![Problem::new(
                        Code::ConverterFailed,
                        None,
                        format!("the converter of TypeScript cannot start: {error}"),
                        "a converter that starts",
                        "report it as a defect of WebCyclone",
                    )]
                })
        })
    }

    /// The plugin of `files` — paths from its folder with `/` and their TypeScript — from `entry` along its
    /// imports, on a thread of its own (AR-4). Every problem of every file comes back at once.
    pub fn convert(
        &self,
        files: BTreeMap<String, String>,
        entry: String,
        limits: Limits,
    ) -> impl Future<Output = Result<Converted, Vec<Problem>>> + Send + 'static {
        let sandbox = self.sandbox.clone();
        in_background(move || graph::convert(&sandbox, &files, &entry, &limits))
    }

    /// One file without following its imports, on a thread of its own: its JavaScript and its imports with
    /// their places, or its problems. `path` only names the file in the places of the problems.
    pub fn convert_file(
        &self,
        path: String,
        text: String,
        limits: Limits,
    ) -> impl Future<Output = Result<ConvertedFile, Vec<Problem>>> + Send + 'static {
        let sandbox = self.sandbox.clone();
        in_background(move || {
            let deadline = Instant::now() + limits.time;
            let _watchdog = sandbox::Watchdog::start(sandbox.engine(), deadline);
            graph::convert_file(&sandbox, &path, &text, &limits, deadline)
                .map(|file| file.into_public(&text))
                .map_err(|failed| failed.problems)
        })
    }

    /// [`read_folder`] and [`Converter::convert`] on one thread of the background.
    pub fn convert_folder(
        &self,
        root: PathBuf,
        entry: String,
        limits: Limits,
    ) -> impl Future<Output = Result<Converted, Vec<Problem>>> + Send + 'static {
        let sandbox = self.sandbox.clone();
        in_background(move || {
            let files = read_folder(&root, &limits)?;
            graph::convert(&sandbox, &files, &entry, &limits)
        })
    }
}

/// A conversion that failed outside of the converter: no thread, or a panic of it.
fn failed(what: &str) -> Vec<Problem> {
    vec![Problem::new(
        Code::ConverterFailed,
        None,
        format!("the converter of TypeScript failed: {what}"),
        "a conversion that ends with JavaScript or with problems of the plugin",
        "report it as a defect of WebCyclone",
    )]
}

/// Runs `work` on a new thread with the stack the module needs and gives its result to a future that any
/// executor can wait for. A panic of the thread is a failure of the converter, never of the caller.
fn in_background<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Vec<Problem>> + Send + 'static,
) -> impl Future<Output = Result<T, Vec<Problem>>> + Send + 'static {
    let (sender, receiver) = async_channel::bounded(1);
    let spawned = thread::Builder::new()
        .name("typescript".to_owned())
        .stack_size(sandbox::THREAD_STACK)
        .spawn(move || {
            let _ = sender.send_blocking(work());
        });
    async move {
        if let Err(error) = spawned {
            return Err(failed(&format!("no thread for it: {error}")));
        }
        receiver
            .recv()
            .await
            .unwrap_or_else(|_| Err(failed("its thread ended without an answer")))
    }
}

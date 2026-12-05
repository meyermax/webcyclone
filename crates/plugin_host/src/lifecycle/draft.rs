//! A draft: the folder of a plugin with its TypeScript becomes the JavaScript the engine runs (PL-21,
//! docs/decisions/0072, 0076). The converter is a module of WASM of its own; it is made by the first draft that
//! is woken, on a thread of its own, with its compiled code in the data of the application.

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use webcyclone_core::api::errors::ApiError;
use webcyclone_plugin_typescript::{Converter, Limits, Problem, fingerprint, read_folder};

use super::frozen::in_snapshot;
use crate::{Code, Link, SourceFile, lock};

/// A draft that could not be made, with the fingerprint of the files it was made of when they were read.
pub(crate) struct Failed {
    pub(crate) fingerprint: Option<String>,
    pub(crate) errors: Vec<ApiError>,
}

impl Failed {
    fn unread(errors: Vec<ApiError>) -> Self {
        Self {
            fingerprint: None,
            errors,
        }
    }
}

/// The JavaScript of a plugin, made from its sources as they were on the disk.
pub(crate) struct Draft {
    pub(crate) code: Code,
    /// Of the TypeScript it was made of and of its entry: the same files make the same draft.
    pub(crate) fingerprint: String,
    /// The TypeScript of the modules of its graph by their paths: what a freeze keeps (PL-21).
    pub(crate) sources: BTreeMap<String, String>,
    /// The modules in the order of the graph, the entry last.
    pub(crate) order: Vec<String>,
}

/// How long the converter stays without a draft to convert before it is let go: it is needed only when a draft is
/// loaded or reloaded, and it costs tens of megabytes (review B, finding 4).
pub(crate) const CONVERTER_IDLE: Duration = Duration::from_secs(60);

/// The converter of the process: made when a draft needs it, let go after [`CONVERTER_IDLE`] without use.
pub(crate) struct Drafts {
    cache: Option<PathBuf>,
    limits: Limits,
    slot: Arc<Mutex<Slot>>,
    idle: Duration,
}

/// Where the converter is in its life.
enum Slot {
    None,
    /// Being made; the channel is closed when it is.
    Starting(async_channel::Receiver<()>),
    Ready {
        converter: Converter,
        used: Instant,
    },
    /// It could not start: the error stands for the run.
    Failed(ApiError),
}

impl Drafts {
    pub(crate) fn new(cache: Option<PathBuf>) -> Self {
        Self::with_idle(cache, CONVERTER_IDLE)
    }

    pub(crate) fn with_idle(cache: Option<PathBuf>, idle: Duration) -> Self {
        Self {
            cache,
            limits: Limits::default(),
            slot: Arc::new(Mutex::new(Slot::None)),
            idle,
        }
    }

    /// Whether the converter was asked for and is not let go: it is made or being made (the report of the startup,
    /// docs/decisions/0083; review B, finding 4).
    pub(crate) fn is_started(&self) -> bool {
        matches!(*lock(&self.slot), Slot::Ready { .. } | Slot::Starting(_))
    }

    /// The converter; a call when there is none starts the thread that makes it. Whoever waits may go away: the
    /// thread ends its work for the next one.
    async fn converter(&self) -> Result<Converter, ApiError> {
        loop {
            let starting = {
                let mut slot = lock(&self.slot);
                match &mut *slot {
                    Slot::Ready { converter, used } => {
                        *used = Instant::now();
                        return Ok(converter.clone());
                    }
                    Slot::Failed(error) => return Err(error.clone()),
                    Slot::Starting(done) => done.clone(),
                    Slot::None => {
                        let (done, starting) = async_channel::bounded(1);
                        *slot = Slot::Starting(starting.clone());
                        drop(slot);
                        self.start(done);
                        starting
                    }
                }
            };
            // Ends when the channel is closed.
            let _ = starting.recv().await;
        }
    }

    /// Makes the converter on a thread of its own; then that thread lets it go once nobody used it for the idle
    /// time — a sleep until then, no waking in between.
    fn start(&self, done: async_channel::Sender<()>) {
        let (cache, slot, idle) = (self.cache.clone(), self.slot.clone(), self.idle);
        let spawned = thread::Builder::new()
            .name("typescript".into())
            .spawn(move || {
                let started = futures_lite::future::block_on(Converter::start(cache));
                let started = started.map_err(|problems| {
                    let problem = problems.into_iter().next();
                    problem.map_or_else(
                        || ApiError::new("plugin.converter-failed", "converter", "", "", ""),
                        |problem| problem.api_error("converter"),
                    )
                });
                let ready = started.is_ok();
                *lock(&slot) = match started {
                    Ok(converter) => Slot::Ready {
                        converter,
                        used: Instant::now(),
                    },
                    Err(error) => Slot::Failed(error),
                };
                done.close();
                if ready {
                    let_go_when_idle(&slot, idle);
                }
            });
        if let Err(error) = spawned {
            *lock(&self.slot) = Slot::Failed(ApiError::new(
                "plugin.converter-failed",
                "converter",
                format!("no thread for the converter of TypeScript: {error}"),
                "a converter that starts",
                "close some programs and reload the plugin",
            ));
        }
    }

    /// Makes the converter now, so that the first draft does not wait for it.
    pub(crate) async fn prepare(&self) -> Result<(), ApiError> {
        self.converter().await.map(drop)
    }
}

/// Sleeps until the converter was not used for `idle`, then lets it go: a conversion that runs keeps its own copy.
fn let_go_when_idle(slot: &Mutex<Slot>, idle: Duration) {
    loop {
        let used = match &*lock(slot) {
            Slot::Ready { used, .. } => *used,
            _ => return,
        };
        let since = used.elapsed();
        if since < idle {
            thread::sleep(idle - since);
            continue;
        }
        let mut slot = lock(slot);
        if let Slot::Ready { used, .. } = &*slot
            && used.elapsed() >= idle
        {
            *slot = Slot::None;
            return;
        }
    }
}

impl Drafts {


    /// The draft of the plugin in `folder` from `main`; `None` when its files are the ones of `unchanged`, a
    /// fingerprint of a draft before. Reads the disk and converts on threads of their own (AR-4). Every problem
    /// of every file comes back.
    pub(crate) async fn make(
        &self,
        id: &str,
        folder: PathBuf,
        main: String,
        unchanged: Option<String>,
    ) -> Result<Option<Draft>, Failed> {
        let converter = self
            .converter()
            .await
            .map_err(|error| Failed::unread(vec![error]))?;
        let limits = self.limits.clone();
        let (sender, receiver) = async_channel::bounded(1);
        // The disk is read on a thread, not on the one that asks (AR-4).
        let reading = limits.clone();
        let spawned = thread::Builder::new()
            .name("plugin files".into())
            .spawn(move || {
                let _ = sender.send_blocking(read_folder(&folder, &reading));
            });
        let errors = |problems: Vec<Problem>| -> Vec<ApiError> {
            problems
                .iter()
                .map(|problem| problem.api_error(id))
                .collect()
        };
        let unread = || {
            vec![ApiError::new(
                "plugin.converter-failed",
                format!("plugin {id}"),
                "the files of the plugin could not be read: no thread for it",
                "a thread that reads the files",
                "close some programs, then change a file of the plugin to load it again",
            )]
        };
        if spawned.is_err() {
            return Err(Failed::unread(unread()));
        }
        let files: BTreeMap<String, String> = match receiver.recv().await {
            Ok(read) => read.map_err(|problems| Failed::unread(errors(problems)))?,
            Err(_) => return Err(Failed::unread(unread())),
        };
        let sources = files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_bytes()));
        let fingerprint = format!("{} {main}", fingerprint(sources));
        if unchanged.as_ref() == Some(&fingerprint) {
            return Ok(None);
        }
        let converted = converter
            .convert(files.clone(), main.clone(), limits)
            .await
            .map_err(|problems| Failed {
                fingerprint: Some(fingerprint.clone()),
                errors: errors(problems),
            })?;
        let sources = converted.order.iter().filter_map(|module| {
            let text = files.get(module)?;
            Some((module.clone(), text.clone()))
        });
        let sources = sources.collect();
        let files = converted.order.iter().filter_map(|module| {
            let text = converted.modules.get(module)?;
            Some(SourceFile {
                path: module.clone(),
                text: text.clone(),
            })
        });
        let links = converted
            .imports
            .iter()
            .map(|((module, specifier), target)| Link {
                module: module.clone(),
                specifier: specifier.clone(),
                target: target.clone(),
            });
        Ok(Some(Draft {
            code: Code::Source {
                files: files.collect(),
                main: converted.entry.clone(),
                links: links.collect(),
            },
            fingerprint,
            sources,
            order: converted.order.clone(),
        }))
    }

    /// The JavaScript of the snapshot of a frozen plugin, with the paths of the snapshot (`frozen/src/main.ts`):
    /// its bytecode is made from it. The problems are at their places in the snapshot.
    pub(crate) async fn snapshot(
        &self,
        id: &str,
        modules: BTreeMap<String, String>,
        main: String,
    ) -> Result<Code, Vec<ApiError>> {
        let converter = self.converter().await.map_err(|error| vec![error])?;
        let converted = converter.convert(modules, main, self.limits.clone()).await;
        let converted = converted.map_err(|problems| {
            let errors = problems.iter().map(|problem| {
                let mut error = problem.api_error(id);
                if let Some(source) = &mut error.source {
                    source.path = in_snapshot(&source.path);
                }
                error.place =
                    error
                        .place
                        .replacen(", file ", &format!(", file {}", in_snapshot("")), 1);
                error
            });
            errors.collect::<Vec<_>>()
        })?;
        let files = converted.order.iter().filter_map(|module| {
            let text = converted.modules.get(module)?;
            Some(SourceFile {
                path: module.clone(),
                text: text.clone(),
            })
        });
        let links = converted
            .imports
            .iter()
            .map(|((module, specifier), target)| Link {
                module: module.clone(),
                specifier: specifier.clone(),
                target: target.clone(),
            });
        let code = Code::Source {
            files: files.collect(),
            main: converted.entry.clone(),
            links: links.collect(),
        };
        Ok(code)
    }
}

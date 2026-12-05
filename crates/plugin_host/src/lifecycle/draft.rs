//! A draft: the folder of a plugin with its TypeScript becomes the JavaScript the engine runs (PL-21,
//! docs/decisions/0072, 0076). The converter is a module of WASM of its own; it is made by the first draft that
//! is woken, on a thread of its own, with its compiled code in the data of the application.

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use webcyclone_core::api::errors::ApiError;
use webcyclone_plugin_typescript::{Converter, Limits, Problem, fingerprint, read_folder};

use super::frozen::in_snapshot;
use crate::{Code, Link, SourceFile};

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

/// The converter of the process, made once when the first draft needs it.
pub(crate) struct Drafts {
    cache: Option<PathBuf>,
    limits: Limits,
    started: AtomicBool,
    converter: Arc<OnceLock<Result<Converter, ApiError>>>,
    /// Closed when `converter` is set.
    done: (async_channel::Sender<()>, async_channel::Receiver<()>),
}

impl Drafts {
    pub(crate) fn new(cache: Option<PathBuf>) -> Self {
        Self {
            cache,
            limits: Limits::default(),
            started: AtomicBool::new(false),
            converter: Arc::default(),
            done: async_channel::bounded(1),
        }
    }

    /// The converter; the first call starts the thread that makes it. Whoever waits may go away: the thread
    /// ends its work for the next one.
    async fn converter(&self) -> Result<Converter, ApiError> {
        if !self.started.swap(true, Ordering::SeqCst) {
            let (cache, converter, done) = (
                self.cache.clone(),
                self.converter.clone(),
                self.done.0.clone(),
            );
            let spawned = thread::Builder::new()
                .name("typescript start".into())
                .spawn(move || {
                    let started = futures_lite::future::block_on(Converter::start(cache));
                    let started = started.map_err(|problems| {
                        let problem = problems.into_iter().next();
                        problem.map_or_else(
                            || ApiError::new("plugin.converter-failed", "converter", "", "", ""),
                            |problem| problem.api_error("converter"),
                        )
                    });
                    let _ = converter.set(started);
                    done.close();
                });
            if let Err(error) = spawned {
                let _ = self.converter.set(Err(ApiError::new(
                    "plugin.converter-failed",
                    "converter",
                    format!("no thread for the converter of TypeScript: {error}"),
                    "a converter that starts",
                    "close some programs and reload the plugin",
                )));
                self.done.0.close();
            }
        }
        if self.converter.get().is_none() {
            let _ = self.done.1.recv().await;
        }
        match self.converter.get() {
            Some(converter) => converter.clone(),
            None => Err(ApiError::new(
                "plugin.converter-failed",
                "converter",
                "the converter of TypeScript did not start",
                "a converter that starts",
                "report it as a defect of WebCyclone",
            )),
        }
    }

    /// Makes the converter now, so that the first draft does not wait for it.
    pub(crate) async fn prepare(&self) -> Result<(), ApiError> {
        self.converter().await.map(drop)
    }

    /// Whether the converter was asked for: it is made or being made.
    pub(crate) fn is_started(&self) -> bool {
        self.started.load(Ordering::SeqCst)
    }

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

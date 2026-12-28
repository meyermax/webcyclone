//! The grammars of tree-sitter of the languages of plugins (PL-11, PL-16, AR-4, AR-5, SEC-1, REL-1,
//! docs/decisions/0080).
//!
//! A grammar is code of the author of a plugin. Its module — the runtime of tree-sitter, the grammar and the
//! guest of `plugin-sdk/grammar`, built by `plugin-sdk/build-grammar.sh` — is the second kind of module of the
//! host, next to the engine of QuickJS: a core module of `wasm32-wasip1` without the system ([`sandbox`]),
//! compiled once for every version of its bytes on the thread of the first document that needs it, with the
//! cache of wasmtime in the data directory. Every document of the language has its own instance on a thread of
//! its own: the editor sends it the edits and the text, and gets the colours as data ([`Colours`]) when they
//! are ready; typing never waits for it (AR-4).
//!
//! A grammar that loops, takes too much memory, recurses too deep, is not a module or imports what it is not
//! given ends with an error and a state ([`GrammarState`]); its instance is thrown away, the document stays
//! without colours, the application goes on (REL-1).

mod protocol;
mod sandbox;

use std::{
    collections::{BTreeSet, HashMap},
    fs,
    ops::Range,
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

use sha2::{Digest, Sha256};
use wasmtime::{Engine, InstancePre, Module, Store};
use webcyclone_plugin_api::{
    errors::{ApiError, SourcePlace},
    languages,
    text::Position,
};

use protocol::{Answer, Coloured, Queries};
pub use protocol::{GrammarEdit, Look, Piece, Symbol};
use sandbox::{Exchange, Limiter, NotAGrammar, State, Stopped, Ticker};

use crate::lock;

/// What a grammar may take (PL-16).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GrammarLimits {
    /// One request: the queries at the start, or a text after its edits. A parse of 10 000 lines takes tens of
    /// milliseconds.
    pub call: Duration,
    /// The linear memory of an instance; the tree of 10 000 lines takes about 13 MiB.
    pub memory_bytes: usize,
    /// The linear memory of all the instances of the grammars of one plugin together: an instance is made for
    /// each open document, and a grammar that keeps its memory under `memory_bytes` in each of them does not take
    /// the memory of the process (docs/decisions/0084).
    pub plugin_memory_bytes: usize,
    /// The file of the module.
    pub module_bytes: u64,
    /// A file of a query.
    pub query_bytes: u64,
    /// A text: a larger document has no colours.
    pub text_bytes: usize,
    /// What the module answers to one request.
    pub answer_bytes: usize,
}

impl Default for GrammarLimits {
    fn default() -> Self {
        Self {
            call: Duration::from_secs(2),
            memory_bytes: 256 << 20,
            plugin_memory_bytes: 512 << 20,
            module_bytes: 32 << 20,
            query_bytes: 1 << 20,
            text_bytes: 16 << 20,
            answer_bytes: 64 << 20,
        }
    }
}

/// How the grammars are set up.
#[derive(Clone, Debug, Default)]
pub struct GrammarSettings {
    /// Where wasmtime keeps the compiled modules between runs: a directory in the data of the application.
    pub cache: Option<PathBuf>,
    pub limits: GrammarLimits,
}

/// The grammars of the process. A clone is the same.
#[derive(Clone)]
pub struct GrammarHost(Arc<HostShared>);

struct HostShared {
    settings: GrammarSettings,
    /// Made by the first document that needs it, on its thread.
    engine: OnceLock<Result<(Engine, Arc<Ticker>), String>>,
    /// The compiled modules by the SHA-256 of their bytes, while some grammar has them.
    modules: Mutex<HashMap<[u8; 32], Weak<Module>>>,
    /// The instances that are there now, and how many were made.
    live: AtomicUsize,
    made: AtomicU64,
    /// The memory of the instances of each plugin, in bytes (`GrammarLimits::plugin_memory_bytes`).
    memory_of_plugins: Mutex<HashMap<String, Arc<AtomicUsize>>>,
}

impl GrammarHost {
    /// Returns at once: nothing is made before a document needs a grammar.
    pub fn new(settings: GrammarSettings) -> Self {
        Self(Arc::new(HostShared {
            settings,
            engine: OnceLock::new(),
            modules: Mutex::default(),
            live: AtomicUsize::new(0),
            made: AtomicU64::new(0),
            memory_of_plugins: Mutex::default(),
        }))
    }

    /// The memory the instances of the grammars of `plugin` take now, in bytes.
    pub fn memory_of(&self, plugin: &str) -> usize {
        lock(&self.0.memory_of_plugins)
            .get(plugin)
            .map_or(0, |memory| memory.load(Ordering::SeqCst))
    }

    pub fn limits(&self) -> &GrammarLimits {
        &self.0.settings.limits
    }

    /// The grammar of a language of a plugin, with its files in the folder of the plugin. Nothing is read or
    /// compiled before its first document. `tell` shows an error to the user, once for each code.
    pub fn grammar(&self, spec: GrammarSpec, tell: Tell) -> Grammar {
        Grammar(Arc::new(GrammarShared {
            host: self.0.clone(),
            spec,
            tell,
            loaded: Mutex::new(None),
            state: Mutex::new(GrammarState::Unused),
            told: Mutex::default(),
        }))
    }

    /// The instances of grammars there are now: one for each open document of a language with a grammar.
    pub fn instances(&self) -> usize {
        self.0.live.load(Ordering::SeqCst)
    }

    /// How many instances were made since the start.
    pub fn made(&self) -> u64 {
        self.0.made.load(Ordering::SeqCst)
    }

    /// Whether the engine of the grammars is made: by the first document of a language with a grammar.
    pub(crate) fn has_engine(&self) -> bool {
        self.0.engine.get().is_some()
    }
}

impl HostShared {
    /// What the instances of the grammars of `plugin` take together.
    fn memory_of_plugin(&self, plugin: &str) -> Arc<AtomicUsize> {
        let mut plugins = lock(&self.memory_of_plugins);
        plugins.entry(plugin.to_owned()).or_default().clone()
    }

    fn engine(&self) -> Result<&(Engine, Arc<Ticker>), String> {
        self.engine
            .get_or_init(|| {
                let engine = sandbox::engine(self.settings.cache.as_deref())?;
                let ticker = Ticker::start(&engine)?;
                Ok((engine, ticker))
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    /// The module of these bytes: compiled once while some grammar has it.
    fn module(&self, engine: &Engine, bytes: &[u8]) -> Result<Arc<Module>, NotAGrammar> {
        let key: [u8; 32] = Sha256::digest(bytes).into();
        if let Some(module) = lock(&self.modules).get(&key).and_then(Weak::upgrade) {
            return Ok(module);
        }
        let module = Arc::new(sandbox::compile(engine, bytes)?);
        let mut modules = lock(&self.modules);
        modules.retain(|_, module| module.strong_count() > 0);
        modules.insert(key, Arc::downgrade(&module));
        Ok(module)
    }
}

/// Shows an error to the user.
pub type Tell = Arc<dyn Fn(ApiError) + Send + Sync>;

/// Where a grammar is: the plugin, its language, the folder and the files the contribution names.
#[derive(Clone, Debug, PartialEq)]
pub struct GrammarSpec {
    pub plugin: String,
    pub language: String,
    pub folder: PathBuf,
    pub files: languages::Grammar,
}

/// What a grammar is now.
#[derive(Clone, Debug, PartialEq)]
pub enum GrammarState {
    /// No document asked for it yet.
    Unused,
    /// Its module is compiled and its queries are taken.
    Ready,
    /// The last thing that went wrong. `broken`: the files cannot be a grammar (the module, its imports, a
    /// query): no instance is made until the plugin gives other files. Otherwise one document lost its colours:
    /// a request ran too long, took too much memory, recursed too deep, trapped.
    Failed { error: ApiError, broken: bool },
}

/// The grammar of one language of one plugin, as its files were. A clone is the same.
#[derive(Clone)]
pub struct Grammar(Arc<GrammarShared>);

struct GrammarShared {
    host: Arc<HostShared>,
    spec: GrammarSpec,
    tell: Tell,
    /// The module and the queries, read and compiled by the first document, once.
    loaded: Mutex<Option<Result<Arc<Loaded>, ApiError>>>,
    state: Mutex<GrammarState>,
    /// The codes of the errors the user was told about.
    told: Mutex<BTreeSet<String>>,
}

struct Loaded {
    _module: Arc<Module>,
    pre: InstancePre<State>,
    queries: Queries,
}

impl Grammar {
    pub fn spec(&self) -> &GrammarSpec {
        &self.0.spec
    }

    pub fn state(&self) -> GrammarState {
        lock(&self.0.state).clone()
    }

    /// A session for one document: an instance on a thread of its own, made in the background. Returns at once.
    pub fn open(&self) -> GrammarSession {
        let (jobs, received) = async_channel::unbounded();
        let ended = Arc::new(Mutex::new(None));
        let session = GrammarSession {
            jobs,
            ended: ended.clone(),
            limits: self.0.host.settings.limits,
            looks: self.0.spec.files.structure.is_some() || self.0.spec.files.injections.is_some(),
        };
        let grammar = self.0.clone();
        let started = thread::Builder::new()
            .name(format!("grammar {}", self.0.spec.language))
            .stack_size(sandbox::THREAD_STACK)
            .spawn(move || grammar.serve(received, ended));
        if let Err(error) = started {
            let error = self
                .0
                .error(Code::Failed, format!("no thread for the grammar: {error}"));
            *lock(&session.ended) = Some(error);
            session.jobs.close();
        }
        session
    }
}

/// The codes of the errors of grammars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Code {
    Unreadable,
    TooBig,
    InvalidModule,
    Imports,
    InvalidQuery,
    TooSlow,
    TooDeep,
    Failed,
}

impl Code {
    fn as_str(self) -> &'static str {
        match self {
            Self::Unreadable => "grammar.unreadable",
            Self::TooBig => "grammar.too-big",
            Self::InvalidModule => "grammar.invalid-module",
            Self::Imports => "grammar.imports",
            Self::InvalidQuery => "grammar.invalid-query",
            Self::TooSlow => "grammar.too-slow",
            Self::TooDeep => "grammar.too-deep",
            Self::Failed => "grammar.failed",
        }
    }

    fn expected(self) -> &'static str {
        match self {
            Self::Unreadable => {
                "the module and the queries of the grammar as files of the folder of the plugin"
            }
            Self::TooBig => "a grammar within the limits of the host",
            Self::InvalidModule | Self::Imports => {
                "a module of wasm32-wasip1 built by plugin-sdk/build-grammar.sh: a WASI command that imports \
                 only functions of wasi_snapshot_preview1"
            }
            Self::InvalidQuery => "a query of tree-sitter for the nodes of the grammar",
            Self::TooSlow | Self::TooDeep | Self::Failed => {
                "a grammar that answers within the limits of the host"
            }
        }
    }

    fn fix(self) -> &'static str {
        match self {
            Self::Unreadable => "check the paths of `grammar` in plugin.toml and the files",
            Self::TooBig => {
                "make the grammar or its queries smaller; a larger document has no colours"
            }
            Self::InvalidModule | Self::Imports => {
                "build the module with plugin-sdk/build-grammar.sh"
            }
            Self::InvalidQuery => "correct the query at this place",
            Self::TooSlow | Self::TooDeep | Self::Failed => {
                "correct the grammar: the document stays without colours until it is opened again"
            }
        }
    }
}

impl GrammarShared {
    fn place(&self) -> String {
        format!(
            "plugin {}, language {}",
            self.spec.plugin, self.spec.language
        )
    }

    fn error(&self, code: Code, message: impl Into<String>) -> ApiError {
        ApiError {
            code: code.as_str().to_owned(),
            place: self.place(),
            message: message.into(),
            expected: code.expected().to_owned(),
            fix: code.fix().to_owned(),
            source: None,
        }
    }

    /// The state says it, and the user is told once for each code.
    fn failed(&self, error: ApiError, broken: bool) {
        *lock(&self.state) = GrammarState::Failed {
            error: error.clone(),
            broken,
        };
        if lock(&self.told).insert(error.code.clone()) {
            (self.tell)(error);
        }
    }

    /// The module compiled and the queries read, by the first document; the error again for the next ones.
    fn loaded(&self) -> Result<Arc<Loaded>, ApiError> {
        let mut loaded = lock(&self.loaded);
        if let Some(loaded) = &*loaded {
            return loaded.clone();
        }
        let load = self.load();
        match &load {
            Ok(_) => *lock(&self.state) = GrammarState::Ready,
            Err(error) => self.failed(error.clone(), true),
        }
        *loaded = Some(load.clone());
        load
    }

    fn load(&self) -> Result<Arc<Loaded>, ApiError> {
        let limits = &self.host.settings.limits;
        let files = &self.spec.files;
        let bytes = self.read(&files.module, limits.module_bytes)?;
        let optional = |file: &Option<String>| match file {
            Some(file) => self.text(file, limits.query_bytes).map(Some),
            None => Ok(None),
        };
        let queries = Queries {
            highlights: self.text(&files.highlights, limits.query_bytes)?,
            folds: optional(&files.folds)?,
            structure: optional(&files.structure)?,
            injections: optional(&files.injections)?,
        };
        let (engine, _) = self
            .host
            .engine()
            .map_err(|error| self.error(Code::Failed, error))?;
        let module = self
            .host
            .module(engine, &bytes)
            .map_err(|wrong| match wrong {
                NotAGrammar::Invalid(error) => self.error(
                    Code::InvalidModule,
                    format!("`{}` is not a module of WebAssembly: {error}", files.module),
                ),
                NotAGrammar::Imports(imports) => self.error(
                    Code::Imports,
                    format!(
                        "`{}` imports what a grammar is not given: {}",
                        files.module,
                        imports.join(", ")
                    ),
                ),
                NotAGrammar::Exports(what) => self.error(
                    Code::InvalidModule,
                    format!(
                        "`{}` is not a module of a grammar: it has no {what}",
                        files.module
                    ),
                ),
            })?;
        let pre = sandbox::linker(engine, &module)
            .and_then(|linker| linker.instantiate_pre(&module))
            .map_err(|error| {
                self.error(
                    Code::InvalidModule,
                    format!("`{}`: {error:#}", files.module),
                )
            })?;
        Ok(Arc::new(Loaded {
            _module: module,
            pre,
            queries,
        }))
    }

    /// A file of the grammar: in the folder of the plugin, at most `limit` bytes.
    fn read(&self, file: &str, limit: u64) -> Result<Vec<u8>, ApiError> {
        let unreadable = |why: String| self.error(Code::Unreadable, format!("`{file}`: {why}"));
        let root = self
            .spec
            .folder
            .canonicalize()
            .map_err(|error| unreadable(error.to_string()))?;
        let path = root
            .join(file)
            .canonicalize()
            .map_err(|error| unreadable(error.to_string()))?;
        if !path.starts_with(&root) {
            return Err(unreadable(
                "it leads out of the folder of the plugin".to_owned(),
            ));
        }
        let size = fs::metadata(&path)
            .map_err(|error| unreadable(error.to_string()))?
            .len();
        if size > limit {
            return Err(self.error(
                Code::TooBig,
                format!("`{file}` has {size} bytes, at most {limit}"),
            ));
        }
        let bytes = fs::read(&path).map_err(|error| unreadable(error.to_string()))?;
        if bytes.len() as u64 > limit {
            return Err(self.error(
                Code::TooBig,
                format!("`{file}` has more than {limit} bytes"),
            ));
        }
        Ok(bytes)
    }

    fn text(&self, file: &str, limit: u64) -> Result<String, ApiError> {
        let bytes = self.read(file, limit)?;
        String::from_utf8(bytes)
            .map_err(|_| self.error(Code::InvalidQuery, format!("`{file}` is not UTF-8")))
    }

    /// The thread of a session: the instance answers the jobs until the session goes or the instance fails.
    fn serve(
        self: Arc<Self>,
        jobs: async_channel::Receiver<Job>,
        ended: Arc<Mutex<Option<ApiError>>>,
    ) {
        let error = match self.loaded() {
            Ok(loaded) => {
                self.host.live.fetch_add(1, Ordering::SeqCst);
                self.host.made.fetch_add(1, Ordering::SeqCst);
                let outcome = self.run(&loaded, &jobs, &ended);
                self.host.live.fetch_sub(1, Ordering::SeqCst);
                outcome.err()
            }
            Err(error) => Some(error),
        };
        if let Some(error) = error {
            *lock(&ended) = Some(error.clone());
            jobs.close();
            while let Ok(job) = jobs.try_recv() {
                job.refuse(error.clone());
            }
        }
    }

    /// One instance, from the queries to the end of stdin.
    fn run(
        &self,
        loaded: &Loaded,
        jobs: &async_channel::Receiver<Job>,
        ended: &Mutex<Option<ApiError>>,
    ) -> Result<(), ApiError> {
        let (engine, ticker) = self
            .host
            .engine()
            .map_err(|error| self.error(Code::Failed, error))?;
        let limits = self.host.settings.limits;
        // What the instance answers now, kept outside of it: a trap ends the instance, not the reply.
        let running: Arc<Mutex<Option<Running>>> = Arc::new(Mutex::new(Some(Running::Start)));
        // What makes the instance stop that is not a trap: a query that does not compile.
        let invalid: Arc<Mutex<Option<ApiError>>> = Arc::default();
        let next = {
            let running = running.clone();
            let invalid = invalid.clone();
            let jobs = jobs.clone();
            let files = self.spec.files.clone();
            let place = self.place();
            let queries = loaded.queries.clone();
            let mut captures: Arc<[String]> = Arc::from(Vec::new());
            // The bytes of the last text: what a look speaks of.
            let mut length = 0;
            Box::new(move |exchange: &mut Exchange| {
                match lock(&running).take() {
                    Some(Running::Start) => match protocol::answer(&exchange.answer, 0, 0)? {
                        Answer::Started {
                            protocol,
                            captures: names,
                        } => {
                            // A module of the version 1 colours and folds as before.
                            let least = if queries.look() { 2 } else { 1 };
                            if !(least..=protocol::PROTOCOL).contains(&protocol) {
                                return Err(match protocol < least {
                                    true => format!(
                                        "the module was built with an older SDK (version {protocol} of the protocol): the \
                                         queries `structure` and `injections` need version {least}. Build the module \
                                         again with the SDK of this WebCyclone"
                                    ),
                                    false => format!(
                                        "the module speaks version {protocol} of the protocol of the grammars, this \
                                         WebCyclone version {}. Build the module again with its SDK",
                                        protocol::PROTOCOL
                                    ),
                                });
                            }
                            captures = Arc::from(names);
                        }
                        Answer::InvalidQuery {
                            query,
                            row,
                            column,
                            message,
                        } => {
                            let of_the_colours = (&files.highlights, &queries.highlights);
                            let (file, text) = match query {
                                1 => files.folds.as_ref().zip(queries.folds.as_ref()),
                                2 => files.structure.as_ref().zip(queries.structure.as_ref()),
                                3 => files.injections.as_ref().zip(queries.injections.as_ref()),
                                _ => None,
                            }
                            .unwrap_or(of_the_colours);
                            let error = ApiError {
                                code: Code::InvalidQuery.as_str().to_owned(),
                                place: format!("{place}, {file}"),
                                message,
                                expected: Code::InvalidQuery.expected().to_owned(),
                                fix: Code::InvalidQuery.fix().to_owned(),
                                source: None,
                            }
                            .at(SourcePlace::new(file, position(text, row, column)));
                            *lock(&invalid) = Some(error);
                            return Ok(None);
                        }
                        other => {
                            return Err(format!("the module answered the queries with {other:?}"));
                        }
                    },
                    Some(Running::Colour { reply, length }) => {
                        let answer = protocol::answer(&exchange.answer, captures.len(), length)?;
                        let answer = match answer {
                            Answer::Coloured(Coloured {
                                regions,
                                lists,
                                runs,
                                folds,
                            }) => Ok(Colours {
                                captures: captures.clone(),
                                regions,
                                lists,
                                runs,
                                folds,
                            }),
                            Answer::Failed(message) => {
                                return Err(format!(
                                    "the grammar could not colour the text: {message}"
                                ));
                            }
                            other => {
                                return Err(format!("the module answered a text with {other:?}"));
                            }
                        };
                        let _ = reply.try_send(answer);
                    }
                    Some(Running::Look { reply }) => {
                        let look = match protocol::answer(&exchange.answer, captures.len(), length)?
                        {
                            Answer::Looked(look) => look,
                            other => {
                                return Err(format!("the module answered a look with {other:?}"));
                            }
                        };
                        let _ = reply.try_send(Ok(look));
                    }
                    None => {}
                }
                let Ok(job) = jobs.recv_blocking() else {
                    return Ok(None);
                };
                let (request, now) = match job {
                    Job::Colour { edits, text, reply } => {
                        length = text.len();
                        let request = protocol::parse(&edits, text.as_bytes());
                        (request, Running::Colour { reply, length })
                    }
                    Job::Look { reply } => (protocol::look(), Running::Look { reply }),
                };
                *lock(&running) = Some(now);
                Ok(Some((request, limits.call)))
            })
        };
        let start = protocol::start(&loaded.queries);
        let mut store = Store::new(
            engine,
            State {
                limiter: Limiter {
                    memory_bytes: limits.memory_bytes,
                    refused: false,
                    of_plugin: self.host.memory_of_plugin(&self.spec.plugin),
                    plugin_memory_bytes: limits.plugin_memory_bytes,
                    mine: 0,
                },
                input: Vec::new(),
                read: 0,
                output: Vec::new(),
                output_limit: limits.answer_bytes,
                stderr: Vec::new(),
                deadline: None,
                next,
                ticker: ticker.clone(),
                busy: false,
            },
        );
        store.data_mut().begin(start, limits.call);
        store.limiter(|state| &mut state.limiter);
        sandbox::watch_the_time(&mut store);
        let result = loaded
            .pre
            .instantiate(&mut store)
            .and_then(|instance| instance.get_typed_func::<(), ()>(&mut store, "_start"))
            .and_then(|start| start.call(&mut store, ()));
        let state = store.into_data();
        if let Some(error) = lock(&invalid).take() {
            self.failed(error.clone(), true);
            *lock(&self.loaded) = Some(Err(error.clone()));
            return Err(error);
        }
        let error = match result {
            Ok(()) => None,
            Err(error) => match sandbox::stopped(&error, &state.limiter) {
                Stopped::Exited(0) => None,
                stopped => Some(self.stopped(stopped, &state.stderr, limits)),
            },
        };
        let running = lock(&running).take();
        let error = match (error, &running) {
            (None, None | Some(Running::Start)) => return Ok(()),
            (None, Some(_)) => self.error(Code::Failed, "the grammar ended before it answered"),
            (Some(error), _) => error,
        };
        // Written down before the answer: whoever gets it may ask at once what became of the grammar.
        self.failed(error.clone(), false);
        *lock(ended) = Some(error.clone());
        match running {
            Some(Running::Colour { reply, .. }) => {
                let _ = reply.try_send(Err(error.clone()));
            }
            Some(Running::Look { reply }) => {
                let _ = reply.try_send(Err(error.clone()));
            }
            Some(Running::Start) | None => {}
        }
        Err(error)
    }

    fn stopped(&self, stopped: Stopped, stderr: &[u8], limits: GrammarLimits) -> ApiError {
        let said = String::from_utf8_lossy(stderr).trim().to_owned();
        let with_stderr = |message: String| match said.is_empty() {
            true => message,
            false => format!("{message}: {said}"),
        };
        match stopped {
            Stopped::TooSlow => self.error(
                Code::TooSlow,
                format!(
                    "the grammar did not answer within {} ms and was stopped",
                    limits.call.as_millis()
                ),
            ),
            Stopped::TooDeep => self.error(
                Code::TooDeep,
                "the grammar recursed deeper than its stack and was stopped",
            ),
            Stopped::TooBig => self.error(
                Code::TooBig,
                format!(
                    "the grammar wanted more memory than its limit — {} MiB for a document, {} MiB for all the \
                     documents of the grammars of its plugin — and was stopped",
                    limits.memory_bytes >> 20,
                    limits.plugin_memory_bytes >> 20
                ),
            ),
            Stopped::Refused(message) => self.error(Code::Failed, message),
            Stopped::Exited(code) => self.error(
                Code::Failed,
                with_stderr(format!("the grammar exited with {code}")),
            ),
            Stopped::Trap(trap) => self.error(
                Code::Failed,
                with_stderr(format!("the grammar trapped: {trap}")),
            ),
        }
    }
}

/// The fingerprint of the files of the grammars of the languages of a manifest, SHA-256 of their bytes; empty
/// without a grammar. A file that cannot be read counts as one that is not there.
pub(crate) fn fingerprint(
    folder: &std::path::Path,
    manifest: &webcyclone_plugin_api::manifest::Manifest,
) -> Vec<u8> {
    use webcyclone_plugin_api::manifest::Contribution;
    let mut digest = Sha256::new();
    let mut any = false;
    for contribution in &manifest.contributions {
        let Contribution::Language(language) = contribution else {
            continue;
        };
        let Some(files) = &language.grammar else {
            continue;
        };
        any = true;
        digest.update(language.id.as_bytes());
        for file in [
            Some(&files.module),
            Some(&files.highlights),
            files.folds.as_ref(),
            files.structure.as_ref(),
            files.injections.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            let bytes = fs::read(folder.join(file)).unwrap_or_default();
            digest.update((bytes.len() as u64).to_le_bytes());
            digest.update(&bytes);
        }
    }
    match any {
        true => digest.finalize().to_vec(),
        false => Vec::new(),
    }
}

/// What the instance answers now.
enum Running {
    /// The queries.
    Start,
    /// A text of `length` bytes.
    Colour {
        reply: async_channel::Sender<Result<Colours, ApiError>>,
        length: usize,
    },
    /// What the last text declares.
    Look {
        reply: async_channel::Sender<Result<Look, ApiError>>,
    },
}

impl State {
    /// The request the instance reads first.
    fn begin(&mut self, request: Vec<u8>, limit: Duration) {
        self.input = request;
        self.read = 0;
        self.deadline = Some(std::time::Instant::now() + limit);
        self.set_busy(true);
    }
}

/// The line from zero and the column in UTF-16 units of a row and a column in bytes of a query.
fn position(text: &str, row: usize, column: usize) -> Position {
    let line = text.split('\n').nth(row).unwrap_or_default();
    let mut end = column.min(line.len());
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    let character: usize = line[..end].chars().map(char::len_utf16).sum();
    Position {
        line: u32::try_from(row).unwrap_or(u32::MAX),
        character: u32::try_from(character).unwrap_or(u32::MAX),
    }
}

/// The colours of a text: runs of bytes apart, each with the captures that cover it, the one that wins last.
#[derive(Clone, Debug, PartialEq)]
pub struct Colours {
    /// The names of the captures of the query by their index: `keyword`, `string.special`.
    pub captures: Arc<[String]>,
    /// Where the runs replace the ones of the text before: byte ranges of this text, in order, apart. The
    /// first colours of a text are one region, the whole text.
    pub regions: Vec<Range<usize>>,
    /// The lists of captures the runs name.
    pub lists: Vec<Vec<u32>>,
    /// Runs in order, apart, inside the regions: start, end, the index of its list.
    pub runs: Vec<(usize, usize, u32)>,
    /// The lines that fold, first and last, when the grammar has a query of folds: the folds of the nodes that
    /// meet the regions; the ones of the rest of the text stay as they were.
    pub folds: Option<Vec<(usize, usize)>>,
}

/// What an instance is asked, and where the answer goes.
enum Job {
    /// A text to colour.
    Colour {
        edits: Vec<GrammarEdit>,
        text: String,
        reply: async_channel::Sender<Result<Colours, ApiError>>,
    },
    /// The declarations and the pieces in other languages of the text before.
    Look {
        reply: async_channel::Sender<Result<Look, ApiError>>,
    },
}

impl Job {
    fn refuse(self, error: ApiError) {
        // Nobody may wait for the answer any more.
        let _ = match self {
            Self::Colour { reply, .. } => reply.try_send(Err(error)).is_ok(),
            Self::Look { reply } => reply.try_send(Err(error)).is_ok(),
        };
    }
}

/// The instance of a grammar for one document. Dropped, it ends with its thread.
pub struct GrammarSession {
    jobs: async_channel::Sender<Job>,
    /// Why the instance ended, when it ended with an error.
    ended: Arc<Mutex<Option<ApiError>>>,
    limits: GrammarLimits,
    /// The grammar has a query of the structure or of the pieces in other languages.
    looks: bool,
}

impl GrammarSession {
    /// The colours of `text`, which is the text before after `edits`; without edits a new text. The answer
    /// comes on the channel; an instance that failed answers with its error at once.
    pub fn colour(
        &self,
        edits: Vec<GrammarEdit>,
        text: String,
    ) -> async_channel::Receiver<Result<Colours, ApiError>> {
        let (reply, answer) = async_channel::bounded(1);
        if text.len() > self.limits.text_bytes {
            let _ = reply.try_send(Err(ApiError {
                code: Code::TooBig.as_str().to_owned(),
                place: "grammar".to_owned(),
                message: format!(
                    "a text of {} bytes, at most {}",
                    text.len(),
                    self.limits.text_bytes
                ),
                expected: Code::TooBig.expected().to_owned(),
                fix: Code::TooBig.fix().to_owned(),
                source: None,
            }));
            return answer;
        }
        self.ask(Job::Colour { edits, text, reply });
        answer
    }

    /// What the text of the last [`GrammarSession::colour`] declares and which pieces of it are in other languages: the
    /// queries `structure` and `injections` go over the whole tree, so it is asked once the text rests. Nothing of what the
    /// grammar has no query for.
    pub fn look(&self) -> async_channel::Receiver<Result<Look, ApiError>> {
        let (reply, answer) = async_channel::bounded(1);
        if self.looks {
            self.ask(Job::Look { reply });
        } else {
            let _ = reply.try_send(Ok(Look::default()));
        }
        answer
    }

    fn ask(&self, job: Job) {
        let Err(error) = self.jobs.try_send(job) else {
            return;
        };
        let ended = lock(&self.ended).clone();
        error.into_inner().refuse(ended.unwrap_or_else(|| ApiError {
            code: Code::Failed.as_str().to_owned(),
            place: "grammar".to_owned(),
            message: "the instance of the grammar has ended".to_owned(),
            expected: Code::Failed.expected().to_owned(),
            fix: Code::Failed.fix().to_owned(),
            source: None,
        }));
    }

    /// Whether the grammar has a query of the structure or of the pieces in other languages.
    pub fn looks(&self) -> bool {
        self.looks
    }

    /// Why the instance ended, if it failed.
    pub fn failure(&self) -> Option<ApiError> {
        lock(&self.ended).clone()
    }
}

impl Drop for GrammarSession {
    fn drop(&mut self) {
        // Stdin of the instance ends: the guest returns, the thread ends.
        self.jobs.close();
    }
}

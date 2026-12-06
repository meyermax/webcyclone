//! A recording session and a replay on the host of the product, without the application and its windows: the
//! services of the core for tests (`TestHost`), the engine module, the converter of TypeScript, the permissions.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use serde_json::Value;
use tempfile::TempDir;
use webcyclone_core::{
    Permission, Registry, Runtime, TrustLevel,
    api::{self, errors::ApiError, manifest::Manifest},
    testing::{TestHost, ThreadRuntime, wait},
};
use webcyclone_plugin_host::{
    Code, Limits, Link, PluginHost, RunningPlugin, Settings, SourceFile,
    manifest::read_folder,
    permissions::{Caller, ProjectFiles},
};
use webcyclone_plugin_typescript::{Converter, Limits as ConverterLimits};

use crate::{
    fakes::{MemoryClipboard, MemorySecrets, MemoryStorage},
    generated::{dispatch, recording_handlers, recording_host, replaying_host},
    json::Json,
    places::Places,
    player::{Divergence, Matching, Player},
    recorder::{Header, Options, Recorder, paths},
    tap::Tap,
};

pub fn block_on<F: Future>(future: F) -> F::Output {
    futures_lite::future::block_on(future)
}

/// The host of plugins and the converter of TypeScript, made once.
pub struct Engine {
    pub host: PluginHost,
    converter: Converter,
    settings: Settings,
}

/// A plugin as the host gets it: its manifest and its code.
#[derive(Clone)]
pub struct PluginFiles {
    pub manifest: Manifest,
    pub code: Code,
    pub folder: PathBuf,
}

impl Engine {
    /// `cache`: where wasmtime keeps the compiled modules between runs.
    pub fn new(cache: &Path) -> Self {
        Self::with_limits(cache, Limits::default())
    }

    pub fn with_limits(cache: &Path, limits: Limits) -> Self {
        let settings = Settings {
            cache: Some(cache.join("engine")),
            threads: 2,
            limits,
        };
        let host = PluginHost::new(settings.clone());
        block_on(host.prepare()).expect("the engine starts");
        let converter = block_on(Converter::start(Some(cache.join("converter"))))
            .unwrap_or_else(|problems| panic!("the converter starts: {problems:?}"));
        Self { host, converter, settings }
    }

    /// A host of its own whose instances read the time and the random bytes from `clock` (`patched/host.diff`).
    #[cfg(feature = "patched")]
    pub fn host_with(&self, clock: Arc<dyn webcyclone_plugin_host::Clock>) -> PluginHost {
        let host = PluginHost::with_clock(self.settings.clone(), clock);
        block_on(host.prepare()).expect("the engine starts");
        host
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The draft of the plugin in `folder`: its TypeScript converted, as the host of the product makes it.
    pub fn draft(&self, folder: &Path) -> Result<PluginFiles, ApiError> {
        let id = folder.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let read = read_folder(folder, &id)?;
        let main = read.manifest.main.clone().unwrap_or_else(|| "src/main.ts".to_owned());
        let converted = block_on(self.converter.convert_folder(folder.to_owned(), main, ConverterLimits::default()))
            .map_err(|problems| problems[0].api_error(&id))?;
        let files = converted.order.iter().filter_map(|module| {
            let text = converted.modules.get(module)?;
            Some(SourceFile { path: module.clone(), text: text.clone() })
        });
        let links = converted.imports.iter().map(|((module, specifier), target)| Link {
            module: module.clone(),
            specifier: specifier.clone(),
            target: target.clone(),
        });
        let code = Code::Source {
            files: files.collect(),
            main: converted.entry.clone(),
            links: links.collect(),
        };
        Ok(PluginFiles { manifest: read.manifest, code, folder: folder.to_owned() })
    }

    /// The same plugin frozen: bytecode compiled in an instance of its own (PL-21).
    pub fn frozen(&self, draft: &PluginFiles) -> PluginFiles {
        let Code::Source { files, main, links } = &draft.code else {
            return draft.clone();
        };
        let test = TestHost::new(Arc::new(ThreadRuntime));
        let bytecode = block_on(self.host.compile(&draft.manifest.id, test.host(), files.clone(), main, links.clone()))
            .expect("the plugin compiles");
        PluginFiles { code: Code::Bytecode(bytecode), ..draft.clone() }
    }
}

/// The permissions as a recording keeps them: `files.read:project`, `secrets`.
pub fn granted_json(permissions: Option<&api::manifest::Permissions>) -> Value {
    let all = permissions.map(Permission::all).unwrap_or_default();
    Value::Array(all.iter().map(|permission| Value::String(permission.to_string())).collect())
}

fn granted_of(value: &Value) -> api::manifest::Permissions {
    let all: BTreeSet<Permission> = value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(Permission::parse)
        .collect();
    Permission::permissions(&all)
}

/// A plugin that is recorded while the test drives the core.
pub struct Session {
    pub test: TestHost,
    pub plugin: RunningPlugin,
    pub recorder: Arc<Recorder>,
    pub storage: MemoryStorage,
    pub secrets: MemorySecrets,
    pub clipboard: MemoryClipboard,
    pub id: String,
    project: TempDir,
    /// What a reload makes the next instance with.
    host: PluginHost,
    services: api::Host,
    caller: Caller,
    files: PluginFiles,
    granted: api::manifest::Permissions,
}

/// What a session starts with.
pub struct Start<'a> {
    pub files: &'a [(&'a str, &'a str)],
    pub options: Options,
    /// What the person allowed; `None`: what the manifest asks for.
    pub granted: Option<api::manifest::Permissions>,
    /// `false`: nothing is wrapped, the plugin runs as it does without a recording (for the measures).
    pub record: bool,
}

impl Default for Start<'_> {
    fn default() -> Self {
        Self { files: &[], options: Options::default(), granted: None, record: true }
    }
}

impl Session {
    pub fn start(engine: &Engine, plugin: &PluginFiles, start: Start<'_>) -> Self {
        let project = tempfile::tempdir().expect("a temporary directory");
        let runtime: Arc<dyn Runtime> = Arc::new(ThreadRuntime);
        let test = TestHost::at(project.path(), runtime);
        test.trust.set(true);
        for (path, text) in start.files {
            let file = project.path().join(path);
            std::fs::create_dir_all(file.parent().expect("a file in a directory")).expect("a directory");
            std::fs::write(&file, text).expect("a file of the project");
            test.documents.add_file(path, text);
        }
        let (storage, secrets, clipboard) = (MemoryStorage::default(), MemorySecrets::default(), MemoryClipboard::default());
        let mut services = test.host();
        services.storage = Arc::new(storage.clone());
        services.secrets = Arc::new(secrets.clone());
        services.clipboard = Arc::new(clipboard.clone());
        let id = plugin.manifest.id.clone();
        let services = test.registry.host_of(&services, &id);
        let granted = start.granted.or_else(|| plugin.manifest.permissions.clone()).unwrap_or_default();
        let places = Places::new(project.path(), Some(&plugin.folder), None, std::env::home_dir().as_deref());
        #[cfg(feature = "patched")]
        let seed = crate::clock::new_seed();
        #[cfg(feature = "patched")]
        let seed_text = Some(crate::clock::hex(&seed));
        #[cfg(not(feature = "patched"))]
        let seed_text = None;
        let header = Header {
            plugin: id.clone(),
            version: plugin.manifest.version.clone(),
            name: String::new(),
            granted: granted_json(Some(&granted)),
            seed: seed_text,
        };
        let recorder = Arc::new(Recorder::new(header, places, start.options));
        #[cfg(feature = "patched")]
        let host = engine.host_with(Arc::new(crate::clock::RecordingClock {
            recorder: recorder.clone(),
            seed,
            origin: Instant::now(),
        }));
        #[cfg(not(feature = "patched"))]
        let host = engine.host.clone();
        let files = ProjectFiles::new(project.path(), Vec::<PathBuf>::new()).expect("an absolute root");
        let caller = Caller::new(&id, test.registry.clone(), Arc::new(files));
        let services = match start.record {
            true => recording_host(services, recorder.clone()),
            false => services,
        };
        let running = host.plugin(&id, plugin.code.clone(), services.clone(), caller.clone());
        let handlers = match start.record {
            true => recording_handlers(running.handlers(), recorder.clone()),
            false => running.handlers(),
        };
        let registered = api::Plugin { manifest: plugin.manifest.clone(), handlers };
        test.registry.register(registered, TrustLevel::ThirdParty).unwrap_or_else(|error| panic!("{error}"));
        assert!(test.registry.set_granted(&id, granted.clone()));
        // Recording begins with a new instance: its module loads first, and what its top level calls is recorded.
        let activation = recorder.activation();
        let loaded = block_on(running.activate());
        recorder.call_end(activation, Some(loaded.to_json()));
        Self {
            test,
            plugin: running,
            recorder,
            storage,
            secrets,
            clipboard,
            id,
            project,
            host,
            services,
            caller,
            files: plugin.clone(),
            granted,
        }
    }

    /// The plugin is loaded again in the middle of the recording, as after `plugins.reload`: a new instance with
    /// the same code, whose memory is empty. `marked`: the recording says so with an entry `reload`.
    pub fn reload(&mut self, marked: bool) {
        self.settle();
        let granted = self.granted.clone();
        self.test.registry.unregister(&self.id).expect("registered");
        if marked {
            self.recorder.reload();
        }
        let running = self.host.plugin(&self.id, self.files.code.clone(), self.services.clone(), self.caller.clone());
        let handlers = recording_handlers(running.handlers(), self.recorder.clone());
        let registered = api::Plugin { manifest: self.files.manifest.clone(), handlers };
        self.test.registry.register(registered, TrustLevel::ThirdParty).unwrap_or_else(|error| panic!("{error}"));
        assert!(self.test.registry.set_granted(&self.id, granted));
        let activation = self.recorder.activation();
        let loaded = block_on(running.activate());
        self.recorder.call_end(activation, Some(loaded.to_json()));
        self.plugin = running;
    }

    pub fn root(&self) -> &Path {
        self.project.path()
    }

    /// Runs a command of the plugin as the core does, and waits for its end.
    pub fn command(&self, command: &str, args: Vec<api::commands::Argument>) -> Result<(), ApiError> {
        let call = self.test.calls.run_command(command, args)?;
        let result = wait(call);
        self.settle();
        result
    }

    /// Waits until no call into the plugin is in flight for a while: the commands it starts itself come later.
    pub fn settle(&self) {
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut quiet = 0;
        while quiet < 10 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(3));
            let calls = self.recorder.calls();
            if self.recorder.is_idle() {
                quiet += 1;
            } else {
                quiet = 0;
            }
            if self.recorder.calls() != calls {
                quiet = 0;
            }
        }
    }

    pub fn finish(&self, name: &str) -> Value {
        self.settle();
        self.recorder.set_name(name);
        self.recorder.finish()
    }
}

/// What a replay found.
#[derive(Debug)]
pub struct Report {
    pub divergences: Vec<Divergence>,
    pub took: Duration,
    pub calls: usize,
    pub matched: usize,
    pub out_of_order: usize,
    pub log: Vec<String>,
}

impl Report {
    pub fn text(&self) -> String {
        self.divergences.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n")
    }
}

/// Replays a recording against `plugin`: a new instance gets the recorded calls one after another, the services
/// answer from the recording, no service of the core is called.
pub fn replay(engine: &Engine, recording: &Value, file: &str, plugin: &PluginFiles, matching: Matching) -> Report {
    replay_with(engine, recording, file, plugin, matching, Options::default().key)
}

/// [`replay`] with the key of the fingerprints of another installation.
pub fn replay_with(engine: &Engine, recording: &Value, file: &str, plugin: &PluginFiles, matching: Matching, key: [u8; 32]) -> Report {
    let started = Instant::now();
    let root = tempfile::tempdir().expect("a temporary directory");
    // The checks of the permissions find the real paths of the files the calls name: their directories are made.
    paths(recording, &mut |path| {
        let path = path.strip_prefix("$PROJECT/").unwrap_or(path);
        if !Path::new(path).is_absolute()
            && !path.starts_with('$')
            && let Some(parent) = Path::new(path).parent()
        {
            let _ = std::fs::create_dir_all(root.path().join(parent));
        }
    });
    let places = Places::new(root.path(), Some(&plugin.folder), None, std::env::home_dir().as_deref());
    let player = Arc::new(Player::new(file, places, matching, key));
    let id = recording["plugin"].as_str().unwrap_or_default().to_owned();
    let registry = Registry::new();
    let files = ProjectFiles::new(root.path(), Vec::<PathBuf>::new()).expect("an absolute root");
    let caller = Caller::new(&id, registry.clone(), Arc::new(files));
    #[cfg(feature = "patched")]
    let host = engine.host_with(Arc::new(crate::clock::ReplayingClock {
        player: player.clone(),
        seed: crate::clock::unhex(recording["seed"].as_str().unwrap_or_default()),
    }));
    #[cfg(not(feature = "patched"))]
    let host = engine.host.clone();
    let services = replaying_host(player.clone());
    let mut granted = recording["granted"].clone();
    let places = Places::new(root.path(), Some(&plugin.folder), None, std::env::home_dir().as_deref());
    places.show_all(&mut granted);
    let granted = granted_of(&granted);
    let start = || {
        let running = host.plugin(&id, plugin.code.clone(), services.clone(), caller.clone());
        let handlers = running.handlers();
        let registered = api::Plugin { manifest: plugin.manifest.clone(), handlers: handlers.clone() };
        let _ = registry.unregister(&id);
        registry.register(registered, TrustLevel::ThirdParty).unwrap_or_else(|error| panic!("{error}"));
        assert!(registry.set_granted(&id, granted.clone()));
        (running, handlers)
    };
    let (mut running, mut handlers) = start();
    let mut log = Vec::new();
    let calls = recording["calls"].as_array().cloned().unwrap_or_default();
    for (index, call) in calls.iter().enumerate() {
        let function = call["call"].as_str().unwrap_or_default();
        if function == "reload" {
            log.extend(running.log().iter().map(|line| format!("{:?}: {}", line.level, line.text)));
            (running, handlers) = start();
            continue;
        }
        player.begin(index, call);
        let recorded = call.get("answer").filter(|answer| answer.get("cancelled").is_none() && answer.get("unanswered").is_none());
        if function == "activate" {
            let loaded = block_on(running.activate());
            player.end(recorded, Some(loaded.to_json()));
            continue;
        }
        match dispatch(&handlers, function, &call["args"]) {
            Ok(future) => {
                let answer = block_on(future);
                // A call that ran into its limit or broke the instance, which it did not when it was recorded: the
                // calls after it would each take the limit again.
                let code = answer["error"]["code"].as_str().unwrap_or_default().to_owned();
                let recorded_code = recorded.and_then(|answer| answer["error"]["code"].as_str()).unwrap_or_default();
                let broke = matches!(code.as_str(), "call.timeout" | "plugin.trap" | "plugin.out-of-memory" | "plugin.stack-overflow");
                player.end(recorded, Some(answer));
                if broke && code != recorded_code && index + 1 < calls.len() {
                    player.diverge(
                        "stopped",
                        index,
                        function,
                        format!("the replay stops here: the call ended with {code}, and {} calls after it are not replayed", calls.len() - index - 1),
                        format!("make calls[{index}] end within its limit, then replay again"),
                    );
                    break;
                }
            }
            Err(problem) => {
                player.diverge(
                    "no-handler",
                    index,
                    function,
                    problem,
                    "correct the call in the recording: its handler and arguments are in webcyclone.d.ts".into(),
                );
                player.end(None, None);
            }
        }
    }
    Report {
        divergences: player.divergences(),
        took: started.elapsed(),
        calls: calls.len(),
        matched: player.matched(),
        out_of_order: player.out_of_order(),
        log: log.into_iter().chain(running.log().iter().map(|line| format!("{:?}: {}", line.level, line.text))).collect(),
    }
}

//! The host of third-party plugins (PL-16, PL-17, AR-5, SEC-1, docs/decisions/0069, 0071).
//!
//! The code of a third-party plugin runs only inside WASM: QuickJS in one engine module
//! (`crates/plugin_engine`, built into `engine/plugin-engine.wasm`) on wasmtime. The host compiles the module
//! once, in the background, on the first use; every plugin is an instance of it with its own memory, its own
//! JavaScript and its limits (PL-17).
//!
//! - [`PluginHost`] makes plugins and compiles them to bytecode;
//! - [`RunningPlugin`] is one plugin: its [`handlers`](RunningPlugin::handlers) are the ones the core calls
//!   (`webcyclone_plugin_api::Handlers`), its services are the `webcyclone_plugin_api::Host` the core gave it.
//!   It is registered in the registry of the core like any plugin, as `TrustLevel::ThirdParty`.
//!
//! A call of a handler runs in the instance with the limit of its kind ([`Limits`]); a trap throws the instance
//! away, and the next call makes a new one with the same code: the application lives on (REL-1).
//!
//! What is generated from the WIT files (`generated.rs`, AR-2): the conversions between the types of
//! `wasmtime::component::bindgen!` and the ones of `webcyclone-plugin-api`, the services, the handlers.

use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use sha2::{Digest, Sha256};
use webcyclone_plugin_api as api;

mod code_time;
mod generated;
pub mod grammar;
pub mod install;
mod instance;
pub mod lifecycle;
mod limits;
mod log;
pub mod manifest;
pub mod permissions;
pub mod port;
pub mod recording;
mod runtime;
pub mod set;
mod size;
mod stderr;

pub use instance::{Code, Link, Module, SourceFile};
pub use limits::Limits;
pub use log::{Exception, Level, LogLine};
pub use runtime::{ENGINE_MODULE, Settings};

use instance::{Bridge, Extras, Plugin};
use runtime::Runtime;

/// The world of the engine module: the contract and `webcyclone:engine` (`crates/plugin_engine/wit`).
pub(crate) mod bindings {
    wasmtime::component::bindgen!({
        path: ["../plugin_api/wit", "../plugin_engine/wit"],
        world: "webcyclone:engine/plugin-engine",
        imports: { default: trappable },
        exports: { default: async },
    });
}

/// The plugins of the application that run in WASM. A clone is the same host.
#[derive(Clone)]
pub struct PluginHost {
    runtime: Arc<Runtime>,
}

impl PluginHost {
    /// Returns at once: the engine is made by the first plugin that needs it.
    pub fn new(settings: Settings) -> Self {
        Self {
            runtime: Arc::new(Runtime::new(settings)),
        }
    }

    pub fn limits(&self) -> &Limits {
        &self.runtime.settings().limits
    }

    /// The making of the engine is an operation of the process in `operations`, shown in every window (UI-10). Once.
    pub fn set_operations(&self, operations: webcyclone_core::Operations) {
        self.runtime.set_operations(operations.of_process());
    }

    /// Whether the engine is made or being made.
    pub fn is_made(&self) -> bool {
        self.runtime.is_started()
    }

    /// For tests: how many modules in Rust the host compiled — once for every module of the same bytes.
    #[doc(hidden)]
    pub fn compiled_modules(&self) -> u64 {
        self.runtime.compiled_modules()
    }

    /// A plugin with its code, the services the core gives it — the host that `Registry::host_of` makes for `id`,
    /// which checks that what a call names is the plugin's own — and what checks each of its calls of a service
    /// first ([`permissions::Caller`], PL-14). Nothing runs before its first call or [`RunningPlugin::activate`].
    pub fn plugin(
        &self,
        id: &str,
        code: Code,
        services: api::Host,
        caller: permissions::Caller,
    ) -> RunningPlugin {
        self.plugin_with(id, code, services, caller, Extras::default())
    }

    /// The same plugin whose instances read the time and their random bytes from `clock` instead of the system:
    /// what a replay of a recording gives them (AG-11, step 8 of stage 5).
    pub fn plugin_with_clock(
        &self,
        id: &str,
        code: Code,
        services: api::Host,
        caller: permissions::Caller,
        clock: Arc<dyn recording::Clock>,
    ) -> RunningPlugin {
        let extras = Extras {
            clock: Some(clock),
            ..Extras::default()
        };
        self.plugin_with(id, code, services, caller, extras)
    }

    pub(crate) fn plugin_with(
        &self,
        id: &str,
        code: Code,
        services: api::Host,
        caller: permissions::Caller,
        extras: Extras,
    ) -> RunningPlugin {
        let plugin = Plugin::new(
            id,
            Some(code),
            Vec::new(),
            services,
            caller,
            self.runtime.clone(),
            extras,
        );
        RunningPlugin {
            bridge: Bridge {
                plugin: Arc::new(plugin),
            },
        }
    }

    /// A host of its own with the same settings and limits: its own threads and its own engine, made from the same
    /// cache of wasmtime. Where a replay runs, so that it never takes the threads of the live plugins (AG-11,
    /// docs/decisions/0098). Its threads end when it is dropped.
    pub fn sibling(&self) -> PluginHost {
        PluginHost::new(self.runtime.settings().clone())
    }

    /// A channel closed at `time`, by the thread that moves the epoch: no thread of its own waits for it. `None`
    /// when the engine cannot be made.
    pub(crate) async fn alarm(
        &self,
        time: std::time::Instant,
    ) -> Option<async_channel::Receiver<()>> {
        let ready = self.runtime.ready().await.ok()?;
        Some(ready.ticker.alarm(time))
    }

    /// Makes the engine now, in the background, so that the first plugin does not wait for it.
    pub async fn prepare(&self) -> Result<(), String> {
        self.runtime.ready().await.map(|_| ())
    }

    /// Compiles a plugin to bytecode in an instance of its own: nothing of the plugin runs (PL-21). `links`: how
    /// its modules name each other (what the converter of TypeScript resolved); the bytecode keeps them, and the
    /// JavaScript of its modules for the places of exceptions.
    pub async fn compile(
        &self,
        id: &str,
        services: api::Host,
        files: Vec<SourceFile>,
        main: &str,
        links: Vec<Link>,
    ) -> Result<Vec<u8>, api::errors::ApiError> {
        // Nothing of it runs, and it may do nothing.
        let caller = permissions::Caller::nobody(id);
        let plugin = Plugin::new(
            id,
            None,
            links,
            services,
            caller,
            self.runtime.clone(),
            Extras::default(),
        );
        let bridge = Bridge {
            plugin: Arc::new(plugin),
        };
        let files: Vec<_> = files
            .into_iter()
            .map(
                |file| bindings::exports::webcyclone::engine::engine::SourceFile {
                    path: file.path,
                    text: file.text,
                },
            )
            .collect();
        let main = main.to_owned();
        bridge
            .call_engine("engine.compile", move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_engine_engine()
                        .call_compile(accessor, files, main)
                        .await
                })
            })
            .await
    }
}

/// SHA-256 of the engine module, in hex: bytecode is bound to it (PL-21).
pub fn engine_sha256() -> &'static str {
    static SHA: OnceLock<String> = OnceLock::new();
    SHA.get_or_init(|| sha256_hex(ENGINE_MODULE))
}

/// SHA-256 of some bytes, in lowercase hex.
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A plugin of the host.
#[derive(Clone)]
pub struct RunningPlugin {
    bridge: Bridge,
}

impl RunningPlugin {
    pub fn id(&self) -> &str {
        &self.bridge.plugin.id
    }

    /// The handlers for the registry of the core: all of them; the ones the code of the plugin does not have
    /// end with `plugin.no-handler`, and an event it does not listen to is nothing to do.
    pub fn handlers(&self) -> api::Handlers {
        let plugin = &self.bridge.plugin;
        let handlers = generated::handlers(&self.bridge);
        // Its events and questions are only about the files it may read (PL-14).
        let documents = plugin.services.documents.clone();
        permissions::filtered(handlers, plugin.caller.clone(), documents)
    }

    /// Its handlers without the filter of what it may read: at a replay the recorded calls are the ones it got
    /// (AG-11).
    pub(crate) fn unchecked_handlers(&self) -> api::Handlers {
        generated::handlers(&self.bridge)
    }

    /// Its instance goes: the next call makes a new one (the entry `reload` of a replay).
    pub(crate) fn renew(&self) {
        self.bridge.plugin.renew();
    }

    /// Loads the plugin into an instance if it is not loaded: its modules run. The error says why it could not.
    pub async fn activate(&self) -> Result<(), api::errors::ApiError> {
        self.bridge
            .call_engine("engine.activate", |_, _| Box::pin(async { Ok(Ok(())) }))
            .await
    }

    /// What it wrote with `console` and the exceptions it did not catch, the last 1000 lines.
    pub fn log(&self) -> Vec<LogLine> {
        self.bridge.plugin.log.lines()
    }

    /// The last exception that ended a call, with its place.
    pub fn last_exception(&self) -> Option<Exception> {
        self.bridge.plugin.log.last_exception()
    }

    /// The methods of the handlers of its code, `commandHandler.run`, once it is loaded (`plugin.missing-handler`).
    pub fn methods(&self) -> Option<Vec<String>> {
        lock(&self.bridge.plugin.methods).clone()
    }

    /// The memory of its instance, in bytes (PL-18).
    pub fn memory_bytes(&self) -> usize {
        self.bridge
            .plugin
            .memory
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Ends when a call of its instance ends — `idle`: when it has no call left — or the instance does, at once when it
    /// has no call: when what its instance did not start in time may start (docs/decisions/0109). `false`: the instance
    /// ended — a trap — or there is none. Holds nothing of the plugin while it waits.
    pub fn freed(&self, idle: bool) -> impl std::future::Future<Output = bool> + Send + 'static {
        self.bridge.plugin.freed(idle)
    }

    /// Why the first of its instances that ended ended — a trap, the epoch, memory, the stack —, once one has: what
    /// makes a version in Rust fall back to its TypeScript (docs/decisions/0133). A call that waited past its limit at
    /// an `.await` ends softly and leaves the instance alive: not here.
    pub fn died(&self) -> Option<api::errors::ApiError> {
        self.bridge.plugin.died()
    }

    /// Whether its code is a module in Rust ([`Code::Module`]).
    pub fn is_module(&self) -> bool {
        self.bridge.plugin.is_module()
    }

    /// How many instances were made for it: one more after each trap.
    pub fn instances(&self) -> u64 {
        self.bridge
            .plugin
            .instances
            .load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// A lock that a panic of another thread does not make unusable: no code of a plugin runs under it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

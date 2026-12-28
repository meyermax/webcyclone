//! The version in Rust of a plugin in the host (step 5 of stage 6, docs/decisions/0126): a module of the world of the
//! engine with the plugin compiled in, built with the SDK from the closed set by `scripts/build-rust-modules.sh` — the
//! modules are files in `modules/`, their sources next to them. The host runs it without the engine of JavaScript,
//! with the same limits, checks of permissions, log, recording and account (`tests/recording/rust_guest.rs`).

use std::{path::PathBuf, sync::Arc, time::Duration};

use webcyclone_core::{
    api::errors::ApiError,
    testing::{TestHost, ThreadRuntime},
};
use webcyclone_plugin_host::{
    Code, Limits, Module, PluginHost, RunningPlugin, Settings,
    permissions::{Caller, ProjectFiles},
};

mod build;
mod failures;
mod measures;
mod modules;
mod refusals;
mod wasi;

const FAULTS: &[u8] = include_bytes!("modules/faults.wasm");
/// The same plugin as it was built on 2026-12-24, before the contract had the world `built-in` (docs/decisions/0194). It is
/// never built again.
const FAULTS_BEFORE: &[u8] = include_bytes!("before/faults.wasm");
const TODO: &[u8] = include_bytes!("modules/acme_todo.wasm");
const WASI: &[u8] = include_bytes!("modules/wasi_probe.wasm");
const WASI_FILES: &[u8] = include_bytes!("modules/wasi_files.wasm");
const WASI_NETWORK: &[u8] = include_bytes!("modules/wasi_network.wasm");

fn settings(limits: Limits, threads: usize) -> Settings {
    let cache = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("plugin-engine-cache");
    Settings {
        cache: Some(cache),
        threads,
        limits,
    }
}

fn host_with(limits: Limits) -> PluginHost {
    PluginHost::new(settings(limits, 2))
}

fn host() -> PluginHost {
    host_with(Limits::default())
}

fn core() -> TestHost {
    TestHost::new(Arc::new(ThreadRuntime))
}

fn block_on<F: Future>(future: F) -> F::Output {
    futures_lite::future::block_on(future)
}

/// A third-party plugin as the life of plugins makes it: its services are the ones `Registry::host_of` gives it, its
/// calls are checked against what a person allowed it — nothing here.
fn running(host: &PluginHost, test: &TestHost, id: &str, code: Code) -> RunningPlugin {
    let services = test.registry.host_of(&test.host(), id);
    let files = ProjectFiles::new(test.paths.root(), None).expect("an absolute root");
    let caller = Caller::new(id, test.registry.clone(), Arc::new(files));
    host.plugin(id, code, services, caller)
}

fn module(bytes: &[u8]) -> Code {
    Code::Module(Module::of(bytes.to_vec()))
}

fn command(plugin: &RunningPlugin, command: &str) -> Result<(), ApiError> {
    let handler = plugin
        .handlers()
        .command_handler
        .expect("the host gives every handler");
    block_on(handler.run(command.to_owned(), Vec::new()))
}

fn log(plugin: &RunningPlugin) -> Vec<String> {
    plugin
        .log()
        .iter()
        .map(|line| format!("{:?}: {}", line.level, line.text))
        .collect()
}

/// AG-14, PL-17 (docs/decisions/0126): a module in Rust is loaded by the host as the engine module is — the same world,
/// the same bridge —, without the engine: its top level runs, its methods are the ones it gave, a command answers, an
/// event it does not listen to is nothing, a handler it does not have is `plugin.missing-handler`, what it logs is in
/// the log of the plugin.
#[test]
fn ag14_pl17_a_module_in_rust_loads_and_answers_as_a_plugin_of_the_host() {
    let host = host();
    let test = core();
    let plugin = running(&host, &test, "acme.faults", module(FAULTS));
    assert!(plugin.is_module());
    block_on(plugin.activate()).expect("its top level ran");
    assert_eq!(
        plugin.methods(),
        Some(vec![
            "commandHandler.run".to_owned(),
            "toolWindowHandler.text".to_owned()
        ])
    );
    command(&plugin, "acme.faults.count").expect("a command");
    command(&plugin, "acme.faults.count").expect("a command");
    assert_eq!(log(&plugin), ["Info: count 1", "Info: count 2"]);
    let handlers = plugin.handlers();
    let changed = handlers.settings_handler.expect("every handler");
    block_on(changed.changed(
        "acme.faults.x".into(),
        webcyclone_core::api::values::Value::Boolean(true),
    ))
    .expect("an event nobody listens to is nothing");
    let lists = handlers.tool_window_handler.expect("every handler");
    let error =
        block_on(lists.list_items("acme.faults.window".into())).expect_err("no such handler");
    assert_eq!(error.code, "plugin.missing-handler", "{error:?}");
    assert_eq!(
        error.place, "plugin acme.faults, toolWindowHandler.listItems",
        "{error:?}"
    );
    assert_eq!(plugin.instances(), 1);
}

/// PL-4 (docs/decisions/0194, 0216): a module that was built for the contract before is refused with both versions before
/// it is linked: the types it was built with are others since 0.4.3. Its plugin works on in TypeScript
/// (`port.other-contract`).
#[test]
fn api_pl4_a_module_built_for_the_contract_before_is_refused() {
    let host = host();
    let test = core();
    let plugin = running(&host, &test, "acme.faults", module(FAULTS_BEFORE));
    let error = block_on(plugin.activate()).expect_err("it is of another contract");
    assert_eq!(error.code, "port.other-contract", "{error:?}");
    let host_has = format!(
        "the host has webcyclone:plugin@{}",
        webcyclone_core::api::VERSION
    );
    assert!(
        error.message.contains("webcyclone:plugin@0.4.2") && error.message.contains(&host_has),
        "{error:?}"
    );
    assert_eq!(log(&plugin), Vec::<String>::new(), "nothing of it ran");
}

/// PL-4 (docs/decisions/0194): what only built-in plugins got is no part of the world of a module: the host does not give
/// their handler for it at all.
#[test]
fn api_pl4_a_module_has_no_handler_of_the_built_in_plugins() {
    let host = host();
    let test = core();
    let plugin = running(&host, &test, "acme.faults", module(FAULTS));
    block_on(plugin.activate()).expect("its top level ran");
    let handlers = plugin.handlers();
    assert!(handlers.language_handler.is_some(), "what it had");
    assert!(handlers.code_insight_handler.is_none(), "nothing new");
}

/// PL-14, SEC-1 (docs/decisions/0126): the checks of the calls of services are the host's, not the module's: the top
/// level of the port of `acme.todo` runs and starts a look at the project with a command that is not its own here — the
/// test registers no plugin —, and the load ends with the refusal, as the load of its TypeScript does.
#[test]
fn pl14_sec1_a_service_a_module_may_not_call_is_refused_as_for_its_typescript() {
    let host = host();
    let test = core();
    let plugin = running(&host, &test, "acme.todo", module(TODO));
    let loaded = block_on(plugin.activate());
    let error = loaded.expect_err("the command of its top level is not its own here");
    assert_eq!(error.code, "permissions.not-granted", "{error:?}");
    assert!(
        error.place.ends_with("command acme.todo.refresh"),
        "{error:?}"
    );
}

/// UI-10, AR-4 (docs/decisions/0115, 0126): a module is compiled on a thread of its own, shown in the indicator of
/// operations meanwhile, and once for every plugin with the same bytes.
#[test]
fn ui10_ar4_a_module_is_compiled_once_and_shown_meanwhile() {
    // No cache of wasmtime: the module is compiled for real, long enough to be seen.
    let host = PluginHost::new(Settings {
        cache: None,
        threads: 2,
        limits: Limits::default(),
    });
    block_on(host.prepare()).expect("the engine");
    let operations = webcyclone_core::Operations::new(Arc::new(ThreadRuntime));
    host.set_operations(operations.clone());
    let test = core();
    let first = running(&host, &test, "acme.one", module(FAULTS));
    let loading = std::thread::spawn(move || block_on(first.activate()));
    let mut seen = false;
    while !loading.is_finished() {
        seen |= operations.running() == 1;
        std::thread::sleep(Duration::from_micros(200));
    }
    loading.join().expect("the thread").expect("loaded");
    assert!(seen, "the compilation is an operation while it runs");
    assert_eq!(operations.running(), 0, "and ends with it");
    assert_eq!(host.compiled_modules(), 1);
    let second = running(&host, &test, "acme.two", module(FAULTS));
    block_on(second.activate()).expect("loaded");
    assert_eq!(host.compiled_modules(), 1, "the same bytes: compiled once");
    let other = running(&host, &test, "acme.three", module(WASI));
    block_on(other.activate()).expect("loaded");
    assert_eq!(host.compiled_modules(), 2);
}

/// The limits of the tests of failures: short, so that a loop ends soon.
fn short() -> Limits {
    Limits {
        command: Duration::from_millis(300),
        grace: Duration::from_millis(200),
        ..Limits::default()
    }
}

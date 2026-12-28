//! The engine module of third-party plugins (docs/decisions/0069, 0071): QuickJS (quickjs-ng through `rquickjs`)
//! built into one WASM component for `wasm32-wasip2`. The host compiles the module once; every plugin is an
//! instance of it that gets the JavaScript of the plugin (`engine.load-source`) or its bytecode
//! (`engine.load-bytecode`). The handlers of the world call the methods of the object that the entry module of
//! the plugin exports by default; the services of the world are the module `webcyclone:plugin`.
//!
//! - `generated.rs`: values of the world and of JavaScript, the services, the handlers (AR-2, written by
//!   `sh scripts/update-plugin-api.sh`);
//! - `convert.rs`: what the generated code is made of, and the limit of the size of what the plugin gives;
//! - `calls.rs`: calls of the host, the promises of the services that take time, the time of each call;
//! - `plugin.rs`: the runtime of the plugin, its modules, `console`, bytecode;
//! - `encoding.rs`: `TextEncoder` and `TextDecoder` for UTF-8;
//! - `errors.rs`: what a call ends with when it fails.
//!
//! An instance holds one plugin and runs on one thread: the state is in thread locals.
//!
//! Built by `scripts/build-plugin-engine.sh` into `crates/plugin_host/engine/plugin-engine.wasm`.

mod calls;
mod convert;
mod encoding;
mod errors;
mod generated;
mod plugin;

/// The glue of the canonical ABI that `wit-bindgen` writes is `unsafe`: one of the two places of the engine that
/// docs/decisions/0069 allows. It runs only inside WASM.
#[allow(unsafe_code)]
mod bindings {
    wit_bindgen::generate!({
        path: ["../plugin_api/wit", "wit"],
        world: "webcyclone:engine/plugin-engine",
        generate_all,
        generate_unused_types: true,
    });
}

/// The engine: what the world exports.
struct Engine;

/// The same place of `unsafe`: `export!` writes the functions that the host calls.
#[allow(unsafe_code)]
mod export {
    use super::{Engine, bindings};

    bindings::export!(Engine with_types_in bindings);
}

use bindings::{
    exports::webcyclone::engine::engine::{Guest, Limits, Link, SourceFile},
    webcyclone::plugin::errors::ApiError,
};

impl Guest for Engine {
    fn version() -> String {
        plugin::version()
    }

    fn configure(limits: Limits) {
        plugin::configure(limits)
    }

    fn links(links: Vec<Link>) {
        plugin::set_links(links)
    }

    async fn load_source(files: Vec<SourceFile>, main: String) -> Result<(), ApiError> {
        plugin::load_source(files, main).await
    }

    async fn handlers() -> Result<Vec<String>, ApiError> {
        calls::methods().await
    }

    async fn compile(files: Vec<SourceFile>, main: String) -> Result<Vec<u8>, ApiError> {
        plugin::compile(files, main).await
    }

    async fn load_bytecode(bytecode: Vec<u8>) -> Result<(), ApiError> {
        plugin::load_bytecode(bytecode).await
    }
}

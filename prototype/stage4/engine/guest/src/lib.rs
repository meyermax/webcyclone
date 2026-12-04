//! The engine module of variant D1: QuickJS (quickjs-ng through rquickjs) built into one WASM component.
//! The host compiles it once; every plugin is an instance of it that gets the JavaScript of the plugin
//! (`load-source`) or its bytecode (`load-bytecode`). The handlers of the world call the functions that
//! the main module of the plugin exports: `run(command, args)` and `event(event)`.
//!
//! Probe code: one plugin per instance, state in a thread local (WASM has one thread).

mod bridge;
mod engine;
#[cfg(feature = "async-world")]
mod engine_async;

// The glue of the canonical ABI that wit-bindgen writes is `unsafe`: the second place of the engine.
#[cfg(not(feature = "async-world"))]
#[allow(unsafe_code)]
mod bindings {
    wit_bindgen::generate!({
        path: "../wit",
        world: "engine-sync",
    });
}

#[cfg(feature = "async-world")]
#[allow(unsafe_code)]
mod bindings {
    wit_bindgen::generate!({
        path: "../wit",
        world: "engine-async",
    });
}

/// Question 1: the whole world of the contract 0.3.0 as it is. Only generated and compiled.
#[cfg(feature = "full-world")]
#[allow(dead_code, unsafe_code, clippy::all)]
mod full_world {
    wit_bindgen::generate!({
        path: "../../../../crates/plugin_api/wit",
        world: "plugin",
        type_section_suffix: "full",
        generate_all,
    });
}

pub(crate) use bindings::webcyclone::probe as wit;

struct Component;

#[allow(unsafe_code)]
mod export {
    use super::{Component, bindings};

    bindings::export!(Component with_types_in bindings);
}

use bindings::exports::webcyclone::probe::engine::{CallError, Guest as EngineGuest, Limits, SourceFile};

impl EngineGuest for Component {
    fn version() -> String {
        engine::version()
    }

    fn configure(limits: Limits) {
        engine::configure(limits)
    }

    fn load_source(files: Vec<SourceFile>, main: String) -> Result<(), CallError> {
        engine::load_source(files, main)
    }

    fn compile(files: Vec<SourceFile>, main: String) -> Result<Vec<u8>, CallError> {
        engine::compile(files, main)
    }

    fn load_bytecode(bytecode: Vec<u8>) -> Result<(), CallError> {
        engine::load_bytecode(&bytecode)
    }

    fn eval(script: String) -> Result<String, CallError> {
        // Question 5: a plain `func` export that waits for an `async func` import (`CannotBlockSyncTask`).
        #[cfg(feature = "async-world")]
        if script == "block-on-slow-read" {
            let text = wit_bindgen::block_on(wit::services_async::slow_read("README.md".into()));
            return Ok(format!("{text:?}"));
        }
        engine::eval(&script)
    }
}

#[cfg(not(feature = "async-world"))]
mod handlers {
    use super::{
        Component,
        bindings::exports::webcyclone::probe::{command_handler, document_handler, engine::CallError},
        engine,
        wit::{commands::Argument, documents::DocumentEvent},
    };

    impl command_handler::Guest for Component {
        fn run(command: String, args: Vec<Argument>) -> Result<String, CallError> {
            engine::call_run(command, args)
        }
    }

    impl document_handler::Guest for Component {
        fn event(event: DocumentEvent) -> Result<(), CallError> {
            engine::call_event(event)
        }
    }
}

#[cfg(feature = "async-world")]
mod handlers {
    use super::{
        Component,
        bindings::exports::webcyclone::probe::{
            command_handler_async, document_handler_async, engine::CallError,
        },
        engine_async,
        wit::{commands::Argument, documents::DocumentEvent},
    };

    impl command_handler_async::Guest for Component {
        async fn run(command: String, args: Vec<Argument>) -> Result<String, CallError> {
            engine_async::call_run(command, args).await
        }
    }

    impl document_handler_async::Guest for Component {
        async fn event(event: DocumentEvent) -> Result<(), CallError> {
            engine_async::call_event(event).await
        }
    }
}

//! The SDK of the version of a third-party plugin in Rust (AG-12…AG-14, docs/decisions/0124, 0126).
//!
//! A plugin of WebCyclone is written in TypeScript. When it is frozen, it may get a version in Rust, ported from its
//! snapshot: the same plugin — the same `plugin.toml`, permissions, contributions and recordings — whose code is a
//! WASM component instead of JavaScript. The host calls it as it calls the TypeScript: the same services, the same
//! limits, the same checks of each call, the same recordings.
//!
//! # A plugin
//!
//! What `export default { … }` is in TypeScript is [`Handlers`]: the plugin names the methods it has, each a function
//! that returns a future of `Result<T, ApiError>`. What the top level of the modules of the TypeScript does is
//! [`Plugin::activate`]: it runs once when an instance is made, may call services, and gives the handlers.
//!
//! ```ignore
//! use webcyclone_plugin_sdk::{Handlers, Plugin, api, api::errors::ApiError};
//!
//! struct Hello;
//!
//! impl Plugin for Hello {
//!     async fn activate() -> Result<Handlers, ApiError> {
//!         Ok(Handlers::new().command_run(run))
//!     }
//! }
//!
//! async fn run(command: String, _args: Vec<api::commands::Argument>) -> Result<(), ApiError> {
//!     webcyclone_plugin_sdk::log(&format!("{command} ran"));
//!     Ok(())
//! }
//!
//! webcyclone_plugin_sdk::export!(Hello);
//! ```
//!
//! # From TypeScript to Rust
//!
//! - The services of `webcyclone:plugin` are the modules of [`api`]: `documents.read(path)` is
//!   `api::documents::read(path.clone()).await`, a service that is not `async` in the contract is a plain function. A
//!   function that is `async` takes its strings and lists owned (`String`, `Vec<T>`); one that answers at once borrows
//!   them (`&str`, `&[T]`, `Option<&T>`). Their types are the ones of the contract with names in Rust:
//!   `tool-windows.list-item` is `api::tool_windows::ListItem`.
//! - `throw new ApiError({ code, message, fix })` is `return Err(webcyclone_plugin_sdk::error(code, message, fix))`; an
//!   error of a service is returned as it came, with `?`.
//! - `console.log`, `console.warn`, `console.error`, `console.debug` are [`log`], [`log_warn`], [`log_error`],
//!   [`log_debug`].
//! - The state of the module of a plugin is kept in `thread_local!` or in an `Rc<RefCell<…>>` the handlers share: an
//!   instance runs on one thread.
//! - A handler the plugin does not have answers `plugin.missing-handler`, as in TypeScript; an event it does not
//!   listen to is nothing.
//!
//! # What differs from TypeScript
//!
//! - **A panic ends the instance and its memory**: the call ends with `plugin.trap`, its place in the source is in the
//!   error, and the next call makes a new instance, whose `activate` runs again. Return `Err` instead: no `unwrap`, no
//!   `expect`, no indexing that may be out of bounds where an exception of the TypeScript was caught.
//! - **The limit of a call is checked at every `.await`**: a call whose time is over is dropped there and ends with
//!   `call.timeout`, the instance lives on. Code that does not reach an `.await` is stopped by the host at the hard limit
//!   of the call: the call ends with `call.timeout` too, and the instance with it — a replay says `stopped`, and in its
//!   work the plugin goes back to its TypeScript.
//! - **No file, network, environment, program or thread**: the standard library has none of them here — the host
//!   gives the module no directory, no socket, no variable and no argument, and a module that imports the interfaces
//!   of files or sockets of WASI is refused (`plugin.module-refused`). What a plugin reads and does goes through the
//!   services, which check its permissions. `std::env::temp_dir()` panics.
//! - **No `unsafe`**: the crate of a plugin forbids it; no dependency but this SDK.
//!
//! # How the calls run
//!
//! Every call does what the engine of JavaScript does for the host: it asks the host which call it is, then whether
//! its time is over before any code of the plugin runs — where its limit starts and its entry of a recording is placed
//! — and again at every poll of its future, that is after every `.await`.
//!
//! An instance runs the code of one call at a time, but calls interleave where they wait, as in the engine of
//! JavaScript: while a handler waits at an `.await`, the host may start another call of the same instance. A borrow
//! of the state held across an `.await` is then borrowed twice, and panics.

use std::{
    cell::RefCell,
    future::Future,
    pin::Pin,
    rc::Rc,
    task::{Context, Poll},
};

/// The bindings of the world `webcyclone:engine/plugin-engine`: written by `wit-bindgen` for the version of the
/// contract (`scripts/update-plugin-api.sh`), private. A plugin reaches the services of the contract through [`api`],
/// and nothing of `engine-host`: the handshake of the calls is this crate's. `unsafe` is the glue of the canonical ABI.
#[allow(unsafe_code, dead_code, unused_imports, clippy::all)]
#[rustfmt::skip]
mod bindings;
mod handlers;

pub use handlers::{API_VERSION, Handlers};

/// The services of the contract `webcyclone:plugin` and their types, one module per interface: `api::documents::read`,
/// `api::commands::execute`, `api::errors::ApiError`. Each function and type has the text of the contract.
pub use bindings::webcyclone::plugin as api;

/// What [`export!`] expands to in the crate of the plugin: the exports of the world and their macro, not the imports.
#[doc(hidden)]
pub mod __exports {
    pub use crate::bindings::{export_world, exports};
}

use api::errors::ApiError;
use bindings::{
    exports::webcyclone::engine::engine::{self, Limits},
    webcyclone::engine::engine_host::{self, Level},
};

/// The version of this crate.
pub const VERSION: &str = "0.1.0";

/// The future of the answer of a handler.
pub type Answer<T> = Pin<Box<dyn Future<Output = Result<T, ApiError>>>>;

/// A plugin: what its top level does, and the handlers it has. `export!` makes the module of the type that implements
/// it.
pub trait Plugin {
    /// The top level of the plugin, what the top level of the modules of its TypeScript does: it runs once when an
    /// instance is made — the entry `activate` of a recording —, may call services, and gives the handlers the host may
    /// call. An error ends the load: no handler runs, and the error is the one of the call that needed the plugin.
    fn activate() -> impl Future<Output = Result<Handlers, ApiError>>;
}

/// The exports of the world for the plugin `P`: what [`export!`] gives `wit-bindgen`.
pub struct Exports<P>(std::marker::PhantomData<P>);

/// Exports the plugin: `webcyclone_plugin_sdk::export!(Todo);`, once in the crate, with the type that implements
/// [`Plugin`].
#[macro_export]
macro_rules! export {
    ($plugin:ty) => {
        type __WebcycloneExports = $crate::Exports<$plugin>;
        $crate::__exports::export_world!(__WebcycloneExports with_types_in $crate::__exports);
    };
}

/// A line of the log of the plugin, what `console.log` writes in TypeScript.
pub fn log(message: &str) {
    engine_host::log(Level::Info, message);
}

/// What `console.warn` writes.
pub fn log_warn(message: &str) {
    engine_host::log(Level::Warn, message);
}

/// What `console.error` writes.
pub fn log_error(message: &str) {
    engine_host::log(Level::Error, message);
}

/// What `console.debug` writes.
pub fn log_debug(message: &str) {
    engine_host::log(Level::Debug, message);
}

/// An error of the plugin, what `throw new ApiError({ code, message, fix })` is in TypeScript: `code` is
/// `<area>.<reason>` of the plugin, `fix` says what to do. The host adds where it happened.
pub fn error(code: &str, message: impl Into<String>, fix: &str) -> ApiError {
    ApiError {
        code: code.to_owned(),
        place: String::new(),
        message: message.into(),
        expected: String::new(),
        fix: fix.to_owned(),
        source: None,
    }
}

/// The limits the host gave the instance before its plugin was loaded; `None` before. The time of a call and the size
/// of an answer are checked by the host, not here.
pub fn limits() -> Option<Limits> {
    LIMITS.with_borrow(|limits| *limits)
}

fn host_error(code: &str, place: &str, message: &str, expected: &str, fix: &str) -> ApiError {
    ApiError {
        code: code.to_owned(),
        place: place.to_owned(),
        message: message.to_owned(),
        expected: expected.to_owned(),
        fix: fix.to_owned(),
        source: None,
    }
}

fn timeout(place: &str) -> ApiError {
    host_error(
        "call.timeout",
        place,
        "the code of the plugin ran past the limit of the call and was stopped at an `.await`",
        "a handler that ends within its limit",
        "do long work in parts that wait for services in between",
    )
}

fn missing(place: &str) -> ApiError {
    host_error(
        "plugin.missing-handler",
        place,
        "the plugin has no such handler",
        "the handler among the ones `Plugin::activate` gives",
        "give it: `Handlers::new().command_run(run)`",
    )
}

thread_local! {
    /// The handlers the top level gave; none before it ran or when it failed.
    static HANDLERS: RefCell<Option<Rc<Handlers>>> = const { RefCell::new(None) };
    static LIMITS: RefCell<Option<Limits>> = const { RefCell::new(None) };
}

/// The future of a call of the plugin: before each poll — the code of the call runs in a poll — it tells the host
/// which call runs and asks whether its time is over; then it drops the code of the call.
struct Watched<T> {
    call: u64,
    place: &'static str,
    future: Answer<T>,
}

impl<T> Future for Watched<T> {
    type Output = Result<T, ApiError>;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        if engine_host::interrupted(self.call) {
            return Poll::Ready(Err(timeout(self.place)));
        }
        self.future.as_mut().poll(context)
    }
}

/// What a call does whatever its handler: which call it is, whether it may start, then the handler of the plugin.
/// `nothing`: what an event answers that the plugin does not listen to; a handler it does not have is an error.
pub(crate) async fn call<T>(
    place: &'static str,
    nothing: Option<T>,
    pick: impl FnOnce(&Handlers) -> Option<Answer<T>>,
) -> Result<T, ApiError> {
    let call = engine_host::started();
    if engine_host::interrupted(call) {
        return Err(timeout(place));
    }
    let handlers = HANDLERS.with_borrow(Clone::clone);
    let future = handlers.as_deref().and_then(pick);
    match (future, nothing) {
        (Some(future), _) => {
            Watched {
                call,
                place,
                future,
            }
            .await
        }
        (None, Some(nothing)) => Ok(nothing),
        (None, None) => Err(missing(place)),
    }
}

impl<P: Plugin + 'static> engine::Guest for Exports<P> {
    fn version() -> String {
        format!("webcyclone-plugin-sdk {VERSION} (Rust); api {API_VERSION}")
    }

    fn configure(limits: Limits) {
        LIMITS.with_borrow_mut(|kept| *kept = Some(limits));
    }

    fn links(_: Vec<engine::Link>) {}

    /// The plugin is in the module: no file is read; its top level runs.
    async fn load_source(_: Vec<engine::SourceFile>, _: String) -> Result<(), ApiError> {
        let place = "engine.load-source";
        let call = engine_host::started();
        if engine_host::interrupted(call) {
            return Err(timeout(place));
        }
        let activate: Answer<Handlers> = Box::pin(P::activate());
        let handlers = Watched {
            call,
            place,
            future: activate,
        }
        .await?;
        HANDLERS.with_borrow_mut(|kept| *kept = Some(Rc::new(handlers)));
        Ok(())
    }

    async fn handlers() -> Result<Vec<String>, ApiError> {
        let call = engine_host::started();
        if engine_host::interrupted(call) {
            return Err(timeout("engine.handlers"));
        }
        Ok(HANDLERS.with_borrow(|handlers| {
            handlers
                .as_ref()
                .map(|handlers| handlers.methods())
                .unwrap_or_default()
        }))
    }

    /// The host compiles only JavaScript, in the engine module; a module in Rust has none.
    async fn compile(_: Vec<engine::SourceFile>, _: String) -> Result<Vec<u8>, ApiError> {
        let _ = engine_host::started();
        Err(no_javascript("engine.compile"))
    }

    async fn load_bytecode(_: Vec<u8>) -> Result<(), ApiError> {
        let _ = engine_host::started();
        Err(no_javascript("engine.load-bytecode"))
    }
}

fn no_javascript(place: &str) -> ApiError {
    host_error(
        "plugin.module-refused",
        place,
        "the module of the plugin is in Rust: it has no JavaScript to compile or to run",
        "the engine module of JavaScript",
        "report it as a defect of WebCyclone",
    )
}

//! The plugin API: the only crate of ours that a built-in plugin sees (AR-3).
//!
//! The WIT files in `wit/` are the only description of the API (AR-2). The modules with the names of their
//! interfaces are generated from them, see `docs/decisions/0007`. Written by hand are only the
//! conversions below, [`positions`] and [`Plugin`], the way a built-in plugin reaches the application.
//!
//! How to write a built-in plugin: `docs/plans/stage-1/api-guide.md`; what 0.2 adds:
//! `docs/plans/stage-2/api-guide.md`.

use std::pin::Pin;

mod conversions;
mod generated;
pub mod positions;

pub use generated::plugin::{Exports as Handlers, Imports as Host};
pub use generated::*;

/// What an `async func` of the API returns. In-process calls are plain futures without an executor
/// of their own: the core decides where they run.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A built-in plugin, ready to be registered.
///
/// The crate of the plugin has the function `pub fn plugin(host: Host) -> Plugin`; the application
/// calls it and gives the result to the registry. A third-party plugin becomes the same record in the
/// plugin host (stage 4): the manifest comes from `plugin.toml`, the handlers call the WASM component.
pub struct Plugin {
    pub manifest: manifest::Manifest,
    pub handlers: Handlers,
}

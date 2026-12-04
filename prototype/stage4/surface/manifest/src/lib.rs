//! Probe of stage 4, step 1, station "surface" (`docs/plans/stage-4/report-step-1-surface.md`).
//!
//! Throwaway reference code: what the plugin host of stage 4 needs around the engine, checked on real files
//! and the real registry of the core.
//!
//! - [`plugin_toml`]: the file `plugin.toml` (PL-2) and its mapping to the record `manifest` of the contract,
//!   with errors that name the line (AG-6);
//! - [`activation`]: what wakes a plugin (PL-3);
//! - [`directories`]: where plugins are and which one wins (PL-20, SEC-2, PL-19);
//! - [`permissions`]: the model, the check of a file by its real path, the grants and what an extension is
//!   (PL-14, PL-15);
//! - [`storage`]: the data store of a plugin (PL-13);
//! - [`environment`]: the clean environment of a process of a third-party plugin (PL-12).

pub mod activation;
pub mod directories;
pub mod environment;
pub mod permissions;
pub mod plugin_toml;
pub mod storage;

use webcyclone_plugin_api::errors::ApiError;

/// An error that a person or an agent can act on (AG-6).
pub(crate) fn error(
    code: &str,
    place: impl Into<String>,
    message: impl Into<String>,
    expected: impl Into<String>,
    fix: impl Into<String>,
) -> ApiError {
    ApiError {
        code: code.into(),
        place: place.into(),
        message: message.into(),
        expected: expected.into(),
        fix: fix.into(),
    }
}

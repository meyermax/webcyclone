//! The application core: the extension point registry, commands, keymap and settings.
//!
//! This crate does not depend on GPUI, so the core works and is tested without a user interface.
//! `crates/app/tests/policy/architecture.rs` checks that (AR-1).

/// Identifier of the application in the operating system.
pub const APP_ID: &str = "dev.webcyclone.app";

// The dependency is part of the architecture before there is code that uses it.
use webcyclone_plugin_api as _;

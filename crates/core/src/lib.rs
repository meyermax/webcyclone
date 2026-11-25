//! The application core: the extension point registry, commands, keymap and settings.
//!
//! This crate does not depend on GPUI, so the core works and is tested without a user interface.
//! `crates/app/tests/policy/architecture.rs` checks that (AR-1).
//!
//! - [`Registry`] holds the plugins and what they contribute to the extension points.
//! - [`Calls`] is the only way to call a handler of a plugin: asynchronous, with a limit, guarded
//!   against panics and counted (AR-4, REL-1). It runs on a [`Runtime`] that the application provides.
//! - [`SettingsStore`] has the current values of the settings, [`Paths`] knows where their files are.
//! - [`api`] is the contract itself; `ui` and `editor` take its types from here.

/// The plugin API (`webcyclone-plugin-api`).
pub use webcyclone_plugin_api as api;

mod call;
mod commands;
mod condition;
mod error;
mod fuzzy;
mod guard;
mod id;
mod keymap;
mod paths;
mod point;
mod project;
mod registry;
mod runtime;
mod settings;
mod strings;
mod syntax;
#[cfg(test)]
mod testing;
mod watchdog;

pub use call::{Call, Calls, Limits};
pub use commands::{CommandCatalog, CommandInfo, is_action};
pub use condition::{Condition, ContextKeys};
pub use error::ErrorCode;
pub use fuzzy::fuzzy_score;
pub use id::{ContributionId, PluginId};
pub use keymap::{
    Binding, Conflict, Keymap, KeymapChanges, KeymapStore, Keys, Keystroke, Modifiers, Reason,
    Reload, Source, current_platform,
};
pub use paths::{CONFIG_DIR_VARIABLE, Paths};
pub use point::{ExtensionPoint, TrustLevel};
pub use project::LocalProject;
pub use registry::{Change, Changes, Contributed, Entry, PluginInfo, PluginStats, Registry};
pub use runtime::Runtime;
pub use settings::{
    SettingChange, SettingChanges, SettingsDiagnostic, SettingsFiles, SettingsLayer,
    SettingsSeverity, SettingsStore,
};
pub use syntax::SyntaxError;

/// Identifier of the application in the operating system.
pub const APP_ID: &str = "dev.webcyclone.app";

// REL-1: a panic of a handler is caught, which needs unwinding.
#[cfg(not(panic = "unwind"))]
compile_error!("webcyclone-core must be built with panic = \"unwind\"");

/// A lock that a panic of another thread does not make unusable. The critical sections of the core
/// do not call code of plugins and do not leave a value half-changed. Some of them wake or spawn tasks:
/// that is code of the [`Runtime`], which only puts them into a queue.
fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    #[test]
    fn rel1_a_panic_under_a_lock_does_not_make_it_unusable() {
        let value = Arc::new(Mutex::new(1));
        let poisoning = value.clone();
        let panicked = std::thread::spawn(move || {
            let _guard = super::lock(&poisoning);
            panic!("under the lock");
        });
        assert!(panicked.join().is_err());
        assert!(value.is_poisoned());
        assert_eq!(*super::lock(&value), 1);
    }
}

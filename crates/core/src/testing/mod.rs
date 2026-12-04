//! For tests: of the core and, with the feature `testing`, of everything else. Without a window and
//! without the disk.
//!
//! - [`TestHost`] is a host for a plugin: the services that need no interface are the real ones, the rest
//!   is in memory.
//! - [`ManualRuntime`] runs tasks and moves the time when the test says so, [`ThreadRuntime`] and [`Pool`]
//!   have threads and the real time.
//!
//! How to use it: `crates/plugin_api/GUIDE.md`.

mod documents;
mod downloads;
mod host;
mod plugins;
mod processes;
mod runtimes;

pub use documents::MemoryDocuments;
pub use downloads::MemoryDownloads;
pub use host::{Log, MemoryProject, MemorySettings, TestHost, take};
pub use plugins::{
    Handler, background_task, command, confirmation, decoration_source, download, editor_view,
    handlers, language, language_provider, language_server, menu_item, notification, pick_list,
    plugin, process, search_source, setting, status_item, terminal_provider, text_command,
    text_prompt, theme, tool_window, vcs_provider, with_toggle,
};
pub use processes::{MemoryProcess, MemoryProcesses};
pub use runtimes::{Gate, ManualRuntime, Pool, ThreadRuntime, eventually, wait};

/// Secrets in memory, as the tests keep them: the keychain of the user is never reached (decision 0068). The
/// calls run in the task of the caller, so no thread of the system wakes the executor of a test.
pub fn secrets_in_memory() -> crate::SecretService {
    let store = keyring_core::mock::Store::new().expect("a store in memory");
    crate::SecretService::in_the_caller(store)
}

//! For tests: of the core and, with the feature `testing`, of everything else. Without a window and
//! without the disk.
//!
//! - [`TestHost`] is a host for a plugin: the services that need no interface are the real ones, the rest
//!   is in memory.
//! - [`ManualRuntime`] runs tasks and moves the time when the test says so, [`ThreadRuntime`] and [`Pool`]
//!   have threads and the real time.
//!
//! How to use it: `docs/plans/stage-2/api-guide.md`.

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
    Handler, background_task, command, download, handlers, language_provider, menu_item,
    notification, plugin, process, search_source, setting, status_item, theme, tool_window,
    with_toggle,
};
pub use processes::{MemoryProcess, MemoryProcesses};
pub use runtimes::{Gate, ManualRuntime, Pool, ThreadRuntime, eventually, wait};

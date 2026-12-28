//! The built-in plugins with the real services of the core and the disk, without a window (stage S, station S2,
//! docs/decisions/0163): the tests of `main` in their places, with their text. The ones that stood on the executor of GPUI
//! have a runtime that moves when the test says so. `themes` is in `tests/shell`.

#[cfg(feature = "builtin-lsp")]
mod checks;
#[cfg(feature = "builtin-git")]
mod git;
#[cfg(feature = "builtin-lsp")]
mod lsp;
#[cfg(feature = "builtin-lsp")]
mod lsp_client;
mod on_disk;
#[cfg(feature = "builtin-lsp")]
mod package_servers;
#[cfg(feature = "builtin-plugins")]
mod plugins;
mod project;
#[cfg(feature = "builtin-project-tree")]
mod project_tree;
#[cfg(feature = "builtin-search")]
mod search;
#[cfg(feature = "builtin-search")]
mod search_on_disk;
#[cfg(feature = "builtin-lsp")]
mod tsserver;

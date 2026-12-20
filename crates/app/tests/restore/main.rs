//! REL-3 with UI-8, AR-4, REL-1 and SEC-2 (docs/decisions/0041): what the user had open is open again in the
//! next run. Every run is a new application of GPUI on the executor of the test, started by `launch` as the
//! product starts it, with the same directory of the files of the user; the projects are temporary
//! directories with files. The disk is told about by the tests themselves (`watch_the_disk: false`).

mod support;

mod restore;

mod disk;

mod windows;

mod kept;

mod one_set;

mod refused;

mod plugins;

mod control;

#[cfg(feature = "builtin-lsp")]
mod servers;

#[cfg(feature = "builtin-project-tree")]
mod trees;

// The tabs of the content of the windows (UI-25, docs/decisions/0150).
#[cfg(feature = "builtin-git")]
mod tabs;

//! The built-in plugins with the real services of the core and the disk, without a window (stage S, station S2,
//! docs/decisions/0163): the tests of `main` in their places, with their text. Those of the plugins `project-tree`,
//! `project` and `search` stand on the executor of GPUI there and are not here yet; `themes` is in `tests/shell`.

#[cfg(feature = "builtin-git")]
mod git;

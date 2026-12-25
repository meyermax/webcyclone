//! The packages of `package.json` (R26, RN-86, RN-87, LG-110, docs/decisions/0202): which of them are not installed or are
//! another version than the file asks for, the names and the versions that are there already, and Install with the package
//! manager of the project. Nothing is asked of the registry of npm.
//!
//! [`list`] reads the file, [`range`] says what a range allows, [`installed`] looks into `node_modules`; [`plugin`] is the
//! plugin `packages`.

pub(in crate::editor) mod installed;
pub(in crate::editor) mod list;
pub mod plugin;
mod range;
pub mod types;

#[cfg(test)]
mod tests;

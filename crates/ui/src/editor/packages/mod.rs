//! The packages of `package.json` (R26, RN-86, RN-87, LG-110, docs/decisions/0202): which of them are not installed or are
//! another version than the file asks for, the names and the versions that are there already, and Install with the package
//! manager of the project. A registry is asked only for the completion list that a person opened with its keys.
//!
//! [`list`] reads the file, [`range`] says what a range allows, [`installed`] looks into `node_modules`; [`plugin`] is the
//! plugin `packages`. [`manager`] runs the package manager to ask it something, [`registry`] asks it for names and versions.

pub(in crate::editor) mod installed;
pub(in crate::editor) mod list;
pub(in crate::editor) mod manager;
pub mod plugin;
mod range;
pub(in crate::editor) mod registry;
pub mod types;

#[cfg(test)]
mod tests;

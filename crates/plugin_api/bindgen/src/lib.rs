//! Generates `crates/plugin_api/src/generated.rs` from the WIT files in `crates/plugin_api/wit`,
//! which are the only description of the plugin API (AR-2, docs/decisions/0007).
//!
//! The generator is the test `tests/bindings`: an ordinary run fails when the generated file does
//! not match the WIT files, `scripts/update-plugin-api.sh` writes the file. It is a crate of its own,
//! because a test of `webcyclone-plugin-api` would not run while the old generated file does not
//! compile.

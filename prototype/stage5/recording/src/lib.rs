//! Probe of stage 5, step 1: recording the calls of a plugin at the border of the API and replaying them
//! (AG-9, AG-10, AG-11). See README.md.

#[cfg(feature = "patched")]
pub mod clock;
pub mod fakes;
pub mod format;
pub mod generated;
pub mod json;
pub mod places;
pub mod player;
pub mod recorder;
pub mod scenarios;
pub mod session;
pub mod tap;

#[cfg(test)]
#[path = "codegen.rs"]
#[allow(dead_code)]
mod codegen;

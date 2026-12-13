//! The port of a third-party plugin to Rust (stage 6, AG-12…AG-17, docs/decisions/0125): where its state comes from.
//!
//! The state is the one of the contract, `plugins.port-state`, from the host to the window Plugins and the control
//! API without a second definition. Each case has one source, and the host gives only the ones whose source exists:
//!
//! | Case | Source | Since |
//! | --- | --- | --- |
//! | `none` | no directory `rust/` in the folder of the plugin | step 2 |
//! | `project` | the directory `rust/` | step 2 |
//! | `active` | the record of the gate in the data of the application matches the folder and this build | step 6 |
//! | `stale` | the record is there and does not match: why, as an error | step 6 |
//! | `fell-back` | the memory of the fall back in the data of the application, until the next port turned on | step 7 |
//! | `suggested` | not the host: the service `plugins` of the application, from the busiest window of the code of the plugin (`Account::busiest_code_time`) and the setting `plugins.port-threshold` | step 8 |
//!
//! The gate trusts only its own record: the mark and the module in the folder of the plugin are for the person and for
//! another computer, where the module is replayed again before it runs (docs/decisions/0125, section 8).
//!
//! Until those steps the host never says `active`, `stale` or `fell-back`: no version in Rust runs anywhere yet. It
//! never says `suggested`: the threshold is a setting of the person, which the host does not read; it tells the ones
//! who hear of the statuses when a plugin reaches it (`ProjectPlugins::tell_when_code_reaches`).

use std::path::Path;

use webcyclone_core::api::plugins::PortState;

/// The directory of the folder of a plugin with its sources in Rust: `rust/src/*.rs` (docs/decisions/0124).
pub const RUST: &str = "rust";

/// What the folder of a plugin says of its port now: `rust/` is a directory — not a link to one, as nothing of a
/// plugin is read through a link — or it is not.
pub(crate) fn of_folder(folder: &Path) -> PortState {
    let is_project = std::fs::symlink_metadata(folder.join(RUST)).is_ok_and(|found| found.is_dir());
    match is_project {
        true => PortState::Project,
        false => PortState::None,
    }
}

//! The window Services (R20, docs/decisions/0202). The commands are the ones of the plugin `services`, not of the plugin
//! `editor`: this part does them on the main thread.

use super::Part;
use crate::editor::services;

/// What the part keeps for the window.
pub use crate::editor::services::InWindow;

pub(super) const PART: Part = Part {
    name: "services",
    strings: include_str!("../../../locales/editor/services.en.toml"),
    run: services::run,
    poll: |s, _, _| services::poll(s),
    ..Part::NONE
};

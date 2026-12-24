//! The splits of the editors (UI-3, E26, docs/decisions/0177): [`layout`] is which tabs are in which split, [`twin`] how
//! two tabs show one document.

pub(in crate::editor) mod commands;
pub mod layout;
pub(in crate::editor) mod tabs;
pub mod twin;
pub(in crate::editor) mod view;

#[cfg(test)]
mod tests;

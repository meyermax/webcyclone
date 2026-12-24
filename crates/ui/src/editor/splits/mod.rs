//! The splits of the editors (UI-3, E26, docs/decisions/0177): [`layout`] is which tabs are in which split, [`twin`] how
//! two tabs show one document, [`settings`] what the person chose for them.

pub(crate) mod commands;
pub(crate) mod kept;
pub mod layout;
pub(in crate::editor) mod settings;
pub(in crate::editor) mod tabs;
pub mod twin;
pub(in crate::editor) mod view;

#[cfg(test)]
mod tests;

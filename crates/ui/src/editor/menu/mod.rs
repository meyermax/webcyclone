//! The menu of the text and what its items do (E19, E9, docs/decisions/0177): [`items`] is what it has, [`view`] the menu
//! while it is open, with the lines, the submenus and the looks of every menu of the window ([`crate::menus`]); [`copy`]
//! has the commands of Copy Path/Reference…, [`references`] writes the place of a document for the clipboard,
//! [`hosting`] the address of its page, and [`repository`] reads what the link needs. [`git`] has Git ▸ of the three menus
//! (docs/decisions/0196).

pub mod copy;
pub mod git;
pub mod hosting;
pub(in crate::editor) mod items;
pub mod marks;
pub mod open_in;
pub mod references;
pub mod repository;
pub mod view;

#[cfg(test)]
mod tests;

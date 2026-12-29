//! What a file is to the editors (E22, E49, E52, E57, docs/decisions/0177): [`foreign`] says whether it is the person's
//! own to change and [`protection`] asks before it is changed, [`indents`] how it is indented
//! with the [`settings`] for the files that do not say it, [`types`] its language when
//! the person chose one, with the [`lists`] where both are chosen, [`level`] how much of the colors and of the problems it
//! shows, [`lens`] the code around a mark of the stripe, [`lock`] whether the disk lets it be written; [`picture`] has the numbers of the viewer of pictures
//! and [`viewer`] is that viewer. The commands are in [`commands`].

pub mod commands;
pub mod foreign;
pub mod indents;
pub mod lens;
pub mod level;
pub mod lists;
pub mod lock;
pub mod of_plugins;
pub mod own_types;
pub mod picture;
pub mod protection;
pub mod servers;
pub mod settings;
pub mod types;
pub mod types_page;
pub mod viewer;

#[cfg(test)]
mod level_tests;
#[cfg(test)]
mod lists_tests;
#[cfg(test)]
mod of_plugins_tests;
#[cfg(test)]
mod own_types_tests;
#[cfg(test)]
mod picture_tests;
#[cfg(test)]
mod servers_tests;
#[cfg(test)]
mod tests;

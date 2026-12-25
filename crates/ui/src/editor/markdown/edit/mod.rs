//! Editing a Markdown text (L27, LG-078, ED-146, ED-147, docs/decisions/0208): the marks around words ([`marks`]), the lists
//! and the quotes ([`lists`]), the tables ([`tables`]) and
//! the table of contents ([`contents`]). Every rule is a function of the text and its carets that gives a
//! [`Change`](crate::editor::typing::change::Change), as the ones of `typing`; [`commands`] are what runs them, [`toolbar`]
//! is over what is chosen, [`handles`] are at a table. [`tidy`] puts all of a text
//! in order.

pub mod commands;
pub mod contents;
pub mod fences;
pub mod handles;
pub mod lists;
pub mod marks;
pub mod tables;
#[cfg(test)]
mod tests;
pub mod tidy;
pub mod toolbar;

//! Help in style sheets (L21, LG-054, docs/decisions/0208): the plugin `styles`. [`sheet`] reads CSS and SCSS, [`table`] has
//! the properties with the words of their values, [`checks`] says what is wrong, [`names`] what a sheet declares,
//! [`complete`] what fits at a caret, [`weight`] how much a selector weighs; [`plugin`] gives it to the editor.
//!
//! No server of the language is run: what it takes is a table and a look at the sheets of the project.

pub mod checks;
pub mod complete;
pub mod names;
pub mod plugin;
pub mod sheet;
pub mod table;
#[cfg(test)]
mod tests;
pub mod weight;

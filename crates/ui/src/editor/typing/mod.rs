//! The edits of lines and the typing of code (docs/decisions/0178, the station E3): comments, whole lines, pairs of brackets and
//! quotes. Everything that changes a text is a pure function of the text and its carets that gives a [`change::Change`]; the
//! commands and the keys only call it.

pub mod change;
pub mod chooser;
pub mod clipboard;
pub mod commands;
pub mod comments;
pub mod complete;
pub mod copies;
pub mod copying;
pub mod grammar;
pub mod jsdoc;
pub mod keys;
pub mod lines;
pub mod moving;
pub mod pairs;
pub mod pieces;
pub mod scan;
pub mod smart_keys;
pub mod surround;
pub mod tags;

#[cfg(test)]
mod tests;

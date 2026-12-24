//! The refactorings (stage N, docs/decisions/0187): what the server of TypeScript 7 does not do is made here from the
//! structure of the texts. A refactoring is a [`plan::Plan`] first — the places of the files and what stands there after
//! it —, which the person may look at, and is done as one change with one undo.
//!
//! - N17, the names of a file that moves: [`moving`] with the rules of [`paths`], the places by [`specifiers`] and
//!   [`mentions`], the files by [`candidates`], the dialogs in [`asked`] and [`view`].
//! - [`preview`]: the plan in the window Find, before it is done.

pub mod asked;
pub mod candidates;
pub mod dragged;
mod json;
pub mod mentions;
pub mod moving;
pub mod paths;
pub mod plan;
pub mod preview;
pub mod specifiers;
pub mod view;

#[cfg(test)]
mod tests;

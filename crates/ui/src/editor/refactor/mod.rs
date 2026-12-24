//! The refactorings (stage N, docs/decisions/0187): what the server of TypeScript 7 does not do is made here from the
//! structure of the texts. A refactoring is a [`plan::Plan`] first — the places of the files and what stands there after
//! it —, which the person may look at, and is done as one change with one undo.
//!
//! - N17, the names of a file that moves: [`moving`] with the rules of [`paths`], the places by [`specifiers`] and
//!   [`mentions`], the files by [`candidates`], the dialogs in [`asked`] and [`view`].
//! - [`preview`]: the plan in the window Find, before it is done.
//! - N18, a name for an expression: [`introduce`] asks with the list of [`choice`], [`expressions`] and [`variable`] make
//!   the edits on the tree of [`code`], the person types the name [`in_place`].

pub mod asked;
pub mod candidates;
pub mod choice;
pub mod code;
pub mod dragged;
pub mod expressions;
pub mod in_place;
pub mod introduce;
mod json;
pub mod mentions;
pub mod moving;
pub mod paths;
pub mod plan;
pub mod preview;
pub mod specifiers;
pub mod variable;
pub mod view;

#[cfg(test)]
mod code_tests;
#[cfg(test)]
mod tests;

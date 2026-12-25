//! The refactorings (stage N, docs/decisions/0187): what the server of TypeScript 7 does not do is made here from the
//! structure of the texts. A refactoring is a [`plan::Plan`] first — the places of the files and what stands there after
//! it —, which the person may look at, and is done as one change with one undo.
//!
//! - N17, the names of a file that moves: [`moving`] with the rules of [`paths`], the places by [`specifiers`] and
//!   [`mentions`], the files by [`candidates`], the dialogs in [`asked`] and [`view`].
//! - [`preview`]: the plan in the window Find, before it is done.
//! - N18, a name for an expression: [`introduce`] asks with the list of [`choice`], [`expressions`] and [`variable`] make
//!   the edits on the tree of [`code`], the person types the name [`in_place`].
//! - N46, [`this`] lists what works at the caret; [`rename`] asks what Rename of a name changes besides the code, which
//!   [`symbol`] finds, with [`conflicts`] and the name of the file ([`file_names`]). [`form`] is the dialog of these.
//! - N47, [`introduce`] makes a [`constant`], a [`field`], a [`parameter`] and a name for [`types`] too; [`extract`] is
//!   Extract Method, whose [`function`] knows what goes in and out, and [`interface`] of a class. Their types are the
//!   ones that the text says ([`typed`]) or the server ([`server_types`]).
//! - N19, [`declarations`] move to another file with their imports.
//! - N50, [`delete`] asks before something goes that others may use: [`deleting`] finds them, [`removal`] says what goes
//!   out of the texts. [`copying`] is Copy with a new name.

pub mod asked;
pub mod candidates;
pub mod choice;
pub mod code;
pub mod conflicts;
pub mod constant;
pub mod conversions;
pub mod copying;
pub mod declarations;
pub mod delete;
pub mod deleting;
pub mod destructure;
pub mod dragged;
pub mod exports;
pub mod expressions;
pub mod extract;
pub mod field;
pub mod file_names;
pub mod form;
pub mod form_view;
pub mod function;
pub mod in_place;
pub mod inline;
pub mod intentions;
pub mod interface;
pub mod interface_usages;
pub mod introduce;
mod json;
pub mod mentions;
pub mod moving;
pub mod parameter;
pub mod paths;
pub mod placed;
pub mod plan;
pub mod preview;
pub mod removal;
pub mod rename;
pub mod server_types;
pub mod signature;
pub mod specifiers;
pub mod symbol;
pub mod this;
pub mod typed;
pub mod types;
pub mod usages;
pub mod variable;
pub mod view;
pub mod whole_imports;

#[cfg(test)]
mod code_tests;
#[cfg(test)]
mod delete_tests;
#[cfg(test)]
mod extract_tests;
#[cfg(test)]
mod rename_tests;
#[cfg(test)]
mod tests;

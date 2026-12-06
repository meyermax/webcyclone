//! The repository of the configuration (stage 5, AG-4, docs/decisions/0094): the directory of the settings — the
//! settings, the key bindings and the global plugins — is the working tree of a repository of the system `git`.
//! Every change an agent makes is a commit of its own and rolls back by one command, without touching what a person
//! did (report of the probe of the repository, docs/decisions/0091, decisions 7–9).
//!
//! - [`git`]: which `git` runs and how — an empty environment, the settings that run programs or change bytes
//!   given on the command line, a limit of time; the stub `/usr/bin/git` of macOS is never run.
//! - [`rules`]: what in the directory is configuration; the answers about permissions and the data of the
//!   application never are (AG-5).
//! - [`message`]: who made a change and with which method, in marks an agent cannot write.
//! - [`layout`]: where the directory of git is — one decision in one place.
//! - [`repository`]: the operations — a change of a method, `changes.commit`, a rollback, the list.
//! - [`queue`]: [`Changes`], the operations on one thread of their own, in the order they come (AR-4).
//! - [`saves`]: the saves of a person that every process with this directory of the settings sees.
//!
//! It depends on the core only: its error and codes (AR-1). The control API and the application use it.

pub mod errors;
pub mod git;
pub mod layout;
pub mod message;
pub mod queue;
pub mod repository;
pub mod rules;
pub mod saves;

#[cfg(test)]
mod tests;

pub use git::{Git, MINIMUM};
pub use layout::Layout;
pub use message::{Actor, Kind, Marks};
pub use queue::Changes;
pub use repository::{
    Applied, Change, Limits, Repository, Scope, State, Target, Written, describe, remove_file,
    write_file,
};

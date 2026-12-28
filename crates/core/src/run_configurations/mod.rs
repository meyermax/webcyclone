//! What a person runs (R1–R5, R15–R18, docs/decisions/0201): the runs of a project with their names — a file of Node.js, a
//! script of `package.json`, tests, a command, several of them at once —, how they are kept, and the program that each of them
//! is.
//!
//! The window starts the programs (`webcyclone_ui::runs`); here is only what does not need one.

pub mod kept;
pub mod model;
pub mod program;
pub mod webstorm;

pub use kept::{Read, read, written};
pub use model::{Configuration, Kind, LIMIT_OF_TEMPORARY, List, PROMPT, Step, Tests};
pub use program::{Around, Wrong, program_of, script_of};

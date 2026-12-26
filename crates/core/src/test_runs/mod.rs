//! The tests of a project (R13, R14, R23, R24, R25, docs/decisions/0204): which framework a file is for and which tests are
//! in it, the command that runs them, what the reporters say while they run, and the tree of the results.
//!
//! The window runs the program as any other of the person ([`crate::Processes`]) and draws the tree; here is only what
//! does not need a window.

pub mod coverage;
pub mod events;
pub mod folder;
pub mod frameworks;
pub mod places;
pub mod results;
pub mod source;

pub use events::{Attachment, Failure, State, Values, without_escapes};
pub use folder::{Folder, Package, Reader, Report, settings_near};
pub use frameworks::{
    Chosen, Extra, Framework, MEASURERS, Scope, arguments, framework_of, measured, words,
};
pub use places::{Place, own_place, place_in};
pub use results::{Counts, Order, Results, Row, Shows};
pub use source::{Found, Kind, Part, at_line, names, tests_of};

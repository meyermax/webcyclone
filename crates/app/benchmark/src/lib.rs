//! Measures the startup, the memory, the editor, the language server and the search of the application,
//! writes a row of the trend and judges the numbers against the targets (QA-1). It starts the product
//! binary and reads what `--report-startup` and `--benchmark` print. How it is measured and why:
//! `docs/decisions/0014`, the editor: `docs/decisions/0023`, the targets of stage 2:
//! `docs/decisions/0034`.
//!
//! A measurement that could not be made fails the run; a number beyond its target fails it too, after the
//! row is written. A busy machine is said and written, the person decides whether the run counts.

mod application;
pub mod conditions;
pub mod fetch;
mod fixture;
pub mod language_server;
pub mod large_project;
mod measurement;
mod memory;
mod numbers;
pub mod reference;
pub mod source;
pub mod targets;
pub mod trend;

pub use application::{Application, Keystroke, Measured, Outcome, Shown, children_of, work_of};
pub use fixture::Fixture;
pub use measurement::{
    Around, Launcher, Memories, Method, Numbers, Opening, Places, REPOSITORY_CHURN, STAGE_3_TYPING,
    STREAM_FILE, Searching, Stage3, Startup, TYPING, Typing, TypingScenario, measure,
};
pub use memory::{Memory, parse_footprint};
pub use numbers::{Percentiles, Summary};

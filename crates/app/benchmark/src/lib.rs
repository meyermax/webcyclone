//! Measures the startup, the memory and the editor of the application and writes a row of the trend (QA-1).
//! It starts the product binary and reads what `--report-startup` and `--benchmark` print. How it is
//! measured and why: `docs/decisions/0014`, the editor: `docs/decisions/0023`.
//!
//! There are no limits here: numbers fail nothing, a measurement that could not be made does.

mod application;
pub mod conditions;
mod fixture;
pub mod large_project;
mod measurement;
mod memory;
mod numbers;
pub mod source;
pub mod trend;

pub use application::{Application, Keystroke, Measured, Outcome, Shown};
pub use fixture::Fixture;
pub use measurement::{
    Method, Numbers, Searching, TYPING, Typing, TypingScenario, measure, measure_search,
};
pub use memory::{Memory, parse_footprint};
pub use numbers::{Percentiles, Summary};

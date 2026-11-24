//! Measures the startup and the memory of the application and writes a row of the trend (QA-1). It
//! starts the product binary and reads what `--report-startup` prints. How it is measured and why:
//! `docs/decisions/0014`.
//!
//! There are no limits here: numbers fail nothing, a measurement that could not be made does.

mod application;
pub mod conditions;
mod fixture;
mod measurement;
mod memory;
mod numbers;
pub mod trend;

pub use application::{Application, Outcome, Shown};
pub use fixture::Fixture;
pub use measurement::{Method, Numbers, measure};
pub use memory::{Memory, parse_footprint};
pub use numbers::Summary;

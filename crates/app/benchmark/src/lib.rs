//! Measures the startup, the memory, the editor, the language server and the search of the application,
//! writes a row of the trend and judges the numbers against the targets (QA-1). It starts the product
//! binary and reads what `--report-startup` and `--benchmark` print. How it is measured and why:
//! `docs/decisions/0014`, the editor: `docs/decisions/0023`, the targets of stage 2:
//! `docs/decisions/0034`, the measures of stage 3: `docs/decisions/0061`, the third-party plugins of stage 4:
//! `docs/decisions/0083`.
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
pub mod plugins;
pub mod reference;
pub mod source;
pub mod targets;
pub mod trend;

pub use application::{
    Application, Keystroke, Measured, Outcome, PluginCost, Plugins, Shown, children_of, work_of,
};
pub use fixture::{Fixture, PluginPlaces};
pub use measurement::{
    Around, Launcher, Memories, Method, Numbers, Opening, Places, REPOSITORY_CHURN, STAGE_3_TYPING,
    STAGE_4_TYPING, STREAM_FILE, Searching, Stage3, Stage4, Startup, TYPING, Typing,
    TypingScenario, Woken, measure,
};
pub use memory::{Memory, parse_footprint};
pub use numbers::{Percentiles, Summary};

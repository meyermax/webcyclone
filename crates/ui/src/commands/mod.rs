//! Running commands for the person and for plugins: the same runner as in `main`. Which command the keys of the window
//! run, and the commands the window does itself, are the station R4's (docs/decisions/0155).

mod agent;
mod runner;

pub use agent::{AgentRun, run_for_agent};
pub use runner::CommandRunner;

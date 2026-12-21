//! Running commands for the person and for plugins: the same runner as in `main`. Which command the keys of the window
//! run, and the commands the window does itself, are the station R4's (docs/decisions/0155).

mod runner;

pub use runner::CommandRunner;

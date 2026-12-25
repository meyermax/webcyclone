//! Docker (R31, R30, docs/decisions/0205): what a Dockerfile says ([`dockerfile`]), what is wrong in it and what may
//! stand in it. Nothing here starts the program `docker`.

mod check;
mod complete;
mod dockerfile;

pub use check::{Problem, Wrong, check};
pub use complete::offers;
pub use dockerfile::{Dockerfile, Instruction, Stage, parse};

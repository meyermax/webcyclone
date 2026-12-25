//! Docker (R31, R30, docs/decisions/0205): what a Dockerfile says ([`dockerfile`]), what is wrong in it and what may
//! stand in it; the services of a file of Compose; what the program `docker` says it has. Nothing here starts it.

mod check;
mod complete;
mod compose;
mod dockerfile;
mod things;

pub use check::{Problem, Wrong, check};
pub use complete::offers;
pub use compose::{Compose, Service, is_compose, services};
pub use dockerfile::{Dockerfile, Instruction, Stage, parse};
pub use things::{Container, Image, Named, OfCompose, State, containers, images, named};

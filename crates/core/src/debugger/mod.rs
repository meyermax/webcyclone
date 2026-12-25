//! The debugger of Node.js (R7, docs/decisions/0203): it speaks the protocol of the inspector (V8 and Node.js) with every
//! process of a debugged run, over a connection to this computer only. The expressions of the person are worked out by the
//! program that is debugged, never by this one.
//!
//! - [`isolate`]: a thread of the program as a machine without a connection: breakpoints, steps, stops.
//! - [`process`]: a process with its threads.
//! - [`session`]: the run: finds the processes, connects, and is what the window holds.
//! - [`attach`]: the programs that run already and let a debugger in.
//! - [`inspect`]: what the person looks at while it stands: values, expressions.
//! - [`console`]: what the program writes to its console.
//! - [`breakpoints`], [`values`], [`source_map`], [`places`]: what they speak about.
//! - [`socket`]: the connection.

pub mod attach;
pub mod breakpoints;
pub mod console;
pub mod inspect;
pub mod isolate;
pub mod places;
pub mod process;
pub mod session;
pub mod socket;
pub mod source_map;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod values;

#[cfg(test)]
mod tests;

pub use breakpoints::{Breakpoint, Log};
pub use isolate::{Answer, Errors, Frame, Go, Place, Scope, Set, Start, Stop, Wanted, Why};
pub use session::{Said, Session, ThreadKey, ThreadShown};
pub use source_map::Spot;
pub use values::{Property, Remote};

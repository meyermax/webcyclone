//! The control API for external agents (stage 5, AG-1…AG-11): one table of methods from which the socket with
//! JSON-RPC, `webcyclone ctl`, the bridge of MCP and the reference of the methods come (plan of stage 5, decision 1;
//! docs/decisions/0092).
//!
//! - [`table`]: what a method is; [`methods`]: every method of the stage, a file per group; [`NOT_YET`]: the
//!   methods whose handlers the next steps make.
//! - [`handler`]: the interface of a handler and the call it gets; the handlers themselves are in the application.
//! - [`errors`]: an `ApiError` in an error of JSON-RPC and the meaning of each code of this API (AG-6).
//! - [`policy`]: what an agent may not do, one check for every face (AG-5).
//! - [`reference`]: the page `docs/agent/methods.md`.
//!
//! This crate depends on the core only: its errors, codes and the rule of what can be shown in a line (AR-1). The
//! channel itself — the socket, `ctl`, MCP — is step 3.

pub mod errors;
pub mod handler;
pub mod methods;
mod not_yet;
pub mod policy;
pub mod project;
pub mod reference;
pub mod table;
pub mod types;

pub use handler::{
    Agent, Answer, Call, Cancel, Face, Handler, Handlers, Input, IntoValue, Pending, Reply, Run,
    Snapshot,
};
pub use methods::{
    app, changes, commands, contract, diagnostics, docs, documents, keymap, plugins, recording,
    settings,
};
pub use not_yet::{NOT_YET, Waiting, is_waiting, step_of};
pub use table::{API_VERSION, Effect, Kind, Method, Runs, Scope, Source, Spec};

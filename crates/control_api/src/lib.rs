//! The control API for external agents (stage 5, AG-1…AG-11): one table of methods from which the socket with
//! JSON-RPC, `webcyclone ctl`, the bridge of MCP and the reference of the methods come (plan of stage 5, decision 1;
//! docs/decisions/0092).
//!
//! - [`table`]: what a method is; [`methods`]: every method of the stage, a file per group; [`NOT_YET`]: the
//!   methods whose handlers the next steps make.
//! - [`handler`]: the interface of a handler and the call it gets; the handlers themselves are in the application.
//! - [`errors`]: an `ApiError` in an error of JSON-RPC and the meaning of each code of this API (AG-6).
//! - [`policy`]: what an agent may not do, one check for every face (AG-5).
//! - [`reference`]: the page `docs/agent/methods.md`; [`points`]: the extension points of `contract.*` and their
//!   pages, `docs/agent/points`; [`documentation`]: every page of `docs/agent` in the binary, for `docs.*` and the
//!   resources of MCP; [`codes`] and [`pages`]: the pages of the error codes and of what is closed.
//!
//! - The channel (step 3, docs/decisions/0093): [`socket`] — where the socket is and who may connect; [`wire`] —
//!   the lines of JSON-RPC; [`server`] — the thread that reads, checks and answers them; [`client`] and [`ctl`] —
//!   `webcyclone ctl`; [`mcp`] — the bridge of MCP.
//!
//! - [`hook`]: what Claude Code of a tab of the terminal hears with each message of the person (L10,
//!   docs/decisions/0212).
//!
//! This crate depends on the core only: its errors, codes and the rule of what can be shown in a line (AR-1).

pub mod claude_session;
pub mod client;
pub mod codes;
pub mod ctl;
pub mod documentation;
pub mod errors;
pub mod handler;
pub mod hook;
pub mod mcp;
pub mod methods;
mod not_yet;
pub mod other_sessions;
pub mod pages;
pub mod person;
pub mod points;
pub mod policy;
pub mod port_task;
pub mod project;
pub mod question;
pub mod reference;
pub mod server;
pub mod socket;
pub mod table;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod types;
pub mod wire;

#[cfg(test)]
mod channel_tests;

pub use handler::{
    Agent, Answer, Call, Cancel, Face, Handler, Handlers, Input, IntoValue, Pending, Reply, Run,
    Snapshot, json_size,
};
pub use methods::{
    app, changes, code, commands, contract, diagnostics, docs, documents, keymap, notifications,
    plugins, recording, runs, search, settings, status_bar, tool_windows, window,
};
pub use not_yet::{NOT_YET, Waiting, is_waiting, step_of};
pub use table::{API_VERSION, Effect, Kind, Method, Runs, Scope, Source, Spec};

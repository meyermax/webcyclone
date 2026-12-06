//! Throwaway probe of stage 5, step 1, "the channel": the socket of the control API, `ctl` and the MCP bridge U2,
//! from one table of methods (AG-1, AG-5, AG-6, SEC-1, REL-1, AR-4). The answers and the numbers are in
//! `docs/plans/stage-5/report-step-1-channel.md`.

pub mod cli;
pub mod client;
pub mod error;
pub mod jsonrpc;
pub mod mcp;
pub mod paths;
pub mod policy;
pub mod server;
pub mod state;
pub mod table;

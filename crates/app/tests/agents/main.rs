//! The agents and the window on Rune (RS-4 of stage S, docs/decisions/0165): the control API against the running program
//! on the headless runtime — the socket, `webcyclone ctl` and the bridge of MCP —, what an agent sees of the window, the
//! changes of agents with their Undo, the recordings and their replay, a session of an agent in the terminal. The tests
//! that `main` has came over from `tests/application` with their names.

mod support;

mod acceptance;
mod acceptance_6;
mod agent;
mod agent_changes;
mod contract_points;
mod control;
mod control_actions;
mod control_calls;
mod faces;
// The tests of the terminal use the rest of it.
#[allow(dead_code)]
#[path = "../terminal/played.rs"]
mod played;
mod port_check;
mod port_fallback;
mod port_gate;
mod port_project;
mod port_threshold;
mod quit_recording;
mod reading;
mod recipes;
mod recording;
mod replay;
mod review_a;
mod review_a_fixes;
mod review_b;
mod visible;
mod window;
mod window_events;
mod window_gate;

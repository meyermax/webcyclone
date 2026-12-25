//! The agents and the window on Rune (RS-4 of stage S, docs/decisions/0165): the control API against the running program
//! on the headless runtime — the socket, `webcyclone ctl` and the bridge of MCP —, what an agent sees of the window, the
//! changes of agents with their Undo, the recordings and their replay, a session of an agent in the terminal. The tests
//! that `main` has came over from `tests/application` with their names.

// The program without one of the built-in plugins (AR-1): fewer tests, which use fewer of the helpers.
#![cfg_attr(
    not(all(
        feature = "builtin-agent",
        feature = "builtin-plugins",
        feature = "builtin-terminal"
    )),
    allow(dead_code)
)]

mod support;
mod together;
/// The commands that the parts of the editors bring.
#[path = "../support/waiting.rs"]
#[allow(dead_code)]
mod waiting;

mod acceptance;
mod acceptance_6;
#[cfg(all(feature = "builtin-agent", feature = "builtin-terminal"))]
mod agent;
mod agent_changes;
mod code;
mod commands_of_the_build;
mod contract_points;
mod control;
mod control_actions;
mod control_calls;
mod faces;
#[cfg(all(
    unix,
    feature = "builtin-agent",
    feature = "builtin-plugins",
    feature = "builtin-terminal"
))]
mod inline;
// The tests of the terminal use the rest of it.
#[cfg(feature = "builtin-terminal")]
#[allow(dead_code)]
#[path = "../terminal/played.rs"]
mod played;
mod port_check;
mod port_fallback;
mod port_gate;
mod port_project;
#[cfg(feature = "builtin-plugins")]
mod port_threshold;
#[cfg(feature = "builtin-plugins")]
mod quit_recording;
mod reading;
mod recipes;
#[cfg(feature = "builtin-plugins")]
mod recording;
#[cfg(feature = "builtin-plugins")]
mod replay;
#[cfg(all(feature = "builtin-plugins", feature = "builtin-terminal"))]
mod review_a;
#[cfg(all(feature = "builtin-plugins", feature = "builtin-terminal"))]
mod review_a_fixes;
mod review_b;
mod two_projects;
mod visible;
mod window;
mod window_events;
mod window_gate;

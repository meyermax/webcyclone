//! The handlers of the methods of the control API (stage 5, docs/decisions/0092). The table — names, types, texts,
//! limits — is in `webcyclone-control-api`; here is what each method does with the application.
//!
//! A file per group of methods registers the handlers of its group and nothing else; [`handlers`] calls every group
//! and does not change. A group that steps working at once share has a file per step (`plugins/`). A method gets
//! its handler in the step that removes it from `webcyclone_control_api::NOT_YET`; the test below fails while the
//! two disagree. The errors of a handler come from `webcyclone-control-api` and the core, in English for agents:
//! the texts of `crates/app/src` are the person's and live in `locales` (QA-4).
//!
//! [`channel`] runs the server of the socket with these handlers (step 3, docs/decisions/0093).

use webcyclone_control_api::Handlers;
use webcyclone_ui::State;

mod acting;
mod app;
mod asking;
mod changes;
mod channel;
mod code;
mod code_changes;
mod commands;
mod contract;
mod diagnostics;
mod docs;
mod documents;
mod inside;
mod keymap;
mod notifications;
mod person;
pub(crate) mod plugins;
mod project;
mod recording;
mod runs;
mod search;
mod settings;
mod shown;
mod status_bar;
mod tool_windows;
mod window;

pub(crate) use channel::{Control, listen, projects_changed, start_for, switched_on};
pub use channel::{ControlStartup, SETTING, raise_descriptor_limit, socket_path, start};
/// How long `diagnostics.list` waits for the language servers of its project to start (docs/decisions/0119).
pub use diagnostics::SERVERS_WAIT as DIAGNOSTICS_WAIT;

/// The handlers of every method that answers in this build: what the server of the control API serves, and so
/// what its reference, the tools of MCP and the help of `ctl` name.
pub fn handlers() -> Handlers<State> {
    let mut handlers = Handlers::new();
    app::register(&mut handlers);
    docs::register(&mut handlers);
    contract::register(&mut handlers);
    documents::register(&mut handlers);
    diagnostics::register(&mut handlers);
    code::register(&mut handlers);
    code_changes::register(&mut handlers);
    plugins::register(&mut handlers);
    tool_windows::register(&mut handlers);
    search::register(&mut handlers);
    notifications::register(&mut handlers);
    status_bar::register(&mut handlers);
    window::register(&mut handlers);
    commands::register(&mut handlers);
    settings::register(&mut handlers);
    keymap::register(&mut handlers);
    changes::register(&mut handlers);
    recording::register(&mut handlers);
    runs::register(&mut handlers);
    // Not of the table: the command of a terminal (U20).
    person::register(&mut handlers);
    handlers
}

#[cfg(test)]
mod tests {
    use webcyclone_control_api::{is_waiting, step_of, table};

    /// AG-1, AG-7: a method answers exactly when it is not in `NOT_YET`, so that an agent never sees a method that
    /// does not answer and no answering method is left out of the reference.
    #[test]
    fn ag1_ag7_a_method_has_a_handler_exactly_when_it_does_not_wait() {
        let handlers = super::handlers();
        let mut problems = Vec::new();
        for method in table::all() {
            let has = handlers.get(method.name).is_some();
            match (has, step_of(method.name)) {
                (true, Some(step)) => problems.push(format!(
                    "{} has a handler and is in NOT_YET (step {step}): remove it there",
                    method.name
                )),
                (false, None) => problems.push(format!(
                    "{} has no handler and is not in NOT_YET: an agent would see a method that does not answer",
                    method.name
                )),
                _ => {}
            }
        }
        assert!(problems.is_empty(), "{}", problems.join("\n"));
        let answering: Vec<&str> = handlers.methods().map(|method| method.name).collect();
        let expected: Vec<&str> = table::answering().map(|method| method.name).collect();
        assert_eq!(answering, expected);
        assert!(answering.iter().all(|name| !is_waiting(name)));
    }
}

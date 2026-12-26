//! The view of the code in the window (station E5, docs/decisions/0180).

use rune::Runtime;
use webcyclone_core::api::commands::Argument;

use crate::{
    editor::{find, tests::answer_of},
    testing::{settle, wait_until},
    window::State,
};

mod breadcrumbs;
mod centered;
mod encoding;
mod encodings;
mod folding;
mod hierarchy;
mod hints;
mod ligatures;
mod lines;
mod margin;
mod marks;
mod scroll_bars;
mod sticky;
mod stripe;
mod usages;
mod vision;
mod wraps;
mod zoom;

/// Runs a command as a person does, and waits until it is done: it comes to the window from a thread.
fn ran(rt: &mut Runtime<State>, command: &str, arguments: Vec<Argument>) {
    let calls = &rt.state.editor.link.as_ref().expect("a project").calls;
    let call = calls.run_command_by_person(command, arguments).unwrap();
    answer_of(rt, call).unwrap();
    settle(rt, 2);
}

/// Waits until the search in the file has its answer, and the window shows it.
fn searched(rt: &mut Runtime<State>) {
    settle(rt, 2);
    wait_until(rt, "the search ended", |s| {
        let panel = find::panel(s.editor.front().unwrap());
        panel.is_none_or(|panel| !panel.session.is_searching())
    });
    settle(rt, 2);
}

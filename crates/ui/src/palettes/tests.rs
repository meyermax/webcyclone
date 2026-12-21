//! The tests of the station of this module run here: on `rune::Runtime` without a window, with the core on a temporary
//! project (`crate::testing`). The sample below is R0's: it shows how such a test starts.

use crate::{
    testing::{TestProject, headless, wait_until},
    window::State,
};
use std::sync::Arc;

use crate::{plugin::FIND_ACTION, testing::settle};

/// RU-6: a command of the plugin `ui` that a plugin runs reaches the window on its main thread, and its answer goes
/// back to the plugin: Find Action is not done by the window of R0, so the plugin hears that.
#[test]
fn ru6_a_command_of_the_window_reaches_it_on_the_main_thread() {
    let project = TestProject::new();
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    settle(&mut rt, 1);
    let calls = rt
        .state
        .project
        .as_ref()
        .expect("the project")
        .calls
        .clone();
    let catalog = rt.state.project.as_ref().unwrap().runner.catalog().clone();
    let commands = catalog.commands(&webcyclone_core::ContextKeys::default(), "en");
    assert!(
        commands.iter().any(|command| command.id == FIND_ACTION),
        "the command is in the catalog"
    );
    let (answer, answered) = async_channel::bounded(1);
    let call = calls
        .run_command(FIND_ACTION, Vec::new())
        .expect("the call starts");
    let runtime = rt.state.project.as_ref().unwrap().runtime.clone();
    runtime.spawn(Box::pin(async move {
        let _ = answer.send(call.await).await;
    }));
    let answered = Arc::new(answered);
    let waiting = answered.clone();
    wait_until(&mut rt, "the window answers", move |_| !waiting.is_empty());
    let error = answered.try_recv().expect("an answer").unwrap_err();
    // The window answered, not a window that is gone: that error has the same code and another message.
    assert_eq!(error, crate::window::not_yet(FIND_ACTION));
}

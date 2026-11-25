//! The messages in the window: what is seen when there are several (REL-1).

use std::time::Duration;

use gpui_kit::{
    MouseButton, TestAppContext,
    test::{ClickOptions, TestWindowExt as _},
};
use webcyclone_core::{ErrorCode, api::errors::ApiError};
use webcyclone_ui::MESSAGE_ID;

use crate::harness::{self, Shell};

fn errors(names: &[&str]) -> Vec<ApiError> {
    let error = |name: &&str| ErrorCode::PluginUnknown.error("place", *name, "", "nothing");
    names.iter().map(error).collect()
}

/// What each of the messages says about the errors of this test, a name on a line.
fn messages(shell: &Shell, cx: &mut TestAppContext) -> Vec<String> {
    shell.settle(cx);
    let messages = shell.update(cx, |window, _| window.find_all(MESSAGE_ID));
    let names = messages.iter().map(|message| {
        let lines = message.label().unwrap().lines().map(|line| {
            let line = line.trim_start_matches("place: ");
            line.trim_end_matches(". To fix it: nothing.")
        });
        lines.collect::<Vec<_>>().join(" ")
    });
    let mut names: Vec<_> = names.collect();
    names.sort();
    names
}

fn pass_time(shell: &Shell, cx: &mut TestAppContext) {
    for _ in 0..100 {
        cx.executor().advance_clock(Duration::from_millis(100));
        shell.settle(cx);
    }
}

/// A message on top of another one would hide it.
#[gpui_kit::test]
fn rel1_what_is_not_used_is_one_message(cx: &mut TestAppContext) {
    let shell = harness::open(Vec::new(), |_| {}, cx);
    shell.messages.not_used(errors(&["a1", "a2", "a3", "a4"]));
    assert_eq!(messages(&shell, cx), ["a1 a2 a3 a4"]);
    shell.messages.not_used(errors(&["b1"]));
    assert_eq!(messages(&shell, cx), ["a1 b1 a2 a3 a4"]);
    // The first error of each of them has a place before the second one of any.
    shell.messages.not_used(errors(&["c1", "c2"]));
    assert_eq!(messages(&shell, cx), ["a1 b1 c1 a2 c2 And 2 more"]);
    // The same again says nothing new.
    shell.messages.not_used(errors(&["b1"]));
    assert_eq!(messages(&shell, cx), ["a1 b1 c1 a2 c2 And 2 more"]);
    pass_time(&shell, cx);
    assert_eq!(messages(&shell, cx), ["a1 b1 c1 a2 c2 And 2 more"]);
}

#[gpui_kit::test]
fn rel1_what_was_closed_does_not_come_back(cx: &mut TestAppContext) {
    let shell = harness::open(Vec::new(), |_| {}, cx);
    shell.messages.not_used(errors(&["a"]));
    pass_time(&shell, cx);
    shell.update(cx, |window, cx| {
        let middle = ClickOptions::new().with_button(MouseButton::Middle);
        window.click_with_options(MESSAGE_ID, middle, cx);
    });
    pass_time(&shell, cx);
    assert_eq!(messages(&shell, cx), [""; 0]);
    shell.messages.not_used(errors(&["b"]));
    assert_eq!(messages(&shell, cx), ["b"]);
}

/// They are about something else, and they go on their own.
#[gpui_kit::test]
fn rel1_errors_of_commands_are_messages_of_their_own(cx: &mut TestAppContext) {
    let shell = harness::open(Vec::new(), |_| {}, cx);
    shell.messages.not_used(errors(&["a"]));
    shell.messages.command_failed(errors(&["b"]).remove(0));
    shell.messages.command_refused(errors(&["c"]).remove(0));
    shell.messages.command_refused(errors(&["c"]).remove(0));
    assert_eq!(messages(&shell, cx), ["a", "b", "c"]);
    pass_time(&shell, cx);
    assert_eq!(messages(&shell, cx), ["a"]);
}

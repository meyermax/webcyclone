use std::{future::ready, sync::Arc, time::Duration};

use super::*;
use crate::{
    api::{Plugin, manifest::StringResource},
    call::{Calls, Limits},
    point::TrustLevel,
    testing::{
        ThreadRuntime, handlers, pick_list, plugin, status_item, text_command, text_prompt, wait,
    },
};

/// The plugin `a` with a list, a status item and a prompt; `b` with a status item of its own.
fn registry() -> Registry {
    let registry = Registry::new();
    let mut a = Plugin {
        handlers: handlers(|_| ready(Ok(()))),
        ..plugin(
            "a",
            vec![
                pick_list("a.branches").into(),
                status_item("a.branch").into(),
                text_prompt("a.new-branch", "a.create-branch").into(),
                text_command("a.create-branch", &[("text", true)]).into(),
            ],
        )
    };
    a.manifest.strings = vec![StringResource {
        locale: "en".into(),
        toml: "title = \"Title\"\ntaken = \"%{branch} exists\"".into(),
    }];
    registry.register(a, TrustLevel::BuiltIn).unwrap();
    let b = Plugin {
        handlers: handlers(|_| ready(Ok(()))),
        ..plugin("b", vec![status_item("b.server").into()])
    };
    registry.register(b, TrustLevel::BuiltIn).unwrap();
    registry
}

fn described(requests: &PickRequests) -> Vec<String> {
    let taken = requests.take().into_iter();
    taken.map(|request| request.described()).collect()
}

/// GIT-4: a list goes to the window in the middle or above a status item of its plugin, a prompt with what
/// was typed and why it was not taken; in the order they were asked, from any thread, at once (AR-4).
#[test]
fn git4_what_a_plugin_shows_goes_to_the_window_in_order() {
    let (service, requests) = pick_lists(registry());
    service
        .show("a.branches".into(), None, PickAnchor::Center)
        .unwrap();
    let from_another_thread = service.clone();
    std::thread::spawn(move || {
        let anchor = PickAnchor::StatusItem("a.branch".into());
        let context = Some("refs/heads/main".into());
        from_another_thread
            .show("a.branches".into(), context, anchor)
            .unwrap();
    })
    .join()
    .unwrap();
    let error = Some(Message::new("taken").with("branch", "main"));
    let arguments = vec![Argument::new("from", "main")];
    service
        .ask_text("a.new-branch".into(), "main".into(), error, arguments)
        .unwrap();
    assert_eq!(
        described(&requests),
        [
            "show-list a.branches - center",
            "show-list a.branches refs/heads/main status-item a.branch",
            "ask-text a.new-branch \"main\" error taken",
        ]
    );
    assert!(described(&requests).is_empty(), "taken once");
    // The window is gone: nobody shows anything, and the plugin is not told an error.
    drop(requests);
    service
        .show("a.branches".into(), None, PickAnchor::Center)
        .unwrap();
}

/// GIT-4, AG-6: what is not there, or is of another plugin, is an error that says so.
#[test]
fn git4_a_list_or_a_prompt_that_is_not_there_is_an_error() {
    let (service, requests) = pick_lists(registry());
    let show = |list: &str, anchor: PickAnchor| service.show(list.into(), None, anchor);
    let error = show("a.tags", PickAnchor::Center).expect_err("a list that is not there");
    assert_eq!(error.code, "contribution.unknown", "{error}");
    let item = PickAnchor::StatusItem("a.tag".into());
    let error = show("a.branches", item).expect_err("a status item that is not there");
    assert_eq!(error.code, "status-bar.unknown", "{error}");
    let foreign = PickAnchor::StatusItem("b.server".into());
    let error = show("a.branches", foreign).expect_err("a status item of another plugin");
    assert_eq!(error.code, "contribution.foreign-id", "{error}");
    assert!(error.message.contains("plugin b"), "{error}");

    let ask = |prompt: &str, error| service.ask_text(prompt.into(), String::new(), error, vec![]);
    let error = ask("a.old-branch", None).expect_err("a prompt that is not there");
    assert_eq!(error.code, "contribution.unknown", "{error}");
    let missing = Some(Message::new("missing"));
    let error = ask("a.new-branch", missing).expect_err("an error without a text");
    assert_eq!(error.code, "strings.missing-text", "{error}");
    assert!(described(&requests).is_empty(), "nothing is shown");
}

/// GIT-4: the items come from the handler of the list within the limit of a command; a label of data that is
/// too long is cut.
#[test]
fn git4_the_items_of_a_list_come_from_its_handler() {
    let registry = registry();
    let limits = Limits {
        command: Duration::from_secs(10),
        ..Limits::default()
    };
    let calls = Calls::with_limits(registry, Arc::new(ThreadRuntime), limits);
    let items = calls.pick_list_items("a.branches", Some("main".into()));
    let items = wait(items.unwrap()).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].command.command, "a.branches.choose");
    let error = calls.pick_list_items("a.tags", None).err().unwrap();
    assert_eq!(error.code, "contribution.unknown", "{error}");
}

/// PL-9, questions 41 and 59 of 0050: a question whether to do something goes to the window with the texts of
/// its text and the arguments of its command; a confirmation that is not there is an error.
#[test]
fn pl9_a_confirmation_goes_to_the_window_with_its_texts_and_arguments() {
    let registry = registry();
    let confirmation = crate::testing::confirmation("a.drop", "a.create-branch");
    registry.contribute("a", confirmation).unwrap();
    let (service, requests) = pick_lists(registry);
    let texts = vec![MessageArgument {
        name: "stash".into(),
        value: "stash@{1}".into(),
    }];
    let arguments = vec![Argument::new("text", "abc")];
    service.confirm("a.drop".into(), texts, arguments).unwrap();
    assert_eq!(
        described(&requests),
        ["confirm a.drop stash=stash@{1} -> a.create-branch text=abc"]
    );
    let error = service
        .confirm("a.keep".into(), Vec::new(), Vec::new())
        .unwrap_err();
    assert_eq!(error.code, "contribution.unknown", "{error}");
    assert!(described(&requests).is_empty(), "nothing is shown");
}

/// PL-16, AR-4, docs/decisions/0216: a third-party plugin that asks in a loop keeps no queue, its question keeps no
/// megabytes, and a prompt that begins with a file is refused.
#[test]
fn s7_pl16_a_question_of_a_plugin_is_short_and_there_is_no_queue() {
    use crate::testing::confirmation;
    let registry = Registry::new();
    let ask = Plugin {
        handlers: handlers(|_| ready(Ok(()))),
        ..plugin(
            "acme.ask",
            vec![
                text_command("acme.ask.go", &[]).into(),
                text_command("acme.ask.got", &[("text", true)]).into(),
                text_prompt("acme.ask.prompt", "acme.ask.got").into(),
                confirmation("acme.ask.sure", "acme.ask.go").into(),
            ],
        )
    };
    registry.register(ask, TrustLevel::ThirdParty).unwrap();
    let (service, requests) = pick_lists(registry);
    for i in 0..1000 {
        service
            .ask_text("acme.ask.prompt".into(), i.to_string(), None, Vec::new())
            .unwrap();
    }
    let pending = described(&requests);
    assert_eq!(pending.len(), MOST_PENDING);
    assert!(pending.last().unwrap().contains("999"), "{pending:?}");
    let oldest = (1000 - MOST_PENDING).to_string();
    assert!(
        pending[0].contains(&oldest),
        "the last ones are kept: {pending:?}"
    );

    let file = "x".repeat(MOST_TO_BEGIN_WITH + 1);
    let refused = service.ask_text("acme.ask.prompt".into(), file, None, Vec::new());
    assert_eq!(refused.unwrap_err().code, "call.too-big");
    assert!(requests.take().is_empty());

    let long = MessageArgument {
        name: "what".into(),
        value: "x".repeat(4 << 20),
    };
    service
        .confirm("acme.ask.sure".into(), vec![long; 100], Vec::new())
        .unwrap();
    let asked = requests.take();
    let [PickRequest::Confirm { texts, .. }] = &asked[..] else {
        panic!("one question");
    };
    assert_eq!(texts.len(), crate::shown::SHOWN_ARGUMENTS);
    let all: usize = texts.iter().map(|text| text.value.len()).sum();
    assert!(all < 200_000, "{all} bytes of a question are kept");
}

//! A recording of the calls of a plugin that runs when the application quits (AG-9, REL-1; review A of stage 5,
//! finding О4; docs/decisions/0101): it ends and is kept, a whole recording with every call made before the quit, and
//! quitting waits for its file at most as long as for the work that changes the files. The way out is the one of the
//! tests of quitting of stages 3 and 4: Quit of the person, then what GPUI does when the platform quits — the
//! observers of `on_app_quit` (`cx.shutdown()`), after which the process ends.

use std::time::{Duration, Instant};

use gpui_kit::TestAppContext;
use serde_json::Value;
use webcyclone_core::api::commands::Argument;
use webcyclone_plugin_host::recording;

use crate::recording::{notifications, recording_of, settle_until, start};

/// AG-9, REL-1 (review A, О4): the person quits while a plugin is recorded; when the observers of quitting have run —
/// the process ends right after them — the recording is in the folder of the plugin, readable, with `activate` and
/// the three commands, and quitting did not wait past its limit.
#[gpui_kit::test]
fn ag9_rel1_a_recording_that_runs_when_the_application_quits_is_kept(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    running.execute(
        "plugins.record",
        vec![Argument::new("plugin", "acme.counter")],
    );
    settle_until(&running, "recorded", |running| {
        recording_of(running).is_some()
    });
    let name = recording_of(&running).unwrap();
    for count in 1..=3 {
        running.execute("acme.counter.go", Vec::new());
        let said = format!("Counted {count}");
        settle_until(&running, "counted", |running| {
            notifications(running).contains(&said)
        });
    }
    let folder = profile.plugins().join("acme.counter");
    assert!(recording::list(&folder).is_empty(), "kept before the quit");
    running.execute(webcyclone_app::QUIT, Vec::<Argument>::new());
    running.settle();
    assert_eq!(running.quits.get(), 1, "quit at once: no document asks");
    let began = Instant::now();
    running.cx.borrow_mut().update(|cx| cx.shutdown());
    let took = began.elapsed();
    let kept = recording::list(&folder);
    assert_eq!(
        kept.iter()
            .map(|kept| kept.name.as_str())
            .collect::<Vec<_>>(),
        [name.as_str()],
        "the recording of a plugin that ran when the application quit is kept by the time the process ends"
    );
    assert_eq!(kept[0].calls, 4, "{kept:?}");
    let file = recording::recording_file(&folder, &name);
    let recorded: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let calls: Vec<&str> = recorded["calls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|call| call["call"].as_str().unwrap())
        .collect();
    assert_eq!(
        calls,
        [
            "activate",
            "command-handler.run",
            "command-handler.run",
            "command-handler.run"
        ]
    );
    // Only the file of the recording: no hidden file of a write is left.
    let left: Vec<String> = std::fs::read_dir(recording::recordings_folder(&folder))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, [format!("{name}.json")]);
    assert!(
        took < Duration::from_secs(30),
        "quitting waited {took:?}: past the limit of `finishing`"
    );
}

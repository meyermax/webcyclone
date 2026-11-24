//! AR-4: no frame and no key waits for a plugin.

use gpui_kit::{TestAppContext, test::TestWindowExt as _};
use webcyclone_editor::EDITOR_TAB_ID;

use crate::{
    harness,
    sample::{Answer, LIST, Sample, TEXT, TOP, TREE, list, text, tree},
};

#[gpui_kit::test]
fn ar4_a_plugin_that_never_answers_does_not_stop_frames_and_keys(cx: &mut TestAppContext) {
    let prepare = |sample: &Sample| {
        sample.set(TREE, TOP, Answer::content(&["a/", "b/", "c"]));
        for (window, parent) in [(TREE, "a/"), (TREE, "b/"), (LIST, TOP), (TEXT, TOP)] {
            sample.set(window, parent, Answer::Hang);
        }
        *sample.events.lock().unwrap() = Some(Answer::Hang);
    };
    let contributions = vec![tree().into(), list().into(), text().into()];
    let shell = harness::open_project("hangs", contributions, prepare, cx);
    std::fs::write(shell.project.join("a.ts"), "let a;").unwrap();
    let clock = cx.executor().now();

    shell.focus(TREE, cx);
    shell.press(&["down", "right", "down", "right", "down", "enter"], cx);
    assert_eq!(
        shell.rows(TREE, cx),
        ["-a", "Loading…", "-b", "Loading…", "c*"]
    );
    assert_eq!(shell.rows(LIST, cx), ["Loading…"]);
    assert_eq!(shell.rows(TEXT, cx), ["Loading…"]);
    shell.toggle(TEXT, cx);
    shell.toggle(TEXT, cx);
    assert!(shell.panel(TEXT, cx).is_none());
    shell.run("editor.open-file", "path", "a.ts", cx).unwrap();
    assert!(shell.update(cx, |window, _| window.find(EDITOR_TAB_ID).visible()));

    assert_eq!(
        cx.executor().now(),
        clock,
        "not even a millisecond of waiting"
    );
    let stats = shell.registry.stats("sample").unwrap();
    assert_eq!(stats.calls, 1, "only the top level was answered");
}

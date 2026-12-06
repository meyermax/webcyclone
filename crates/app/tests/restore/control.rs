//! REL-3, AG-2: a method of the control API that reads a project of the last run that waits for the person to look at
//! it puts the project together as its window does when it comes to the front, without bringing it there — no window
//! is activated, none is opened, nothing is asked (step 4 of stage 5, docs/decisions/0096).

use serde_json::json;

use crate::support::{Project, User};

// Shared with the tests of the application, which use all of it.
#[allow(dead_code)]
#[path = "../control_calls/mod.rs"]
mod control_calls;

use control_calls::Api;

/// REL-3, AG-2: A and B were open, B in front; in the next run A waits. Reading A through the control API puts it
/// together with its tabs, B stays in front, no window comes or goes and nothing is asked; the texts of A are read.
#[gpui_kit::test]
fn rel3_ag2_reading_a_waiting_project_puts_it_together_without_bringing_it_to_the_front(
    cx: &mut gpui_kit::TestAppContext,
) {
    let user = User::new();
    let a = Project::new(&[
        ("src/one.ts", "let one = 1;\n"),
        ("src/two.ts", "let two = 2;\n"),
    ]);
    let b = Project::new(&[("b.ts", "let b = 1;\n")]);
    let first = user.launch(Some(&a.root), cx);
    let in_b = first.open_project(&user, &b.root);
    let in_a = first.app(&a.root);
    first.open(&in_a, "src/one.ts", 0, 4);
    first.open(&in_a, "src/two.ts", 0, 1);
    first.open(&in_b, "b.ts", 0, 0);
    first.show(&b.root);
    first.quit(&in_b);
    drop((in_a, in_b));

    let second = user.launch(None, cx);
    assert_eq!(second.built(), [false, true], "A waits");
    assert_eq!(second.active(), Some(b.root.clone()));
    let api = Api::start(&second.cx, user.config(), || second.settle(), |_| {});
    let info = api.call("app.info", json!({})).unwrap();
    let a_root = a.root.display().to_string();
    assert_eq!(
        info["projects"],
        json!([a_root, b.root.display().to_string()]),
        "the waiting one is listed: {info}"
    );
    let windows = second.cx.read(|cx| cx.windows().len());
    // The first look puts it together; its tabs open again in the background, so it says to call again.
    let opening = api
        .call("documents.list", json!({"project": a_root}))
        .unwrap_err();
    assert_eq!(opening.code, "project.opening", "{opening:?}");
    assert_eq!(opening.fix, "call again in a moment");
    assert_eq!(second.built(), [true, true], "put together");
    let listed = api
        .faces("documents.list", json!({"project": a_root}))
        .expect("the project that waited is read");
    let paths: Vec<&str> = listed["documents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|document| document["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["src/one.ts", "src/two.ts"], "its tabs: {listed}");
    assert_eq!(second.active(), Some(b.root.clone()), "B stays in front");
    assert_eq!(second.cx.read(|cx| cx.windows().len()), windows);
    for root in [&a.root, &b.root] {
        assert!(!second.asks(second.window_of(root)), "nothing is asked");
    }
    assert!(!second.cx.has_pending_prompt());
    let read = api
        .call(
            "documents.text",
            json!({"project": a_root, "path": "src/one.ts"}),
        )
        .unwrap();
    assert_eq!(read["text"], json!("let one = 1;\n"));
    let plugins = api
        .call("plugins.list", json!({"project": a_root}))
        .unwrap();
    assert!(!plugins["plugins"].as_array().unwrap().is_empty());
}

//! REL-3, AG-2: a method of the control API that reads a project of the last run that waits for the person to look at
//! it puts the project together as its window does when it comes to the front, without bringing it there — no window
//! is activated, none is opened, nothing is asked (step 4 of stage 5, docs/decisions/0096).

use serde_json::json;

use crate::support::{Project, User};

// Shared with the tests of the application, which use all of it.
#[allow(dead_code)]
#[path = "../control_calls/mod.rs"]
pub(crate) mod control_calls;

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

/// REL-3, PL-3, AG-6 (review B of stage 5, A1(в), docs/decisions/0104): a project of the last run that waits behind
/// the window in front, put together by a call of an agent, gets no frame while the screen does not show its window;
/// its plugins run a second after, and the command of a global plugin the agent runs there runs.
#[gpui_kit::test]
fn rel3_pl3_a_waiting_project_put_together_out_of_sight_lets_its_plugins_run(
    cx: &mut gpui_kit::TestAppContext,
) {
    let user = User::new();
    let a = Project::new(&[("a.ts", "let a = 1;\n")]);
    let b = Project::new(&[("b.ts", "let b = 1;\n")]);
    let plugin = webcyclone_core::Paths::new(user.config())
        .plugins()
        .join("acme.behind");
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    std::fs::create_dir_all(plugin.join("strings")).unwrap();
    std::fs::write(
        plugin.join("plugin.toml"),
        "id = \"acme.behind\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\n\n[[command]]\nid = \"acme.behind.go\"\ntitle-key = \"go\"\n",
    )
    .unwrap();
    std::fs::write(
        plugin.join("strings/en.toml"),
        "name = \"Behind\"\ngo = \"Go\"\n",
    )
    .unwrap();
    std::fs::write(
        plugin.join("src/main.ts"),
        "import type { Plugin } from \"webcyclone:plugin\";\n\
         export default { commandHandler: { run(): void { console.log(\"ran behind\"); } } } satisfies Plugin;\n",
    )
    .unwrap();
    let first = user.launch(Some(&a.root), cx);
    let in_b = first.open_project(&user, &b.root);
    first.show(&b.root);
    first.quit(&in_b);
    drop(in_b);

    let second = user.launch(None, cx);
    assert_eq!(second.built(), [false, true], "A waits");
    // Its window is behind the one in front: the screen does not show it.
    second.cx.simulate_window_visibility_change(
        second.window_of(&a.root),
        gpui_kit::WindowVisibility::Hidden,
    );
    let api = Api::start(&second.cx, user.config(), || second.settle(), |_| {}).with_threads();
    let a_root = a.root.display().to_string();
    let _ = api.call("documents.list", json!({"project": a_root}));
    assert_eq!(second.built(), [true, true], "put together");
    let state = || {
        let listed = api
            .call("plugins.list", json!({"project": a_root}))
            .unwrap();
        let plugins = listed["plugins"].as_array().unwrap().iter();
        let found = plugins
            .into_iter()
            .find(|plugin| plugin["id"] == "acme.behind");
        found
            .map(|plugin| plugin["state"].clone())
            .unwrap_or_default()
    };
    assert_eq!(state(), json!("waits-for-window"), "no frame came");
    second.wait(2);
    assert_eq!(
        state(),
        json!("sleeping"),
        "out of sight without a frame: its plugins may run"
    );
    // The engine of plugins is compiled anew here: under load longer than the loading may take, and the call is told
    // `plugin.loading`, "run it again" — as an agent does.
    let mut ran = api.call(
        "commands.execute",
        json!({"project": a_root, "command": "acme.behind.go"}),
    );
    for _ in 0..12 {
        if !matches!(&ran, Err(error) if error.code == "plugin.loading") {
            break;
        }
        ran = api.call(
            "commands.execute",
            json!({"project": a_root, "command": "acme.behind.go"}),
        );
    }
    ran.expect("its code runs");
    let log = api
        .call(
            "plugins.log",
            json!({"project": a_root, "plugin": "acme.behind"}),
        )
        .unwrap();
    assert_eq!(log["lines"][0]["text"], json!("ran behind"), "{log}");
}

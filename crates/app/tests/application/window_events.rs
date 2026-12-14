//! `tool-windows.event` (review B of stage 6, findings 1 and 12; AG-2, AG-5, AG-1, AG-11, AG-14): what a person does
//! with an element of a tool window of a third-party plugin — Enter, a selection, a node opened, a check box —, told to
//! the plugin by an agent through the socket, `webcyclone ctl` and the bridge of MCP. The handler runs as the call of
//! the agent: a service that would open a file for the person is refused, and the answer says what the handler
//! answered; a recording holds the call and replays it. What does not fit is refused alike by each face.

use std::rc::Rc;

use gpui_kit::TestAppContext;
use serde_json::{Value, json};

use crate::{
    faces::Faces,
    support::{Profile, Running},
    visible::{cache, settle_until, write},
};

const PLUGIN: &str = "acme.acts";
const LIST: &str = "acme.acts.list";
const TREE: &str = "acme.acts.tree";
const TEXT: &str = "acme.acts.text";

const MANIFEST: &str = r#"id = "acme.acts"
name-key = "name"
version = "1.0.0"
api-version = "0.4.0"
implementation = "ts"

[permissions]
commands = ["editor.cut"]

[[command]]
id = "acme.acts.toggle-list"
title-key = "go"

[[command]]
id = "acme.acts.toggle-tree"
title-key = "go"

[[command]]
id = "acme.acts.toggle-text"
title-key = "go"

[[tool-window]]
id = "acme.acts.list"
title-key = "go"
location = "right"
toggle-command = "acme.acts.toggle-list"
content = "list"
open-at-start = false

[[tool-window]]
id = "acme.acts.tree"
title-key = "go"
location = "left"
toggle-command = "acme.acts.toggle-tree"
content = "tree"
open-at-start = false

[[tool-window]]
id = "acme.acts.text"
title-key = "go"
location = "bottom"
toggle-command = "acme.acts.toggle-text"
content = "text"
open-at-start = false
"#;

const STRINGS: &str = "name = \"Acts\"\ngo = \"Go\"\n";

/// The plugin writes each event into its console; Enter on `b` asks to open a file for the person.
const MAIN: &str = r#"import { commands, toolWindows, type ListItem, type Plugin, type TreeNode } from "webcyclone:plugin";
export default {
  commandHandler: {
    run(command) {
      toolWindows.toggle("acme.acts." + command.slice("acme.acts.toggle-".length));
    },
  },
  toolWindowHandler: {
    listItems(): ListItem[] {
      return [
        { id: "a", label: { tag: "data", val: "A" }, matches: [] },
        { id: "b", label: { tag: "data", val: "B" }, matches: [], check: false },
      ];
    },
    treeChildren(window, parent): TreeNode[] {
      if (parent !== undefined) {
        return [];
      }
      return [{ id: "root", label: { tag: "data", val: "Root" }, matches: [], expandable: true, expanded: false, busy: false }];
    },
    text(): string {
      return "text\n";
    },
    event(window, event) {
      console.log(`event ${window} ${event.tag} ${JSON.stringify(event.val)}`);
      if (event.tag === "activated" && event.val === "b") {
        commands.execute("editor.open-file", [{ name: "path", value: { tag: "text", val: "a.txt" } }]);
      }
      if (event.tag === "activated" && event.val === "cut") {
        commands.execute("editor.cut", []);
      }
    },
  },
} satisfies Plugin;
"#;

/// The application with `acme.acts`, its list open as the person opened it, and the faces of the API.
fn start(cx: &TestAppContext) -> (Rc<Profile>, Running) {
    let profile = Profile::new();
    write(&profile, PLUGIN, MANIFEST, STRINGS, MAIN);
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    // The person allowed what it asks for: a command of the editor.
    startup.plugins.decision = Some(std::sync::Arc::new(
        webcyclone_plugin_host::lifecycle::GrantAsked,
    ));
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
    settle_until(&running, "registered", || {
        running.app.registry.plugin(PLUGIN).is_some()
    });
    running.execute("acme.acts.toggle-list", Vec::new());
    settle_until(&running, "the list open", || is_open(&running, LIST));
    (profile, running)
}

fn is_open(running: &Running, window: &str) -> bool {
    let cx = running.cx.borrow();
    cx.read(|cx| {
        running
            .app
            .main_window
            .read(cx)
            .is_tool_window_open(window, cx)
            == Some(true)
    })
}

/// The lines of the console of the plugin that say an event.
fn events(faces: &Faces) -> Vec<String> {
    let log = faces
        .api
        .call("plugins.log", json!({"plugin": PLUGIN}))
        .unwrap();
    log["lines"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|line| line["text"].as_str().or_else(|| line.as_str()))
        .filter(|text| text.contains("event "))
        .map(str::to_owned)
        .collect()
}

/// AG-2, AG-5, AG-1: an event of an element is told to the plugin by each face, as the window tells it — Enter, a
/// selection, a check box —, and the answer says what the handler answered: a service that would open a file for the
/// person is refused in the call of the agent (`dialogs.not-asked`), and a command closed to the agent that the handler
/// starts is refused by its rule (`control.clipboard`) — no `commands.execute` of the agent set it before here —; the
/// event was told all the same.
#[gpui_kit::test]
fn ag2_ag5_ag1_what_a_person_does_in_a_window_is_told_to_the_plugin_as_the_agents_call(
    cx: &mut TestAppContext,
) {
    let (profile, running) = start(cx);
    let faces = Faces::start(&profile, &running);
    let activated = json!({"window": LIST, "event": "activated", "element": "a"});
    faces.acts("tool-windows.event", activated, |face, answer| {
        assert_eq!(answer["plugin"], PLUGIN, "{face:?}: {answer}");
        assert_eq!(answer["event"], "activated", "{face:?}: {answer}");
        assert_eq!(answer["element"], "a", "{face:?}: {answer}");
        assert!(answer.get("plugin_error").is_none(), "{face:?}: {answer}");
    });
    let told = |line: &str| {
        let said = events(&faces);
        said.iter().filter(|text| text.contains(line)).count()
    };
    settle_until(&running, "told three times", || {
        told("event acme.acts.list activated \"a\"") == 3
    });
    for (params, line) in [
        (
            json!({"window": LIST, "event": "selected", "element": "a"}),
            "event acme.acts.list selected \"a\"",
        ),
        (
            json!({"window": LIST, "event": "checked", "element": "b", "checked": true}),
            "event acme.acts.list checked {\"element\":\"b\",\"checked\":true}",
        ),
    ] {
        let answer = faces
            .api
            .call("tool-windows.event", params.clone())
            .unwrap();
        assert!(answer.get("plugin_error").is_none(), "{params}: {answer}");
        settle_until(&running, line, || told(line) == 1);
    }
    // Enter on `b`: the handler asks to open a file, which only a person waiting for it gets.
    let answer = faces
        .api
        .call(
            "tool-windows.event",
            json!({"window": LIST, "event": "activated", "element": "b"}),
        )
        .unwrap();
    assert_eq!(
        answer["plugin_error"]["code"], "dialogs.not-asked",
        "{answer}"
    );
    // What the handler starts is asked by the rule of the agent: the clipboard is closed to it.
    let answer = faces
        .api
        .call(
            "tool-windows.event",
            json!({"window": LIST, "event": "activated", "element": "cut"}),
        )
        .unwrap();
    assert_eq!(
        answer["plugin_error"]["code"], "control.clipboard",
        "{answer}"
    );
    // Told by the agent, not by a person: the plugin may not ask the person anything for it afterwards (a person who
    // acts in its window lets it, for 5 s).
    assert!(
        !running
            .app
            .registry
            .asked_by_person(PLUGIN, std::time::Duration::from_secs(60)),
        "an event of the agent is no act of a person"
    );
    // Nothing of the window changed: no selection of the person.
    let content = faces
        .api
        .call("tool-windows.content", json!({"window": LIST}))
        .unwrap();
    assert!(content.get("selected").is_none(), "{content}");
}

/// AG-11, AG-14: a recording holds the event an agent tells the window — the handler `tool-window-handler.event`
/// that otherwise only a person reaches — and replays it without a difference.
#[gpui_kit::test]
fn ag11_ag14_a_recording_holds_the_event_of_a_window_an_agent_tells(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    let faces = Faces::start(&profile, &running);
    faces
        .api
        .call(
            "recording.start",
            json!({"plugin": PLUGIN, "name": "window"}),
        )
        .unwrap();
    for element in ["a", "b"] {
        faces
            .api
            .call(
                "tool-windows.event",
                json!({"window": LIST, "event": "activated", "element": element}),
            )
            .unwrap();
    }
    let stopped = faces
        .api
        .call("recording.stop", json!({"plugin": PLUGIN}))
        .unwrap();
    let file = profile
        .plugins()
        .join(PLUGIN)
        .join("recordings/window.json");
    let text = std::fs::read_to_string(&file).unwrap();
    let recorded: Value = serde_json::from_str(&text).unwrap();
    let events = recorded["calls"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|call| call["call"] == "tool-window-handler.event")
        .count();
    assert_eq!(events, 2, "{stopped} {text}");
    let tested = faces
        .api
        .call("plugins.test", json!({"plugin": PLUGIN}))
        .unwrap();
    assert_eq!(tested["passed"], true, "{tested}");
}

/// AG-6, AG-1: what does not fit is refused alike by each face, with what to do: an unknown window with the nearest,
/// a window that is not open with the command that shows it, a text, `expanded` of a list, `checked` without its value
/// and with another event.
#[gpui_kit::test]
fn ag6_ag1_an_event_that_does_not_fit_is_refused_by_each_face(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    let faces = Faces::start(&profile, &running);
    let refused = |params: Value| faces.refused("tool-windows.event", params);
    let unknown =
        refused(json!({"window": "acme.acts.lsit", "event": "activated", "element": "a"}));
    assert_eq!(unknown.code, "tool-windows.unknown", "{unknown:?}");
    assert!(unknown.fix.contains(LIST), "{unknown:?}");
    let hidden = refused(json!({"window": TREE, "event": "expanded", "element": "root"}));
    assert_eq!(hidden.code, "tool-windows.hidden", "{hidden:?}");
    assert!(hidden.fix.contains("acme.acts.toggle-tree"), "{hidden:?}");
    let text = refused(json!({"window": TEXT, "event": "activated", "element": "a"}));
    assert_eq!(text.code, "tool-windows.wrong-content", "{text:?}");
    let expanded = refused(json!({"window": LIST, "event": "expanded", "element": "a"}));
    assert_eq!(expanded.code, "tool-windows.wrong-content", "{expanded:?}");
    let without = refused(json!({"window": LIST, "event": "checked", "element": "b"}));
    assert_eq!(without.code, "control.invalid-params", "{without:?}");
    let with_other =
        refused(json!({"window": LIST, "event": "selected", "element": "b", "checked": true}));
    assert_eq!(with_other.code, "control.invalid-params", "{with_other:?}");
    // The tree, shown: a node opened is told.
    running.execute("acme.acts.toggle-tree", Vec::new());
    settle_until(&running, "the tree open", || is_open(&running, TREE));
    let answer = faces
        .api
        .call(
            "tool-windows.event",
            json!({"window": TREE, "event": "expanded", "element": "root"}),
        )
        .unwrap();
    assert_eq!(answer["event"], "expanded", "{answer}");
}

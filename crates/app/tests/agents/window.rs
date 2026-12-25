//! `window.elements`: the window as the person sees it, for an agent (RS-4, docs/decisions/0165). The reading of the
//! frame itself is tested in `webcyclone_ui::seen`; `window.picture` needs the program, which draws the pixels
//! (`tests/control/window.rs`).

use std::{
    cell::Cell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use webcyclone_plugin_host::lifecycle::GrantAsked;
use webcyclone_ui::{seen, testing};

use crate::agents::{
    faces::{Faces, start},
    support::{FILE, NOTES_FILE, Profile, THIRD_FILE},
};

const NOTHING: &str = "";

fn elements(answer: &Value) -> &Vec<Value> {
    answer["elements"].as_array().expect("elements")
}

fn with_id<'a>(answer: &'a Value, id: &str) -> Option<&'a Value> {
    elements(answer).iter().find(|element| element["id"] == id)
}

/// AG-1, AG-2, RS-4: the elements of the window by each face, and their refusal.
#[test]
fn rs4_ag1_ag2_the_window_is_read_by_each_face() {
    let (profile, running) = start(NOTHING, |_| {});
    running.open_file(FILE);
    let faces = Faces::start(&profile, &running);
    let bar = faces
        .faces("window.elements", json!({"under": "status-bar"}))
        .unwrap();
    assert_eq!(elements(&bar)[0]["id"], "status-bar", "{bar}");
    assert_eq!(elements(&bar)[0]["depth"], 0, "{bar}");
    let refused = faces.refused("window.elements", json!({"under": "status-baz"}));
    assert_eq!(refused.code, "window.unknown-element", "{refused:?}");
    assert!(refused.fix.contains("`status-bar`"), "{refused:?}");
}

/// AG-2, RS-4: the elements say what is in front and change with what the person sees; a page of them goes on from
/// where the one before ended. The files have no language: for a file of TypeScript the card of the missing server
/// springs in over the edge of the window, and its cross, the last to be on the screen, would come between two pages.
#[test]
fn rs4_ag2_the_elements_follow_the_window_and_go_by_pages() {
    let (profile, running) = start(NOTHING, |_| {});
    let faces = Faces::start(&profile, &running);
    let tab = |answer: &Value, name: &str| -> Option<Value> {
        let tab = elements(answer)
            .iter()
            .find(|element| element["role"] == "tab" && element["name"] == name);
        tab.cloned()
    };
    let read = || {
        faces
            .api
            .call("window.elements", json!({"count": 1000}))
            .unwrap()
    };
    assert_eq!(tab(&read(), NOTES_FILE), None, "no tab yet");
    running.open_file(NOTES_FILE);
    running.open_file(THIRD_FILE);
    let all = read();
    let selected = |name: &str| {
        let tab = tab(&all, name).unwrap_or_else(|| panic!("no tab {name} in {all}"));
        tab["states"]
            .as_array()
            .is_some_and(|states| states.contains(&json!("selected")))
    };
    assert!(selected(THIRD_FILE) && !selected(NOTES_FILE), "{all}");

    let total = all["total"].as_u64().unwrap();
    assert_eq!(elements(&all).len() as u64, total);
    assert_eq!(all["truncated"], 0);
    let page = faces
        .api
        .call("window.elements", json!({"first": 3, "count": 4}))
        .unwrap();
    assert_eq!(elements(&page)[..], elements(&all)[3..7]);
    assert_eq!(page["total"], total);
    assert_eq!(page["truncated"], total - 7);
    let after = faces
        .api
        .call("window.elements", json!({"first": total + 5}))
        .unwrap();
    assert_eq!(
        (elements(&after).len(), &after["truncated"]),
        (0, &json!(0))
    );
}

/// RS-4, SEC-1: the document is named and its text left to `documents.text`; what the person typed into a field is not
/// given.
#[test]
fn rs4_sec1_what_the_person_typed_is_not_among_the_elements() {
    let (profile, running) = start(NOTHING, |_| {});
    running.open_file(FILE);
    running.execute_by_person("ui.find-action", Vec::new());
    running.settle();
    assert!(running.is_palette_open(), "the palette is open");
    running.type_text("typed by the person");
    let faces = Faces::start(&profile, &running);
    let all = faces
        .api
        .call("window.elements", json!({"count": 1000}))
        .unwrap();
    assert!(!all.to_string().contains("typed by the person"), "{all}");
    let withheld = |element: &&Value| {
        element["states"]
            .as_array()
            .is_some_and(|states| states.contains(&json!("withheld")))
    };
    assert_eq!(elements(&all).iter().filter(withheld).count(), 1, "{all}");
    let text = running.text(FILE).unwrap();
    let line = text.lines().next().unwrap();
    assert!(!all.to_string().contains(line), "{line}: {all}");
    assert!(with_id(&all, "status-bar").is_some(), "{all}");
}

/// A plugin with a window, a search source and a question; `reads` is what it says in each: an expression of its code.
fn write_showing(profile: &Profile, id: &str, permissions: &str, location: &str, reads: &str) {
    let manifest = format!(
        r#"id = "{id}"
name-key = "name"
version = "1.0.0"
api-version = "0.4.0"
implementation = "ts"

{permissions}
[[command]]
id = "{id}.toggle"
title-key = "name"

[[command]]
id = "{id}.ask"
title-key = "name"

[[command]]
id = "{id}.answered"
title-key = "name"

[[tool-window]]
id = "{id}.list"
title-key = "name"
location = "{location}"
toggle-command = "{id}.toggle"
content = "list"
open-at-start = false

[[search-source]]
id = "{id}.find"
kind = "actions"

[[confirmation]]
id = "{id}.question"
title-key = "name"
text-key = "text"
confirm-key = "name"
command = "{id}.answered"
"#
    );
    let main = format!(
        r#"import {{ clipboard, dialogs, search, toolWindows, type Plugin }} from "webcyclone:plugin";
const said = async (): Promise<string> => {reads};
export default {{
  commandHandler: {{
    async run(command): Promise<void> {{
      if (command === "{id}.toggle") {{ toolWindows.toggle("{id}.list"); return; }}
      dialogs.confirm("{id}.question", [{{ name: "what", value: await said() }}], []);
    }},
  }},
  toolWindowHandler: {{
    async listItems() {{ return [{{ id: "a", label: {{ tag: "data", val: await said() }}, matches: [] }}]; }},
  }},
  searchHandler: {{
    async search(source, query) {{
      search.add(query.run, [{{ label: await said(), matches: [], rank: 0, target: {{ tag: "file", val: "a.ts" }} }}]);
    }},
  }},
}} satisfies Plugin;
"#
    );
    let strings = "name = \"Showing\"\ntext = \"It is %{what}\"\n";
    crate::agents::visible::write(profile, id, &manifest, strings, &main);
}

/// SEC-1, AG-5, RS-4: a plugin the person allowed to read the clipboard shows it to them — in its window, in Search
/// Everywhere, in a question —, and an agent does not read it from the screen: what it draws is withheld whole. What a
/// plugin that reads neither the clipboard nor the secrets shows is read.
#[test]
fn rs4_sec1_what_a_plugin_drew_of_the_clipboard_is_withheld() {
    const COPIED: &str = "copied-by-the-person";
    const SAID: &str = "said by the plugin";
    let profile = Profile::new();
    let clipboard = "[permissions]\nclipboard = [\"read\"]\n";
    let reads = "`it has ${await clipboard.readText()}`";
    write_showing(&profile, "acme.keeps", clipboard, "right", reads);
    write_showing(&profile, "acme.open", "", "left", &format!("\"{SAID}\""));
    let mut startup = profile.startup();
    startup.plugins.decision = Some(Arc::new(GrantAsked));
    let running = profile.start_with(startup);
    let faces = Faces::start(&profile, &running);
    for id in ["acme.keeps", "acme.open"] {
        running.until(id, |running| running.app.registry.plugin(id).is_some());
    }
    running.copy(COPIED);
    // By one face: the frame of the window with the focus is still moving.
    let read = |under: Value| faces.api.call("window.elements", under).unwrap();
    let withheld = |answer: &Value| {
        let states = |element: &Value| element["states"].to_string().contains("withheld");
        elements(answer).iter().any(states)
    };
    let shows = |what: &str, said: &str| {
        running.until(what, |running| {
            testing::tree_text(&running.rt.borrow()).contains(said)
        });
    };

    // Their windows, both open.
    for id in ["acme.keeps", "acme.open"] {
        let toggle = format!("{id}.toggle");
        running.execute_by_person(&toggle, Vec::new());
    }
    shows("the window with the clipboard", COPIED);
    shows("the other window", SAID);
    let window = |id: &str| json!({"under": webcyclone_ui::tool_windows::content_key(id)});
    let (kept, open) = (
        read(window("acme.keeps.list")),
        read(window("acme.open.list")),
    );
    assert!(
        withheld(&kept) && !kept.to_string().contains(COPIED),
        "{kept}"
    );
    assert!(
        kept.to_string().contains("Showing"),
        "the title is not the plugin's data: {kept}"
    );
    assert!(
        !withheld(&open) && open.to_string().contains(SAID),
        "{open}"
    );
    // Both are closed: what follows is not said by a window.
    for id in ["acme.keeps", "acme.open"] {
        running.execute_by_person(&format!("{id}.toggle"), Vec::new());
    }

    // What the person finds: nothing of WebCyclone has the letters, so the results are the plugins'.
    running.execute_by_person("ui.search-everywhere", Vec::new());
    running.type_text("qqq");
    shows("the result with the clipboard", COPIED);
    let found = read(json!({}));
    assert!(with_id(&found, "palette-rows").is_some(), "{found}");
    assert!(withheld(&read(json!({"under": "palette-rows"}))), "{found}");
    assert!(!found.to_string().contains(COPIED), "{found}");
    running.press("escape");

    // What they are asked.
    running.execute_by_person("acme.keeps.ask", Vec::new());
    shows("the question with the clipboard", COPIED);
    let asked = read(json!({}));
    assert!(!asked.to_string().contains(COPIED), "{asked}");
    running.press("escape");
    running.execute_by_person("acme.open.ask", Vec::new());
    shows("the other question", SAID);
    assert!(read(json!({})).to_string().contains(SAID));
}

/// AR-4, RS-4 (the number of S4 in the headless benchmark, `scripts/benchmark.sh`): the elements of a full window — the
/// tree of a big project, a long document, a palette with its rows — are read on the main thread between two frames.
/// Release limit: half a frame at 60 fps; a debug build only reports.
#[test]
fn ar4_rs4_reading_a_full_window_takes_a_part_of_a_frame() {
    let profile = Profile::new();
    for number in 0..300 {
        let file = profile.project().join(format!("file-{number}.ts"));
        std::fs::write(file, "export const line = 1;\n".repeat(2_000)).unwrap();
    }
    let running = profile.start_with(profile.startup());
    running.open_file("file-1.ts");
    running.execute_by_person("ui.find-action", Vec::new());
    running.until("the rows of the palette", |running| {
        testing::tree_text(&running.rt.borrow()).contains("palette-row-0")
    });
    // Rune reads in the frame after the request: the frame that reads, next to one that does not.
    let read = Rc::new(Cell::new(0));
    let frame = |reads: bool| {
        let mut rt = running.rt.borrow_mut();
        let count = read.clone();
        rt.update(move |_, tx| {
            if reads {
                seen::look(tx, move |seen| count.set(seen.elements.len()));
            }
        });
        let began = Instant::now();
        rt.frame(0.);
        began.elapsed()
    };
    let (mut with, mut without): (Vec<Duration>, Vec<Duration>) =
        (0..50).map(|_| (frame(true), frame(false))).unzip();
    assert!(read.get() > 80, "{} elements", read.get());
    with.sort();
    without.sort();
    let ms = |times: &[Duration], at: usize| times[at].as_secs_f64() * 1000.;
    println!(
        "s4: a frame that reads the {} elements of a full window {:.2} ms, p95 {:.2} ms; one that does not {:.2} ms",
        read.get(),
        ms(&with, 25),
        ms(&with, 47),
        ms(&without, 25),
    );
    if !cfg!(debug_assertions) {
        assert!(ms(&with, 25) < 8.3, "{with:?}");
    }
}

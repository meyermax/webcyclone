//! `window.elements`: the window as the person sees it, for an agent (RS-4, docs/decisions/0165). The reading of the
//! frame itself is tested in `webcyclone_ui::seen`; `window.picture` needs the program, which draws the pixels
//! (`tests/control/window.rs`).

use serde_json::{Value, json};

use crate::{
    faces::{Faces, start},
    support::{FILE, OTHER_FILE},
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
/// where the one before ended.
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
    assert_eq!(tab(&read(), FILE), None, "no tab yet");
    running.open_file(FILE);
    running.open_file(OTHER_FILE);
    let all = read();
    let selected = |name: &str| {
        let tab = tab(&all, name).unwrap_or_else(|| panic!("no tab {name} in {all}"));
        tab["states"]
            .as_array()
            .is_some_and(|states| states.contains(&json!("selected")))
    };
    assert!(selected(OTHER_FILE) && !selected(FILE), "{all}");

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

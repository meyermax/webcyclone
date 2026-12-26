//! What the status bar shows, as the person chooses it (U57, docs/decisions/0192).

use rune::Runtime;
use webcyclone_core::api::{
    notifications::Notifications as _, settings::Settings as _, values::Value,
};

use super::{command, key, opened, with_t};
use crate::{
    editor::{
        code_view::menu::{self, Line},
        kinds::lists::CHOOSE_INDENTATION,
        menu::view::MENU as TEXT_MENU,
    },
    shell::{
        history::{WINDOW, remove_key},
        last_message::{AGE_KEY, KEY, LEAST, ROOM_KEY},
        power,
        status_bar::{CARET_KEY, COLUMNS_KEY, ENCODING_KEY, INDENTATION_KEY, POWER_KEY, item_key},
        status_order::{GAP_KEY, SETTING as ORDER},
        status_widgets::{BAR, HIDDEN_SETTING, SHOWN_SETTING, TOGGLE, WIDGETS},
    },
    testing::{TestProject, click, element, open_file, rect, settle, wait_until},
    window::State,
};

fn started() -> (TestProject, Runtime<State>) {
    let project = with_t().file("a.ts", "one\n");
    let mut rt = opened(&project);
    open_file(&mut rt, "a.ts");
    settle(&mut rt, 2);
    (project, rt)
}

/// The items of the open list with their checks.
fn listed(rt: &Runtime<State>) -> Vec<(String, bool)> {
    let menu = menu::opened(&rt.state).expect("the list");
    let items = menu
        .items()
        .map(|item| (item.title.clone(), item.is_checked));
    items.collect()
}

/// Chooses the item with this title.
fn chooses(rt: &mut Runtime<State>, title: &str) {
    let at = listed(rt).iter().position(|(item, _)| item == title);
    click(rt, &menu::item_key(at.expect(title)));
    settle(rt, 2);
    assert!(menu::opened(&rt.state).is_none(), "it closes");
}

fn value(rt: &Runtime<State>, key: &str) -> Value {
    let project = rt.state.project.as_ref().unwrap();
    project.settings.get(key.into()).unwrap()
}

fn has(rt: &mut Runtime<State>, setting: &str, wanted: Value) {
    wait_until(rt, "the setting", |s| {
        let project = s.project.as_ref().unwrap();
        project.settings.get(setting.into()).as_ref() == Ok(&wanted)
    });
    // The items move to their new places.
    settle(rt, 40);
}

fn width(rt: &Runtime<State>, key: &str) -> f32 {
    rect(rt, key)[2]
}

#[test]
fn u57_ui90_the_right_button_chooses_what_the_bar_shows() {
    let (_project, mut rt) = started();
    let (x, y) = rt.find(CARET_KEY).unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt, 2);
    let all = listed(&rt);
    assert!(all.iter().all(|(_, is_checked)| *is_checked), "{all:?}");
    let titles: Vec<&str> = all.iter().map(|(title, _)| title.as_str()).collect();
    assert_eq!(
        titles[..9],
        [
            "Line and Column",
            "Line Separator",
            "File Encoding",
            "Indentation",
            "JSON Schema",
            "Read-Only Attribute",
            "Column Selection Mode",
            "Power Save Mode",
            "Last Message"
        ]
    );
    assert!(titles.iter().any(|title| title.ends_with(": server")));
    assert_eq!(titles.last(), Some(&"Status Bar"));
    let lines = &menu::opened(&rt.state).unwrap().lines;
    assert!(matches!(&lines[0], Line::Title(title) if title == "Status Bar Widgets"));
    assert!(width(&rt, ENCODING_KEY) > 20.);
    chooses(&mut rt, "File Encoding");
    has(
        &mut rt,
        HIDDEN_SETTING,
        Value::Texts(vec!["encoding".into()]),
    );
    assert_eq!(width(&rt, ENCODING_KEY), 0.);
    assert!(width(&rt, CARET_KEY) > 20., "the others stay");
    // An item of a plugin is named by its id; the one before stays hidden.
    command(&mut rt, WIDGETS);
    let server = listed(&rt).into_iter().map(|(title, _)| title);
    let server = server.into_iter().find(|title| title.ends_with(": server"));
    chooses(&mut rt, &server.unwrap());
    let both = vec!["encoding".into(), "t.server".into()];
    has(&mut rt, HIDDEN_SETTING, Value::Texts(both));
    assert_eq!(width(&rt, &item_key("t.server")), 0.);
    // It comes back.
    command(&mut rt, WIDGETS);
    assert!(listed(&rt).contains(&("File Encoding".to_owned(), false)));
    chooses(&mut rt, "File Encoding");
    has(
        &mut rt,
        HIDDEN_SETTING,
        Value::Texts(vec!["t.server".into()]),
    );
    assert!(width(&rt, ENCODING_KEY) > 20.);
}

/// The list takes the keys, and gives the focus back to the text.
#[test]
fn u57_ui90_the_list_is_done_with_the_keys() {
    let (_project, mut rt) = started();
    assert!(rt.state.editor.front().unwrap().edit.focused);
    command(&mut rt, WIDGETS);
    key(&mut rt, rune::Key::Escape);
    assert!(menu::opened(&rt.state).is_none());
    assert_eq!(value(&rt, HIDDEN_SETTING), Value::Texts(Vec::new()));
    assert!(rt.state.editor.front().unwrap().edit.focused);
    command(&mut rt, WIDGETS);
    key(&mut rt, rune::Key::Down);
    key(&mut rt, rune::Key::Enter);
    has(&mut rt, HIDDEN_SETTING, Value::Texts(vec!["caret".into()]));
    assert_eq!(width(&rt, CARET_KEY), 0.);
    assert!(rt.state.editor.front().unwrap().edit.focused);
}

#[test]
fn u57_ui90_the_bar_is_hidden_and_the_editors_take_its_room() {
    let (_project, mut rt) = started();
    let bottom = |rt: &Runtime<State>| {
        let [_, y, _, height] = rect(rt, crate::shell::frame::EDITORS_KEY);
        y + height
    };
    let before = bottom(&rt);
    command(&mut rt, TOGGLE);
    has(&mut rt, SHOWN_SETTING, Value::Boolean(false));
    assert_eq!(rect(&rt, BAR)[3], 0.);
    assert!(bottom(&rt) > before + 10., "{before} {}", bottom(&rt));
    assert_eq!(width(&rt, ENCODING_KEY), 0.);
    // A list that opens over an item is still seen, at the edge of the window.
    command(&mut rt, CHOOSE_INDENTATION);
    let [x, y, width, height] = rect(&rt, TEXT_MENU);
    assert!(width > 50. && height > 50. && y + height <= bottom(&rt) + 10.);
    assert!(x > rect(&rt, INDENTATION_KEY)[0] - width - 10., "{x}");
    key(&mut rt, rune::Key::Escape);
    command(&mut rt, WIDGETS);
    assert!(listed(&rt).contains(&("Status Bar".to_owned(), false)));
    chooses(&mut rt, "Status Bar");
    has(&mut rt, SHOWN_SETTING, Value::Boolean(true));
    assert!((bottom(&rt) - before).abs() < 0.6);
    assert!(rect(&rt, BAR)[3] > 10.);
}

/// UI-92: what the latest card said stays at the left of the bar, with its time; a press opens the window with all of them,
/// and what is taken out there is not in the bar either.
#[test]
fn u57_ui92_the_last_message_is_at_the_left_of_the_bar() {
    let (_project, mut rt) = started();
    assert!(rt.find(KEY).is_none(), "nothing was said");
    let services = rt.state.project.as_ref().unwrap().services.clone();
    let store = services.notifications;
    store.show("t.install".into(), Vec::new()).unwrap();
    wait_until(&mut rt, "the first message", |s| {
        s.shell.history.borrow().entries().len() == 1
    });
    store.show("t.info".into(), Vec::new()).unwrap();
    wait_until(&mut rt, "the last message", |s| {
        s.shell.history.borrow().entries().len() == 2
    });
    settle(&mut rt, 2);
    let said = element(&rt, KEY);
    let words = format!("{said:?}");
    assert!(
        words.contains("Pushed") && words.contains("Just now"),
        "{words}"
    );
    let [x, _, width, _] = rect(&rt, KEY);
    assert!(
        x + width < rect(&rt, CARET_KEY)[0],
        "left of the items at the right"
    );
    // Hidden as any widget: nothing is counted for it.
    let hides = |rt: &mut Runtime<State>, names: Vec<String>| {
        let settings = rt.state.project.as_ref().unwrap().settings.clone();
        let layer = webcyclone_core::SettingsLayer::User;
        let names = Value::Texts(names);
        settings
            .set(layer, HIDDEN_SETTING, names.clone())
            .unwrap()
            .detach();
        has(rt, HIDDEN_SETTING, names);
    };
    hides(&mut rt, vec!["message".into()]);
    assert_eq!(self::width(&rt, KEY), 0.);
    hides(&mut rt, Vec::new());
    assert!(self::width(&rt, KEY) > 20.);

    click(&mut rt, KEY);
    settle(&mut rt, 2);
    assert!(rt.state.shell.places.has_focus(WINDOW));
    let last = rt.state.shell.history.borrow().entries()[0].source.key();
    click(&mut rt, &remove_key(&last));
    settle(&mut rt, 2);
    let words = format!("{:?}", element(&rt, KEY));
    assert!(words.contains("packages"), "the one before: {words}");
}

/// UI-92: a long message leaves the items at the right their places.
#[test]
fn u57_ui92_a_long_message_is_cut_before_the_items_at_the_right() {
    let (_project, mut rt) = started();
    let before = rect(&rt, CARET_KEY);
    rt.update(|s, _| {
        let project = s.project.as_ref().unwrap();
        let error = super::error(&"a long story ".repeat(60));
        project.messages.command_failed(error);
    });
    wait_until(&mut rt, "the message", |s| {
        !s.shell.history.borrow().entries().is_empty()
    });
    settle(&mut rt, 40);
    assert_eq!(rect(&rt, CARET_KEY), before);
    let [x, _, width, _] = rect(&rt, KEY);
    assert!(x + width <= before[0] + 0.5, "{x} {width} {before:?}");
    let [age, _, age_width, _] = rect(&rt, AGE_KEY);
    assert!(
        age_width > 10. && age + age_width <= x + width,
        "its time is whole"
    );

    // In a window that leaves it no room it is not there, and in a wide one it is back.
    let (wide, high) = crate::window::SIZE;
    let leaves = |rt: &mut Runtime<State>, width: f32| {
        rt.set_viewport((width, high), 2.);
        settle(rt, 40);
    };
    let room = self::width(&rt, ROOM_KEY);
    leaves(&mut rt, wide - room + LEAST + 4.);
    let [x, _, width, _] = rect(&rt, KEY);
    let [age, _, age_width, _] = rect(&rt, AGE_KEY);
    assert!(age + age_width <= x + width, "whole in the least room");
    assert!(x + width <= rect(&rt, CARET_KEY)[0] + 0.5);
    leaves(&mut rt, wide - room + LEAST - 4.);
    assert!(rt.find(KEY).is_none(), "no room for it");
    leaves(&mut rt, wide);
    assert_eq!(self::width(&rt, ROOM_KEY), room);
    assert!(rt.find(KEY).is_some(), "it is back");
}

/// UI-90: an item that is dragged onto another one of its side takes its place, a line says where, and the order is kept; one
/// of the other side is not taken.
#[test]
fn u57_ui90_an_item_is_dragged_to_its_place() {
    let (_project, mut rt) = started();
    let left = |rt: &Runtime<State>, key: &str| rect(rt, key)[0];
    assert!(left(&rt, CARET_KEY) < left(&rt, ENCODING_KEY));
    assert!(left(&rt, ENCODING_KEY) < left(&rt, INDENTATION_KEY));
    let (from, to) = (
        rt.find(INDENTATION_KEY).unwrap(),
        rt.find(CARET_KEY).unwrap(),
    );
    rt.pointer_down(from.0, from.1);
    for step in 1..=4 {
        let part = step as f32 / 4.;
        rt.pointer_move(from.0 + (to.0 - from.0) * part, from.1);
        settle(&mut rt, 1);
    }
    let line = rect(&rt, GAP_KEY);
    assert!(
        (line[0] - left(&rt, CARET_KEY)).abs() < 3.,
        "before the caret: {line:?}"
    );
    rt.pointer_up(to.0, to.1);
    wait_until(&mut rt, "the order", |s| {
        let project = s.project.as_ref().unwrap();
        matches!(project.settings.get(ORDER.into()), Ok(Value::Texts(names)) if !names.is_empty())
    });
    settle(&mut rt, 40);
    assert!(rt.find(GAP_KEY).is_none());
    assert!(left(&rt, INDENTATION_KEY) < left(&rt, CARET_KEY));
    assert!(
        left(&rt, CARET_KEY) < left(&rt, ENCODING_KEY),
        "the others follow"
    );
    assert!(menu::opened(&rt.state).is_none(), "a drag is no press");
}

/// UI-85: the bar says that the tab selects rectangles, and a press ends it.
#[test]
fn u57_ui85_the_bar_says_that_rectangles_are_selected() {
    let (_project, mut rt) = started();
    assert!(rt.find(COLUMNS_KEY).is_none());
    command(&mut rt, crate::editor::carets::COLUMN_MODE);
    settle(&mut rt, 2);
    assert!(width(&rt, COLUMNS_KEY) > 20.);
    click(&mut rt, COLUMNS_KEY);
    wait_until(&mut rt, "it ends", |s| {
        !crate::editor::carets::is_in_columns(&s.editor)
    });
    settle(&mut rt, 2);
    assert!(rt.find(COLUMNS_KEY).is_none());
}

/// UI-85: the bar says that power is saved, and a press ends the mode; what works by itself waits meanwhile, and comes back
/// as the person has it.
#[test]
fn u57_ui85_power_save_mode() {
    let (_project, mut rt) = started();
    let may = |rt: &Runtime<State>| {
        let settings = &rt.state.project.as_ref().unwrap().settings;
        let settings_of = [
            crate::editor::spelling::SPELLING,
            crate::editor::code_view::vision::VISION,
        ];
        settings_of.map(|setting| power::may(settings, setting))
    };
    let before = may(&rt);
    assert!(rt.find(POWER_KEY).is_none());
    command(&mut rt, power::TOGGLE);
    has(&mut rt, power::SETTING, Value::Boolean(true));
    assert_eq!(may(&rt), [false, false]);
    assert!(width(&rt, POWER_KEY) > 20.);
    click(&mut rt, POWER_KEY);
    has(&mut rt, power::SETTING, Value::Boolean(false));
    assert_eq!(may(&rt), before);
    assert!(rt.find(POWER_KEY).is_none());
}

//! Every contribution of a third-party plugin in the window, on the plugin `acme.board` of the tests: the windows of all
//! kinds, their buttons and menus, the item of the status bar, the commands, the settings, the notifications, the search.

use std::time::Duration;

use webcyclone_core::api::{status_bar::StatusItem, values::Value};
use webcyclone_ui::{
    settings_window,
    shell::{self, cards, status_bar, stripes},
    testing,
    tool_windows::{
        action_key, input_key, menu_item_key, options_key, row_key, submit_key, table_row_key,
        whose_key,
    },
};

use super::kit::*;

const PEOPLE: &str = "acme.board.people";
const NOTES: &str = "acme.board.notes";
const NEW: &str = "acme.board.new";

const ALL: [&str; 5] = [
    "Shop",
    "Count the cart again",
    "Round the money",
    "People",
    "Remember the login",
];

/// PL-9, UI-142: a tree with its check boxes and its details, a list, a text, a table and a form of a plugin are drawn by
/// the core, and what the person does in them reaches the plugin: a task checked in the tree is finished in the table, a
/// form creates a task.
#[test]
fn s7_pl9_every_kind_of_window_is_drawn_and_hears_the_person() {
    let (_profile, running) = with_plugin(BOARD);
    press_button(&running, TASKS);
    until_rows(&running, TASKS, &ALL);
    press_button(&running, PEOPLE);
    until_rows(&running, PEOPLE, &["Ada", "Grace", "Edsger"]);
    press_button(&running, SIZES);
    let table = |running: &Running| running.drawn(SIZES, "row");
    running.until("the rows of the table", |running| table(running).len() == 3);
    assert_eq!(
        table(&running)[0],
        "To do, Count the cart again, 3",
        "an icon, a text and a number; the check box says itself"
    );

    // Space on the selected row of the tree checks its box.
    running.click(&row_key(TASKS, "cart"));
    press(&running, "space");
    running.until("the plugin heard", |running| {
        has_said(running, "Count the cart again is finished")
    });
    running.until("the table says so", |running| {
        table(running)[0].starts_with("Finished, Count the cart again")
    });

    // The form: a text that is required, a number, a check box, a choice.
    press_button(&running, NEW);
    running.until("the form", |running| running.shows(&submit_key(NEW)));
    let button = |running: &Running| {
        let rt = running.rt.borrow();
        testing::element(&rt, &submit_key(NEW)).disabled
    };
    assert!(button(&running), "nothing is typed yet");
    running.click(&input_key(NEW, "title"));
    running.type_text("Paint the wall");
    assert!(!button(&running));
    running.click(&submit_key(NEW));
    running.until("the task is on the board", |running| {
        rows(running, TASKS).contains(&"Paint the wall".to_owned())
    });

    // The text, in the place of the table.
    press_button(&running, NOTES);
    running.until("the text", |running| {
        let seen = format!("{:?}", running.seen().elements);
        seen.contains("[x] Count the cart again") && seen.contains("[ ] Paint the wall")
    });
    assert!(!is_open(&running, SIZES));
}

/// PL-9, REL-1: a window without rows says that there is nothing to show.
#[test]
fn s7_pl9_an_empty_window_says_so() {
    let (_profile, running) = with_plugin(BOARD);
    for window in [TASKS, PEOPLE] {
        press_button(&running, window);
    }
    until_rows(&running, TASKS, &ALL);
    running.execute_by_person("acme.board.clear", Vec::new());
    for window in [TASKS, PEOPLE] {
        running.until("it says so", |running| {
            words(running, window, "status").contains(&"Nothing to show".to_owned())
        });
    }
}

/// UI-19, AR-4: the button opens a window of a plugin at once, with the focus in it, while the code of the plugin is still
/// being loaded, and the rows come when it is; nobody is told that the command did not wait. Pressed again it closes the
/// window at once as well.
#[test]
fn s7_ui19_the_button_does_not_wait_for_the_code_of_the_plugin() {
    let profile = Profile::new();
    install(&profile.plugins(), BOARD);
    let running = start_with(&profile, |startup| {
        startup.plugins.limits.waking = Duration::from_millis(150);
    });
    registered(&running, &[BOARD]);
    running
        .app
        .plugins
        .delay_loading(Some(Duration::from_millis(1200)));
    press_button(&running, TASKS);
    assert!(is_open(&running, TASKS) && has_focus(&running, TASKS));
    assert_eq!(
        words(&running, TASKS, "status"),
        ["Task Board (acme.board)", "Loading…"]
    );
    press_button(&running, TASKS);
    assert!(!is_open(&running, TASKS), "closed without waiting too");
    press_button(&running, TASKS);
    // Longer than the calls wait for the code, several times over.
    wait(&running, Duration::from_millis(500));
    assert_eq!(words(&running, TASKS, "alert"), [""; 0], "it only loads");
    until_rows(&running, TASKS, &ALL);
    assert!(is_open(&running, TASKS) && has_focus(&running, TASKS));
    assert_eq!(running.messages(), [""; 0]);
}

/// UI-19: once the plugin runs, its own command toggles the window too: it is not toggled twice. The keys and Find Action
/// do what the button does.
#[test]
fn s7_ui19_a_press_toggles_the_window_once() {
    let (_profile, running) = with_plugin(BOARD);
    let calls = |running: &Running| status(running, BOARD).unwrap().account.calls;
    press_button(&running, TASKS);
    until_rows(&running, TASKS, &ALL);
    let toggle = |running: &Running, is_open_then: bool, press: &dyn Fn(&Running)| {
        let before = calls(running);
        press(running);
        assert_eq!(is_open(running, TASKS), is_open_then, "at once");
        // The command of the plugin has ended, and what it asked for is done.
        running.until("the command ended", |running| calls(running) > before);
        running.settle();
        assert_eq!(is_open(running, TASKS), is_open_then, "and it stays so");
    };
    toggle(&running, false, &|running| press_button(running, TASKS));
    toggle(&running, true, &|running| press(running, "ctrl-alt-b"));
    toggle(&running, false, &|running| press(running, "ctrl-alt-b"));
    toggle(&running, true, &|running| {
        run_from_find_action(running, "Tasks");
    });
    assert!(has_focus(&running, TASKS));
    // The presses are over: what the plugin asks for by itself is done again.
    running.execute("acme.board.toggle-tasks", Vec::new());
    running.until("the plugin closes its window", |running| {
        !is_open(running, TASKS)
    });
}

/// UI-142, SEC-1: a window of a plugin does not pass for one of the program: its title, the tooltip of its button, Find
/// Action, More Tool Windows and the item of the status bar say whose it is; the ones of the program say nothing of the
/// kind.
#[test]
fn s7_sec1_the_window_says_whose_a_thing_is() {
    let (_profile, running) = with_plugin(BOARD);
    press_button(&running, TASKS);
    until_rows(&running, TASKS, &ALL);
    let whose = Some("Task Board (acme.board)".to_owned());
    assert_eq!(name_of(&running, &whose_key(TASKS)), whose);
    assert!(!running.shows(&whose_key("project-tree.project")));
    let button = stripes::button_key(TASKS);
    assert!(has_tooltip(&running, &button, "Tasks — Task Board  ⌃⌥B"));
    // The plugin says more of its item once it has something to say.
    running.execute_by_person("acme.board.refresh", Vec::new());
    running.until("it said", |running| {
        status_items(running).contains(&"Board: 2 left".to_owned())
    });
    let item = status_bar::item_key("acme.board.left");
    let tooltip = "The tasks that are not finished — Task Board";
    assert!(has_tooltip(&running, &item, tooltip));

    running.execute_by_person(webcyclone_ui::plugin::FIND_ACTION, Vec::new());
    running.type_text("task");
    let row = |label: &str, detail: Option<&str>| (label.to_owned(), detail.map(str::to_owned));
    let expected = [
        row("Tasks", Some("Tool Window, Task Board")),
        row("Finish the Task", Some("Task Board")),
    ];
    running.until("the actions", |running| {
        let found = found(running);
        expected.iter().all(|row| found.contains(row))
    });
    let of_the_program = found(&running)
        .into_iter()
        .find(|(label, _)| label == "Close Task");
    assert_eq!(of_the_program, Some(row("Close Task", None)));
    press(&running, "escape");

    running.execute_by_person(webcyclone_ui::plugin::MORE_TOOL_WINDOWS, Vec::new());
    let windows = found(&running);
    assert!(
        windows.contains(&row("Sizes", Some("Task Board"))),
        "{windows:?}"
    );
    assert!(windows.contains(&row("Project", None)), "{windows:?}");
}

/// UI-142: the name of the plugin is in the title whole or not at all: in a narrow window there is only the name of the window,
/// and its tooltip says whose it is.
#[test]
fn s7_ui142_the_name_of_a_plugin_is_not_cut_in_a_narrow_title() {
    use webcyclone_core::api::tool_windows::Dock;
    let (_profile, running) = with_plugin(BOARD);
    press_button(&running, TASKS);
    until_rows(&running, TASKS, &ALL);
    let name = format!("tool-window-whose-name-{TASKS}");
    // How far the name is below the title, and how far it goes over the place it has.
    let place = |running: &Running| {
        let rt = running.rt.borrow();
        let [x, y, width, _] = testing::rect(&rt, &name);
        let [left, top, room, height] = testing::rect(&rt, &whose_key(TASKS));
        (y < top + height, x + width <= left + room + 0.5)
    };
    assert_eq!(place(&running), (true, true), "there is room for it");
    let size = |running: &Running, width: f32| {
        let mut rt = running.rt.borrow_mut();
        rt.update(|s, _| {
            let room = s.shell.room.get();
            s.shell.places.drag_to(Dock::Left, width, room);
        });
        drop(rt);
        wait(running, Duration::from_millis(300));
    };
    size(&running, 185.);
    assert!(!place(&running).0, "it is out of sight");
    let heading = format!("tool-window-name-{TASKS}");
    assert!(has_tooltip(
        &running,
        &heading,
        "Tasks — Task Board (acme.board)"
    ));
    size(&running, 300.);
    assert_eq!(place(&running), (true, true));
}

/// UI-142: a plugin called as its window says its id beside the name of the window, not the name twice.
#[test]
fn s7_sec1_a_window_named_as_its_plugin_has_the_id_beside_it() {
    let (_profile, running) = with_plugin("acme.todo");
    let button = stripes::button_key("acme.todo.list");
    assert!(has_tooltip(&running, &button, "TODO — acme.todo"));
}

/// UI-23, UI-142: the buttons of the title and the menus of a window: the one of the right button is about its row, the one
/// of "⋮" has a mark where a setting is on; the tooltip of "⋮" does not lie over the menu it opened.
#[test]
fn s7_ui23_the_buttons_and_the_menus_of_a_window() {
    let (_profile, running) = with_plugin(BOARD);
    press_button(&running, TASKS);
    until_rows(&running, TASKS, &ALL);
    // A button about the selected row does nothing without one.
    let finish = action_key(TASKS, "acme.board.finish");
    assert!(testing::element(&running.rt.borrow(), &finish).disabled);
    running.click(&row_key(TASKS, "login"));
    running.click(&finish);
    running.until("the task is finished", |running| {
        has_said(running, "Remember the login is finished")
    });

    let menu = |running: &Running| {
        let rt = running.rt.borrow();
        let lines = rt.state.tool_windows.menu(TASKS).unwrap_or_default();
        testing::shown_in_menu(&lines)
    };
    right_click(&running, &row_key(TASKS, "cart"));
    assert_eq!(menu(&running), ["Finish the Task", "—", "New Task"]);
    running.click(&menu_item_key(TASKS, "acme.board.finish"));
    running.until("the task of the row is finished", |running| {
        has_said(running, "Count the cart again is finished")
    });

    // The rows of a table have their menu as well.
    press_button(&running, SIZES);
    let row = table_row_key(SIZES, 1);
    running.until("the table", |running| running.shows(&row));
    right_click(&running, &row);
    let lines = running.rt.borrow().state.tool_windows.menu(SIZES);
    let titles = testing::shown_in_menu(&lines.unwrap_or_default());
    assert_eq!(titles, ["Finish the Task"]);
    let selected = running.drawn(SIZES, "row");
    assert!(selected[1].ends_with('*'), "{selected:?}");
    press(&running, "escape");

    let options = options_key(TASKS);
    assert!(has_tooltip(&running, &options, "Options"));
    running.click(&options);
    assert_eq!(menu(&running)[..2], ["Show Finished Tasks", "—"]);
    let help = |running: &Running| testing::element(&running.rt.borrow(), &options).help;
    assert_eq!(help(&running), None, "it would lie over the menu");
    let item = menu_item_key(TASKS, "acme.board.finished");
    let is_marked = |running: &Running| {
        testing::element_text(&running.rt.borrow(), &item).is_some_and(|it| it.contains("checked"))
    };
    assert!(is_marked(&running), "the setting is on");
    press(&running, "escape");
    assert_eq!(help(&running).as_deref(), Some("Options"));
}

/// PL-9: the item of the status bar has the text of the manifest before any code of the plugin runs, opens the window when
/// it is pressed, and then says what the plugin says.
#[test]
fn s7_pl9_the_item_of_the_status_bar() {
    let (_profile, running) = with_plugin(BOARD);
    let item = status_bar::item_key("acme.board.left");
    let says = |running: &Running| name_of(running, &item).unwrap_or_default();
    assert!(says(&running).contains("Board"), "{}", says(&running));
    assert!(has_tooltip(&running, &item, "Task Board (acme.board)"));
    running.click(&item);
    assert!(is_open(&running, TASKS));
    until_rows(&running, TASKS, &ALL);
    running.click(&action_key(TASKS, "acme.board.refresh"));
    running.until("how many are left", |running| {
        says(running).contains("Board: 2 left")
    });
    let entry = running.app.registry.find::<StatusItem>("acme.board.left");
    assert!(entry.is_some());
}

/// PL-9, UI-142: the settings of a plugin have a page with its name; a switch, a text, a number and a choice; what the
/// person sets there the plugin reads.
#[test]
fn s7_pl9_the_page_of_the_settings_of_a_plugin() {
    let (_profile, running) = with_plugin(BOARD);
    running.execute_by_person(webcyclone_ui::plugin::OPEN_SETTINGS, Vec::new());
    running.type_text("board");
    let page = settings_window::page_key("plugin-acme.board");
    running.until("the page", |running| running.shows(&page));
    assert_eq!(name_of(&running, &page).as_deref(), Some("Task Board"));
    running.click(&page);
    for key in ["show-finished", "owner", "days", "level"] {
        let key = settings_window::setting_key(&format!("acme.board.{key}"));
        assert!(running.shows(&key), "{key}");
    }
    assert_eq!(
        running.setting("acme.board.show-finished"),
        Value::Boolean(true)
    );
}

/// PL-9, SEC-1: the card of a notification of a plugin says whose it is, and its button runs the command of the plugin.
#[test]
fn s7_pl9_the_card_of_a_plugin() {
    let (_profile, running) = with_plugin(BOARD);
    running.execute_by_person("acme.board.finished", Vec::new());
    let id = "acme.board.late";
    running.until("the card", |running| {
        running.shows(&cards::notification_key(id))
    });
    assert_eq!(
        name_of(&running, &cards::from_key(id)).as_deref(),
        Some("Task Board (acme.board)")
    );
    assert!(!is_open(&running, TASKS));
    until_still(&running, &cards::action_key(id, 0));
    running.click(&cards::action_key(id, 0));
    until_rows(&running, TASKS, &ALL);
}

/// PL-10: the source of Search Everywhere of a plugin gives its results among the symbols; choosing one runs its command.
#[test]
fn s7_pl10_what_a_plugin_finds_is_in_search_everywhere() {
    let (_profile, running) = with_plugin(BOARD);
    running.execute_by_person(webcyclone_ui::plugin::GO_TO_SYMBOL, Vec::new());
    running.type_text("login");
    let expected = (
        "Remember the login".to_owned(),
        Some("Task Board".to_owned()),
    );
    running.until("the task is found", |running| {
        found(running).contains(&expected)
    });
    let index = found(&running).iter().position(|row| *row == expected);
    choose(&running, index.unwrap());
    until_rows(&running, TASKS, &ALL);
}

/// UI-2, UI-142: the places of the windows of a plugin are the person's: a window that was moved comes back there after the
/// plugin was turned off and on, shown as it was; without the plugin the places of the others stay whole, and so they do
/// when its folder is gone.
#[test]
fn s7_ui2_the_layout_keeps_the_windows_of_a_plugin_and_does_without_them() {
    use webcyclone_core::api::tool_windows::Dock;
    use webcyclone_ui::shell::Slot;
    let (profile, running) = with_plugin(BOARD);
    press_button(&running, TASKS);
    until_rows(&running, TASKS, &ALL);
    let right = Slot::second(Dock::Right);
    let mut rt = running.rt.borrow_mut();
    rt.update(|s, tx| shell::moving::move_window(s, TASKS, right, None, tx));
    drop(rt);
    running.settle();
    let of_others = |running: &Running| {
        let rt = running.rt.borrow();
        let places = &rt.state.shell.places;
        let slots = [
            Slot::first(Dock::Left),
            Slot::second(Dock::Left),
            Slot::first(Dock::Right),
            Slot::first(Dock::Bottom),
        ];
        let windows = slots.into_iter().flat_map(|slot| places.windows(slot));
        let ids = windows.map(|window| window.id.clone());
        let others = ids.filter(|id| !id.starts_with(BOARD));
        others.collect::<Vec<_>>()
    };
    let place = |running: &Running| running.rt.borrow().state.shell.places.slot_of(TASKS);
    let before = of_others(&running);
    assert_eq!(place(&running), Some(right));

    running
        .wait(running.app.plugins.set_enabled(BOARD, false))
        .unwrap();
    running.until("the windows went", |running| place(running).is_none());
    assert_eq!(of_others(&running), before);
    assert!(!running.shows(&stripes::button_key(TASKS)));
    running
        .wait(running.app.plugins.set_enabled(BOARD, true))
        .unwrap();
    running.until("the window is back", |running| place(running).is_some());
    assert_eq!(place(&running), Some(right));
    assert_eq!(of_others(&running), before);

    std::fs::remove_dir_all(profile.plugins().join(BOARD)).unwrap();
    let _ = running.wait(running.app.plugins.reload(BOARD));
    running.until("the plugin is gone", |running| place(running).is_none());
    running.settle();
    assert_eq!(of_others(&running), before);
    press_button(&running, "project-tree.project");
}

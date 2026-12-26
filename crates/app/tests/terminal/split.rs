//! More than one terminal in a tab (U5, UI-146, docs/decisions/0190).

use rune::PointerButton::{Primary, Secondary};
use webcyclone_builtin_terminal::{
    FIND, MOVE_DOWN, NEXT_PANE, PREVIOUS_PANE, SPLIT_DOWN, SPLIT_RIGHT, UNSPLIT,
    views::{FIND_FIELD, bell_key, divider_key, in_slot},
};
use webcyclone_view_api::MenuLine;

use super::{
    keeping::{answer, ask, close},
    *,
};

/// The lines of the terminal in a slot.
fn text_of(rt: &Runtime<Host>, slot: usize) -> String {
    screen_of(rt, &in_slot(SCREEN, slot))
}

fn terminals(rt: &Runtime<Host>) -> usize {
    (0..)
        .take_while(|&slot| rt.find(&in_slot(SCREEN, slot)).is_some())
        .count()
}

/// Whether the screen in a slot has the focus.
fn has_the_keys(rt: &Runtime<Host>, slot: usize) -> bool {
    let key = in_slot(SCREEN, slot);
    let mut elements = rt.elements().into_iter();
    elements.any(|element| element.focused && element.key.as_deref() == Some(&key))
}

fn split(rt: &mut Runtime<Host>, command: &str) {
    let (shown, running) = (terminals(rt), played().running().len());
    rt.state.execute(command, Vec::new());
    wait(rt, "another terminal", |rt| {
        terminals(rt) == shown + 1 && played().running().len() == running + 1
    });
    // Until the core sees what is drawn: the sizes.
    settle(rt);
}

fn settle(rt: &mut Runtime<Host>) {
    for _ in 0..12 {
        rt.frame(1. / 60.);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn columns_and_rows() -> Vec<(u16, u16)> {
    let shells = played().running().into_iter();
    let sizes = shells.map(|(_, size)| size.expect("a pseudoterminal"));
    sizes.map(|size| (size.columns, size.rows)).collect()
}

/// UI-146: a split has a shell of its own in the directory of the one it splits, half of the room, and the keys; the
/// keys go over the terminals of the tab round, and a press gives them too.
#[test]
fn u5_ui146_two_terminals_beside_each_other() {
    let project = project();
    let mut rt = open(&project);
    focus(&mut rt);
    played().set_directory(Some("/work/packages/app"));
    let whole = columns_and_rows()[0];
    split(&mut rt, SPLIT_RIGHT);
    assert_eq!(
        tabs(&rt),
        ["Local (2)*"],
        "one tab, named as the terminal in front"
    );
    let shells = played().running();
    assert_eq!(shells[1].0.directory.as_deref(), Some("/work/packages/app"));
    let sizes = columns_and_rows();
    for (columns, rows) in &sizes {
        assert_eq!(*rows, whole.1);
        assert!(
            (whole.0 / 2 - 4..=whole.0 / 2).contains(columns),
            "{sizes:?} of {whole:?}"
        );
    }
    let (left, right) = (rect(&rt, SCREEN), rect(&rt, &in_slot(SCREEN, 1)));
    assert!(left[0] + left[2] < right[0], "{left:?} {right:?}");

    assert!(has_the_keys(&rt, 1));
    type_text(&mut rt, "right");
    wait_for_typed(&mut rt, "right");
    if MACOS {
        press(&mut rt, "alt-tab");
        let kept = std::mem::take(&mut rt.state.keys_to_the_window);
        assert_eq!(kept.len(), 1, "a key of the window");
    }
    rt.state.execute(NEXT_PANE, Vec::new());
    wait(&mut rt, "round to the first", |rt| has_the_keys(rt, 0));
    assert_eq!(tabs(&rt), ["Local*"]);
    type_text(&mut rt, "left");
    wait(&mut rt, "the first shell has it", |rt| {
        text_of(rt, 0).contains("left")
    });
    assert_eq!(played().typed(), "right");
    assert!(!text_of(&rt, 1).contains("left"));
    rt.state.execute(PREVIOUS_PANE, Vec::new());
    wait(&mut rt, "round to the last", |rt| has_the_keys(rt, 1));
    click(&mut rt, SCREEN);
    assert!(has_the_keys(&rt, 0));
    assert_eq!(tabs(&rt), ["Local*"]);

    // The one without the keys goes on: the last shell writes.
    played().say("\r\nbehind\r\n");
    wait(&mut rt, "it is drawn", |rt| {
        text_of(rt, 1).contains("behind")
    });
}

/// UI-146: a terminal under another one, and one in a part of the tab; the one that is closed leaves its room, and the
/// keys go to the one that was after it.
#[test]
fn u5_ui146_a_closed_terminal_leaves_its_room() {
    let project = project();
    let mut rt = open(&project);
    focus(&mut rt);
    let whole = columns_and_rows()[0];
    split(&mut rt, SPLIT_DOWN);
    let sizes = columns_and_rows();
    assert!(
        sizes
            .iter()
            .all(|size| size.0 == whole.0 && size.1 <= whole.1 / 2),
        "{sizes:?} of {whole:?}"
    );
    split(&mut rt, SPLIT_RIGHT);
    let sizes = columns_and_rows();
    assert_eq!(sizes[0].0, whole.0);
    assert!(sizes[1].0 < whole.0 && sizes[2].0 < whole.0, "{sizes:?}");
    assert!(has_the_keys(&rt, 2));

    rt.state.execute(PREVIOUS_PANE, Vec::new());
    wait(&mut rt, "the second", |rt| has_the_keys(rt, 1));
    rt.state.execute(CLOSE_TAB, Vec::new());
    wait(&mut rt, "two are left", |rt| {
        terminals(rt) == 2 && played().running().len() == 2
    });
    settle(&mut rt);
    assert!(has_the_keys(&rt, 1), "the one after it");
    assert_eq!(tabs(&rt), ["Local (3)*"]);
    assert_eq!(
        columns_and_rows()[1].0,
        whole.0,
        "the room of the closed one"
    );
    rt.state.execute(CLOSE_TAB, Vec::new());
    wait(&mut rt, "one is left", |rt| terminals(rt) == 1);
    settle(&mut rt);
    assert!(has_the_keys(&rt, 0));
    assert_eq!(columns_and_rows(), [whole]);
    assert!(rt.state.moves.is_empty());
}

/// UI-146: the button of a tab closes all its terminals; the programs that run in them are named in one question.
#[test]
fn u5_ui146_a_tab_closes_with_its_terminals() {
    let project = project();
    let mut rt = open(&project);
    focus(&mut rt);
    split(&mut rt, SPLIT_RIGHT);
    rt.state.execute(NEW_TAB, Vec::new());
    wait(&mut rt, "two tabs", |rt| {
        tabs(rt) == ["Local (2)", "Local (3)*"] && terminals(rt) == 1
    });
    wait(&mut rt, "the focus is in the new one", |rt| {
        has_the_keys(rt, 0)
    });
    played().set_foreground(Some("vim"));
    click(&mut rt, &close_key(0));
    let question = status(&rt).unwrap();
    assert!(question.contains("vim, vim"), "{question}");
    assert_eq!(tabs(&rt), ["Local (2)*", "Local (3)"]);
    click(&mut rt, &close_key(0));
    wait(&mut rt, "the tab is closed", |rt| {
        tabs(rt) == ["Local (3)*"]
    });
    wait(&mut rt, "both ended", |_| played().running().len() == 1);
}

/// UI-146: every terminal in a tab of its own, and a tab beside the one before it.
#[test]
fn u5_ui146_tabs_become_parts_and_parts_tabs() {
    let project = project();
    let mut rt = open(&project);
    focus(&mut rt);
    let whole = columns_and_rows()[0];
    // There is nothing to put it beside.
    rt.state.execute(MOVE_DOWN, Vec::new());
    rt.state.execute(UNSPLIT, Vec::new());
    wait(&mut rt, "both are done", |rt| rt.state.commands == 2);
    split(&mut rt, SPLIT_RIGHT);
    rt.state.execute(UNSPLIT, Vec::new());
    wait(&mut rt, "two tabs", |rt| {
        tabs(rt) == ["Local", "Local (2)*"]
    });
    settle(&mut rt);
    assert_eq!(terminals(&rt), 1);
    assert_eq!(columns_and_rows(), [whole, whole]);
    assert!(has_the_keys(&rt, 0));

    rt.state.execute(MOVE_DOWN, Vec::new());
    wait(&mut rt, "one tab", |rt| tabs(rt) == ["Local (2)*"]);
    settle(&mut rt);
    assert_eq!(terminals(&rt), 2);
    assert!(has_the_keys(&rt, 1));
    let sizes = columns_and_rows();
    assert!(
        sizes
            .iter()
            .all(|size| size.0 == whole.0 && size.1 < whole.1),
        "{sizes:?}"
    );
}

/// UI-145, UI-146: the name of a tab goes to the terminal that has the keys when each gets a tab of its own.
#[test]
fn u5_ui145_the_name_stays_with_the_keys() {
    for (command, expected) in [
        (None, ["Local", "work*"]),
        (Some(PREVIOUS_PANE), ["work*", "Local (2)"]),
    ] {
        let project = project();
        let mut rt = open(&project);
        focus(&mut rt);
        split(&mut rt, SPLIT_RIGHT);
        ask(&mut rt);
        answer(&mut rt, "work");
        wait(&mut rt, "the name", |rt| tabs(rt) == ["work*"]);
        if let Some(command) = command {
            rt.state.execute(command, Vec::new());
            wait(&mut rt, "the keys of the first one", |rt| {
                has_the_keys(rt, 0)
            });
        }
        rt.state.execute(UNSPLIT, Vec::new());
        wait(&mut rt, "two tabs", |rt| tabs(rt) == expected);
        close(rt);
    }
}

/// UI-146: the divider goes with the pointer, and the programs get their new sizes.
#[test]
fn u5_ui146_the_divider_is_dragged() {
    let project = project();
    let mut rt = open(&project);
    let whole = columns_and_rows()[0].0;
    split(&mut rt, SPLIT_RIGHT);
    // The new program starts with the size of the whole tab and hears of its half then.
    wait(&mut rt, "the halves", |_| {
        columns_and_rows().iter().all(|size| size.0 < whole * 2 / 3)
    });
    let before = columns_and_rows();
    let [x, y, width, height] = rect(&rt, &divider_key(0));
    let (x, y) = (x + width / 2., y + height / 2.);
    let (cell, _) = cell_size(&rt);
    rt.button_down(x, y, Primary);
    rt.pointer_move(x + cell * 10., y);
    rt.button_up(x + cell * 10., y, Primary);
    settle(&mut rt);
    let after = columns_and_rows();
    let grown = i32::from(after[0].0) - i32::from(before[0].0);
    assert!((9..=11).contains(&grown), "{before:?} {after:?}");
    let shrunk = i32::from(before[1].0) - i32::from(after[1].0);
    assert!((9..=11).contains(&shrunk), "{before:?} {after:?}");
}

/// UI-146: the wheel scrolls the terminal under the pointer, and the keys stay; the search is about the one that has
/// the keys.
#[test]
fn u5_ui146_the_wheel_and_the_search_of_a_part() {
    let project = project();
    let mut rt = open(&project);
    focus(&mut rt);
    split(&mut rt, SPLIT_RIGHT);
    let lines: String = (1..=100).map(|line| format!("line {line}\r\n")).collect();
    played().say(&lines);
    wait(&mut rt, "the end", |rt| text_of(rt, 1).contains("line 100"));
    click(&mut rt, SCREEN);
    let [x, y, ..] = rect(&rt, &in_slot(SCREEN, 1));
    let (_, height) = cell_size(&rt);
    rt.wheel_event(WheelEvent::new(0., height * 30.).at(x + 40., y + 40.));
    wait(&mut rt, "it scrolls back", |rt| {
        !text_of(rt, 1).contains("line 100")
    });
    assert!(has_the_keys(&rt, 0));

    let within = |rt: &Runtime<Host>, slot: usize| {
        let (field, screen) = (rect(rt, FIND_FIELD), rect(rt, &in_slot(SCREEN, slot)));
        field[0] > screen[0] && field[0] + field[2] < screen[0] + screen[2]
    };
    rt.state.execute(FIND, Vec::new());
    wait(&mut rt, "the bar", |rt| rt.find(FIND_FIELD).is_some());
    assert!(within(&rt, 0));
    rt.state.execute(NEXT_PANE, Vec::new());
    settle(&mut rt);
    assert!(within(&rt, 1), "it goes with the keys");
}

/// UI-146, UI-154: the bell of any terminal of a tab marks the tab, and a person who looks at the tab has seen it.
#[test]
fn u5_ui154_the_bell_of_a_part() {
    let project = project();
    let mut rt = open(&project);
    focus(&mut rt);
    rt.state.execute(NEW_TAB, Vec::new());
    wait(&mut rt, "two shells", |_| played().running().len() == 2);
    split(&mut rt, SPLIT_RIGHT);
    rt.state.execute(PREVIOUS_PANE, Vec::new());
    wait(&mut rt, "the first part", |rt| {
        tabs(rt) == ["Local", "Local (2)*"]
    });
    rt.state.execute(PREVIOUS_TAB, Vec::new());
    wait(&mut rt, "the first tab", |rt| tabs(rt)[0] == "Local*");
    played().say("\x07");
    wait(&mut rt, "the mark", |rt| rt.find(&bell_key(1)).is_some());
    rt.state.execute(NEXT_TAB, Vec::new());
    wait(&mut rt, "it is seen", |rt| {
        tabs(rt) == ["Local", "Local (2)*"]
    });
    assert!(rt.find(&bell_key(1)).is_none());
}

/// UI-146: the right button opens the menu of a terminal and of a tab; what cannot be done is gray.
#[test]
fn u5_ui146_the_menus() {
    let project = project();
    let mut rt = open(&project);
    let press_right = |rt: &mut Runtime<Host>, key: &str| {
        let [x, y, ..] = rect(rt, key);
        rt.button_down(x + 12., y + 8., Secondary);
        rt.button_up(x + 12., y + 8., Secondary);
        rt.frame(1. / 60.);
        rt.state.menu()
    };
    let given = |lines: &[MenuLine]| -> Vec<String> {
        let lines = lines.iter().map(|line| match line {
            MenuLine::Separator => "-".into(),
            MenuLine::Item {
                command, available, ..
            } => match available {
                true => command.clone(),
                false => format!("({command})"),
            },
            MenuLine::ItemOf { command, .. } => panic!("{command}: nothing else is meant here"),
            MenuLine::Submenu { name, .. } => format!("{name} ›"),
            MenuLine::Choice { setting, .. } | MenuLine::Switch { setting, .. } => setting.clone(),
        });
        lines.collect()
    };
    let split_of_one = [
        "terminal.split-right",
        "terminal.split-down",
        "(terminal.split-and-move-right)",
        "(terminal.split-and-move-down)",
        "(terminal.unsplit)",
        "-",
        "terminal.open-as-editor-tab",
    ];
    let of_the_screen = [
        "terminal.copy",
        "terminal.paste",
        "terminal.clear",
        "terminal.find",
        "terminal.pause-output",
        "terminal.scroll-to-end",
        "-",
    ];
    // LG-126: with the plugin of the agents.
    let of_the_agent: &[&str] = match cfg!(feature = "builtin-agent") {
        true => &["terminal.explain-with-ai", "-"],
        false => &[],
    };
    let menu = press_right(&mut rt, SCREEN);
    let expected = [&of_the_screen[..], of_the_agent, &split_of_one];
    assert_eq!(given(&menu), expected.concat());
    let menu = press_right(&mut rt, &tab_key(0));
    let of_the_tab = [
        "terminal.new-tab",
        "terminal.rename-tab",
        "terminal.pin-tab",
        "terminal.close-tab",
        "(terminal.close-other-tabs)",
        "-",
    ];
    assert_eq!(given(&menu), [&of_the_tab[..], &split_of_one].concat());

    split(&mut rt, SPLIT_RIGHT);
    rt.state.execute(NEW_TAB, Vec::new());
    wait(&mut rt, "two tabs", |rt| tabs(rt).len() == 2);
    // The menu is the one of the tab it is opened on.
    let menu = given(&press_right(&mut rt, &tab_key(0)));
    assert_eq!(tabs(&rt), ["Local (2)*", "Local (3)"]);
    assert!(menu.contains(&"terminal.unsplit".to_owned()), "{menu:?}");
    let moves = "terminal.split-and-move-right".to_owned();
    assert!(menu.contains(&moves), "{menu:?}");
    // A program that has the mouse gets the button.
    rt.state.execute(NEXT_TAB, Vec::new());
    wait(&mut rt, "the last tab", |rt| tabs(rt)[1] == "Local (3)*");
    played().say("\x1b[?1000hasked\r\n");
    wait_for_screen(&mut rt, "asked");
    assert!(press_right(&mut rt, SCREEN).is_empty());
}

/// UI-146: with one terminal in the tab Alt+Tab is a key of its program.
#[test]
fn u5_ui146_the_keys_of_a_split_are_the_programs_without_one() {
    let project = project();
    let mut rt = open(&project);
    focus(&mut rt);
    press(&mut rt, "alt-tab");
    wait_for_typed(&mut rt, "\x1b\t");
    assert!(rt.state.keys_to_the_window.is_empty());
}

/// UI-146: a tab that comes to the front gives the keys to the terminal that had them last.
#[test]
fn u5_ui146_a_tab_keeps_who_had_the_keys() {
    let project = project();
    let mut rt = open(&project);
    focus(&mut rt);
    split(&mut rt, SPLIT_RIGHT);
    rt.state.execute(NEW_TAB, Vec::new());
    wait(&mut rt, "two tabs", |rt| {
        tabs(rt) == ["Local (2)", "Local (3)*"] && terminals(rt) == 1
    });
    rt.state.execute(PREVIOUS_TAB, Vec::new());
    wait(&mut rt, "the split again", |rt| {
        terminals(rt) == 2 && has_the_keys(rt, 1)
    });
    assert_eq!(tabs(&rt), ["Local (2)*", "Local (3)"]);
}

/// UI-146: the tab in front goes into the one before it, not into the first one, and takes its name along when that one has
/// none.
#[test]
fn u5_ui146_the_third_tab_goes_into_the_second() {
    let project = project();
    let mut rt = open(&project);
    focus(&mut rt);
    for count in 2..=3 {
        rt.state.execute(NEW_TAB, Vec::new());
        wait(&mut rt, "one more tab", |rt| tabs(rt).len() == count);
    }
    ask(&mut rt);
    answer(&mut rt, "logs");
    wait(&mut rt, "the name", |rt| {
        tabs(rt) == ["Local", "Local (2)", "logs*"]
    });
    rt.state.execute(MOVE_DOWN, Vec::new());
    wait(&mut rt, "two tabs", |rt| tabs(rt) == ["Local", "logs*"]);
    settle(&mut rt);
    assert_eq!(terminals(&rt), 2);
}

/// UI-146: a tab that closes in front has the next one take its place, and a tab that closes elsewhere leaves the one in
/// front alone.
#[test]
fn u5_ui146_who_is_in_front_after_a_close() {
    let project = project();
    let mut rt = open(&project);
    focus(&mut rt);
    for count in 2..=4 {
        rt.state.execute(NEW_TAB, Vec::new());
        wait(&mut rt, "one more tab", |rt| {
            tabs(rt).len() == count && played().running().len() == count
        });
    }
    for _ in 0..2 {
        rt.state.execute(PREVIOUS_TAB, Vec::new());
    }
    wait(&mut rt, "the second tab", |rt| tabs(rt)[1] == "Local (2)*");
    rt.state.execute(CLOSE_TAB, Vec::new());
    wait(&mut rt, "the third one", |rt| {
        tabs(rt) == ["Local", "Local (3)*", "Local (4)"]
    });
    rt.state.execute(NEXT_TAB, Vec::new());
    wait(&mut rt, "the last one", |rt| tabs(rt)[2] == "Local (4)*");
    click(&mut rt, &close_key(0));
    wait(&mut rt, "two are left", |rt| {
        tabs(rt) == ["Local (3)", "Local (4)*"]
    });
}

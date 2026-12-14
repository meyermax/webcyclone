//! Tables of tool windows (PL-9, AR-4, AR-5, UI-1, UI-2, QA-4): the core draws the columns of the contribution
//! and the rows that the plugin gives by pages, and never waits for them.

use std::time::Duration;

use gpui_kit::{
    Role, TestAppContext,
    test::{ElementSnapshot, TestWindowExt as _},
};
use webcyclone_ui::{TABLE_HEADER_ID, table_column_id, tool_window_element_id};

use crate::{
    harness::{self, Shell},
    sample::{Rows, Sample, TABLE, table},
};

fn open(rows: Rows, cx: &mut TestAppContext) -> Shell {
    let answer = |sample: &Sample| *sample.rows.lock().unwrap() = Some(rows);
    harness::open(vec![table().into()], answer, cx)
}

/// The rows of the table that are drawn, not its titles: their labels, `*` after the selected one.
fn rows(shell: &Shell, cx: &mut TestAppContext) -> Vec<String> {
    let rows = elements(shell, Role::Row, cx).into_iter();
    let rows = rows.filter(|row| row.path().last() != Some(&TABLE_HEADER_ID.into()));
    let row = |row: ElementSnapshot| {
        let selected = if row.selected() == Some(true) {
            "*"
        } else {
            ""
        };
        format!("{}{selected}", row.label().unwrap_or_default())
    };
    rows.map(row).collect()
}

fn elements(shell: &Shell, role: Role, cx: &mut TestAppContext) -> Vec<ElementSnapshot> {
    shell.update(cx, |window, _| {
        let elements = window.within(tool_window_element_id(TABLE)).elements();
        let elements = elements
            .into_iter()
            .filter(|element| element.role() == Some(role));
        elements.filter(ElementSnapshot::visible).collect()
    })
}

/// The titles of the columns: what a screen reader says, with the order they sort in.
fn titles(shell: &Shell, cx: &mut TestAppContext) -> Vec<String> {
    let titles = elements(shell, Role::ColumnHeader, cx).into_iter();
    let title = |title: ElementSnapshot| match title.description() {
        Some(order) => format!("{} ({order})", title.label().unwrap_or_default()),
        None => title.label().unwrap_or_default().to_owned(),
    };
    titles.map(title).collect()
}

fn asked(shell: &Shell) -> Vec<String> {
    let log = shell.sample.take_log().into_iter();
    log.filter(|entry| entry.starts_with("rows")).collect()
}

#[gpui_kit::test]
fn pl9_qa4_a_table_shows_its_columns_and_asks_for_the_rows_in_sight_only(cx: &mut TestAppContext) {
    let shell = open(Rows::Count(10_000), cx);
    assert_eq!(titles(&shell, cx), ["Name", "Size", "Done", "State"]);
    let shown = rows(&shell, cx);
    // The number in the language of the interface, the state a text of the resources of the plugin.
    assert_eq!(shown[0], "row 0, 0, Running");
    assert_eq!(shown[2], "row 2, 2,000, Running");
    assert!(
        shown.len() < 100,
        "{} rows of 10 000 are drawn",
        shown.len()
    );
    assert_eq!(
        asked(&shell),
        ["rows 0 100"],
        "one page has the rows in sight"
    );

    // A refresh asks for the rows in sight again, and the old ones stay until the new ones come.
    shell.refresh(TABLE, cx);
    assert_eq!(asked(&shell), ["rows 0 100"]);
    assert_eq!(rows(&shell, cx)[0], "row 0, 0, Running");
}

#[gpui_kit::test]
fn pl9_ui2_the_keys_move_through_a_table_and_activate_a_row(cx: &mut TestAppContext) {
    let shell = open(Rows::Count(10_000), cx);
    shell.focus(TABLE, cx);
    shell.sample.take_log();
    shell.press(&["down", "down", "enter"], cx);
    assert_eq!(
        shell.sample.take_log(),
        ["selected row-0", "selected row-1", "activated row-1"]
    );
    assert_eq!(rows(&shell, cx)[1], "row 1, 1,000, Running*");
    shell.press(&["pagedown"], cx);
    let page = rows(&shell, cx).iter().position(|row| row.ends_with('*'));
    assert!(page.is_some_and(|row| row > 2), "{page:?}");

    // End: the last page is asked for, and the plugin learns the row when it comes.
    shell.press(&["end"], cx);
    let log = shell.sample.take_log();
    assert!(log.contains(&"rows 9900 100".to_owned()), "{log:?}");
    assert_eq!(log.last().map(String::as_str), Some("selected row-9999"));
    assert_eq!(
        rows(&shell, cx).last().map(String::as_str),
        Some("row 9999, 9,999,000, Running*")
    );
    shell.press(&["up", "home"], cx);
    let log = shell.sample.take_log();
    assert_eq!(log, ["selected row-9998", "selected row-0"]);

    // A double click selects and activates.
    let row = elements(&shell, Role::Row, cx)[3]
        .path()
        .last()
        .unwrap()
        .clone();
    shell.update(cx, |window, cx| {
        window
            .within(tool_window_element_id(TABLE))
            .double_click(row, cx);
    });
    shell.settle(cx);
    assert_eq!(
        shell.sample.take_log(),
        ["selected row-2", "activated row-2"]
    );
}

#[gpui_kit::test]
fn pl9_a_click_on_a_title_sorts_the_rows(cx: &mut TestAppContext) {
    let shell = open(Rows::Count(1_000), cx);
    shell.sample.take_log();
    let click = |column: &str, cx: &mut TestAppContext| {
        shell.update(cx, |window, cx| {
            window
                .within(tool_window_element_id(TABLE))
                .within(TABLE_HEADER_ID)
                .click(table_column_id(column), cx);
        });
        shell.settle(cx);
    };
    click("size", cx);
    assert_eq!(asked(&shell), ["rows 0 100 by size"]);
    assert_eq!(titles(&shell, cx)[1], "Size (Sorted in ascending order)");
    click("size", cx);
    assert_eq!(asked(&shell), ["rows 0 100 by size descending"]);
    assert_eq!(rows(&shell, cx)[0], "row 999, 999,000, Running");
    click("size", cx);
    assert_eq!(asked(&shell), ["rows 0 100"], "the order of the plugin");
    assert_eq!(titles(&shell, cx)[1], "Size");
    // A column that does not sort.
    click("done", cx);
    assert!(asked(&shell).is_empty());
}

#[gpui_kit::test]
fn pl9_ui1_a_check_box_of_a_table_is_checked_at_once_by_a_click_and_by_space(
    cx: &mut TestAppContext,
) {
    let shell = open(Rows::Count(10), cx);
    shell.focus(TABLE, cx);
    shell.sample.take_log();
    let checks = |shell: &Shell, cx: &mut TestAppContext| {
        let boxes = elements(shell, Role::CheckBox, cx).into_iter();
        boxes
            .map(|check| check.checked() == Some(true))
            .collect::<Vec<_>>()
    };
    assert_eq!(checks(&shell, cx)[..3], [true, false, true]);
    shell.press(&["down", "down", "space"], cx);
    assert_eq!(checks(&shell, cx)[..3], [true, true, true]);
    assert_eq!(
        shell.sample.take_log(),
        [
            "selected row-0",
            "selected row-1",
            "checked row-1 done true"
        ]
    );
    let check = elements(&shell, Role::CheckBox, cx)[2]
        .path()
        .last()
        .unwrap()
        .clone();
    let row = elements(&shell, Role::Row, cx)[3]
        .path()
        .last()
        .unwrap()
        .clone();
    shell.update(cx, |window, cx| {
        window
            .within(tool_window_element_id(TABLE))
            .within(row)
            .click(check, cx);
    });
    shell.settle(cx);
    assert_eq!(checks(&shell, cx)[..3], [true, true, false]);
    assert_eq!(
        shell.sample.take_log(),
        ["selected row-2", "checked row-2 done false"]
    );
}

/// AR-4: a plugin that never answers costs the window nothing: the rows that have not come are places for
/// them, the keys work, and at the limit the window says why it shows nothing.
#[gpui_kit::test]
fn ar4_a_table_whose_plugin_does_not_answer_keeps_the_window_alive(cx: &mut TestAppContext) {
    let shell = open(Rows::Hang, cx);
    assert_eq!(shell.rows(TABLE, cx), ["Loading…"]);
    shell.focus(TABLE, cx);
    shell.press(&["down", "end", "space", "enter"], cx);
    cx.executor().advance_clock(Duration::from_secs(5));
    shell.settle(cx);
    assert_eq!(shell.rows(TABLE, cx), ["The plugin did not answer in time"]);

    // The first page comes, the others never: their rows wait in their places.
    let shell = open(Rows::FirstOnly(100_000), cx);
    shell.focus(TABLE, cx);
    shell.press(&["end"], cx);
    let shown = rows(&shell, cx);
    assert_eq!(shown.last().map(String::as_str), Some("Loading…*"));
    shell.press(&["up", "up", "home"], cx);
    assert_eq!(rows(&shell, cx)[0], "row 0, 0, Running*");
    let log = shell.sample.take_log();
    assert_eq!(log.last().map(String::as_str), Some("selected row-0"));
}

/// REL-1: a plugin that answers what the window cannot show is told so in the window, not with a panic.
#[gpui_kit::test]
fn rel1_a_table_whose_plugin_answers_garbage_says_why(cx: &mut TestAppContext) {
    let shell = open(Rows::Garbage, cx);
    assert_eq!(
        shell.rows(TABLE, cx),
        ["Cannot show the content: the page starts at the row 1, the core asked from the row 0"]
    );
    let shell = open(Rows::Error("the index is broken"), cx);
    assert_eq!(
        shell.rows(TABLE, cx),
        ["Cannot show the content: the index is broken"]
    );
    // It works again: the window asks when it is shown again or the plugin says that the content changed.
    *shell.sample.rows.lock().unwrap() = Some(Rows::Count(3));
    shell.refresh(TABLE, cx);
    assert_eq!(rows(&shell, cx).len(), 3);
}

/// The plugin selects a row by its id: one whose page is here at once, scrolled into sight; one whose page has
/// not come, when it comes (the model of the table, `pl9_the_plugin_selects_a_row_by_its_id_when_it_comes`).
#[gpui_kit::test]
fn pl9_the_plugin_selects_a_row_of_a_table(cx: &mut TestAppContext) {
    let shell = open(Rows::Count(10_000), cx);
    shell.sample.take_log();
    assert!(
        !rows(&shell, cx)
            .iter()
            .any(|row| row.starts_with("row 90,"))
    );
    shell.service.select(TABLE.into(), "row-90".into()).unwrap();
    shell.settle(cx);
    assert!(
        rows(&shell, cx).contains(&"row 90, 90,000, Running*".to_owned()),
        "scrolled into sight"
    );
    let log = shell.sample.take_log();
    assert!(
        !log.iter().any(|entry| entry.starts_with("selected")),
        "the plugin chose it: {log:?}"
    );
}

/// AR-4: a million rows cost what the rows in sight cost.
#[gpui_kit::test]
fn ar4_a_table_of_a_million_rows(cx: &mut TestAppContext) {
    let shell = open(Rows::Count(1_000_000), cx);
    shell.focus(TABLE, cx);
    shell.press(&["end"], cx);
    let shown = rows(&shell, cx);
    assert!(shown.len() < 100, "{} rows are drawn", shown.len());
    assert_eq!(
        shown.last().map(String::as_str),
        Some("row 999999, 999,999,000, Running*")
    );
    let asked = asked(&shell);
    assert!(asked.len() <= 3, "{asked:?}");
    shell.press(&["pageup", "pageup"], cx);
    assert!(rows(&shell, cx).iter().any(|row| row.ends_with('*')));
}

/// AR-4: what comes in sight by the wheel asks for its pages, and no more.
#[gpui_kit::test]
fn ar4_scrolling_a_table_asks_for_the_rows_that_come_in_sight(cx: &mut TestAppContext) {
    let shell = open(Rows::Count(100_000), cx);
    shell.sample.take_log();
    // About five thousand rows down, as high as the rows of every tool window are (UI-14).
    let down = webcyclone_ui::look::ROW_HEIGHT * 5_000.;
    let delta = gpui_kit::ScrollDelta::Pixels(gpui_kit::point(gpui_kit::px(0.), -down));
    shell.update(cx, |window, cx| {
        window
            .within(tool_window_element_id(TABLE))
            .scroll("table-rows", delta, cx);
    });
    shell.settle(cx);
    let shown = rows(&shell, cx);
    let first: u32 = shown[0]
        .strip_prefix("row ")
        .and_then(|row| row.split(',').next())
        .and_then(|number| number.parse().ok())
        .unwrap_or_else(|| panic!("{shown:?}"));
    assert!((4_900..5_100).contains(&first), "{first}");
    let asked = asked(&shell);
    assert!(!asked.is_empty() && asked.len() <= 2, "{asked:?}");
}

/// The user makes a column wider by its right border; that does not sort it.
#[gpui_kit::test]
fn pl9_the_user_makes_a_column_wider(cx: &mut TestAppContext) {
    let shell = open(Rows::Count(10), cx);
    shell.sample.take_log();
    let bounds = |shell: &Shell, cx: &mut TestAppContext| {
        shell.update(cx, |window, _| {
            let mut header = window.within(tool_window_element_id(TABLE));
            header
                .within(TABLE_HEADER_ID)
                .find(table_column_id("size"))
                .bounds()
        })
    };
    let before = bounds(&shell, cx);
    let y = before.center().y;
    let from = gpui_kit::point(before.right() - gpui_kit::px(2.), y);
    let to = gpui_kit::point(before.right() + gpui_kit::px(58.), y);
    shell.update(cx, |window, cx| window.drag(from, to, cx));
    shell.settle(cx);
    let after = bounds(&shell, cx);
    let wider = f32::from(after.size.width - before.size.width);
    assert!((58.0..=62.0).contains(&wider), "{wider} px wider");
    assert_eq!(
        after.left(),
        before.left(),
        "the border is under the pointer"
    );
    assert!(asked(&shell).is_empty(), "not sorted");
}

/// The button in the title of a table runs its command with the id of the selected row (`element`), as for a
/// tree; without a selected row it is inactive.
#[gpui_kit::test]
fn pl9_ui2_a_button_of_the_title_of_a_table_gets_the_selected_row(cx: &mut TestAppContext) {
    use webcyclone_core::api::{
        commands::{Command, Parameter},
        icons::{ActionIcon, Icon},
        tool_windows::{ToolWindow, WindowAction},
        values::ValueKind,
    };
    use webcyclone_ui::tool_window_action_id;
    const COPY: &str = "sample.copy";
    let window = ToolWindow {
        actions: vec![WindowAction {
            command: COPY.into(),
            icon: Icon::Action(ActionIcon::Run),
        }],
        ..table()
    };
    let copy = Command {
        id: COPY.into(),
        title_key: "commands.run".into(),
        condition: None,
        parameters: vec![Parameter {
            name: "element".into(),
            kind: ValueKind::Text,
            required: true,
        }],
    };
    let answer = |sample: &Sample| *sample.rows.lock().unwrap() = Some(Rows::Count(10));
    let shell = harness::open(vec![window.into(), copy.into()], answer, cx);
    let button = |shell: &Shell, cx: &mut TestAppContext| {
        shell.update(cx, |window, _| window.find(tool_window_action_id(COPY)))
    };
    assert_eq!(
        button(&shell, cx).disabled(),
        Some(true),
        "nothing is selected"
    );
    shell.focus(TABLE, cx);
    shell.press(&["down", "down", "down"], cx);
    assert_ne!(button(&shell, cx).disabled(), Some(true));
    shell.update(cx, |window, cx| {
        window.click(tool_window_action_id(COPY), cx)
    });
    shell.settle(cx);
    assert_eq!(shell.sample.take_commands(), ["sample.copy row-2"]);
}

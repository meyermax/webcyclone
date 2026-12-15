//! UI-14: the rows of the tool windows the core draws and the columns of buttons at the edges — one size, from
//! `webcyclone_ui::look`; the selected row a plate across the window with a margin on each side, with the focus in
//! the window in the color of a selected row of the theme and muted without it (docs/decisions/0138).

// Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
use gpui_kit::{
    ElementId, Focusable as _, Role, TestAppContext,
    test::{ElementSnapshot, TestWindowExt as _},
};
use webcyclone_core::api::{
    icons::{ActionIcon, Icon},
    tool_windows::{ToolWindow, TreeNode},
};
use webcyclone_ui::{
    PLATE_ID, ROW_ICON_ID, TABLE_HEADER_ID,
    look::{
        CHEVRON_SIZE, ICON_SIZE, INDENT, PLATE_MARGIN, ROW_HEIGHT, RowLook, STRIPE_BUTTON,
        STRIPE_GAP, STRIPE_ICON, STRIPE_WIDTH,
    },
    stripes::{LEFT_STRIPE_ID, RIGHT_STRIPE_ID, STRIPE_ICON_ID, tool_window_button_id},
    tool_window_element_id,
};

use crate::{
    harness::{self, Shell},
    sample::{Answer, LIST, Rows, Sample, TABLE, TOP, TREE, list, table, toggled, tree},
};

const WINDOWS: [&str; 3] = [TREE, LIST, TABLE];

fn node(id: &str, icon: Icon) -> TreeNode {
    TreeNode {
        icon: Some(icon),
        expandable: id.ends_with('/'),
        ..TreeNode::new(id, id)
    }
}

/// A tree on the left with icons, a list on the right, a table at the bottom, a file in an editor.
fn open(test: &str, cx: &mut TestAppContext) -> Shell {
    let icon = |name: &str| Icon::File(name.into());
    let prepare = |sample: &Sample| {
        let top = vec![
            node("src/", Icon::Directory),
            node("README.md", icon("README.md")),
        ];
        sample.set(TREE, TOP, Answer::Nodes(top));
        let src = vec![node("src/main.ts", icon("main.ts"))];
        sample.set(TREE, "src/", Answer::Nodes(src));
        sample.set(LIST, TOP, Answer::content(&["one", "two", "three"]));
        *sample.rows.lock().unwrap() = Some(Rows::Count(100));
    };
    let windows = [toggled(tree()), toggled(list()), toggled(table())];
    let windows = windows.map(|window: ToolWindow| window.into());
    let shell = harness::open_project(test, windows.into(), prepare, cx);
    std::fs::write(shell.project.join("a.ts"), "let a;\n").unwrap();
    shell.run("editor.open-file", "path", "a.ts", cx).unwrap();
    shell
}

/// The rows of a window in the order they are on the screen; of a table without its titles.
fn rows(shell: &Shell, window: &str, cx: &mut TestAppContext) -> Vec<ElementSnapshot> {
    let role = match window {
        TREE => Role::TreeItem,
        LIST => Role::ListItem,
        _ => Role::Row,
    };
    let header: ElementId = TABLE_HEADER_ID.into();
    shell.update(cx, |window_, _| {
        let elements = window_.within(tool_window_element_id(window)).elements();
        let rows = elements.into_iter().filter(|element| {
            element.role() == Some(role)
                && element.visible()
                && element.path().last() != Some(&header)
        });
        rows.collect()
    })
}

/// An element inside a row, by its id.
fn in_row(
    shell: &Shell,
    window: &str,
    row: &ElementSnapshot,
    id: impl Into<ElementId>,
    cx: &mut TestAppContext,
) -> ElementSnapshot {
    let row_id = row.path().last().expect("a row has an id").clone();
    let id = id.into();
    shell.update(cx, |window_, _| {
        let mut panel = window_.within(tool_window_element_id(window));
        panel.within(row_id).find(id)
    })
}

fn row_labelled(
    shell: &Shell,
    window: &str,
    label: &str,
    cx: &mut TestAppContext,
) -> ElementSnapshot {
    let rows = rows(shell, window, cx).into_iter();
    let mut rows = rows.filter(|row| row.label() == Some(label));
    rows.next().unwrap_or_else(|| panic!("{label}"))
}

fn selected(shell: &Shell, window: &str, cx: &mut TestAppContext) -> ElementSnapshot {
    let rows = rows(shell, window, cx).into_iter();
    let mut rows = rows.filter(|row| row.selected() == Some(true));
    rows.next()
        .unwrap_or_else(|| panic!("{window}: a selected row"))
}

fn drawn_selection(shell: &Shell, window: &str, cx: &mut TestAppContext) -> Option<RowLook> {
    cx.update(|cx| {
        let main_window = shell.main_window.read(cx);
        let panel = main_window.tool_window(window, cx).expect("contributed");
        panel.read(cx).drawn_selection()
    })
}

/// Every row of a tree, a list and a table, the titles of the columns too, is as high as `look` says; the icon of a
/// node and its arrow have the sizes of `look`, and a level deeper is further right by its indent.
#[gpui_kit::test]
fn ui14_the_rows_and_their_icons_have_the_sizes_of_one_place(cx: &mut TestAppContext) {
    let shell = open("look-sizes", cx);
    for window in WINDOWS {
        let rows = rows(&shell, window, cx);
        assert!(rows.len() >= 2, "{window}: {rows:?}");
        for row in &rows {
            assert_eq!(row.bounds().size.height, ROW_HEIGHT, "{window}: {row:?}");
        }
    }
    let header = shell.update(cx, |window, _| {
        let table = window.within(tool_window_element_id(TABLE));
        table.find(TABLE_HEADER_ID).bounds()
    });
    assert_eq!(header.size.height, ROW_HEIGHT, "the titles of the columns");

    let readme = row_labelled(&shell, TREE, "README.md", cx);
    let icon = in_row(&shell, TREE, &readme, ROW_ICON_ID, cx).bounds();
    assert_eq!((icon.size.width, icon.size.height), (ICON_SIZE, ICON_SIZE));
    let src = row_labelled(&shell, TREE, "src/", cx);
    let chevron = in_row(&shell, TREE, &src, "chevron", cx).bounds();
    assert_eq!(
        (chevron.size.width, chevron.size.height),
        (CHEVRON_SIZE, CHEVRON_SIZE)
    );

    shell.focus(TREE, cx);
    shell.press(&["down", "right"], cx);
    let src = row_labelled(&shell, TREE, "src/", cx);
    let main = row_labelled(&shell, TREE, "src/main.ts", cx);
    let outer = in_row(&shell, TREE, &src, ROW_ICON_ID, cx).bounds();
    let inner = in_row(&shell, TREE, &main, ROW_ICON_ID, cx).bounds();
    assert_eq!(inner.left() - outer.left(), INDENT, "a level deeper");
    assert_eq!(main.bounds().size.height, ROW_HEIGHT);
}

/// UI-14: the icon in a cell of a table has the size of the icon of a row of a tree or a list, in the middle of its row.
#[gpui_kit::test]
fn ui14_the_icon_in_a_cell_of_a_table_has_the_size_of_the_icon_of_a_row(cx: &mut TestAppContext) {
    let shell = open("look-cell-icons", cx);
    let rows = rows(&shell, TABLE, cx);
    assert!(rows.len() >= 2, "{rows:?}");
    for row in &rows[..2] {
        let icon = in_row(&shell, TABLE, row, ROW_ICON_ID, cx).bounds();
        assert_eq!(
            (icon.size.width, icon.size.height),
            (ICON_SIZE, ICON_SIZE),
            "{row:?}"
        );
        assert_eq!(icon.center().y, row.bounds().center().y, "{row:?}");
    }
}

/// The selected row of a tree, a list and a table is a plate across the window with a margin on each side, as high
/// as the row; the plate of a row that is not selected — the one under the pointer — has the same form.
#[gpui_kit::test]
fn ui14_a_selected_row_is_a_plate_across_the_window_with_a_margin_on_each_side(
    cx: &mut TestAppContext,
) {
    let shell = open("look-plates", cx);
    for window in WINDOWS {
        shell.focus(window, cx);
        shell.press(&["down"], cx);
        let panel = shell.panel(window, cx).expect("shown").bounds();
        let rows = rows(&shell, window, cx);
        let chosen = selected(&shell, window, cx);
        for row in rows.iter().take(3) {
            let plate = in_row(&shell, window, row, PLATE_ID, cx).bounds();
            let is_selected = row.path() == chosen.path();
            assert_eq!(
                plate.left(),
                panel.left() + PLATE_MARGIN,
                "{window} {is_selected}"
            );
            assert_eq!(
                plate.right(),
                panel.right() - PLATE_MARGIN,
                "{window} {is_selected}"
            );
            assert_eq!(
                (plate.top(), plate.size.height),
                (row.bounds().top(), ROW_HEIGHT),
                "{window} {is_selected}"
            );
        }
    }
}

/// With the focus in the window its selected row has the color of a selected row, without the focus — in an editor,
/// in another tool window — the muted one; the look follows the focus by itself, one frame drawn after the focus
/// moved. Assistive technology hears "selected" either way.
#[gpui_kit::test]
fn ui14_the_selected_row_has_the_color_with_the_focus_and_the_muted_one_without(
    cx: &mut TestAppContext,
) {
    let shell = open("look-focus", cx);
    for window in WINDOWS {
        shell.focus(window, cx);
        shell.press(&["down"], cx);
    }
    let tab = shell.tab("a.ts", cx).expect("it is open");
    // The focus moves; one frame is drawn, as the system draws it, without a refresh of the test.
    let move_focus = |shell: &Shell, to: Option<&str>, cx: &mut TestAppContext| {
        shell.update(cx, |window, cx| {
            let handle = match to {
                Some(id) => {
                    let main_window = shell.main_window.read(cx);
                    let panel = main_window.tool_window(id, cx).expect("contributed");
                    panel.read(cx).focus_handle(cx)
                }
                None => tab.read(cx).editor().read(cx).focus_handle(cx),
            };
            window.focus(&handle, cx);
        });
        shell.update(cx, |window, cx| window.draw(cx).clear(cx));
    };
    for to in [Some(TREE), None, Some(LIST), Some(TABLE), Some(TREE), None] {
        move_focus(&shell, to, cx);
        for window in WINDOWS {
            let expected = match Some(window) == to {
                true => RowLook::Selected,
                false => RowLook::SelectedWithoutFocus,
            };
            assert_eq!(
                drawn_selection(&shell, window, cx),
                Some(expected),
                "{to:?}: {window}"
            );
            assert_eq!(selected(&shell, window, cx).selected(), Some(true));
        }
    }
}

/// The columns of buttons are as wide as `look` says; a button is a square of its size with the icon of its size in
/// the middle, and the buttons are apart by the gap of `look`, from the end of the column too.
#[gpui_kit::test]
fn ui14_the_columns_have_square_buttons_with_big_icons_apart(cx: &mut TestAppContext) {
    let icon = Icon::Action(ActionIcon::Project);
    let with_icon = |window: ToolWindow| ToolWindow {
        icon: Some(icon.clone()),
        ..toggled(window)
    };
    let second = ToolWindow {
        icon: Some(Icon::Action(ActionIcon::Find)),
        title_key: "tool_windows.text".into(),
        ..toggled(crate::sample::tool_window(
            "sample.second",
            webcyclone_core::api::tool_windows::Dock::Left,
            webcyclone_core::api::tool_windows::ContentKind::Text,
        ))
    };
    let windows = [with_icon(tree()), second, with_icon(list())];
    let windows = windows.map(Into::into);
    let shell = harness::open(windows.into(), |_| {}, cx);
    let (left, right) = shell.update(cx, |window, _| {
        let edges = [LEFT_STRIPE_ID, RIGHT_STRIPE_ID];
        let [left, right] = edges.map(|id| window.find(id).bounds());
        (left, right)
    });
    assert_eq!(left.size.width, STRIPE_WIDTH);
    assert_eq!(right.size.width, STRIPE_WIDTH);
    let mut tops = Vec::new();
    for id in [TREE, "sample.second", LIST] {
        let (button, icon) = shell.update(cx, |window, _| {
            let button = window.find(tool_window_button_id(id)).bounds();
            let icon = window
                .within(tool_window_button_id(id))
                .find(STRIPE_ICON_ID)
                .bounds();
            (button, icon)
        });
        assert_eq!(
            (button.size.width, button.size.height),
            (STRIPE_BUTTON, STRIPE_BUTTON),
            "{id}"
        );
        assert_eq!(
            (icon.size.width, icon.size.height),
            (STRIPE_ICON, STRIPE_ICON),
            "{id}"
        );
        assert_eq!(icon.center(), button.center(), "{id}: in the middle");
        let column = if id == LIST { right } else { left };
        assert_eq!(button.center().x, column.center().x, "{id}");
        tops.push(button);
    }
    assert_eq!(
        tops[0].top() - left.top(),
        STRIPE_GAP,
        "from the end of the column"
    );
    assert_eq!(
        tops[1].top() - tops[0].bottom(),
        STRIPE_GAP,
        "between two buttons"
    );
}

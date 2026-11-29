//! PL-5, UI-4: the menu of the right button of the editor is made of the items that plugins add to the menu
//! `editor`, in groups, gray where their command is not available, and an item does what the keys of its
//! action do (docs/decisions/0016).

use gpui_kit::{
    MouseButton, Pixels, Point, Role, TestAppContext,
    test::{ElementSnapshot, TestEventExt as _, TestQueryExt as _},
};
use webcyclone_core::{
    TrustLevel,
    api::{
        Handlers, Plugin,
        commands::Command,
        menus::{Menu, MenuItem},
    },
    testing,
};

use crate::{desk, desk::Desk, nth, ranges, select, state};

const SOURCE: &str = "let цена = 1;\nf(цена);\n";

/// A plugin with an item in the menu of the editor whose command works in tool windows only.
fn add_plugin(desk: &Desk) {
    let contributions = vec![
        Command {
            id: "other.elsewhere".into(),
            title_key: "title".into(),
            condition: Some("tool-window".into()),
            parameters: Vec::new(),
        }
        .into(),
        MenuItem {
            command: "other.elsewhere".into(),
            menu: Menu::Editor,
            group: 15,
            order: 1,
        }
        .into(),
    ];
    let plugin = testing::plugin("other", contributions);
    let plugin = Plugin {
        handlers: Handlers {
            command_handler: testing::handlers(|_| async { Ok(()) }).command_handler,
            ..Handlers::default()
        },
        ..plugin
    };
    desk.calls
        .registry()
        .register(plugin, TrustLevel::BuiltIn)
        .unwrap();
}

/// Where a part of the text is drawn.
fn place_of(desk: &Desk, range: std::ops::Range<usize>, cx: &TestAppContext) -> Point<Pixels> {
    let editor = desk.editor("main.ts", cx);
    let bounds = cx.read(|cx| editor.read(cx).range_to_bounds(&range).expect("laid out"));
    bounds.center()
}

fn right_click(desk: &Desk, at: Point<Pixels>, cx: &mut TestAppContext) {
    desk.update(cx, |window, cx| {
        window.pointer_down(at, MouseButton::Right, cx);
        window.pointer_up(at, MouseButton::Right, cx);
    });
    desk.settle(cx);
}

fn items(desk: &Desk, cx: &mut TestAppContext) -> Vec<ElementSnapshot> {
    let items = desk.update(cx, |window, _| window.find_all_by_role(Role::MenuItem));
    items
        .into_iter()
        .filter(|item| item.label().is_some())
        .collect()
}

fn click_item(desk: &Desk, label: &str, cx: &mut TestAppContext) {
    let item = items(desk, cx)
        .into_iter()
        .find(|item| item.label() == Some(label));
    let at = item
        .unwrap_or_else(|| panic!("no {label}"))
        .bounds()
        .center();
    desk.update(cx, |window, cx| {
        window.pointer_down(at, MouseButton::Left, cx);
        window.pointer_up(at, MouseButton::Left, cx);
    });
    desk.settle(cx);
}

fn opened(cx: &mut TestAppContext) -> Desk {
    let desk = desk::open(&[("main.ts", SOURCE.as_bytes())], cx);
    add_plugin(&desk);
    desk.open_file("main.ts", cx);
    desk
}

#[gpui_kit::test]
fn pl5_the_menu_of_the_editor_has_the_items_of_the_registry_gray_where_not_available(
    cx: &mut TestAppContext,
) {
    let desk = opened(cx);
    let price = nth(SOURCE, "цена", 1);
    right_click(
        &desk,
        place_of(&desk, price.start + 2..price.start + 4, cx),
        cx,
    );
    // The caret went where the button was pressed.
    assert_eq!(
        ranges(&desk, "main.ts", cx),
        [price.start + 2..price.start + 2]
    );
    let shown = state(&desk, "main.ts", cx).menu.expect("the menu is open");
    assert_eq!(
        shown
            .iter()
            .map(|(title, _)| title.as_str())
            .collect::<Vec<_>>(),
        [
            // The tools of the language (step 7) are items of the editor too.
            "Show Context Actions",
            "Cut",
            "Copy",
            "Paste",
            "Title",
            "Find Usages",
            "Rename…",
            "Select All",
            "Column Selection Mode",
            "Comment with Line Comment",
            "Comment with Block Comment",
            "Indent Line or Selection",
            "Unindent Line or Selection",
            "Reformat Code",
            "Optimize Imports",
            "Collapse",
            "Expand",
            "Collapse All",
            "Expand All",
            "Find",
            "Replace",
            "Go to Declaration",
            "Go to Implementation",
            "Go to Type Declaration",
            "Go to Super Method",
        ]
    );
    // A line between the groups: the context actions, the clipboard, the plugin, the usages, the
    // selection, the code, folding, search, the places.
    let lines = desk.update(cx, |window, _| window.find_all_by_role(Role::MenuItem));
    let lines = lines.iter().filter(|item| item.label().is_none()).count();
    assert_eq!(lines, 8);
    let items = items(&desk, cx);
    let labels: Vec<_> = items.iter().map(|item| item.label().unwrap()).collect();
    let titles: Vec<_> = shown.iter().map(|(title, _)| title.as_str()).collect();
    assert_eq!(labels, titles, "what is drawn");
    let gray: Vec<_> = shown
        .iter()
        .filter(|(_, is_available)| !is_available)
        .map(|(title, _)| title.as_str())
        .collect();
    assert_eq!(gray, ["Title"], "not available in an editor");
    // A gray item does nothing: the menu stays, nothing is run and refused.
    click_item(&desk, "Title", cx);
    assert!(state(&desk, "main.ts", cx).menu.is_some());
    assert_eq!(desk.messages(cx), [""; 0]);
    // Escape closes it; the text has the focus.
    desk.press("escape", cx);
    assert_eq!(state(&desk, "main.ts", cx).menu, None);
    desk.type_text("ж", cx);
    assert_eq!(desk.text("main.ts", cx), "let цена = 1;\nf(цжена);\n");
}

/// An item of the menu and the keys of its action make the same.
#[gpui_kit::test]
fn ui4_an_item_of_the_menu_does_what_the_keys_of_its_action_do(cx: &mut TestAppContext) {
    let by_keys = opened(cx);
    let at = nth(SOURCE, "цена", 0).start;
    select(&by_keys, "main.ts", at..at + 8, cx);
    by_keys.press("cmd-/", cx);

    let by_menu = opened(cx);
    select(&by_menu, "main.ts", at..at + 8, cx);
    // In the selection: the caret stays where it is.
    right_click(&by_menu, place_of(&by_menu, at + 2..at + 4, cx), cx);
    assert_eq!(ranges(&by_menu, "main.ts", cx), [at..at + 8]);
    click_item(&by_menu, "Comment with Line Comment", cx);
    assert_eq!(state(&by_menu, "main.ts", cx).menu, None);
    assert_eq!(by_menu.text("main.ts", cx), by_keys.text("main.ts", cx));
    assert_eq!(by_menu.text("main.ts", cx), "// let цена = 1;\nf(цена);\n");

    // By the keys of the menu: down to the item, Enter.
    let by_keyboard = opened(cx);
    select(&by_keyboard, "main.ts", at..at + 8, cx);
    right_click(&by_keyboard, place_of(&by_keyboard, at + 2..at + 4, cx), cx);
    let wanted = "Comment with Line Comment";
    let highlighted = |cx: &mut TestAppContext| {
        let items = items(&by_keyboard, cx).into_iter();
        let mut selected = items.filter(|item| item.selected() == Some(true));
        selected
            .next()
            .and_then(|item| item.label().map(str::to_owned))
    };
    for _ in 0..30 {
        if highlighted(cx).as_deref() == Some(wanted) {
            break;
        }
        by_keyboard.press("down", cx);
    }
    assert_eq!(highlighted(cx).as_deref(), Some(wanted));
    by_keyboard.press("enter", cx);
    assert_eq!(by_keyboard.text("main.ts", cx), by_keys.text("main.ts", cx));
}

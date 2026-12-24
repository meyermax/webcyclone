//! What the window Structure and File Structure show and in which order, and the menu of a row (N37, NV-83, NV-84, NV-85,
//! NV-87, docs/decisions/0186).

use webcyclone_core::api::{languages::DocumentSymbol, text::Range};

use super::{
    super::{
        STRUCTURE_EXPAND_ALL, STRUCTURE_FIND_USAGES, STRUCTURE_IMPLEMENTATIONS, STRUCTURE_JUMP,
        STRUCTURE_OPTIONS, STRUCTURE_RENAME,
        file_structure::option_key,
        options::{BY_NAME, FIELDS, LIST_BY_NAME, NARROW, TO_SOURCE},
    },
    *,
};
use crate::{
    editor::code_view::menu::{MENU as OPTIONS, item_key},
    plugin::COLLAPSE_ALL,
    tool_windows::{action_key, menu_item_key, menu_key},
};

const SHOP: &str = "\
class Shop {
  private add() {}
  open() {}
  items = 1;
}
";

const SHOP_ROWS: [&str; 4] = ["Shop", "  add", "  open", "  items"];

fn shop() -> Vec<DocumentSymbol> {
    let symbol = |name: &str, kind, depth, line: u32, at: u32| DocumentSymbol {
        name: name.into(),
        detail: None,
        kind,
        depth,
        range: Range::new(
            Position::new(line, depth * 2),
            Position::new(if depth == 0 { 4 } else { line }, 1 + depth * 11),
        ),
        selection: Range::at(Position::new(line, at)),
    };
    vec![
        symbol("Shop", SymbolKind::Class, 0, 0, 6),
        symbol("add", SymbolKind::Method, 1, 1, 10),
        symbol("open", SymbolKind::Method, 1, 2, 2),
        symbol("items", SymbolKind::Property, 1, 3, 2),
    ]
}

/// The window with [`SHOP`] in front and these settings of the navigation.
fn window_of(settings: &str) -> (TestProject, Runtime<State>, Arc<SampleLanguage>) {
    let project = TestProject::new().file(MAIN, SHOP).file(OTHER, SHAPE);
    let project = project.settings(&format!("[navigation]\n{settings}\n"));
    let mut rt = start(State::opening(project.startup(), None));
    let language = provide(&rt, SHOP);
    language.says(|answers| {
        answers.symbols.insert(MAIN.into(), shop());
    });
    open_file(&mut rt, MAIN);
    (project, rt, language)
}

fn setting(rt: &Runtime<State>, key: &str) -> bool {
    let settings = &rt.state.project.as_ref().unwrap().settings;
    crate::editor::code_view::settings::is_on(settings, key)
}

/// NV-84: the menu of the button turns the order and the fields, by the mouse and by the keys; the window follows at once,
/// the settings keep it, and the focus is in the window again.
#[test]
fn n37_nv84_the_menu_sorts_and_hides_the_fields() {
    let (_project, mut rt, _language) = window_of("");
    show_structure(&mut rt, &SHOP_ROWS);
    let options = action_key(STRUCTURE, STRUCTURE_OPTIONS);
    let opens = |rt: &mut Runtime<State>| {
        click(rt, &options);
        wait_until(rt, "the menu is open", |s| {
            s.editor.parts.code_view.menu.is_some()
        });
        settle(rt, 2);
    };
    opens(&mut rt);
    let menu = rt.state.editor.parts.code_view.menu.as_ref().unwrap();
    let checked: Vec<bool> = menu.items().map(|item| item.is_checked).collect();
    assert_eq!(checked, [false, false, true, false, true], "as at first");
    click(&mut rt, &item_key(1));
    wait_for_rows(&mut rt, &["Shop", "  add", "  items", "  open"]);
    assert!(setting(&rt, BY_NAME));

    // By the keys: by visibility first, then by name.
    opens(&mut rt);
    press_keys(&mut rt, "down");
    press_keys(&mut rt, "enter");
    wait_for_rows(&mut rt, &["Shop", "  items", "  open", "  add"]);
    assert!(rt.state.shell.places.has_focus(STRUCTURE));

    opens(&mut rt);
    click(&mut rt, &item_key(2));
    wait_for_rows(&mut rt, &["Shop", "  open", "  add"]);
    assert!(!setting(&rt, FIELDS));

    opens(&mut rt);
    press_keys(&mut rt, "escape");
    settle(&mut rt, 40);
    assert!(rt.presented(OPTIONS).is_none());
    press_keys(&mut rt, "home");
    wait_for_selected(&mut rt, "Class:Shop");
}

/// NV-84: Collapse All leaves the top, Expand All brings every symbol back.
#[test]
fn n37_nv84_the_buttons_collapse_and_expand_all() {
    let (_project, mut rt, _language) = window_of("");
    show_structure(&mut rt, &SHOP_ROWS);
    click(&mut rt, &action_key(STRUCTURE, COLLAPSE_ALL));
    wait_for_rows(&mut rt, &["Shop"]);
    click(&mut rt, &action_key(STRUCTURE, STRUCTURE_EXPAND_ALL));
    wait_for_rows(&mut rt, &SHOP_ROWS);
}

/// NV-85: with Autoscroll to Source the caret goes to the symbol that a person selects, and the focus stays in the window.
#[test]
fn n37_nv85_the_caret_follows_the_selection_when_a_person_wants_it() {
    let (_project, mut rt, _language) = window_of("structure-autoscroll-to-source = true");
    assert!(setting(&rt, TO_SOURCE));
    show_structure(&mut rt, &SHOP_ROWS);
    wait_for_selected(&mut rt, "Class:Shop");
    press_keys(&mut rt, "down");
    press_keys(&mut rt, "down");
    wait_for_caret(&mut rt, 2, 2);
    assert!(rt.state.shell.places.has_focus(STRUCTURE));
    click(&mut rt, &row_key(STRUCTURE, "Class:Shop\0Property:items"));
    wait_for_caret(&mut rt, 3, 2);
    assert!(rt.state.shell.places.has_focus(STRUCTURE));
}

/// NV-85: without Autoscroll from Source the selection of the window stays while the caret moves.
#[test]
fn n37_nv85_the_selection_follows_the_caret_unless_a_person_does_not_want_it() {
    let (_project, mut rt, _language) = window_of("structure-autoscroll-from-source = false");
    show_structure(&mut rt, &SHOP_ROWS);
    click(&mut rt, &row_key(STRUCTURE, "Class:Shop\0Method:open"));
    wait_for_selected(&mut rt, "Method:open");
    to_the_editor(&mut rt);
    click_at(&mut rt, 3, 4);
    settle(&mut rt, 20);
    let selected = rt.state.tool_windows.selected_element(STRUCTURE);
    assert_eq!(selected.as_deref(), Some("Class:Shop\0Method:open"));
}

/// NV-87: the menu of a row does what the editor does at the name of its symbol; the keys do it for the selected row.
#[test]
fn n37_nv87_the_menu_of_a_row_is_about_its_symbol() {
    let (_project, mut rt, language) = window_of("");
    show_structure(&mut rt, &SHOP_ROWS);
    let open = row_key(STRUCTURE, "Class:Shop\0Method:open");
    let choose = |rt: &mut Runtime<State>, command: &str| {
        let (x, y) = rt.find(&open).expect("the row");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(rt, 6);
        assert!(rt.presented(&menu_key(STRUCTURE)).is_some());
        click(rt, &menu_item_key(STRUCTURE, command));
    };
    let is_asked = |rt: &mut Runtime<State>, question: &str| {
        wait_until(rt, question, |_| {
            language.asked().iter().any(|asked| asked == question)
        });
        language.forget_the_questions();
    };
    for (command, question) in [
        (STRUCTURE_FIND_USAGES, "locate src/main.ts 2:2 Usages"),
        (
            STRUCTURE_IMPLEMENTATIONS,
            "locate src/main.ts 2:2 Implementation",
        ),
        (STRUCTURE_RENAME, "prepare-rename src/main.ts 2:2"),
    ] {
        choose(&mut rt, command);
        is_asked(&mut rt, question);
        assert_eq!(caret(&rt), (MAIN.into(), 2, 2));
        press_keys(&mut rt, "escape");
        click_at(&mut rt, 0, 0);
    }
    choose(&mut rt, STRUCTURE_JUMP);
    wait_for_caret(&mut rt, 2, 2);
    assert!(!rt.state.shell.places.has_focus(STRUCTURE));

    to_the_window(&mut rt);
    press_keys(&mut rt, "up");
    wait_for_selected(&mut rt, "Method:add");
    press_keys(&mut rt, "alt-f7");
    is_asked(&mut rt, "locate src/main.ts 1:10 Usages");
    to_the_window(&mut rt);
    press_keys(&mut rt, "down");
    press_keys(&mut rt, "down");
    press_keys(&mut rt, "f4");
    wait_for_caret(&mut rt, 3, 2);
}

/// NV-83: the check boxes of File Structure sort the list and keep every symbol while a person types.
#[test]
fn n37_nv83_file_structure_is_sorted_and_keeps_all_when_a_person_wants_it() {
    let (_project, mut rt, _language) = window_of("");
    file_structure(&mut rt);
    let names = |rt: &Runtime<State>| -> Vec<String> {
        rows(rt).0.into_iter().map(|(_, name)| name).collect()
    };
    assert_eq!(names(&rt), ["Shop", "add", "open", "items"]);
    click(&mut rt, &option_key(LIST_BY_NAME));
    assert_eq!(names(&rt), ["Shop", "add", "items", "open"]);
    assert!(setting(&rt, LIST_BY_NAME));
    type_text(&mut rt, "ope");
    assert_eq!(names(&rt), ["Shop", "open"], "it narrows down");
    click(&mut rt, &option_key(NARROW));
    let all = ["Shop", "add", "items", "open"].map(str::to_owned);
    let (shown, selected) = rows(&rt);
    let shown: Vec<String> = shown.into_iter().map(|(_, name)| name).collect();
    assert_eq!((shown, selected), (all.to_vec(), Some("open".to_owned())));
    press_keys(&mut rt, "escape");
    file_structure(&mut rt);
    assert_eq!(names(&rt), all, "the next time too");
}

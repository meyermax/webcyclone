//! What the window Structure and File Structure show and in which order, and the menu of a row (N37, NV-83, NV-84, NV-85,
//! NV-87, docs/decisions/0186).

use webcyclone_core::api::{
    code_insight::{Member, Visibility},
    languages::{DocumentSymbol, Location},
    text::Range,
    vcs::FileState,
};

use super::{
    super::{
        STRUCTURE_BOOKMARK, STRUCTURE_EXPAND_ALL, STRUCTURE_FIND_USAGES, STRUCTURE_IMPLEMENTATIONS,
        STRUCTURE_JUMP, STRUCTURE_OPTIONS, STRUCTURE_RENAME,
        file_structure::option_key,
        options::{BY_NAME, FIELDS, INHERITED, LIST_BY_NAME, LIST_INHERITED, NARROW, TO_SOURCE},
    },
    *,
};
use crate::{
    editor::{
        code_view::menu::{self, MENU as OPTIONS, item_key},
        refactor::delete::MENTIONS_ID,
    },
    plugin::COLLAPSE_ALL,
    testing::{element, open_the_submenu_of, words_under_pointer},
    tool_windows::{action_key, menu_item_key, menu_key, status_color, submenu_key},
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
            // To the end of its line: the class to its bracket.
            Position::new(if depth == 0 { 4 } else { line }, 40),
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
        wait_until(rt, "the menu is open", |s| menu::opened(s).is_some());
        settle(rt, 2);
    };
    opens(&mut rt);
    let menu = menu::opened(&rt.state).unwrap();
    let checked: Vec<bool> = menu.items().map(|item| item.is_checked).collect();
    assert_eq!(
        checked,
        [false, false, true, false, false, false, true],
        "as at first"
    );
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
        let lines = rt.state.tool_windows.menu(STRUCTURE).expect("the menu");
        let submenu = |name: &str| submenu_key(STRUCTURE, name);
        open_the_submenu_of(rt, &lines, command, submenu);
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
    // The bookmark leaves the caret and the focus where they are; the same item takes it off.
    to_the_window(&mut rt);
    let is_marked = |rt: &mut Runtime<State>, expected: &[u32]| {
        wait_until(rt, &format!("bookmarks at {expected:?}"), |s| {
            let bookmarks = s.project.as_ref().unwrap().bookmarks.bookmarks.lock();
            let of_the_file = bookmarks.in_file(MAIN).into_iter();
            let lines: Vec<u32> = of_the_file.map(|it| it.line).collect();
            lines == expected
        });
        settle(rt, 2);
    };
    choose(&mut rt, STRUCTURE_BOOKMARK);
    is_marked(&mut rt, &[2]);
    assert_eq!(caret(&rt), (MAIN.into(), 0, 0));
    assert!(rt.state.shell.places.has_focus(STRUCTURE));
    press_keys(&mut rt, "f3");
    is_marked(&mut rt, &[]);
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

/// NV-87: Refactor This and Safe Delete are in the submenu Refactor and are about the name of the symbol.
#[test]
fn n37_nv87_the_refactorings_of_a_row() {
    let (_project, mut rt, _language) = window_of("");
    show_structure(&mut rt, &SHOP_ROWS);
    let (x, y) = rt
        .find(&row_key(STRUCTURE, "Class:Shop\0Method:open"))
        .expect("the row");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt, 6);
    let lines = rt.state.tool_windows.menu(STRUCTURE).expect("the menu");
    let shown = crate::testing::shown_in_menu(&lines);
    assert!(
        shown.contains(&"Refactor ▸ This…, Rename…, Safe Delete…".to_owned()),
        "{shown:?}"
    );
    assert!(shown.contains(&"Run Test (off)".to_owned()), "{shown:?}");
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);
    for (keys, line) in [("ctrl-t", 2), ("cmd-delete", 2)] {
        // The keys of the window hide it when it has the focus.
        to_the_editor(&mut rt);
        click_at(&mut rt, 0, 0);
        to_the_window(&mut rt);
        click(&mut rt, &row_key(STRUCTURE, "Class:Shop\0Method:open"));
        wait_for_selected(&mut rt, "Method:open");
        press_keys(&mut rt, keys);
        wait_for_caret(&mut rt, line, 2);
        assert!(!rt.state.shell.places.has_focus(STRUCTURE), "{keys}");
        let asks = rt.presented(MENTIONS_ID).is_some();
        assert_eq!(asks, keys == "cmd-delete", "the question of Safe Delete");
        press_keys(&mut rt, "escape");
        settle(&mut rt, 2);
    }
}

/// NV-86: the rows of the window and of File Structure have the color of version control when the lines of their symbols
/// changed, a lock when not everybody sees the symbol, and the declaration for a pointer over them.
#[test]
fn n37_nv86_a_row_has_its_state_its_lock_and_its_declaration() {
    let (_project, mut rt, _language) = window_of("");
    show_structure(&mut rt, &SHOP_ROWS);
    rt.update(|s, _| {
        let id = s.editor.front.unwrap();
        let changes = &mut s.editor.tab_mut(id).unwrap().changes;
        // Without the line of `open`.
        changes.put_base("class Shop {\n  private add() {}\n  items = 1;\n}\n");
    });
    // An edit compares the text with its base.
    to_the_editor(&mut rt);
    click_at(&mut rt, 0, 12);
    type_text(&mut rt, " ");
    wait_until(&mut rt, "the marks of the changes", |s| {
        s.editor.front().unwrap().changes.groups().len() == 2
    });
    settle(&mut rt, 3);

    let of = |name: &str| match name {
        "Shop" => row_key(STRUCTURE, "Class:Shop"),
        "items" => row_key(STRUCTURE, "Class:Shop\0Property:items"),
        name => row_key(STRUCTURE, &format!("Class:Shop\0Method:{name}")),
    };
    let look = rt.state.look.clone();
    let color = |state| Some(status_color(state, &look));
    let plain = element(&rt, &format!("{}/label", of("add"))).text_color;
    for (name, expected, said) in [
        ("Shop", color(FileState::Modified), "Modified"),
        ("open", color(FileState::Added), "Added"),
        ("add", plain, ""),
        ("items", plain, ""),
    ] {
        let label = element(&rt, &format!("{}/label", of(name)));
        assert_eq!(label.text_color, expected, "{name}");
        let words = element_text(&rt, &of(name)).unwrap_or_default();
        assert!(words.contains(said), "{name}: {words}");
        let lock = rt.presented(&format!("{}/lock", of(name)));
        assert_eq!(lock.is_some(), name == "add", "{name}");
    }
    assert!(plain != color(FileState::Added) && plain != color(FileState::Modified));
    let words = words_under_pointer(&mut rt, &of("add"));
    assert!(words.iter().any(|it| it == "private add()"), "{words:?}");

    // A palette opens over the window: the pointer is no more over the row.
    file_structure(&mut rt);
    let name = |index: usize| format!("palette-row-{index}-name");
    let colors: Vec<_> = (0..4)
        .map(|index| element(&rt, &name(index)).text_color)
        .collect();
    let plain = colors[1];
    assert_eq!(
        colors,
        [
            color(FileState::Modified),
            plain,
            color(FileState::Added),
            plain
        ]
    );
    assert!(plain != colors[0] && plain != colors[2]);
    let locks = (0..4).map(|index| rt.presented(&format!("palette-row-{index}-lock")).is_some());
    assert_eq!(locks.collect::<Vec<_>>(), [false, true, false, false]);
    let words = words_under_pointer(&mut rt, "palette-row-2");
    assert!(words.iter().any(|it| it == "open()"), "{words:?}");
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

/// What [`SHOP`] has from two types of [`OTHER`].
fn from_above(language: &SampleLanguage) {
    let member = |name: &str, of_type: &str, visibility, line| Member {
        name: name.into(),
        kind: SymbolKind::Method,
        location: Location {
            path: OTHER.into(),
            range: Range::at(Position::new(line, 2)),
        },
        of_type: of_type.into(),
        visibility,
        is_static: false,
        is_abstract: false,
        signature: format!("{name}(): void"),
    };
    language.says(|answers| {
        answers.inherited = vec![
            member("close", "Place", Visibility::Public, 2),
            member("count", "Base", Visibility::Protected, 0),
        ];
    });
}

/// NV-84: the window has what a class gets from above when a person wants it, after its own members or under the types that
/// declare them; Enter goes to the file of the type. An edit takes them away for no moment.
#[test]
fn n37_nv84_the_members_from_above_are_in_the_window() {
    let (_project, mut rt, language) = window_of("");
    from_above(&language);
    show_structure(&mut rt, &SHOP_ROWS);
    assert!(
        !language
            .asked()
            .iter()
            .any(|asked| asked.starts_with("inherited "))
    );
    let turn = |rt: &mut Runtime<State>, item: usize| {
        click(rt, &action_key(STRUCTURE, STRUCTURE_OPTIONS));
        wait_until(rt, "the menu is open", |s| menu::opened(s).is_some());
        settle(rt, 2);
        click(rt, &item_key(item));
    };
    turn(&mut rt, 3);
    let own = ["Shop", "  add", "  open", "  items"];
    let all = [&own[..], &["  close", "  count"]].concat();
    wait_for_rows(&mut rt, &all);
    assert!(setting(&rt, INHERITED));

    // The answers of the next text are kept back: the rows stay.
    language.hold();
    to_the_editor(&mut rt);
    type_text(&mut rt, " ");
    settle(&mut rt, 40);
    assert_eq!(rt.state.tool_windows.rows(STRUCTURE), all);
    language.release();
    settle(&mut rt, 40);
    assert_eq!(rt.state.tool_windows.rows(STRUCTURE), all);

    turn(&mut rt, 4);
    let grouped = ["  Place", "    close", "  Base", "    count"];
    wait_for_rows(&mut rt, &[&own[..], &grouped].concat());
    click(
        &mut rt,
        &row_key(STRUCTURE, "Class:Shop\0Class:Place\0Method:close"),
    );
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "the file of the type is in front", |s| {
        s.editor.front().is_some_and(|tab| tab.name == OTHER)
    });
    settle(&mut rt, 2);
    assert_eq!(caret(&rt), (OTHER.into(), 2, 2));
}

/// NV-83: the keys of File Structure bring the members from above while it is open, and take them away again; the check
/// box says so, and the next time it opens with them.
#[test]
fn n37_nv83_the_keys_of_file_structure_bring_the_members_from_above() {
    let (_project, mut rt, language) = window_of("");
    from_above(&language);
    file_structure(&mut rt);
    let names = |s: &State| palettes::labels(s);
    let own = ["Shop", "add", "open", "items"].map(str::to_owned).to_vec();
    let all = ["Shop", "add", "open", "items", "close", "count"];
    let all = all.map(str::to_owned).to_vec();
    assert_eq!(names(&rt.state), own);
    press_keys(&mut rt, "cmd-f12");
    wait_until(&mut rt, "the members from above", |s| names(s) == all);
    assert!(setting(&rt, LIST_INHERITED));
    let palette = rt.state.palettes.open.as_ref().unwrap();
    assert_eq!(palette.rows[4].detail.as_deref(), Some("Place"));
    press_keys(&mut rt, "cmd-f12");
    wait_until(&mut rt, "its own members", |s| names(s) == own);
    press_keys(&mut rt, "cmd-f12");
    wait_until(&mut rt, "the members from above", |s| names(s) == all);
    press_keys(&mut rt, "escape");
    file_structure(&mut rt);
    wait_until(&mut rt, "the next time too", |s| names(s) == all);
    type_text(&mut rt, "count");
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "the file of the type is in front", |s| {
        s.editor.front().is_some_and(|tab| tab.name == OTHER)
    });
    settle(&mut rt, 2);
    assert_eq!(caret(&rt), (OTHER.into(), 0, 2));
}

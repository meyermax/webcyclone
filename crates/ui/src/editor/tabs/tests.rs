//! The tests of the tabs of the editors in the window (the station E1 of stage E, docs/decisions/0176), on `rune::Runtime`
//! without a window. Their names begin with the number of the task.

use std::fs;

use rune::{Key, Mods, PhysicalInput, PointerButton, Runtime};
use webcyclone_core::{
    ContextKeys, SettingsLayer,
    api::{commands::Argument, settings::Settings as _, values::Value},
    command_order,
    documents::editorconfig::EditorConfigs,
    with_command_order,
};

use super::{
    drag::{GAP_KEY, SPLIT_KEY},
    looks,
    menu::Shown,
    overlay::{MENU, SUBMENU, TYPED, item_key, submenu_key},
    pins, placement,
    popup::Line,
    preview, room,
};
use crate::{
    editor::{
        bring_to_front,
        closing::ask_to_close,
        parts, plugin,
        requests::Where,
        splits::{
            commands::{SPLIT_DOWN, SPLIT_RIGHT},
            tabs::place,
            view::group_key,
        },
        tests::{done, front_text, id_of, open, press, run, typed, window},
        view::{close_key, scroll_key, tab_icon_key, tab_key},
    },
    menus,
    projects::run_bound,
    shell::{places::SIDES, title_bar::home_relative},
    testing::{
        TestProject, click, element, element_text, open_the_submenu_of, rect, register_sample,
        sample_views, settle, wait_until, words_under_pointer,
    },
    view_modes,
    window::State,
};

/// What the tab of a document shows: its name with the marks in front of it.
fn shown(rt: &Runtime<State>, name: &str) -> String {
    let tab = element(rt, &tab_key(id_of(rt, name)));
    let elements = rt.elements().into_iter();
    let mut texts = elements.filter(|it| it.path.starts_with(&tab.path));
    texts.find_map(|it| it.text).expect("the name").to_string()
}

/// ED-06: two files that are called the same have their folders beside the names, and only they; when one of them closes,
/// the other one is called as before.
#[test]
fn e3_the_tabs_of_files_with_one_name_show_their_folders() {
    let project = TestProject::new()
        .file("src/a/index.ts", "a\n")
        .file("src/b/index.ts", "b\n")
        .file("src/main.ts", "m\n");
    let mut rt = window(&project);
    open(&mut rt, "src/a/index.ts");
    open(&mut rt, "src/main.ts");
    assert_eq!(shown(&rt, "src/a/index.ts"), "index.ts");
    open(&mut rt, "src/b/index.ts");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt, "src/a/index.ts"), "a/index.ts");
    assert_eq!(shown(&rt, "src/b/index.ts"), "b/index.ts");
    assert_eq!(shown(&rt, "src/main.ts"), "main.ts");
    // The button that closes it says which one it closes.
    let close = close_key(id_of(&rt, "src/a/index.ts"));
    let close = element_text(&rt, &close).expect("the button");
    assert!(close.contains("a/index.ts"), "{close}");

    let second = id_of(&rt, "src/b/index.ts");
    rt.update(|s, _| crate::editor::ask_to_close(&mut s.editor, second));
    settle(&mut rt, 2);
    assert_eq!(shown(&rt, "src/a/index.ts"), "index.ts");
}

/// ED-06: a tab under the pointer says the whole path of its file; over its cross there is only what the cross does.
#[test]
fn e3_a_tab_under_the_pointer_shows_the_path_of_its_file() {
    let project = TestProject::new().file("src/a/index.ts", "a\n");
    let mut rt = window(&project);
    open(&mut rt, "src/a/index.ts");
    let tab = rt.state.editor.front().expect("a tab");
    let (id, path) = (tab.id, home_relative(&tab.file));
    assert!(path.ends_with("/src/a/index.ts"), "{path}");
    let words = words_under_pointer(&mut rt, &tab_icon_key(id));
    assert!(words.contains(&path), "{words:?}");
    let words = words_under_pointer(&mut rt, &close_key(id));
    assert!(words.contains(&"Close the tab".into()), "{words:?}");
    assert!(!words.contains(&path), "{words:?}");
}

/// A window with the files open in this order, the last one in front.
fn with_tabs(project: &TestProject, names: &[&str]) -> Runtime<State> {
    let mut rt = window(project);
    wait_until(&mut rt, "the settings are read", |s| {
        let project = s.project.as_ref();
        project.is_some_and(|project| project.configuration_read.is_closed())
    });
    for name in names {
        open(&mut rt, name);
    }
    settle(&mut rt, 2);
    rt
}

/// A project with these files, a line in each.
fn files(names: &[&str]) -> TestProject {
    let names = names.iter();
    names.fold(TestProject::new(), |project, name| {
        project.file(name, "text\n")
    })
}

fn click_tab(rt: &mut Runtime<State>, name: &str) {
    let key = tab_key(id_of(rt, name));
    click(rt, &key);
}

/// The names of the documents in the order of the bar.
fn names(rt: &Runtime<State>) -> Vec<String> {
    let editor = &rt.state.editor;
    let tabs = editor.order().into_iter();
    tabs.filter_map(|id| Some(editor.tab(id)?.name.clone()))
        .collect()
}

fn front(rt: &Runtime<State>) -> &str {
    &rt.state.editor.front().expect("a tab in front").name
}

/// The right button on the tab of a document, and the items of its menu.
fn menu_of(rt: &mut Runtime<State>, name: &str) -> Vec<String> {
    let (x, y) = rt.find(&tab_key(id_of(rt, name))).expect("the tab");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt, 2);
    titles(&menu_lines(rt))
}

/// The lines of the menu that is open.
fn menu_lines(rt: &Runtime<State>) -> Vec<menus::Line> {
    match rt
        .state
        .editor
        .parts
        .tabs
        .open
        .as_ref()
        .map(|open| &open.shown)
    {
        Some(Shown::Menu(menu)) => menu.lines().to_vec(),
        _ => panic!("no menu"),
    }
}

/// Where the keys are in the menu that is open.
fn menu_place(rt: &Runtime<State>) -> menus::Place {
    let open = rt.state.editor.parts.tabs.open.as_ref();
    match open.map(|open| &open.shown) {
        Some(Shown::Menu(menu)) => menu.place().clone(),
        _ => panic!("no menu"),
    }
}

/// The titles with the keys at their right; a submenu has its items after `▸`.
fn titles(lines: &[menus::Line]) -> Vec<String> {
    let lines = lines.iter().map(|line| match line {
        menus::Line::Separator => "—".to_owned(),
        menus::Line::Item(item) => match (&item.keys, item.is_available) {
            (_, false) => format!("{} (off)", item.title),
            (Some(keys), true) => format!("{} {keys}", item.title),
            (None, true) => item.title.clone(),
        },
        menus::Line::Submenu { title, lines, .. } => {
            format!("{title} ▸ {}", titles(lines).join(", "))
        }
    });
    lines.collect()
}

fn choose(rt: &mut Runtime<State>, name: &str, item: &str) {
    menu_of(rt, name);
    let lines = menu_lines(rt);
    open_the_submenu_of(rt, &lines, item, submenu_key);
    click(rt, &item_key(item));
    settle(rt, 2);
}

/// ED-02: the right button opens the menu of the tab under the pointer; the tab does not come to the front. What would do
/// nothing is not in it: nothing is at the left of the first tab, the tree and the terminal are not in this build.
#[test]
fn e2_the_right_button_opens_the_menu_of_the_tab_under_the_pointer() {
    let project = files(&["src/a.ts", "b.ts", "c.ts"]);
    let mut rt = with_tabs(&project, &["src/a.ts", "b.ts", "c.ts"]);
    let of_the_first = [
        "Close ⌘W",
        "Close Other Tabs",
        "Close All Tabs",
        "Close Unmodified Tabs",
        "Close Tabs to the Right",
        "—",
        "Copy Path/Reference ▸ Copy Path, Copy Path From Project Root",
        "—",
        "Split Right",
        "Split and Move Right",
        "Split Down",
        "Split and Move Down",
        "—",
        "Pin Tab",
        "—",
        "Reopen Closed Tab",
        "—",
        "Open In ▸ Reveal in Finder, Associated Application, File Path… ⌥⌘F12, GitHub or GitLab",
    ];
    assert_eq!(menu_of(&mut rt, "src/a.ts"), of_the_first);
    assert_eq!(front(&rt), "c.ts");
    let drawn = element_text(&rt, MENU).expect("the menu is drawn");
    assert!(drawn.contains("Close Tabs to the Right"), "{drawn}");
    assert!(drawn.contains("\"menu\""), "{drawn}");
}

/// ED-02: Escape and a press elsewhere close the menu, and the next key is typed in the text again; the arrows and Enter
/// choose an item.
#[test]
fn e2_the_keys_of_the_menu_do_not_reach_the_text() {
    let project = files(&["a.ts", "b.ts"]);
    let mut rt = with_tabs(&project, &["a.ts", "b.ts"]);
    menu_of(&mut rt, "a.ts");
    typed(&mut rt, "x");
    assert_eq!(front_text(&rt), "text\n", "the menu has the keys");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt, 2);
    assert!(rt.find(MENU).is_none());
    typed(&mut rt, "1");
    assert_eq!(front_text(&rt), "1text\n");

    // Nobody had the focus: the text in front gets it.
    rt.update(|s, _| {
        let front = s.editor.front_mut().expect("a document in front");
        front.edit.focused = false;
    });
    settle(&mut rt, 2);
    typed(&mut rt, "2");
    assert_eq!(front_text(&rt), "1text\n", "nothing has the focus");
    menu_of(&mut rt, "a.ts");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt, 2);
    typed(&mut rt, "2");
    assert_eq!(front_text(&rt), "12text\n");

    // The menu covers what is at the right of the pointer.
    menu_of(&mut rt, "b.ts");
    let (x, y) = rt.find(&tab_key(id_of(&rt, "a.ts"))).expect("the tab");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt, 2);
    assert!(rt.find(MENU).is_none());

    menu_of(&mut rt, "a.ts");
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt, 2);
    assert_eq!(names(&rt), ["b.ts"], "Close is the first item");
    assert!(rt.find(MENU).is_none());
}

/// U8 (docs/decisions/0189): the submenu of the menu of a tab stands beside its line and has the same keys. A press in it is
/// not one beside the menu, which closes both and does not reach what is under it.
#[test]
fn u8_the_menu_of_a_tab_has_a_submenu() {
    let project = files(&["src/a.ts", "b.ts"]);
    let mut rt = with_tabs(&project, &["src/a.ts", "b.ts"]);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    menu_of(&mut rt, "src/a.ts");
    let line = submenu_key("copy-path");
    let at = menu_lines(&rt)
        .iter()
        .position(|line| matches!(line, menus::Line::Submenu { name, .. } if name == "copy-path"));
    let at = at.expect("the submenu");
    while menu_place(&rt).at != Some(at) {
        press(&mut rt, Key::Down, Mods::NONE);
    }
    press(&mut rt, Key::Right, Mods::NONE);
    assert_eq!(menu_place(&rt).open, [at]);
    settle(&mut rt, 2);
    assert!(rt.find(SUBMENU).is_some(), "the submenu is drawn");
    let (beside, submenu) = (rect(&rt, &line), rect(&rt, SUBMENU));
    assert!(
        submenu[0] >= beside[0] + beside[2],
        "{submenu:?} {beside:?}"
    );
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt, 2);
    assert!(rt.find(SUBMENU).is_none() && rt.find(MENU).is_some());
    press(&mut rt, Key::Enter, Mods::NONE);
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt, 2);
    let copied = clipboard.text().map(|text| text.to_string());
    assert_eq!(copied.as_deref(), Some("src/a.ts"));
    assert!(rt.find(MENU).is_none());
    typed(&mut rt, "1");
    assert_eq!(front_text(&rt), "1text\n", "the text has the focus again");

    menu_of(&mut rt, "b.ts");
    let lines = menu_lines(&rt);
    open_the_submenu_of(&mut rt, &lines, "copy-path", submenu_key);
    assert!(rt.find(SUBMENU).is_some());
    let (x, y) = rt.find(&tab_key(id_of(&rt, "src/a.ts"))).expect("the tab");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt, 2);
    assert!(rt.find(MENU).is_none() && rt.find(SUBMENU).is_none());
    assert_eq!(front(&rt), "b.ts", "the press was the menu's");
}

/// ED-02: the paths of the file go to the clipboard, the absolute one and the one from the root of the project.
#[test]
fn e2_the_menu_copies_the_paths_of_the_file() {
    let project = files(&["src/a.ts", "b.ts"]);
    let mut rt = with_tabs(&project, &["src/a.ts", "b.ts"]);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let file = rt
        .state
        .editor
        .named("src/a.ts")
        .expect("a tab")
        .file
        .clone();
    let copied = || clipboard.text().map(|text| text.to_string());
    choose(&mut rt, "src/a.ts", "copy-path");
    assert_eq!(copied(), Some(file.display().to_string()));
    choose(&mut rt, "src/a.ts", "copy-relative-path");
    assert_eq!(copied(), Some("src/a.ts".to_owned()));
}

/// ED-02: Reveal in Finder shows the file of the tab; the file of a tab that is gone from the disk cannot be shown, and
/// the item is gray.
#[test]
fn e2_the_menu_shows_the_file_in_the_finder_while_it_is_there() {
    let project = files(&["src/a.ts", "b.ts"]);
    let mut rt = with_tabs(&project, &["src/a.ts", "b.ts"]);
    choose(&mut rt, "src/a.ts", "reveal");
    let shown = |project: &TestProject| {
        let shown = project.revealed();
        shown.first().is_some_and(|file| file.ends_with("src/a.ts"))
    };
    wait_until(&mut rt, "the file is shown", |_| shown(&project));

    fs::remove_file(project.root().join("b.ts")).unwrap();
    wait_until(&mut rt, "the file is gone", |s| {
        s.editor.named("b.ts").is_some_and(|tab| tab.is_deleted())
    });
    let menu = menu_of(&mut rt, "b.ts");
    assert!(
        menu.last().unwrap().contains("▸ Reveal in Finder (off),"),
        "{menu:?}"
    );
}

/// ED-02: Reopen Closed Tab opens the one that closed last.
#[test]
fn e2_the_menu_opens_the_closed_tab_again() {
    let project = files(&["a.ts", "b.ts"]);
    let mut rt = with_tabs(&project, &["a.ts", "b.ts"]);
    choose(&mut rt, "a.ts", "close");
    assert_eq!(names(&rt), ["b.ts"]);
    choose(&mut rt, "b.ts", "reopen");
    assert!(rt.find(MENU).is_none(), "the item was chosen");
    wait_until(&mut rt, "the tab is open again", |s| {
        s.editor.named("a.ts").is_some()
    });
}

/// ED-03, ED-04: the items close the tabs counted from the one the menu is of, and that one is in front when the one that
/// was there is gone.
#[test]
fn e2_the_items_close_the_tabs_around_the_one_of_the_menu() {
    let all = ["a.ts", "b.ts", "c.ts", "d.ts"];
    let project = files(&all);
    let mut rt = with_tabs(&project, &all);
    choose(&mut rt, "c.ts", "close-left");
    assert_eq!(names(&rt), ["c.ts", "d.ts"]);
    assert_eq!(front(&rt), "d.ts", "it did not close");
    choose(&mut rt, "c.ts", "close-right");
    assert_eq!((names(&rt), front(&rt)), (vec!["c.ts".to_owned()], "c.ts"));

    let mut rt = with_tabs(&project, &all);
    choose(&mut rt, "b.ts", "close-others");
    assert_eq!((names(&rt), front(&rt)), (vec!["b.ts".to_owned()], "b.ts"));
    typed(&mut rt, "1");
    assert_eq!(front_text(&rt), "1text\n", "the text has the focus");
    choose(&mut rt, "b.ts", "close-all");
    wait_until(&mut rt, "every tab is closed", |s| s.editor.tabs.is_empty());
    let saved = fs::read_to_string(project.root().join("b.ts")).unwrap();
    assert_eq!(saved, "1text\n");
}

/// ED-03, ED-04: the commands count from the tab in front.
#[test]
fn e2_the_commands_close_the_tabs_around_the_one_in_front() {
    let all = ["a.ts", "b.ts", "c.ts", "d.ts"];
    for (command, left) in [
        (parts::tabs::CLOSE_ALL_TABS, &[][..]),
        (
            parts::tabs::CLOSE_TABS_TO_THE_LEFT,
            &["b.ts", "c.ts", "d.ts"],
        ),
        (parts::tabs::CLOSE_TABS_TO_THE_RIGHT, &["a.ts", "b.ts"]),
        (crate::editor::plugin::CLOSE_OTHER_TABS, &["b.ts"]),
    ] {
        let project = files(&all);
        let mut rt = with_tabs(&project, &all);
        click_tab(&mut rt, "b.ts");
        run(&rt, command, Vec::new());
        wait_until(&mut rt, command, |s| s.editor.tabs.len() == left.len());
        assert_eq!(names(&rt), left, "{command}");
    }
}

/// ED-04, E22, E57: the read-only tabs are the ones of libraries and of files that may not be written; without any the
/// menu has no item for them.
#[test]
fn e2_the_read_only_tabs_close_together() {
    const LIBRARY: &str = "node_modules/lib/index.js";
    let title = "Close All Read-Only Tabs".to_owned();
    let project = files(&["a.ts", "b.ts", LIBRARY]);
    let file = project.root().join("b.ts");
    let mut permissions = fs::metadata(&file).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&file, permissions).unwrap();
    let mut rt = with_tabs(&project, &["a.ts"]);
    assert!(!menu_of(&mut rt, "a.ts").contains(&title));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt, 2);
    let opens_both = |rt: &mut Runtime<State>| {
        open(rt, LIBRARY);
        open(rt, "b.ts");
        wait_until(rt, "the lock", |s| s.editor.parts.kinds.locked.has("b.ts"));
        settle(rt, 2);
        assert_eq!(names(rt).len(), 3);
    };
    opens_both(&mut rt);
    assert!(menu_of(&mut rt, "a.ts").contains(&title));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt, 2);
    choose(&mut rt, "a.ts", "close-read-only");
    assert_eq!(names(&rt), ["a.ts"]);
    opens_both(&mut rt);
    done(&mut rt, parts::tabs::CLOSE_READ_ONLY_TABS);
    assert_eq!(names(&rt), ["a.ts"]);
}

/// ED-04: the tabs whose text has changes stay when the unmodified ones close; the one the menu is of comes to the front,
/// not the one beside the tab that was there.
#[test]
fn e2_the_unmodified_tabs_close_and_the_changed_ones_stay() {
    let project = files(&["a.ts", "b.ts", "c.ts"]).settings("[editor]\nautosave = false\n");
    let mut rt = with_tabs(&project, &["a.ts", "b.ts", "c.ts"]);
    for name in ["b.ts", "c.ts"] {
        click_tab(&mut rt, name);
        typed(&mut rt, "1");
        settle(&mut rt, 1);
    }
    click_tab(&mut rt, "a.ts");
    settle(&mut rt, 1);
    choose(&mut rt, "c.ts", "close-unmodified");
    assert_eq!(
        (names(&rt), front(&rt)),
        (vec!["b.ts".to_owned(), "c.ts".to_owned()], "c.ts")
    );
    assert!(rt.state.editor.closing.is_none(), "nothing to ask");
}

/// ED-03, ED-5: when several tabs with changes close, the person is asked about each in its turn; Cancel keeps that one and
/// the ones after it. The tabs without changes are gone before the first question.
#[test]
fn e2_the_person_is_asked_about_one_tab_after_another() {
    let all = ["a.ts", "b.ts", "c.ts", "d.ts"];
    let project = files(&all).settings("[editor]\nautosave = false\n");
    let mut rt = with_tabs(&project, &all);
    for name in ["a.ts", "b.ts", "c.ts"] {
        click_tab(&mut rt, name);
        typed(&mut rt, "1");
        settle(&mut rt, 1);
    }
    let asked = |rt: &Runtime<State>| {
        let editor = &rt.state.editor;
        let asked = editor.closing.and_then(|id| editor.tab(id));
        asked.map(|tab| tab.name.clone())
    };
    choose(&mut rt, "a.ts", "close-all");
    assert_eq!(names(&rt), ["a.ts", "b.ts", "c.ts"]);
    assert_eq!(asked(&rt).as_deref(), Some("a.ts"));
    click(&mut rt, "editor-discard");
    settle(&mut rt, 2);
    assert_eq!(names(&rt), ["b.ts", "c.ts"]);
    assert_eq!(asked(&rt).as_deref(), Some("b.ts"));
    click(&mut rt, "editor-keep-open");
    settle(&mut rt, 2);
    assert_eq!(asked(&rt), None);
    assert_eq!(names(&rt), ["b.ts", "c.ts"]);

    // The answer to a question about one tab does not go on with the ones that were kept.
    choose(&mut rt, "b.ts", "close");
    click(&mut rt, "editor-discard");
    settle(&mut rt, 2);
    assert_eq!((names(&rt), asked(&rt)), (vec!["c.ts".to_owned()], None));
}

/// ED-02: the menu goes when its tab does, as an agent may close it.
#[test]
fn e2_the_menu_goes_with_its_tab() {
    let project = files(&["a.ts", "b.ts"]);
    let mut rt = with_tabs(&project, &["a.ts", "b.ts"]);
    menu_of(&mut rt, "a.ts");
    let id = id_of(&rt, "a.ts");
    rt.update(|s, _| crate::editor::ask_to_close(&mut s.editor, id));
    settle(&mut rt, 2);
    assert!(rt.find(MENU).is_none());
}

/// More tabs than the bar has room for: `file-01.ts` … `file-20.ts`.
fn many() -> Vec<String> {
    (1..=20).map(|at| format!("file-{at:02}.ts")).collect()
}

/// More tabs than the bar has room for, without a limit; `settings`: of the table `editor`.
fn with_many_tabs(settings: &str) -> (TestProject, Runtime<State>) {
    let names = many();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let settings = format!("[editor]\ntabs-limit = 0\n{settings}");
    let project = files(&names).file("a.ts", "text\n").settings(&settings);
    let mut rt = with_tabs(&project, &names);
    settle(&mut rt, 60);
    (project, rt)
}

/// Whether a tab is in sight from side to side.
fn is_in_sight(rt: &Runtime<State>, name: &str) -> bool {
    let tab = element(rt, &tab_key(id_of(rt, name))).rect;
    let row = element(rt, &room::row_key(0)).rect;
    tab[0] > row[0] - 1. && tab[0] + tab[2] < row[0] + row[2] + 1.
}

/// The same of the tab in front of a bar.
fn is_the_front_in_sight(rt: &Runtime<State>, bar: room::Bar) -> bool {
    let layout = rt.state.editor.parts.splits.layout();
    let front = layout.group(bar).and_then(|group| group.front());
    let tab = element(rt, &tab_key(front.expect("a tab in front"))).rect;
    let row = element(rt, &room::row_key(bar)).rect;
    tab[0] > row[0] - 1. && tab[0] + tab[2] < row[0] + row[2] + 1.
}

/// The titles in the open list.
fn listed(rt: &Runtime<State>) -> Vec<String> {
    let open = rt.state.editor.parts.tabs.open.as_ref();
    let Some(Shown::List(list)) = open.map(|open| &open.shown) else {
        panic!("no list");
    };
    let titles = list.shown().filter_map(|(_, line)| match line {
        Line::Separator => None,
        Line::Item(item) => Some(item.title.clone()),
    });
    titles.collect()
}

/// ED-01: the tab in front is in sight, and the button lists exactly the tabs that are not; the one that is chosen comes
/// to the front and into sight.
#[test]
fn e1_the_tabs_out_of_sight_are_in_the_list_of_the_button() {
    let (_project, mut rt) = with_many_tabs("");
    assert!(is_in_sight(&rt, "file-20.ts"), "it is in front");
    let hidden: Vec<String> = many()
        .into_iter()
        .filter(|name| !is_in_sight(&rt, name))
        .collect();
    assert!((2..19).contains(&hidden.len()), "{hidden:?}");
    click(&mut rt, &room::button_key(0));
    settle(&mut rt, 2);
    assert_eq!(listed(&rt), hidden);
    let drawn = element_text(&rt, MENU).expect("the list is drawn");
    assert!(drawn.contains("Show Hidden Tabs"), "{drawn}");

    let first = id_of(&rt, "file-01.ts");
    click(&mut rt, &item_key(&format!("show-{first}")));
    settle(&mut rt, 60);
    assert!(rt.find(MENU).is_none());
    assert_eq!(front(&rt), "file-01.ts");
    assert!(is_in_sight(&rt, "file-01.ts"));
    assert!(!is_in_sight(&rt, "file-20.ts"));
    typed(&mut rt, "1");
    assert_eq!(front_text(&rt), "1text\n", "the text has the focus");
}

/// ED-01: typing in the list finds a tab, Enter brings it to the front; the command opens the list as the button does.
#[test]
fn e1_typing_in_the_list_finds_a_tab() {
    let (_project, mut rt) = with_many_tabs("");
    run(&rt, parts::tabs::SHOW_HIDDEN_TABS, Vec::new());
    wait_until(&mut rt, "the list is open", |s| {
        s.editor.parts.tabs.open.is_some()
    });
    settle(&mut rt, 2);
    assert!(rt.find(TYPED).is_none());
    typed(&mut rt, "02");
    settle(&mut rt, 1);
    assert_eq!(listed(&rt), ["file-02.ts"]);
    assert!(rt.find(TYPED).is_some(), "what was typed is shown");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt, 2);
    assert_eq!(front(&rt), "file-02.ts");
    assert_eq!(front_text(&rt), "text\n", "nothing was typed in a text");
}

/// ED-01: the menu Window of the program opens the list too: it runs the command without the context of an editor.
#[test]
fn e1_the_menu_of_the_program_opens_the_list() {
    let (_project, mut rt) = with_many_tabs("");
    rt.update(|s, tx| {
        run_bound(
            s,
            parts::tabs::SHOW_HIDDEN_TABS,
            &ContextKeys::default(),
            tx,
        );
    });
    wait_until(&mut rt, "the list is open", |s| {
        s.editor.parts.tabs.open.is_some()
    });
    assert!(listed(&rt).contains(&"file-01.ts".to_owned()));
}

/// ED-01: the button is there only while the tabs do not fit.
#[test]
fn e1_the_button_goes_when_the_tabs_fit() {
    let (_project, mut rt) = with_many_tabs("");
    assert!(rt.find(&room::button_key(0)).is_some());
    choose(&mut rt, "file-20.ts", "close-others");
    settle(&mut rt, 4);
    assert_eq!(names(&rt), ["file-20.ts"]);
    assert!(rt.find(&room::button_key(0)).is_none());
    done(&mut rt, parts::tabs::SHOW_HIDDEN_TABS);
    assert!(rt.find(MENU).is_none(), "nothing is hidden");
}

/// ED-01, E26: each split has a button of its own, which lists the tabs of its bar, also when the person works in the
/// other one; the command is about the split where they work, the tab that is chosen comes to the front of its own.
#[test]
fn e1_each_split_lists_its_own_hidden_tabs() {
    let (_project, mut rt) = with_many_tabs("");
    let first = rt.state.editor.parts.splits.layout().current().id;
    done(&mut rt, SPLIT_RIGHT);
    settle(&mut rt, 60);
    let second = rt.state.editor.parts.splits.layout().current().id;
    assert_ne!(first, second);
    assert!(rt.find(&room::button_key(second)).is_none(), "one tab fits");
    assert!(is_the_front_in_sight(&rt, first), "of the narrower split");
    done(&mut rt, parts::tabs::SHOW_HIDDEN_TABS);
    assert!(
        rt.find(MENU).is_none(),
        "nothing is hidden where the person works"
    );

    click(&mut rt, &room::button_key(first));
    settle(&mut rt, 2);
    assert!(listed(&rt).contains(&"file-01.ts".to_owned()));
    let chosen = id_of(&rt, "file-01.ts");
    click(&mut rt, &item_key(&format!("show-{chosen}")));
    settle(&mut rt, 60);
    let layout = rt.state.editor.parts.splits.layout();
    assert_eq!(layout.current().id, first);
    assert_eq!(layout.current().front(), Some(chosen));
    assert_eq!(
        layout.group(second).map(|group| group.tabs().len()),
        Some(1)
    );
}

/// ED-01, E26: a split below takes no width, but the row is at another place of the tree then: its tab in front stays in
/// sight.
#[test]
fn e1_a_split_below_leaves_the_tab_in_front_in_sight() {
    let (_project, mut rt) = with_many_tabs("");
    let first = rt.state.editor.parts.splits.layout().current().id;
    let width = element(&rt, &room::row_key(first)).rect[2];
    done(&mut rt, SPLIT_DOWN);
    settle(&mut rt, 60);
    assert_ne!(rt.state.editor.parts.splits.layout().current().id, first);
    let row = element(&rt, &room::row_key(first)).rect;
    assert_eq!(row[2], width, "as wide as before");
    assert!(is_the_front_in_sight(&rt, first));
}

/// ED-01: when a tab closes while the list is open, by a command of an agent for example, the list goes: it may have it.
#[test]
fn e1_the_list_goes_when_a_tab_closes() {
    let (_project, mut rt) = with_many_tabs("");
    click(&mut rt, &room::button_key(0));
    settle(&mut rt, 2);
    assert!(rt.find(MENU).is_some());
    let hidden = id_of(&rt, "file-01.ts");
    rt.update(|s, _| ask_to_close(&mut s.editor, hidden));
    settle(&mut rt, 2);
    assert!(rt.find(MENU).is_none());
}

/// ED-02, E26: the menu splits the editors with the tab it is about, not with the one in front. The only tab of a split does
/// not move, and there is something to unsplit only when there are splits.
#[test]
fn e2_the_menu_splits_the_editors_with_its_tab() {
    let names = ["a.ts", "b.ts", "c.ts"];
    let project = files(&names);
    let of_the_splits = |rt: &mut Runtime<State>, tab: &str| {
        let items = menu_of(rt, tab).into_iter();
        let items = items.filter(|item| item.contains("plit"));
        let items = items.collect::<Vec<_>>().join(", ");
        press(rt, Key::Escape, Mods::NONE);
        settle(rt, 2);
        items
    };
    for (item, after) in [
        ("split-right", "[a.ts* b.ts c.ts] | [a.ts*!]"),
        ("split-move-right", "[b.ts* c.ts] | [a.ts*!]"),
        ("split-down", "[a.ts* b.ts c.ts] / [a.ts*!]"),
        ("split-move-down", "[b.ts* c.ts] / [a.ts*!]"),
    ] {
        let mut rt = with_tabs(&project, &names);
        choose(&mut rt, "a.ts", item);
        assert_eq!(rt.state.editor.groups_shown(), after, "{item}");
        if item == "split-move-right" {
            assert_eq!(
                of_the_splits(&mut rt, "a.ts"),
                "Split Right, Split Down, Unsplit"
            );
            choose(&mut rt, "b.ts", "unsplit");
            assert_eq!(rt.state.editor.groups_shown(), "[b.ts*! c.ts a.ts]");
            assert_eq!(
                of_the_splits(&mut rt, "b.ts"),
                "Split Right, Split and Move Right, Split Down, Split and Move Down"
            );
        }
    }
}

/// ED-01: the wheel scrolls the row; the tabs that come into sight leave the list.
#[test]
fn e1_the_row_of_the_tabs_scrolls() {
    let (_project, mut rt) = with_many_tabs("");
    assert!(!is_in_sight(&rt, "file-01.ts"));
    let [x, y, width, height] = element(&rt, &room::row_key(0)).rect;
    let mut wheel = |across: f32, down: f32| {
        rt.wheel_xy(x + width / 2., y + height / 2., across, down);
        settle(&mut rt, 120);
        is_in_sight(&rt, "file-01.ts")
    };
    assert!(wheel(10_000., 0.), "by a trackpad");
    // The wheel of a mouse turns only down and up.
    assert!(!wheel(0., -10_000.), "to the end");
    assert!(wheel(0., 10_000.), "back to the start");
    assert_eq!(front(&rt), "file-20.ts", "the tab in front is the same");
    click(&mut rt, &room::button_key(0));
    settle(&mut rt, 2);
    let listed = listed(&rt);
    assert!(!listed.contains(&"file-01.ts".to_owned()), "{listed:?}");
    assert!(listed.contains(&"file-20.ts".to_owned()), "{listed:?}");
}

/// ED-01: a narrower window takes the room at the right end of the row, and the tab in front stays in sight.
#[test]
fn e1_the_tab_in_front_stays_in_sight_in_a_narrower_window() {
    let (_project, mut rt) = with_many_tabs("");
    assert!(is_in_sight(&rt, "file-20.ts"));
    let width = element(&rt, &room::row_key(0)).rect[2];
    let (across, down) = crate::window::SIZE;
    rt.set_viewport((across - 300., down), 2.);
    settle(&mut rt, 60);
    let narrower = element(&rt, &room::row_key(0)).rect[2];
    assert!(narrower < width - 100., "{narrower} of {width}");
    assert_eq!(front(&rt), "file-20.ts");
    assert!(is_in_sight(&rt, "file-20.ts"));
}

/// ED-01: with several rows every tab is in the bar, which is as high as its rows, and nothing is hidden.
#[test]
fn e1_the_tabs_are_in_several_rows_when_the_person_wants_them() {
    let (_project, mut rt) = with_many_tabs("tabs-layout = \"rows\"\n");
    let bar = element(&rt, "editor-tabs").rect;
    let rows = bar[3] / 32.;
    assert!(rows >= 2. && rows.fract() == 0., "{bar:?}");
    for name in many() {
        let tab = element(&rt, &tab_key(id_of(&rt, &name))).rect;
        assert!(
            tab[0] >= bar[0] && tab[0] + tab[2] <= bar[0] + bar[2],
            "{name}"
        );
        assert!(
            tab[1] >= bar[1] && tab[1] + tab[3] <= bar[1] + bar[3],
            "{name}"
        );
        assert_eq!(tab[3], 32., "{name}");
    }
    assert!(rt.find(&room::button_key(0)).is_none());
    choose(&mut rt, "file-20.ts", "close-others");
    settle(&mut rt, 4);
    assert_eq!(element(&rt, "editor-tabs").rect[3], 32.);
}

/// ED-01: the tabs of one row that is squeezed are narrower than their names, but not narrower than they can be: the rest
/// scrolls.
#[test]
fn e1_the_tabs_of_a_squeezed_row_get_narrower_first() {
    let width = |rt: &Runtime<State>, name: &str| element(rt, &tab_key(id_of(rt, name))).rect[2];
    let (_project, rt) = with_many_tabs("");
    let whole = width(&rt, "file-20.ts");
    let (_project, mut rt) = with_many_tabs("tabs-layout = \"squeeze\"\n");
    open(&mut rt, "a.ts");
    settle(&mut rt, 60);
    let squeezed = width(&rt, "file-20.ts");
    assert!(
        (84. ..whole - 1.).contains(&squeezed),
        "{squeezed} of {whole}"
    );
    assert!(width(&rt, "a.ts") > 83.9, "a short name has as much");
    let tab = element(&rt, &tab_key(id_of(&rt, "file-20.ts"))).rect;
    let cross = element(&rt, &close_key(id_of(&rt, "file-20.ts"))).rect;
    assert!(cross[0] + cross[2] <= tab[0] + tab[2], "the cross is in it");
    assert!(is_in_sight(&rt, "a.ts"), "the row scrolls");
    assert!(rt.find(&room::button_key(0)).is_some());
    let closing: Vec<u64> = many()[4..19].iter().map(|name| id_of(&rt, name)).collect();
    rt.update(|s, _| {
        for id in closing {
            ask_to_close(&mut s.editor, id);
        }
    });
    settle(&mut rt, 4);
    assert_eq!(width(&rt, "file-20.ts"), whole, "there is room");
    assert!(rt.find(&room::button_key(0)).is_none());
}

/// The middle of an element.
fn middle(rt: &Runtime<State>, key: &str) -> (f32, f32) {
    let [x, y, width, height] = element(rt, key).rect;
    (x + width / 2., y + height / 2.)
}

fn middle_click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = middle(rt, key);
    rt.button_down(x, y, PointerButton::Middle);
    rt.button_up(x, y, PointerButton::Middle);
    settle(rt, 2);
}

/// ED-05: the middle button closes the tab under the pointer, which does not come to the front; one whose changes are not
/// saved is asked about, as with its button.
#[test]
fn e25_the_middle_button_closes_a_tab() {
    let project = files(&["a.ts", "b.ts", "c.ts"]).settings("[editor]\nautosave = false\n");
    let mut rt = with_tabs(&project, &["a.ts", "b.ts", "c.ts"]);
    let key = tab_key(id_of(&rt, "a.ts"));
    middle_click(&mut rt, &key);
    assert_eq!(
        (names(&rt), front(&rt)),
        (vec!["b.ts".to_owned(), "c.ts".to_owned()], "c.ts")
    );

    typed(&mut rt, "1");
    settle(&mut rt, 1);
    let changed = id_of(&rt, "c.ts");
    middle_click(&mut rt, &tab_key(changed));
    assert_eq!(names(&rt), ["b.ts", "c.ts"]);
    assert_eq!(rt.state.editor.closing, Some(changed));
}

/// ED-14, E53: the bar is over the text, under it or at a side of it, and the text has the rest; at a side the tabs stand one
/// under another, as wide as the bar, and scroll to the one in front. There may be no bar at all.
#[test]
fn e53_ed14_the_bar_is_where_the_person_wants_it() {
    let text = |rt: &Runtime<State>| element(rt, &scroll_key(id_of(rt, front(rt)))).rect;
    let end = |rect: [f32; 4], along: usize| rect[along] + rect[along + 2];
    for placement in ["top", "bottom", "left", "right"] {
        let (_project, rt) = with_many_tabs(&format!("tabs-placement = \"{placement}\"\n"));
        let (bar, text) = (element(&rt, "editor-tabs").rect, text(&rt));
        let is_beside = match placement {
            "top" => end(bar, 1) <= text[1] + 0.5,
            "bottom" => bar[1] >= end(text, 1) - 0.5,
            "left" => end(bar, 0) <= text[0] + 0.5,
            _ => bar[0] >= end(text, 0) - 0.5,
        };
        let of = format!("{placement}: {bar:?}, the text {text:?}");
        assert!(is_beside && text[2] > 200. && text[3] > 200., "{of}");
        let of_front = id_of(&rt, front(&rt));
        let tab = element(&rt, &tab_key(of_front)).rect;
        let cross = element(&rt, &close_key(of_front)).rect;
        for along in [0, 1] {
            assert!(tab[along] >= bar[along] - 0.5, "{of}: {tab:?}");
            assert!(end(tab, along) <= end(bar, along) + 0.5, "{of}: {tab:?}");
        }
        let is_aside = ["left", "right"].contains(&placement);
        assert_eq!(rt.find(&room::button_key(0)).is_none(), is_aside, "{of}");
        if is_aside {
            assert_eq!((bar[2], tab[2], tab[3]), (180., 180., 32.), "{of}");
            assert!(end(tab, 0) - end(cross, 0) < 3., "{cross:?} in {tab:?}");
            let before = element(&rt, &tab_key(id_of(&rt, "file-19.ts"))).rect;
            assert_eq!(before[1] + 32., tab[1], "one under another");
        }
    }
    let (_project, rt) = with_many_tabs("tabs-placement = \"none\"\n");
    assert!(rt.find("editor-tabs").is_none());
    assert!(text(&rt)[3] > 200.);
}

/// ED-14, ED-01: the button of a bar under the text lists the tabs that are out of sight over the bar.
#[test]
fn e53_ed14_the_hidden_tabs_of_a_bar_under_the_text() {
    let (_project, mut rt) = with_many_tabs("tabs-placement = \"bottom\"\n");
    click(&mut rt, &room::button_key(0));
    settle(&mut rt, 2);
    assert!(listed(&rt).contains(&"file-01.ts".to_owned()));
    let (list, bar) = (element(&rt, MENU).rect, element(&rt, "editor-tabs").rect);
    assert!(
        list[1] >= 0. && list[1] + list[3] <= bar[1] + bar[3],
        "{list:?} {bar:?}"
    );
}

/// ED-01, ED-14, U58: when the button goes while the tabs are still many, its command opens nothing: a list without its
/// button would take the keys and be nowhere.
#[test]
fn e53_ed14_there_is_no_list_without_its_button() {
    let nothing_opens = |rt: &mut Runtime<State>, now: &str| {
        settle(rt, 4);
        assert!(rt.find(&room::button_key(0)).is_none(), "{now}");
        done(rt, parts::tabs::SHOW_HIDDEN_TABS);
        assert!(rt.state.editor.parts.tabs.open.is_none(), "{now}");
    };
    for (key, value) in [
        (placement::SETTING, "none"),
        (placement::SETTING, "left"),
        (room::SETTING, "rows"),
    ] {
        let (_project, mut rt) = with_many_tabs("");
        assert!(rt.find(&room::button_key(0)).is_some());
        let settings = rt.state.project.as_ref().unwrap().settings.clone();
        let chosen = Value::Text(value.into());
        let set = settings.set(SettingsLayer::User, key, chosen.clone());
        set.unwrap().detach();
        wait_until(&mut rt, value, |s| {
            let link = s.editor.link.as_ref();
            link.and_then(|link| link.settings.get(key.into()).ok()) == Some(chosen.clone())
        });
        // In a wider window the tabs of the new bar go over the end of the row from before.
        let (across, down) = crate::window::SIZE;
        rt.set_viewport((across + 300., down), 2.);
        rt.update(|s, _| s.editor.touched());
        nothing_opens(&mut rt, value);
    }
    let (_project, mut rt) = with_many_tabs("");
    done(&mut rt, view_modes::DISTRACTION_FREE);
    nothing_opens(&mut rt, "only the text");
}

/// ED-14, ED-11: in a bar at a side a tab is dragged up and down.
#[test]
fn e53_ed14_a_tab_is_dragged_along_a_bar_at_a_side() {
    let settings = "[editor]\ntabs-placement = \"left\"\n";
    let project = files(&["a.ts", "b.ts", "c.ts"]).settings(settings);
    let mut rt = with_tabs(&project, &["a.ts", "b.ts", "c.ts"]);
    let place = |rt: &Runtime<State>, name: &str| element(rt, &tab_key(id_of(rt, name))).rect;
    let [x, y, width, height] = place(&rt, "b.ts");
    let to = (x + width / 4., y + height * 0.8);
    drag_to(&mut rt, "a.ts", to);
    let line = element(&rt, GAP_KEY).rect;
    let under = place(&rt, "c.ts");
    assert!((line[1] - under[1]).abs() < 2., "{line:?} over {under:?}");
    assert!(line[2] > line[3], "it lies between the tabs: {line:?}");
    drop_at(&mut rt, to);
    assert_eq!(names(&rt), ["b.ts", "a.ts", "c.ts"]);
}

/// ED-05: with Option the button of a tab closes the other tabs, and the tab is in front.
#[test]
fn e25_the_cross_with_option_closes_the_other_tabs() {
    let project = files(&["a.ts", "b.ts", "c.ts"]);
    let mut rt = with_tabs(&project, &["a.ts", "b.ts", "c.ts"]);
    let key = close_key(id_of(&rt, "b.ts"));
    rt.physical_input(PhysicalInput::Modifiers(Mods::ALT));
    click(&mut rt, &key);
    rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
    settle(&mut rt, 2);
    assert_eq!((names(&rt), front(&rt)), (vec!["b.ts".to_owned()], "b.ts"));
}

/// ED-16, UI-36: a double click on a tab hides the tool windows and brings them back, unless the person does not want it.
#[test]
fn e25_a_double_click_on_a_tab_hides_the_tool_windows() {
    let open = |rt: &Runtime<State>| {
        let places = &rt.state.shell.places;
        SIDES
            .into_iter()
            .filter(|side| places.is_side_open(*side))
            .count()
    };
    let double_click = |rt: &mut Runtime<State>| {
        let key = tab_key(id_of(rt, "a.ts"));
        click(rt, &key);
        click(rt, &key);
        // The next pair is a pair of its own.
        settle(rt, 120);
    };
    let files = |names: &[&str]| files(names).with_plugins(register_sample, sample_views);
    let project = files(&["a.ts", "b.ts"]);
    let mut rt = with_tabs(&project, &["a.ts", "b.ts"]);
    let before = open(&rt);
    assert!(before > 0, "a tool window is shown");
    let key = tab_key(id_of(&rt, "a.ts"));
    click(&mut rt, &key);
    settle(&mut rt, 120);
    assert_eq!(open(&rt), before, "one click hides nothing");
    double_click(&mut rt);
    assert_eq!((open(&rt), front(&rt)), (0, "a.ts"));
    double_click(&mut rt);
    assert_eq!(open(&rt), before);

    let settings = "[editor]\ntabs-double-click-hides-tool-windows = false\n";
    let project = files(&["a.ts", "b.ts"]).settings(settings);
    let mut rt = with_tabs(&project, &["a.ts", "b.ts"]);
    double_click(&mut rt);
    assert_eq!(open(&rt), before);
}

/// Presses a tab and moves the pointer in steps, without letting it go.
fn drag_to(rt: &mut Runtime<State>, tab: &str, (x, y): (f32, f32)) {
    let (from_x, from_y) = middle(rt, &tab_key(id_of(rt, tab)));
    rt.pointer_down(from_x, from_y);
    for step in 1..=4 {
        let part = step as f32 / 4.;
        rt.pointer_move(from_x + (x - from_x) * part, from_y + (y - from_y) * part);
        settle(rt, 1);
    }
}

fn drop_at(rt: &mut Runtime<State>, (x, y): (f32, f32)) {
    rt.pointer_up(x, y);
    settle(rt, 2);
    assert_eq!(rt.state.editor.parts.tabs.target, None);
    assert!(rt.find(GAP_KEY).is_none() && rt.find(SPLIT_KEY).is_none());
}

/// A point of the left half of a tab, or of the right one.
fn half(rt: &Runtime<State>, tab: &str, is_right: bool) -> (f32, f32) {
    let [x, y, width, height] = element(rt, &tab_key(id_of(rt, tab))).rect;
    let part = if is_right { 0.8 } else { 0.2 };
    (x + width * part, y + height / 2.)
}

/// ED-11: a tab that is dragged along its bar goes into the gap it is dropped at, which a line shows, and to the front;
/// beside itself nothing changes, and no line says that something would.
#[test]
fn e25_a_tab_is_dragged_along_its_bar() {
    let project = files(&["a.ts", "b.ts", "c.ts"]);
    let mut rt = with_tabs(&project, &["a.ts", "b.ts", "c.ts"]);
    let line = |rt: &Runtime<State>| rt.find(GAP_KEY).map(|_| element(rt, GAP_KEY).rect);

    let to = half(&rt, "b.ts", true);
    drag_to(&mut rt, "a.ts", to);
    let after_b = element(&rt, &tab_key(id_of(&rt, "c.ts"))).rect[0];
    let shown = line(&rt).expect("the line of the gap");
    assert!((shown[0] - after_b).abs() < 2., "{shown:?} at {after_b}");
    assert_eq!(names(&rt), ["a.ts", "b.ts", "c.ts"], "not dropped yet");
    drop_at(&mut rt, to);
    assert_eq!(
        (names(&rt).join(" "), front(&rt)),
        ("b.ts a.ts c.ts".into(), "a.ts")
    );

    // After the last one the line is at its right side.
    let to = half(&rt, "c.ts", true);
    drag_to(&mut rt, "b.ts", to);
    let [x, _, width, _] = element(&rt, &tab_key(id_of(&rt, "c.ts"))).rect;
    let shown = line(&rt).expect("the line of the gap");
    assert!((shown[0] + shown[2] - x - width).abs() < 2., "{shown:?}");
    drop_at(&mut rt, to);
    assert_eq!(
        (names(&rt).join(" "), front(&rt)),
        ("a.ts c.ts b.ts".into(), "b.ts")
    );

    // The left half of the next tab is the gap the tab is beside already.
    let to = half(&rt, "c.ts", false);
    drag_to(&mut rt, "a.ts", to);
    assert_eq!(line(&rt), None);
    drop_at(&mut rt, to);
    assert_eq!(
        (names(&rt).join(" "), front(&rt)),
        ("a.ts c.ts b.ts".into(), "a.ts")
    );
}

/// ED-11: Escape, and a tab that is let go where there is no bar, leave the tabs as they are.
#[test]
fn e25_a_tab_that_is_not_dropped_on_a_bar_stays() {
    let project = files(&["a.ts", "b.ts"]);
    let mut rt = with_tabs(&project, &["a.ts", "b.ts"]);
    let to = half(&rt, "b.ts", true);
    drag_to(&mut rt, "a.ts", to);
    press(&mut rt, Key::Escape, Mods::NONE);
    drop_at(&mut rt, to);
    assert_eq!(
        (names(&rt).join(" "), front(&rt)),
        ("a.ts b.ts".into(), "b.ts")
    );
    let text = middle(&rt, "editors");
    drag_to(&mut rt, "a.ts", text);
    assert!(
        rt.find(SPLIT_KEY).is_none(),
        "the only split has it already"
    );
    drop_at(&mut rt, text);
    assert_eq!(
        (names(&rt).join(" "), front(&rt)),
        ("a.ts b.ts".into(), "b.ts")
    );
}

/// ED-11, E26: a tab goes into the bar of another split, at the gap, or beside the tab in front there when it is dropped
/// on the text; the tab of the same file that was there closes, and so does the split that has no tabs any more.
#[test]
fn e25_a_tab_is_dragged_into_another_split() {
    let project = files(&["a.ts", "b.ts", "c.ts", "d.ts"]);
    let mut rt = with_tabs(&project, &["a.ts", "b.ts", "c.ts"]);
    done(&mut rt, SPLIT_RIGHT);
    open(&mut rt, "d.ts");
    settle(&mut rt, 4);
    let shown = |rt: &Runtime<State>| rt.state.editor.groups_shown();
    assert_eq!(shown(&rt), "[a.ts b.ts c.ts*] | [c.ts d.ts*!]");

    let to = half(&rt, "d.ts", false);
    drag_to(&mut rt, "a.ts", to);
    assert!(rt.find(GAP_KEY).is_some());
    drop_at(&mut rt, to);
    assert_eq!(shown(&rt), "[b.ts c.ts*] | [c.ts a.ts*! d.ts]");
    assert_eq!(front_text(&rt), "text\n");

    let layout = rt.state.editor.parts.splits.layout();
    let right = group_key(layout.current().id);
    let text = middle(&rt, &right);
    let left_c = tab_key(layout.groups()[0].tabs()[1]);
    let (x, y) = middle(&rt, &left_c);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 20., y);
    settle(&mut rt, 1);
    rt.pointer_move(text.0, text.1);
    settle(&mut rt, 1);
    assert!(rt.find(SPLIT_KEY).is_some(), "the split that takes it");
    drop_at(&mut rt, text);
    assert_eq!(shown(&rt), "[b.ts*] | [a.ts c.ts*! d.ts]");

    let to = half(&rt, "d.ts", true);
    drag_to(&mut rt, "b.ts", to);
    drop_at(&mut rt, to);
    assert_eq!(shown(&rt), "[a.ts c.ts d.ts b.ts*!]");
}

/// ED-11: the windows of the program share a drag, and a tab of another one is not taken: its number is of that window.
#[test]
fn e25_a_tab_of_another_window_is_not_taken() {
    let project = files(&["a.ts", "b.ts"]);
    let mut rt = with_tabs(&project, &["a.ts", "b.ts"]);
    let to = half(&rt, "b.ts", true);
    let near = half(&rt, "a.ts", true);
    drag_to(&mut rt, "a.ts", near);
    rt.update(|s, _| s.projects.key = "another".to_owned());
    settle(&mut rt, 1);
    rt.pointer_move(to.0, to.1);
    settle(&mut rt, 1);
    assert!(rt.find(GAP_KEY).is_none());
    drop_at(&mut rt, to);
    assert_eq!(names(&rt), ["a.ts", "b.ts"]);
}

/// ED-10, ED-12: which tab comes after the one that closed, and where a new one opens, as the person chose it.
#[test]
fn e25_the_settings_of_the_order_of_the_tabs() {
    let all = ["a.ts", "b.ts", "c.ts", "d.ts"];
    for (settings, after_opening, after_closing) in [
        ("", "a.ts e.ts b.ts c.ts d.ts", "a.ts"),
        (
            "tabs-after-closing = \"right\"\n",
            "a.ts e.ts b.ts c.ts d.ts",
            "b.ts",
        ),
        (
            "tabs-after-closing = \"recent\"\n",
            "a.ts e.ts b.ts c.ts d.ts",
            "c.ts",
        ),
        (
            "tabs-open-at-the-end = true\n",
            "a.ts b.ts c.ts d.ts e.ts",
            "d.ts",
        ),
    ] {
        let project = files(&[&all[..], &["e.ts"]].concat());
        let project = project.settings(&format!("[editor]\n{settings}"));
        let mut rt = with_tabs(&project, &all);
        // In front one after another: d, c, a; the new one opens beside a.
        for name in ["c.ts", "a.ts"] {
            click_tab(&mut rt, name);
        }
        open(&mut rt, "e.ts");
        assert_eq!(names(&rt).join(" "), after_opening, "{settings}");
        for name in ["c.ts", "e.ts"] {
            click_tab(&mut rt, name);
        }
        let closing = id_of(&rt, "e.ts");
        rt.update(|s, _| ask_to_close(&mut s.editor, closing));
        settle(&mut rt, 2);
        assert_eq!(front(&rt), after_closing, "{settings}");
    }
}

/// Shows a file in the tab of the preview, as the window Project does.
fn preview(rt: &mut Runtime<State>, name: &str) {
    let path = Argument::new(plugin::PATH, name);
    run(rt, preview::COMMAND, vec![path]);
    wait_until(rt, &format!("{name} is shown"), |s| {
        s.editor.front().is_some_and(|tab| tab.name == name)
    });
    settle(rt, 2);
}

/// Whether the name in the tab of a document is italic.
fn is_italic(rt: &Runtime<State>, name: &str) -> bool {
    let tab = element(rt, &tab_key(id_of(rt, name)));
    let elements = rt.elements().into_iter();
    let mut texts = elements.filter(|it| it.path.starts_with(&tab.path) && it.text.is_some());
    let name = texts.next().expect("the name");
    name.text_style.expect("the style of the name").italic
}

/// ED-07, UI-42: a file in the preview takes the place of the one before it, its name is italic, and a file that has a tab
/// already is shown in that one, which stays.
#[test]
fn e23_the_next_preview_takes_the_place_of_the_one_before() {
    let project = files(&["a.ts", "b.ts", "c.ts", "d.ts"]);
    let mut rt = with_tabs(&project, &["a.ts", "b.ts"]);
    click_tab(&mut rt, "a.ts");
    preview(&mut rt, "c.ts");
    assert_eq!(names(&rt), ["a.ts", "c.ts", "b.ts"]);
    assert!(is_italic(&rt, "c.ts") && !is_italic(&rt, "a.ts"));
    let tab = element_text(&rt, &tab_key(id_of(&rt, "c.ts"))).expect("the tab");
    assert!(tab.contains("Preview"), "{tab}");

    click_tab(&mut rt, "b.ts");
    preview(&mut rt, "d.ts");
    assert_eq!(names(&rt), ["a.ts", "d.ts", "b.ts"]);
    preview(&mut rt, "a.ts");
    assert!(!is_italic(&rt, "a.ts"));
    assert_eq!(
        names(&rt),
        ["a.ts", "d.ts", "b.ts"],
        "d.ts is still the preview"
    );
    assert!(is_italic(&rt, "d.ts"));
}

/// ED-07: the person goes on where they were: the text of the preview does not get the focus, unless they are in the text
/// that it covers.
#[test]
fn e23_the_preview_does_not_take_the_focus() {
    let project = files(&["a.ts", "b.ts", "c.ts"]);
    let mut rt = with_tabs(&project, &["a.ts"]);
    // As with the focus in the window Project.
    rt.update(|s, _| {
        let front = s.editor.front_mut().expect("a document in front");
        front.edit.focused = false;
    });
    settle(&mut rt, 2);
    preview(&mut rt, "b.ts");
    typed(&mut rt, "1");
    settle(&mut rt, 1);
    assert_eq!(front_text(&rt), "text\n");
    click_tab(&mut rt, "b.ts");
    settle(&mut rt, 2);
    assert!(
        is_italic(&rt, "b.ts"),
        "a click only brings it to the front"
    );
    preview(&mut rt, "c.ts");
    typed(&mut rt, "1");
    assert_eq!((front(&rt), front_text(&rt)), ("c.ts", "1text\n".into()));
}

/// ED-07: an edit, a double click, the item and the command Keep Tab Open, a drag and opening the file keep the tab: the
/// next preview is beside it.
#[test]
fn e23_what_keeps_a_preview() {
    type Keeps = fn(&mut Runtime<State>);
    let ways: [(&str, Keeps); 6] = [
        ("an edit", |rt| {
            click_tab(rt, "b.ts");
            typed(rt, "1");
            settle(rt, 2);
        }),
        ("a double click", |rt| {
            click_tab(rt, "b.ts");
            click_tab(rt, "b.ts");
        }),
        ("the item", |rt| choose(rt, "b.ts", "keep-open")),
        ("the command", |rt| {
            click_tab(rt, "b.ts");
            done(rt, preview::KEEP);
        }),
        ("a drag", |rt| {
            let to = half(rt, "a.ts", false);
            drag_to(rt, "b.ts", to);
            drop_at(rt, to);
        }),
        ("opening it", |rt| {
            open(rt, "b.ts");
            // It was in front before the command came.
            wait_until(rt, "the tab stays", |s| {
                let layout = s.editor.parts.splits.layout();
                layout.current().strip().preview().is_none()
            });
        }),
    ];
    for (way, keeps) in ways {
        let project = files(&["a.ts", "b.ts", "c.ts"]);
        let mut rt = with_tabs(&project, &["a.ts"]);
        preview(&mut rt, "b.ts");
        assert!(is_italic(&rt, "b.ts"), "{way}");
        keeps(&mut rt);
        settle(&mut rt, 2);
        assert!(!is_italic(&rt, "b.ts"), "{way}");
        preview(&mut rt, "c.ts");
        assert_eq!(rt.state.editor.order().len(), 3, "{way}: {:?}", names(&rt));
    }
}

/// ED-07, ED-16: the double click that keeps a preview does not hide the tool windows too, and the menu of a tab that is
/// kept has no Keep Tab Open.
#[test]
fn e23_a_double_click_on_a_preview_only_keeps_it() {
    let project = files(&["a.ts", "b.ts"]).with_plugins(register_sample, sample_views);
    let mut rt = with_tabs(&project, &["a.ts"]);
    let is_open = |rt: &Runtime<State>| {
        let places = &rt.state.shell.places;
        SIDES.into_iter().any(|side| places.is_side_open(side))
    };
    assert!(is_open(&rt));
    preview(&mut rt, "b.ts");
    assert!(menu_of(&mut rt, "b.ts").contains(&"Keep Tab Open".to_owned()));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt, 2);
    for _ in 0..2 {
        click_tab(&mut rt, "b.ts");
    }
    settle(&mut rt, 120);
    assert!(is_open(&rt), "the tool windows stay");
    assert!(!is_italic(&rt, "b.ts"));
    assert!(!menu_of(&mut rt, "b.ts").contains(&"Keep Tab Open".to_owned()));
}

/// ED-07: a file that was read slowly does not come over the one the person chose after it, nor over one they opened.
#[test]
fn e23_only_the_file_that_was_chosen_last_is_shown() {
    let project = files(&["a.ts", "b.ts", "c.ts", "d.ts"]);
    let mut rt = with_tabs(&project, &["a.ts"]);
    let path = |name: &str| [Argument::new(plugin::PATH, name)];
    // Both are asked for before the window looks at what was read.
    rt.update(|s, _| {
        preview::run(s, &path("b.ts")).unwrap();
        preview::run(s, &path("c.ts")).unwrap();
    });
    wait_until(&mut rt, "the last one", |s| {
        s.editor.front().is_some_and(|tab| tab.name == "c.ts")
    });
    settle(&mut rt, 10);
    assert_eq!(
        (names(&rt).join(" "), front(&rt)),
        ("a.ts c.ts".into(), "c.ts")
    );

    let a = id_of(&rt, "a.ts");
    rt.update(|s, _| {
        preview::run(s, &path("b.ts")).unwrap();
        preview::asked_for(&mut s.editor, a);
    });
    // The file after it is read later than it.
    open(&mut rt, "d.ts");
    settle(&mut rt, 10);
    assert_eq!(names(&rt), ["a.ts", "c.ts", "d.ts"]);
}

/// ED-07: a double click in the window Project selects a file and opens it: the preview before it goes, also when the file
/// opens before it was read for the preview, or before the window hears that it was selected.
#[test]
fn e23_a_file_that_opens_at_once_takes_the_place_of_the_preview() {
    let project = files(&["a.ts", "b.ts", "c.ts", "d.ts", "e.ts", "f.ts"]);
    let mut rt = with_tabs(&project, &["a.ts"]);
    let selects = |s: &mut State, name: &str| {
        preview::run(s, &[Argument::new(plugin::PATH, name)]).unwrap();
    };
    let opens = |s: &mut State, name: &str| {
        let paths = &s.project.as_ref().expect("the project").paths;
        let opened = plugin::read(paths, &EditorConfigs::new(), name).unwrap();
        let is_new = s.editor.named(name).is_none();
        let id = crate::editor::open(&mut s.editor, opened);
        let id = place(&mut s.editor, id, Where::Here, is_new);
        bring_to_front(&mut s.editor, id);
        preview::asked_for(&mut s.editor, id);
    };
    preview(&mut rt, "b.ts");
    rt.update(|s, _| {
        selects(s, "c.ts");
        opens(s, "c.ts");
    });
    settle(&mut rt, 10);
    assert_eq!(
        (names(&rt).join(" "), front(&rt)),
        ("a.ts c.ts".into(), "c.ts")
    );
    assert!(!is_italic(&rt, "c.ts"));
    // Another file than the one that was selected says nothing of the preview.
    preview(&mut rt, "b.ts");
    rt.update(|s, _| {
        selects(s, "e.ts");
        opens(s, "d.ts");
    });
    settle(&mut rt, 10);
    assert_eq!(names(&rt), ["a.ts", "c.ts", "b.ts", "d.ts"]);
    assert!(is_italic(&rt, "b.ts"));

    // It is opened first and selected then.
    rt.update(|s, _| opens(s, "e.ts"));
    settle(&mut rt, 2);
    rt.update(|s, _| selects(s, "e.ts"));
    settle(&mut rt, 10);
    assert_eq!(
        (names(&rt).join(" "), front(&rt)),
        ("a.ts c.ts d.ts e.ts".into(), "e.ts")
    );
    // A file that has a tab leaves the preview where it is.
    preview(&mut rt, "b.ts");
    rt.update(|s, _| {
        opens(s, "c.ts");
        selects(s, "c.ts");
    });
    settle(&mut rt, 10);
    assert_eq!(names(&rt), ["a.ts", "c.ts", "d.ts", "e.ts", "b.ts"]);
    // So does one that was opened a while ago.
    rt.update(|s, _| opens(s, "f.ts"));
    settle(&mut rt, 2);
    click_tab(&mut rt, "a.ts");
    settle(&mut rt, 2);
    click_tab(&mut rt, "f.ts");
    settle(&mut rt, 2);
    rt.update(|s, _| selects(s, "f.ts"));
    settle(&mut rt, 10);
    assert_eq!(names(&rt), ["a.ts", "c.ts", "f.ts", "d.ts", "e.ts", "b.ts"]);
    assert!(is_italic(&rt, "b.ts"));
}

/// N0: the person walks over the files in the window Project; the commands of two of them come to the window the other way
/// round, as each is a task of its own. The file they stopped at is shown, not the one that came last.
#[test]
fn n0_the_file_that_was_chosen_last_is_shown_whatever_comes_first() {
    let project = files(&["a.ts", "b.ts", "c.ts"]);
    let mut rt = with_tabs(&project, &["a.ts"]);
    rt.update(|s, tx| {
        let calls = &s.project.as_ref().expect("the project").calls;
        let started = ["b.ts", "c.ts"].map(|name| {
            let path = vec![Argument::new(plugin::PATH, name)];
            calls.run_command(preview::COMMAND, path).expect("a call")
        });
        // The window takes nothing meanwhile: both wait for it.
        let link = s.editor.link.as_ref().expect("the link");
        let mut asked = Vec::new();
        let began = std::time::Instant::now();
        while asked.len() < started.len() && began.elapsed().as_secs() < 20 {
            asked.extend(link.requests.drain());
            std::thread::yield_now();
        }
        assert_eq!(asked.len(), 2);
        asked.sort_by_key(|asked| std::cmp::Reverse(asked.order));
        for asked in asked {
            crate::editor::take(s, asked, tx);
        }
    });
    // The file is read in a task of the project.
    wait_until(&mut rt, "the file is shown", |s| {
        s.editor.named("c.ts").is_some()
    });
    settle(&mut rt, 10);
    assert_eq!(
        (names(&rt).join(" "), front(&rt)),
        ("a.ts c.ts".into(), "c.ts")
    );
}

/// N0: what comes late does not undo what was chosen after it: neither a choice nor a file that opens. A choice that comes
/// after its own double click still closes the preview before it.
#[test]
fn n0_an_earlier_choice_that_comes_late_changes_nothing() {
    let project = files(&["a.ts", "b.ts", "c.ts", "d.ts", "e.ts"]);
    let mut rt = with_tabs(&project, &["a.ts"]);
    let selects = |s: &mut State, name: &str| {
        preview::run(s, &[Argument::new(plugin::PATH, name)]).unwrap();
    };
    let opens = |s: &mut State, name: &str| {
        let paths = &s.project.as_ref().expect("the project").paths;
        let opened = plugin::read(paths, &EditorConfigs::new(), name).unwrap();
        let is_new = s.editor.named(name).is_none();
        let id = crate::editor::open(&mut s.editor, opened);
        let id = place(&mut s.editor, id, Where::Here, is_new);
        bring_to_front(&mut s.editor, id);
        preview::asked_for(&mut s.editor, id);
    };
    // The file that is still read for the preview comes after the one that was opened before it.
    let (earlier, later) = (command_order(), command_order());
    rt.update(|s, _| {
        with_command_order(later, || selects(s, "c.ts"));
        with_command_order(earlier, || opens(s, "d.ts"));
    });
    wait_until(&mut rt, "c.ts is shown", |s| {
        s.editor.front().is_some_and(|tab| tab.name == "c.ts")
    });
    settle(&mut rt, 2);
    assert_eq!(names(&rt), ["a.ts", "d.ts", "c.ts"]);
    assert!(is_italic(&rt, "c.ts"));

    // A file that has a tab does not come to the front either.
    rt.update(|s, _| with_command_order(earlier, || selects(s, "a.ts")));
    settle(&mut rt, 10);
    assert_eq!(front(&rt), "c.ts");

    // The double click: the second press comes first, then the choice of the first one.
    let (earlier, later) = (command_order(), command_order());
    rt.update(|s, _| {
        with_command_order(later, || opens(s, "e.ts"));
        with_command_order(earlier, || selects(s, "e.ts"));
    });
    settle(&mut rt, 10);
    assert_eq!(
        (names(&rt).join(" "), front(&rt)),
        ("a.ts d.ts e.ts".into(), "e.ts")
    );
    assert!(!is_italic(&rt, "e.ts"));

    // What the window opens by itself comes after every command that was started before it.
    let earlier = command_order();
    rt.update(|s, _| {
        opens(s, "a.ts");
        with_command_order(earlier, || selects(s, "b.ts"));
    });
    settle(&mut rt, 10);
    assert_eq!(names(&rt), ["a.ts", "d.ts", "e.ts"]);
    assert_eq!(front(&rt), "a.ts");
}

/// ED-07: the person only goes past a file that cannot be read: nothing comes, and what was in front stays.
#[test]
fn e23_a_file_that_cannot_be_read_is_not_previewed() {
    let project = files(&["a.ts", "d.ts"]);
    let mut rt = with_tabs(&project, &["a.ts"]);
    let gone = Argument::new(plugin::PATH, "gone.ts");
    rt.update(|s, _| preview::run(s, &[gone]).expect("nothing to tell the person"));
    settle(&mut rt, 10);
    assert_eq!((names(&rt).join(" "), front(&rt)), ("a.ts".into(), "a.ts"));
    rt.update(|s, _| assert!(preview::run(s, &[]).is_err(), "no file"));
}

/// ED-07, E26: each split has a preview of its own; a file that only another split shows gets a tab in this one.
#[test]
fn e23_each_split_has_its_preview() {
    let project = files(&["a.ts", "b.ts", "c.ts"]);
    let mut rt = with_tabs(&project, &["a.ts"]);
    preview(&mut rt, "b.ts");
    done(&mut rt, SPLIT_RIGHT);
    let shown = |rt: &Runtime<State>| rt.state.editor.groups_shown();
    assert_eq!(shown(&rt), "[a.ts b.ts*] | [b.ts*!]");
    preview(&mut rt, "a.ts");
    assert_eq!(shown(&rt), "[a.ts b.ts*] | [b.ts a.ts*!]");
    preview(&mut rt, "c.ts");
    assert_eq!(shown(&rt), "[a.ts b.ts*] | [b.ts c.ts*!]");
    let layout = rt.state.editor.parts.splits.layout();
    let previews: Vec<bool> = layout
        .groups()
        .iter()
        .map(|group| group.strip().preview().is_some())
        .collect();
    assert_eq!(previews, [true, true]);
}

/// ED-08, ED-01: the row of the tabs scrolls after the tab in front when a pin takes it to the left; the pin of another tab
/// leaves the one in front in sight.
#[test]
fn e24_the_row_follows_the_tab_in_front_that_is_pinned() {
    let (_project, mut rt) = with_many_tabs("");
    choose(&mut rt, "file-19.ts", "pin");
    settle(&mut rt, 60);
    assert_eq!(
        (names(&rt)[0].as_str(), front(&rt)),
        ("file-19.ts", "file-20.ts")
    );
    assert!(is_the_front_in_sight(&rt, 0) && !is_in_sight(&rt, "file-19.ts"));
    done(&mut rt, pins::PIN);
    settle(&mut rt, 60);
    assert_eq!(names(&rt)[..2], ["file-19.ts", "file-20.ts"]);
    assert!(is_the_front_in_sight(&rt, 0));
}

/// What a reader of the screen hears of the button of a tab.
fn button_of(rt: &Runtime<State>, name: &str) -> String {
    element_text(rt, &close_key(id_of(rt, name))).expect("the button of the tab")
}

/// ED-08: a pinned tab goes to the left, after the ones pinned before; its pin is in the place of the cross and takes the
/// pin out. The tab does not come to the front for it.
#[test]
fn e24_a_tab_is_pinned_and_unpinned() {
    let all = ["a.ts", "b.ts", "c.ts", "d.ts"];
    let project = files(&all);
    let mut rt = with_tabs(&project, &all);
    let items = menu_of(&mut rt, "c.ts");
    assert!(items.contains(&"Pin Tab".to_owned()) && !items.contains(&"Unpin Tab".to_owned()));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt, 2);
    choose(&mut rt, "c.ts", "pin");
    choose(&mut rt, "b.ts", "pin");
    assert_eq!(
        (names(&rt).join(" "), front(&rt)),
        ("c.ts b.ts a.ts d.ts".into(), "d.ts")
    );
    assert!(button_of(&rt, "c.ts").contains("Unpin c.ts"));
    assert!(button_of(&rt, "a.ts").contains("Close a.ts"));
    let items = menu_of(&mut rt, "c.ts");
    assert!(items.contains(&"Unpin Tab".to_owned()) && !items.contains(&"Pin Tab".to_owned()));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt, 2);

    let pin = close_key(id_of(&rt, "c.ts"));
    click(&mut rt, &pin);
    settle(&mut rt, 2);
    assert_eq!(
        names(&rt),
        ["b.ts", "c.ts", "a.ts", "d.ts"],
        "the first of the others"
    );
    // The command is about the tab in front, there and back.
    click_tab(&mut rt, "d.ts");
    done(&mut rt, pins::PIN);
    assert_eq!(names(&rt), ["b.ts", "d.ts", "c.ts", "a.ts"]);
    done(&mut rt, pins::PIN);
    assert!(!rt.state.editor.is_pinned(id_of(&rt, "d.ts")));
    // A new tab does not get among the pinned ones.
    click_tab(&mut rt, "b.ts");
    choose(&mut rt, "d.ts", "pin");
    fs::write(project.root().join("e.ts"), "text\n").unwrap();
    open(&mut rt, "e.ts");
    assert_eq!(names(&rt), ["b.ts", "d.ts", "e.ts", "c.ts", "a.ts"]);
}

/// ED-03, ED-08: Close Other Tabs and Close All but Pinned leave the pinned ones, Close All Tabs does not; without a pinned
/// tab the menu does not have the second one.
#[test]
fn e24_the_pinned_tabs_outlive_the_others() {
    let all = ["a.ts", "b.ts", "c.ts", "d.ts"];
    let project = files(&all);
    let but_pinned = "Close All but Pinned".to_owned();
    for (item, left) in [
        ("close-others", vec!["b.ts", "c.ts"]),
        ("close-all-but-pinned", vec!["b.ts"]),
        ("close-all", vec![]),
    ] {
        let mut rt = with_tabs(&project, &all);
        assert!(!menu_of(&mut rt, "c.ts").contains(&but_pinned));
        press(&mut rt, Key::Escape, Mods::NONE);
        settle(&mut rt, 2);
        choose(&mut rt, "b.ts", "pin");
        assert!(menu_of(&mut rt, "c.ts").contains(&but_pinned));
        // The items under the new one have moved to their places.
        settle(&mut rt, 30);
        click(&mut rt, &item_key(item));
        settle(&mut rt, 2);
        assert_eq!(names(&rt), left, "{item}");
    }
    let mut rt = with_tabs(&project, &all);
    choose(&mut rt, "b.ts", "pin");
    click_tab(&mut rt, "c.ts");
    done(&mut rt, pins::CLOSE_ALL_BUT_PINNED);
    assert_eq!(names(&rt), ["b.ts"]);
}

/// ED-08, ED-11: a pinned tab is dragged among the pinned ones only, and the others do not get among them.
#[test]
fn e24_a_drag_does_not_mix_the_pinned_tabs_with_the_others() {
    let all = ["a.ts", "b.ts", "c.ts", "d.ts"];
    let project = files(&all);
    let mut rt = with_tabs(&project, &all);
    choose(&mut rt, "a.ts", "pin");
    choose(&mut rt, "b.ts", "pin");
    // The line is where the tab lands, not under the pointer.
    let is_before_c = |rt: &Runtime<State>| {
        let line = element(rt, GAP_KEY).rect[0];
        (line - element(rt, &tab_key(id_of(rt, "c.ts"))).rect[0]).abs() < 2.
    };
    let to = half(&rt, "d.ts", true);
    drag_to(&mut rt, "a.ts", to);
    assert!(is_before_c(&rt));
    drop_at(&mut rt, to);
    assert_eq!(names(&rt), ["b.ts", "a.ts", "c.ts", "d.ts"]);
    let to = half(&rt, "b.ts", false);
    drag_to(&mut rt, "d.ts", to);
    assert!(is_before_c(&rt));
    drop_at(&mut rt, to);
    assert_eq!(names(&rt), ["b.ts", "a.ts", "d.ts", "c.ts"]);
}

/// ED-08: with the setting the pinned tabs have a row of their own over the others, as long as there are others.
#[test]
fn e24_the_pinned_tabs_have_a_row_of_their_own_when_the_person_wants_it() {
    let project = files(&["a.ts", "b.ts"]);
    let project = project.settings("[editor]\ntabs-pinned-row = true\n");
    let mut rt = with_tabs(&project, &["a.ts", "b.ts"]);
    let at = |rt: &Runtime<State>, key: &str| element(rt, key).rect;
    let tab = |rt: &Runtime<State>, name: &str| at(rt, &tab_key(id_of(rt, name)));
    assert_eq!(at(&rt, "editor-tabs")[3], 32.);
    choose(&mut rt, "b.ts", "pin");
    settle(&mut rt, 2);
    let bar = at(&rt, "editor-tabs");
    assert_eq!(bar[3], 64.);
    let (a, b) = (tab(&rt, "a.ts"), tab(&rt, "b.ts"));
    assert_eq!((b[1], a[1]), (bar[1], bar[1] + 32.));
    assert_eq!(a[0], b[0], "both rows begin at one place");
    choose(&mut rt, "a.ts", "pin");
    settle(&mut rt, 2);
    assert_eq!(at(&rt, "editor-tabs")[3], 32., "no others");

    // Without the setting they share the row.
    let project = files(&["a.ts", "b.ts"]);
    let mut rt = with_tabs(&project, &["a.ts", "b.ts"]);
    choose(&mut rt, "b.ts", "pin");
    settle(&mut rt, 2);
    assert_eq!(at(&rt, "editor-tabs")[3], 32.);
}

/// ED-09: a tab over the limit closes the one that was not in front for the longest time, not a pinned one and not one
/// that would ask about its changes.
#[test]
fn e24_the_tabs_over_the_limit_close() {
    let all = ["a.ts", "b.ts", "c.ts", "d.ts", "e.ts", "f.ts"];
    let project = files(&all).settings("[editor]\ntabs-limit = 3\nautosave = false\n");
    let mut rt = with_tabs(&project, &["a.ts", "b.ts", "c.ts"]);
    click_tab(&mut rt, "a.ts");
    open(&mut rt, "d.ts");
    assert_eq!(
        names(&rt),
        ["a.ts", "d.ts", "c.ts"],
        "b.ts was in front before the others"
    );
    choose(&mut rt, "c.ts", "pin");
    open(&mut rt, "e.ts");
    assert_eq!(
        names(&rt),
        ["c.ts", "a.ts", "d.ts", "e.ts"],
        "a pinned one does not count"
    );
    click_tab(&mut rt, "a.ts");
    typed(&mut rt, "1");
    settle(&mut rt, 1);
    click_tab(&mut rt, "e.ts");
    click_tab(&mut rt, "d.ts");
    open(&mut rt, "f.ts");
    assert_eq!(
        names(&rt),
        ["c.ts", "a.ts", "d.ts", "f.ts"],
        "a.ts has changes"
    );
    assert_eq!(rt.state.editor.closing, None);
    // A preview is a tab too, and the one it replaces does not count.
    preview(&mut rt, "e.ts");
    assert_eq!(names(&rt), ["c.ts", "a.ts", "f.ts", "e.ts"]);
    preview(&mut rt, "b.ts");
    assert_eq!(names(&rt), ["c.ts", "a.ts", "f.ts", "b.ts"]);
}

/// ED-09: without a setting of the person a bar has thirty tabs at most.
#[test]
fn e24_thirty_tabs_are_the_limit_by_default() {
    let all: Vec<String> = (1..=32).map(|at| format!("file-{at:02}.ts")).collect();
    let all: Vec<&str> = all.iter().map(String::as_str).collect();
    let project = files(&all);
    let mut rt = with_tabs(&project, &all[..30]);
    assert_eq!(names(&rt), all[..30], "none of them closes");
    open(&mut rt, all[30]);
    open(&mut rt, all[31]);
    assert_eq!(names(&rt), all[2..]);
}

/// The name that is painted in the tab of a document.
fn name_in(rt: &Runtime<State>, name: &str) -> String {
    let tab = element(rt, &tab_key(id_of(rt, name)));
    let elements = rt.elements().into_iter();
    let mut texts = elements.filter(|it| it.path.starts_with(&tab.path));
    texts.find_map(|it| it.text).expect("the name")
}

/// ED-15: the person chooses what a tab shows: the icon, the extension, the mark of changes and the place of the cross.
#[test]
fn e53_a_tab_looks_as_the_person_wants() {
    let window_with = |settings: &str| {
        let settings = format!("[editor]\nautosave = false\n{settings}");
        let project = files(&["a.ts", "b.ts"]).settings(&settings);
        let mut rt = with_tabs(&project, &["a.ts", "b.ts"]);
        typed(&mut rt, "1");
        settle(&mut rt, 2);
        (project, rt)
    };
    let left = |rt: &Runtime<State>, key: &str| element(rt, key).rect[0];
    let icon = |rt: &Runtime<State>| tab_icon_key(id_of(rt, "a.ts"));
    let close = |rt: &Runtime<State>| close_key(id_of(rt, "a.ts"));
    let has =
        |rt: &Runtime<State>, key: &str| rt.elements().iter().any(|it| it.path.ends_with(key));

    let (_project, rt) = window_with("");
    assert_eq!(
        (name_in(&rt, "a.ts"), name_in(&rt, "b.ts")),
        ("a.ts".into(), "*b.ts".into())
    );
    assert!(left(&rt, &icon(&rt)) < left(&rt, &close(&rt)));

    let (_project, rt) =
        window_with("tabs-icons = false\ntabs-extensions = false\ntabs-mark-modified = false\n");
    assert_eq!(
        (name_in(&rt, "a.ts"), name_in(&rt, "b.ts")),
        ("a".into(), "b".into())
    );
    assert!(!has(&rt, &icon(&rt)) && has(&rt, &close(&rt)));
    assert!(button_of(&rt, "a.ts").contains("Close a.ts"));

    let (_project, rt) = window_with("tabs-close-button = \"left\"\n");
    assert!(left(&rt, &close(&rt)) < left(&rt, &icon(&rt)));

    // A pin says that the tab is pinned, so it stays.
    let (_project, mut rt) = window_with("tabs-close-button = \"hidden\"\n");
    assert!(!has(&rt, &close(&rt)));
    choose(&mut rt, "a.ts", "pin");
    settle(&mut rt, 2);
    assert!(button_of(&rt, "a.ts").contains("Unpin a.ts"));
}

/// ED-15: a name that begins with a dot has no extension to hide.
#[test]
fn e53_the_extension_of_a_name() {
    let names = ["a.ts", "a.test.ts", ".gitignore", "Makefile"];
    let shown = names.map(looks::without_extension);
    assert_eq!(shown, ["a", "a.test", ".gitignore", "Makefile"]);
}

/// ED-12: the tabs are in the order of the alphabet, the pinned ones among themselves, however they opened or where they
/// were dragged.
#[test]
fn e53_the_tabs_are_in_the_order_of_the_alphabet() {
    let all = ["c.ts", "B.ts", "a.ts", "d.ts"];
    let project = files(&all).settings("[editor]\ntabs-sort-alphabetically = true\n");
    let mut rt = with_tabs(&project, &all);
    assert_eq!(names(&rt), ["a.ts", "B.ts", "c.ts", "d.ts"]);
    let to = half(&rt, "a.ts", false);
    drag_to(&mut rt, "d.ts", to);
    drop_at(&mut rt, to);
    settle(&mut rt, 2);
    assert_eq!(names(&rt), ["a.ts", "B.ts", "c.ts", "d.ts"]);
    for name in ["d.ts", "B.ts"] {
        choose(&mut rt, name, "pin");
        settle(&mut rt, 2);
    }
    assert_eq!(names(&rt), ["B.ts", "d.ts", "a.ts", "c.ts"]);
}

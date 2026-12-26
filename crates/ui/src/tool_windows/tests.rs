//! The tests of the tool windows on `rune::Runtime` without a window (RU-4, RU-9), with the core on a temporary
//! project (`crate::testing`) and the sample plugin of the tool windows (`sample`): what the window asks the plugin,
//! what it draws and what it tells the plugin when a person clicks, presses keys and types.

use rune::{Key, KeyEvent, Mods, Runtime};
use webcyclone_core::{
    SettingsLayer,
    api::{settings::Settings as _, values::Value},
};

use super::{
    action_key, content_key, form_view, menu, options, row_key,
    sample::{self, FORM, LIST, SampleLog, Size, TABLE, TEXT, TREE},
    speed_search::search_key,
    table_view, title_key, view,
};
use crate::testing::{
    SAMPLE_TITLE, SAMPLE_WINDOW, TestProject, click, element_text, headless, press_keys,
    register_sample, sample_views, settle, shown_in_menu, wait_until,
};
use crate::{menus::Line, window::State};

/// RU-4: a tool window a plugin opens at the start is in its place with its title, and the native views of the plugin
/// reach the tool windows of the window.
#[test]
fn ru4_a_tool_window_of_a_plugin_is_in_its_place_with_its_title() {
    let project = TestProject::new().with_plugins(register_sample, sample_views);
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    settle(&mut rt, 2);
    assert_eq!(rt.state.shell.shown, [SAMPLE_WINDOW]);
    assert!(rt.find("place-left").is_some(), "the place at the left");
    let title = element_text(&rt, &title_key(SAMPLE_WINDOW));
    let title = title.expect("the title of the window");
    assert!(
        title.contains(SAMPLE_TITLE),
        "a screen reader reads the title: {title}"
    );
    // The ones of the plugin, and the window Notifications of the core.
    assert_eq!(rt.state.tool_windows.native_views.len(), 2);
    // The host made the view of the window and draws it in its place (docs/decisions/0052).
    assert!(rt.find("sample-view").is_some(), "the native view is drawn");
}

/// The window with the sample plugin of the tool windows and the log of what it was told.
fn open(size: Size) -> (TestProject, Runtime<State>, SampleLog) {
    let project = TestProject::new();
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    let log = SampleLog::default();
    let project_of = rt.state.project.clone().expect("the project");
    let errors = sample::register(&project_of.registry, &project_of.host, size, log.clone());
    assert!(errors.is_empty(), "{errors:?}");
    (project, rt, log)
}

/// Shows a window of the sample plugin as the plugin does (`tool-windows.show`).
fn show(rt: &mut Runtime<State>, window: &str) {
    let project = rt.state.project.clone().expect("the project");
    project
        .host
        .tool_windows
        .show(window.into(), false)
        .expect("shown");
    wait_until(rt, &format!("{window} is shown"), |s| {
        s.shell.shown.iter().any(|shown| shown == window)
    });
}

fn rows(rt: &Runtime<State>, window: &str) -> Vec<String> {
    rt.state.tool_windows.rows(window)
}

fn key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 1);
}

fn wait_for_log(rt: &mut Runtime<State>, log: &SampleLog, line: &str) {
    wait_until(
        rt,
        &format!("the plugin is told {line:?}: {:?}", log.lines()),
        |_| log.has(line),
    );
}

/// RU-4, PL-9, UI-2: a tree asks its plugin for the top level when it is shown and draws its rows; a click on the
/// arrow of a node expands it and the window asks for its children; a click selects a node and tells the plugin, a
/// double click activates it.
#[test]
fn ru4_a_tree_asks_for_its_levels_and_tells_the_plugin_what_the_person_does() {
    let (_project, mut rt, log) = open(Size::default());
    assert!(
        rows(&rt, TREE).is_empty(),
        "nothing is asked before it is shown"
    );
    show(&mut rt, TREE);
    wait_until(&mut rt, "the top level", |s| {
        s.tool_windows.rows(TREE).len() == 3
    });
    assert_eq!(rows(&rt, TREE), ["dir-0", "dir-1", "dir-2"]);
    let tree = element_text(&rt, &content_key(TREE)).expect("the window");
    assert!(
        tree.contains("\"tree-item\""),
        "rows are tree items: {tree}"
    );

    click(&mut rt, &format!("{}/chevron", row_key(TREE, "dir-0")));
    wait_until(&mut rt, "the children of dir-0", |s| {
        s.tool_windows.rows(TREE).len() == 5
    });
    assert_eq!(
        rows(&rt, TREE),
        ["dir-0", "  file-0.ts", "  file-1.ts", "dir-1", "dir-2"]
    );
    wait_for_log(&mut rt, &log, "event tw.tree expanded dir-0");

    click(&mut rt, &row_key(TREE, "dir-0/file-1.ts"));
    wait_for_log(&mut rt, &log, "event tw.tree selected dir-0/file-1.ts");
    assert_eq!(rt.state.tool_windows.selected_row(TREE), Some(2));
    assert!(
        rt.state.shell.places.has_focus(TREE),
        "the press gave it the focus"
    );
    let row = element_text(&rt, &row_key(TREE, "dir-0/file-1.ts")).expect("the row");
    assert!(row.contains("\"selected\""), "{row}");

    click(&mut rt, &row_key(TREE, "dir-0/file-1.ts"));
    wait_for_log(&mut rt, &log, "event tw.tree activated dir-0/file-1.ts");
}

/// RU-4, UI-2: the keys of a tree with the focus move the selection over what is shown, Right expands and goes in,
/// Left collapses and goes out, Enter activates, Space checks the check box of a node.
#[test]
fn ru4_ui2_the_keys_of_a_tree_move_expand_collapse_activate_and_check() {
    let (_project, mut rt, log) = open(Size::default());
    show(&mut rt, TREE);
    wait_until(&mut rt, "the top level", |s| {
        s.tool_windows.rows(TREE).len() == 3
    });
    click(&mut rt, &row_key(TREE, "dir-0"));
    key(&mut rt, Key::Right);
    wait_until(&mut rt, "dir-0 expanded", |s| {
        s.tool_windows.rows(TREE).len() == 5
    });
    key(&mut rt, Key::Right);
    assert_eq!(
        rt.state.tool_windows.selected_element(TREE).as_deref(),
        Some("dir-0/file-0.ts")
    );
    key(&mut rt, Key::Down);
    assert_eq!(
        rt.state.tool_windows.selected_element(TREE).as_deref(),
        Some("dir-0/file-1.ts")
    );
    key(&mut rt, Key::Enter);
    wait_for_log(&mut rt, &log, "event tw.tree activated dir-0/file-1.ts");
    key(&mut rt, Key::Left);
    assert_eq!(
        rt.state.tool_windows.selected_element(TREE).as_deref(),
        Some("dir-0")
    );
    key(&mut rt, Key::Left);
    assert_eq!(rows(&rt, TREE).len(), 3, "collapsed");
    key(&mut rt, Key::End);
    assert_eq!(
        rt.state.tool_windows.selected_element(TREE).as_deref(),
        Some("dir-2")
    );
    key(&mut rt, Key::Text(" ".into()));
    wait_for_log(&mut rt, &log, "event tw.tree checked dir-2 true");
    key(&mut rt, Key::Home);
    assert_eq!(
        rt.state.tool_windows.selected_element(TREE).as_deref(),
        Some("dir-0")
    );
}

/// RU-4, AR-5: the title of a tree has the buttons of its plugin: a command that is not in the registry has none, one
/// that takes the selected element is inactive without one; a press runs the command with the element; «—» is there.
#[test]
fn ru4_ar5_the_title_has_the_buttons_of_the_plugin_and_a_button_runs_its_command() {
    let (_project, mut rt, log) = open(Size::default());
    show(&mut rt, TREE);
    wait_until(&mut rt, "the top level", |s| {
        s.tool_windows.rows(TREE).len() == 3
    });
    assert!(
        rt.find(&action_key(TREE, sample::REFRESH)).is_some(),
        "Refresh"
    );
    assert!(
        rt.find(&action_key(TREE, "tw.nowhere")).is_none(),
        "no button of a command that is not there"
    );
    let open = element_text(&rt, &action_key(TREE, sample::OPEN)).expect("Open");
    assert!(
        open.contains("\"disabled\""),
        "inactive without a selection: {open}"
    );
    let hide = element_text(&rt, &super::view::minimize_key(TREE)).expect("the button «—»");
    assert!(hide.contains("Hide"), "{hide}");

    click(&mut rt, &row_key(TREE, "dir-1"));
    settle(&mut rt, 1);
    let open = element_text(&rt, &action_key(TREE, sample::OPEN)).expect("Open");
    assert!(
        !open.contains("\"disabled\""),
        "active with a selection: {open}"
    );
    click(&mut rt, &action_key(TREE, sample::OPEN));
    wait_for_log(&mut rt, &log, "command tw.open element=dir-1");

    // Refresh asks for the content again: the tree is there again with its selection.
    click(&mut rt, &action_key(TREE, sample::REFRESH));
    wait_for_log(&mut rt, &log, "command tw.refresh");
    settle(&mut rt, 2);
    assert_eq!(
        rt.state.tool_windows.selected_element(TREE).as_deref(),
        Some("dir-1")
    );
}

/// RU-4, UI-23: the right button on a row selects it and opens the menu of the window with the items of the plugin
/// in their groups, a line between two groups; an item runs its command with the element of the row.
#[test]
fn ru4_ui23_the_menu_of_the_right_button_runs_a_command_on_the_row() {
    let (_project, mut rt, log) = open(Size::default());
    show(&mut rt, TREE);
    wait_until(&mut rt, "the top level", |s| {
        s.tool_windows.rows(TREE).len() == 3
    });
    let (x, y) = rt.find(&row_key(TREE, "dir-2")).expect("the row");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt, 1);
    assert_eq!(
        rt.state.tool_windows.selected_element(TREE).as_deref(),
        Some("dir-2")
    );
    let lines = rt.state.tool_windows.menu(TREE).expect("the menu is open");
    let shown = shown_in_menu(&lines);
    assert_eq!(shown, ["Open", "—", "Rename…", "Delete"]);
    let drawn = element_text(&rt, &menu::menu_key(TREE)).expect("the menu is drawn");
    assert!(
        drawn.contains("\"menu\"") && drawn.contains("Rename…"),
        "{drawn}"
    );
    click(&mut rt, &menu::menu_item_key(TREE, sample::RENAME));
    wait_for_log(&mut rt, &log, "command tw.rename element=dir-2");
    assert!(
        rt.state.tool_windows.menu(TREE).is_none(),
        "the menu closes"
    );
}

/// The contract (docs/decisions/0194), UI-11, U1: the menu of the title has the items of the plugins, then what every
/// window has. It hangs under its button "⋮", an item of a setting has a mark while the setting is on, and its command
/// turns it.
#[test]
fn api_ui11_the_button_of_the_title_opens_the_menu_of_the_window() {
    let shown = |rt: &Runtime<State>| -> Vec<String> {
        let lines = rt.state.tool_windows.menu(LIST).expect("the menu is open");
        let lines = lines.iter().map(|line| match line {
            Line::Separator => "—".to_owned(),
            Line::Item(item) => format!("{} {:?}", item.title, item.is_checked),
            Line::Submenu { title, .. } => format!("{title} ▸"),
        });
        lines.collect()
    };
    let (_project, mut rt, _log) = open(Size::default());
    show(&mut rt, LIST);
    wait_until(&mut rt, "the list", |s| s.tool_windows.has_content(LIST));
    settle(&mut rt, 2);
    let button = view::options_key(LIST);
    click(&mut rt, &button);
    settle(&mut rt, 2);
    assert_eq!(
        shown(&rt),
        [
            "Refresh None",
            "—",
            "Enable Preview Tab Some(false)",
            "—",
            "Move To ▸",
            "View Mode ▸",
            "Resize ▸",
            "—",
            "Hide None"
        ]
    );
    let under = crate::testing::rect(&rt, &button);
    let menu = crate::testing::rect(&rt, &menu::menu_key(LIST));
    assert!(menu[1] >= under[1] + under[3], "{menu:?} under {under:?}");

    let item = menu::menu_item_key(LIST, "editor.toggle-tabs-preview");
    click(&mut rt, &item);
    assert!(rt.state.tool_windows.menu(LIST).is_none(), "it closes");
    wait_until(&mut rt, "the setting is on", |s| {
        let settings = &s.project.as_ref().expect("the project").settings;
        matches!(
            settings.get("editor.tabs-preview".into()),
            Ok(Value::Boolean(true))
        )
    });
    settle(&mut rt, 2);
    click(&mut rt, &button);
    settle(&mut rt, 2);
    assert_eq!(shown(&rt)[2], "Enable Preview Tab Some(true)");
    let drawn = element_text(&rt, &item).expect("the item is drawn");
    assert!(drawn.contains("checked"), "{drawn}");
    key(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    assert!(rt.state.tool_windows.menu(LIST).is_none());
}

/// Whether the whole row is in sight in the tree.
fn is_in_sight(rt: &Runtime<State>, row: &str) -> bool {
    let window = crate::testing::rect(rt, &view::rows_key(TREE));
    rt.presented(&row_key(TREE, row)).is_some_and(|(row, _)| {
        row[1] >= window[1] - 0.5 && row[1] + row[3] <= window[1] + window[3] + 0.5
    })
}

/// RU-4, UI-2: the window goes to the row that a key or the plugin selects, also when the rows are fresh, and when they
/// come again in the same frame; then the person scrolls as they like.
#[test]
fn ru4_ui2_the_selected_row_is_scrolled_into_sight() {
    let size = Size {
        top: 90,
        ..Size::default()
    };
    let (_project, mut rt, _log) = open(size);
    show(&mut rt, TREE);
    wait_until(&mut rt, "the top level", |s| {
        s.tool_windows.rows(TREE).len() == 90
    });
    click(&mut rt, &row_key(TREE, "dir-0"));
    settle(&mut rt, 2);
    assert!(is_in_sight(&rt, "dir-0") && !is_in_sight(&rt, "dir-89"));
    for (press, row) in [
        (Key::End, "dir-89"),
        (Key::Up, "dir-88"),
        (Key::Home, "dir-0"),
    ] {
        key(&mut rt, press.clone());
        settle(&mut rt, 2);
        assert_eq!(selected(&rt).as_deref(), Some(row), "{press:?}");
        assert!(is_in_sight(&rt, row), "{press:?}");
    }
    for _ in 0..45 {
        key(&mut rt, Key::Down);
    }
    settle(&mut rt, 2);
    assert_eq!(selected(&rt).as_deref(), Some("dir-45"));
    assert!(is_in_sight(&rt, "dir-45"), "one row after another");

    let windows = rt.state.project.as_ref().unwrap().host.tool_windows.clone();
    windows.select(TREE.into(), "dir-80".into()).unwrap();
    wait_until(&mut rt, "the row of the plugin", |s| {
        s.tool_windows.selected_element(TREE).as_deref() == Some("dir-80")
    });
    settle(&mut rt, 2);
    assert!(is_in_sight(&rt, "dir-80"), "the rows are fresh");
    windows.refresh(TREE.into(), None).unwrap();
    windows.select(TREE.into(), "dir-2".into()).unwrap();
    wait_until(&mut rt, "the other row of the plugin", |s| {
        s.tool_windows.selected_element(TREE).as_deref() == Some("dir-2")
    });
    settle(&mut rt, 30);
    assert!(is_in_sight(&rt, "dir-2"), "the rows came again");

    // The wish is over: the window stays where the person scrolls it.
    rt.update(|_, tx| tx.scroll_to_y(view::rows_key(TREE), 1_000.));
    settle(&mut rt, 5);
    assert!(!is_in_sight(&rt, "dir-2"));
}

/// RU-4, PL-9: a table asks for the pages around the rows in sight and draws them, a click on a sortable title sorts
/// the rows, a check box tells the plugin, a row is selected by a click.
#[test]
fn ru4_pl9_a_table_draws_its_pages_sorts_and_tells_the_check_boxes() {
    let (_project, mut rt, log) = open(Size::default());
    show(&mut rt, TABLE);
    wait_until(&mut rt, "the first rows", |s| {
        s.tool_windows.has_content(TABLE)
    });
    settle(&mut rt, 2);
    let first = element_text(&rt, &table_view::table_row_key(TABLE, 0)).expect("the first row");
    assert!(
        first.contains("row 000000") && first.contains("0"),
        "{first}"
    );
    assert!(
        rt.find(&table_view::table_row_key(TABLE, 200)).is_none(),
        "only the rows in sight are built"
    );

    // Ascending, then descending: the plugin answers with its last rows first.
    click(&mut rt, &table_view::column_key(TABLE, "name"));
    click(&mut rt, &table_view::column_key(TABLE, "name"));
    wait_until(&mut rt, "the rows in the new order", |s| {
        s.tool_windows.has_content(TABLE)
    });
    let mut first = String::new();
    for _ in 0..200 {
        settle(&mut rt, 1);
        first = element_text(&rt, &table_view::table_row_key(TABLE, 0)).unwrap_or_default();
        if first.contains("row 000249") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(first.contains("row 000249"), "descending: {first}");
    let header = element_text(&rt, &table_view::column_key(TABLE, "name")).expect("the title");
    assert!(header.contains("descending"), "{header}");

    click(&mut rt, &table_view::table_row_key(TABLE, 1));
    wait_for_log(&mut rt, &log, "event tw.table selected row-248");
    click(
        &mut rt,
        &format!("{}/check-2", table_view::table_row_key(TABLE, 1)),
    );
    wait_for_log(&mut rt, &log, "event tw.table checked row-248/done false");
}

/// RU-4, PL-9: a form draws the fields of the plugin, checks them while the person types — a required field, the
/// limits of a number — and its button runs the command of the plugin with the values.
#[test]
fn ru4_pl9_a_form_checks_its_fields_and_runs_the_command_with_their_values() {
    let (_project, mut rt, log) = open(Size::default());
    show(&mut rt, FORM);
    wait_until(&mut rt, "the form", |s| s.tool_windows.has_content(FORM));
    settle(&mut rt, 2);
    let button = element_text(&rt, &form_view::submit_key(FORM)).expect("the button");
    assert!(
        button.contains("\"disabled\""),
        "the required name is empty: {button}"
    );

    click(&mut rt, &form_view::input_key(FORM, "count"));
    rt.key(KeyEvent {
        key: Key::Text("5".into()),
        mods: Mods::default(),
    });
    settle(&mut rt, 2);
    let problem = element_text(&rt, &form_view::problem_key(FORM, "count")).expect("the problem");
    assert!(problem.contains("At most 10"), "{problem}");
    rt.key(KeyEvent {
        key: Key::Backspace,
        mods: Mods::default(),
    });
    settle(&mut rt, 2);
    assert!(
        rt.find(&form_view::problem_key(FORM, "count")).is_none(),
        "15 → 1 is fine"
    );

    click(&mut rt, &form_view::input_key(FORM, "name"));
    rt.paste("notes");
    settle(&mut rt, 2);
    click(&mut rt, &form_view::input_key(FORM, "force"));
    click(&mut rt, &form_view::submit_key(FORM));
    wait_for_log(
        &mut rt,
        &log,
        "command tw.submit name=notes count=1 force=true kind=file",
    );
}

/// RU-4, UI-2: a text is drawn by lines, a list by items with their details.
#[test]
fn ru4_ui2_a_text_and_a_list_show_what_the_plugin_gives() {
    let (_project, mut rt, _log) = open(Size::default());
    show(&mut rt, TEXT);
    show(&mut rt, LIST);
    wait_until(&mut rt, "the text and the list", |s| {
        s.tool_windows.has_content(TEXT) && s.tool_windows.has_content(LIST)
    });
    settle(&mut rt, 2);
    let text = element_text(&rt, &content_key(TEXT)).expect("the text");
    assert!(text.contains("second line"), "{text}");
    let list = element_text(&rt, &content_key(LIST)).expect("the list");
    assert!(
        list.contains("\"list-item\"") && list.contains("item 1"),
        "{list}"
    );
}

/// RU-4, PL-9: the plugin selects a node (`tool-windows.select`): the node is selected without telling the plugin, it
/// chose it itself; a node in a collapsed directory that the window has seen is shown, the directory expanded again.
#[test]
fn ru4_pl9_the_plugin_selects_a_node_and_the_ones_above_it_are_expanded() {
    let (_project, mut rt, log) = open(Size::default());
    show(&mut rt, TREE);
    wait_until(&mut rt, "the top level", |s| {
        s.tool_windows.rows(TREE).len() == 3
    });
    click(&mut rt, &format!("{}/chevron", row_key(TREE, "dir-1")));
    wait_until(&mut rt, "the children of dir-1", |s| {
        s.tool_windows.rows(TREE).len() == 5
    });
    click(&mut rt, &format!("{}/chevron", row_key(TREE, "dir-1")));
    assert_eq!(rows(&rt, TREE).len(), 3, "collapsed");
    let project = rt.state.project.clone().expect("the project");
    let select = |node: &str| {
        let tool_windows = &project.host.tool_windows;
        tool_windows
            .select(TREE.into(), node.into())
            .expect("selected");
    };
    select("dir-1/file-0.ts");
    wait_until(&mut rt, "the node is selected", |s| {
        s.tool_windows.selected_element(TREE).as_deref() == Some("dir-1/file-0.ts")
    });
    assert_eq!(
        rows(&rt, TREE),
        ["dir-0", "dir-1", "  file-0.ts", "  file-1.ts", "dir-2"]
    );
    select("dir-2");
    wait_until(&mut rt, "the other node is selected", |s| {
        s.tool_windows.selected_element(TREE).as_deref() == Some("dir-2")
    });
    settle(&mut rt, 3);
    let told = log.lines();
    assert!(
        !told.iter().any(|line| line.contains("selected")),
        "{told:?}"
    );
}

/// What the native view of [`host_views`] was told: the commands, what the input method composed, the texts it got.
static TOLD: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// The window of the sample plugin with a view that has two tabs of content, does one command, takes the input
/// method and draws a text of its plugin.
fn host_views(
    _registry: &webcyclone_core::Registry,
    _host: &webcyclone_core::api::Host,
) -> (
    Vec<webcyclone_view_api::NativeViews>,
    Vec<webcyclone_core::api::errors::ApiError>,
) {
    use std::cell::RefCell;
    use webcyclone_view_api::{ContentTab, ContentTabs, NativeView, NativeViews, Texts};

    #[derive(Default)]
    struct Host {
        tab: RefCell<String>,
        texts: RefCell<Option<Texts>>,
    }

    fn told(line: String) {
        TOLD.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(line);
    }

    impl NativeView for Host {
        fn title(&self) -> String {
            SAMPLE_TITLE.into()
        }

        fn view(&self, look: &webcyclone_view_api::Look) -> rune::El {
            let title = self
                .texts
                .borrow()
                .as_ref()
                .map(|texts| texts("title"))
                .unwrap_or_default();
            rune::text(format!("{} in {}", title, self.tab.borrow()))
                .key("host-view")
                .color(look.text())
        }

        fn run(
            &self,
            command: &str,
            _args: Vec<webcyclone_core::api::commands::Argument>,
        ) -> Result<(), webcyclone_core::api::errors::ApiError> {
            if command != "sample.do" {
                return Err(webcyclone_view_api::not_open(command));
            }
            told(format!("run {command}"));
            Ok(())
        }

        fn ime(&self, ime: &rune::Ime) -> bool {
            if let rune::Ime::Commit(text) = ime {
                told(format!("ime {text}"));
            }
            true
        }

        fn texts(&self, texts: Texts) {
            *self.texts.borrow_mut() = Some(texts);
        }

        fn content_tabs(&self) -> Option<ContentTabs> {
            let tab = |id: &str| ContentTab {
                id: id.into(),
                label: id.to_uppercase(),
            };
            Some(ContentTabs {
                tabs: vec![tab("one"), tab("two")],
                selected: self.tab.borrow().clone(),
            })
        }

        fn select_tab(&self, id: &str) -> Result<(), webcyclone_core::api::errors::ApiError> {
            *self.tab.borrow_mut() = id.to_owned();
            Ok(())
        }
    }

    let mut views = NativeViews::new();
    views.add(SAMPLE_WINDOW, |_key: &str| {
        let view = Host::default();
        *view.tab.borrow_mut() = "one".into();
        Box::new(view) as Box<dyn NativeView>
    });
    (vec![views], Vec::new())
}

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    struct Unpark(std::thread::Thread);

    impl std::task::Wake for Unpark {
        fn wake(self: std::sync::Arc<Self>) {
            self.0.unpark();
        }
    }

    let waker = std::task::Waker::from(std::sync::Arc::new(Unpark(std::thread::current())));
    let mut context = std::task::Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        if let std::task::Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
        std::thread::park();
    }
}

/// RU-4, RU-7, UI-25, AR-3: the host of the native views gives a view the texts of its plugin, draws the tabs of its
/// content in the title — a click and `ui.next-tool-window-tab` show another —, does the command a handler of the
/// plugin passes to the view on the main thread, refuses a command no view does, and gives what the input method
/// composed to the view of the window with the focus.
#[test]
fn ru4_ru7_the_host_gives_a_view_its_texts_tabs_commands_and_input_method() {
    let project = TestProject::new().with_plugins(register_sample, host_views);
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the view is made", |s| s.project.is_some());
    settle(&mut rt, 2);
    let view = element_text(&rt, "host-view").expect("the view");
    assert!(
        view.contains("Sample in one"),
        "the text of its plugin: {view}"
    );
    rt.update(|s, tx| {
        assert!(
            !super::ime(s, &rune::Ime::Commit("x".into()), tx),
            "no window has the focus"
        );
    });
    let tab = super::content_tab_key(SAMPLE_WINDOW, "two");
    let two = element_text(&rt, &tab).expect("the tab two in the title");
    assert!(two.contains("TWO") && two.contains("\"tab\""), "{two}");
    click(&mut rt, &tab);
    settle(&mut rt, 1);
    assert!(
        element_text(&rt, "host-view")
            .unwrap_or_default()
            .contains("in two")
    );
    rt.update(|s, tx| {
        let done =
            crate::window::run_command(s, crate::plugin::NEXT_TOOL_WINDOW_TAB, Vec::new(), tx);
        assert!(done.is_ok(), "{done:?}");
    });
    settle(&mut rt, 1);
    assert!(
        element_text(&rt, "host-view")
            .unwrap_or_default()
            .contains("in one"),
        "round to the first"
    );

    let commands = rt.state.tool_windows.native_views[0].main_thread();
    let asked = std::thread::spawn(move || {
        let done = block_on(commands.run("sample.do".into(), Vec::new()));
        let refused = block_on(commands.run("sample.other".into(), Vec::new()));
        (done, refused)
    });
    wait_until(&mut rt, "the view did the command", |_| asked.is_finished());
    let (done, refused) = asked.join().expect("the thread");
    assert_eq!(done, Ok(()));
    assert_eq!(
        refused.expect_err("no view does it").code,
        webcyclone_view_api::NOT_OPEN
    );

    click(&mut rt, "host-view");
    settle(&mut rt, 1);
    rt.update(|s, tx| {
        assert!(
            super::ime(s, &rune::Ime::Commit("é".into()), tx),
            "the view with the focus takes it"
        );
    });
    let told = TOLD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    assert_eq!(told, ["run sample.do", "ime é"]);
}

thread_local! {
    /// What the field of [`fielded_views`] told its view that was typed. A view is made on the thread of its test.
    static TYPED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The list and the field of [`fielded_views`].
const LIST_OF_THE_VIEW: &str = "fielded-list";
const FIELD_OF_THE_VIEW: &str = "fielded-field";
/// Its button, which runs the command that hides the window.
const BUTTON_OF_THE_VIEW: &str = "fielded-button";

thread_local! {
    /// What the window does for the last [`fielded_views`].
    static HOST_OF_THE_VIEW: std::cell::RefCell<Option<std::rc::Rc<dyn webcyclone_view_api::ViewHost>>> =
        const { std::cell::RefCell::new(None) };
}

/// A native view with a list that takes the focus and opens a menu, a field for a text and a button (RS-2).
fn fielded_views(
    registry: &webcyclone_core::Registry,
    host: &webcyclone_core::api::Host,
) -> (
    Vec<webcyclone_view_api::NativeViews>,
    Vec<webcyclone_core::api::errors::ApiError>,
) {
    use std::{cell::RefCell, rc::Rc};

    use rune::{PointerHandler, TextEdit, TextStyle, Tx, TxHandler};
    use webcyclone_core::api::storage::{Storage, Store};
    use webcyclone_view_api::{Look, MenuLine, NativeView, NativeViews, ViewHost};

    use crate::testing::SAMPLE_TOGGLE;

    struct Fielded {
        edit: TextEdit,
        host: RefCell<Option<Rc<dyn ViewHost>>>,
        storage: std::sync::Arc<dyn Storage>,
    }

    impl NativeView for Fielded {
        fn title(&self) -> String {
            SAMPLE_TITLE.into()
        }

        fn view(&self, _look: &Look) -> rune::El {
            let host = self.host.borrow().clone().expect("the host");
            let (menu, button) = (host.clone(), host.clone());
            let input = rune::text_input(&self.edit, TextStyle::new(13., 400.))
                .key(FIELD_OF_THE_VIEW)
                .size(100., 24.);
            let item = |command: &str, available| MenuLine::Item {
                command: command.into(),
                title: format!("Title of {command}"),
                available,
            };
            let lines = vec![
                item("sample.other", false),
                MenuLine::Separator,
                item(SAMPLE_TOGGLE, true),
                MenuLine::Submenu {
                    name: "more".into(),
                    title: "More".into(),
                    lines: vec![item("sample.deep", false), item(SAMPLE_TOGGLE, true)],
                },
            ];
            rune::col()
                .child(
                    rune::el()
                        .key(LIST_OF_THE_VIEW)
                        .focusable(true)
                        .size(100., 40.)
                        .on_secondary_press_local_handler(PointerHandler::any(
                            move |press, _tx: &mut Tx| {
                                let at = press.window();
                                menu.open_menu((at.x, at.y), lines.clone());
                            },
                        )),
                )
                .child(host.field(FIELD_OF_THE_VIEW, input))
                .child(
                    rune::el()
                        .key(BUTTON_OF_THE_VIEW)
                        .size(100., 24.)
                        .on_press(TxHandler::any(move |_tx: &mut Tx| {
                            button.run(SAMPLE_TOGGLE);
                        })),
                )
        }

        fn host(&self, host: Rc<dyn ViewHost>) {
            HOST_OF_THE_VIEW.set(Some(host.clone()));
            *self.host.borrow_mut() = Some(host);
        }

        fn focus_key(&self) -> Option<String> {
            Some(LIST_OF_THE_VIEW.into())
        }

        fn field(&mut self, key: &str) -> Option<&mut TextEdit> {
            (key == FIELD_OF_THE_VIEW).then_some(&mut self.edit)
        }

        fn typed(&self, key: &str) {
            let told = format!("{key}: {}", self.edit.text);
            TYPED.with_borrow_mut(|typed| typed.push(told));
        }

        fn closes(&self) {
            let text = Some(self.edit.text.clone());
            let kept = self.storage.set(Store::Project, "typed".into(), text);
            kept.expect("the store");
        }
    }

    let mut views = NativeViews::new();
    let storage = registry.host_of(host, "sample").storage;
    views.add(SAMPLE_WINDOW, move |_key: &str| {
        Box::new(Fielded {
            edit: TextEdit::new(String::new()),
            host: RefCell::default(),
            storage: storage.clone(),
        }) as Box<dyn NativeView>
    });
    (vec![views], Vec::new())
}

fn open_fielded() -> (TestProject, Runtime<State>) {
    let project = TestProject::new().with_plugins(register_sample, fielded_views);
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the view is made", |s| s.project.is_some());
    settle(&mut rt, 2);
    (project, rt)
}

fn has_focus(rt: &Runtime<State>, key: &str) -> bool {
    crate::testing::element(rt, key).focused
}

/// RS-2, UI-27: a native view has a field for a text: what a person types is in the text of the view, and the view is told
/// at every sign; the focus given to its window comes to the element the view names.
#[test]
fn rs2_ui27_a_native_view_has_a_field_and_the_focus_where_it_wants_it() {
    let (_project, mut rt) = open_fielded();
    assert!(!has_focus(&rt, LIST_OF_THE_VIEW));
    rt.update(|s, tx| super::take_focus(s, SAMPLE_WINDOW, tx));
    settle(&mut rt, 3);
    assert!(has_focus(&rt, LIST_OF_THE_VIEW), "not the window around it");
    click(&mut rt, FIELD_OF_THE_VIEW);
    settle(&mut rt, 3);
    assert!(has_focus(&rt, FIELD_OF_THE_VIEW), "the person chose it");
    key(&mut rt, Key::Text("a".into()));
    key(&mut rt, Key::Text("b".into()));
    let typed = TYPED.with_borrow(Vec::clone);
    assert_eq!(typed, ["fielded-field: a", "fielded-field: ab"]);
    let shown = crate::testing::element(&rt, FIELD_OF_THE_VIEW).text;
    assert_eq!(shown.as_deref(), Some("ab"));
}

/// U27, PL-13: a native view gives what it keeps when the program quits and when its window closes, and the store of its
/// plugin is written with it.
#[test]
fn u27_pl13_a_native_view_keeps_what_it_has_at_the_close() {
    let ends: [fn(&mut State); 2] = [crate::testing::quit, crate::projects::closed];
    for end in ends {
        let (project, mut rt) = open_fielded();
        click(&mut rt, FIELD_OF_THE_VIEW);
        key(&mut rt, Key::Text("a".into()));
        end(&mut rt.state);
        let stores = project.paths().plugin_data().join("sample/projects");
        let kept = || {
            let files = std::fs::read_dir(&stores).into_iter().flatten().flatten();
            let texts = files.filter_map(|file| std::fs::read_to_string(file.path()).ok());
            texts.collect::<String>().contains("typed = \"a\"")
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !kept() {
            assert!(std::time::Instant::now() < deadline, "it is not written");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

/// RS-2, UI-23, UI-27: a native view opens a menu at the pointer with lines of its own: it is drawn as the menu of a tree,
/// has the keys while it is open, Escape gives the focus back to the view, Enter runs the command of the item.
#[test]
fn rs2_ui27_a_native_view_opens_a_menu() {
    let (_project, mut rt) = open_fielded();
    let open_menu = |rt: &mut Runtime<State>| {
        let (x, y) = rt.find(LIST_OF_THE_VIEW).expect("the list");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(rt, 3);
        (x, y)
    };
    let (x, y) = open_menu(&mut rt);
    let lines = rt.state.tool_windows.menu(SAMPLE_WINDOW).expect("the menu");
    let shown = shown_in_menu(&lines);
    let expected = [
        "Title of sample.other (off)",
        "—",
        "Title of sample.toggle",
        "More ▸ Title of sample.deep (off), Title of sample.toggle",
    ];
    assert_eq!(shown, expected);
    let menu = crate::testing::rect(&rt, &menu::menu_key(SAMPLE_WINDOW));
    assert!(
        (menu[0] - x).abs() < 2. && (menu[1] - y).abs() < 2.,
        "{menu:?}"
    );
    // The gray item does nothing, and the menu stays.
    click(&mut rt, &menu::menu_item_key(SAMPLE_WINDOW, "sample.other"));
    settle(&mut rt, 2);
    assert!(rt.state.tool_windows.menu(SAMPLE_WINDOW).is_some());
    assert!(!has_focus(&rt, LIST_OF_THE_VIEW), "the menu has the keys");
    key(&mut rt, Key::Escape);
    settle(&mut rt, 3);
    assert!(rt.state.tool_windows.menu(SAMPLE_WINDOW).is_none());
    assert!(has_focus(&rt, LIST_OF_THE_VIEW), "the view has them again");
    assert_eq!(rt.state.shell.shown, [SAMPLE_WINDOW]);
    open_menu(&mut rt);
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Enter);
    wait_until(&mut rt, "the command hides the window", |s| {
        s.shell.shown.is_empty()
    });
}

/// U8 (docs/decisions/0189): a native view gives a menu with a submenu. The arrows go into it and back, the pointer opens
/// it and closes it, a press beside both closes the menu, and an item in it runs its command.
#[test]
fn u8_the_menu_of_a_native_view_has_a_submenu() {
    let (_project, mut rt) = open_fielded();
    let more = menu::submenu_key(SAMPLE_WINDOW, "more");
    let deep = menu::menu_item_key(SAMPLE_WINDOW, "sample.deep");
    let other = menu::menu_item_key(SAMPLE_WINDOW, "sample.other");
    let open_menu = |rt: &mut Runtime<State>| {
        let (x, y) = rt.find(LIST_OF_THE_VIEW).expect("the list");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(rt, 3);
    };
    let is_open = |rt: &Runtime<State>| rt.state.tool_windows.menu(SAMPLE_WINDOW).is_some();
    open_menu(&mut rt);
    let line = crate::testing::element(&rt, &more);
    assert_eq!(line.label.as_deref(), Some("More"));
    assert!(rt.find(&deep).is_none(), "closed at first");
    // Past the gray item to the first one, and to the submenu.
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Right);
    settle(&mut rt, 2);
    let (line, inside) = (
        crate::testing::rect(&rt, &more),
        crate::testing::rect(&rt, &deep),
    );
    assert!(inside[0] >= line[0] + line[2], "{inside:?} beside {line:?}");
    key(&mut rt, Key::Left);
    settle(&mut rt, 2);
    assert!(rt.find(&deep).is_none() && is_open(&rt), "only the submenu");
    key(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    assert!(!is_open(&rt));

    let to = |rt: &mut Runtime<State>, key: &str| {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
        rt.pointer_move(x, y);
        settle(rt, 2);
        (x, y)
    };
    open_menu(&mut rt);
    to(&mut rt, &more);
    let (x, y) = to(&mut rt, &deep);
    // A gray item takes the press and does nothing.
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt, 2);
    assert!(is_open(&rt) && rt.find(&deep).is_some());
    to(&mut rt, &other);
    assert!(rt.find(&deep).is_none(), "the pointer went to another line");
    to(&mut rt, &more);
    let [x, y, width, height] = crate::testing::rect(&rt, "tool-window-submenu-sample.window");
    let (x, y) = (x + width / 2., y + height + 20.);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt, 2);
    assert!(!is_open(&rt), "a press beside both");

    open_menu(&mut rt);
    key(&mut rt, Key::Up);
    key(&mut rt, Key::Enter);
    key(&mut rt, Key::Enter);
    wait_until(&mut rt, "the command hides the window", |s| {
        s.shell.shown.is_empty()
    });
}

/// RS-2, UI-4: the button of a native view runs its command in the view: the focus comes there first when it is
/// elsewhere, so the conditions of the command hold. So it is without the pointer, whose press brings the focus itself.
#[test]
fn rs2_ui4_the_command_of_a_button_runs_with_the_focus_in_its_view() {
    the_command_runs_in_the_view(|rt| {
        let (x, y) = rt.find(BUTTON_OF_THE_VIEW).expect("the button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    });
    the_command_runs_in_the_view(|rt| {
        let host = HOST_OF_THE_VIEW.with_borrow(Clone::clone);
        host.expect("the host").run(crate::testing::SAMPLE_TOGGLE);
        rt.invalidate();
    });
}

fn the_command_runs_in_the_view(ask: impl Fn(&mut Runtime<State>)) {
    let (_project, mut rt) = open_fielded();
    rt.update(|_, tx| tx.blur());
    settle(&mut rt, 2);
    let context = |rt: &mut Runtime<State>| {
        let mut held = false;
        rt.update(|s, tx| {
            let context = crate::palettes::place_keys(s, tx);
            held = context.has_value(crate::key_contexts::TOOL_WINDOW, SAMPLE_WINDOW);
        });
        held
    };
    assert!(!context(&mut rt), "the focus is nowhere");
    // The command hides the window at once, so it is seen before it runs that the focus came.
    ask(&mut rt);
    let mut focused = false;
    for _ in 0..200 {
        rt.frame(1. / 60.);
        if rt.state.shell.shown.is_empty() {
            break;
        }
        focused |= has_focus(&rt, LIST_OF_THE_VIEW);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(rt.state.shell.shown.is_empty(), "the command ran");
    assert!(focused, "in the view");
}

/// RU-4, GIT-1: the statuses of version control change and nothing else does: the rows of the tree are drawn again
/// with their colors and the words a reader hears.
#[test]
fn ru4_git1_new_statuses_draw_the_tree_again() {
    use webcyclone_core::api::vcs::{FileState, FileStatus};

    let size = Size {
        vcs: true,
        ..Size::default()
    };
    let (_project, mut rt, _log) = open(size);
    show(&mut rt, TREE);
    wait_until(&mut rt, "the top level", |s| {
        s.tool_windows.rows(TREE).len() == 3
    });
    settle(&mut rt, 3);
    let row = element_text(&rt, &row_key(TREE, "dir-2")).expect("the row");
    assert!(!row.contains("Modified"), "{row}");
    let vcs = rt
        .state
        .project
        .as_ref()
        .expect("the project")
        .services
        .vcs
        .clone();
    let status = FileStatus {
        path: "dir-2".into(),
        state: FileState::Modified,
    };
    vcs.set_statuses(sample::VCS, vec![status])
        .expect("the statuses");
    let mut row = String::new();
    for _ in 0..400 {
        settle(&mut rt, 1);
        row = element_text(&rt, &row_key(TREE, "dir-2")).unwrap_or_default();
        if row.contains("Modified") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(row.contains("Modified"), "{row}");
}

/// RS-12 (docs/decisions/0173): the title of a tool window has the ground of a bar of tabs and a line under it, its text
/// and the rows have the text color of a panel, in both themes; a button whose command needs a selected element looks as
/// the others.
#[test]
fn rs12_the_title_of_a_tool_window_looks_as_in_main() {
    use webcyclone_core::api::themes::ColorRole;
    let (_project, mut rt, _log) = open(Size::default());
    show(&mut rt, TREE);
    wait_until(&mut rt, "the top level", |s| {
        s.tool_windows.rows(TREE).len() == 3
    });
    for dark in [false, true] {
        rt.update(|s, _| s.look = crate::theme::Look::standard(dark));
        settle(&mut rt, 4);
        let look = rt.state.look.clone();
        let title = crate::testing::element(&rt, &title_key(TREE));
        assert_eq!(title.fill, look.color(ColorRole::TabBarBackground));
        assert_eq!(title.border_color, Some(look.border()), "dark: {dark}");
        let elements = rt.elements();
        let colors = |part: &str| -> Vec<_> {
            let is_in = |it: &&rune::ElementInfo| it.path.contains(part) && it.text.is_some();
            let texts = elements.iter().filter(is_in);
            texts.filter_map(|it| it.text_color).collect()
        };
        let row = row_key(TREE, "dir-1");
        for part in [title_key(TREE), row] {
            let colors = colors(&part);
            assert!(
                colors.first() == Some(&look.panel_text()),
                "{part}, dark: {dark}: {colors:?}"
            );
        }
        let button = |command: &str| {
            let button = crate::testing::element(&rt, &action_key(TREE, command));
            assert_eq!(button.opacity, 1., "{command}");
            button.disabled
        };
        assert!(!button(sample::REFRESH));
        assert!(button(sample::OPEN), "it needs a selected element");
    }
}

/// RS-12, UI-13: a button of the title says under the pointer what it does and the keys of its command, as the buttons at
/// the edges do.
#[test]
fn rs12_ui13_the_buttons_of_the_title_tell_their_keys() {
    let (_project, mut rt, _log) = open(Size::default());
    show(&mut rt, TREE);
    wait_until(&mut rt, "the top level", |s| {
        s.tool_windows.rows(TREE).len() == 3
    });
    let project = rt.state.project.clone().expect("the project");
    let keys = |command: &str| {
        let keymap = project.keymap.keymap();
        let keys = keymap.shortcuts(command).first().cloned();
        keys.map(|keys| crate::shell::stripes::keys_text(&keys))
    };
    let hide = keys("ui.hide-active-tool-window").expect("Hide has keys");
    let words = crate::testing::words_under_pointer(&mut rt, &super::view::minimize_key(TREE));
    assert!(words.contains(&format!("Hide  {hide}")), "{words:?}");
}

/// RS-12, A1 of the comparison: the mark of a check box has the color the theme gives for what stands on the accent, in
/// both themes.
#[test]
fn rs12_the_mark_of_a_check_box_can_be_seen_on_the_accent() {
    for dark in [false, true] {
        let look = crate::theme::Look::standard(dark);
        let env = rune::Env::new(dark, 1.0);
        let view = |dark: &bool, _: &mut rune::Cx<bool>| {
            let look = crate::theme::Look::standard(*dark);
            rune::row().child(super::view::check_box(true, &look).key("check"))
        };
        let mut rt = Runtime::new(dark, view, (100., 100.), env);
        rt.frame(0.);
        let elements = rt.elements();
        let check = elements
            .iter()
            .find(|it| it.key.as_deref() == Some("check"));
        assert_eq!(check.expect("the box").fill, look.accent(), "dark: {dark}");
        let mark = elements.iter().find(|it| it.text.is_some());
        let color = mark.and_then(|mark| mark.text_color);
        assert_eq!(color, Some(look.on_accent()), "dark: {dark}");
    }
}

/// An empty check box has the border of a field, which a theme makes stronger than the line between two parts of a window.
#[test]
fn rs12_an_empty_check_box_can_be_seen() {
    use webcyclone_core::api::themes::{Appearance, Color, ColorRole, Theme, ThemeColor};
    for (dark, appearance) in [(false, Appearance::Light), (true, Appearance::Dark)] {
        let color = Color {
            red: 10,
            green: 120,
            blue: 200,
            alpha: 255,
        };
        let look = crate::theme::Look::of(&Theme {
            id: "themes.of-the-test".into(),
            name_key: String::new(),
            appearance,
            colors: vec![ThemeColor {
                role: ColorRole::InputBorder,
                color,
            }],
        });
        assert_ne!(look.field_border(), look.border(), "dark: {dark}");
        let expected = look.field_border();
        let view = |look: &crate::theme::Look, _: &mut rune::Cx<crate::theme::Look>| {
            rune::row().child(super::view::check_box(false, look).key("check"))
        };
        let mut rt = Runtime::new(look, view, (100., 100.), rune::Env::new(dark, 1.0));
        rt.frame(0.);
        let elements = rt.elements();
        let check = elements
            .iter()
            .find(|it| it.key.as_deref() == Some("check"));
        let border = check.expect("the box").border_color;
        assert_eq!(border, Some(expected), "dark: {dark}");
    }
}

/// RS-12, A5 of the comparison: the press of a screen reader on a row of a tree selects it.
#[test]
fn rs12_a_screen_reader_selects_a_row_of_a_tree() {
    let (_project, mut rt, _log) = open(Size::default());
    show(&mut rt, TREE);
    wait_until(&mut rt, "the top level", |s| {
        s.tool_windows.rows(TREE).len() == 3
    });
    let click = rune::a11y::Action::Click;
    assert!(rt.accessibility_action(&row_key(TREE, "dir-1"), click, None));
    settle(&mut rt, 2);
    let selected = rt.state.tool_windows.selected_element(TREE);
    assert_eq!(selected.as_deref(), Some("dir-1"));
}

/// U14: in Compact Mode the rows are lower and still one under another, while the tree is shown.
#[test]
fn u14_the_rows_are_lower_in_compact_mode() {
    let (_project, mut rt, _log) = open(Size::default());
    show(&mut rt, TREE);
    wait_until(&mut rt, "the top level", |s| {
        s.tool_windows.rows(TREE).len() == 3
    });
    settle(&mut rt, 2);
    let assert_rows = |rt: &Runtime<State>, height: f32| {
        let of = |row: &str| crate::testing::rect(rt, &row_key(TREE, row));
        let (first, last) = (of("dir-0"), of("dir-2"));
        assert_eq!((first[3], last[1] - first[1]), (height, 2. * height));
    };
    assert_rows(&rt, crate::look::ROW_HEIGHT);
    let settings = rt.state.project.as_ref().unwrap().settings.clone();
    let on = Value::Boolean(true);
    let call = settings.set(SettingsLayer::User, crate::shell::compact::SETTING, on);
    call.unwrap().detach();
    wait_until(&mut rt, "the mode", |s| s.look.is_compact);
    settle(&mut rt, 40);
    assert_rows(&rt, webcyclone_view_api::Measures::COMPACT.row);
}

fn typed(rt: &mut Runtime<State>, text: &str) {
    key(rt, Key::Text(text.to_owned()));
}

/// The tree with the first directory open and selected, and the focus in it: `dir-0`, `file-0.ts`, `file-1.ts`, `dir-1`,
/// `dir-2`.
fn with_a_tree() -> (TestProject, Runtime<State>, SampleLog) {
    let (project, mut rt, log) = open(Size::default());
    show(&mut rt, TREE);
    wait_until(&mut rt, "the top level", |s| {
        s.tool_windows.rows(TREE).len() == 3
    });
    click(&mut rt, &row_key(TREE, "dir-0"));
    key(&mut rt, Key::Right);
    wait_until(&mut rt, "the children of dir-0", |s| {
        s.tool_windows.rows(TREE).len() == 5
    });
    (project, rt, log)
}

fn searched(rt: &Runtime<State>) -> Option<&str> {
    rt.state.tool_windows.searched(TREE)
}

fn selected(rt: &Runtime<State>) -> Option<String> {
    rt.state.tool_windows.selected_element(TREE)
}

/// U6: what is typed selects the nearest row that has it, the arrows, Home and End go over such rows round, and the plate
/// says what was typed and whether a row has it. Without a match the selection stays.
#[test]
fn u6_what_is_typed_selects_the_rows_that_have_it() {
    let (_project, mut rt, log) = with_a_tree();
    assert_eq!(searched(&rt), None);
    typed(&mut rt, "1");
    assert_eq!(searched(&rt), Some("1"));
    assert_eq!(selected(&rt).as_deref(), Some("dir-0/file-1.ts"));
    wait_for_log(&mut rt, &log, "event tw.tree selected dir-0/file-1.ts");
    let over = |rt: &Runtime<State>| element_text(rt, &search_key(TREE)).expect("the plate");
    assert!(!over(&rt).contains("nothing matches"), "{}", over(&rt));
    for (press, row) in [
        (Key::Down, "dir-1"),
        (Key::Down, "dir-0/file-1.ts"),
        (Key::Up, "dir-1"),
        (Key::Up, "dir-0/file-1.ts"),
        (Key::End, "dir-1"),
        (Key::Home, "dir-0/file-1.ts"),
    ] {
        key(&mut rt, press.clone());
        assert_eq!(selected(&rt).as_deref(), Some(row), "{press:?}");
    }
    // The selected row stays while it has what is typed.
    typed(&mut rt, ".");
    assert_eq!(selected(&rt).as_deref(), Some("dir-0/file-1.ts"));
    typed(&mut rt, "x");
    assert!(over(&rt).contains("1.x: nothing matches"), "{}", over(&rt));
    assert_eq!(selected(&rt).as_deref(), Some("dir-0/file-1.ts"));
}

/// U6: Backspace takes back a letter and never goes on to the window, Escape closes the search and only it, Enter opens
/// the row that was found. With nothing typed the arrows go over all the rows.
#[test]
fn u6_the_keys_of_the_search() {
    let (_project, mut rt, log) = with_a_tree();
    typed(&mut rt, "1");
    key(&mut rt, Key::Backspace);
    key(&mut rt, Key::Backspace);
    assert_eq!(searched(&rt), Some(""));
    key(&mut rt, Key::Down);
    assert_eq!(selected(&rt).as_deref(), Some("dir-1"));
    typed(&mut rt, "FILE");
    assert_eq!(selected(&rt).as_deref(), Some("dir-0/file-0.ts"), "round");
    key(&mut rt, Key::Escape);
    assert_eq!(searched(&rt), None);
    assert!(rt.state.shell.places.has_focus(TREE), "the focus stays");
    assert_eq!(selected(&rt).as_deref(), Some("dir-0/file-0.ts"));
    typed(&mut rt, "-1");
    key(&mut rt, Key::Enter);
    wait_for_log(&mut rt, &log, "event tw.tree activated dir-0/file-1.ts");
    assert_eq!(searched(&rt), None);
    // Space begins no search: it is the key of the check boxes.
    typed(&mut rt, " ");
    assert_eq!(searched(&rt), None);
}

/// U6: ⌘F opens the search with nothing typed; a press on a row and the focus that goes to another window close it.
#[test]
fn u6_the_search_opens_with_its_keys_and_closes_when_the_person_goes_on() {
    let (_project, mut rt, _log) = with_a_tree();
    press_keys(&mut rt, "cmd-f");
    wait_until(&mut rt, "the search is open", |s| {
        s.tool_windows.searched(TREE) == Some("")
    });
    let hint = element_text(&rt, &search_key(TREE)).expect("the plate");
    assert!(hint.contains("Type to find"), "{hint}");
    typed(&mut rt, "2");
    assert_eq!(selected(&rt).as_deref(), Some("dir-2"));
    click(&mut rt, &row_key(TREE, "dir-1"));
    assert_eq!(searched(&rt), None);
    assert_eq!(selected(&rt).as_deref(), Some("dir-1"));

    typed(&mut rt, "2");
    assert_eq!(searched(&rt), Some("2"));
    show(&mut rt, LIST);
    wait_until(&mut rt, "the list has rows", |s| {
        s.tool_windows.rows(LIST).len() > 1
    });
    settle(&mut rt, 2);
    click(&mut rt, &row_key(LIST, "item-0"));
    settle(&mut rt, 2);
    assert!(rt.state.shell.places.has_focus(LIST));
    assert_eq!(searched(&rt), None);
}

/// U7: the settings of the trees draw a line down from each directory above a row, and put the levels closer.
#[test]
fn u7_the_levels_of_a_tree_have_lines_and_stand_closer() {
    let (_project, mut rt, _log) = with_a_tree();
    let child = row_key(TREE, "dir-0/file-1.ts");
    let guide = format!("{child}/guide-0");
    let turn = |rt: &mut Runtime<State>, setting: &str| {
        let project = rt.state.project.clone().expect("the project");
        let set = project
            .settings
            .set(SettingsLayer::User, setting, Value::Boolean(true));
        set.expect("the setting is known").detach();
        let is_on = |s: &State| {
            let settings = &s.project.as_ref().expect("the project").settings;
            matches!(settings.get(setting.into()), Ok(Value::Boolean(true)))
        };
        wait_until(rt, "the setting is on", is_on);
        settle(rt, 2);
    };
    assert!(rt.find(&guide).is_none());
    turn(&mut rt, options::GUIDES);
    let x = |rt: &Runtime<State>, key: &str| crate::testing::rect(rt, key)[0];
    assert!(rt.find(&guide).is_some());
    let of_the_parent = format!("{}/guide-0", row_key(TREE, "dir-0"));
    assert!(rt.find(&of_the_parent).is_none(), "nothing is above it");
    let label = format!("{child}/label");
    let before = x(&rt, &label);
    assert!(x(&rt, &guide) < before);
    turn(&mut rt, options::COMPACT);
    settle(&mut rt, 30);
    assert_eq!(before - x(&rt, &label), 8.);
}

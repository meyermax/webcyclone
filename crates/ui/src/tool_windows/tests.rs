//! The tests of the tool windows on `rune::Runtime` without a window (RU-4, RU-9), with the core on a temporary
//! project (`crate::testing`) and the sample plugin of the tool windows (`sample`): what the window asks the plugin,
//! what it draws and what it tells the plugin when a person clicks, presses keys and types.

use rune::{Key, KeyEvent, Mods, Runtime};

use super::{
    action_key, content_key, form_view, menu, row_key,
    sample::{self, FORM, LIST, SampleLog, Size, TABLE, TEXT, TREE},
    table_view, title_key,
};
use crate::testing::{
    SAMPLE_TITLE, SAMPLE_WINDOW, TestProject, click, element_text, headless, register_sample,
    sample_views, settle, wait_until,
};
use crate::window::State;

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
    assert_eq!(rt.state.tool_windows.native_views.len(), 1);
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
    let shown: Vec<String> = lines
        .iter()
        .map(|line| match line {
            super::MenuLine::Separator => "—".to_owned(),
            super::MenuLine::Item(item) => format!("{} {}", item.title, item.is_available),
        })
        .collect();
    assert_eq!(shown, ["Open true", "—", "Rename… true", "Delete true"]);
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

//! The tests of the tabs of the native views (RS-2, docs/decisions/0163): on `rune::Runtime` without a window, with a
//! plugin of the tests whose view says what it was opened with and what it was told.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use rune::{El, Ime, PointerHandler, Runtime, Tx, TxHandler};
use webcyclone_core::{
    TrustLevel,
    api::{
        Handlers, Host, Plugin, VERSION,
        commands::Argument,
        manifest::{Manifest, StringResource},
        settings::Settings as _,
        values::Value,
    },
};
use webcyclone_view_api::{CodeColors, Look, MenuLine, NativeView, Texts, ViewHost, not_open};

use super::*;
use crate::{
    editor::code_view::margin,
    menus::Line,
    testing::{
        TestProject, click, element, element_text, headless, open_file, press_keys, settle,
        wait_until,
    },
};

/// The view of the tests, and one whose factory panics.
const VIEW: &str = "pad.sheet";
const BROKEN: &str = "pad.broken";

/// A view that shows its key, how many times it was told its command and what the host gave it.
struct Sheet {
    key: String,
    told: RefCell<u32>,
    text: RefCell<String>,
    host: RefCell<Option<Rc<dyn ViewHost>>>,
    settled: RefCell<u32>,
    asked: Cell<bool>,
}

impl NativeView for Sheet {
    fn title(&self) -> String {
        format!("Sheet {}: as it is", self.key)
    }

    fn view(&self, look: &Look) -> El {
        let shown = format!(
            "{} {} told {}",
            self.text.borrow(),
            self.key,
            self.told.borrow()
        );
        let host = self.host.borrow().clone().expect("the host comes first");
        let menu = host.clone();
        let line = MenuLine::Item {
            command: crate::plugin::FIND_ACTION.into(),
            title: "Find".into(),
            available: true,
        };
        let shown = text(shown.clone())
            .key("sheet-text")
            .label(shown)
            .on_secondary_press_local_handler(PointerHandler::any(move |press, _: &mut Tx| {
                let at = press.window();
                let numbers = |value: &str| MenuLine::Choice {
                    setting: margin::LINE_NUMBERS.into(),
                    value: Value::Text(value.into()),
                    title: value.into(),
                };
                let guides = MenuLine::Switch {
                    setting: margin::INDENT_GUIDES.into(),
                    title: "Guides".into(),
                };
                let (relative, absolute) = (margin::RELATIVE, margin::ABSOLUTE);
                let lines = vec![line.clone(), numbers(absolute), numbers(relative), guides];
                menu.open_menu((at.x, at.y), lines);
            }));
        col()
            .key("sheet")
            .focusable(true)
            .key_context("sheet-open")
            .child(shown)
            .child(
                text("button")
                    .key("sheet-button")
                    .role("button")
                    .color(look.text())
                    .on_press(TxHandler::any(move |_: &mut Tx| {
                        host.run(crate::plugin::FIND_ACTION);
                    })),
            )
    }

    fn run(&self, command: &str, _args: Vec<Argument>) -> Result<(), ApiError> {
        if command != "pad.count" {
            return Err(not_open(command));
        }
        *self.told.borrow_mut() += 1;
        Ok(())
    }

    fn texts(&self, texts: Texts) {
        *self.text.borrow_mut() = texts("sheet");
    }

    fn host(&self, host: Rc<dyn ViewHost>) {
        let CodeColors { kinds, .. } = host.code_colors();
        assert!(!kinds("typescript", "const a = 1;").is_empty());
        *self.host.borrow_mut() = Some(host);
    }

    fn settle(&self, _tx: &mut Tx) {
        *self.settled.borrow_mut() += 1;
    }

    fn focus_key(&self) -> Option<String> {
        Some("sheet".into())
    }

    fn may_close(&self) -> bool {
        !self.key.starts_with("busy") || self.asked.replace(true)
    }

    fn ime(&self, ime: &Ime) -> bool {
        if let Ime::Commit(text) = ime {
            self.text.borrow_mut().push_str(text);
        }
        true
    }
}

fn register(registry: &Registry, _host: &Host) -> Vec<ApiError> {
    let view = |id: &str| EditorView { id: id.into() }.into();
    let manifest = Manifest {
        id: "pad".into(),
        name_key: "name".into(),
        version: "0.1.0".into(),
        api_version: VERSION.into(),
        contributions: vec![view(VIEW), view(BROKEN)],
        strings: vec![StringResource {
            locale: "en".into(),
            toml: "name = \"Pad\"\nsheet = \"The sheet\"".into(),
        }],
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    };
    let plugin = Plugin {
        manifest,
        handlers: Handlers::default(),
    };
    let registered = registry.register(plugin, TrustLevel::BuiltIn);
    registered.err().into_iter().collect()
}

fn views(
    _registry: &Registry,
    _host: &Host,
) -> (Vec<webcyclone_view_api::NativeViews>, Vec<ApiError>) {
    let mut views = webcyclone_view_api::NativeViews::new();
    views.add(VIEW, |key: &str| {
        Box::new(Sheet {
            key: key.to_owned(),
            told: RefCell::default(),
            text: RefCell::default(),
            host: RefCell::default(),
            settled: RefCell::default(),
            asked: Cell::default(),
        }) as Box<dyn NativeView>
    });
    views.add(BROKEN, |_: &str| -> Box<dyn NativeView> {
        panic!("the factory of the test fails")
    });
    (vec![views], Vec::new())
}

fn window(project: &TestProject) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    settle(&mut rt, 1);
    rt
}

fn project() -> TestProject {
    TestProject::new()
        .with_plugins(register, views)
        .file("a.ts", "a\n")
        .file("b.ts", "b\n")
}

/// The service as a plugin has it.
fn service(rt: &Runtime<State>) -> Arc<dyn NativeViews> {
    let project = rt.state.project.as_ref().expect("a project");
    project.host.native_views.clone()
}

fn show(rt: &mut Runtime<State>, key: &str, focus: bool) {
    service(rt)
        .open(VIEW.into(), key.into(), focus)
        .expect("the view is contributed");
    wait_until(rt, "the tab is in front", |s| {
        s.editor.front_view().is_some_and(|tab| tab.key == key)
    });
    settle(rt, 2);
}

fn context(rt: &mut Runtime<State>) -> webcyclone_core::ContextKeys {
    let mut keys = None;
    rt.update(|s, tx| keys = Some(crate::palettes::place_keys(s, tx)));
    keys.expect("the keys")
}

fn holds(keys: &webcyclone_core::ContextKeys, condition: &str) -> bool {
    webcyclone_core::Condition::parse(condition)
        .expect("a condition")
        .holds(keys)
}

/// AG-6: a view nobody contributed is an error that names it, also for a close.
#[test]
fn rs2_ag6_an_unknown_view_is_an_error_of_its_area() {
    let (service, requests) = native_views(Registry::new());
    for result in [
        service.open("git.diff".into(), "a.ts".into(), true),
        service.close("git.diff".into(), "a.ts".into()),
    ] {
        let error = result.unwrap_err();
        assert_eq!(error.code, "native-views.unknown");
        assert_eq!(error.place, "native view git.diff");
    }
    assert!(requests.is_empty(), "nothing is asked of the window");
}

/// UI-3, GIT-3: a plugin opens a tab of its view for a key: the title is the view's, the content has the texts of the
/// plugin, the same key brings the same tab to the front, another key is another tab, a close takes the tab away.
#[test]
fn rs2_ui3_a_view_has_one_tab_for_a_key() {
    let project = project();
    let mut rt = window(&project);
    show(&mut rt, "one", true);
    let id = rt.state.editor.front_view().unwrap().id;
    let bar = element_text(&rt, &crate::editor::view::tab_key(id)).expect("the tab");
    assert!(bar.contains("Sheet one"), "{bar}");
    let shown = element_text(&rt, "sheet-text").expect("the content");
    assert!(shown.contains("The sheet one told 0"), "{shown}");

    show(&mut rt, "two", true);
    assert_eq!(rt.state.editor.views.len(), 2);
    show(&mut rt, "one", true);
    assert_eq!(rt.state.editor.views.len(), 2, "the same tab");
    assert_eq!(rt.state.editor.front, Some(id));

    service(&rt).close(VIEW.into(), "one".into()).unwrap();
    wait_until(&mut rt, "the tab closed", |s| s.editor.views.len() == 1);
    assert_eq!(rt.state.editor.front_view().unwrap().key, "two");
    // The button of the tab closes it too.
    let id = rt.state.editor.front.unwrap();
    click(&mut rt, &crate::editor::view::close_key(id));
    settle(&mut rt, 1);
    assert!(rt.state.editor.order().is_empty());
    assert_eq!(rt.state.editor.front, None);
}

/// RS-12, UI-19: the picture of a tab of a view is the one of the file its key ends with, as in `main`.
#[test]
fn rs12_the_tab_of_a_view_has_the_picture_of_its_file() {
    let project = project();
    let mut rt = window(&project);
    for (key, file) in [("HEAD working src/a.ts", "a.ts"), ("src/a.json", "a.json")] {
        show(&mut rt, key, true);
        settle(&mut rt, 30);
        let id = rt.state.editor.front.unwrap();
        let place = element(&rt, &crate::editor::view::tab_icon_key(id)).rect;
        let painted = rt.frame_snapshot(1. / 60.).snapshot;
        let mut pictures = painted.commands.iter().filter_map(|command| match command {
            rune::PaintCommand::Icon { rect, name, .. } if (rect[0] - place[0]).abs() < 1. => {
                Some(name)
            }
            _ => None,
        });
        let expected = crate::icons::file_picture(file).path_for(false, 14.);
        let drawn = pictures.next().expect("the picture of the tab");
        assert_eq!(drawn, expected, "{key}");
    }
}

/// UI-3: the tabs of views and of documents are in one bar in the order they were opened: the next and the previous tab
/// go over both, and the neighbor comes to the front when a tab closes.
#[test]
fn rs2_ui3_the_tabs_of_views_stand_among_the_documents() {
    let project = project();
    let mut rt = window(&project);
    open_file(&mut rt, "a.ts");
    show(&mut rt, "one", true);
    open_file(&mut rt, "b.ts");
    let names = |rt: &Runtime<State>| -> Vec<String> {
        let editor = &rt.state.editor;
        let name = |id: &u64| match editor.tab(*id) {
            Some(tab) => tab.name.clone(),
            None => {
                let mut views = editor.views.iter();
                views.find(|tab| tab.id == *id).unwrap().name()
            }
        };
        editor.order().iter().map(name).collect()
    };
    assert_eq!(names(&rt), ["a.ts", "pad.sheet:one", "b.ts"]);
    let next = |rt: &mut Runtime<State>, command: &str| {
        rt.update(|s, tx| {
            let done = crate::window::run_command(s, command, Vec::new(), tx);
            assert!(done.is_ok(), "{done:?}");
        });
        settle(rt, 2);
    };
    next(&mut rt, crate::plugin::PREVIOUS_TAB);
    assert_eq!(rt.state.editor.front_view().unwrap().key, "one");
    assert!(rt.state.editor.front().is_none(), "no document is in front");
    next(&mut rt, crate::plugin::PREVIOUS_TAB);
    assert_eq!(rt.state.editor.front().unwrap().name, "a.ts");
    assert!(rt.state.editor.front().unwrap().edit.focused);
    next(&mut rt, crate::plugin::NEXT_TAB);
    assert_eq!(rt.state.editor.front_view().unwrap().key, "one");
    // The one at its left comes when it closes, by its name as `editor.close-tab` takes it (ED-10).
    let project = rt.state.project.clone().unwrap();
    let named = Argument::new(crate::editor::plugin::PATH, "pad.sheet:one");
    project
        .runner
        .execute_by_person(crate::editor::plugin::CLOSE_TAB.into(), vec![named])
        .expect("closed");
    wait_until(&mut rt, "the tab closed", |s| s.editor.views.is_empty());
    assert_eq!(rt.state.editor.front().unwrap().name, "a.ts");
    assert!(rt.state.editor.front().unwrap().edit.focused);
}

/// UI-4, UI-7: with a view in front the keys of the place are the ones of its tab (`view`) and the ones the view sets,
/// not those of an editor, and the status bar has the document that was in front last; a command of the plugin reaches the view, a button of
/// the view runs a command of the window.
#[test]
fn rs2_ui4_a_tab_of_a_view_is_its_own_place_for_keys_and_commands() {
    let project = project();
    let mut rt = window(&project);
    open_file(&mut rt, "a.ts");
    assert!(holds(&context(&mut rt), "editor && !view"));
    show(&mut rt, "one", true);
    let keys = context(&mut rt);
    assert!(holds(&keys, "view == pad.sheet && !editor && sheet-open"));
    assert!(rt.state.shell.status.document.is_some());

    let commands = rt.state.tool_windows.native_views[0].main_thread();
    let asked = std::thread::spawn(move || {
        futures_lite::future::block_on(async {
            let done = commands.run("pad.count".into(), Vec::new()).await;
            (done, commands.run("pad.other".into(), Vec::new()).await)
        })
    });
    wait_until(&mut rt, "the view was told", |_| asked.is_finished());
    let (done, refused) = asked.join().unwrap();
    assert_eq!(done, Ok(()));
    assert_eq!(refused.unwrap_err().code, webcyclone_view_api::NOT_OPEN);
    let shown = element_text(&rt, "sheet-text").expect("the content");
    assert!(shown.contains("told 1"), "once: {shown}");

    click(&mut rt, "sheet-button");
    wait_until(&mut rt, "the command of the button ran", |s| {
        s.palettes.open.is_some()
    });
}

/// GIT-3: without `focus` the focus stays in the tool window it was in; in the editors it goes to the view that covers
/// the document.
#[test]
fn rs2_git3_a_tab_opened_without_the_focus_leaves_it_where_it_was() {
    let project = project();
    let mut rt = window(&project);
    open_file(&mut rt, "a.ts");
    rt.update(|s, _| {
        s.shell
            .places
            .focus_moved(Focus::ToolWindow("elsewhere".into()));
    });
    show(&mut rt, "one", false);
    assert_eq!(
        *rt.state.shell.places.focus(),
        Focus::ToolWindow("elsewhere".into())
    );
    open_file(&mut rt, "a.ts");
    rt.update(crate::shell::focus_editors);
    settle(&mut rt, 1);
    show(&mut rt, "two", false);
    assert!(holds(&context(&mut rt), "sheet-open"));
}

/// REL-1: a view whose factory fails has a tab that says so and closes as any other.
#[test]
fn rs2_rel1_a_view_that_fails_says_so_in_its_tab() {
    let project = project();
    let mut rt = window(&project);
    service(&rt)
        .open(BROKEN.into(), "k".into(), true)
        .expect("contributed");
    wait_until(&mut rt, "the tab", |s| s.editor.front_view().is_some());
    settle(&mut rt, 1);
    let id = rt.state.editor.front.unwrap();
    let shown = element_text(&rt, &content_key(id)).expect("the content");
    let failed = t!("native_views.failed").into_owned();
    assert!(shown.contains(&failed), "{shown}");
    assert_eq!(rt.state.editor.front_view().unwrap().title(), "k");
    rt.update(|s, _| crate::editor::ask_to_close(&mut s.editor, id));
    assert!(rt.state.editor.order().is_empty());
}

/// NAV-2, AG-6: with a view in front there is no text at a caret: the commands of the language, Go to Line and the
/// changes are refused by name instead of being about the document behind, and nothing of them is shown.
#[test]
fn sa_ag6_the_commands_of_a_text_are_refused_over_a_view() {
    let project = project();
    let mut rt = window(&project);
    open_file(&mut rt, "a.ts");
    show(&mut rt, "one", true);
    let calls = rt.state.project.as_ref().expect("a project").calls.clone();
    let of_the_language = crate::editor::language::COMMANDS.map(|(command, _)| command);
    let others = [
        crate::editor::plugin::GO_TO_LINE,
        crate::editor::plugin::NEXT_CHANGE,
    ];
    for command in of_the_language.into_iter().chain(others) {
        let (answer, answered) = async_channel::bounded(1);
        let call = calls.run_command(command, Vec::new()).expect("a command");
        std::thread::spawn(move || {
            let _ = answer.send_blocking(futures_lite::future::block_on(call));
        });
        wait_until(&mut rt, command, |_| !answered.is_empty());
        let error = answered.recv_blocking().expect("answered");
        let error = error.expect_err(command);
        assert_eq!(
            error.code,
            ErrorCode::DocumentsNotOpen.as_str(),
            "{command}"
        );
    }
    assert!(rt.state.editor.go_to_line.is_none());
    assert!(rt.state.editor.front_view().is_some());
}

/// UI-3, NAV-7: with a view in front the document the person is in is the last one they were in, as in `main`: the
/// Switcher has it first and the one before it highlighted, Recent Files leave it out.
#[test]
fn sa_ui3_nav7_the_last_document_is_the_current_one_under_a_view() {
    let project = project().file("c.ts", "c\n");
    let mut rt = window(&project);
    for path in ["a.ts", "b.ts", "c.ts"] {
        open_file(&mut rt, path);
    }
    show(&mut rt, "one", true);
    let editor = &mut rt.state.editor;
    let paths = |files: Vec<crate::editor::history::File>| -> Vec<String> {
        files.into_iter().map(|file| file.path).collect()
    };
    let open = paths(crate::editor::history::open_files(editor));
    assert_eq!(open, ["c.ts", "b.ts", "a.ts"]);
    let recent = paths(crate::editor::history::recent_files(editor));
    assert_eq!(recent, ["b.ts", "a.ts"]);
}

/// REL-3, UI-3: a view is not opened again in the next run, as in `main`; the document that was under it is the current
/// one, not the last of the tabs.
#[test]
fn sa_rel3_ui3_the_document_under_a_view_is_the_current_one_of_the_next_run() {
    use crate::projects::desk::{Desk, Directory, Making, Person};
    let making = || Making {
        plugins: register,
        with_views: views,
        ..Making::default()
    };
    let (person, a) = (Person::new(), Directory::new("a"));
    let a = a.file("a.ts", "a\n").file("b.ts", "b\n");
    let mut desk = Desk::start_as(&person, Some(a.root()), making());
    for path in ["a.ts", "b.ts", "a.ts"] {
        desk.open_file(path);
    }
    show(&mut desk.front().rt, "one", true);
    desk.quit();
    let mut desk = Desk::start_as(&person, None, making());
    desk.wait("the documents", |desk| {
        desk.front().rt.state.editor.tabs.len() == 2
    });
    let editor = &desk.front().rt.state.editor;
    assert_eq!(editor.front().expect("a document").name, "a.ts");
    assert!(editor.views.is_empty());
}

/// U28: a view may keep its tab when the person closes it, and then the tab is in front with what the view says; asked
/// again, it closes. The tabs that close together ask it too.
#[test]
fn u28_a_view_may_keep_its_tab() {
    let project = project();
    let mut rt = window(&project);
    show(&mut rt, "busy", true);
    let id = rt.state.editor.front_view().unwrap().id;
    open_file(&mut rt, "a.ts");
    for left in [1, 0] {
        click(&mut rt, &crate::editor::view::close_key(id));
        settle(&mut rt, 2);
        assert_eq!(rt.state.editor.views.len(), left);
        assert_eq!(rt.state.editor.front == Some(id), left == 1);
    }

    show(&mut rt, "busy too", true);
    let id = rt.state.editor.front_view().unwrap().id;
    open_file(&mut rt, "b.ts");
    for left in [1, 0] {
        let close_all = crate::editor::parts::tabs::CLOSE_ALL_TABS;
        rt.update(|s, tx| {
            let done = crate::window::run_command(s, close_all, Vec::new(), tx);
            assert!(done.is_ok(), "{done:?}");
        });
        settle(&mut rt, 2);
        assert_eq!(rt.state.editor.views.len(), left);
        assert_eq!(rt.state.editor.front, (left == 1).then_some(id));
    }
}

/// U28: the view in front of the editors has the menu it opens, as one in a tool window has it, and what the input method
/// composes while the focus is in it.
#[test]
fn u28_a_view_in_the_editors_has_a_menu_and_the_input_method() {
    let project = project();
    let mut rt = window(&project);
    show(&mut rt, "one", true);
    show(&mut rt, "two", true);
    let content = content_key(rt.state.editor.front_view().unwrap().id);
    let has_the_keys = |rt: &Runtime<State>| element(rt, "sheet").focused;
    let open = |rt: &mut Runtime<State>| {
        let (x, y) = rt.find("sheet-text").expect("the content");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(rt, 3);
        rt.state.tool_windows.menu(&content).expect("the menu");
        assert!(!has_the_keys(rt), "the menu has the keys");
    };
    open(&mut rt);
    press_keys(&mut rt, "escape");
    settle(&mut rt, 3);
    assert!(rt.state.tool_windows.menu(&content).is_none());
    assert!(has_the_keys(&rt), "the view has them again");

    rt.update(|s, tx| assert!(tool_windows::ime(s, &Ime::Commit("ä".into()), tx)));
    settle(&mut rt, 2);
    let shown = element_text(&rt, "sheet-text").expect("the content");
    assert!(shown.contains("The sheetä two"), "{shown}");
    // The focus elsewhere: the view gets nothing.
    rt.update(|s, tx| {
        s.shell.places.focus_moved(Focus::Elsewhere);
        assert!(!tool_windows::ime(s, &Ime::Commit("x".into()), tx));
    });

    show(&mut rt, "two", true);
    open(&mut rt);
    let item = tool_windows::menu_item_key(&content, crate::plugin::FIND_ACTION);
    click(&mut rt, &item);
    wait_until(&mut rt, "the command of the item ran", |s| {
        s.palettes.open.is_some()
    });
    assert!(rt.state.tool_windows.menu(&content).is_none());
}

/// G19: a view may give lines that change a setting: the value the setting has is marked, and choosing a line writes it
/// for the person.
#[test]
fn g19_a_menu_of_a_view_changes_a_setting() {
    let project = project();
    let mut rt = window(&project);
    show(&mut rt, "one", true);
    let content = content_key(rt.state.editor.front_view().unwrap().id);
    let open = |rt: &mut Runtime<State>| {
        let (x, y) = rt.find("sheet-text").expect("the content");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(rt, 3);
        let lines = rt.state.tool_windows.menu(&content).expect("the menu");
        let marks = lines.into_iter().filter_map(|line| match line {
            Line::Item(item) => item.is_checked,
            _ => None,
        });
        marks.collect::<Vec<bool>>()
    };
    let setting = |s: &State, key: &str| {
        let settings = &s.project.as_ref().unwrap().settings;
        settings.get(key.into()).unwrap()
    };
    let relative = Value::Text(margin::RELATIVE.into());
    assert_eq!(open(&mut rt), [true, false, true]);
    let choice = tool_windows::menu_value_key(&content, margin::LINE_NUMBERS, &relative);
    click(&mut rt, &choice);
    wait_until(&mut rt, "the numbers", |s| {
        setting(s, margin::LINE_NUMBERS) == relative
    });
    assert!(rt.state.tool_windows.menu(&content).is_none());
    assert_eq!(open(&mut rt), [false, true, true]);
    click(
        &mut rt,
        &tool_windows::menu_item_key(&content, margin::INDENT_GUIDES),
    );
    wait_until(&mut rt, "the guides", |s| {
        setting(s, margin::INDENT_GUIDES) == Value::Boolean(false)
    });
    assert_eq!(open(&mut rt), [false, true, false]);
}

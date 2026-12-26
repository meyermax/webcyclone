//! What a person puts together themselves (U57, docs/decisions/0192): the quick lists, the buttons of the title bar, the
//! items of the menus.

use rune::Runtime;
use webcyclone_core::api::commands::Argument;

use super::{plugin as own, *};
use crate::{
    editor::menu::view::item_key as text_item_key,
    palettes,
    shell::title_menu::{
        self, CUSTOMIZE, FILE_ID, GEAR_ID, REMOVE, SEARCH_ID, TO_THE_LEFT, TOGGLE_TOOLBAR,
        button_key, item_key,
    },
    testing::{
        TestProject, click, element_text, headless, open_file, press_keys, rect, settle, type_text,
        until_open, wait_until,
    },
    window::State,
};

fn window(settings: &str) -> (TestProject, Runtime<State>) {
    let project = TestProject::new().file("src/a.ts", "let a;\n");
    let project = project.settings(settings);
    let mut rt = headless(State::opening(project.startup(), None), false);
    until_open(&mut rt);
    open_file(&mut rt, "src/a.ts");
    settle(&mut rt, 2);
    (project, rt)
}

fn project(rt: &Runtime<State>) -> &Project {
    rt.state.project.as_ref().expect("a project")
}

fn run(rt: &mut Runtime<State>, command: &str) {
    let runner = &project(rt).runner;
    runner
        .execute_by_person(command.into(), Vec::<Argument>::new())
        .unwrap_or_else(|error| panic!("{command}: {error}"));
    settle(rt, 2);
}

fn until_lines(rt: &mut Runtime<State>, key: &str, lines: &[&str]) {
    wait_until(rt, &format!("{key}: {lines:?}"), |s| {
        let project = s.project.as_ref().unwrap();
        texts(&project.settings, key) == lines
    });
    settle(rt, 2);
}

/// The rows of the list that a command shows, once the plugin gave them.
fn rows(rt: &mut Runtime<State>) -> Vec<String> {
    wait_until(rt, "the rows", |s| !palettes::labels(s).is_empty());
    settle(rt, 2);
    palettes::labels(&rt.state)
}

/// Types into the open list and chooses the first row, which is `title`.
fn choose(rt: &mut Runtime<State>, title: &str) {
    rows(rt);
    type_text(rt, title);
    wait_until(rt, title, |s| {
        palettes::labels(s).iter().any(|label| label == title)
    });
    settle(rt, 2);
    let labels = palettes::labels(&rt.state);
    let at = labels.iter().position(|label| label == title).unwrap();
    for _ in 0..at {
        press_keys(rt, "down");
    }
    press_keys(rt, "enter");
    settle(rt, 2);
}

fn right_click(rt: &mut Runtime<State>, key: &str) {
    let [x, y, w, h] = rect(rt, key);
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt, 2);
}

fn left(rt: &Runtime<State>, key: &str) -> f32 {
    rect(rt, key)[0]
}

/// UI-21: a line of the setting is a name with commands; the id is of the letters an id may have and stays with the name.
#[test]
fn u57_ui21_a_line_is_a_quick_list() {
    let list = QuickList::of(" Every day :git.push , editor.save-all,").unwrap();
    assert_eq!(list.name, "Every day");
    assert_eq!(list.commands, ["git.push", "editor.save-all"]);
    assert_eq!(list.line(), "Every day: git.push, editor.save-all");
    assert_eq!(list.id(), "every-day");
    let named = |name: &str| QuickList {
        name: name.to_owned(),
        commands: Vec::new(),
    };
    assert_eq!(named("Empty").line(), "Empty:");
    assert_eq!(QuickList::of("Empty:"), Some(named("Empty")));
    for wrong in ["git.push", ": git.push", "  "] {
        assert_eq!(QuickList::of(wrong), None, "{wrong}");
    }
    let (day, night) = (named("Каждый день").id(), named("Каждую ночь").id());
    assert_ne!(day, night);
    for id in [day, night, named("C++ & C").id(), named("1").id()] {
        let is_of_an_id = |it: char| it.is_ascii_lowercase() || it.is_ascii_digit() || it == '-';
        assert!(!id.is_empty() && id.chars().all(is_of_an_id), "{id}");
        assert!(
            !id.starts_with('-') && !id.ends_with('-') && !id.contains("--"),
            "{id}"
        );
    }
}

/// UI-17: a new button is where the right side of the bar begins; an item goes one place to a side and stops at the end.
#[test]
fn u57_ui17_the_items_of_the_bar_are_added_and_moved() {
    let bar = |items: &[&str]| items.iter().map(|&it| it.to_owned()).collect::<Vec<_>>();
    let standard = bar(&STANDARD);
    let with = with_a_button(standard.clone(), "git.push");
    assert_eq!(
        with,
        ["branch", "-", "git.push", "run", "search", "settings"]
    );
    assert_eq!(with_a_button(with.clone(), "git.push"), with, "once");
    assert_eq!(
        with_a_button(bar(&["run"]), "git.push"),
        ["run", "git.push"]
    );
    let earlier = moved(with.clone(), "git.push", false);
    assert_eq!(
        earlier,
        ["branch", "git.push", "-", "run", "search", "settings"]
    );
    assert_eq!(moved(earlier, "git.push", true), with);
    assert_eq!(moved(standard.clone(), "branch", false), standard);
    assert_eq!(moved(standard.clone(), "settings", true), standard);
    assert_eq!(moved(standard.clone(), "git.push", true), standard);
}

/// UI-20, UI-21: a line that says nothing is refused with a word why, and so is a second list with the same name.
#[test]
fn u57_a_line_that_says_nothing_is_refused() {
    let (_project, rt) = window("");
    let settings = project(&rt).settings.clone();
    let refused = |key: &str, lines: &[&str]| {
        let lines = Value::Texts(lines.iter().map(|&it| it.to_owned()).collect());
        let set = settings.set(SettingsLayer::User, key, lines);
        set.err().map(|error| error.message)
    };
    let said = refused(ADDED, &["tools: git.push", "nowhere: git.push"]).expect("refused");
    assert!(said.contains("nowhere: git.push"), "{said}");
    assert!(refused(ADDED, &["tools"]).is_some());
    let said = refused(LISTS, &["git.push"]).expect("refused");
    assert!(said.contains("has no name"), "{said}");
    let said = refused(LISTS, &["Day: git.push", "day: git.pull"]).expect("refused");
    assert!(said.contains("twice"), "{said}");
    assert_eq!(
        refused(ADDED, &["Tools: git.push", "editor:git.push"]),
        None
    );
    assert_eq!(refused(LISTS, &["Day: git.push", "Night:"]), None);
}

/// UI-21: a quick list of the settings is an action with its name; it opens with its commands in their order, and the one
/// that is chosen runs where the person was. A command that nobody has is left out.
#[test]
fn u57_ui21_a_quick_list_opens_and_runs_an_action() {
    let lists = "[ui]\nquick-lists = [\"My day: ui.toggle-toolbar, acme.none, editor.find\"]\n";
    let (_project, mut rt) = window(lists);
    let registry = &project(&rt).registry;
    let title = title_of(registry, "quick-lists.open-my-day");
    assert_eq!(title.as_deref(), Some("My day"));
    run(&mut rt, "quick-lists.open-my-day");
    let titles = ["ui.toggle-toolbar", "editor.find"];
    let titles = titles.map(|command| title_of(&project(&rt).registry, command).unwrap());
    assert_eq!(rows(&mut rt), titles);
    press_keys(&mut rt, "down");
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "Find of the text, where the person was", |s| {
        let panel = s
            .editor
            .front()
            .and_then(|tab| tab.parts.find.panel.as_ref());
        panel.is_some_and(|panel| panel.is_open)
    });
    // The names follow the setting while the project is open.
    let settings = project(&rt).settings.clone();
    let lines = Value::Texts(vec!["Night: editor.find".into()]);
    let written = settings.set(SettingsLayer::User, LISTS, lines);
    written.unwrap().detach();
    wait_until(&mut rt, "the other list", |s| {
        let registry = &s.project.as_ref().unwrap().registry;
        title_of(registry, "quick-lists.open-night").is_some()
            && title_of(registry, "quick-lists.open-my-day").is_none()
    });
}

/// UI-21: a person puts a list together without the file: the name, then action after action until Escape.
#[test]
fn u57_ui21_a_quick_list_is_put_together_in_the_window() {
    let (_project, mut rt) = window("");
    run(&mut rt, own::ADD_TO_LIST);
    let is_asked = |s: &State| {
        s.palettes
            .open
            .as_ref()
            .is_some_and(|it| it.rows.is_empty())
    };
    wait_until(&mut rt, "without a list it asks for the name", is_asked);
    type_text(&mut rt, "Every day");
    press_keys(&mut rt, "enter");
    until_lines(&mut rt, LISTS, &["Every day:"]);
    choose(&mut rt, "Show Status Bar");
    until_lines(&mut rt, LISTS, &["Every day: ui.toggle-status-bar"]);
    // The list is there again, without what was added.
    choose(&mut rt, "Show Toolbar");
    until_lines(
        &mut rt,
        LISTS,
        &["Every day: ui.toggle-status-bar, ui.toggle-toolbar"],
    );
    let shown = rows(&mut rt);
    assert!(!shown.iter().any(|title| title == "Show Toolbar"));
    press_keys(&mut rt, "escape");
    wait_until(&mut rt, "it ends", |s| s.palettes.open.is_none());

    // The name is taken now: the field says so.
    run(&mut rt, own::NEW_LIST);
    wait_until(&mut rt, "the field", is_asked);
    type_text(&mut rt, "every day");
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "it is refused", |s| {
        let open = s.palettes.open.as_ref();
        open.and_then(|open| open.note.as_deref()) == Some("There is a quick list with this name")
    });
}

/// UI-17: an action becomes a button of the bar; its press runs it, its right button moves it and takes it out.
#[test]
fn u57_ui17_a_button_of_an_action_in_the_title_bar() {
    let (_project, mut rt) = window("");
    run(&mut rt, own::ADD_TO_TOOLBAR);
    choose(&mut rt, "Show Status Bar");
    const COMMAND: &str = "ui.toggle-status-bar";
    let button = button_key(COMMAND);
    let with = ["branch", "-", COMMAND, "run", "search", "settings"];
    until_lines(&mut rt, TOOLBAR, &with);
    assert!(left(&rt, &button) < left(&rt, SEARCH_ID));
    let bar_height = |rt: &Runtime<State>| rect(rt, "status-bar")[3];
    assert!(bar_height(&rt) > 10.);
    click(&mut rt, &button);
    wait_until(&mut rt, "the status bar is hidden", |s| {
        crate::shell::status_widgets::is_hidden(s)
    });

    right_click(&mut rt, &button);
    let lines = title_menu::lines(&rt.state).expect("the menu");
    let shown = crate::testing::shown_in_menu(lines).join("\n");
    for title in ["Remove from Toolbar", "Move Left", "Add Action to Toolbar…"] {
        assert!(shown.contains(title), "{title}: {shown}");
    }
    click(&mut rt, &item_key(TO_THE_LEFT));
    until_lines(
        &mut rt,
        TOOLBAR,
        &["branch", COMMAND, "-", "run", "search", "settings"],
    );
    right_click(&mut rt, &button);
    click(&mut rt, &item_key(REMOVE));
    until_lines(&mut rt, TOOLBAR, &STANDARD);
    assert!(rt.find(&button).is_none());

    // The ones of the program go in the same way, and the page of the settings brings them back.
    right_click(&mut rt, SEARCH_ID);
    click(&mut rt, &item_key(REMOVE));
    until_lines(&mut rt, TOOLBAR, &["branch", "-", "run", "settings"]);
    assert!(rt.find(SEARCH_ID).is_none());
    right_click(&mut rt, "title-bar");
    click(&mut rt, &item_key(CUSTOMIZE));
    settle(&mut rt, 2);
    let page = rt.state.settings_window.page().cloned();
    assert_eq!(page, Some(crate::settings_window::Page::MENUS_AND_TOOLBARS));
}

/// UI-19: without its buttons the bar has the project and the file in front.
#[test]
fn u57_ui19_the_bar_without_its_buttons_says_the_file() {
    let (_project, mut rt) = window("");
    assert!(rt.find(FILE_ID).is_none());
    run(&mut rt, TOGGLE_TOOLBAR);
    wait_until(&mut rt, "the buttons are hidden", |s| {
        !crate::editor::code_view::settings::is_on(
            &s.project.as_ref().unwrap().settings,
            TOOLBAR_SHOWN,
        )
    });
    settle(&mut rt, 2);
    assert!(rt.find(GEAR_ID).is_none() && rt.find(SEARCH_ID).is_none());
    assert!(rt.find(crate::switcher::BUTTON_ID).is_some());
    let file = element_text(&rt, FILE_ID).expect("the file");
    assert!(file.contains("src/a.ts"), "{file}");
    run(&mut rt, TOGGLE_TOOLBAR);
    wait_until(&mut rt, "they are back", |s| {
        crate::editor::code_view::settings::is_on(
            &s.project.as_ref().unwrap().settings,
            TOOLBAR_SHOWN,
        )
    });
    settle(&mut rt, 2);
    assert!(rt.find(GEAR_ID).is_some() && rt.find(FILE_ID).is_none());
}

/// UI-20: the menu of the text has what the person added at its end and not what they hid; an item is hidden, and shown
/// again, in a list that has it first then.
#[test]
fn u57_ui20_the_menu_of_the_text_is_as_the_person_wants_it() {
    const ADDED_ONE: &str = "ui.toggle-status-bar";
    let (_project, mut rt) =
        window("[ui]\nadded-menu-items = [\"editor: ui.toggle-status-bar\"]\n");
    let context = webcyclone_core::ContextKeys::new();
    let of_the_menu = |rt: &Runtime<State>| {
        let project = project(rt);
        let entries = project.runner.catalog().menu(&Menu::Editor, &context, "en");
        let entries = of_the_person(project, &Menu::Editor, &context, entries);
        entries.into_iter().map(|it| it.command).collect::<Vec<_>>()
    };
    let before = of_the_menu(&rt);
    assert_eq!(before.last().map(String::as_str), Some(ADDED_ONE));
    let first = before[0].clone();
    let title = title_of(&project(&rt).registry, &first).unwrap();
    for hidden in [vec![first.as_str()], Vec::new()] {
        run(&mut rt, own::HIDE_ITEM);
        choose(&mut rt, &title);
        until_lines(&mut rt, HIDDEN, &hidden);
        let is_there = of_the_menu(&rt).contains(&first);
        assert_eq!(is_there, hidden.is_empty(), "{first}");
        press_keys(&mut rt, "escape");
        wait_until(&mut rt, "the list ends", |s| s.palettes.open.is_none());
    }
    // In the menu itself.
    let id = rt.state.editor.front().unwrap().id;
    let text = crate::editor::view::text_key(id);
    right_click(&mut rt, &text);
    assert!(rt.find(&text_item_key(ADDED_ONE)).is_some());
}

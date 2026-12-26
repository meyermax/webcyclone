//! U16, docs/decisions/0191: Find Action with the settings, what the commands turn, the last actions and the slips of the
//! hand; ⌥Enter gives an action its keys.

use super::*;
use crate::{
    editor::code_view::{margin, settings},
    palettes::{Row, actions::with_the_last_ones},
    projects::desk::{Desk, Directory, Person},
    settings_window::Page,
    shell::status_widgets,
};

fn rows(rt: &Runtime<State>) -> &[Row] {
    let palette = rt.state.palettes.open.as_ref();
    palette.map_or(&[], |palette| &palette.rows)
}

fn find(rt: &mut Runtime<State>, query: &str) {
    open_find_action(rt);
    type_text(rt, query);
    settle(rt, 2);
}

/// The place of the row of a target, brought to it by the arrows.
fn go_to(rt: &mut Runtime<State>, target: &Target) -> usize {
    let index = rows(rt).iter().position(|row| row.target == *target);
    let index = index.unwrap_or_else(|| panic!("{target:?} among {:?}", labels(&rt.state)));
    assert!(rows(rt)[index].available, "{target:?}");
    while rt.state.palettes.open.as_ref().unwrap().selected != Some(index) {
        press(rt, "down");
    }
    index
}

fn is_on(rt: &Runtime<State>) -> Option<bool> {
    let palette = rt.state.palettes.open.as_ref()?;
    palette.rows.get(palette.selected?)?.decor.is_on
}

/// UI-134: a setting that is on or off is found by its name, and Enter turns it in the list, which stays.
#[test]
fn u16_ui134_a_setting_is_turned_in_the_list() {
    let project = TestProject::new();
    let mut rt = window(&project);
    find(&mut rt, "indent guides");
    let target = Target::Setting(margin::INDENT_GUIDES.into());
    let index = go_to(&mut rt, &target);
    let place = rows(&rt)[index].detail.clone().unwrap();
    assert!(place.starts_with("Settings > Editor"), "{place}");
    let before = is_on(&rt).expect("it is on or off");
    press(&mut rt, "enter");
    wait_until(&mut rt, "the setting is turned", |s| {
        let project = s.project.as_ref().unwrap();
        settings::is_on(&project.settings, margin::INDENT_GUIDES) != before
    });
    settle(&mut rt, 2);
    assert_eq!(open_kind(&rt), Some(Kind::FindAction));
    assert_eq!(is_on(&rt), Some(!before));
}

/// UI-134: so does a command that turns something: the list says how it is now.
#[test]
fn u16_ui134_a_command_that_turns_something_leaves_the_list_open() {
    let project = TestProject::new();
    std::fs::write(project.root().join("a.txt"), "a\n").unwrap();
    let mut rt = window(&project);
    crate::testing::open_file(&mut rt, "a.txt");
    find(&mut rt, "Show Indent Guides");
    let target = Target::Action(margin::TOGGLE_INDENT_GUIDES.into());
    let index = go_to(&mut rt, &target);
    assert_eq!(
        rows(&rt)[index].detail.as_deref(),
        Some("View > Active Editor")
    );
    let before = is_on(&rt).expect("it is on or off");
    press(&mut rt, "enter");
    wait_until(&mut rt, "the row says so", |s| {
        let palette = s.palettes.open.as_ref().expect("the list is open");
        let row = palette.rows.iter().find(|row| row.target == target);
        row.is_some_and(|row| row.decor.is_on == Some(!before))
    });
}

/// A page of the settings is found by its name and opened; a setting with a value is shown in the window.
#[test]
fn u16_ui134_a_page_of_the_settings_opens() {
    let project = TestProject::new();
    let mut rt = window(&project);
    find(&mut rt, "keymap");
    go_to(&mut rt, &Target::Page(Page::KEYMAP));
    press(&mut rt, "enter");
    settle(&mut rt, 2);
    assert_eq!(open_kind(&rt), None);
    assert_eq!(rt.state.settings_window.page(), Some(&Page::KEYMAP));
}

/// Two letters are in the names of nearly all settings: only the actions are looked among.
#[test]
fn u16_a_short_query_finds_no_settings() {
    let project = TestProject::new();
    let mut rt = window(&project);
    find(&mut rt, "in");
    let is_of_the_settings = |row: &Row| matches!(row.target, Target::Setting(_) | Target::Page(_));
    assert!(!rows(&rt).iter().any(is_of_the_settings));
    type_text(&mut rt, "dent");
    assert!(rows(&rt).iter().any(is_of_the_settings));
}

/// UI-137: the action is found with two letters in the places of each other, and what is spelled right stays alone.
#[test]
fn u16_ui137_an_action_is_found_with_a_slip_of_the_hand() {
    let project = TestProject::new();
    let mut rt = window(&project);
    let commands = vec![command("test.orchard", None), command("test.other", None)];
    register(&mut rt, commands, &Log::default());
    find(&mut rt, "orhcard");
    assert_eq!(labels(&rt.state), ["Test.orchard"]);
    press(&mut rt, "escape");
    find(&mut rt, "orchard");
    assert_eq!(labels(&rt.state)[0], "Test.orchard");
}

/// UI-137: what is nearer to the words of the person is above, whatever the order of the titles is.
#[test]
fn u16_ui137_the_nearest_action_is_the_first() {
    let project = TestProject::new();
    let mut rt = window(&project);
    let commands = ["test.orcaestxa", "test.orchestrx"].map(|id| command(id, None));
    register(&mut rt, commands.into(), &Log::default());
    find(&mut rt, "orchestra");
    assert_eq!(labels(&rt.state), ["Test.orchestrx", "Test.orcaestxa"]);
}

/// The actions that ran from the list are the first ones the next time, the last one on top.
#[test]
fn u16_the_last_actions_are_on_top() {
    let project = TestProject::new();
    let mut rt = window(&project);
    let log = Log::default();
    let commands = ["test.one", "test.two", "test.nowhere"];
    let mut commands: Vec<_> = commands.map(|id| command(id, None)).into();
    commands.push(command("test.zebra", Some("nowhere-at-all")));
    register(&mut rt, commands, &log);
    for id in ["one", "two"] {
        find(&mut rt, &format!("Test.{id}"));
        press(&mut rt, "enter");
        ran(&mut rt, &log, &[&format!("run test.{id}")]);
    }
    open_find_action(&mut rt);
    assert_eq!(labels(&rt.state)[..2], ["Test.two", "Test.one"]);
    let groups: Vec<_> = rows(&rt).iter().map(|row| row.group.as_deref()).collect();
    assert_eq!(groups[..3], [Some("Recent"), None, Some("All Actions")]);
    assert!(groups[3..].iter().all(Option::is_none));
    let shown = labels(&rt.state);
    let twos = shown.iter().filter(|label| *label == "Test.two").count();
    assert_eq!(twos, 1, "each action once");
    // Of the ones that match as well the last one is the first.
    type_text(&mut rt, "Test.");
    assert_eq!(labels(&rt.state)[..2], ["Test.two", "Test.one"]);
    press(&mut rt, "escape");

    // One that does nothing here is among the others.
    let ran = ["test.zebra".to_owned()];
    open_find_action(&mut rt);
    let mut all = rows(&rt).to_vec();
    all.iter_mut().for_each(|row| row.group = None);
    let shown = with_the_last_ones(all, &ran);
    assert!(shown.iter().all(|row| row.group.is_none()));
}

/// UI-131: ⌥Enter opens the window that gives the highlighted action its keys; Enter alone still runs it.
#[test]
fn u16_ui131_alt_enter_gives_the_action_its_keys() {
    let project = TestProject::new();
    let mut rt = window(&project);
    let log = Log::default();
    register(&mut rt, vec![command("test.one", None)], &log);
    find(&mut rt, "Test.one");
    assert!(rt.find("find-action-keys-hint").is_some());
    press(&mut rt, "alt-enter");
    settle(&mut rt, 2);
    assert_eq!(open_kind(&rt), None);
    assert!(rt.state.assign_keys.is_open());
    let command = crate::testing::element_text(&rt, crate::assign_keys::COMMAND_ID).unwrap();
    assert!(command.contains("\"Test.one\""), "{command}");
    ran_nothing(&mut rt, &log);
}

/// The last actions are of the program: another window has them, and so has the next run.
#[test]
fn u16_rel3_the_last_actions_are_there_after_a_new_start() {
    let person = Person::new();
    let (a, b) = (Directory::new("a"), Directory::new("b"));
    let mut desk = Desk::start(&person, Some(a.root()));
    let id = status_widgets::TOGGLE;
    find(&mut desk.front().rt, "Show Status Bar");
    go_to(&mut desk.front().rt, &Target::Action(id.into()));
    press(&mut desk.front().rt, "enter");
    press(&mut desk.front().rt, "escape");
    desk.open(b.root());
    let first = |desk: &mut Desk| {
        open_find_action(&mut desk.front().rt);
        rows(&desk.front().rt)[0].clone()
    };
    let row = first(&mut desk);
    assert_eq!(row.target, Target::Action(id.into()), "in another window");
    desk.quit();
    let written = std::fs::read_to_string(person.set()).unwrap();
    assert!(
        written.contains(&format!("actions = [\"{id}\"]")),
        "{written}"
    );

    let mut desk = Desk::start(&person, None);
    let row = first(&mut desk);
    assert_eq!(row.target, Target::Action(id.into()), "after a new start");
    assert_eq!(row.group.as_deref(), Some("Recent"));
}

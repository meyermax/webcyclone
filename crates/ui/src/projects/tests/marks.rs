//! How the person marks a project (U24, docs/decisions/0191): the menu of the title bar, the color, the picture.

use super::*;
use crate::{
    menus::model::Line,
    projects::session::file,
    settings_window,
    shell::title_menu::{
        self, COLORS, GEAR_ID, GRADIENT, GRADIENT_SETTING, KEYMAP, MENU, REMOVE_ICON, SEARCH_ID,
        SET_ICON, SUBMENU, color_item, item_key, submenu_key,
    },
    switcher::{self, BADGE_COLORS, BUTTON_ID, mark::Mark},
    testing::{focused, press_keys, shown_in_menu},
};

/// A drawing of one red square.
const RED: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="#ff0000"/></svg>"##;

/// The right button on an element of the window in front.
fn right_click(desk: &mut Desk, key: &str) {
    let rt = &mut desk.front().rt;
    let [x, y, w, h] = crate::testing::rect(rt, key);
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    // The menu comes to its size: a press before that is beside its line.
    desk.settle(30);
}

fn choose(desk: &mut Desk, name: &str) {
    click(&mut desk.front().rt, &item_key(name));
    desk.settle(2);
}

fn mark_of(desk: &Desk, project: &Directory) -> Mark {
    desk.program.mark_of(project.root())
}

fn color(desk: &mut Desk) -> Option<rune::Color> {
    switcher::color(&desk.front().rt.state)
}

/// U24: the right button on the bar or on the button of the project opens the menu of its look; a color is chosen in it,
/// is seen at once, is the one of this project only, and is there after a start.
#[test]
fn u24_the_person_gives_a_project_a_color() {
    let person = Person::new();
    let [a, b, _] = three();
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open(b.root());
    let before = color(&mut desk).expect("the color of the name");
    let teal = rune::Color::srgb(BADGE_COLORS[5]);
    assert_ne!(before, teal, "the test needs another one");
    for place in ["title-bar", BUTTON_ID] {
        right_click(&mut desk, place);
        assert!(desk.front().rt.find(MENU).is_some(), "{place}");
        press_keys(&mut desk.front().rt, "escape");
        desk.settle(2);
        assert!(desk.front().rt.find(MENU).is_none(), "{place}");
    }
    right_click(&mut desk, "title-bar");
    let lines = title_menu::lines(&desk.front().rt.state).expect("the menu");
    let shown = shown_in_menu(lines).join("\n");
    assert!(!shown.contains("Remove"), "there is no picture: {shown}");
    click(&mut desk.front().rt, &submenu_key(COLORS));
    desk.settle(2);
    assert!(desk.front().rt.find(SUBMENU).is_some());
    choose(&mut desk, &color_item(Some("teal")));
    assert!(desk.front().rt.find(MENU).is_none());
    assert_eq!(color(&mut desk), Some(teal));
    assert_eq!(mark_of(&desk, &b).color, Some("teal"));
    assert_eq!(mark_of(&desk, &a), Mark::default(), "the other project");
    desk.quit();

    let mut desk = Desk::start(&person, None);
    assert_eq!(color(&mut desk), Some(teal), "after a start");
    // Back to the color of the name: nothing is kept of the mark.
    right_click(&mut desk, BUTTON_ID);
    click(&mut desk.front().rt, &submenu_key(COLORS));
    desk.settle(2);
    choose(&mut desk, &color_item(None));
    assert_eq!(color(&mut desk), Some(before));
    desk.quit();
    let read = file::read(&person.set());
    let file::Read::Saved(saved) = read else {
        panic!("{read:?}");
    };
    assert!(saved.marks.is_empty(), "{:?}", saved.marks);
}

/// U24: a picture takes the place of the letters once it is read, and the letters are there when it is taken away or when
/// its file is gone.
#[test]
fn u24_the_person_gives_a_project_a_picture() {
    let person = Person::new();
    let [a, ..] = three();
    let pictures = Directory::new("pictures").file("red.svg", RED);
    let picture = pictures.root().join("red.svg");
    let mut desk = Desk::start(&person, Some(a.root()));
    let shown = |desk: &mut Desk, file: &Path| {
        let state = &desk.front().rt.state;
        state.switcher.pictures.get(file).is_some()
    };
    right_click(&mut desk, BUTTON_ID);
    choose(&mut desk, SET_ICON);
    let (_, options) = desk.front().rt.file_dialog().expect("the dialog");
    assert!(options.filters[0].1.contains(&"svg".to_owned()));
    // Nothing was chosen.
    desk.front().rt.resolve_file_dialog(None).unwrap();
    desk.settle(2);
    assert_eq!(mark_of(&desk, &a), Mark::default());

    right_click(&mut desk, BUTTON_ID);
    choose(&mut desk, SET_ICON);
    let chosen = Some(picture.clone());
    desk.front().rt.resolve_file_dialog(chosen).unwrap();
    desk.wait("the picture is there", |desk| shown(desk, &picture));
    assert_eq!(mark_of(&desk, &a).picture.as_deref(), Some(&*picture));

    right_click(&mut desk, BUTTON_ID);
    choose(&mut desk, REMOVE_ICON);
    assert_eq!(mark_of(&desk, &a), Mark::default());

    // A file that is no picture leaves the letters.
    let gone = pictures.root().join("gone.svg");
    let mark = Mark {
        picture: Some(gone.clone()),
        ..Mark::default()
    };
    desk.program.mark(a.root(), mark);
    desk.settle(10);
    assert!(!shown(&mut desk, &gone));
}

/// U24: the gradient is a setting that the menu turns, off until the person wants it.
#[test]
fn u24_the_bar_takes_the_color_of_the_project_when_it_is_wanted() {
    let person = Person::new();
    let [a, ..] = three();
    let mut desk = Desk::start(&person, Some(a.root()));
    let is_on = |desk: &mut Desk| {
        let project = desk.front().rt.state.project.clone().expect("a project");
        crate::editor::code_view::settings::is_on(&project.settings, GRADIENT_SETTING)
    };
    assert!(!is_on(&mut desk));
    for wanted in [true, false] {
        right_click(&mut desk, "title-bar");
        choose(&mut desk, GRADIENT);
        desk.wait("the setting is turned", |desk| is_on(desk) == wanted);
    }
}

/// U24: the buttons at the right of the bar: Search Everywhere, and the gear with the settings, the keymap and the themes.
/// The focus goes back where it was.
#[test]
fn u24_the_buttons_at_the_right_of_the_title_bar() {
    let person = Person::new();
    let [a, ..] = three();
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open_file("f.ts");
    let before = focused(&mut desk.front().rt);
    click(&mut desk.front().rt, GEAR_ID);
    desk.settle(2);
    let lines = title_menu::lines(&desk.front().rt.state).expect("the menu");
    let shown = shown_in_menu(lines).join("\n");
    for title in ["Settings…", "Keymap", "Quick Switch Scheme"] {
        assert!(shown.contains(title), "{title}: {shown}");
    }
    assert!(
        matches!(&lines[0], Line::Item(item) if item.keys.is_some()),
        "the keys of the settings"
    );
    press_keys(&mut desk.front().rt, "escape");
    desk.settle(2);
    assert_eq!(focused(&mut desk.front().rt), before);

    click(&mut desk.front().rt, GEAR_ID);
    desk.settle(2);
    choose(&mut desk, KEYMAP);
    let page = desk.front().rt.state.settings_window.page().cloned();
    assert_eq!(page, Some(settings_window::Page::KEYMAP));
    press_keys(&mut desk.front().rt, "escape");
    desk.settle(2);

    click(&mut desk.front().rt, SEARCH_ID);
    desk.wait("Search Everywhere opens", |desk| {
        let rt = &desk.front().rt;
        rt.find(crate::palettes::SEARCH_EVERYWHERE_ID).is_some()
    });
}

/// UI-10: a project is called as the person says, in its title and after a start; an empty name is the one of the directory
/// again.
#[test]
fn u53_ui10_a_project_has_a_name_of_its_own() {
    let person = Person::new();
    let [a, b, _] = three();
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open(b.root());
    let before = desk.titles();
    let rename = |desk: &mut Desk, name: &str| {
        right_click(desk, "title-bar");
        choose(desk, "app.rename-project");
        desk.wait("the question", |desk| {
            desk.front().rt.state.palettes.open.is_some()
        });
        let rt = &mut desk.front().rt;
        press_keys(rt, "cmd-a");
        press_keys(rt, "backspace");
        crate::testing::type_text(rt, name);
        press_keys(rt, "enter");
        desk.settle(5);
    };
    rename(&mut desk, "The Shop");
    desk.wait("the title", |desk| desk.titles()[1] == "The Shop");
    assert_eq!(desk.titles()[0], before[0], "the other project");
    assert_eq!(mark_of(&desk, &b).name.as_deref(), Some("The Shop"));
    desk.quit();

    let mut desk = Desk::start(&person, None);
    desk.wait("the title after a start", |desk| {
        desk.titles().contains(&"The Shop".to_owned())
    });
    let key = desk.key_of(b.root());
    desk.focus(&key);
    rename(&mut desk, "");
    desk.wait("the name of the directory", |desk| desk.titles() == before);
    assert_eq!(mark_of(&desk, &b), Mark::default());
}

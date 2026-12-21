//! UI-4: what the interface offers to run is in the registry. The keys of text fields, trees and lists
//! and what is done directly, such as a click on a tab, are not actions (docs/decisions/0016).

use std::{collections::BTreeSet, rc::Rc};

use gpui_kit::{
    MouseButton, Pixels, Point, Role, TestAppContext, point, px,
    test::{ClickOptions, ElementSnapshot, TestQueryExt as _, TestWindowExt as _},
};
use webcyclone_core::{api::commands::Command, is_action};
use webcyclone_ui::{FIND_ACTION_ID, MAIN_WINDOW_ID};

use crate::support::{FILE, HAS_TREE, Place, Profile, Running, TOGGLE_TREE, TREE};

impl Running {
    fn click_anywhere(&self, at: Point<Pixels>, button: MouseButton) {
        self.update(|window, cx| {
            let options = ClickOptions::new().with_button(button).with_offset(at);
            window.click_with_options(MAIN_WINDOW_ID, options, cx);
        });
        self.settle();
    }

    /// The labels of the items of the menus that are open. A line between groups is an item of
    /// gpui-kit without a label.
    fn menu_items(&self) -> Vec<String> {
        let items = self.update(|window, _| window.find_all_by_role(Role::MenuItem));
        let items = items.iter().filter_map(|item| item.label());
        items.map(str::to_owned).collect()
    }

    fn assert_menus_have_actions_only(&self, what: &str) {
        let registry = &self.app.registry;
        let commands = registry.all::<Command>().into_iter();
        let actions = commands.filter(|entry| is_action(&entry.value));
        let titles = actions.map(|entry| {
            let title = &entry.value.title_key;
            registry.text(entry.plugin.as_str(), title, "en")
        });
        let titles: BTreeSet<String> = titles.collect();
        for item in self.menu_items() {
            assert!(
                titles.contains(&item),
                "the menu item `{item}` ({what}) is not an action of the registry"
            );
        }
    }

    fn visible(&self, is_wanted: impl Fn(&ElementSnapshot) -> bool) -> Vec<Point<Pixels>> {
        let elements = self.update(|window, _| window.elements());
        let elements = elements.iter();
        let wanted = elements.filter(|element| element.visible() && is_wanted(element));
        wanted.map(|element| element.bounds().center()).collect()
    }
}

/// The files of a window with a message.
fn profile() -> Rc<Profile> {
    let profile = Profile::new();
    std::fs::write(profile.project().join("b.ts"), "let b;\n").unwrap();
    std::fs::write(profile.settings(), "[ui\n").unwrap();
    profile
}

fn start(place: Place, profile: &Rc<Profile>, cx: &TestAppContext) -> Running {
    place.prepare(profile, cx);
    let running = profile.start(cx);
    if place != Place::Window {
        running.open_file(FILE);
        running.open_file("b.ts");
    }
    place.go(&running);
    running
}

/// Every place starts again for each of its buttons: the places are checked in three tests, every third one
/// each, that nextest runs side by side (the places of the terminal, the difference and of the window of npm, which is
/// gone, docs/decisions/0152, made one test pass its limit on a busy machine).
const MENU_GROUPS: usize = 3;

#[gpui_kit::test]
fn ui4_no_menu_has_an_item_that_is_not_an_action_1(cx: &mut TestAppContext) {
    no_menu_has_an_item_that_is_not_an_action(0, cx);
}

#[gpui_kit::test]
fn ui4_no_menu_has_an_item_that_is_not_an_action_2(cx: &mut TestAppContext) {
    no_menu_has_an_item_that_is_not_an_action(1, cx);
}

#[gpui_kit::test]
fn ui4_no_menu_has_an_item_that_is_not_an_action_3(cx: &mut TestAppContext) {
    no_menu_has_an_item_that_is_not_an_action(2, cx);
}

fn no_menu_has_an_item_that_is_not_an_action(group: usize, cx: &mut TestAppContext) {
    let profile = profile();
    for place in Place::all().skip(group).step_by(MENU_GROUPS) {
        for with_palette in [false, true] {
            let what = format!("{place:?}, palette: {with_palette}");
            let start = || {
                let running = start(place, &profile, cx);
                if with_palette {
                    running.open_palette();
                }
                running
            };
            let running = start();
            let all = running.visible(|_| true);
            let buttons = running.visible(|element| element.role() == Some(Role::Button));
            // The button of the tree is at the edge of the window, the tabs have close buttons.
            let expected = usize::from(HAS_TREE) + 2 * usize::from(place != Place::Window);
            assert!(
                buttons.len() >= expected,
                "{what}: {} buttons",
                buttons.len()
            );
            assert!(all.len() > buttons.len(), "{what}");
            for at in all {
                running.click_anywhere(at, MouseButton::Right);
                running.assert_menus_have_actions_only(&format!("right click at {at:?}, {what}"));
            }
            for at in buttons {
                // What a button does may hide the others.
                let running = start();
                running.click_anywhere(at, MouseButton::Left);
                running.assert_menus_have_actions_only(&format!("button at {at:?}, {what}"));
            }
        }
    }
}

/// The menus of text fields are drawn by the system, the test does not see them. The field knows where
/// its menu was opened. The editor has the menu of the registry instead (PL-5, docs/decisions/0029).
#[gpui_kit::test]
fn ui4_a_text_field_has_no_menu_of_its_own(cx: &mut TestAppContext) {
    let running = start(Place::Editor, &profile(), cx);
    let tab = running.tab(FILE).unwrap();
    let editor = running.update(|_, cx| tab.read(cx).editor().clone());
    let text = running.update(|window, _| window.find(webcyclone_editor::EDITOR_TEXT_ID).bounds());
    running.click_anywhere(text.center(), MouseButton::Right);
    let menu = running.update(|_, cx| editor.read(cx).context_menu_offset());
    assert_eq!(menu, None, "the editor opened a menu of its own");
    let menu = running.update(|_, cx| tab.read(cx).state(cx).menu);
    let menu = menu.expect("the menu of the registry");
    assert!(menu.iter().any(|(title, _)| title == "Copy"), "{menu:?}");
    running.press("escape");

    // A field that opens a menu first moves its caret to the pointer.
    running.open_palette();
    running.type_text("uit");
    let palette = running.update(|window, _| window.find(FIND_ACTION_ID).bounds());
    // Where the text begins, behind the icon.
    let start = palette.origin + point(px(33.), px(17.));
    running.click_anywhere(start, MouseButton::Right);
    running.type_text("q");
    assert_eq!(running.found(), [""; 0], "the caret moved: `quit`");
    // So it does with a left click: this is the place.
    running.press("end backspace backspace backspace backspace");
    running.type_text("uit");
    running.click_anywhere(start, MouseButton::Left);
    running.type_text("q");
    // `Quick Documentation` has the letters of `quit` too.
    assert_eq!(running.found().first().map(String::as_str), Some("Quit"));
    running.press("escape");
    assert!(!running.is_palette_open());
}

/// What the button of a tool window does is an action too, at least for what this build has.
#[cfg_attr(
    not(feature = "builtin-project-tree"),
    ignore = "needs the project tree"
)]
#[gpui_kit::test]
fn ui4_a_place_that_a_button_hides_is_hidden_by_an_action_too(cx: &mut TestAppContext) {
    let profile = profile();
    let [with_button, with_action] = [(); 2].map(|()| start(Place::ToolWindow, &profile, cx));
    let button = webcyclone_ui::stripes::tool_window_button_id(TREE);
    with_button.update(|window, cx| window.click(button, cx));
    with_button.settle();
    with_action.execute(TOGGLE_TREE, Vec::new());
    assert_eq!(with_button.rows(TREE), None);
    assert_eq!(with_button.state(), with_action.state());
}

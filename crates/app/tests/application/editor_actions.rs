//! The actions of the editor are commands of the registry (ED-2, ED-3, ED-4, PL-5, UI-4,
//! docs/decisions/0029): in Find Action with their keys, available in an editor only, run in the main
//! thread in the same keystroke, and the items of the menu of the editor are among them.

use gpui_kit::{Keystroke, TestAppContext};
use webcyclone_core::{
    api::{commands::Command, menus::Menu},
    is_action,
};

use crate::support::{FILE, Place, Profile, Running};

fn title(running: &Running, id: &str) -> String {
    let entry = running.app.registry.find::<Command>(id).unwrap();
    running
        .app
        .registry
        .text(entry.plugin.as_str(), &entry.value.title_key, "en")
}

#[gpui_kit::test]
fn ui4_every_action_of_the_editor_is_in_the_registry_and_in_find_action(cx: &mut TestAppContext) {
    let actions = webcyclone_editor::editor_actions();
    assert!(actions.len() >= 40, "{}", actions.len());
    let running = Place::Editor.start(&Profile::new(), cx);
    let in_editor = running.context();
    let window = Place::Window.start(&Profile::new(), cx).context();
    let catalog = running.app.runner.catalog();
    for id in &actions {
        let entry = running.app.registry.find::<Command>(id);
        let entry = entry.unwrap_or_else(|| panic!("{id} is not in the registry"));
        assert_eq!(entry.plugin.as_str(), "editor", "{id}");
        assert!(is_action(&entry.value), "{id} takes no arguments");
        assert_eq!(entry.value.condition.as_deref(), Some("editor"), "{id}");
        assert!(catalog.check(id, &in_editor).is_ok(), "{id} in an editor");
        assert!(catalog.check(id, &window).is_err(), "{id} without one");
        let title = title(&running, id);
        running.open_palette();
        running.type_text(&title);
        assert_eq!(running.highlighted().as_deref(), Some(&*title), "{id}");
        running.press("escape");
    }
    // The items of the menu of the editor are actions of the registry, gpui-kit adds none of its own.
    let menu = catalog.menu(&Menu::Editor, &in_editor, "en");
    assert!(menu.len() >= 10, "{menu:?}");
    for item in &menu {
        assert!(actions.contains(&item.command.as_str()) || item.command.contains('.'));
        assert!(item.is_available, "{} in an editor", item.command);
    }
}

/// An action of the editor and the letter typed after it: the letter goes where the action left the caret,
/// in the same keystrokes (docs/decisions/0022).
#[gpui_kit::test]
fn ui4_a_letter_typed_after_an_action_of_the_editor_comes_after_it(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    running.open_file(FILE);
    running.update(|window, cx| {
        for keys in ["cmd-d", "x"] {
            window.dispatch_keystroke(Keystroke::parse(keys).unwrap(), cx);
        }
    });
    running.settle();
    let documents = running.documents();
    let (_, text, _, _) = documents.iter().find(|(name, ..)| name == FILE).unwrap();
    assert_eq!(text, "let a;\nxlet a;\n", "the copy has the letter");
}

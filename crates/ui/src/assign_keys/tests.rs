//! U15, UI-130: the window that gives a command its keys, over the page Keymap on `rune::Runtime` without a screen.

use rune::{PointerButton, Runtime, physical_key_from_dom};
use webcyclone_core::{ContextKeys, TrustLevel, testing as core_testing};

use super::*;
use crate::{
    settings_window::{self, KEYMAP_SEARCH_ID, Page, keymap_row_key},
    testing::{
        TestProject, click, element_text, focused, headless, key_event, press_keys, rect, settle,
        type_text, until_open, wait_until,
    },
};

/// Presses keys on a US keyboard, as the window of the system gives them: with the place of the key and the letter it types
/// in the layout.
fn press(rt: &mut Runtime<State>, keys: &str) {
    for keystroke in Keys::parse(keys).unwrap().keystrokes() {
        let key = keystroke.key.as_str();
        let base = key.chars().next().filter(|_| key.len() == 1);
        let code = match key {
            "enter" => "Enter".to_owned(),
            "escape" => "Escape".to_owned(),
            "backspace" => "Backspace".to_owned(),
            "]" => "BracketRight".to_owned(),
            digit if digit.parse::<u8>().is_ok() => format!("Digit{digit}"),
            letter if letter.len() == 1 => format!("Key{}", letter.to_uppercase()),
            function => function.to_uppercase(),
        };
        let code = physical_key_from_dom(&code).expect("a key of the keyboard");
        rt.key_with(key_event(keystroke), code, base);
        rt.frame(1. / 60.);
    }
}

struct Window {
    project: TestProject,
    rt: Runtime<State>,
}

impl Window {
    /// The page Keymap over a project with the commands `acme.one` and `acme.two` and this keymap file of the person.
    fn at_the_keymap(file: &str) -> Self {
        let project = TestProject::new();
        std::fs::write(project.paths().keymap(), file).unwrap();
        let mut rt = headless(State::opening(project.startup(), None), false);
        until_open(&mut rt);
        let commands = ["acme.one", "acme.two"].map(|id| core_testing::command(id).into());
        let mut plugin = core_testing::plugin("acme", commands.into());
        plugin.handlers = core_testing::handlers(|_| std::future::ready(Ok(())));
        let registry = rt.state.project.as_ref().unwrap().registry.clone();
        registry.register(plugin, TrustLevel::BuiltIn).unwrap();
        rt.update(|s, tx| settings_window::open_at(s, Page::KEYMAP, tx));
        settle(&mut rt, 30);
        Self { project, rt }
    }

    /// The window of a command, opened by a double click on its row.
    fn of(file: &str, command: &str) -> Self {
        let mut window = Self::at_the_keymap(file);
        window.open(command);
        window
    }

    fn open(&mut self, command: &str) {
        click(&mut self.rt, KEYMAP_SEARCH_ID);
        press_keys(&mut self.rt, "cmd-a");
        type_text(&mut self.rt, command);
        settle(&mut self.rt, 60);
        click(&mut self.rt, &keymap_row_key(0));
        click(&mut self.rt, &keymap_row_key(0));
        settle(&mut self.rt, 30);
        assert!(
            self.rt.state.assign_keys.is_open(),
            "the window of {command}"
        );
    }

    fn press(&mut self, keys: &str) {
        press(&mut self.rt, keys);
    }

    fn keys(&self) -> Option<String> {
        self.rt.state.assign_keys.keys()
    }

    /// What the window warns of.
    fn warns(&self) -> String {
        element_text(&self.rt, WARNINGS_ID).unwrap_or_default()
    }

    fn file(&self) -> String {
        std::fs::read_to_string(self.project.paths().keymap()).unwrap()
    }

    fn until_closed(&mut self) {
        wait_until(&mut self.rt, "the window closes", |s| {
            !s.assign_keys.is_open()
        });
        settle(&mut self.rt, 2);
    }

    /// The keys that run a command.
    fn shortcuts(&self, command: &str) -> Vec<String> {
        let project = self.rt.state.project.as_ref().unwrap();
        let keymap = project.keymap.keymap();
        let keys = keymap.shortcuts(command).iter();
        keys.map(ToString::to_string).collect()
    }
}

/// U15, UI-130: a double click on a row of the page Keymap opens the window; the field hears the keys before the keymap
/// does; Return writes them into the file, and the focus goes back.
#[test]
fn u15_ui130_the_person_gives_a_command_its_keys() {
    let mut window = Window::of("# mine\n", "acme.one");
    assert_eq!(focused(&mut window.rt).as_deref(), Some(FIELD_ID));
    assert!(
        element_text(&window.rt, WINDOW_ID)
            .unwrap()
            .contains("No shortcut yet")
    );
    // Nothing to write yet.
    window.press("enter");
    assert!(window.rt.state.assign_keys.is_open());

    // The keys of Find Action do not open it here.
    window.press("cmd-shift-a");
    assert_eq!(window.keys().as_deref(), Some("cmd-shift-a"));
    assert!(window.rt.state.palettes.open.is_none());
    // The next keys come instead of them, and Backspace forgets them.
    window.press("ctrl-alt-9");
    assert_eq!(window.keys().as_deref(), Some("ctrl-alt-9"));
    assert_eq!(window.warns(), "");
    window.press("backspace");
    assert_eq!(window.keys(), None);

    window.press("ctrl-alt-9");
    window.press("enter");
    window.until_closed();
    assert_eq!(
        window.file(),
        "# mine\n\n[[bindings]]\ncommand = \"acme.one\"\nkeys = \"ctrl-alt-9\"\n"
    );
    assert_eq!(window.shortcuts("acme.one"), ["ctrl-alt-9"]);
    assert_eq!(focused(&mut window.rt).as_deref(), Some(KEYMAP_SEARCH_ID));
}

/// U15, UI-130: whom the keys are taken from is said before anything is written; the person may leave them to both.
#[test]
fn u15_ui130_a_conflict_is_shown_before_the_file_is_written() {
    let two = "[[bindings]]\ncommand = \"acme.two\"\nkeys = \"ctrl-alt-9\"\n";
    let mut window = Window::of(two, "acme.one");
    window.press("ctrl-alt-9");
    let warns = window.warns();
    assert!(warns.contains("Now they run: Title."), "{warns}");
    assert_eq!(window.file(), two);
    click(&mut window.rt, ASSIGN_ID);
    window.until_closed();
    assert_eq!(window.shortcuts("acme.one"), ["ctrl-alt-9"]);
    assert!(!window.file().contains("acme.two"));

    // Both keep the keys: the new binding is the stronger one.
    let mut window = Window::of(two, "acme.one");
    window.press("ctrl-alt-9");
    click(&mut window.rt, TAKE_ID);
    settle(&mut window.rt, 30);
    click(&mut window.rt, ASSIGN_ID);
    window.until_closed();
    assert!(window.file().starts_with(two));
    assert_eq!(window.shortcuts("acme.one"), ["ctrl-alt-9"]);

    // The system has them, and nothing is written when the person thinks better of it.
    let mut window = Window::of("", "acme.one");
    window.press("cmd-h");
    assert!(
        window.warns().contains("Hide the application"),
        "{}",
        window.warns()
    );
    window.press("escape");
    window.until_closed();
    assert_eq!(window.file(), "");
}

/// U46, UI-132: a click in the field with a modifier held is a shortcut too, and so is a button at the side of the mouse; a
/// click alone only gives the field the focus.
#[test]
fn u46_ui132_the_person_gives_a_command_a_click() {
    let mut window = Window::of("", "acme.one");
    click(&mut window.rt, FIELD_ID);
    assert_eq!(window.keys(), None);
    let error = |window: &Window| window.rt.state.assign_keys.open.as_ref()?.error.clone();
    assert_eq!(error(&window), None, "not a click that is no shortcut");
    settle(&mut window.rt, 60);
    let [x, y, w, h] = rect(&window.rt, FIELD_ID);
    let (x, y) = (x + w / 2., y + h / 2.);
    let alt = PhysicalInput::Modifiers(rune::Mods::ALT);
    let none = PhysicalInput::Modifiers(rune::Mods::default());
    window.rt.physical_input(alt);
    window.rt.pointer_down(x, y);
    window.rt.pointer_up(x, y);
    window.rt.frame(1. / 60.);
    assert_eq!(window.keys().as_deref(), Some("alt-click"));
    window.rt.physical_input(none);
    window.rt.button_down(x, y, PointerButton::Forward);
    window.rt.button_up(x, y, PointerButton::Forward);
    window.rt.frame(1. / 60.);
    assert_eq!(window.keys().as_deref(), Some("button5"));
    // Forward is there already.
    assert!(!window.warns().is_empty());
    // Outside of the field the button is no shortcut.
    window.press("backspace");
    let [x, y, ..] = rect(&window.rt, WINDOW_ID);
    window.rt.button_down(x + 3., y + 3., PointerButton::Back);
    window.rt.button_up(x + 3., y + 3., PointerButton::Back);
    window.rt.frame(1. / 60.);
    assert_eq!(window.keys(), None);
}

/// U15, UI-130: two keystrokes are one shortcut when the person asks for it, and a modifier pressed twice is one too.
#[test]
fn u15_ui130_a_second_keystroke_and_a_double_tap() {
    let mut window = Window::of("", "acme.one");
    click(&mut window.rt, SECOND_ID);
    settle(&mut window.rt, 20);
    click(&mut window.rt, FIELD_ID);
    settle(&mut window.rt, 20);
    window.press("ctrl-k");
    window.press("ctrl-s");
    assert_eq!(window.keys().as_deref(), Some("ctrl-k ctrl-s"));
    window.press("ctrl-j");
    assert_eq!(window.keys().as_deref(), Some("ctrl-j"));
    window.press("ctrl-s");
    click(&mut window.rt, SECOND_ID);
    assert_eq!(
        window.keys(),
        None,
        "one of two keystrokes is not what the person chose"
    );

    click(&mut window.rt, FIELD_ID);
    let shift = |is_down| match is_down {
        true => rune::Mods::SHIFT,
        false => rune::Mods::NONE,
    };
    for is_down in [true, false, true, false] {
        window
            .rt
            .physical_input(PhysicalInput::Modifiers(shift(is_down)));
        window.rt.frame(1. / 60.);
    }
    assert_eq!(window.keys().as_deref(), Some("shift shift"));
    assert!(
        window.warns().contains("Search Everywhere"),
        "{}",
        window.warns()
    );
}

/// U15, UI-130: the keys a command has are taken away one by one, and Restore Defaults brings the ones of the default
/// keymap back; the window stays and shows the new ones.
#[test]
fn u15_ui130_keys_are_removed_and_restored() {
    let mut window = Window::of("", "Find Action");
    let shown = element_text(&window.rt, WINDOW_ID).unwrap();
    assert!(shown.contains("Default keymap"), "{shown}");
    assert!(window.rt.find(RESET_ID).is_none(), "nothing is changed");
    click(&mut window.rt, &remove_key(0));
    wait_until(&mut window.rt, "the keys are gone", |s| {
        let project = s.project.as_ref().unwrap();
        project
            .keymap
            .keymap()
            .shortcuts("ui.find-action")
            .is_empty()
    });
    settle(&mut window.rt, 30);
    assert!(window.file().contains("[[unbind]]"), "{}", window.file());
    assert!(
        element_text(&window.rt, WINDOW_ID)
            .unwrap()
            .contains("No shortcut yet")
    );
    click(&mut window.rt, RESET_ID);
    wait_until(&mut window.rt, "the keys are back", |s| {
        let project = s.project.as_ref().unwrap();
        !project
            .keymap
            .keymap()
            .shortcuts("ui.find-action")
            .is_empty()
    });
    assert_eq!(window.file(), "");
    assert!(window.rt.state.assign_keys.is_open());
}

/// U15, AG-6: a file with an error is not changed, and the window says why instead of closing.
#[test]
fn u15_ag6_a_file_with_an_error_is_not_changed() {
    let broken = "[[bindings]]\ncommand = 5\n";
    let mut window = Window::of(broken, "acme.one");
    window.press("ctrl-alt-9");
    window.press("enter");
    wait_until(&mut window.rt, "the window says why", |s| {
        let open = s.assign_keys.open.as_ref();
        open.is_some_and(|open| open.error.is_some())
    });
    settle(&mut window.rt, 2);
    let shown = element_text(&window.rt, WINDOW_ID).unwrap();
    assert!(shown.contains("Not saved"), "{shown}");
    assert_eq!(window.file(), broken);
}

/// UI-133: the window has the abbreviations of the action, the main button keeps them without new keys, and the action of a
/// word is above every other one in Find Action.
#[test]
fn u59_ui133_an_abbreviation_finds_its_action() {
    let mut window = Window::of("", "acme.two");
    click(&mut window.rt, ABBREVIATION_ID);
    type_text(&mut window.rt, "set");
    settle(&mut window.rt, 2);
    click(&mut window.rt, ASSIGN_ID);
    window.until_closed();
    let settings = window.rt.state.project.as_ref().unwrap().settings.clone();
    wait_until(&mut window.rt, "the abbreviation", |_| {
        crate::abbreviations::of(&settings, "acme.two") == "set"
    });
    let project = window.rt.state.project.clone().unwrap();
    let found = crate::palettes::find_actions("set", &project, &ContextKeys::default());
    let is_ours = |row: &crate::palettes::Row| {
        row.target == crate::palettes::Target::Action("acme.two".into())
    };
    assert!(!found.iter().any(is_ours), "its title has no such word");
    window.rt.update(settings_window::close);
    settle(&mut window.rt, 5);
    press_keys(&mut window.rt, "cmd-shift-a");
    wait_until(&mut window.rt, "Find Action", |s| s.palettes.open.is_some());
    type_text(&mut window.rt, "set");
    settle(&mut window.rt, 5);
    let labels = crate::palettes::labels(&window.rt.state);
    let title = project.registry.text("acme", "title", "en");
    assert!(labels.len() > 1, "{labels:?}");
    assert_eq!(labels[0], title, "{labels:?}");
    // The whole word, not how it begins.
    press_keys(&mut window.rt, "backspace");
    settle(&mut window.rt, 5);
    let labels = crate::palettes::labels(&window.rt.state);
    assert_ne!(labels.first(), Some(&title), "{labels:?}");

    let window = Window::of("", "acme.two");
    assert_eq!(
        window
            .rt
            .state
            .assign_keys
            .open
            .as_ref()
            .unwrap()
            .typed
            .text,
        ""
    );
}

/// U15, UI-130: the keys the command has already are not given to it once more; when they are taken away under the field,
/// the same ones can be given again.
#[test]
fn u15_ui130_the_keys_of_the_command_itself_are_not_given_twice() {
    let own = "[[bindings]]\ncommand = \"acme.one\"\nkeys = \"ctrl-alt-9\"\n";
    let mut window = Window::of(own, "acme.one");
    window.press("ctrl-alt-9");
    window.press("enter");
    settle(&mut window.rt, 30);
    assert!(window.rt.state.assign_keys.is_open(), "nothing to write");
    assert_eq!(window.file(), own);
    click(&mut window.rt, &remove_key(0));
    wait_until(&mut window.rt, "the keys are gone", |s| {
        let keymap = s.project.as_ref().unwrap().keymap.keymap();
        keymap.shortcuts("acme.one").is_empty()
    });
    settle(&mut window.rt, 30);
    assert_eq!(window.keys().as_deref(), Some("ctrl-alt-9"));
    window.press("enter");
    window.until_closed();
    assert_eq!(window.shortcuts("acme.one"), ["ctrl-alt-9"]);
}

/// U15, UI-130: a key that is held repeats, and one that goes up is told of too: neither is a second keystroke. A key
/// between two presses of Shift makes them no double one.
#[test]
fn u15_ui130_a_held_key_is_one_keystroke() {
    let mut window = Window::of("", "acme.one");
    click(&mut window.rt, SECOND_ID);
    settle(&mut window.rt, 20);
    click(&mut window.rt, FIELD_ID);
    settle(&mut window.rt, 20);
    window.press("ctrl-k");
    for (pressed, repeat) in [(true, true), (true, true), (false, false)] {
        window.rt.physical_input(PhysicalInput::Key {
            key: PhysicalKeyCode::KeyK,
            mods: rune::Mods::CTRL,
            pressed,
            repeat,
            text: None,
            consumed_mods: rune::Mods::NONE,
        });
        window.rt.frame(1. / 60.);
    }
    assert_eq!(window.keys().as_deref(), Some("ctrl-k"));
    window.press("ctrl-s");
    assert_eq!(window.keys().as_deref(), Some("ctrl-k ctrl-s"));

    let mut window = Window::of("", "acme.one");
    let taps_shift = |window: &mut Window| {
        for mods in [rune::Mods::SHIFT, rune::Mods::NONE] {
            window.rt.physical_input(PhysicalInput::Modifiers(mods));
            window.rt.frame(1. / 60.);
        }
    };
    taps_shift(&mut window);
    window.press("ctrl-j");
    taps_shift(&mut window);
    assert_eq!(window.keys().as_deref(), Some("ctrl-j"));
}

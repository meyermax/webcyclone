//! UI-8: the menu of the application (docs/decisions/0042, 0043): what it has, which items can be run, what
//! an item does with a window in front and with none, which keys it shows; the application without windows.

use gpui_kit::{Action, AppContext as _, OwnedMenuItem, TestAppContext, test::TestWindowExt as _};
use webcyclone_app::{
    CLOSE_PROJECT, Minimize, NEXT_PROJECT, OPEN_PROJECT, PROJECT_LIST_ID, QUIT, RECENT_PROJECTS,
    Unavailable, reopen, welcome_window,
};
use webcyclone_ui::commands::RunCommand;

use crate::support::{Profile, Running, user_binding};

/// An item as a line: its name, then `→ command` for a command that can be run, `✗ command` for one that cannot
/// now, `→ Action` for an action of the system.
fn line(item: &OwnedMenuItem) -> String {
    match item {
        OwnedMenuItem::Separator => "—".to_owned(),
        OwnedMenuItem::Action { name, action, .. } => {
            let action = action.as_any();
            if let Some(command) = action.downcast_ref::<RunCommand>() {
                format!("{name} → {}", command.id)
            } else if let Some(unavailable) = action.downcast_ref::<Unavailable>() {
                format!("{name} ✗ {}", unavailable.id)
            } else {
                let name_of = action_name(item);
                format!("{name} → {name_of}")
            }
        }
        OwnedMenuItem::Submenu(menu) => format!("{} …", menu.name),
        OwnedMenuItem::SystemMenu(menu) => format!("{} (system)", menu.name),
    }
}

fn action_name(item: &OwnedMenuItem) -> String {
    let OwnedMenuItem::Action { action, .. } = item else {
        return String::new();
    };
    let name = action.name();
    name.rsplit("::").next().unwrap_or(name).to_owned()
}

impl Running {
    /// The menus, a line an item.
    fn menu(&self) -> Vec<(String, Vec<String>)> {
        self.settle_menu();
        let menus = self.cx.borrow().update(|cx| cx.get_menus());
        let menus = menus.expect("the application has a menu");
        menus
            .iter()
            .map(|menu| (menu.name.to_string(), menu.items.iter().map(line).collect()))
            .collect()
    }

    /// The action of the item with this name.
    fn item(&self, name: &str) -> Box<dyn Action> {
        let menus = self.cx.borrow().update(|cx| cx.get_menus()).unwrap();
        let items = menus.iter().flat_map(|menu| menu.items.iter());
        let found = items.filter_map(|item| match item {
            OwnedMenuItem::Action {
                name: found,
                action,
                ..
            } if found == name => Some(action.boxed_clone()),
            _ => None,
        });
        found
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("no item {name}"))
    }

    /// The menu is made again at the next turn after a change.
    fn settle_menu(&self) {
        self.cx.borrow().run_until_parked();
    }

    /// What the system does with an item when no window is in front.
    fn choose_without_window(&self, name: &str) {
        let action = self.item(name);
        self.cx.borrow().update(|cx| cx.dispatch_action(&*action));
        self.settle_menu();
    }

    /// Closes a window as the user does: it is not the active one any more, then it is gone.
    fn close(&self, window: gpui_kit::AnyWindowHandle) {
        {
            let cx = self.cx.borrow();
            let mut visual = gpui_kit::VisualTestContext::from_window(window, &cx);
            visual.deactivate_window();
        }
        let mut cx = self.cx.borrow_mut();
        cx.update_window(window, |_, window, _| window.remove_window())
            .unwrap();
        drop(cx);
        self.settle_menu();
    }

    fn is_available(&self, name: &str) -> bool {
        let action = self.item(name);
        self.cx
            .borrow()
            .update(|cx| cx.is_action_available(&*action))
    }
}

/// UI-8: the menu of the application, File and Window; the items of the commands run the commands of the
/// registry, the others are what the system does with the application and its windows.
#[gpui_kit::test]
fn ui8_the_menu_has_the_commands_of_the_projects_and_the_items_of_the_system(
    cx: &mut TestAppContext,
) {
    let running = Profile::new().start(cx);
    let menu = running.menu();
    let expected = [
        (
            "WebCyclone",
            vec![
                "Settings… → ui.open-settings",
                "—",
                "Hide WebCyclone → Hide",
                "Hide Others → HideOthers",
                "Show All → ShowAll",
                "—",
                "Quit WebCyclone → app.quit",
            ],
        ),
        (
            "File",
            vec![
                "Open Project… → app.open-project",
                "Recent Projects → app.recent-projects",
                "—",
                "Close Project → app.close-project",
            ],
        ),
        (
            "Window",
            vec![
                "Minimize → Minimize",
                "Zoom → Zoom",
                "—",
                "Next Project → app.next-project",
                "Previous Project → app.previous-project",
            ],
        ),
    ];
    let expected: Vec<(String, Vec<String>)> = expected
        .into_iter()
        .map(|(name, items)| {
            (
                name.to_owned(),
                items.into_iter().map(str::to_owned).collect(),
            )
        })
        .collect();
    assert_eq!(menu, expected);
}

/// UI-8: an item that has nothing to do is not available: Close Project and the next and previous project
/// without a project; Minimize and Zoom without a window. The rest can always be run.
#[gpui_kit::test]
fn ui8_an_item_with_nothing_to_do_is_not_available(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    for name in [
        "Settings…",
        "Close Project",
        "Next Project",
        "Open Project…",
        "Quit WebCyclone",
        "Hide WebCyclone",
        "Hide Others",
        "Show All",
        "Minimize",
        "Zoom",
    ] {
        assert!(running.is_available(name), "{name} with a project");
    }
    running.app.runner.run(CLOSE_PROJECT, &running.context());
    running.settle();
    let menu = running.menu();
    let lines: Vec<&String> = menu.iter().flat_map(|(_, items)| items).collect();
    for line in [
        "Settings… ✗ ui.open-settings",
        "Close Project ✗ app.close-project",
        "Next Project ✗ app.next-project",
        "Previous Project ✗ app.previous-project",
        "Minimize → Minimize",
        "Open Project… → app.open-project",
        "Recent Projects → app.recent-projects",
    ] {
        assert!(
            lines.iter().any(|found| *found == line),
            "{line} in {lines:?}"
        );
    }
    assert!(!running.is_available("Close Project"));
    assert!(running.is_available("Recent Projects"));

    // No window at all (macOS keeps the application).
    let welcome = running.cx.borrow().update(welcome_window).unwrap();
    running.close(welcome);
    let menu = running.menu();
    let lines: Vec<&String> = menu.iter().flat_map(|(_, items)| items).collect();
    for line in ["Minimize ✗ minimize", "Zoom ✗ zoom"] {
        assert!(
            lines.iter().any(|found| *found == line),
            "{line} in {lines:?}"
        );
    }
    assert!(!running.is_available("Minimize"));
}

/// UI-8: an item runs its command in the window in front; with no window, Open Project… asks the system, Recent
/// Projects opens the window without a project with the list, Quit quits, the Dock brings a window back.
#[gpui_kit::test]
fn ui8_an_item_runs_its_command_with_a_window_and_without_one(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    let in_window = |name: &str| {
        let action = running.item(name);
        running.update(|window, cx| window.dispatch_action(action, cx));
        running.settle();
    };
    in_window("Recent Projects");
    assert!(
        running.recent_projects().is_some(),
        "the list over the window"
    );
    running.press("escape");
    // Settings… of the application menu: the settings window over the window of the project.
    assert_eq!(running.settings_page(), None);
    in_window("Settings…");
    assert!(running.settings_page().is_some(), "the settings window");
    running.press("escape");
    assert_eq!(running.settings_page(), None, "closed again");
    in_window("Open Project…");
    assert!(running.picks_a_directory());
    running.cx.borrow().simulate_path_prompt_response(|_| None);
    // The window that closes is not the active one any more, as on macOS (the test platform keeps it).
    {
        let cx = running.cx.borrow();
        let mut visual = gpui_kit::VisualTestContext::from_window(running.app.window, &cx);
        visual.deactivate_window();
    }
    in_window("Close Project");
    assert!(!running.window_is_open(), "the project is closed");

    let welcome = running.cx.borrow().update(welcome_window).unwrap();
    running.close(welcome);
    running.settle_menu();
    assert!(running.cx.borrow().windows().is_empty());

    running.choose_without_window("Open Project…");
    assert!(
        running.picks_a_directory(),
        "the system is asked without a window"
    );
    running.cx.borrow().simulate_path_prompt_response(|_| None);
    running.settle_menu();
    assert!(
        running.cx.borrow().windows().is_empty(),
        "cancelled: still none"
    );

    running.choose_without_window("Recent Projects");
    let welcome = running
        .cx
        .borrow()
        .update(welcome_window)
        .expect("the window without a project");
    let mut cx = running.cx.borrow_mut();
    let has_list = cx.update_window(welcome, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(PROJECT_LIST_ID).is_some()
    });
    drop(cx);
    assert_eq!(
        has_list.ok(),
        Some(true),
        "with the list of recent projects"
    );
    running.close(welcome);
    running.settle_menu();

    running.cx.borrow().update(reopen);
    running.settle_menu();
    assert!(
        running.cx.borrow().update(welcome_window).is_some(),
        "the Dock brings the window without a project back"
    );
    let welcome = running.cx.borrow().update(welcome_window).unwrap();
    running.close(welcome);
    running.settle_menu();

    assert_eq!(running.quits.get(), 0);
    running.choose_without_window("Quit WebCyclone");
    assert_eq!(running.quits.get(), 1, "Quit without a window");
}

/// UI-8, UI-1: the keys an item shows are the keys of its command in the keymap, the ones GPUI has (the menu of
/// macOS asks GPUI for them); a change of the keymap changes them. The keys of an item run it once.
#[gpui_kit::test]
fn ui8_the_items_show_the_keys_of_the_keymap(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx);
    let keys = |command: &str| {
        let action = RunCommand::new(command.to_owned());
        running.cx.borrow().update(|cx| {
            let bindings = cx.key_bindings();
            let bindings = bindings.borrow();
            let found = bindings.bindings_for_action(&action);
            let found = found.map(|binding| {
                let keys = binding.keystrokes().iter();
                keys.map(|key| key.unparse(gpui_kit::OperatingSystem::Mac))
                    .collect::<Vec<_>>()
                    .join(" ")
            });
            found.collect::<Vec<_>>()
        })
    };
    let item_keys = |name: &str| {
        let action = running.item(name);
        let command = action
            .as_any()
            .downcast_ref::<RunCommand>()
            .unwrap()
            .id
            .clone();
        keys(&command)
    };
    assert_eq!(
        item_keys("Open Project…"),
        [running.shortcut(OPEN_PROJECT).to_string()]
    );
    assert_eq!(item_keys("Quit WebCyclone"), ["cmd-q"]);
    assert_eq!(item_keys("Settings…"), ["cmd-,"]);
    assert_eq!(
        item_keys("Next Project"),
        [running.shortcut(NEXT_PROJECT).to_string()]
    );

    std::fs::write(profile.keymap(), user_binding("f9", OPEN_PROJECT)).unwrap();
    running.read_files_again();
    let found = item_keys("Open Project…");
    assert!(found.contains(&"f9".to_owned()), "{found:?}");

    // The keys of the item run it once: one question to the system.
    running.press("f9");
    assert!(running.picks_a_directory());
    running.cx.borrow().simulate_path_prompt_response(|_| None);
    running.settle();
    assert!(!running.picks_a_directory(), "asked once");
    let _ = (QUIT, RECENT_PROJECTS, Minimize);
}

/// UI-1: whoever wants to know (the test of the keys in a real window, `tests/system_keys`) is told of each
/// command that runs for the user once, before it runs: by keys, from a palette, from an item of the menu with
/// a window and without one, also one that only the runner of the process can run.
#[gpui_kit::test]
fn ui1_each_command_that_runs_for_the_user_is_told_once(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    let ran: std::rc::Rc<std::cell::RefCell<Vec<String>>> = std::rc::Rc::default();
    let log = ran.clone();
    running.cx.borrow().update(|cx| {
        webcyclone_ui::commands::on_run(move |id, _| log.borrow_mut().push(id.to_owned()), cx);
    });
    let take = || std::mem::take(&mut *ran.borrow_mut());

    running.press_shortcut(webcyclone_ui::FIND_ACTION);
    assert_eq!(take(), ["ui.find-action"], "by keys");
    running.type_text("Recent Projects");
    running.press("enter");
    assert_eq!(take(), [RECENT_PROJECTS], "from the palette");
    running.press("escape");
    take();

    let action = running.item("Recent Projects");
    running.update(|window, cx| window.dispatch_action(action, cx));
    running.settle();
    assert_eq!(take(), [RECENT_PROJECTS], "from the menu in the window");
    running.press("escape");
    take();

    {
        let cx = running.cx.borrow();
        let mut visual = gpui_kit::VisualTestContext::from_window(running.app.window, &cx);
        visual.deactivate_window();
    }
    running.update(webcyclone_app::close_project);
    running.settle_menu();
    let welcome = running.cx.borrow().update(welcome_window).unwrap();
    running.close(welcome);
    take();
    running.choose_without_window("Recent Projects");
    assert_eq!(take(), [RECENT_PROJECTS], "from the menu without a window");
    let welcome = running.cx.borrow().update(welcome_window).unwrap();
    running.close(welcome);
    take();
    // A command that only the runner of the process does without a window.
    let settings = RunCommand::new("ui.open-settings");
    running
        .cx
        .borrow()
        .update(|cx| cx.dispatch_action(&settings));
    running.settle_menu();
    assert_eq!(take(), ["ui.open-settings"], "by the runner of the process");
}

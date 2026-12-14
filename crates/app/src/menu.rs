//! The menu of the application (UI-8, docs/decisions/0042, 0043): the minimal one of macOS. The application
//! menu (Settings…, Hide, Hide Others, Show All, Quit), File (Open Project…, Recent Projects, Close Project), Window
//! (Minimize, Zoom, Next and Previous Project; the system adds its items of the tabs and the list of the
//! windows to the menu called Window).
//!
//! The items of commands run the commands of the registry (`RunCommand`), and their keys are the ones of the
//! keymap, which GPUI has: the menu is made again whenever the keys are bound anew. GPUI asks whether an item
//! can be run by whether something answers its action; something always answers `RunCommand`, so an item
//! that has nothing to do now — Close Project without a project — gets an action nobody answers instead
//! ([`Unavailable`]), and the menu is made again when that changes. Hide, Hide Others, Show All, Minimize and
//! Zoom are what the system does with the application and its windows: actions of GPUI, not commands of the
//! registry (the test platform of GPUI cannot minimize or zoom), with the keys of the system on macOS.

use gpui_kit::{Action, App, Global, KeyBinding, Menu, MenuItem, SharedString, actions};
use rust_i18n::t;
use webcyclone_ui::{OPEN_SETTINGS, alive::Alive, commands::RunCommand};

use crate::{
    plugin::{CLOSE_PROJECT, NEXT_PROJECT, OPEN_PROJECT, PREVIOUS_PROJECT, QUIT, RECENT_PROJECTS},
    projects::project_windows_in_open_order,
};

actions!(webcyclone_menu, [Hide, HideOthers, ShowAll, Minimize, Zoom]);

/// The action of an item that has nothing to do now: nobody answers it, so the system shows the item as not
/// available. `id`: the command or the action it stands for.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = webcyclone_menu, no_json)]
pub struct Unavailable {
    pub id: SharedString,
}

/// Whether the menu is to be made again at the next turn.
#[derive(Default)]
struct Pending(bool);

impl Global for Pending {}

/// The menu, what its own actions do and the keys of the system for them; once for the process.
pub(crate) fn install(cx: &mut App) {
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Minimize, cx| {
        if let Some(window) = cx.active_window() {
            let _ = window.update(cx, |_, window, _| window.minimize_window());
        }
    });
    cx.on_action(|_: &Zoom, cx| {
        if let Some(window) = cx.active_window() {
            let _ = window.update(cx, |_, window, _| window.zoom_window());
        }
    });
    if cx.platform_info().is_mac() {
        // The keys of the system; a binding of the keymap is stronger in a window.
        cx.bind_keys([
            KeyBinding::new("cmd-h", Hide, None),
            KeyBinding::new("alt-cmd-h", HideOthers, None),
            KeyBinding::new("cmd-m", Minimize, None),
        ]);
    }
    webcyclone_ui::commands::on_keys_bound(refresh_later, cx);
    refresh(cx);
}

/// The menus as they are now.
pub(crate) fn menus(cx: &App) -> Vec<Menu> {
    // A project that waits is a project of the menu too (docs/decisions/0044).
    let has_project = !project_windows_in_open_order(cx).is_empty();
    let has_window = !cx.windows().is_empty();
    let command = |title: String, id: &'static str, can_run: bool| {
        let id = SharedString::from(id);
        match can_run {
            true => MenuItem::action(title, RunCommand::new(id)),
            false => MenuItem::action(title, Unavailable { id }),
        }
    };
    let window_action =
        |title: String, action: Box<dyn Action>, name: &'static str| match has_window {
            true => MenuItem::Action {
                name: title.into(),
                action,
                os_action: None,
                checked: false,
                disabled: false,
            },
            false => MenuItem::action(title, Unavailable { id: name.into() }),
        };
    vec![
        Menu {
            name: t!("application.name").into(),
            items: vec![
                // Where macOS has it; the settings window opens over the window of a project.
                command(t!("menu.settings").into_owned(), OPEN_SETTINGS, has_project),
                MenuItem::separator(),
                MenuItem::action(t!("menu.hide").into_owned(), Hide),
                MenuItem::action(t!("menu.hide_others").into_owned(), HideOthers),
                MenuItem::action(t!("menu.show_all").into_owned(), ShowAll),
                MenuItem::separator(),
                command(t!("menu.quit").into_owned(), QUIT, true),
            ],
            disabled: false,
        },
        Menu {
            name: t!("menu.file").into(),
            items: vec![
                command(t!("commands.open_project").into_owned(), OPEN_PROJECT, true),
                command(
                    t!("commands.recent_projects").into_owned(),
                    RECENT_PROJECTS,
                    true,
                ),
                MenuItem::separator(),
                command(
                    t!("commands.close_project").into_owned(),
                    CLOSE_PROJECT,
                    has_project,
                ),
            ],
            disabled: false,
        },
        // GPUI makes the menu named "Window" the menu of the windows of the system, which adds its items of the
        // tabs and the list of the windows: the English name, whatever the language of the rest.
        Menu {
            name: t!("menu.window").into(),
            items: vec![
                window_action(
                    t!("menu.minimize").into_owned(),
                    Box::new(Minimize),
                    "minimize",
                ),
                window_action(t!("menu.zoom").into_owned(), Box::new(Zoom), "zoom"),
                MenuItem::separator(),
                command(
                    t!("commands.next_project").into_owned(),
                    NEXT_PROJECT,
                    has_project,
                ),
                command(
                    t!("commands.previous_project").into_owned(),
                    PREVIOUS_PROJECT,
                    has_project,
                ),
            ],
            disabled: false,
        },
    ]
}

/// Makes the menu again, with the keys GPUI has now.
pub(crate) fn refresh(cx: &mut App) {
    cx.default_global::<Pending>().0 = false;
    let menus = menus(cx);
    cx.set_menus(menus);
}

/// Makes the menu again at the next turn, once for any number of changes: not in the middle of a keystroke
/// that the system and a window handle.
pub(crate) fn refresh_later(cx: &mut App) {
    let pending = cx.default_global::<Pending>();
    if pending.0 {
        return;
    }
    pending.0 = true;
    let alive = Alive::of(cx);
    cx.spawn(async move |cx| {
        if alive.is_alive() {
            cx.update(refresh);
        }
    })
    .detach();
}

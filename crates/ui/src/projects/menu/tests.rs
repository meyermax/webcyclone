use std::collections::{BTreeSet, HashMap};

use webcyclone_core::{
    ContextKeys, Keymap, Registry, TrustLevel,
    api::{
        Plugin,
        commands::Command,
        manifest::{Manifest, StringResource},
    },
    testing::handlers,
};

use super::*;
use crate::{
    own_menus,
    projects::plugin::{Scope, plugin as app},
};

/// The commands of the program, and some of the editor: one works in an editor only, one asks for an argument.
fn registry(scope: Scope) -> Registry {
    let registry = Registry::new();
    let (app, _requests) = app(scope);
    registry.register(app, TrustLevel::BuiltIn).unwrap();
    if scope == Scope::Project {
        let command = |id: &str, condition: Option<&str>, required: bool| {
            Command {
                id: id.into(),
                title_key: id.replace('.', "_"),
                condition: condition.map(str::to_owned),
                parameters: required
                    .then(|| webcyclone_core::api::commands::Parameter {
                        name: "path".into(),
                        kind: webcyclone_core::api::values::ValueKind::Text,
                        required,
                    })
                    .into_iter()
                    .collect(),
            }
            .into()
        };
        let ids = [
            "editor.save-all",
            "editor.find",
            "editor.toggle-soft-wrap",
            "editor.reload-from-disk",
        ];
        let titles = ids.map(|id| format!("{} = \"{id}\"\n", id.replace('.', "_")));
        let strings = format!("name = \"Editor\"\n{}", titles.concat());
        let manifest = Manifest {
            id: "editor".into(),
            name_key: "name".into(),
            version: "1.0.0".into(),
            api_version: webcyclone_core::api::VERSION.into(),
            contributions: vec![
                command("editor.save-all", None, false),
                command("editor.find", Some("editor"), false),
                command("editor.toggle-soft-wrap", Some("editor"), false),
                command("editor.reload-from-disk", None, true),
            ],
            strings: vec![StringResource {
                locale: "en".into(),
                toml: strings,
            }],
            author: None,
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        };
        let handlers = handlers(|_| async { Ok(()) });
        let editor = Plugin { manifest, handlers };
        registry.register(editor, TrustLevel::BuiltIn).unwrap();
    }
    registry
}

/// What a test says of the window; the rest is as in a window where nothing happened.
#[derive(Default)]
struct Given {
    is_full_screen: bool,
    has_others: bool,
    context: ContextKeys,
    marks: HashMap<&'static str, bool>,
    recent: Vec<PathBuf>,
    own: Own,
}

fn made(of: Of, given: Given) -> Vec<Item> {
    let registry = registry(match of {
        Of::Project => Scope::Project,
        _ => Scope::Process,
    });
    items(&Facts {
        of,
        is_full_screen: given.is_full_screen,
        has_others: given.has_others,
        keymap: &Keymap::default(),
        registry: &registry,
        context: &given.context,
        marks: &given.marks,
        recent: &given.recent,
        names: &[],
        own: &given.own,
    })
}

/// The commands that can be chosen.
fn enabled(items: &[Item]) -> BTreeSet<&'static str> {
    let commands = table::commands().into_iter();
    commands
        .filter(|id| find(items, id).is_some_and(|item| item.is_enabled))
        .collect()
}

/// UI-8, U41 (docs/decisions/0043, 0044, 0191): Open Project… and the last projects work in every window and without one,
/// as the log does; the commands of a project need one, and a project that waits is one.
#[test]
fn rs3_ui8_u41_the_menu_has_what_can_be_done_in_the_window_in_front() {
    let always = [
        plugin::NEW_PROJECT,
        plugin::OPEN,
        plugin::OPEN_PROJECT,
        plugin::CLONE,
        plugin::RECENT_PROJECTS,
        plugin::SHOW_LOG,
        plugin::COLLECT_LOGS,
    ];
    let of_projects = [plugin::CLOSE_PROJECT, plugin::CLOSE_ALL];
    let always: BTreeSet<_> = always.into();
    let waiting: BTreeSet<_> = always.iter().copied().chain(of_projects).collect();
    let mut project = waiting.clone();
    project.extend([
        plugin::TRUST_PROJECT,
        plugin::RELOAD_ALL,
        plugin::RENAME,
        plugin::SAVE_TEMPLATE,
        "editor.save-all",
    ]);
    assert_eq!(enabled(&made(Of::Welcome, Given::default())), always);
    assert_eq!(enabled(&made(Of::Nothing, Given::default())), always);
    assert_eq!(enabled(&made(Of::Waiting, Given::default())), waiting);
    assert_eq!(enabled(&made(Of::Project, Given::default())), project);
    // Close Other Projects waits for another one, and so do the ones that go to it.
    let others = made(
        Of::Project,
        Given {
            has_others: true,
            ..Given::default()
        },
    );
    project.extend([
        plugin::CLOSE_OTHERS,
        plugin::NEXT_PROJECT,
        plugin::PREVIOUS_PROJECT,
    ]);
    assert_eq!(enabled(&others), project);
}

/// webcyclone-952.5: the row of the tabs is of any window with a project; there is something to merge when another one is
/// open. Zoom is an item of Rune, not one more of ours.
#[test]
fn b952_5_the_items_of_the_tabs_wait_for_another_project() {
    let can = |of: Of, has_others: bool, wanted: Act| {
        let given = Given {
            has_others,
            ..Given::default()
        };
        let mut items = made(of, given).into_iter();
        let found = items.find_map(|item| match item.what {
            What::OfWindow {
                act, is_enabled, ..
            } if act == wanted && item.place == Place::Window => Some(is_enabled),
            _ => None,
        });
        found.expect("an item of the menu Window")
    };
    for of in [Of::Project, Of::Waiting] {
        assert!(!can(of, false, Act::MergeAll) && can(of, true, Act::MergeAll));
        assert!(can(of, false, Act::TabBar) && can(of, true, Act::TabBar));
    }
    for of in [Of::Welcome, Of::Nothing] {
        assert!(!can(of, true, Act::MergeAll) && !can(of, true, Act::TabBar));
    }
    let titles = paths(&made(Of::Project, Given::default()));
    assert!(
        !titles.iter().any(|title| title == "Window > Zoom"),
        "{titles:?}"
    );
}

/// U41, U42: a command that nobody registered has no item, nor one that asks for an argument, and no menu, submenu or
/// line stays behind it; the item of a command that does not work where the focus is waits for it.
#[test]
fn u42_an_item_is_there_when_its_command_is() {
    let items = made(Of::Project, Given::default());
    assert_eq!(
        paths(&items),
        [
            "File > New Project…",
            "File > Open…",
            "File > Open Project…",
            "File > Clone Repository…",
            "File > Recent Projects > All Recent Projects…",
            "File > Rename Project…",
            "File > Save Project as Template…",
            "File > Close Project",
            "File > Close All Projects",
            "File > Close Other Projects",
            "File > -",
            "File > editor.save-all",
            "File > Reload All from Disk",
            "File > -",
            "File > Trust Project",
            "Edit > -",
            "Edit > Find > editor.find",
            "View > Appearance > Enter Full Screen",
            "View > -",
            "View > Active Editor > Soft-Wrap",
            "Window > -",
            "Window > Next Project",
            "Window > Previous Project",
            "Window > -",
            "Window > Show or Hide Tab Bar",
            "Window > Merge All Windows",
            "Help > Show Log in Finder",
            "Help > Collect Logs and Diagnostic Data",
        ]
    );
    assert!(!find(&items, "editor.find").unwrap().is_enabled);
    let mut editor = ContextKeys::new();
    editor.add("editor");
    let items = made(
        Of::Project,
        Given {
            context: editor,
            ..Given::default()
        },
    );
    assert!(find(&items, "editor.find").unwrap().is_enabled);
    assert!(find(&items, "editor.save-all").unwrap().is_enabled);
}

/// U42: a command that turns something has a check mark, the others have none.
#[test]
fn u42_what_is_on_has_a_check_mark() {
    for is_on in [true, false] {
        let marks = HashMap::from([("editor.toggle-soft-wrap", is_on)]);
        let items = made(
            Of::Project,
            Given {
                marks,
                ..Given::default()
            },
        );
        assert_eq!(
            find(&items, "editor.toggle-soft-wrap").unwrap().is_on,
            Some(is_on)
        );
        assert_eq!(find(&items, "editor.find").unwrap().is_on, None);
    }
}

/// U57, UI-20: a command that the person hid has no item in any menu, and one they added is at the end of its menu, after a
/// line; one that nobody has, or that asks for an argument, is not there.
#[test]
fn u57_ui20_the_menus_are_as_the_person_wants_them() {
    let settings = |added: &[&str], hidden: &[&str]| {
        let added = added.iter().map(|line| own_menus::added_of(line).unwrap());
        let hidden = hidden.iter().map(|&command| command.to_owned());
        Own::new(added.collect(), hidden.collect())
    };
    let added = [
        "help: editor.save-all",
        "help: editor.reload-from-disk",
        "git: acme.none",
        "refactor: editor.find",
    ];
    let own = settings(&added, &["editor.save-all", "editor.toggle-soft-wrap"]);
    let items = made(
        Of::Project,
        Given {
            own,
            ..Given::default()
        },
    );
    let all = paths(&items);
    assert!(
        !all.iter().any(|path| path.ends_with("editor.save-all")),
        "hidden everywhere"
    );
    assert!(
        !all.iter().any(|path| path.contains("Active Editor")),
        "an empty submenu"
    );
    assert!(
        all.contains(&"Refactor > editor.find".to_owned()),
        "{all:?}"
    );
    assert!(!all.iter().any(|path| path.starts_with("Git")), "{all:?}");
    let own = settings(&added, &[]);
    let items = made(
        Of::Project,
        Given {
            own,
            ..Given::default()
        },
    );
    let of_help = paths(&items).into_iter();
    let of_help: Vec<String> = of_help.filter(|path| path.starts_with("Help")).collect();
    assert_eq!(
        of_help[of_help.len() - 2..],
        ["Help > -", "Help > editor.save-all"]
    );
}

/// U41, UI-93: the last projects by their names, the ones of one name with what tells them apart, as many as a menu can
/// have; the list with all of them comes after a line.
#[test]
fn u41_the_last_projects_are_in_the_menu() {
    let recent: Vec<PathBuf> = ["/work/app", "/old/app", "/work/lib"]
        .map(PathBuf::from)
        .into();
    let given = Given {
        recent: recent.clone(),
        ..Given::default()
    };
    let items = made(Of::Welcome, given);
    let all = paths(&items);
    let of_recent: Vec<&str> = all
        .iter()
        .filter_map(|path| path.strip_prefix("File > Recent Projects > "))
        .collect();
    let titles = titles::titles(&recent, &[]);
    assert_eq!(
        of_recent,
        [&titles[0], &titles[1], "lib", "-", "All Recent Projects…"]
    );
    assert_ne!(titles[0], titles[1]);
    // U21, UI-13: the menu of the icon in the Dock has them too.
    let in_the_dock = |all: &[String]| -> Vec<String> {
        let all = all.iter().filter_map(|path| path.strip_prefix("Dock > "));
        all.map(str::to_owned).collect()
    };
    assert_eq!(in_the_dock(&all), [&titles[0], &titles[1], "lib"]);
    let many = (0..40).map(|at| format!("/work/{at}").into()).collect();
    let items = made(
        Of::Welcome,
        Given {
            recent: many,
            ..Given::default()
        },
    );
    let all = paths(&items);
    assert_eq!(in_the_dock(&all).len(), IN_THE_DOCK);
    let shown = all
        .into_iter()
        .filter(|path| path.starts_with("File > Recent Projects > "));
    assert_eq!(shown.count(), RECENT + 2);
}

/// RS-12, UI-8: Rune puts Zoom into the menu Window itself, so the program has none; the item of the full screen says
/// what it does now.
#[test]
fn rs12_ui8_the_menu_window_has_no_second_zoom_and_says_what_the_full_screen_does() {
    for (is_full_screen, title) in [(false, "Enter Full Screen"), (true, "Exit Full Screen")] {
        let items = made(
            Of::Project,
            Given {
                is_full_screen,
                ..Given::default()
            },
        );
        let all = paths(&items);
        let of_the_screen: Vec<_> = all
            .iter()
            .filter(|path| path.ends_with("Full Screen"))
            .collect();
        assert_eq!(of_the_screen, [&format!("View > Appearance > {title}")]);
        assert!(
            !all.iter()
                .any(|path| path.ends_with("Zoom") || path.ends_with("Minimize"))
        );
    }
}

/// U41, U42, U13: a command is in the menus once, so the search of the menu Help finds it once.
#[test]
fn u41_u42_u13_no_command_is_in_two_menus() {
    let mut seen = BTreeSet::new();
    let again: Vec<_> = table::commands()
        .into_iter()
        .filter(|id| !seen.insert(*id))
        .collect();
    assert_eq!(again, Vec::<&str>::new());
}

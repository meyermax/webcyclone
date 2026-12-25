//! U13, U41, U42 (docs/decisions/0191): the menus of macOS over a project with the built-in plugins of this build.

use webcyclone_ui::{
    projects::{
        desk::{Desk, Directory, Making, Person},
        menu::{self, table},
    },
    testing::click,
    tool_windows::row_key,
};

const TREE: &str = "project-tree.project";

fn desk(person: &Person, root: &std::path::Path) -> Desk {
    let making = Making {
        plugins: webcyclone_app::register_builtin_plugins,
        with_views: webcyclone_app::register_builtin_views,
        ..Making::default()
    };
    Desk::start_as(person, Some(root), making)
}

/// U13, U41, U42: every command of the table is one of this build and runs without an argument; the ones the program
/// behind the windows has are not here.
#[test]
fn u13_u41_u42_every_command_of_the_menus_is_there() {
    let (person, project) = (Person::new(), Directory::new("a").file("f.ts", "let a;\n"));
    let mut desk = desk(&person, project.root());
    let key = desk.key_of(project.root());
    let missing = |desk: &Desk| -> Vec<&str> {
        let menu = desk.menu(&key);
        let commands = table::commands().into_iter();
        commands
            .filter(|id| menu::find(&menu, id).is_none())
            .collect()
    };
    let of_the_program = [
        "app.create-launcher",
        "app.show-agent-changes",
        "app.undo-agent-changes",
        "app.redo-agent-changes",
        "app.plugin-permissions",
    ];
    desk.settle(20);
    assert_eq!(missing(&desk), of_the_program);

    let all = menu::paths(&desk.menu(&key));
    for item in [
        "View > Tool Windows > Project",
        "View > Tool Windows > Terminal",
        "Git > Commit…",
        "Git > Push…",
        "Git > Patch > Apply Patch…",
        "Tools > New Terminal Tab",
    ] {
        assert!(all.iter().any(|path| path == item), "{item}: {all:#?}");
    }
    desk.quit();
}

/// U42: the items follow the window: what needs an editor waits for one, the check marks say what is on, and the item of
/// a command does it where the focus is.
#[test]
fn u42_the_menu_follows_the_editor() {
    let (person, project) = (Person::new(), Directory::new("a").file("f.ts", "let a;\n"));
    let mut desk = desk(&person, project.root());
    let key = desk.key_of(project.root());
    let item = |desk: &Desk, id: &str| menu::find(&desk.menu(&key), id).expect(id);
    desk.settle(10);
    let (find, wraps, bar) = (
        "editor.find",
        "editor.toggle-soft-wrap",
        "ui.toggle-status-bar",
    );
    assert!(!item(&desk, find).is_enabled);
    assert_eq!(item(&desk, bar).is_on, Some(true));

    desk.open_file("f.ts");
    desk.wait("the editor has its items", |desk| {
        item(desk, find).is_enabled
    });
    assert_eq!(item(&desk, wraps).is_on, Some(false));
    desk.choose_in_the_menu(wraps);
    desk.wait("the text is wrapped", |desk| {
        item(desk, wraps).is_on == Some(true)
    });
    desk.choose_in_the_menu(bar);
    desk.wait("the bar is hidden", |desk| {
        item(desk, bar).is_on == Some(false)
    });

    // The tree has the focus: the commands of the text wait, the ones of the project do not.
    if desk.front().rt.find(&row_key(TREE, "f.ts")).is_none() {
        desk.run("project-tree.toggle");
        desk.wait("the tree", |desk| {
            desk.front().rt.find(&row_key(TREE, "f.ts")).is_some()
        });
    }
    click(&mut desk.front().rt, &row_key(TREE, "f.ts"));
    desk.wait("the tree has the focus", |desk| {
        !item(desk, find).is_enabled
    });
    assert!(item(&desk, "editor.save-all").is_enabled);
    desk.quit();
}

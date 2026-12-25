//! E2, ED-02 (docs/decisions/0176): the items of the menu of a tab that other plugins of the build do: Rename File… of the
//! window Project and Open in Terminal. The rest of the menu is in the tests of the window (`editor::tabs::tests`).

use rune::Runtime;
use webcyclone_ui::{
    State,
    editor::{
        refactor::view::{FIELD_ID, is_asked},
        tabs::{
            menu::Shown,
            overlay::{item_key, submenu_key},
        },
    },
    testing::{
        TestProject, click, element_text, focused, open_file, open_the_submenu_of, press_keys,
        settle, type_text, wait_until,
    },
    tool_windows::row_key,
};

use super::{TREE, double_click, open, support};

/// A window with `src/a/deep.ts` in a tab behind another one.
fn window(project: TestProject) -> (TestProject, Runtime<State>) {
    let project = project
        .file("src/a/deep.ts", "let d;\n")
        .file("notes.txt", "n\n");
    let mut rt = open(&project);
    open_file(&mut rt, "src/a/deep.ts");
    open_file(&mut rt, "notes.txt");
    (project, rt)
}

/// Chooses an item of the menu of the tab of a document.
fn choose(rt: &mut Runtime<State>, path: &str, item: &str) {
    let tab = rt.state.editor.named(path).expect("a tab").id;
    let (x, y) = rt.find(&format!("tab-{tab}")).expect("the tab");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt, 2);
    let open = rt.state.editor.parts.tabs.open.as_ref();
    let Some(Shown::Menu(menu)) = open.map(|open| &open.shown) else {
        panic!("the menu of the tab is open");
    };
    let lines = menu.lines().to_vec();
    open_the_submenu_of(rt, &lines, item, submenu_key);
    click(rt, &item_key(item));
    settle(rt, 1);
}

/// Rename File… asks for the name of the file of that tab, not of the one in front, and the tab stays with the new name.
#[test]
fn e2_rename_file_of_a_tab_renames_its_file() {
    let (project, mut rt) = window(support::project());
    choose(&mut rt, "src/a/deep.ts", "rename");
    wait_until(&mut rt, "the dialog Rename", is_asked);
    // The card springs in.
    settle(&mut rt, 30);
    let field = element_text(&rt, FIELD_ID).expect("the field");
    assert!(field.contains("deep.ts"), "of that tab: {field}");
    press_keys(&mut rt, "cmd-a");
    type_text(&mut rt, "deeper.ts");
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "the tab has the new name", |s| {
        s.editor.named("src/a/deeper.ts").is_some()
    });
    assert!(project.root().join("src/a/deeper.ts").exists());
    assert!(!project.root().join("src/a/deep.ts").exists());
    assert!(project.root().join("notes.txt").exists());
}

/// Open in Terminal opens a shell in the directory of the file of that tab.
#[cfg(feature = "builtin-terminal")]
#[test]
fn e2_open_in_terminal_of_a_tab_is_in_the_directory_of_its_file() {
    use crate::tool_windows::played::{played, terminal_with_played_shells};
    let (_project, mut rt) = window(TestProject::new().with_plugins(
        webcyclone_app::register_builtin_plugins,
        terminal_with_played_shells,
    ));
    choose(&mut rt, "src/a/deep.ts", "terminal");
    wait_until(&mut rt, "the shell runs", |_| {
        !played().running().is_empty()
    });
    let shells = played().running().into_iter();
    let directories: Vec<Option<String>> = shells.map(|(command, _)| command.directory).collect();
    assert_eq!(directories, [Some("src/a".to_owned())]);
    settle(&mut rt, 2);
    let keys = webcyclone_ui::tool_windows::focused_context_keys(&rt.state);
    let keys = keys.expect("the terminal has the focus");
    assert_eq!(keys.values("tool-window").next(), Some("terminal.window"));
}

/// ED-07, UI-42, E23: with the preview tab on, a file that is selected in the window Project is shown at once, one in the
/// place of another, and the focus stays in the tree; a double click opens it to stay. A directory shows nothing. Without
/// the setting a selected file does not open.
#[test]
fn e23_a_file_selected_in_the_project_is_previewed() {
    let settings = "[editor]\ntabs-preview = true\n";
    let project = support::project()
        .settings(settings)
        .file("one.txt", "1\n")
        .file("two.txt", "2\n")
        .file("lib/util.ts", "let u;\n");
    let mut rt = open(&project);
    let shown = |s: &State| s.editor.groups_shown();
    click(&mut rt, &row_key(TREE, "one.txt"));
    wait_until(&mut rt, "the first file", |s| shown(s) == "[one.txt*!]");
    press_keys(&mut rt, "down");
    wait_until(&mut rt, "the next file in its place", |s| {
        shown(s) == "[two.txt*!]"
    });
    settle(&mut rt, 2);
    assert!(
        focused(&mut rt).is_some_and(|key| key.contains(TREE)),
        "the focus is in the tree"
    );
    // The first click was on this row too: within half a second the next one would be the second of a double click.
    settle(&mut rt, 40);
    double_click(&mut rt, &row_key(TREE, "one.txt"));
    wait_until(&mut rt, "the file that stays", |s| {
        let front = s.editor.front();
        shown(s) == "[one.txt*!]" && front.is_some_and(|tab| tab.edit.focused)
    });
    click(&mut rt, &row_key(TREE, "lib"));
    click(&mut rt, &row_key(TREE, "two.txt"));
    wait_until(&mut rt, "a tab beside it", |s| {
        shown(s) == "[one.txt two.txt*!]"
    });
    settle(&mut rt, 2);
    assert!(focused(&mut rt).is_some_and(|key| key.contains(TREE)));

    let project = support::project().file("one.txt", "1\n");
    let mut rt = open(&project);
    click(&mut rt, &row_key(TREE, "one.txt"));
    wait_until(&mut rt, "the row is selected", |s| {
        s.tool_windows.selected_element(TREE).as_deref() == Some("one.txt")
    });
    settle(&mut rt, 30);
    assert_eq!(shown(&rt.state), "");
}

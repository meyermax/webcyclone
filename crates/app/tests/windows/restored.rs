//! REL-3 (docs/decisions/0140, 0150, 0164): what the tool windows of the built-in plugins show comes back in the next run
//! of the program: the tree of the window Project as it was left, the tab of its content that the window Git showed. The
//! places of the windows and the documents are tested beside the set (`crates/ui/src/projects/tests/restoring.rs`).

use webcyclone_ui::{
    editor,
    projects::desk::{Desk, Directory, Making, Person, cards},
    testing::element_text,
    tool_windows::content_tab_key,
};

const TREE: &str = "project-tree.project";
const GIT: &str = "git.log";

fn start(person: &Person, named: Option<&Directory>) -> Desk {
    let making = Making {
        plugins: webcyclone_app::register_builtin_plugins,
        with_views: webcyclone_app::register_builtin_views,
        ..Making::default()
    };
    Desk::start_as(person, named.map(Directory::root), making)
}

fn project() -> Directory {
    Directory::new("sample")
        .file("src/a/b/deep.ts", "let d;\n")
        .file("src/c.ts", "let c;\n")
        .file("lib/x.ts", "let x;\n")
}

/// The rows of the tree, and the element that is selected.
fn tree(desk: &mut Desk) -> (Vec<String>, Option<String>) {
    let windows = &desk.front().rt.state.tool_windows;
    (windows.rows(TREE), windows.selected_element(TREE))
}

/// The first run: `src/a/b/deep.ts` selected in the tree with the folders above it expanded, its tab closed.
fn first_run(person: &Person, project: &Directory) -> (Vec<String>, Option<String>) {
    let mut desk = start(person, Some(project));
    desk.wait("the tree", |desk| tree(desk).0.len() > 1);
    desk.open_file("src/a/b/deep.ts");
    desk.run("project-tree.select-opened-file");
    desk.wait("the file is selected", |desk| {
        let selected = tree(desk).1;
        selected.is_some_and(|element| element.ends_with("deep.ts"))
    });
    desk.front().rt.update(|s, _| {
        let tab = s.editor.front().expect("the tab").id;
        editor::close(&mut s.editor, tab);
    });
    desk.settle(3);
    let left = tree(&mut desk);
    desk.quit();
    left
}

/// REL-3, UI-13: after a restart the tree is as it was left: the same folders expanded, the same node selected.
#[test]
fn rs3_ui13_rel3_after_a_restart_the_tree_is_as_it_was_left() {
    let (person, project) = (Person::new(), project());
    let left = first_run(&person, &project);
    assert_eq!(left.0.len(), 7, "the root and what is expanded: {left:?}");
    let mut desk = start(&person, None);
    desk.wait("the tree as it was", |desk| tree(desk) == left);
    desk.settle(20);
    assert_eq!(tree(&mut desk), left);
    assert_eq!(cards(&desk.front().rt), []);
}

/// REL-3, UI-13: a folder that was expanded and is not there any more, and a selected file that went with it, are not
/// there in the next run; the rest of the tree is as it was, and nothing is said.
#[test]
fn rs3_ui13_rel3_what_went_away_meanwhile_is_left_out_without_a_word() {
    let (person, project) = (Person::new(), project());
    let left = first_run(&person, &project);
    std::fs::remove_dir_all(project.root().join("src/a")).unwrap();
    let rows: Vec<String> = left.0.into_iter().collect();
    let gone = ["a", "b", "deep.ts"];
    let expected: Vec<String> = rows
        .into_iter()
        .filter(|row| !gone.contains(&row.trim()))
        .collect();
    assert_eq!(expected.len(), 4, "{expected:?}");
    let mut desk = start(&person, None);
    desk.wait("the tree without them", |desk| tree(desk).0 == expected);
    desk.settle(20);
    assert_eq!(tree(&mut desk).0, expected);
    assert_eq!(cards(&desk.front().rt), []);
}

/// Whether the window Git shows its console; `None` while it is not shown at all.
fn shows_console(desk: &mut Desk) -> Option<bool> {
    let rt = &desk.front().rt;
    let key = content_tab_key(GIT, "console");
    let tab = element_text(rt, &key)?;
    Some(tab.contains("\"selected\""))
}

/// REL-3, UI-25: the window Git showed its console when the program quit: after a restart it shows it again. A window that
/// was hidden has its view made only when it is shown: then it shows the tab it showed.
#[test]
fn rs3_ui25_rel3_after_a_restart_the_window_shows_the_tab_it_showed() {
    for hides in [false, true] {
        let (person, project) = (Person::new(), project());
        let mut desk = start(&person, Some(&project));
        desk.run("git.show-console");
        desk.wait("the console", |desk| shows_console(desk) == Some(true));
        if hides {
            desk.run("git.toggle-log");
            desk.wait("it is hidden", |desk| shows_console(desk).is_none());
        }
        desk.quit();
        let mut desk = start(&person, None);
        if hides {
            desk.settle(20);
            assert_eq!(shows_console(&mut desk), None, "it stays hidden");
            desk.run("git.toggle-log");
        }
        desk.wait("the console again", |desk| {
            shows_console(desk) == Some(true)
        });
        assert_eq!(cards(&desk.front().rt), []);
    }
}

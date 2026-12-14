//! REL-3 with UI-13 (docs/decisions/0140): the tree of the window Project comes back as it was left — the folders
//! expanded, the node selected —; a folder that is not there any more is not, and nothing is said about it.

use gpui_kit::{AnyWindowHandle, Role, TestAppContext, test::TestWindowExt as _};
use webcyclone_ui::tool_window_element_id;

use crate::support::{Project, Run, User};

const TREE: &str = "project-tree.project";

fn project() -> Project {
    Project::new(&[
        ("src/a/b/deep.ts", "let d;\n"),
        ("src/c.ts", "let c;\n"),
        ("lib/x.ts", "let x;\n"),
    ])
}

/// The labels of the rows of the tree in sight, the selected one with `*`.
fn rows(run: &Run, window: AnyWindowHandle) -> Vec<String> {
    run.update(window, |window, _| {
        let rows = window
            .within(tool_window_element_id(TREE))
            .find_all_by_role(Role::TreeItem);
        let rows = rows.iter().map(|row| {
            let label = row.label().unwrap_or_default();
            match row.selected() == Some(true) {
                true => format!("{label}*"),
                false => label.to_owned(),
            }
        });
        rows.collect()
    })
}

/// The first run: `src/a/b/deep.ts` selected in the tree with the folders above it expanded, its tab closed.
fn first_run(user: &User, a: &Project, cx: &TestAppContext) -> Vec<String> {
    let first = user.launch(Some(&a.root), cx);
    let in_a = first.app(&a.root);
    first.open(&in_a, "src/a/b/deep.ts", 0, 0);
    first.execute(&in_a, "project-tree.select-opened-file", Vec::new());
    first.execute(&in_a, "editor.close-tab", Vec::new());
    let rows = rows(&first, first.window_of(&a.root));
    assert!(rows.contains(&"deep.ts*".to_owned()), "{rows:?}");
    first.quit(&in_a);
    rows
}

/// REL-3, UI-13: after a restart the tree is as it was left: the same folders expanded, the same node selected.
#[gpui_kit::test]
fn ui13_rel3_after_a_restart_the_tree_is_as_it_was_left(cx: &mut TestAppContext) {
    let user = User::new();
    let a = project();
    let before = first_run(&user, &a, cx);
    let name = a.root.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(
        before,
        [&name, "lib", "src", "a", "b", "deep.ts*", "c.ts"].map(str::to_owned)
    );

    let second = user.launch(None, cx);
    let window = second.window_of(&a.root);
    assert_eq!(rows(&second, window), before);
    assert_eq!(second.messages(window), [""; 0]);
}

/// REL-3, UI-13: a folder that was expanded and is not there any more, and a selected file that went with it, are
/// not there in the next run; the rest of the tree is as it was, and nothing is said.
#[gpui_kit::test]
fn ui13_rel3_what_went_away_meanwhile_is_left_out_without_a_word(cx: &mut TestAppContext) {
    let user = User::new();
    let a = project();
    first_run(&user, &a, cx);
    std::fs::remove_dir_all(a.root.join("src/a")).unwrap();

    let second = user.launch(None, cx);
    let window = second.window_of(&a.root);
    let name = a.root.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(
        rows(&second, window),
        [&name, "lib", "src", "c.ts"].map(str::to_owned)
    );
    assert_eq!(second.messages(window), [""; 0]);
}

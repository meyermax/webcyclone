//! The tab of the files of the project at a commit (G43, docs/decisions/0197), on the source of the tests.

use super::*;
use crate::{
    history::show::{CLOSE, REPOSITORY_TAB},
    views::{REPOSITORY, repository_key},
};

/// The window with the files at the commit 3.
fn with_the_files() -> Opened {
    let mut window = open_with(5, (1200., 700.), false);
    let folder = |entries: &[(&str, bool)]| -> Vec<(String, bool)> {
        let entries = entries.iter();
        entries
            .map(|(name, is_folder)| ((*name).into(), *is_folder))
            .collect()
    };
    *window.source.folders.lock().unwrap() = HashMap::from([
        (String::new(), folder(&[("src", true), ("a.ts", false)])),
        ("src".into(), folder(&[("in", true), ("b.ts", false)])),
    ]);
    window.source.state.ask_repository(id(3));
    window.settle();
    window
}

/// G43, GT-88: a command shows the files at a commit in a tab with its number. A folder is read when it is opened first;
/// the arrows go in the tree as in the others. A file opens as it was with Enter and with two clicks.
#[test]
fn g43_gt88_the_tree_of_the_files_at_a_commit() {
    let mut window = with_the_files();
    let tabs = window.rt.state.view.content_tabs().unwrap();
    let label = format!("Files at {}", id(3).to_hex_with_len(8));
    assert_eq!(
        (tabs.tabs[1].label.as_str(), tabs.selected),
        (&*label, REPOSITORY_TAB.into())
    );
    let source = window.source.clone();
    let read = || std::mem::take(&mut *source.read_folders.lock().unwrap());
    let ran = || std::mem::take(&mut *source.ran_on_files.lock().unwrap());
    assert_eq!(read(), ["3:"]);
    assert_eq!(window.tree(REPOSITORY), ["> src", "a.ts"]);
    focus(&mut window.rt, REPOSITORY);
    window.press(&[Key::Right]);
    assert_eq!(
        window.tree(REPOSITORY),
        ["v src", "  > in", "  b.ts", "a.ts"]
    );
    assert_eq!(read(), ["3:src"]);
    window.press(&[Key::Right, Key::Down, Key::Enter]);
    assert_eq!(ran(), ["git.log-file-open-revision 3..3 src/b.ts"]);
    window.press(&[Key::Left]);
    assert!(is_selected(&window.rt, &repository_key(0)), "to its folder");
    window.press(&[Key::Left, Key::Enter]);
    assert_eq!(window.tree(REPOSITORY).len(), 4, "closed and open again");
    assert!(read().is_empty(), "read once");
    double_click(&mut window.rt, &repository_key(3));
    window.settle();
    assert_eq!(ran(), ["git.log-file-open-revision 3..3 a.ts"]);
}

/// G43, GT-88: a file has the commands of a file of a commit, from its menu too; a folder has none. The tab closes.
#[test]
fn g43_gt88_the_menu_of_a_file_at_a_commit() {
    let mut window = with_the_files();
    let source = window.source.clone();
    let menu = |window: &mut Opened, row: usize| {
        right_click(&mut window.rt, &repository_key(row));
        window.settle();
        let items = window.host.take_menu().into_iter();
        items.map(|(command, _)| command).collect::<Vec<_>>()
    };
    let expected = [
        file::OPEN_REVISION,
        file::COMPARE_WITH_LOCAL,
        JUMP_TO_SOURCE,
        file::GET,
        file::HISTORY,
        COPY_PATH,
    ];
    assert_eq!(menu(&mut window, 1), expected);
    assert!(window.rt.active_key_context().has_tag(FILE_SELECTED));
    run(&mut window.rt, file::GET);
    run(&mut window.rt, SHOW_DIFF);
    let ran = std::mem::take(&mut *source.ran_on_files.lock().unwrap());
    let expected = [
        "git.log-file-get 3..3 a.ts",
        "git.log-file-compare-local 3..3 a.ts",
    ];
    assert_eq!(ran, expected);
    run(&mut window.rt, JUMP_TO_SOURCE);
    assert_eq!(*source.jumped.lock().unwrap(), ["a.ts"]);
    let copied = run_and_take(&mut window, COPY_PATH);
    assert_eq!(copied.as_deref(), Some("/work/a.ts"));
    assert!(menu(&mut window, 0).is_empty());
    assert!(!window.rt.active_key_context().has_tag(FILE_SELECTED));

    focus(&mut window.rt, LIST);
    window.host.take_ran();
    window.click(CLOSE);
    assert_eq!(
        window.host.take_ran(),
        [CLOSE],
        "once its tab has the focus"
    );
    run(&mut window.rt, CLOSE);
    window.settle();
    assert_eq!(window.rt.state.view.content_tabs().unwrap().tabs.len(), 2);
    assert_eq!(window.chosen(), (Some(0), Vec::new()));
}

/// G43: a commit that cannot be read says why.
#[test]
fn g43_the_files_that_cannot_be_read() {
    let mut window = open_with(5, (1200., 700.), false);
    window.source.state.ask_repository(id(3));
    window.settle();
    let words = words_of(&window.rt, &element(&window.rt, REPOSITORY));
    assert_eq!(words, ["The commit could not be read: no such folder"]);
}

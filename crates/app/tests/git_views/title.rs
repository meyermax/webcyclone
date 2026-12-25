//! The branch in the title bar and at the root of the project (G36, docs/decisions/0195).

use rune::{Key, Mods, Runtime};
use webcyclone_core::api::commands::Argument;
use webcyclone_ui::{
    State,
    palettes::Kind,
    shell::{status_bar::item_key, title_branch},
    testing::{TestProject, click, rect},
    tool_windows::{KIND_ID, row_key},
};

use crate::git_views::kit::{
    FILE, HEAD, execute, git, has, press, repository, trusted, wait_for, window, words, write,
};

const TREE: &str = "project-tree.project";

/// A trusted project on `main`, with the branch `other` that has another text of [`FILE`].
fn started() -> (TestProject, Runtime<State>) {
    let project = repository();
    let root = project.root();
    git(root, &["switch", "-q", "-c", "other"]);
    write(&project, FILE, "let other;\n");
    git(root, &["commit", "-q", "-a", "-m", "other"]);
    git(root, &["switch", "-q", "main"]);
    trusted(&project);
    let mut rt = window(&project);
    wait_for(&mut rt, "the branch", |rt| has(rt, title_branch::KEY));
    (project, rt)
}

/// Where the list of the branches is, once it is open and stands still.
fn list(rt: &mut Runtime<State>) -> [f32; 4] {
    wait_for(rt, "the list of the branches", |rt| {
        has(rt, Kind::PickList.id())
    });
    webcyclone_ui::testing::settle(rt, 40);
    rect(rt, Kind::PickList.id())
}

fn ends(rt: &mut Runtime<State>) {
    press(rt, Key::Escape, Mods::default());
    wait_for(rt, "no list", |rt| rt.state.palettes.open.is_none());
}

/// UI-14, GT-01: the branch is beside the project in the title bar, and its list opens under it, also with the keys; after
/// a press of the item of the status bar it opens over that one.
#[test]
fn g36_ui14_the_branch_of_the_title_opens_its_list() {
    let (project, mut rt) = started();
    assert_eq!(words(&rt, title_branch::KEY).as_deref(), Some("main"));
    let title = rect(&rt, title_branch::KEY);
    let button = rect(&rt, webcyclone_ui::switcher::BUTTON_ID);
    assert!(title[0] >= button[0] + button[2], "{title:?} {button:?}");
    let below = title[1] + title[3];

    let is_under = |[x, y, ..]: [f32; 4]| (y - below - 6.).abs() < 1. && (x - title[0]).abs() < 1.;
    click(&mut rt, title_branch::KEY);
    let at = list(&mut rt);
    assert!(is_under(at), "{at:?} {title:?}");
    ends(&mut rt);
    execute(&mut rt, "git.branches", Vec::new());
    let at = list(&mut rt);
    assert!(is_under(at), "with the keys: {at:?} {title:?}");
    ends(&mut rt);

    let item = item_key(title_branch::ITEM);
    click(&mut rt, &item);
    let [_, y, _, height] = list(&mut rt);
    let over = rect(&rt, &item)[1];
    assert!((y + height - (over - 6.)).abs() < 1., "{y} {height} {over}");
    ends(&mut rt);
    click(&mut rt, title_branch::KEY);
    let at = list(&mut rt);
    assert!(is_under(at), "{at:?} {title:?}");
    ends(&mut rt);

    // It follows the repository, and says what waits.
    let root = project.root();
    git(root, &["switch", "-q", "other"]);
    wait_for(&mut rt, "the other branch", |rt| {
        words(rt, title_branch::KEY).as_deref() == Some("other")
    });
    git(root, &["switch", "-q", "main"]);
    write(&project, FILE, &HEAD.replace("let a;", "let mine;"));
    git(root, &["commit", "-q", "-a", "-m", "mine"]);
    let other = Argument::new("branch", "refs/heads/other");
    execute(&mut rt, "git.merge", vec![other]);
    wait_for(&mut rt, "the merge that waits", |rt| {
        words(rt, title_branch::KEY).as_deref() == Some("Merging main")
    });
}

/// GT-25: the root of the project says its branch after its name; a directory in it does not.
#[test]
fn g36_gt25_the_root_of_the_project_has_the_branch() {
    let (_project, mut rt) = started();
    let kind = |id: &str| format!("{}/{KIND_ID}", row_key(TREE, id));
    wait_for(&mut rt, "the branch of the root", |rt| {
        words(rt, &kind("")).as_deref() == Some("main")
    });
    assert!(has(&rt, &row_key(TREE, "src")));
    assert_eq!(words(&rt, &kind("src")), None);
}

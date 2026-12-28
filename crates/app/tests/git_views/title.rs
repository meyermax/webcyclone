//! The branch in the title bar and at the root of the project (G36, docs/decisions/0195).

use rune::{Key, Mods, Runtime};
use webcyclone_core::api::commands::Argument;
use webcyclone_ui::{
    State,
    palettes::Kind,
    shell::{status_bar::item_key, title_branch},
    testing::{TestProject, click, rect, settle, words_under_pointer},
    tool_windows::{DETAIL_ID, KIND_ID, row_key},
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
    settle(rt, 40);
    rect(rt, Kind::PickList.id())
}

fn ends(rt: &mut Runtime<State>) {
    press(rt, Key::Escape, Mods::NONE);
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

/// RS-12: the words about the branch are not over the list that a press on it opened.
#[test]
fn rs12_the_words_about_the_branch_are_not_over_its_list() {
    let (_project, mut rt) = started();
    // The pointer comes from elsewhere: after a press the words wait for that.
    let told = |rt: &mut Runtime<State>| {
        rt.pointer_move(700., 500.);
        settle(rt, 2);
        words_under_pointer(rt, title_branch::KEY);
        rt.help_tooltip().map(|(words, _)| words.to_owned())
    };
    let words = told(&mut rt).unwrap_or_default();
    assert!(words.starts_with("Git branch main"), "{words}");
    click(&mut rt, title_branch::KEY);
    list(&mut rt);
    assert_eq!(told(&mut rt), None);
    assert!(rt.state.palettes.open.is_some(), "it is open yet");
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

/// GT-25: in a narrow window Project the path of the root gives way, its branch is whole; a branch longer than the
/// window gives way before the name of the project does.
#[test]
fn g36_gt25_the_path_of_the_root_gives_way_to_its_branch() {
    let (project, mut rt) = started();
    let part = |id: &str| format!("{}/{id}", row_key(TREE, ""));
    let (label, kind, detail) = (part("label"), part(KIND_ID), part(DETAIL_ID));
    wait_for(&mut rt, "the branch of the root", |rt| {
        words(rt, &kind).as_deref() == Some("main")
    });
    let width = |rt: &Runtime<State>, key: &str| rect(rt, key)[2];
    let step = |rt: &mut Runtime<State>, command: &str| {
        execute(rt, command, Vec::new());
        webcyclone_ui::testing::settle(rt, 2);
    };
    // As wide as it goes: there is room for all three.
    click(&mut rt, &row_key(TREE, ""));
    for _ in 0..40 {
        step(&mut rt, "ui.stretch-tool-window");
    }
    let wide = [&label, &kind, &detail].map(|key| width(&rt, key));
    for _ in 0..40 {
        if width(&rt, &detail) > 60. {
            step(&mut rt, "ui.shrink-tool-window");
        }
    }
    let narrow = [&label, &kind, &detail].map(|key| width(&rt, key));
    assert!((1. ..60.).contains(&narrow[2]), "{narrow:?} {wide:?}");
    for at in [0, 1] {
        assert!((narrow[at] - wide[at]).abs() < 0.1, "{narrow:?} {wide:?}");
    }

    let long = "feature/a-name-that-is-much-longer-than-the-window-project-is-wide";
    git(project.root(), &["switch", "-q", "-c", long]);
    wait_for(&mut rt, "the long branch", |rt| {
        words(rt, &kind).as_deref() == Some(long)
    });
    webcyclone_ui::testing::settle(&mut rt, 4);
    assert!(
        (width(&rt, &label) - wide[0]).abs() < 0.1,
        "the name is whole"
    );
    assert!(
        width(&rt, &kind) > 20.,
        "and the start of the branch is there"
    );
    assert!(width(&rt, &detail) < 1., "after the whole path");
}

//! New Tag… in the window (G46, docs/decisions/0195): the three fields one after another, by the keys.

use rune::{Key, Mods, Runtime};
use webcyclone_ui::State;

use crate::git_views::kit::{
    execute, git, press, repository, trusted, type_text, wait_for, window, write,
};

/// Waits until the open dialog has this title.
fn field(rt: &mut Runtime<State>, title: &str) {
    wait_for(rt, title, |rt| {
        let project = rt.state.project.as_ref();
        let open = rt.state.palettes.open.as_ref();
        open.is_some_and(|open| open.title(project) == title)
    });
}

/// GT-119: the name, the commit that stands there already, the message; each field knows what was typed before it.
#[test]
fn g46_gt119_a_tag_is_made_with_the_keys() {
    let project = repository();
    let root = project.root();
    let first = git(root, &["rev-parse", "HEAD"]);
    write(&project, "b.txt", "b\n");
    git(root, &["add", "b.txt"]);
    git(root, &["commit", "-q", "-m", "second"]);
    trusted(&project);
    let mut rt = window(&project);
    let enter = |rt: &mut Runtime<State>| press(rt, Key::Enter, Mods::default());
    execute(&mut rt, "git.new-tag", Vec::new());
    field(&mut rt, "Name of the new tag");
    type_text(&mut rt, "v1");
    enter(&mut rt);
    field(&mut rt, "Commit of the new tag");
    type_text(&mut rt, "main~1");
    enter(&mut rt);
    field(&mut rt, "Message of the new tag");
    type_text(&mut rt, "The first");
    enter(&mut rt);
    wait_for(&mut rt, "the tag", |_| !git(root, &["tag"]).is_empty());
    let made = git(root, &["tag", "-l", "--format=%(contents:subject)", "v1"]);
    assert_eq!(made.trim(), "The first");
    let at = git(root, &["rev-parse", "v1^{commit}"]);
    assert_eq!(at.trim(), first.trim());
}

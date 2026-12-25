//! U48, UI-169 on Rune (docs/decisions/0193): a text that is in no file against a file, `git.compare-text`, with the
//! documents of the core and the editor. No repository is needed.

use rune::Runtime;
use webcyclone_core::api::commands::Argument;
use webcyclone_ui::{
    State,
    testing::{TestProject, click, open_file},
};

use crate::git_views::{
    diff::wait_for_differences,
    kit::{document, execute, has, is_on_the_disk, type_text, wait_for, window, words, write},
    support,
};

const PATH: &str = "a.ts";

/// The title of the view in front.
fn title(rt: &Runtime<State>) -> Option<String> {
    let view = rt.state.editor.front_view();
    view.map(|tab| tab.title())
}

/// A project with [`PATH`], open, that the person changed and another program after them.
fn in_conflict(mine: &str, theirs: &str) -> (TestProject, Runtime<State>) {
    let project = support::project()
        .file(PATH, "one\ntwo\nthree\n")
        .settings("[editor]\nautosave = false\n");
    let mut rt = window(&project);
    open_file(&mut rt, PATH);
    type_text(&mut rt, mine);
    write(&project, PATH, theirs);
    wait_for(&mut rt, "the conflict", |rt| has(rt, "editor-difference"));
    (project, rt)
}

/// U48, UI-169: the bar of a conflict has Show Difference: the text of the disk at the left, the one of the editor with
/// its changes at the right. A difference can be taken from the disk; the question stays until the person answers it.
#[test]
fn u48_ui169_a_conflict_shows_how_the_disk_differs() {
    let (project, mut rt) = in_conflict("my ", "one\ntwo\n3\n");
    click(&mut rt, "editor-difference");
    wait_for_differences(&mut rt, 2);
    assert_eq!(title(&rt).as_deref(), Some("On Disk vs a.ts"));
    let header = |rt: &Runtime<State>, key: &str| words(rt, key).unwrap_or_default();
    assert_eq!(header(&rt, "diff-header-old"), "On Disk, read-only");
    assert_eq!(header(&rt, "diff-header-new"), "a.ts, a.ts");
    execute(&mut rt, "git.next-difference", Vec::new());
    execute(&mut rt, "git.revert-difference", Vec::new());
    wait_for_differences(&mut rt, 1);
    let merged = document(&rt, PATH).expect("open");
    assert!(
        ["one\ntwo\nthree\n", "my one\ntwo\n3\n"].contains(&merged.as_str()),
        "one of the two is of the disk: {merged}"
    );
    assert!(is_on_the_disk(&project, PATH, "one\ntwo\n3\n"), "not saved");

    open_file(&mut rt, PATH);
    click(&mut rt, "editor-keep");
    execute(&mut rt, "editor.save", Vec::new());
    wait_for(&mut rt, "the merged text is saved", |_| {
        is_on_the_disk(&project, PATH, &merged)
    });
}

/// U48: the same tab shows what the disk has when it is asked for again, and the command works without a conflict, too:
/// against the text that was saved last.
#[test]
fn u48_the_difference_from_the_disk_is_the_one_of_now() {
    let (project, mut rt) = in_conflict("my ", "one\ntwo\n3\n");
    click(&mut rt, "editor-difference");
    wait_for_differences(&mut rt, 2);
    open_file(&mut rt, PATH);
    write(&project, PATH, "one\ntwo\nthree\n");
    wait_for(&mut rt, "the disk is as it was", |rt| {
        !has(rt, "editor-difference")
    });
    execute(&mut rt, "editor.show-disk-difference", Vec::new());
    wait_for_differences(&mut rt, 1);
    assert_eq!(rt.state.editor.views.len(), 1);
}

/// U48: two texts that are in no file: each has its name, neither can be changed.
#[test]
fn u48_two_texts_are_compared() {
    let project = support::project().file(PATH, "one\n");
    let mut rt = window(&project);
    let arguments = [
        ("text", "a\nb\n"),
        ("title", "Before"),
        ("new-text", "a\nc\n"),
        ("new-title", "After"),
    ];
    let arguments = arguments.map(|(name, value)| Argument::new(name, value));
    execute(&mut rt, "git.compare-text", arguments.into());
    wait_for_differences(&mut rt, 1);
    assert_eq!(title(&rt).as_deref(), Some("Before vs After"));
    let headers = |rt: &Runtime<State>| {
        let headers = ["diff-header-old", "diff-header-new"].map(|key| words(rt, key));
        headers.map(Option::unwrap_or_default)
    };
    assert_eq!(headers(&rt), ["Before, read-only", "After, read-only"]);
    // The texts go with their names (U19).
    click(&mut rt, "git.diff-swap-sides");
    wait_for(&mut rt, "the other way round", |rt| {
        title(rt).as_deref() == Some("After vs Before")
    });
    wait_for_differences(&mut rt, 1);
    assert_eq!(headers(&rt), ["After, read-only", "Before, read-only"]);
}

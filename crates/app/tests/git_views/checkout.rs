//! GIT-4, ED-5 on Rune: the open documents and a checkout (docs/decisions/0057, 0061). Before an operation that changes
//! the files of the working tree the plugin saves every open document with changes: git then refuses what it would
//! overwrite, and nothing typed is lost; a document that cannot be saved stops the operation before git runs. A document
//! without edits shows the text of the new branch (`crates/app/tests/application/branches.rs` of `main`).

use rune::Runtime;
use webcyclone_builtin_git::{
    smart::{CAME_BACK, CHECKOUT_REFUSED, SMART},
    views::conflicts,
};
use webcyclone_core::{api::commands::Argument, writes};
use webcyclone_ui::{
    State,
    testing::{TestProject, open_file, type_text},
};

use crate::git_views::kit::{
    FILE, HEAD, OTHER_FILE, document, execute, git, has, on_the_disk, repository, trusted,
    wait_for, window, write,
};

/// The branch in the status bar, and the command that checks a branch out (`crates/builtin/git/src/actions.rs`).
const BRANCH_ITEM: &str = "git.branch";
const CHECKOUT: &str = "git.checkout";
/// `errno` of "No space left on device": the write is not tried again, as after a refusal of the process
/// (docs/decisions/0114), so the answer comes at once.
const ENOSPC: i32 = 28;
/// The same in both branches.
const NOTES: &str = "notes.md";

/// A trusted project whose branch `other` has other texts of [`FILE`] and [`OTHER_FILE`] than `main`, which is checked
/// out; [`NOTES`] is the same in both. Nothing is saved by itself.
fn two_branches() -> (TestProject, Runtime<State>) {
    two_branches_with("let other;\n")
}

/// The same with this text of [`FILE`] in `other`.
fn two_branches_with(text: &str) -> (TestProject, Runtime<State>) {
    let project = repository().settings("[editor]\nautosave = false\n");
    let root = project.root();
    write(&project, NOTES, "notes\n");
    git(root, &["add", "."]);
    git(root, &["commit", "-q", "-m", "notes"]);
    git(root, &["switch", "-q", "-c", "other"]);
    write(&project, FILE, text);
    write(&project, OTHER_FILE, "let changed;\n");
    git(root, &["commit", "-q", "-a", "-m", "other"]);
    git(root, &["switch", "-q", "main"]);
    trusted(&project);
    let mut rt = window(&project);
    wait_for(&mut rt, "the branch is shown", |rt| branch(rt) == "main");
    (project, rt)
}

/// The branch in the status bar.
fn branch(rt: &Runtime<State>) -> String {
    let project = rt.state.project.as_ref().expect("a project");
    let items = project.services.status_items.items("en").into_iter();
    let mut branch = items.filter(|item| item.id == BRANCH_ITEM);
    branch.next().map(|item| item.text).unwrap_or_default()
}

fn told(rt: &Runtime<State>, id: &str) -> Option<String> {
    let project = rt.state.project.as_ref().expect("a project");
    let shown = project.services.notifications.shown("en").into_iter();
    let mut found = shown.filter(|shown| shown.id == id);
    found.next().map(|shown| shown.text)
}

/// Whether the document has changes that are not saved, and whether the disk has others.
fn state(rt: &Runtime<State>, path: &str) -> (bool, bool) {
    let tab = rt.state.editor.named(path).expect("the tab");
    (tab.is_modified(), tab.conflict.is_some())
}

fn check_out_other(rt: &mut Runtime<State>) {
    let branch = Argument::new("branch", "refs/heads/other");
    execute(rt, CHECKOUT, vec![branch]);
}

/// The edit of a file that the other branch changes is saved first; then git refuses to overwrite it, and the person is
/// told so. Nothing typed is lost, and the branch stays.
#[test]
fn rs5_git4_a_checkout_saves_the_open_documents_and_git_keeps_what_it_would_overwrite() {
    let (project, mut rt) = two_branches();
    open_file(&mut rt, OTHER_FILE);
    open_file(&mut rt, FILE);
    type_text(&mut rt, "// mine\n");
    assert_eq!(state(&rt, FILE), (true, false), "an edit that is not saved");
    check_out_other(&mut rt);
    let refused = CHECKOUT_REFUSED;
    wait_for(&mut rt, "git refuses", |rt| told(rt, refused).is_some());
    let words = told(&rt, refused).unwrap_or_default();
    assert!(words.contains(FILE), "{words}");
    let mine = format!("// mine\n{HEAD}");
    assert_eq!(
        document(&rt, FILE).as_ref(),
        Some(&mine),
        "the edit is kept"
    );
    assert_eq!(
        state(&rt, FILE),
        (false, false),
        "saved, and the disk has it"
    );
    assert_eq!(on_the_disk(&project, FILE), mine);
    assert_eq!(branch(&rt), "main");
    assert_eq!(told(&rt, "git.failed.not-saved"), None);
}

/// G2: Smart Checkout of the notification takes the edit to the other branch, and the open document shows both.
#[test]
fn g2_the_document_shows_the_edit_on_the_other_branch() {
    let other = HEAD.replace("let g;", "let other;");
    let (project, mut rt) = two_branches_with(&other);
    open_file(&mut rt, FILE);
    type_text(&mut rt, "// mine\n");
    check_out_other(&mut rt);
    wait_for(&mut rt, "git refuses", |rt| {
        told(rt, CHECKOUT_REFUSED).is_some()
    });
    execute(&mut rt, SMART, Vec::new());
    let both = format!("// mine\n{other}");
    wait_for(&mut rt, "the document has both", |rt| {
        branch(rt) == "other" && document(rt, FILE).as_ref() == Some(&both)
    });
    wait_for(&mut rt, "nothing is left to save", |rt| {
        state(rt, FILE) == (false, false)
    });
    assert_eq!(on_the_disk(&project, FILE), both);
}

/// G2: an edit that conflicts with the other branch opens the window of the conflicts when it comes back.
#[test]
fn g2_an_edit_that_conflicts_opens_the_conflicts() {
    let (_project, mut rt) = two_branches();
    open_file(&mut rt, FILE);
    type_text(&mut rt, "// mine\n");
    check_out_other(&mut rt);
    wait_for(&mut rt, "git refuses", |rt| {
        told(rt, CHECKOUT_REFUSED).is_some()
    });
    execute(&mut rt, SMART, Vec::new());
    wait_for(&mut rt, "the conflicts are told", |rt| {
        told(rt, CAME_BACK).is_some_and(|words| words.contains(FILE))
    });
    wait_for(&mut rt, "the window of the conflicts", |rt| {
        has(rt, conflicts::ROOT)
    });
    assert_eq!(branch(&rt), "other");
}

/// The edit of a file that both branches have alike is saved first and goes to the other branch with the working tree;
/// a document without edits shows the text of the new branch.
#[test]
fn rs5_git4_a_checkout_carries_a_saved_edit_of_a_file_both_branches_have_alike() {
    let (project, mut rt) = two_branches();
    open_file(&mut rt, OTHER_FILE);
    open_file(&mut rt, NOTES);
    type_text(&mut rt, "mine ");
    assert_eq!(state(&rt, NOTES), (true, false));
    check_out_other(&mut rt);
    wait_for(&mut rt, "the branch is checked out", |rt| {
        branch(rt) == "other"
    });
    assert_eq!(on_the_disk(&project, NOTES), "mine notes\n");
    wait_for(&mut rt, "the editor read the disk", |rt| {
        document(rt, OTHER_FILE).as_deref() == Some("let changed;\n")
    });
    assert_eq!(state(&rt, OTHER_FILE), (false, false));
    assert_eq!(document(&rt, NOTES).as_deref(), Some("mine notes\n"));
    assert_eq!(state(&rt, NOTES), (false, false), "saved");
}

/// A document that the system does not let be written stops the checkout before git runs: the person is told which, the
/// branch stays, and the document keeps its edit unsaved.
#[test]
fn rs5_git4_a_document_that_is_not_saved_stops_the_checkout() {
    let (project, mut rt) = two_branches();
    open_file(&mut rt, FILE);
    type_text(&mut rt, "// mine\n");
    let refusal = writes::refuse(project.root(), ENOSPC);
    check_out_other(&mut rt);
    let refused = "git.failed.not-saved";
    wait_for(&mut rt, "the person is told", |rt| {
        told(rt, refused).is_some()
    });
    let words = told(&rt, refused).unwrap_or_default();
    assert!(
        words.contains(FILE) && words.starts_with("Git did not start"),
        "{words}"
    );
    assert_eq!(branch(&rt), "main");
    assert_eq!(document(&rt, FILE), Some(format!("// mine\n{HEAD}")));
    assert!(state(&rt, FILE).0, "not saved");
    assert_eq!(on_the_disk(&project, FILE), HEAD);
    drop(refusal);
}

//! Two projects of one process, each a repository in a window of its own (GIT-1, GIT-2, GIT-3, UI-8, SEC-2; stage S,
//! docs/decisions/0163, 0164, 0171): the marks, the differences and the changes of a window are of its repository, and
//! the window Commit asks for the trust with the question of the program.

use rune::Runtime;
use webcyclone_app::{register_builtin_plugins, register_builtin_views};
use webcyclone_builtin_git::views::commit::{COMMIT_BUTTON, MESSAGE, SAID, change_key};
use webcyclone_core::api::commands::Argument;
use webcyclone_ui::{
    State,
    projects::{
        TRUST_ID, TRUST_QUESTION_ID,
        desk::{Desk, Directory, Making, Person},
    },
    testing::{click, type_text},
};

use crate::kit::{FILE, HEAD, execute, git, words};

/// A repository whose HEAD has [`FILE`], and the file on the disk with `change` made in it.
fn repository(name: &str, change: (&str, &str)) -> Directory {
    let project = Directory::new(name).file(FILE, HEAD);
    for arguments in [
        &["init", "-q"][..],
        &["add", "."],
        &["commit", "-q", "-m", "first"],
    ] {
        git(project.root(), arguments);
    }
    project.file(FILE, &HEAD.replace(change.0, change.1))
}

fn started(person: &Person, first: &Directory) -> Desk {
    let making = Making {
        plugins: register_builtin_plugins,
        with_views: register_builtin_views,
        watches: true,
        ..Making::default()
    };
    let mut desk = Desk::start_as(person, Some(first.root()), making);
    desk.wait("the project", |desk| desk.built() == [true]);
    desk
}

/// The lines of the document with a mark.
fn marked(rt: &Runtime<State>) -> Vec<usize> {
    let Some(tab) = rt.state.editor.named(FILE) else {
        return Vec::new();
    };
    let groups = tab.changes.groups().iter();
    groups.flat_map(|group| group.new.clone()).collect()
}

fn has(rt: &Runtime<State>, key: &str) -> bool {
    rt.find(key).is_some()
}

/// GIT-1, GIT-3, UI-8: the marks of a document are against HEAD of its own repository, a difference opens in the window
/// of the project it is of, and a commit made in one repository changes nothing in the window of the other.
#[test]
fn sa_git1_git3_ui8_each_window_has_the_marks_and_the_differences_of_its_repository() {
    let person = Person::new();
    let a = repository("a", ("let a;", "let A;"));
    let b = repository("b", ("let e;", "let E;"));
    let mut desk = started(&person, &a);
    desk.open_file(FILE);
    desk.open(b.root());
    desk.open_file(FILE);
    let marks = |desk: &mut Desk| [&a, &b].map(|it| marked(&desk.project(it.root()).rt));
    desk.wait("the marks of both", |desk| {
        marks(desk) == [vec![0], vec![4]]
    });

    let path = vec![Argument::new("path", FILE)];
    execute(&mut desk.front().rt, "git.show-diff", path);
    let differences = |desk: &mut Desk, project: &Directory| {
        let rt = &desk.project(project.root()).rt;
        words(rt, "diff-differences")
    };
    desk.wait("the difference of b", |desk| {
        differences(desk, &b).as_deref() == Some("1 difference")
    });
    assert_eq!(differences(&mut desk, &a), None);
    let views = |desk: &mut Desk, project: &Directory| {
        let editor = &desk.project(project.root()).rt.state.editor;
        editor.views.len()
    };
    assert_eq!((views(&mut desk, &a), views(&mut desk, &b)), (0, 1));

    git(b.root(), &["commit", "-q", "-a", "-m", "second"]);
    desk.wait("the marks of b are gone", |desk| {
        marks(desk) == [vec![0], vec![]]
    });
    desk.settle(30);
    assert_eq!(marks(&mut desk), [vec![0], vec![]], "a is as it was");
}

/// GIT-2, SEC-2, UI-8: the window Commit of a project that is not trusted says so with the button Trust Project; the
/// button asks the question of the program, about that project alone; once the person trusts it the commit goes, and the
/// other project is as untrusted as before.
#[test]
fn sa_git2_sec2_ui8_the_refusal_of_a_commit_leads_to_the_question_of_trust() {
    let person = Person::new();
    let a = repository("a", ("let a;", "let A;"));
    let b = repository("b", ("let e;", "let E;"));
    let mut desk = started(&person, &a);
    desk.open(b.root());
    desk.run("git.toggle-commit-window");
    desk.wait("the changes", |desk| {
        has(&desk.front().rt, &change_key(&format!("file:{FILE}")))
    });
    click(&mut desk.front().rt, MESSAGE);
    type_text(&mut desk.front().rt, "Second");
    click(&mut desk.front().rt, COMMIT_BUTTON);
    desk.wait("the refusal", |desk| has(&desk.front().rt, "commit-trust"));
    let log = |project: &Directory| git(project.root(), &["log", "--format=%s"]);
    assert_eq!(log(&b).trim(), "first", "nothing is committed");

    click(&mut desk.front().rt, "commit-trust");
    desk.wait("the question", |desk| {
        has(&desk.front().rt, TRUST_QUESTION_ID)
    });
    let of_a = &desk.project(a.root()).rt;
    assert!(!has(of_a, TRUST_QUESTION_ID), "in its window alone");
    click(&mut desk.front().rt, TRUST_ID);
    let trusted = |desk: &mut Desk, project: &Directory| {
        let project = desk.project(project.root()).rt.state.project.clone();
        project.expect("the project").trust.is_trusted()
    };
    desk.wait("b is trusted", |desk| trusted(desk, &b));
    assert!(!trusted(&mut desk, &a));

    click(&mut desk.front().rt, COMMIT_BUTTON);
    desk.wait("the commit", |desk| {
        words(&desk.front().rt, SAID).is_some_and(|said| said.contains(": Second"))
    });
    assert_eq!(log(&b).trim(), "Second\nfirst");
    assert_eq!(log(&a).trim(), "first");
}

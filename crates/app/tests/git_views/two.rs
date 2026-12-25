//! Two projects of one process, each a repository in a window of its own (GIT-1, GIT-2, GIT-3, UI-8, SEC-2; stage S,
//! docs/decisions/0163, 0164, 0171): the marks, the differences and the changes of a window are of its repository, and
//! the window Commit asks for the trust with the question of the program.

use std::path::Path;

use rune::Runtime;
use webcyclone_app::{register_builtin_plugins, register_builtin_views};
use webcyclone_builtin_git::views::commit::{COMMIT_BUTTON, MESSAGE, SAID, change_key};
use webcyclone_core::api::commands::Argument;
use webcyclone_ui::{
    State,
    editor::visits::Visit,
    projects::{
        Outside, TRUST_ID, TRUST_QUESTION_ID,
        desk::{Desk, Directory, Making, Person},
        open_from_outside,
    },
    testing::{click, element, type_text},
};

use crate::git_views::kit::{FILE, HEAD, execute, git, words};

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

/// U49, UI-176: `webcyclone diff` of a terminal shows two files that no repository has, as `git difftool` gives them, in
/// the window of the project the terminal is in; the command waits until the tab closes. The new file can be edited, so
/// its changes can be taken back.
#[test]
fn u49_ui176_two_files_of_a_terminal_are_compared() {
    let person = Person::new();
    let a = repository("a", ("let a;", "let A;"));
    let b = repository("b", ("let e;", "let E;"));
    let copies = Directory::new("copies")
        .file("left old.ts", "one\ntwo\nthree\n")
        .file("right.ts", "one\n2\nthree\nfour\n");
    let mut desk = started(&person, &a);
    desk.open(b.root());
    let compare = |desk: &mut Desk, old: &Path, new: &Path| {
        let (visit, watch) = Visit::new();
        let outside = Outside {
            against: Some(old.to_owned()),
            near: Some(a.root().to_owned()),
            visit: Some(visit),
            ..Outside::new(new.to_owned())
        };
        let front = &mut desk.front().rt;
        front.update(move |s, _| open_from_outside(s, vec![outside]));
        watch
    };
    let shown = |desk: &mut Desk| {
        let title = desk.front_title();
        let rt = &desk.front().rt;
        let tab = rt.state.editor.front_view().map(|tab| tab.title());
        (title, tab, words(rt, "diff-differences"))
    };
    let expected = |title: &str, differences: &str| {
        (
            "a".to_owned(),
            Some(title.to_owned()),
            Some(differences.to_owned()),
        )
    };
    let [old, new] = ["left old.ts", "right.ts"].map(|name| copies.root().join(name));
    let watch = compare(&mut desk, &old, &new);
    let both = expected("left old.ts vs right.ts", "2 differences");
    desk.wait("the difference", |desk| shown(desk) == both);
    desk.settle(30);
    assert!(watch.lasts());
    let rt = &desk.front().rt;
    let header = |key: &str| element(rt, key).accessible_name;
    let old_header = header("diff-header-old").unwrap_or_default();
    assert!(
        old_header.starts_with("left old.ts, read-only, ") && old_header.ends_with("/left old.ts"),
        "{old_header}"
    );
    let new_header = header("diff-header-new").unwrap_or_default();
    assert!(
        new_header.starts_with("right.ts, /") && new_header.ends_with("/right.ts"),
        "{new_header}"
    );

    // One that is deleted: another tab, and both are waited for.
    let nothing = Path::new("/dev/null");
    let deleted = compare(&mut desk, &old, nothing);
    let one = expected("left old.ts vs No file", "1 difference");
    desk.wait("the deleted file", |desk| shown(desk) == one);
    let close = |desk: &mut Desk| {
        desk.front().rt.update(|s, _| {
            let tab = s.editor.front_view().expect("a tab").id;
            webcyclone_ui::editor::ask_to_close(&mut s.editor, tab);
        });
    };
    desk.settle(30);
    assert!(deleted.lasts() && watch.lasts());
    close(&mut desk);
    desk.wait("the end of the last one", |_| !deleted.lasts());
    assert!(watch.lasts());
    // The same files again are the same tab.
    let again = compare(&mut desk, &old, &new);
    desk.wait("the first difference", |desk| shown(desk) == both);
    desk.settle(30);
    assert!(again.lasts());
    let rt = &mut desk.front().rt;
    execute(rt, "git.revert-difference", Vec::new());
    desk.wait("the file is changed", |_| {
        copies.read("right.ts") == "one\ntwo\nthree\nfour\n"
    });
    close(&mut desk);
    desk.wait("the end of both", |_| !watch.lasts() && !again.lasts());
    assert_eq!((watch.failed(), again.failed()), (None, None));
}

/// U49, G21: `webcyclone merge`, as `git mergetool` runs it, opens the merge in three columns of a file that git keeps a
/// conflict of; `webcyclone diff` with three files shows them beside each other. Each command waits for its tab.
#[test]
fn u49_g21_a_merge_and_three_files_of_a_terminal() {
    let person = Person::new();
    let a = repository("a", ("let a;", "let A;"));
    let run = |arguments: &[&str]| git(a.root(), arguments);
    run(&["commit", "-q", "-am", "ours"]);
    run(&["switch", "-q", "-c", "topic", "HEAD~1"]);
    std::fs::write(a.root().join(FILE), HEAD.replace("let a;", "let b;")).unwrap();
    run(&["commit", "-q", "-am", "theirs"]);
    // It stops with a conflict: the code of the exit says so.
    let identity = [
        "-c",
        "user.name=Tester",
        "-c",
        "user.email=tester@example.org",
    ];
    let merged = std::process::Command::new("/usr/bin/git")
        .args(identity)
        .args(["merge", "-q", "main"])
        .current_dir(a.root())
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output();
    assert!(!merged.unwrap().status.success());
    let mut desk = started(&person, &a);
    let open = |desk: &mut Desk, outside: Outside| {
        let (visit, watch) = Visit::new();
        let outside = Outside {
            near: Some(a.root().to_owned()),
            visit: Some(visit),
            ..outside
        };
        let front = &mut desk.front().rt;
        front.update(move |s, _| open_from_outside(s, vec![outside]));
        watch
    };
    let view = |desk: &mut Desk| {
        let tab = desk.front().rt.state.editor.front_view();
        tab.map(|tab| tab.view.clone())
    };
    let close = |desk: &mut Desk| {
        desk.front().rt.update(|s, _| {
            let tab = s.editor.front_view().expect("a tab").id;
            webcyclone_ui::editor::ask_to_close(&mut s.editor, tab);
        });
    };
    let conflict = Outside {
        is_in_conflict: true,
        ..Outside::new(a.root().join(FILE))
    };
    let watch = open(&mut desk, conflict);
    desk.wait("the merge", |desk| {
        view(desk).as_deref() == Some("git.merge-of-file")
    });
    desk.settle(30);
    assert!(watch.lasts());
    close(&mut desk);
    desk.wait("the end of the merge", |_| !watch.lasts());
    assert_eq!(watch.failed(), None);

    let three = Directory::new("three")
        .file("left.ts", "one\n")
        .file("base.ts", "two\n")
        .file("right.ts", "three\n");
    let file = |name: &str| three.root().join(name);
    let beside = Outside {
        against: Some(file("left.ts")),
        middle: Some(file("base.ts")),
        ..Outside::new(file("right.ts"))
    };
    let watch = open(&mut desk, beside);
    desk.wait("the three files", |desk| {
        view(desk).as_deref() == Some("git.three-sides")
    });
    desk.settle(30);
    assert!(watch.lasts());
    close(&mut desk);
    desk.wait("the end of the three", |_| !watch.lasts());

    // A file without a conflict has no merge: the command hears why.
    let none = Outside {
        is_in_conflict: true,
        ..Outside::new(file("left.ts"))
    };
    let watch = open(&mut desk, none);
    desk.wait("the refusal", |_| watch.failed().is_some());
    assert_eq!(
        watch.failed().map(|error| &*error.code),
        Some("git.no-conflict")
    );
}

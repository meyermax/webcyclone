//! The bookmarks in the window (N39, NV-92, NV-93, NV-94, docs/decisions/0185).

use rune::Runtime;
use webcyclone_core::{
    SettingsLayer,
    api::{
        commands::Argument,
        vcs::{FileState, FileStatus},
    },
};

use super::{branches::BY_BRANCH, margin::mark_key, plugin, signs};
use crate::{
    editor::{
        self,
        code_view::stripe::{Kind, marks},
        tests::{front_text, open, window},
    },
    testing::{TestProject, click, press_keys, settle, type_text, wait_until},
    tool_windows::sample,
    window::{Done, State},
};

const TEXT: &str = "one\ntwo\nthree\nfour\nfive\n";

fn project() -> TestProject {
    TestProject::new().file("a.ts", TEXT).file("b.ts", TEXT)
}

fn run(rt: &mut Runtime<State>, command: &str, args: &[(&str, &str)]) {
    let args = args
        .iter()
        .map(|(name, value)| Argument::new(*name, *value));
    let args: Vec<Argument> = args.collect();
    let command = command.to_owned();
    rt.update(move |s, tx| {
        let done = editor::run(s, &command, args, tx);
        assert!(matches!(done, Done::Did(Ok(()))), "{command}");
    });
    settle(rt, 2);
}

/// The bookmarks: the file, the line from one, the sign.
fn all(rt: &Runtime<State>) -> Vec<(String, u32, Option<char>)> {
    let bookmarks = rt
        .state
        .project
        .as_ref()
        .unwrap()
        .bookmarks
        .bookmarks
        .lock();
    let all = bookmarks.all();
    all.map(|it| (it.path.clone(), it.line + 1, it.sign))
        .collect()
}

fn at(path: &str, line: u32) -> (String, u32, Option<char>) {
    (path.to_owned(), line, None)
}

/// The caret goes to the start of a line, from one.
fn caret(rt: &mut Runtime<State>, line: usize) {
    rt.update(move |s, _| {
        let tab = s.editor.front_mut().unwrap();
        let start = tab.start_of(line - 1);
        tab.select(start, start);
        editor::take_focus(&mut s.editor);
        s.editor.touched();
    });
    settle(rt, 2);
}

fn caret_line(rt: &Runtime<State>) -> usize {
    rt.state.editor.front().unwrap().caret_line + 1
}

/// NV-92: the command marks the line of the caret; the mark stands in the place of its number and on the stripe; a press
/// on it takes it off. The line that goes down takes its bookmark along.
#[test]
fn n39_nv92_a_marked_line_has_its_mark() {
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    caret(&mut rt, 2);
    run(&mut rt, plugin::TOGGLE, &[]);
    assert_eq!(all(&rt), [at("a.ts", 2)]);
    assert!(rt.find(&mark_key(1)).is_some());
    assert!(rt.find(&mark_key(2)).is_none());
    let on_the_stripe = |rt: &Runtime<State>| {
        let marks = marks(&rt.state, rt.state.editor.front().unwrap());
        let marks = marks.iter().filter(|mark| mark.kind == Kind::Bookmark);
        marks.map(|mark| mark.lines.start).collect::<Vec<_>>()
    };
    assert_eq!(on_the_stripe(&rt), [1]);
    caret(&mut rt, 1);
    type_text(&mut rt, "zero");
    press_keys(&mut rt, "enter");
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), format!("zero\n{TEXT}"));
    assert_eq!(all(&rt), [at("a.ts", 3)]);
    assert_eq!(on_the_stripe(&rt), [2]);
    click(&mut rt, &mark_key(2));
    assert_eq!(all(&rt), []);
    assert!(rt.find(&mark_key(2)).is_none());
}

/// NV-92: a line that Move Line Down takes to another place keeps its bookmark.
#[test]
fn n39_nv92_a_moved_line_takes_its_bookmark() {
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    caret(&mut rt, 2);
    run(&mut rt, plugin::TOGGLE, &[]);
    run(&mut rt, "editor.move-line-down", &[]);
    assert_eq!(front_text(&rt), "one\nthree\ntwo\nfour\nfive\n");
    assert_eq!(all(&rt), [at("a.ts", 3)]);
}

/// NV-92: Next and Previous Line Bookmark go through the bookmarks of the file, around its ends.
#[test]
fn n39_nv92_the_caret_goes_from_bookmark_to_bookmark() {
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    for line in [1, 3, 5] {
        caret(&mut rt, line);
        run(&mut rt, plugin::TOGGLE, &[]);
    }
    let mut seen = Vec::new();
    for command in [
        plugin::NEXT,
        plugin::NEXT,
        plugin::PREVIOUS,
        plugin::PREVIOUS,
    ] {
        run(&mut rt, command, &[]);
        seen.push(caret_line(&rt));
    }
    assert_eq!(seen, [1, 3, 1, 5]);
}

/// NV-93: a digit marks the line and goes to it from another file; in the card a letter is chosen by its key or by a
/// press, Escape leaves all as it is, Enter marks without a sign.
#[test]
fn n39_nv93_a_digit_and_a_letter() {
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    caret(&mut rt, 3);
    run(&mut rt, "bookmarks.toggle-4", &[]);
    assert_eq!(all(&rt), [("a.ts".into(), 3, Some('4'))]);
    open(&mut rt, "b.ts");
    run(&mut rt, "bookmarks.go-to-7", &[]);
    assert_eq!(rt.state.editor.front().unwrap().name, "b.ts");
    run(&mut rt, "bookmarks.go-to-4", &[]);
    assert_eq!(rt.state.editor.front().unwrap().name, "a.ts");
    assert_eq!(caret_line(&rt), 3);

    let card = |rt: &mut Runtime<State>| {
        run(rt, plugin::TOGGLE_WITH_MNEMONIC, &[]);
        assert!(rt.find(signs::CARD).is_some());
    };
    caret(&mut rt, 5);
    card(&mut rt);
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);
    assert!(rt.state.editor.parts.bookmarks.signs.is_none());
    assert_eq!(all(&rt).len(), 1);
    card(&mut rt);
    type_text(&mut rt, "q");
    settle(&mut rt, 2);
    assert!(rt.state.editor.parts.bookmarks.signs.is_none());
    let four = ("a.ts".to_owned(), 3, Some('4'));
    assert_eq!(all(&rt), [four.clone(), ("a.ts".into(), 5, Some('Q'))]);
    card(&mut rt);
    click(&mut rt, &signs::sign_key('4'));
    assert_eq!(all(&rt), [at("a.ts", 3), ("a.ts".into(), 5, Some('4'))]);
    assert_eq!(front_text(&rt), TEXT, "nothing is typed into the text");
    caret(&mut rt, 1);
    card(&mut rt);
    press_keys(&mut rt, "enter");
    settle(&mut rt, 2);
    assert_eq!(all(&rt)[2], at("a.ts", 1));
}

/// NV-92: the next run has the bookmarks where they were, and what the person marks before they come stays.
#[test]
fn n39_nv92_the_next_run_has_the_bookmarks() {
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    caret(&mut rt, 4);
    run(&mut rt, "bookmarks.toggle-1", &[]);
    let parts = rt.state.project.as_ref().unwrap().bookmarks.clone();
    let kept = || {
        let store = webcyclone_core::api::storage::Store::Project;
        parts.host.storage.get(store, super::kept::KEY.into())
    };
    wait_until(
        &mut rt,
        "the bookmarks are kept",
        |_| matches!(kept(), Ok(Some(text)) if text.contains("a.ts")),
    );
    let text = kept().unwrap().unwrap();
    assert!(!text.contains("four"), "no text of the line: {text}");
    let read = super::kept::read(Some(&text));
    let super::Kept::Read(read) = read else {
        panic!("{text}");
    };
    let signed = read.signed('1').unwrap();
    assert_eq!((signed.path.as_str(), signed.line), ("a.ts", 3));
}

/// The list a person made of the open tabs, and why its name was refused.
fn asked(rt: &Runtime<State>) -> Option<(String, Option<String>)> {
    let open = rt.state.palettes.open.as_ref()?;
    Some((open.query.text.clone(), open.note.clone()))
}

/// N54, NV-95: Bookmark Open Tabs asks for the name of a list and puts the files of the tabs there in their order; a file
/// from elsewhere is not among them. Without a tab nothing is asked.
#[test]
fn n54_nv95_the_open_tabs_are_a_list() {
    let project = project().file("c.ts", TEXT);
    let mut rt = window(&project);
    run(&mut rt, plugin::OPEN_TABS, &[]);
    assert_eq!(asked(&rt), None);
    // A file from outside of the project is not one of the list.
    open(&mut rt, "c.ts");
    rt.update(|s, _| s.editor.front_mut().unwrap().name = "/elsewhere/c.ts".into());
    open(&mut rt, "b.ts");
    open(&mut rt, "a.ts");
    run(&mut rt, plugin::OPEN_TABS, &[]);
    wait_until(&mut rt, "the field", |s| s.palettes.open.is_some());
    assert_eq!(asked(&rt), Some((String::new(), None)));
    press_keys(&mut rt, "escape");
    run(&mut rt, plugin::OPEN_TABS_AS, &[(plugin::TEXT, " ")]);
    wait_until(&mut rt, "the field again", |s| s.palettes.open.is_some());
    assert_eq!(asked(&rt).unwrap().1.as_deref(), Some("Type a name"));
    press_keys(&mut rt, "escape");
    run(&mut rt, plugin::OPEN_TABS_AS, &[(plugin::TEXT, "Review")]);
    let lists = |rt: &Runtime<State>| -> Vec<(String, Vec<String>)> {
        let project = rt.state.project.as_ref().unwrap();
        let bookmarks = project.bookmarks.bookmarks.lock();
        let lists = bookmarks.lists().iter();
        let lists = lists.map(|list| {
            let files = list.bookmarks.iter();
            assert!(files.clone().all(|it| it.of == super::Of::File));
            (list.name.clone(), files.map(|it| it.path.clone()).collect())
        });
        lists.collect()
    };
    let expected = [
        (String::new(), Vec::new()),
        (
            "Review".to_owned(),
            vec!["b.ts".to_owned(), "a.ts".to_owned()],
        ),
    ];
    assert_eq!(lists(&rt), expected);
    run(&mut rt, plugin::OPEN_TABS_AS, &[(plugin::TEXT, "Review")]);
    wait_until(&mut rt, "another name", |s| s.palettes.open.is_some());
    let taken = Some("There is a list with this name".to_owned());
    assert_eq!(asked(&rt), Some(("Review".to_owned(), taken)));
    assert_eq!(lists(&rt), expected);
}

/// The person checks a branch out: git writes its files, then its name, and version control tells of it.
fn check_out(rt: &mut Runtime<State>, project: &TestProject, branch: &str) {
    let head = project.root().join(".git/HEAD");
    std::fs::write(head, format!("ref: refs/heads/{branch}\n")).unwrap();
    let vcs = &rt.state.project.as_ref().unwrap().services.vcs;
    let status = FileStatus {
        path: format!("{branch}.ts"),
        state: FileState::Modified,
    };
    vcs.set_statuses(sample::VCS, vec![status])
        .expect("the statuses");
}

fn until_shown(rt: &mut Runtime<State>, expected: &[(String, u32, Option<char>)]) {
    for _ in 0..600 {
        settle(rt, 1);
        if all(rt) == expected {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(all(rt), expected);
}

/// N54, NV-96: with the setting each branch has its own bookmarks: a new one starts with the ones that are there, and the
/// ones of a branch come back with it. Without a branch nothing changes.
#[test]
fn n54_nv96_a_branch_has_its_bookmarks() {
    let project = project()
        .file(".git/HEAD", "ref: refs/heads/main\n")
        .settings("[bookmarks]\nby-branch = true\n");
    let mut rt = window(&project);
    let opened = rt.state.project.as_ref().unwrap();
    let size = sample::Size {
        vcs: true,
        ..sample::Size::default()
    };
    let log = sample::SampleLog::default();
    let refused = sample::register(&opened.registry, &opened.host, size, log);
    assert!(refused.is_empty(), "{refused:?}");
    let storage = opened.bookmarks.host.storage.clone();
    let shown = move || {
        let store = webcyclone_core::api::storage::Store::Project;
        storage.get(store, "branch".into()).unwrap()
    };
    let until_branch = |rt: &mut Runtime<State>, branch: &str| {
        wait_until(rt, branch, |_| shown().as_deref() == Some(branch));
        settle(rt, 2);
    };
    until_branch(&mut rt, "main");
    open(&mut rt, "a.ts");
    caret(&mut rt, 2);
    run(&mut rt, plugin::TOGGLE, &[]);

    check_out(&mut rt, &project, "feature/x");
    until_branch(&mut rt, "feature/x");
    assert_eq!(all(&rt), [at("a.ts", 2)], "a new branch goes on with them");
    caret(&mut rt, 4);
    run(&mut rt, plugin::TOGGLE, &[]);
    assert_eq!(all(&rt), [at("a.ts", 2), at("a.ts", 4)]);

    // The files of the other branch come before its name and move the bookmarks: they are kept as they were.
    let opened = rt.state.project.as_ref().unwrap();
    let bookmarks = opened.bookmarks.bookmarks.clone();
    let now = std::time::Instant::now();
    bookmarks.lock().from_the_disk("a.ts", now);
    caret(&mut rt, 1);
    press_keys(&mut rt, "enter");
    settle(&mut rt, 2);
    assert_eq!(all(&rt), [at("a.ts", 3), at("a.ts", 5)]);
    check_out(&mut rt, &project, "main");
    until_shown(&mut rt, &[at("a.ts", 2)]);
    caret(&mut rt, 2);
    run(&mut rt, plugin::TOGGLE, &[]);
    assert_eq!(all(&rt), []);
    // A commit is checked out: the bookmarks of the last branch stay.
    let head = project.root().join(".git/HEAD");
    std::fs::write(head, "8ac4ff7d1e2f3a4b5c6d7e8f9a0b1c2d3e4f5a6b\n").unwrap();
    let vcs = &rt.state.project.as_ref().unwrap().services.vcs;
    vcs.set_statuses(sample::VCS, Vec::new()).unwrap();
    settle(&mut rt, 20);
    until_branch(&mut rt, "main");
    check_out(&mut rt, &project, "feature/x");
    until_shown(&mut rt, &[at("a.ts", 2), at("a.ts", 4)]);
}

/// N54, NV-96: without the setting the bookmarks are of no branch, also when it was on before.
#[test]
fn n54_nv96_the_branches_share_the_bookmarks() {
    let project = project()
        .file(".git/HEAD", "ref: refs/heads/main\n")
        .settings("[bookmarks]\nby-branch = true\n");
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    caret(&mut rt, 2);
    run(&mut rt, plugin::TOGGLE, &[]);
    let opened = rt.state.project.as_ref().unwrap();
    let storage = opened.bookmarks.host.storage.clone();
    let of = move || {
        let store = webcyclone_core::api::storage::Store::Project;
        storage.get(store, "branch".into()).unwrap()
    };
    wait_until(&mut rt, "the branch", |_| of().as_deref() == Some("main"));
    let settings = &rt.state.project.as_ref().unwrap().settings;
    let off = settings.set(SettingsLayer::User, BY_BRANCH, false).unwrap();
    off.detach();
    wait_until(&mut rt, "no branch", |_| of().is_none());
    settle(&mut rt, 2);
    assert_eq!(all(&rt), [at("a.ts", 2)]);
}

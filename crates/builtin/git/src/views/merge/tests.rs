//! The merge of a file on Rune (G21), with a source of the test.

use std::sync::Mutex;

use rune::{Key, Mods, Runtime};
use webcyclone_plugin_api::BoxFuture;

use super::*;
use crate::{
    diff::Changes,
    merge::{
        Conflicts, SideCommit,
        commands::{COMPARES, IN_THE_CHUNKS},
    },
    views::testing::{
        FakeHost, LINE, SIZE, Stage, click, element, found, is_off, label, run, settle, stage_of,
        wait_until,
    },
};

const PATH: &str = "src/a.ts";
const BASE: &str = "one\ntwo\nthree\nfour\nfive\n";
const YOURS: &str = "ONE\ntwo\nmine\nfour\nfive\n";
const THEIRS: &str = "one\ntwo\nother\nfour\nFIVE\n";

/// The source of the tests of the merge and of the window Conflicts: what it is given and what it was asked for.
pub(in crate::views) struct FakeMerges {
    pub(in crate::views) changes: Arc<Changes>,
    pub(in crate::views) conflicts: Mutex<Result<Conflicts, Problem>>,
    pub(in crate::views) versions: Mutex<Result<Versions, Problem>>,
    pub(in crate::views) commits: Mutex<SideCommits>,
    pub(in crate::views) settings: Mutex<Settings>,
    pub(in crate::views) log: Mutex<Vec<String>>,
}

impl FakeMerges {
    pub(in crate::views) fn new() -> Arc<Self> {
        Arc::new(Self {
            changes: Changes::new(),
            conflicts: Mutex::new(Ok(Conflicts::default())),
            versions: Mutex::new(Err(Problem::UnknownRevision)),
            commits: Mutex::default(),
            settings: Mutex::default(),
            log: Mutex::default(),
        })
    }

    pub(in crate::views) fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut self.log.lock().unwrap())
    }

    fn say(&self, words: String) -> Result<(), ApiError> {
        self.log.lock().unwrap().push(words);
        Ok(())
    }
}

impl MergeSource for FakeMerges {
    fn conflicts(&self) -> BoxFuture<'static, Result<Conflicts, Problem>> {
        Box::pin(std::future::ready(self.conflicts.lock().unwrap().clone()))
    }

    fn versions(&self, _: &str) -> BoxFuture<'static, Result<Versions, Problem>> {
        Box::pin(std::future::ready(self.versions.lock().unwrap().clone()))
    }

    fn commits(&self, _: &Versions) -> BoxFuture<'static, SideCommits> {
        Box::pin(std::future::ready(self.commits.lock().unwrap().clone()))
    }

    fn show(&self, revision: &str) -> Result<(), ApiError> {
        self.say(format!("show {revision}"))
    }

    fn changes(&self) -> &Arc<Changes> {
        &self.changes
    }

    fn accept(&self, paths: Vec<String>, side: Side) -> Result<(), ApiError> {
        self.say(format!("accept {side:?} {}", paths.join(" ")))
    }

    fn apply(&self, path: &str, text: String) -> Result<(), ApiError> {
        self.say(format!("apply {path} {text:?}"))
    }

    fn merge(&self, path: &str) -> Result<(), ApiError> {
        self.say(format!("merge {path}"))
    }

    fn close(&self, path: &str) -> Result<(), ApiError> {
        self.say(format!("close {path}"))
    }

    fn close_window(&self) -> Result<(), ApiError> {
        self.say("close the window".into())
    }

    fn compare(
        &self,
        old: (String, String),
        new: (String, String),
        _: &str,
    ) -> Result<(), ApiError> {
        self.say(format!("compare {} with {}: {:?}", old.0, new.0, new.1))
    }

    fn settings(&self) -> Settings {
        *self.settings.lock().unwrap()
    }
}

fn versions(base: &str, yours: &str, theirs: &str) -> Versions {
    Versions {
        path: PATH.into(),
        in_project: Some(PATH.into()),
        base: base.into(),
        yours: yours.into(),
        theirs: theirs.into(),
        language: "typescript".into(),
        waits: None,
    }
}

/// The tab of a merge, drawn, as the window has it: nobody else holds the view.
fn open(source: &Arc<FakeMerges>, of: Versions) -> (Runtime<Stage>, Rc<FakeHost>) {
    *source.versions.lock().unwrap() = Ok(of);
    let view = Rc::new(MergeView::new(PATH.into(), source.clone()));
    let (mut rt, host) = stage_of(view, SIZE, false);
    wait_until(&mut rt, "the texts", |rt| found(rt, BODY).is_some());
    (rt, host)
}

/// The texts of the rows in sight, from the top, the columns from the left; the numbers of the result are among them.
fn shown(rt: &Runtime<Stage>) -> Vec<String> {
    let mut at = 0;
    let mut rows = Vec::new();
    while let Some(row) = found(rt, &row_key(at)) {
        let mut words = crate::views::testing::words_of(rt, &row);
        words.retain(|word| !word.is_empty());
        rows.push(words.join(" "));
        at += 1;
    }
    rows
}

/// GT-151: the three columns beside each other; the arrows take a side into the result, the cross leaves it out, the
/// count goes down, and Apply gives the file its text.
#[test]
fn g21_gt151_a_conflict_is_resolved_by_the_buttons() {
    let source = FakeMerges::new();
    let (mut rt, host) = open(&source, versions(BASE, YOURS, THEIRS));
    assert_eq!(
        shown(&rt),
        [
            "ONE 1 one one",
            "two 2 two two",
            "mine 3 three other",
            "four 4 four four",
            "five 5 five FIVE"
        ]
    );
    let count = |rt: &Runtime<Stage>| label(rt, "git-merge-count").unwrap();
    assert_eq!(count(&rt), "Changes: 2, conflicts: 1");
    assert!(
        found(&rt, &take_key(0, Side::Theirs)).is_none(),
        "it changed nothing"
    );
    click(&mut rt, &take_key(0, Side::Yours));
    click(&mut rt, &take_key(1, Side::Theirs));
    assert_eq!(count(&rt), "Changes: 1, conflicts: 1");
    click(&mut rt, &take_key(1, Side::Yours));
    click(&mut rt, &leave_key(2, Side::Theirs));
    assert_eq!(count(&rt), "All changes are processed");
    assert_eq!(
        shown(&rt),
        [
            "ONE 1 ONE one",
            "two 2 two two",
            "mine 3 other other",
            "4 mine",
            "four 5 four four",
            "five 6 five FIVE"
        ]
    );
    assert!(found(&rt, &take_key(1, Side::Yours)).is_none());
    click(&mut rt, APPLY);
    assert_eq!(host.take_ran(), [APPLY]);
    run(&mut rt, APPLY);
    let result = "ONE\ntwo\nother\nmine\nfour\nfive\n";
    assert_eq!(source.take_log(), [format!("apply {PATH} {result:?}")]);
    assert!(is_off(&rt, APPLY), "it is on its way");

    // The file is resolved: the tab closes.
    *source.versions.lock().unwrap() = Err(Problem::UnknownRevision);
    source.changes.everything();
    wait_until(&mut rt, "the tab closes", |_| {
        source
            .log
            .lock()
            .unwrap()
            .contains(&format!("close {PATH}"))
    });
}

/// GT-151: with something that waits Apply says so first, and saves it when it is pressed again; the tab with words that
/// are not applied asks once before it closes.
#[test]
fn g21_gt151_nothing_is_saved_or_lost_without_a_word() {
    let source = FakeMerges::new();
    let (mut rt, _) = open(&source, versions(BASE, YOURS, THEIRS));
    assert!(rt.state.view.may_close(), "nothing was decided");
    run(&mut rt, TAKE_CHANGES);
    run(&mut rt, APPLY);
    let note = label(&rt, "git-merge-note").unwrap();
    assert!(
        note.starts_with("Not processed: 0 changes and 1 conflicts"),
        "{note}"
    );
    assert!(source.take_log().is_empty());
    assert!(!rt.state.view.may_close());
    assert!(rt.state.view.may_close(), "asked once");
    // Another word: it is asked again.
    run(&mut rt, UNDO);
    run(&mut rt, REDO);
    assert!(!rt.state.view.may_close());
    run(&mut rt, APPLY);
    assert!(
        source.take_log().is_empty(),
        "the warning is about the result of now"
    );
    run(&mut rt, APPLY);
    let result = "ONE\ntwo\nthree\nfour\nFIVE\n";
    assert_eq!(source.take_log(), [format!("apply {PATH} {result:?}")]);
    assert!(rt.state.view.may_close());
}

/// GT-151: Next goes from one chunk that waits to another, Resolve Using takes a side for the current one, a side for the
/// whole file is an operation of git, Cancel closes the tab and says nothing.
#[test]
fn g21_gt151_the_commands_of_the_merge() {
    let source = FakeMerges::new();
    let (mut rt, _) = open(&source, versions(BASE, YOURS, THEIRS));
    // It opens at the conflict.
    run(&mut rt, USE_THEIRS);
    run(&mut rt, NEXT);
    run(&mut rt, USE_THEIRS);
    run(&mut rt, NEXT);
    run(&mut rt, USE_YOURS);
    run(&mut rt, APPLY);
    let result = "ONE\ntwo\nother\nfour\nFIVE\n";
    assert_eq!(source.take_log(), [format!("apply {PATH} {result:?}")]);

    let (mut rt, _) = open(&source, versions(BASE, YOURS, THEIRS));
    run(&mut rt, TAKE_THEIRS);
    run(&mut rt, PREVIOUS);
    run(&mut rt, USE_YOURS);
    run(&mut rt, CANCEL);
    assert_eq!(source.take_log(), [format!("close {PATH}")]);
    assert!(rt.state.view.may_close());
    run(&mut rt, WHOLE_THEIRS);
    assert_eq!(source.take_log(), [format!("accept Theirs {PATH}")]);
}

/// GT-152: the wand is there while a conflict is simple; a merge begins with the changes that do not conflict when the
/// setting says so.
#[test]
fn g21_gt152_the_simple_conflicts_and_the_setting() {
    let source = FakeMerges::new();
    let of = versions("f(a, b);\n\nx\n", "f(A, b);\n\nx\n", "f(a, B);\n\ny\n");
    let (mut rt, _) = open(&source, of.clone());
    assert!(!is_off(&rt, RESOLVE_SIMPLE));
    run(&mut rt, RESOLVE_SIMPLE);
    assert!(is_off(&rt, RESOLVE_SIMPLE));
    let count = |rt: &Runtime<Stage>| label(rt, "git-merge-count").unwrap();
    assert_eq!(count(&rt), "Changes: 1, conflicts: 0");
    source.settings.lock().unwrap().takes_changes = true;
    let (rt, _) = open(&source, of);
    assert_eq!(count(&rt), "Changes: 0, conflicts: 1");
}

/// GT-151: two presses on the result of a chunk open the field with it; Cmd+Enter keeps what is written, on lines of its
/// own, Escape forgets it.
#[test]
fn g21_gt151_the_result_is_written_by_hand() {
    let source = FakeMerges::new();
    let (mut rt, host) = open(&source, versions(BASE, YOURS, THEIRS));
    let row = element(&rt, &row_key(2)).rect;
    let (x, y) = (row[0] + row[2] / 2., row[1] + LINE / 2.);
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt, 1);
    }
    assert_eq!(host.take_ran(), [EDIT]);
    run(&mut rt, EDIT);
    crate::views::testing::focus(&mut rt, FIELD);
    let field = |rt: &Runtime<Stage>| element(rt, FIELD).text;
    assert_eq!(field(&rt).as_deref(), Some("three\n"));
    // Undo is the one of the field meanwhile.
    let of_the_chunks = |rt: &Runtime<Stage>| rt.active_key_context().has_tag(IN_THE_CHUNKS);
    assert!(!of_the_chunks(&rt));
    let press = |rt: &mut Runtime<Stage>, key: Key, cmd: bool| {
        let mods = Mods {
            cmd,
            ..Mods::default()
        };
        rt.key(rune::KeyEvent { key, mods });
        settle(rt, 2);
    };
    press(&mut rt, Key::Command('a'), true);
    press(&mut rt, Key::Text("by hand".into()), false);
    press(&mut rt, Key::Enter, true);
    assert!(found(&rt, FIELD).is_none());
    assert_eq!(shown(&rt)[2], "mine 3 by hand other");
    assert!(of_the_chunks(&rt));
    run(&mut rt, EDIT);
    crate::views::testing::focus(&mut rt, FIELD);
    press(&mut rt, Key::Text("lost".into()), false);
    press(&mut rt, Key::Escape, false);
    assert!(found(&rt, FIELD).is_none());
    run(&mut rt, TAKE_CHANGES);
    run(&mut rt, APPLY);
    let result = "ONE\ntwo\nby hand\nfour\nFIVE\n";
    assert_eq!(source.take_log(), [format!("apply {PATH} {result:?}")]);
}

/// GT-153: every pair of the list is compared in a tab of a difference, the result as it is now.
#[test]
fn g21_gt153_the_texts_are_compared_by_pairs() {
    let source = FakeMerges::new();
    let (mut rt, host) = open(&source, versions(BASE, YOURS, THEIRS));
    run(&mut rt, COMPARE);
    assert_eq!(host.take_menu().len(), COMPARES.len());
    run(&mut rt, TAKE_YOURS);
    for (command, _) in COMPARES {
        run(&mut rt, command);
    }
    let log = source.take_log();
    let result = "ONE\ntwo\nthree\nfour\nfive\n";
    assert_eq!(
        log[0],
        format!("compare Yours: {PATH} with Result: {PATH}: {result:?}")
    );
    let sides: Vec<&str> = log[1..]
        .iter()
        .map(|line| line.split(": \"").next().unwrap())
        .collect();
    assert_eq!(
        sides,
        [
            format!("compare Result: {PATH} with Theirs: {PATH}"),
            format!("compare Yours: {PATH} with Theirs: {PATH}"),
            format!("compare Before both: {PATH} with Yours: {PATH}"),
            format!("compare Before both: {PATH} with Theirs: {PATH}"),
        ]
    );
}

/// GT-153: Show Details has the commits of each side with their whole messages, one press shows a commit in the log; a side
/// without commits has no link, and without commits there is nothing to show.
#[test]
fn g21_gt153_the_commits_of_both_sides() {
    let source = FakeMerges::new();
    let of = versions(BASE, YOURS, THEIRS);
    let (mut rt, _) = open(&source, of.clone());
    crate::views::testing::a_while(&mut rt);
    assert!(found(&rt, &link_key(Side::Yours)).is_none());
    run(&mut rt, SHOW_DETAILS);
    assert!(found(&rt, details::PANEL).is_none());

    let commit = |revision: &str, author: &str, message: &str| SideCommit {
        revision: revision.into(),
        author: author.into(),
        time: 0,
        message: message.into(),
    };
    let theirs = vec![
        commit("bbbb22223333", "Boris", "Second\n\nWhy it is so."),
        commit("cccc22223333", "Clara", "First"),
    ];
    *source.commits.lock().unwrap() = [Vec::new(), theirs];
    let (mut rt, host) = open(&source, of);
    let theirs = link_key(Side::Theirs);
    wait_until(&mut rt, "the link", |rt| found(rt, &theirs).is_some());
    assert!(found(&rt, &link_key(Side::Yours)).is_none());
    assert_eq!(label(&rt, &theirs).as_deref(), Some("Show Details"));
    assert!(found(&rt, details::PANEL).is_none());
    click(&mut rt, &theirs);
    assert_eq!(host.take_ran(), [SHOW_DETAILS]);
    run(&mut rt, SHOW_DETAILS);
    assert_eq!(label(&rt, &theirs).as_deref(), Some("Hide Details"));
    let row = element(&rt, &commit_key(Side::Theirs, "bbbb22223333"));
    let words = crate::views::testing::words_of(&rt, &row);
    assert!(words[0].starts_with("bbbb2222  Boris, "), "{words:?}");
    assert_eq!(words[1], "Second\n\nWhy it is so.");
    let second = commit_key(Side::Theirs, "cccc22223333");
    assert!(element(&rt, &second).rect[1] >= row.rect[1] + row.rect[3]);
    source.take_log();
    click(&mut rt, &second);
    assert_eq!(source.take_log(), ["show cccc22223333"]);
    run(&mut rt, SHOW_DETAILS);
    assert!(found(&rt, details::PANEL).is_none());
}

/// GT-151: a change of the repository that leaves the file as it was keeps what was decided; another version begins anew.
#[test]
fn g21_gt151_the_words_stay_while_the_file_is_the_same() {
    let source = FakeMerges::new();
    let (mut rt, _) = open(&source, versions(BASE, YOURS, THEIRS));
    run(&mut rt, TAKE_CHANGES);
    let count = |rt: &Runtime<Stage>| label(rt, "git-merge-count").unwrap();
    source.changes.everything();
    crate::views::testing::a_while(&mut rt);
    assert_eq!(count(&rt), "Changes: 0, conflicts: 1");
    *source.versions.lock().unwrap() = Ok(versions(BASE, YOURS, BASE));
    source.changes.everything();
    wait_until(&mut rt, "the other version", |rt| {
        label(rt, "git-merge-count").as_deref() == Some("Changes: 2, conflicts: 0")
    });
}

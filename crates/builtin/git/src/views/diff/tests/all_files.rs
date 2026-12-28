//! All the files of a list in one tab (G49, GT-144, docs/decisions/0198).

use super::{all::AllView, *};
use crate::{
    diff::commands::{BY_LINES, FOLD_FILES, SHOW_ONE},
    views::{
        diff::lines::line_key,
        testing::{double_click, texts, words_of},
    },
};

/// The tab with the files of the source, opened from `key`, once they are read.
fn open_all(source: &Arc<Fake>, key: &DiffKey) -> (Runtime<Stage>, Rc<AllView>, Rc<FakeHost>) {
    let view = Rc::new(AllView::new(key.clone(), source.clone()));
    let (mut rt, host) = stage_of(view.clone(), SIZE, false);
    let shown = view.clone();
    wait_until(&mut rt, "the files", move |_| {
        let summary = shown.summary();
        summary != "unknown" && !summary.contains("reading")
    });
    (rt, view, host)
}

fn until(rt: &mut Runtime<Stage>, view: &Rc<AllView>, wanted: &str) {
    let shown = view.clone();
    let what = wanted.to_owned();
    wait_until(rt, wanted, move |_| shown.summary() == what);
}

/// The texts of a row: of the name of a file, or of its lines from 1 on.
fn row_words(rt: &Runtime<Stage>, file: usize, row: usize) -> Vec<String> {
    words_of(rt, &element(rt, &all::row_key(file, row)))
}

/// Where a row begins, from the top of the list.
fn place(rt: &Runtime<Stage>, file: usize, row: usize) -> f32 {
    element(rt, &all::row_key(file, row)).rect[1] - element(rt, all::BODY).rect[1]
}

/// A press on an element of a row: the arrows of the files have the same keys.
fn click_in(rt: &mut Runtime<Stage>, (file, row): (usize, usize), key: &str) {
    let own = format!("{}/", element(rt, &all::row_key(file, row)).path);
    let mut elements = rt.elements().into_iter();
    let found = elements.find(|it| it.path.starts_with(&own) && it.key.as_deref() == Some(key));
    let [x, y, width, height] = found.unwrap_or_else(|| panic!("no {key} in {own}")).rect;
    rt.pointer_down(x + width / 2., y + height / 2.);
    rt.pointer_up(x + width / 2., y + height / 2.);
    settle(rt, 2);
}

const PATHS: [&str; 2] = ["src/one.ts", "src/two.ts"];

/// The files of the window Commit, with two changes each.
fn two_files_of_a_commit() -> (Arc<Fake>, Arc<Commit>, [DiffKey; 2]) {
    let source = Fake::new("", "");
    let commit = Commit::new();
    let changed = |path: &str| Changed {
        path: path.into(),
        in_project: path.into(),
        kind: Kind::Modified,
    };
    commit.set_changes(PATHS.map(changed).into());
    *source.commit.lock().unwrap() = Some(commit.clone());
    let keys = PATHS.map(DiffKey::for_commit);
    source.with_files(&[
        (&keys[0], "1\n2\n3\n", "ONE\n2\nTHREE\n"),
        (&keys[1], "a\nb\nc\n", "A\nb\nC\n"),
    ]);
    (source, commit, keys)
}

/// The flags of the two files in the window Commit.
fn checks(commit: &Commit) -> [Option<Check>; 2] {
    let rows = commit.lock().rows();
    PATHS.map(|path| {
        let row = rows.rows.iter().find(|row| row.id == file_id(path));
        row.map(|row| row.check)
    })
}

/// GT-144: the files of the list are under one another, each with its name, how much it changed and its lines, as the tab
/// of one file has them, side by side or in one column; the bar counts them.
#[test]
fn g49_gt144_the_files_are_under_one_another() {
    let source = Fake::new("", "");
    let keys = a_list(&source);
    let (mut rt, view, _) = open_all(&source, &keys[0]);
    assert_eq!(view.title(), "All Changes");
    assert_eq!(
        view.summary(),
        "src/before.ts -/1, src/a.ts -/2, src/after.ts -/2"
    );
    assert_eq!(
        label(&rt, "git-all-diffs-count").as_deref(),
        Some("3 files, 5 differences")
    );
    assert_eq!(
        label(&rt, &all::file_key("src/after.ts")).as_deref(),
        Some("src/after.ts: 2 added, 1 removed")
    );
    assert_eq!(row_words(&rt, 0, 0), ["src/before.ts", "+1", "\u{2212}1"]);
    assert_eq!(row_words(&rt, 0, 1), ["\u{2212}", "x", "1", "1", "+", "y"]);
    assert_eq!(row_words(&rt, 1, 2), ["2", "2", "2", "2"]);
    let places = [(0, 0), (0, 1), (1, 0), (1, 6), (2, 0)].map(|(file, row)| place(&rt, file, row));
    assert_eq!(places, [0., 1., 2., 8., 9.].map(|row| row * LINE));

    run(&mut rt, TOGGLE_DIFF_LAYOUT);
    assert!(!source.split(), "the tabs that open next have one column");
    assert_eq!(row_words(&rt, 0, 1), ["1", "\u{2212}", "x"]);
    assert_eq!(row_words(&rt, 0, 2), ["1", "+", "y"]);
    assert_eq!(place(&rt, 1, 0), 3. * LINE);
}

/// GT-144: a press on a name folds the file or opens it, the command folds them all or opens them all; two presses, or
/// the command, open a tab of the file.
#[test]
fn g49_gt144_a_file_is_folded_by_its_name() {
    let source = Fake::new("", "");
    let keys = a_list(&source);
    let (mut rt, view, _) = open_all(&source, &keys[0]);
    let name = all::file_key("src/a.ts");
    click(&mut rt, &name);
    assert_eq!(
        view.summary(),
        "src/before.ts -/1, src/a.ts -/2 folded, src/after.ts -/2"
    );
    assert!(found(&rt, &all::row_key(1, 1)).is_none());
    // The rows under it move up in a moment.
    settle(&mut rt, 60);
    assert_eq!(place(&rt, 2, 0), 3. * LINE);
    run(&mut rt, FOLD_FILES);
    assert_eq!(view.summary().matches("folded").count(), 3);
    run(&mut rt, FOLD_FILES);
    assert_eq!(view.summary().matches("folded").count(), 0);
    double_click(&mut rt, &name);
    assert_eq!(*source.opened.lock().unwrap(), ["src/a.ts"]);
    assert_eq!(view.summary().matches("folded").count(), 0);
    run(&mut rt, SHOW_ONE);
    assert_eq!(
        source.opened.lock().unwrap().last().unwrap(),
        "src/before.ts",
        "the file at the top"
    );
}

/// GT-144: Next Difference goes through all the files, round, and opens a folded one; Previous Difference goes back.
#[test]
fn g49_gt144_the_differences_of_all_the_files() {
    let source = Fake::new("", "");
    let keys = a_list(&source);
    let (mut rt, view, _) = open_all(&source, &keys[0]);
    click(&mut rt, &all::file_key("src/a.ts"));
    let mut go = |command: &str| {
        run(&mut rt, command);
        view.summary()
    };
    assert_eq!(
        go(NEXT_DIFFERENCE),
        "src/before.ts 1/1, src/a.ts -/2 folded, src/after.ts -/2"
    );
    let second = "src/before.ts -/1, src/a.ts 1/2, src/after.ts -/2";
    assert_eq!(go(NEXT_DIFFERENCE), second);
    assert_eq!(
        go(NEXT_DIFFERENCE),
        "src/before.ts -/1, src/a.ts 2/2, src/after.ts -/2"
    );
    assert_eq!(go(PREVIOUS_DIFFERENCE), second);
    go(PREVIOUS_DIFFERENCE);
    assert_eq!(
        go(PREVIOUS_DIFFERENCE),
        "src/before.ts -/1, src/a.ts -/2, src/after.ts 2/2"
    );
    assert_eq!(
        go(NEXT_DIFFERENCE),
        "src/before.ts 1/1, src/a.ts -/2, src/after.ts -/2"
    );
}

/// GT-144: the tab opens at the file it was opened from; the next and the previous file come to the top, and the file at
/// the top stays there when the layout changes. Next Difference begins there.
#[test]
fn g49_gt144_the_tab_goes_to_a_file() {
    let source = Fake::new("", "");
    let old = numbered(40);
    let new = old.replace("const", "let");
    let keys = ["a.ts", "b.ts", "c.ts", "d.ts"].map(DiffKey::working);
    let files: Vec<_> = keys
        .iter()
        .map(|key| (key, old.as_str(), new.as_str()))
        .collect();
    source.with_files(&files);
    let (mut rt, view, _) = open_all(&source, &keys[2]);
    settle(&mut rt, 3);
    assert_eq!(place(&rt, 2, 0), 0.);
    run(&mut rt, NEXT_FILE);
    settle(&mut rt, 3);
    assert_eq!(place(&rt, 3, 0), 0.);
    run(&mut rt, PREVIOUS_FILE);
    settle(&mut rt, 3);
    run(&mut rt, PREVIOUS_FILE);
    settle(&mut rt, 3);
    assert_eq!(place(&rt, 1, 0), 0.);
    run(&mut rt, TOGGLE_DIFF_LAYOUT);
    settle(&mut rt, 3);
    assert_eq!(place(&rt, 1, 0), 0.);
    run(&mut rt, NEXT_DIFFERENCE);
    assert_eq!(view.summary(), "a.ts -/1, b.ts 1/1, c.ts -/1, d.ts -/1");
    // Also when a difference was the current one before; the lines above it are of the file before.
    for _ in 0..3 {
        run(&mut rt, NEXT_FILE);
        settle(&mut rt, 3);
    }
    run(&mut rt, NEXT_DIFFERENCE);
    assert_eq!(view.summary(), "a.ts -/1, b.ts -/1, c.ts -/1, d.ts 1/1");
}

/// GT-144, GIT-2, GIT-3: a flag and an arrow are about the change of their file, and the command after a press is about
/// the pressed change, whatever was pressed before; why a change was not taken back is said at the name of the file.
#[test]
fn g49_gt144_a_press_is_about_its_file() {
    let (source, commit, keys) = two_files_of_a_commit();
    let (mut rt, view, host) = open_all(&source, &keys[0]);
    click_in(&mut rt, (0, 3), &choose_key(1));
    assert_eq!(
        checks(&commit),
        [Some(Check::Partial), Some(Check::Checked)]
    );
    assert_eq!(view.summary(), "src/one.ts 2/2, src/two.ts -/2");
    assert!(element(&rt, all::ROOT).focused);

    click_in(&mut rt, (1, 1), &group_key(0));
    assert_eq!(host.take_ran(), [REVERT_DIFFERENCE]);
    assert_eq!(view.summary(), "src/one.ts -/2, src/two.ts 1/2");
    let refusal = crate::diff::commands::no_views("a refusal");
    *source.refusal.lock().unwrap() = Some(refusal.clone());
    run(&mut rt, REVERT_DIFFERENCE);
    wait_until(&mut rt, "why it did not happen", |rt| {
        let words = row_words(rt, 1, 0);
        words.iter().any(|word| word.contains(&refusal.message))
    });
    let reverts = source.reverts.lock().unwrap();
    let (path, _, revert) = &reverts[0];
    assert_eq!(
        (path.as_str(), revert.lines.clone(), revert.text.as_str()),
        ("src/two.ts", 0..1, "a\n")
    );
    assert_eq!(reverts.len(), 1);
    drop(reverts);

    // The arrow alone brings the keys into the tab too.
    let (mut rt, _, _) = open_all(&source, &keys[0]);
    rt.update(|_, tx| tx.blur());
    settle(&mut rt, 2);
    assert!(!element(&rt, all::ROOT).focused);
    click_in(&mut rt, (0, 1), &group_key(0));
    assert!(element(&rt, all::ROOT).focused);
}

/// GT-144, AR-4: only the file that changed is read again. The list of a tab of a commit follows the window Commit, and
/// the current difference stays the one of its file.
#[test]
fn g49_gt144_what_changed_is_read_again() {
    let source = Fake::new("", "");
    let commit = Commit::new();
    *source.commit.lock().unwrap() = Some(commit.clone());
    let keys = ["src/one.ts", "src/two.ts", "src/three.ts"].map(DiffKey::for_commit);
    let files = keys.each_ref().map(|key| (key, "a\n", "b\n"));
    source.with_files(&files);
    let (mut rt, view, _) = open_all(&source, &keys[0]);
    let read = std::mem::take(&mut *source.read_files.lock().unwrap());
    assert_eq!(read, ["src/one.ts", "src/two.ts", "src/three.ts"]);

    let same = sides("a\n", "a\n");
    let mut other = source.other_sides.lock().unwrap();
    other.insert("src/two.ts".into(), same);
    drop(other);
    source.changes.file("src/two.ts");
    until(
        &mut rt,
        &view,
        "src/one.ts -/1, src/two.ts -/0, src/three.ts -/1",
    );
    assert_eq!(*source.read_files.lock().unwrap(), ["src/two.ts"]);
    assert_eq!(row_words(&rt, 1, 1), [texts()("diff.identical")]);

    run(&mut rt, PREVIOUS_DIFFERENCE);
    assert!(view.summary().ends_with("src/three.ts 1/1"));
    *source.files.lock().unwrap() = Some(keys[1..].to_vec());
    commit.set_changes(Vec::new());
    until(&mut rt, &view, "src/two.ts -/0, src/three.ts 1/1");
    assert_eq!(source.read_files.lock().unwrap().len(), 1);
}

/// GT-144: a file that cannot be read says why, once, under its name.
#[test]
fn g49_gt144_a_file_that_cannot_be_read() {
    let source = Fake::new("a\nb\nc\n", "A\nB\nC\n");
    let key = DiffKey::working(PATH);
    let (mut rt, view, _) = open_all(&source, &key);
    assert_eq!(view.summary(), "src/a.ts -/1", "a list of its own");
    assert!(found(&rt, &all::row_key(0, 3)).is_some());
    source.set(Err(Problem::UnknownRevision));
    until(&mut rt, &view, "src/a.ts UnknownRevision");
    assert_eq!(
        row_words(&rt, 0, 1),
        [texts()("diff.problem.unknown-revision")]
    );
    assert!(found(&rt, &all::row_key(0, 2)).is_none());
    source.set(Ok(sides("a\n", "b\n")));
    until(&mut rt, &view, "src/a.ts -/1");
    assert_eq!(row_words(&rt, 0, 1)[1], "a");

    *source.files.lock().unwrap() = Some(Vec::new());
    let (rt, view, _) = open_all(&source, &key);
    assert_eq!(view.summary(), "");
    assert_eq!(
        label(&rt, all::SAYS).as_deref(),
        Some("There are no changed files.")
    );
}

/// GT-144: a file with very many changes is folded until the person opens it, and stays open when it is read again; the
/// files after the first 500 are counted.
#[test]
fn g49_gt144_a_large_file_and_a_long_list() {
    let source = Fake::new("", "");
    let large = "x\n".repeat(1_501);
    let keys: Vec<DiffKey> = (0..502)
        .map(|at| DiffKey::working(format!("src/{at}.ts")))
        .collect();
    let new = |at: usize| if at == 0 { large.as_str() } else { "b\n" };
    let files: Vec<_> = keys
        .iter()
        .enumerate()
        .map(|(at, key)| (key, "a\n", new(at)))
        .collect();
    source.with_files(&files);
    let (mut rt, view, _) = open_all(&source, &keys[0]);
    assert!(
        view.summary()
            .starts_with("src/0.ts -/1 folded, src/1.ts -/1,")
    );
    assert_eq!(
        label(&rt, "git-all-diffs-more").as_deref(),
        Some("2 more files are not shown here")
    );
    assert_eq!(
        label(&rt, "git-all-diffs-count").as_deref(),
        Some("502 files, 500 differences")
    );
    click(&mut rt, &all::file_key("src/0.ts"));
    assert!(view.summary().starts_with("src/0.ts -/1, "));
    let changed = sides("a\n", &"y\n".repeat(1_501));
    let mut other = source.other_sides.lock().unwrap();
    other.insert("src/0.ts".into(), changed);
    drop(other);
    source.changes.file("src/0.ts");
    wait_until(&mut rt, "the file again", |rt| {
        row_words(rt, 0, 1).last().is_some_and(|word| word == "y")
    });
    assert!(view.summary().starts_with("src/0.ts -/1, "));
}

/// G5, GT-144: Split Chunks into Smaller Parts gives the lines of every file their flags, for the tabs that open next too; a
/// tab of another list has no such button.
#[test]
fn g49_g5_the_lines_of_every_file_have_flags() {
    let (source, commit, keys) = two_files_of_a_commit();
    let (mut rt, view, _) = open_all(&source, &keys[0]);
    run(&mut rt, BY_LINES);
    assert!(source.by_lines());
    click_in(&mut rt, (1, 1), &line_key(0, 0));
    assert_eq!(
        checks(&commit),
        [Some(Check::Checked), Some(Check::Partial)]
    );
    assert_eq!(view.summary(), "src/one.ts -/2, src/two.ts 1/2");
    assert!(element(&rt, all::ROOT).focused);

    let keys = a_list(&source);
    let (rt, _, _) = open_all(&source, &keys[0]);
    assert!(found(&rt, BY_LINES).is_none());
}

//! The tab of a difference (GIT-3, step 5) without the application (docs/decisions/0052, "how to test a
//! view"): a source of the test instead of git and the documents, a host of views of the test, the view in a
//! window of the test. In the tests of the application, not of the plugin: the test macro of GPUI quits the
//! application, which Clippy forbids in a plugin (`crates/builtin/clippy.toml`).

use std::{
    cell::RefCell,
    collections::HashMap,
    future::Future,
    pin::Pin,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    task::{Context as TaskContext, Poll, Waker},
};

use gpui_kit::{
    AnyView, Context, Entity, IntoElement, Render, TestAppContext, VisualTestContext, Window,
    component::diff::{DiffFile, DiffFileStatus, DiffLinePosition, DiffMode, DiffSide},
    px, size,
    test::TestWindowExt as _,
};
use webcyclone_plugin_api::{BoxFuture, errors::ApiError, texts::Message};
use webcyclone_view_api::{NativeView, NativeViews, ViewHost, testing::TestViewHost};

use webcyclone_builtin_git::commit::{Change, Check, Commit, Kind};
use webcyclone_builtin_git::diff::{
    Changes, Content, DiffKey, DiffSource, DiffTabs, Difference, Problem, Revert, Side, Sides,
    commands::{
        COLLAPSE_UNCHANGED, DIFF, JUMP_TO_SOURCE, NEXT_DIFFERENCE, NEXT_FILE, PREVIOUS_DIFFERENCE,
        PREVIOUS_FILE, REVERT_DIFFERENCE, TOGGLE_DIFF_LAYOUT,
    },
};
use webcyclone_builtin_git::views::{DiffView, add_with};

const PATH: &str = "src/a.ts";

/// A gate that a reading waits at until the test opens it.
#[derive(Default)]
struct Gate {
    open: bool,
    wakers: Vec<Waker>,
}

/// The source of the test: the sides it is given, the readings and the reverts it was asked for.
struct Fake {
    changes: Arc<Changes>,
    sides: Mutex<Result<Sides, Problem>>,
    gate: Arc<Mutex<Gate>>,
    reads: AtomicUsize,
    reverts: Mutex<Vec<(String, Option<u32>, Revert)>>,
    line: Mutex<Option<usize>>,
    split: AtomicBool,
    /// UI-28: the list of the tab, the sides of other files of it, the tabs, the jumps, the folding, the commit.
    files: Mutex<Option<Vec<DiffKey>>>,
    other_sides: Mutex<HashMap<String, Sides>>,
    tabs: Mutex<Option<Arc<DiffTabs>>>,
    jumps: Mutex<Vec<(DiffKey, usize)>>,
    collapsed: AtomicBool,
    commit: Mutex<Option<Arc<Commit>>>,
}

impl Fake {
    fn new(old: &str, new: &str) -> Arc<Self> {
        Arc::new(Self {
            changes: Changes::new(),
            sides: Mutex::new(Ok(sides(old, new))),
            gate: Arc::new(Mutex::new(Gate {
                open: true,
                wakers: Vec::new(),
            })),
            reads: AtomicUsize::new(0),
            reverts: Mutex::default(),
            line: Mutex::default(),
            split: AtomicBool::new(true),
            files: Mutex::default(),
            other_sides: Mutex::default(),
            tabs: Mutex::default(),
            jumps: Mutex::default(),
            collapsed: AtomicBool::new(true),
            commit: Mutex::default(),
        })
    }

    /// The list of the tab: `old` and `new` of every file, the first one also the sides of [`PATH`].
    fn with_files(self: &Arc<Self>, files: &[(&DiffKey, &str, &str)]) {
        let mut other = self.other_sides.lock().unwrap();
        for (key, old, new) in files {
            let mut sides = sides(old, new);
            sides.old.path = key.path.clone();
            sides.new.path = key.path.clone();
            other.insert(key.path.clone(), sides);
        }
        *self.files.lock().unwrap() = Some(files.iter().map(|(key, ..)| (*key).clone()).collect());
    }

    fn set(&self, sides: Result<Sides, Problem>) {
        *self.sides.lock().unwrap() = sides;
    }

    fn close(&self) {
        self.gate.lock().unwrap().open = false;
    }

    fn open(&self) {
        let mut gate = self.gate.lock().unwrap();
        gate.open = true;
        for waker in gate.wakers.drain(..) {
            waker.wake();
        }
    }
}

struct Opened(Arc<Mutex<Gate>>);

impl Future for Opened {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<()> {
        let mut gate = self.0.lock().unwrap();
        match gate.open {
            true => Poll::Ready(()),
            false => {
                gate.wakers.push(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

impl DiffSource for Fake {
    fn read(&self, key: &DiffKey) -> BoxFuture<'static, Result<Sides, Problem>> {
        let gate = Opened(self.gate.clone());
        let other = self.other_sides.lock().unwrap().get(&key.path).cloned();
        let sides = match other {
            Some(sides) => Ok(sides),
            None => self.sides.lock().unwrap().clone(),
        };
        self.reads.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            gate.await;
            sides
        })
    }

    fn changes(&self) -> &Arc<Changes> {
        &self.changes
    }

    fn revert(
        &self,
        path: &str,
        version: Option<u32>,
        revert: Revert,
    ) -> BoxFuture<'static, Result<(), ApiError>> {
        self.reverts
            .lock()
            .unwrap()
            .push((path.to_owned(), version, revert));
        Box::pin(std::future::ready(Ok(())))
    }

    fn take_line(&self, _: &DiffKey) -> Option<usize> {
        self.line.lock().unwrap().take()
    }

    fn split(&self) -> bool {
        self.split.load(Ordering::SeqCst)
    }

    fn set_split(&self, split: bool) {
        self.split.store(split, Ordering::SeqCst);
    }

    fn commit(&self) -> Option<Arc<Commit>> {
        self.commit.lock().unwrap().clone()
    }

    fn files(&self, _: &DiffKey) -> BoxFuture<'static, Option<Vec<DiffKey>>> {
        Box::pin(std::future::ready(self.files.lock().unwrap().clone()))
    }

    fn tabs(&self) -> Option<Arc<DiffTabs>> {
        self.tabs.lock().unwrap().clone()
    }

    fn jump(&self, key: &DiffKey, line: usize) -> BoxFuture<'static, Result<(), ApiError>> {
        self.jumps.lock().unwrap().push((key.clone(), line));
        Box::pin(std::future::ready(Ok(())))
    }

    fn collapsed(&self) -> bool {
        self.collapsed.load(Ordering::SeqCst)
    }

    fn set_collapsed(&self, collapsed: bool) {
        self.collapsed.store(collapsed, Ordering::SeqCst);
    }
}

fn side(label: &str, text: &str) -> Side {
    Side::bytes(PATH, Message::new(label), text.as_bytes())
}

fn sides(old: &str, new: &str) -> Sides {
    Sides {
        old: side("diff.side.head", old),
        new: side("diff.side.working", new),
        version: Some(3),
        language: "typescript".into(),
        untracked: false,
    }
}

struct Holder(AnyView);

impl Render for Holder {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0.clone()
    }
}

/// The texts of the resources of the plugin: its tables and their lines `name = "text"`.
fn host() -> Rc<TestViewHost> {
    let mut table = String::new();
    let mut texts = Vec::new();
    for line in include_str!("../../../../builtin/git/locales/en.toml").lines() {
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'))
        {
            table = name.to_owned();
        } else if let Some((name, text)) = line.split_once(" = \"") {
            let text = text.strip_suffix('"').unwrap_or(text).replace("\\\"", "\"");
            texts.push((format!("{table}.{name}"), text));
        }
    }
    let texts: Vec<(&str, &str)> = texts
        .iter()
        .map(|(key, text)| (key.as_str(), text.as_str()))
        .collect();
    TestViewHost::new(&texts)
}

/// The tab of `key` in a window of the test, as the core makes it.
fn open<'a>(
    source: Arc<Fake>,
    key: &DiffKey,
    cx: &'a mut TestAppContext,
) -> (NativeView, Entity<DiffView>, &'a mut VisualTestContext) {
    open_with(source, key, host(), cx)
}

/// The same with a host of views that the test keeps: it writes down the commands that the view runs.
fn open_with<'a>(
    source: Arc<Fake>,
    key: &DiffKey,
    host: Rc<TestViewHost>,
    cx: &'a mut TestAppContext,
) -> (NativeView, Entity<DiffView>, &'a mut VisualTestContext) {
    cx.update(gpui_kit::init);
    let mut views = NativeViews::new();
    add_with(&mut views, source);
    let factory = views.factory(DIFF).unwrap().clone();
    let made = Rc::new(RefCell::new(None));
    let keep = made.clone();
    let host: Rc<dyn ViewHost> = host;
    let key = key.encode();
    let (_, window) = cx.add_window_view(|window, cx| {
        let view = factory(&key, &host, window, cx);
        let shown = view.view().clone();
        *keep.borrow_mut() = Some(view);
        Holder(shown)
    });
    window.simulate_resize(size(px(1000.), px(600.)));
    let view = made.borrow_mut().take().unwrap();
    let entity: Entity<DiffView> = view.view().clone().downcast().unwrap();
    (view, entity, window)
}

fn run(view: &NativeView, command: &str, window: &mut VisualTestContext) {
    let found = view.commands().iter().find(|(id, _)| id == command);
    let (_, act) = found.expect(command).clone();
    window
        .update(|window, cx| act(Vec::new(), window, cx))
        .unwrap();
    window.run_until_parked();
}

fn numbered(count: usize) -> String {
    (1..=count)
        .map(|line| format!("const line{line} = {line};\n"))
        .collect()
}

/// GIT-3, AR-4: the tab is there at once and says that it compares; the main thread draws frames while the
/// sides are read; the difference comes when they are. The title names the file and the sides.
#[gpui_kit::test]
fn ar4_git3_the_tab_is_there_before_the_sides_are_read(cx: &mut TestAppContext) {
    let source = Fake::new("a\nb\nc\n", "a\nB\nc\nd\n");
    source.close();
    let (view, diff, window) = open(source.clone(), &DiffKey::working(PATH), cx);
    for _ in 0..3 {
        window.update(|window, cx| window.render_frame(cx));
        window.run_until_parked();
    }
    window.update(|_, cx| {
        let diff = diff.read(cx);
        assert!(diff.is_loading(), "{}", diff.summary(cx));
        assert_eq!(view.title_text(cx), "a.ts: HEAD vs Working Tree");
    });
    source.open();
    window.run_until_parked();
    window.update(|_, cx| {
        let diff = diff.read(cx);
        assert!(!diff.is_loading(), "{}", diff.summary(cx));
        let compared = diff.compared().expect("compared");
        assert_eq!(compared.difference.groups().len(), 2);
        assert_eq!(diff.state().read(cx).files().len(), 1);
        assert_eq!(diff.state().read(cx).files()[0].language(), "typescript");
        assert_eq!(diff.state().read(cx).mode(), DiffMode::Split);
    });
    assert_eq!(source.reads.load(Ordering::SeqCst), 1);
}

/// GIT-3: the next and the previous difference go round the groups, the layout switches and is remembered for
/// the tabs that open next, the current group is reverted with the version of the document it was read with.
#[gpui_kit::test]
fn git3_the_commands_of_the_tab(cx: &mut TestAppContext) {
    let source = Fake::new(
        "1\n2\n3\n4\n5\n6\n7\n8\n9\n",
        "1\nTWO\n3\n4\nFIVE\n6\n7\n8\nNINE\n",
    );
    let (view, diff, window) = open(source.clone(), &DiffKey::working(PATH), cx);
    window.run_until_parked();
    let current = |window: &mut VisualTestContext| window.update(|_, cx| diff.read(cx).current());
    assert_eq!(current(window), None);
    for expected in [0, 1, 2, 0] {
        run(&view, NEXT_DIFFERENCE, window);
        assert_eq!(current(window), Some(expected), "next, round");
    }
    for expected in [2, 1] {
        run(&view, PREVIOUS_DIFFERENCE, window);
        assert_eq!(current(window), Some(expected), "previous, round");
    }

    run(&view, TOGGLE_DIFF_LAYOUT, window);
    window.update(|_, cx| assert_eq!(diff.read(cx).state().read(cx).mode(), DiffMode::Unified));
    assert!(!source.split.load(Ordering::SeqCst), "remembered");
    run(&view, TOGGLE_DIFF_LAYOUT, window);
    window.update(|_, cx| assert_eq!(diff.read(cx).state().read(cx).mode(), DiffMode::Split));

    run(&view, REVERT_DIFFERENCE, window);
    let reverts = source.reverts.lock().unwrap().clone();
    // The current group, the second one.
    let expected = Revert {
        lines: 4..5,
        text: "5\n".into(),
        on: Some("1\nTWO\n3\n4\nFIVE\n6\n7\n8\nNINE\n".as_bytes().into()),
    };
    assert_eq!(reverts, [(PATH.to_owned(), Some(3), expected)]);
}

/// GIT-3, UI-4: every group of the working file has its revert marker in the lane of the markers; a click on
/// one makes its group the current one and runs Revert Difference as a command of the registry, as Find
/// Action does.
#[gpui_kit::test]
fn git3_ui4_the_marker_of_a_group_reverts_it_through_the_registry(cx: &mut TestAppContext) {
    let source = Fake::new("1\n2\n3\n4\n5\n6\n", "1\nTWO\n3\n4\n5\nSIX\n");
    let host = host();
    let (_, diff, window) = open_with(source.clone(), &DiffKey::working(PATH), host.clone(), cx);
    window.run_until_parked();
    window.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find(("diff-group", 0usize)).is_some(),
            "the marker of the first group"
        );
        window.click(("diff-group", 1usize), cx);
    });
    window.run_until_parked();
    assert_eq!(host.take_ran(), [REVERT_DIFFERENCE]);
    window.update(|_, cx| assert_eq!(diff.read(cx).current(), Some(1)));
}

/// GIT-3: a difference of two revisions has nothing to revert (a tab of a commit reverts since UI-28:
/// `ui28_a_tab_of_a_commit_has_the_flag_and_the_arrow_between_the_numbers`).
#[gpui_kit::test]
fn git3_only_the_working_file_is_reverted(cx: &mut TestAppContext) {
    let source = Fake::new("a\n", "b\n");
    let (view, _, window) = open(source.clone(), &DiffKey::staged(PATH), cx);
    window.run_until_parked();
    run(&view, REVERT_DIFFERENCE, window);
    assert!(source.reverts.lock().unwrap().is_empty());
}

/// GIT-3: a change of a side reads the sides again; a reading that a newer change makes stale is dropped,
/// and the same texts again change nothing on the screen.
#[gpui_kit::test]
fn git3_a_change_reads_again_and_a_stale_reading_is_dropped(cx: &mut TestAppContext) {
    let source = Fake::new("a\n", "b\n");
    let (_, diff, window) = open(source.clone(), &DiffKey::working(PATH), cx);
    window.run_until_parked();
    let applied = |window: &mut VisualTestContext| window.update(|_, cx| diff.read(cx).applied());
    assert_eq!(applied(window), 1);

    // Another file of the project: nothing.
    source.changes.file("src/other.ts");
    window.run_until_parked();
    assert_eq!(source.reads.load(Ordering::SeqCst), 1);

    // A reading waits; a newer change comes meanwhile: the first one is never shown.
    source.close();
    source.set(Ok(sides("a\n", "stale\n")));
    source.changes.file(PATH);
    window.run_until_parked();
    source.set(Ok(sides("a\n", "c\nd\n")));
    source.changes.file(PATH);
    window.run_until_parked();
    source.open();
    window.run_until_parked();
    assert_eq!(source.reads.load(Ordering::SeqCst), 3);
    window.update(|_, cx| {
        let diff = diff.read(cx);
        let new = &diff.compared().unwrap().sides.new;
        assert_eq!(new.content, Content::Bytes(b"c\nd\n".as_slice().into()));
        assert_eq!(diff.applied(), 2, "the stale reading was not shown");
        assert_eq!(diff.readings(), 2);
    });

    // The same texts with another version: nothing new on the screen, the version is the new one.
    source.set(Ok(Sides {
        version: Some(9),
        ..sides("a\n", "c\nd\n")
    }));
    source.changes.everything();
    window.run_until_parked();
    window.update(|_, cx| {
        let diff = diff.read(cx);
        assert_eq!(diff.applied(), 2);
        assert_eq!(diff.compared().unwrap().sides.version, Some(9));
    });
}

/// GIT-3: the tab keeps its place when the sides change: the view of gpui-kit goes to the top with new files,
/// the tab brings it back to the line that was at the top.
#[gpui_kit::test]
fn git3_the_place_is_kept_when_the_sides_change(cx: &mut TestAppContext) {
    let old = numbered(400);
    let new = old.replacen("const line3 = 3;", "const line3 = 30;", 1);
    let source = Fake::new(&old, &new);
    let (_, diff, window) = open(source.clone(), &DiffKey::working(PATH), cx);
    window.run_until_parked();
    // Every line shown, then down to line 200.
    let state = window.update(|_, cx| diff.read(cx).state().clone());
    window.update(|_, cx| {
        state.update(cx, |state, cx| {
            state.expand_unchanged(cx);
            state.scroll_to_line(DiffLinePosition::new(PATH, DiffSide::Modified, 200), cx);
        });
    });
    for _ in 0..3 {
        window.update(|window, cx| window.render_frame(cx));
    }
    let top = |window: &mut VisualTestContext| window.update(|_, cx| diff.read(cx).top_line());
    assert_eq!(top(window).map(|top| top.line()), Some(200));

    // A change far below: the place stays.
    source.set(Ok(sides(
        &old,
        &new.replacen("line390 = 390", "line390 = 0", 1),
    )));
    source.changes.file(PATH);
    window.run_until_parked();
    for _ in 0..3 {
        window.update(|window, cx| window.render_frame(cx));
    }
    window.update(|_, cx| {
        assert_eq!(
            diff.read(cx).compared().unwrap().difference.groups().len(),
            2
        )
    });
    assert_eq!(top(window).map(|top| top.line()), Some(200));
}

/// GIT-3: "Show Diff" at a line of the editor goes to the group there.
#[gpui_kit::test]
fn git3_show_diff_at_a_line_goes_to_its_group(cx: &mut TestAppContext) {
    let source = Fake::new("1\n2\n3\n4\n5\n6\n", "1\nTWO\n3\n4\n5\nSIX\n");
    *source.line.lock().unwrap() = Some(5);
    let (_, diff, window) = open(source.clone(), &DiffKey::working(PATH), cx);
    window.run_until_parked();
    window.update(|_, cx| assert_eq!(diff.read(cx).current(), Some(1)));
}

/// GIT-3: what is not a difference of text is said: no repository, a binary file, the same texts, a file that
/// cannot be read; a new, a deleted, an untracked and a renamed file are said in the bar.
#[gpui_kit::test]
fn git3_what_is_not_a_difference_of_text_is_said(cx: &mut TestAppContext) {
    let source = Fake::new("a\n", "a\n");
    let (_, diff, window) = open(source.clone(), &DiffKey::working(PATH), cx);
    let shown = |window: &mut VisualTestContext| {
        window.run_until_parked();
        window.update(|window, cx| {
            window.render_frame(cx);
            diff.read(cx).summary(cx)
        })
    };
    assert!(
        shown(window).ends_with("Unchanged -/0"),
        "{}",
        shown(window)
    );
    let binary = Sides {
        new: Side::new(PATH, Message::new("diff.side.working"), Content::Binary),
        ..sides("a\n", "")
    };
    for (sides, expected) in [
        (Err(Problem::NoRepository), "NoRepository"),
        (
            Err(Problem::Unreadable("denied".into())),
            "Unreadable(\"denied\")",
        ),
        (Ok(binary), "Modified -/0"),
    ] {
        source.set(sides);
        source.changes.file(PATH);
        assert!(shown(window).ends_with(expected), "{}", shown(window));
    }
    let absent = Side::new(PATH, Message::new("diff.side.head"), Content::Absent);
    let untracked = Sides {
        old: absent.clone(),
        untracked: true,
        ..sides("", "new\n")
    };
    source.set(Ok(untracked));
    source.changes.file(PATH);
    assert!(shown(window).ends_with("Added -/1"), "{}", shown(window));
    let renamed = Sides {
        old: Side::bytes("src/old.ts", Message::new("diff.side.head"), b"a\n"),
        ..sides("", "a\n")
    };
    source.set(Ok(renamed));
    source.changes.file(PATH);
    assert!(shown(window).ends_with("Renamed -/0"), "{}", shown(window));
}

/// GIT-3: the patches the plugin writes are read by gpui-kit as they are meant: the lines, the line breaks,
/// the file without a line break at its end, an added, a deleted, a renamed and a binary file, a path in
/// Cyrillic.
#[test]
fn git3_the_patches_are_read_by_gpui_kit() {
    let parsed = |old: Side, new: Side| {
        let patch = Difference::new(old, new).patch();
        let mut files =
            DiffFile::parse(&patch).unwrap_or_else(|error| panic!("{patch}: {error:?}"));
        assert_eq!(files.len(), 1, "{patch}");
        files.remove(0)
    };
    let text = |path: &str, text: &str| Side::bytes(path, Message::new("side"), text.as_bytes());
    let absent = |path: &str| Side::new(path, Message::new("side"), Content::Absent);

    let crlf = parsed(
        text("a.ts", "a\r\nb\r\nc\r\n"),
        text("a.ts", "a\r\nB\r\nc\r\nd"),
    );
    assert_eq!((crlf.additions(), crlf.deletions()), (2, 1));
    assert_eq!(crlf.status(), DiffFileStatus::Modified);
    let ending = parsed(text("a.ts", "same\n"), text("a.ts", "same\r\n"));
    assert!(ending.has_changes());
    assert_eq!((ending.additions(), ending.deletions()), (1, 1));

    let added = parsed(absent("new.ts"), text("new.ts", "x\ny\n"));
    assert_eq!(added.status(), DiffFileStatus::Added);
    assert_eq!(added.additions(), 2);
    let deleted = parsed(text("old.ts", "x\n"), absent("old.ts"));
    assert_eq!(deleted.status(), DiffFileStatus::Deleted);
    let renamed = parsed(text("src/old.ts", "a\nb\n"), text("src/new.ts", "a\nB\n"));
    assert_eq!(renamed.status(), DiffFileStatus::Renamed);
    assert_eq!(renamed.path().as_str(), "src/new.ts");
    assert_eq!(
        renamed.original_path().map(|path| path.as_str()),
        Some("src/old.ts")
    );
    let binary = parsed(
        Side::bytes("logo.png", Message::new("side"), b"PNG\0"),
        Side::new("logo.png", Message::new("side"), Content::Binary),
    );
    assert!(binary.is_binary());
    let cyrillic = parsed(
        text("src/привет мир.ts", "мир\n"),
        text("src/привет мир.ts", "Мир\n"),
    );
    assert_eq!(cyrillic.path().as_str(), "src/привет мир.ts");
    assert_eq!((cyrillic.additions(), cyrillic.deletions()), (1, 1));
    let quoted = parsed(text("src/a \"b\".ts", "a\n"), text("src/a \"b\".ts", "b\n"));
    assert_eq!(quoted.path().as_str(), "src/a \"b\".ts");
    let empty = parsed(text("e.ts", ""), text("e.ts", "one\n"));
    assert_eq!(empty.additions(), 1);
}

/// The memory of this process, in MiB, as `ps` says it.
fn resident() -> f64 {
    let output = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .unwrap();
    let kib: f64 = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .unwrap();
    kib / 1024.
}

/// Functions of ten lines: what a big TypeScript file looks like.
fn typescript(lines: usize) -> String {
    let functions = (0..lines.div_ceil(10)).map(|n| {
        format!(
            "export function f{n}(a: number): number {{\n  const b = a * {n};\n  // компонент {n}\n  if (b > 10) {{\n    return b - 1;\n  }}\n  const c = `t${{b}}`;\n  return b + c.length;\n}}\n\n"
        )
    });
    functions.collect()
}

/// GIT-3, question 5 of docs/decisions/0050: a file of 100 thousand lines is above the threshold, its patch has
/// the groups with three lines around them, and its tab — compared, parsed, highlighted, drawn — takes the
/// process up by less than [`LIMIT`] MiB. The whole file in the patch took 0.4–0.9 GiB in the probe of step 1;
/// what this test measures is in docs/plans/stage-3/report-step-5.md.
#[gpui_kit::test]
fn git3_a_file_of_100_thousand_lines_keeps_the_memory_down(cx: &mut TestAppContext) {
    /// MiB.
    const LIMIT: f64 = 80.;
    let old = typescript(100_000);
    let mut new = String::with_capacity(old.len());
    for (number, line) in old.split_inclusive('\n').enumerate() {
        match number % 1000 == 500 {
            true => new.push_str("  return 0; // изменено\n"),
            false => new.push_str(line),
        }
    }
    let before = resident();
    let source = Fake::new(&old, &new);
    drop((old, new));
    let (_, diff, window) = open(source, &DiffKey::working(PATH), cx);
    for _ in 0..3 {
        window.run_until_parked();
        window.update(|window, cx| window.render_frame(cx));
    }
    window.run_until_parked();
    let after = resident();
    let (whole, groups, rows) = window.update(|_, cx| {
        let diff = diff.read(cx);
        let difference = &diff.compared().unwrap().difference;
        (
            difference.is_whole_in_the_patch(),
            difference.groups().len(),
            difference.patch().lines().count(),
        )
    });
    assert!(!whole, "above the threshold");
    assert_eq!(groups, 100);
    // The headers, then for each group its header, three lines before, the old line, the new one, three after.
    assert_eq!(rows, 3 + 100 * (1 + 3 + 2 + 3), "the lines of the patch");
    println!("100 thousand lines: {before:.0} → {after:.0} MiB");
    assert!(
        after - before < LIMIT,
        "the tab took {:.0} MiB, at most {LIMIT}",
        after - before
    );
}

/// UI-28: the files of a list, the second one shown: [`PATH`] between two others.
fn a_list(source: &Arc<Fake>) -> [DiffKey; 3] {
    let keys = [
        DiffKey::working("src/before.ts"),
        DiffKey::working(PATH),
        DiffKey::working("src/after.ts"),
    ];
    source.with_files(&[
        (&keys[0], "x\n", "y\n"),
        (&keys[1], "1\n2\n3\n4\n5\n6\n", "ONE\n2\n3\n4\n5\nSIX\n"),
        (&keys[2], "p\nq\n", "P\nq\nR\n"),
    ]);
    keys
}

fn found(
    window: &mut VisualTestContext,
    id: &'static str,
) -> Option<gpui_kit::test::ElementSnapshot> {
    window.update(|window, cx| {
        window.render_frame(cx);
        window.try_find(id)
    })
}

/// UI-28: the bar of the reference, left to right: the previous and the next difference, Jump to Source, the previous
/// file, the count of the files, the next file, Collapse Unchanged Fragments; at the right the count of the differences
/// and the two layouts, the shown one marked. A toolbar for a reader of the screen, each button named by its command.
#[gpui_kit::test]
fn ui28_the_bar_is_the_one_of_the_reference(cx: &mut TestAppContext) {
    let source = Fake::new("", "");
    let keys = a_list(&source);
    let (_, _, window) = open(source.clone(), &keys[1], cx);
    window.run_until_parked();
    let order = [
        "git.previous-difference-place",
        "git.next-difference-place",
        "git.diff-jump-to-source-place",
        "git.diff-previous-file-place",
        "diff-files",
        "git.diff-next-file-place",
        "git.diff-collapse-unchanged-place",
        "diff-differences",
        "git.toggle-diff-layout-place",
        "diff-unified-place",
    ];
    let shown: Vec<_> = order
        .iter()
        .map(|id| found(window, id).unwrap_or_else(|| panic!("{id}")))
        .collect();
    let lefts: Vec<f32> = shown
        .iter()
        .map(|element| f32::from(element.bounds().left()))
        .collect();
    assert!(
        lefts.windows(2).all(|pair| pair[0] < pair[1]),
        "left to right: {lefts:?}"
    );
    let labels: Vec<_> = shown.iter().map(|element| element.label()).collect();
    assert_eq!(
        labels,
        [
            Some("Previous Difference"),
            Some("Next Difference"),
            Some("Jump to Source"),
            Some("Compare Previous File"),
            Some("2/3 files"),
            Some("Compare Next File"),
            Some("Collapse Unchanged Fragments"),
            Some("2 differences"),
            Some("Side by Side"),
            Some("Unified"),
        ]
    );
    let toolbar = found(window, "diff-toolbar").unwrap();
    assert_eq!(toolbar.role(), Some(gpui_kit::Role::Toolbar));
    assert_eq!(toolbar.label(), Some("Difference"));
    // The layout shown and the folding are marked.
    let split = found(window, "git.toggle-diff-layout").unwrap();
    assert_eq!(split.checked(), Some(true));
    assert_eq!(
        found(window, "diff-unified").unwrap().checked(),
        Some(false)
    );
    let collapse = found(window, "git.diff-collapse-unchanged").unwrap();
    assert_eq!(collapse.checked(), Some(true));
    // At the right: the differences in the half of the bar at the right.
    let width = window.update(|window, _| f32::from(window.viewport_size().width));
    assert!(lefts[7] > width / 2., "{lefts:?} of {width}");
    assert!(lefts[6] < width / 2., "{lefts:?} of {width}");
}

/// UI-28: a list of one file says "1 file" and has no previous or next file; a file that left the list says how many
/// files it has and goes nowhere; a difference of one file has no arrows and no count of files.
#[gpui_kit::test]
fn ui28_the_count_of_the_files(cx: &mut TestAppContext) {
    let source = Fake::new("a\n", "b\n");
    let key = DiffKey::working(PATH);
    *source.files.lock().unwrap() = Some(vec![key.clone()]);
    let (_, diff, window) = open(source.clone(), &key, cx);
    window.run_until_parked();
    assert_eq!(found(window, "diff-files").unwrap().label(), Some("1 file"));
    for id in ["git.diff-previous-file", "git.diff-next-file"] {
        assert_eq!(found(window, id).unwrap().disabled(), Some(true), "{id}");
    }
    window.update(|_, cx| {
        assert!(diff.read(cx).summary(cx).contains(" file 1/1 "));
    });

    let others = vec![DiffKey::working("src/x.ts"), DiffKey::working("src/y.ts")];
    *source.files.lock().unwrap() = Some(others);
    let (_, _, window) = open(source.clone(), &key, cx);
    window.run_until_parked();
    assert_eq!(
        found(window, "diff-files").unwrap().label(),
        Some("2 files")
    );
    assert_eq!(
        found(window, "git.diff-next-file").unwrap().disabled(),
        Some(true)
    );

    *source.files.lock().unwrap() = None;
    let (_, diff, window) = open(source.clone(), &key, cx);
    window.run_until_parked();
    for id in [
        "diff-files",
        "git.diff-previous-file-place",
        "git.diff-next-file-place",
    ] {
        assert!(found(window, id).is_none(), "{id}");
    }
    window.update(|_, cx| assert!(!diff.read(cx).summary(cx).contains(" file ")));
}

/// UI-28, decision 62 of the plan of step 6b: the previous and the next file of the list in the same tab — its title
/// and its sides follow, the buttons of the ends are off, and the tab says that it has a file before or after the
/// shown one in its key context, which the conditions of Compare Previous File and Compare Next File ask for.
#[gpui_kit::test]
fn ui28_the_files_of_the_list_in_the_same_tab(cx: &mut TestAppContext) {
    let source = Fake::new("", "");
    let keys = a_list(&source);
    let (view, diff, window) = open(source.clone(), &keys[1], cx);
    window.run_until_parked();
    let context = |window: &mut VisualTestContext| {
        window.update(|window, cx| {
            let focus = gpui_kit::Focusable::focus_handle(diff.read(cx).state().read(cx), cx);
            window.focus(&focus, cx);
            window.render_frame(cx);
            let stack = window.context_stack();
            let has = |key: &str| stack.iter().any(|context| context.contains(key));
            (has("git-diff-previous-file"), has("git-diff-next-file"))
        })
    };
    assert_eq!(context(window), (true, true));

    run(&view, NEXT_FILE, window);
    window.update(|_, cx| {
        assert_eq!(diff.read(cx).key(), &keys[2]);
        assert_eq!(view.title_text(cx), "after.ts: HEAD vs Working Tree");
        let groups = diff.read(cx).compared().unwrap().difference.groups().len();
        assert_eq!(groups, 2, "the sides of after.ts");
    });
    assert_eq!(context(window), (true, false));
    assert_eq!(
        found(window, "git.diff-next-file").unwrap().disabled(),
        Some(true)
    );
    run(&view, NEXT_FILE, window);
    window.update(|_, cx| assert_eq!(diff.read(cx).key(), &keys[2], "the end"));

    run(&view, PREVIOUS_FILE, window);
    run(&view, PREVIOUS_FILE, window);
    window.update(|_, cx| assert_eq!(diff.read(cx).key(), &keys[0]));
    assert_eq!(context(window), (false, true));
    assert_eq!(
        found(window, "git.diff-previous-file").unwrap().disabled(),
        Some(true)
    );
    assert_eq!(
        found(window, "diff-files").unwrap().label(),
        Some("1/3 files")
    );
}

/// UI-27 with UI-28 (docs/decisions/0153): a file of a tab of the window Commit that leaves the list — its last change
/// reverted, rolled back, committed — leaves the tab where it is, saying how many files the list has; the next file is
/// the one that took its place, the previous one the file before that place.
#[gpui_kit::test]
fn ui27_after_the_file_left_the_list_the_tab_goes_on_from_its_place(cx: &mut TestAppContext) {
    let keys = [
        DiffKey::for_commit("src/before.ts"),
        DiffKey::for_commit(PATH),
        DiffKey::for_commit("src/after.ts"),
    ];
    let commit = Commit::new();
    let source = Fake::new("", "");
    *source.commit.lock().unwrap() = Some(commit.clone());
    for forward in [false, true] {
        source.with_files(&[
            (&keys[0], "x\n", "y\n"),
            (&keys[1], "1\n", "ONE\n"),
            (&keys[2], "p\n", "P\n"),
        ]);
        let (view, diff, window) = open(source.clone(), &keys[1], cx);
        window.run_until_parked();
        assert_eq!(
            found(window, "diff-files").unwrap().label(),
            Some("2/3 files")
        );
        // The window Commit lists the two others now: its state changed, and the tab reads its list again.
        *source.files.lock().unwrap() = Some(vec![keys[0].clone(), keys[2].clone()]);
        commit.set_message(format!("the list changed {forward}"));
        window.run_until_parked();
        assert_eq!(
            found(window, "diff-files").unwrap().label(),
            Some("2 files")
        );
        window.update(|_, cx| assert_eq!(diff.read(cx).key(), &keys[1], "the tab stays"));
        for id in ["git.diff-previous-file", "git.diff-next-file"] {
            assert_ne!(found(window, id).unwrap().disabled(), Some(true), "{id}");
        }
        let (command, then) = match forward {
            true => (NEXT_FILE, &keys[2]),
            false => (PREVIOUS_FILE, &keys[0]),
        };
        run(&view, command, window);
        window.update(|_, cx| assert_eq!(diff.read(cx).key(), then, "{command}"));
    }
}

/// UI-28, as the reference does it: Next Difference at the last difference of a file of a list says that once more goes
/// to the next file, and once more goes to its first difference; Previous Difference at the first one goes to the last
/// difference of the file before. A tab of one file goes round, as before (GIT-3).
#[gpui_kit::test]
fn ui28_next_difference_goes_to_the_next_file_when_pressed_again(cx: &mut TestAppContext) {
    let source = Fake::new("", "");
    let keys = a_list(&source);
    let (view, diff, window) = open(source.clone(), &keys[1], cx);
    window.run_until_parked();
    let at = |window: &mut VisualTestContext| {
        window.update(|_, cx| {
            let diff = diff.read(cx);
            (
                diff.key().path.clone(),
                diff.current(),
                diff.hint().map(|hint| hint.to_string()),
            )
        })
    };
    run(&view, NEXT_DIFFERENCE, window);
    run(&view, NEXT_DIFFERENCE, window);
    assert_eq!(at(window), (PATH.to_owned(), Some(1), None));
    run(&view, NEXT_DIFFERENCE, window);
    assert_eq!(
        at(window),
        (
            PATH.to_owned(),
            Some(1),
            Some("Press again to go to the next file".to_owned())
        )
    );
    assert!(found(window, "diff-hint").is_some(), "the bar says it");
    run(&view, NEXT_DIFFERENCE, window);
    assert_eq!(at(window), ("src/after.ts".to_owned(), Some(0), None));

    run(&view, PREVIOUS_DIFFERENCE, window);
    assert_eq!(
        at(window),
        (
            "src/after.ts".to_owned(),
            Some(0),
            Some("Press again to go to the previous file".to_owned())
        )
    );
    run(&view, PREVIOUS_DIFFERENCE, window);
    assert_eq!(at(window), (PATH.to_owned(), Some(1), None), "its last one");

    // A step that stays in the file forgets the first press: at the end again, the next press only says it again.
    run(&view, NEXT_DIFFERENCE, window);
    run(&view, PREVIOUS_DIFFERENCE, window);
    run(&view, NEXT_DIFFERENCE, window);
    assert_eq!(at(window), (PATH.to_owned(), Some(1), None), "forgotten");
    run(&view, NEXT_DIFFERENCE, window);
    assert_eq!(at(window).0, PATH, "pressed once at the end");
    assert!(at(window).2.is_some());
}

/// UI-28: what each side is, above it: at the left a lock, the revision and the name of the file — a new file says so
/// there; at the right the current version, or a revision with a lock.
#[gpui_kit::test]
fn ui28_the_headers_of_the_sides(cx: &mut TestAppContext) {
    let source = Fake::new("a\n", "b\n");
    let (_, _, window) = open(source.clone(), &DiffKey::working(PATH), cx);
    window.run_until_parked();
    let old = found(window, "diff-header-old").unwrap();
    let new = found(window, "diff-header-new").unwrap();
    assert_eq!(old.role(), Some(gpui_kit::Role::Heading));
    assert_eq!(old.label(), Some("HEAD %{revision}, read-only, src/a.ts"));
    assert_eq!(new.label(), Some("Current version"));
    assert!(
        old.bounds().right() <= new.bounds().left() + px(1.),
        "side by side"
    );

    let mut added = sides("", "b\n");
    added.old.content = Content::Absent;
    source.set(Ok(added));
    let (_, _, window) = open(source.clone(), &DiffKey::staged(PATH), cx);
    window.run_until_parked();
    let new = found(window, "diff-header-new").unwrap();
    assert_eq!(new.label(), Some("Working Tree, read-only"));
    let old = found(window, "diff-header-old").unwrap();
    assert_eq!(
        old.label(),
        Some("HEAD %{revision}, read-only, src/a.ts, New file")
    );
}

/// UI-28: in a tab of a commit the header of the current version has the flag of the whole file, in three states as
/// its flag in the window Commit, and agrees with the flags of the groups; the bar says how many differences are in the
/// commit: "2 differences, 1 included".
#[gpui_kit::test]
fn ui28_the_flag_of_the_whole_file_and_the_count_of_the_included(cx: &mut TestAppContext) {
    let commit = Commit::new();
    commit.set_changes(vec![Change {
        path: PATH.into(),
        in_project: PATH.into(),
        kind: Kind::Modified,
    }]);
    let source = Fake::new("1\n2\n3\n4\n5\n6\n", "ONE\n2\n3\n4\n5\nSIX\n");
    *source.commit.lock().unwrap() = Some(commit.clone());
    let (_, diff, window) = open(source.clone(), &DiffKey::for_commit(PATH), cx);
    window.run_until_parked();
    let flag = |window: &mut VisualTestContext| {
        let flag = found(window, "diff-header-new")
            .and_then(|_| window.update(|window, _| window.try_find(("diff-file-flag", 0usize))));
        let flag = flag.expect("the flag of the file");
        (flag.checked(), flag.indeterminate())
    };
    let in_the_tree = || {
        let mut state = commit.lock();
        let rows = state.rows();
        let row = rows.rows.iter().find(|row| row.id == "file:src/a.ts");
        row.map(|row| row.check)
    };
    let differences = |window: &mut VisualTestContext| {
        found(window, "diff-differences").and_then(|element| element.label().map(str::to_owned))
    };
    assert_eq!(flag(window).0, Some(true));
    assert_eq!(
        differences(window).as_deref(),
        Some("2 differences, 2 included")
    );

    window.update(|window, cx| window.click(("diff-choose", 1usize), cx));
    window.run_until_parked();
    assert_eq!(in_the_tree(), Some(Check::Partial));
    assert_eq!(flag(window).1, Some(true), "partly");
    assert_eq!(
        differences(window).as_deref(),
        Some("2 differences, 1 included")
    );

    // The flag of the file checks it whole, then leaves it out: the groups and the window Commit follow.
    window.update(|window, cx| window.click(("diff-file-flag", 0usize), cx));
    window.run_until_parked();
    assert_eq!(in_the_tree(), Some(Check::Checked));
    assert_eq!(
        window.update(|_, cx| diff.read(cx).chosen_groups()),
        Some(vec![true, true])
    );
    window.update(|window, cx| window.click(("diff-file-flag", 0usize), cx));
    window.run_until_parked();
    assert_eq!(in_the_tree(), Some(Check::Unchecked));
    assert_eq!(flag(window).0, Some(false));
    assert_eq!(
        differences(window).as_deref(),
        Some("2 differences, 0 included")
    );
    assert_eq!(
        window.update(|_, cx| diff.read(cx).chosen_groups()),
        Some(vec![false, false])
    );

    // The window Commit checks it again: the tab follows.
    commit.toggle("file:src/a.ts");
    window.run_until_parked();
    assert_eq!(flag(window).0, Some(true));
}

/// UI-28: the unchanged lines far from a change are folded by default; the button and the command show them all and
/// fold them again, and the tabs that open next do as the last switch chose.
#[gpui_kit::test]
fn ui28_collapse_unchanged_fragments(cx: &mut TestAppContext) {
    let old = numbered(30);
    let new = old.replace("const line15 = 15;", "const line15 = 0;");
    let source = Fake::new(&old, &new);
    let (view, diff, window) = open(source.clone(), &DiffKey::working(PATH), cx);
    window.run_until_parked();
    let rows = |window: &mut VisualTestContext| {
        window.update(|window, cx| {
            window.render_frame(cx);
            let line = |line: usize| DiffLinePosition::new(PATH, DiffSide::Modified, line);
            let _ = line;
            (
                diff.read(cx).is_collapsed(cx),
                diff.read(cx).state().read(cx).context_lines(),
            )
        })
    };
    assert_eq!(rows(window), (true, Some(3)));
    window.update(|_, cx| assert!(!diff.read(cx).summary(cx).contains(" whole ")));
    run(&view, COLLAPSE_UNCHANGED, window);
    assert_eq!(rows(window), (false, None));
    assert!(!source.collapsed.load(Ordering::SeqCst), "remembered");
    window.update(|_, cx| assert!(diff.read(cx).summary(cx).contains(" whole ")));
    assert_eq!(
        found(window, "git.diff-collapse-unchanged")
            .unwrap()
            .checked(),
        Some(false)
    );
    let (_, other, window) = open(source.clone(), &DiffKey::working(PATH), cx);
    window.run_until_parked();
    window.update(|_, cx| assert!(!other.read(cx).is_collapsed(cx), "the next tab"));
    source.collapsed.store(true, Ordering::SeqCst);
}

/// UI-28: Jump to Source goes to the first line of the current group on the new side, of the first one when the user
/// went to none; a file that is not on the new side, such as a deleted one, has nowhere to go and the button is off.
#[gpui_kit::test]
fn ui28_jump_to_source_goes_to_the_line_of_the_current_group(cx: &mut TestAppContext) {
    let source = Fake::new("1\n2\n3\n4\n5\n6\n", "ONE\n2\n3\n4\nnew\n5\nSIX\n");
    let key = DiffKey::working(PATH);
    let (view, _, window) = open(source.clone(), &key, cx);
    window.run_until_parked();
    run(&view, JUMP_TO_SOURCE, window);
    run(&view, NEXT_DIFFERENCE, window);
    run(&view, NEXT_DIFFERENCE, window);
    run(&view, JUMP_TO_SOURCE, window);
    assert_eq!(
        *source.jumps.lock().unwrap(),
        [(key.clone(), 0), (key.clone(), 4)]
    );
    assert_eq!(
        found(window, "git.diff-jump-to-source").unwrap().disabled(),
        None,
        "on"
    );

    let mut deleted = sides("a\n", "");
    deleted.new.content = Content::Absent;
    source.set(Ok(deleted));
    let (view, _, window) = open(source.clone(), &key, cx);
    window.run_until_parked();
    run(&view, JUMP_TO_SOURCE, window);
    assert_eq!(source.jumps.lock().unwrap().len(), 2, "nowhere to go");
    assert_eq!(
        found(window, "git.diff-jump-to-source").unwrap().disabled(),
        Some(true)
    );
}

/// UI-28: a tab that went to another file of its list comes back to the file it was opened with when the plugin opens
/// that file again (`DiffTabs`), and the plugin knows which file each tab shows.
#[gpui_kit::test]
fn ui28_a_tab_shows_the_file_the_plugin_opens_again(cx: &mut TestAppContext) {
    let source = Fake::new("", "");
    let keys = a_list(&source);
    let tabs = DiffTabs::new();
    *source.tabs.lock().unwrap() = Some(tabs.clone());
    let (view, diff, window) = open(source.clone(), &keys[1], cx);
    window.run_until_parked();
    run(&view, NEXT_FILE, window);
    assert_eq!(tabs.tab_for(&keys[2]), keys[1].encode(), "the tab shows it");
    assert_eq!(tabs.tab_for(&keys[1]), keys[1].encode());
    window.run_until_parked();
    window.update(|_, cx| {
        assert_eq!(diff.read(cx).key(), &keys[1]);
        assert_eq!(view.title_text(cx), "a.ts: HEAD vs Working Tree");
    });
    drop(view);
    window.update(|_, _| {});
}

/// The number of a line of a side as the view of gpui-kit draws it.
fn number(
    window: &mut VisualTestContext,
    side: &str,
    line: usize,
) -> gpui_kit::Bounds<gpui_kit::Pixels> {
    let wanted = format!("select {side} line {line}");
    window.update(|window, cx| {
        window.render_frame(cx);
        let mut found = (0..64usize)
            .flat_map(|ix| window.find_all(("line", ix)))
            .filter(|element| {
                element
                    .label()
                    .is_some_and(|label| label.to_lowercase() == wanted)
            });
        found.next().unwrap_or_else(|| panic!("{wanted}")).bounds()
    })
}

/// UI-28, decisions 63 and 64 of the plan of step 6b: the numbers of both sides are in the middle, and between them one
/// lane: in a tab of a commit the flag of the change at the left and its arrow at the right; a click on the arrow runs
/// Revert Difference through the registry, and the revert happens as in a tab of the working file — the change goes, and
/// its flag with it; the counts follow.
#[gpui_kit::test]
fn ui28_a_tab_of_a_commit_has_the_flag_and_the_arrow_between_the_numbers(cx: &mut TestAppContext) {
    let commit = Commit::new();
    commit.set_changes(vec![Change {
        path: PATH.into(),
        in_project: PATH.into(),
        kind: Kind::Modified,
    }]);
    let source = Fake::new("1\n2\n3\n4\n5\n6\n", "ONE\n2\n3\n4\n5\nSIX\n");
    *source.commit.lock().unwrap() = Some(commit.clone());
    let host = host();
    let (view, diff, window) =
        open_with(source.clone(), &DiffKey::for_commit(PATH), host.clone(), cx);
    window.run_until_parked();
    let bounds = |window: &mut VisualTestContext, id: (&'static str, usize)| {
        window.update(|window, cx| {
            window.render_frame(cx);
            window.find(id).bounds()
        })
    };
    let (old, new) = (number(window, "original", 1), number(window, "modified", 1));
    let (flag, arrow) = (
        bounds(window, ("diff-choose", 0)),
        bounds(window, ("diff-group", 0)),
    );
    assert!(old.right() <= flag.left(), "{old:?} {flag:?}");
    assert!(flag.right() <= arrow.left(), "{flag:?} {arrow:?}");
    assert!(arrow.right() <= new.left(), "{arrow:?} {new:?}");

    window.update(|window, cx| window.click(("diff-group", 1usize), cx));
    window.run_until_parked();
    assert_eq!(host.take_ran(), [REVERT_DIFFERENCE]);
    run(&view, REVERT_DIFFERENCE, window);
    let reverts = source.reverts.lock().unwrap().clone();
    assert_eq!(reverts.len(), 1, "the tab of a commit reverts");
    assert_eq!(reverts[0].2.lines, 5..6, "the second group");
    // The file without its second change: one group, one flag.
    source.set(Ok(sides("1\n2\n3\n4\n5\n6\n", "ONE\n2\n3\n4\n5\n6\n")));
    source.changes.everything();
    window.run_until_parked();
    window.update(|window, cx| {
        assert_eq!(diff.read(cx).chosen_groups(), Some(vec![true]));
        assert_eq!(diff.read(cx).differences_text(), "1 difference, 1 included");
        window.render_frame(cx);
        assert!(
            window.try_find(("diff-choose", 1usize)).is_none(),
            "its flag is gone"
        );
    });
}

/// UI-28: in a tab of the working file the lane between the numbers has the arrow only; the rows are as high as the
/// lines of the editor when the core says how high they are (docs/decisions/0141), else as gpui-kit has them.
#[gpui_kit::test]
fn ui28_the_arrow_between_the_numbers_and_the_rows_of_the_editor(cx: &mut TestAppContext) {
    let source = Fake::new("1\n2\n3\n", "1\nTWO\n3\n");
    let (_, _, window) = open(source.clone(), &DiffKey::working(PATH), cx);
    window.run_until_parked();
    let (old, new) = (number(window, "original", 2), number(window, "modified", 2));
    let arrow = window.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find(("diff-choose", 0usize)).is_none(),
            "no flag"
        );
        window.find(("diff-group", 0usize)).bounds()
    });
    assert!(
        old.right() <= arrow.left() && arrow.right() <= new.left(),
        "{old:?} {arrow:?} {new:?}"
    );
    let standard = old.size.height;

    cx.update(|cx| {
        let elements = webcyclone_view_api::elements::CoreElements::new(
            |_, size, _, _| gpui_kit::Styled::size(gpui_kit::div(), size).into_any_element(),
            |_, size, _| gpui_kit::Styled::size(gpui_kit::div(), size).into_any_element(),
            |_, _, _, _| None,
            |_, _, _| None,
        )
        .with_line_height(|_, _| Some(px(27.)));
        cx.set_global(elements);
    });
    let (_, _, window) = open(source.clone(), &DiffKey::working(PATH), cx);
    window.run_until_parked();
    let line = number(window, "original", 2);
    assert_eq!(line.size.height, px(27.));
    assert_ne!(standard, px(27.));
}

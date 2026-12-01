//! The tab of a difference (GIT-3, step 5) without the application (docs/decisions/0052, "how to test a
//! view"): a source of the test instead of git and the documents, a host of views of the test, the view in a
//! window of the test. In the tests of the application, not of the plugin: the test macro of GPUI quits the
//! application, which Clippy forbids in a plugin (`crates/builtin/clippy.toml`).

use std::{
    cell::RefCell,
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

use webcyclone_builtin_git::diff::{
    Changes, Content, DiffKey, DiffSource, Difference, Problem, Revert, Side, Sides,
    commands::{DIFF, NEXT_DIFFERENCE, PREVIOUS_DIFFERENCE, REVERT_DIFFERENCE, TOGGLE_DIFF_LAYOUT},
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
        })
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
    fn read(&self, _: &DiffKey) -> BoxFuture<'static, Result<Sides, Problem>> {
        let gate = Opened(self.gate.clone());
        let sides = self.sides.lock().unwrap().clone();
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

/// GIT-3: a difference of two revisions has nothing to revert, and a tab of the commit (step 6) neither.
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

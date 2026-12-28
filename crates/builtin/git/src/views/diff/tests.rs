//! The tab of a difference on Rune (RS-2, GIT-3, UI-27, UI-28), with a source of the test: what `main` checks of the
//! view of GPUI (`crates/app/tests/builtin/git/view.rs`), and what the rows of this one draw.

use std::{
    collections::HashMap,
    pin::Pin,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    task::{Context, Poll, Waker as TaskWaker},
};

use rune::{Key, Runtime};
use webcyclone_plugin_api::{BoxFuture, vcs::Annotation};

mod lines;

use super::*;
use crate::{
    commit::{Change as Changed, Kind},
    diff::{
        Change, Changes, Content, DiffTabs, Options, Revert, Side, Sides,
        commands::{HAS_NEXT_FILE, HAS_PREVIOUS_FILE},
    },
    review::{ReviewState, detail::Say, lines::Talk, server::Trouble},
    views::testing::{
        FakeHost, LINE, SIZE, Stage, a_while, click, digit, element, found, is_checked, is_off,
        label, pictures_in, press, run, settle, stage_of, wait_until,
    },
};

mod all_files;
mod of_pictures;
mod options;
mod talk;

const PATH: &str = "src/a.ts";

/// A gate that a reading waits at until the test opens it.
#[derive(Default)]
struct Gate {
    open: bool,
    wakers: Vec<TaskWaker>,
}

/// The source of the test: the sides it is given, the readings and the reverts it was asked for.
struct Fake {
    changes: Arc<Changes>,
    sides: Mutex<Result<Sides, Problem>>,
    gate: Arc<Mutex<Gate>>,
    reads: AtomicUsize,
    /// The files that were read and the ones that a tab of their own was asked for.
    read_files: Mutex<Vec<String>>,
    opened: Mutex<Vec<String>>,
    reverts: Mutex<Vec<(String, Option<u32>, Revert)>>,
    line: Mutex<Option<usize>>,
    split: AtomicBool,
    files: Mutex<Option<Vec<DiffKey>>>,
    other_sides: Mutex<HashMap<String, Sides>>,
    tabs: Mutex<Option<Arc<DiffTabs>>>,
    jumps: Mutex<Vec<(DiffKey, usize)>>,
    edits: Mutex<Vec<(DiffKey, usize)>>,
    /// Who changed the lines of the sides, whether they are shown, and what was asked about them.
    authors: Mutex<[Vec<Annotation>; 2]>,
    annotated: AtomicBool,
    asked: Mutex<Vec<String>>,
    /// Why a jump or a revert does not happen.
    refusal: Mutex<Option<ApiError>>,
    collapsed: AtomicBool,
    options: Mutex<Options>,
    by_lines: AtomicBool,
    commit: Mutex<Option<Arc<Commit>>>,
    /// What is said at the lines of reviews, what the person said, and why the server does not take it (G29).
    reviews: Mutex<Option<Arc<ReviewState>>>,
    said: Mutex<Vec<Say>>,
    refused: Mutex<Option<Trouble>>,
    /// Whether an agent reads the notes, and how many times it got them (L37).
    has_an_agent: AtomicBool,
    sent: AtomicUsize,
    /// What happens at the end of the next reading.
    at_the_end: Mutex<Option<Box<dyn FnOnce() + Send>>>,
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
            read_files: Mutex::default(),
            opened: Mutex::default(),
            reverts: Mutex::default(),
            line: Mutex::default(),
            split: AtomicBool::new(true),
            files: Mutex::default(),
            other_sides: Mutex::default(),
            tabs: Mutex::default(),
            jumps: Mutex::default(),
            edits: Mutex::default(),
            authors: Mutex::default(),
            annotated: AtomicBool::new(false),
            asked: Mutex::default(),
            refusal: Mutex::default(),
            collapsed: AtomicBool::new(true),
            options: Mutex::default(),
            by_lines: AtomicBool::new(false),
            commit: Mutex::default(),
            reviews: Mutex::default(),
            said: Mutex::default(),
            refused: Mutex::default(),
            has_an_agent: AtomicBool::new(false),
            sent: AtomicUsize::new(0),
            at_the_end: Mutex::default(),
        })
    }

    /// The list of the tab: `old` and `new` of every file.
    fn with_files(&self, files: &[(&DiffKey, &str, &str)]) {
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
        self.changes.file(PATH);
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

    fn answer(&self) -> BoxFuture<'static, Result<(), ApiError>> {
        let refusal = self.refusal.lock().unwrap().clone();
        Box::pin(std::future::ready(refusal.map_or(Ok(()), Err)))
    }
}

struct Opened(Arc<Mutex<Gate>>);

impl Future for Opened {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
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
        self.read_files.lock().unwrap().push(key.path.clone());
        let at_the_end = self.at_the_end.lock().unwrap().take();
        Box::pin(async move {
            gate.await;
            if let Some(at_the_end) = at_the_end {
                at_the_end();
            }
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
        let mut reverts = self.reverts.lock().unwrap();
        reverts.push((path.to_owned(), version, revert));
        self.answer()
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

    fn reviews(&self) -> Option<Arc<ReviewState>> {
        self.reviews.lock().unwrap().clone()
    }

    fn has_an_agent(&self) -> bool {
        self.has_an_agent.load(Ordering::SeqCst)
    }

    fn send_the_notes(&self) -> Result<(), ApiError> {
        self.sent.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn say(&self, _: &Talk, say: Say) -> BoxFuture<'static, Result<(), Trouble>> {
        self.said.lock().unwrap().push(say);
        let refused = self.refused.lock().unwrap().clone();
        Box::pin(std::future::ready(refused.map_or(Ok(()), Err)))
    }

    fn files(&self, _: &DiffKey) -> BoxFuture<'static, Option<Vec<DiffKey>>> {
        Box::pin(std::future::ready(self.files.lock().unwrap().clone()))
    }

    fn tabs(&self) -> Option<Arc<DiffTabs>> {
        self.tabs.lock().unwrap().clone()
    }

    fn jump(&self, key: &DiffKey, line: usize) -> BoxFuture<'static, Result<(), ApiError>> {
        self.jumps.lock().unwrap().push((key.clone(), line));
        self.answer()
    }

    fn edit(&self, key: &DiffKey, line: usize) -> BoxFuture<'static, Result<(), ApiError>> {
        self.edits.lock().unwrap().push((key.clone(), line));
        self.answer()
    }

    fn open_one(&self, key: &DiffKey) -> Result<(), ApiError> {
        self.opened.lock().unwrap().push(key.path.clone());
        Ok(())
    }

    fn collapsed(&self) -> bool {
        self.collapsed.load(Ordering::SeqCst)
    }

    fn set_collapsed(&self, collapsed: bool) {
        self.collapsed.store(collapsed, Ordering::SeqCst);
    }

    fn annotated(&self) -> bool {
        self.annotated.load(Ordering::SeqCst)
    }

    fn set_annotated(&self, annotated: bool) {
        self.annotated.store(annotated, Ordering::SeqCst);
    }

    fn annotations(
        &self,
        _: &DiffKey,
    ) -> BoxFuture<'static, Result<[Vec<Annotation>; 2], ApiError>> {
        let authors = self.authors.lock().unwrap().clone();
        Box::pin(std::future::ready(Ok(authors)))
    }

    fn show_commit(&self, _: &DiffKey, revision: &str) -> BoxFuture<'static, Result<(), ApiError>> {
        self.asked.lock().unwrap().push(format!("show {revision}"));
        self.answer()
    }

    fn annotate_before(
        &self,
        _: &DiffKey,
        revision: &str,
    ) -> BoxFuture<'static, Result<(), ApiError>> {
        self.asked
            .lock()
            .unwrap()
            .push(format!("before {revision}"));
        self.answer()
    }

    fn options(&self) -> Options {
        self.options.lock().unwrap().clone()
    }

    fn by_lines(&self) -> bool {
        self.by_lines.load(Ordering::SeqCst)
    }

    fn set_by_lines(&self, by_lines: bool) {
        self.by_lines.store(by_lines, Ordering::SeqCst);
    }
}

fn side(label: &str, text: &str) -> Side {
    Side::bytes(PATH, Message::new(label), text.as_bytes())
}

fn sides(old: &str, new: &str) -> Sides {
    Sides {
        old: side("diff.side.index", old),
        new: side("diff.side.working", new),
        version: Some(3),
        language: "typescript".into(),
        untracked: false,
    }
}

/// The tab of a key on the stage, with its sides and the list of the files read.
fn open(source: &Arc<Fake>, key: &DiffKey) -> (Runtime<Stage>, Rc<DiffView>, Rc<FakeHost>) {
    open_in(source, key, false)
}

/// The same in a light or in a dark theme.
fn open_in(
    source: &Arc<Fake>,
    key: &DiffKey,
    dark: bool,
) -> (Runtime<Stage>, Rc<DiffView>, Rc<FakeHost>) {
    let view = Rc::new(DiffView::new(key.encode(), key.clone(), source.clone()));
    let (mut rt, host) = stage_of(view.clone(), SIZE, dark);
    if source.gate.lock().unwrap().open {
        read(&mut rt, &view, 1);
        // The list has a thread of its own, which may be later than the sides.
        let files = source.files.lock().unwrap().clone();
        wait_until(&mut rt, "the list of the files", |_| {
            view.core.inner.borrow().files == files
        });
    }
    (rt, view, host)
}

/// Waits for so many readings, the list of the files and the colors that come after them.
fn read(rt: &mut Runtime<Stage>, view: &Rc<DiffView>, readings: usize) {
    wait_until(rt, &format!("{readings} readings"), |_| {
        let done = view.readings() >= readings && !view.is_reading();
        let data = view.core.shared.data();
        done && data.read.is_none() && data.files.is_none() && data.dress.is_none()
    });
    let view = view.clone();
    wait_until(rt, "the list of the files and the colors", |_| {
        let inner = view.core.inner.borrow();
        let is_dressed = inner.groups().is_empty() || Rc::strong_count(&inner.dress) > 0;
        is_dressed && inner.seen == view.core.shared.generation()
    });
}

fn current(view: &DiffView) -> Option<usize> {
    view.core.inner.borrow().current
}

fn key_of(view: &DiffView) -> DiffKey {
    view.core.inner.borrow().key.clone()
}

fn groups(view: &DiffView) -> usize {
    view.core.inner.borrow().groups().len()
}

fn numbered(count: usize) -> String {
    (1..=count)
        .map(|line| format!("const line{line} = {line};\n"))
        .collect()
}

/// The texts of a column in sight, from the top: the code of `code-old`, `code-new` or `code`.
fn code(rt: &Runtime<Stage>, column: &str) -> Vec<(f32, String)> {
    let column = format!("diff-{column}/");
    let elements = rt.elements().into_iter();
    let mut lines: Vec<(f32, String)> = elements
        .filter(|element| element.path.contains(&column))
        .filter_map(|element| Some((element.rect[1], element.text?)))
        .collect();
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    lines
}

/// What Copy puts on the clipboard: the clipboard of the test, never the one of the system.
fn copied(rt: &mut Runtime<Stage>) -> String {
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let mods = rune::Mods {
        cmd: true,
        ..Default::default()
    };
    let key = Key::Command('c');
    rt.key(rune::KeyEvent { key, mods });
    settle(rt, 2);
    clipboard.text().expect("the copied text").to_string()
}

fn words(lines: &[(f32, String)]) -> Vec<&str> {
    lines.iter().map(|(_, text)| text.as_str()).collect()
}

/// GIT-3, AR-4: the tab is there at once and says that it compares; the main thread draws frames while the sides are
/// read; the difference comes when they are. The title names the file and the sides.
#[test]
fn rs2_ar4_git3_the_tab_is_there_before_the_sides_are_read() {
    let source = Fake::new("a\nb\nc\n", "a\nB\nc\nd\n");
    source.close();
    let (mut rt, view, _) = open(&source, &DiffKey::working(PATH));
    a_while(&mut rt);
    assert!(view.is_reading());
    assert_eq!(view.title(), "a.ts: HEAD vs Working Tree");
    assert_eq!(
        label(&rt, "diff-message").as_deref(),
        Some("Comparing\u{2026}")
    );
    source.open();
    read(&mut rt, &view, 1);
    assert_eq!(groups(&view), 2);
    assert!(found(&rt, "diff-message").is_none());
    assert_eq!(
        view.summary(),
        format!("{} split Modified -/2", DiffKey::working(PATH).encode())
    );
    assert_eq!(source.reads.load(Ordering::SeqCst), 1);
}

/// RS-2: in two columns a changed line and the one that takes its place are side by side, a line that only one side has
/// leaves a place on the other, and both numbers are between the columns.
#[test]
fn rs2_git3_two_columns() {
    let source = Fake::new("a\nb\nc\ne\n", "a\nB\nB2\nc\ne\n");
    let (rt, _, _) = open(&source, &DiffKey::working(PATH));
    let (old, new) = (code(&rt, "code-old"), code(&rt, "code-new"));
    assert_eq!(words(&old), ["a", "b", "c", "e"]);
    assert_eq!(words(&new), ["a", "B", "B2", "c", "e"]);
    assert_eq!(old[1].0, new[1].0, "side by side");
    assert_eq!(old[2].0, new[3].0, "c is beside c, after the empty place");
    assert_eq!(new[1].0 - new[0].0, LINE);
    let numbers = code(&rt, "numbers");
    let rows: Vec<f32> = new.iter().map(|(y, _)| *y).collect();
    let of_row = |row: usize| {
        let row = numbers.iter().filter(|(y, _)| *y == rows[row]);
        let row = row.map(|(_, text)| text.as_str());
        row.filter(|text| *text != "+").collect::<Vec<_>>()
    };
    assert_eq!(of_row(1), ["2", "2"]);
    assert_eq!(of_row(2), ["3"], "only the new side has the line");
    assert_eq!(of_row(3), ["3", "4"]);
    let (left, right) = (
        element(&rt, "diff-code-old").rect,
        element(&rt, "diff-code-new").rect,
    );
    let middle = element(&rt, "diff-numbers").rect;
    assert!(
        left[0] < middle[0] && middle[0] < right[0],
        "{left:?} {middle:?} {right:?}"
    );
}

/// RS-2: in one column the lines that go are above the lines that come.
#[test]
fn rs2_git3_one_column() {
    let source = Fake::new("a\nb\nc\n", "a\nB\nB2\nc\n");
    source.set_split(false);
    let (rt, view, _) = open(&source, &DiffKey::working(PATH));
    assert_eq!(words(&code(&rt, "code")), ["a", "b", "B", "B2", "c"]);
    assert!(code(&rt, "code-old").is_empty());
    let numbers = element(&rt, "diff-numbers").rect;
    assert!(numbers[0] < element(&rt, "diff-code").rect[0]);
    assert!(view.summary().contains(" unified "));
}

/// RS-2: the changed lines have the color of their side behind them, their changed words a stronger one, and the tokens
/// have the colors of the editor.
#[test]
fn rs2_git3_the_changed_words_and_the_colors_of_the_code() {
    let source = Fake::new("let a = 1;\nsame 2\n", "let bc = 1;\nsame 2\n");
    let (mut rt, view, _) = open(&source, &DiffKey::working(PATH));
    let shown = view.clone();
    wait_until(&mut rt, "the changed words", |_| {
        let dress = shown.core.inner.borrow().dress.clone();
        !dress.words(true, 0, 0).is_empty()
    });
    let dress = view.core.inner.borrow().dress.clone();
    assert_eq!(dress.words(true, 0, 0), std::slice::from_ref(&(4..5)));
    assert_eq!(dress.words(false, 0, 0), std::slice::from_ref(&(4..6)));
    let look = &Look::standard(false);
    let drawing = |old: bool, line: usize| {
        let inner = view.core.inner.borrow();
        let compared = inner.compared().unwrap();
        let text = if old { &compared.old } else { &compared.new };
        dress.kinds(old, text.range(line)).collect::<Vec<_>>()
    };
    assert_eq!(
        drawing(true, 0),
        [(8..9, 1)],
        "the digit, by the bytes of its line"
    );
    assert_eq!(drawing(false, 1), [(5..6, 1)]);
    let word = look.color(webcyclone_plugin_api::themes::ColorRole::Success);
    let spans = draw::spans(
        11,
        &[(9..10, digit()), (0..5, look.text())],
        std::slice::from_ref(&(4..6)),
        word,
    );
    let pieces = spans.iter();
    let pieces: Vec<_> = pieces
        .map(|span| (span.start..span.end, span.color, span.bg))
        .collect();
    assert_eq!(
        pieces,
        [
            (0..4, Some(look.text()), None),
            (4..5, Some(look.text()), Some(word)),
            (5..6, None, Some(word)),
            (9..10, Some(digit()), None)
        ],
        "apart, a word over the edge of a token"
    );
    // The colors of a line are the ones of the palette, by the number of the kind; a kind it does not have has none.
    let compared = view.core.inner.borrow().compared().unwrap().clone();
    let bytes = compared.old.range(0);
    assert_eq!(
        draw::colors(&dress, true, bytes.clone(), &[look.text(), digit()]),
        [(8..9, digit())]
    );
    assert!(draw::colors(&dress, true, bytes, &[look.text()]).is_empty());
}

/// UI-28, RS-2: the unchanged lines far from a change are folded by default; a press on the band shows the lines of that
/// fold; the button and the command show them all and fold them again, and the tabs that open next do as the last
/// switch chose.
#[test]
fn rs2_ui28_collapse_unchanged_fragments() {
    let old = numbered(30);
    let new = old.replace("const line15 = 15;", "const line15 = 0;");
    let source = Fake::new(&old, &new);
    let (mut rt, view, _) = open(&source, &DiffKey::working(PATH));
    let lines = |rt: &Runtime<Stage>| {
        let lines = code(rt, "code-new");
        lines.into_iter().map(|(_, line)| line).collect::<Vec<_>>()
    };
    assert_eq!(
        lines(&rt).first().map(String::as_str),
        Some("const line12 = 12;")
    );
    assert_eq!(lines(&rt).len(), 7, "{:?}", lines(&rt));
    assert!(!view.summary().contains(" whole "));
    assert_eq!(
        label(&rt, &fold_key(0)).as_deref(),
        Some("11 unchanged lines")
    );
    assert_eq!(
        label(&rt, &fold_key(8)).as_deref(),
        Some("12 unchanged lines")
    );

    click(&mut rt, &fold_key(0));
    assert_eq!(
        lines(&rt)[..12],
        (1..=12)
            .map(|n| format!("const line{n} = {n};"))
            .collect::<Vec<_>>()[..]
    );
    assert_eq!(
        view.core.inner.borrow().rows.count(),
        19,
        "the other fold stays"
    );
    assert_eq!(
        is_checked(&rt, COLLAPSE_UNCHANGED).as_deref(),
        Some("checked")
    );

    run(&mut rt, COLLAPSE_UNCHANGED);
    assert_eq!(view.core.inner.borrow().rows.count(), 30);
    assert!(!source.collapsed(), "remembered");
    assert!(view.summary().contains(" whole "));
    assert_eq!(
        is_checked(&rt, COLLAPSE_UNCHANGED).as_deref(),
        Some("unchecked")
    );
    let (_, other, _) = open(&source, &DiffKey::working(PATH));
    assert!(other.summary().contains(" whole "), "the next tab");
    run(&mut rt, COLLAPSE_UNCHANGED);
    assert_eq!(
        view.core.inner.borrow().rows.count(),
        9,
        "both folds are back"
    );
}

/// GIT-3: the next and the previous difference go round the groups, the layout switches and is remembered for the tabs
/// that open next, the current group is reverted with the version of the document it was read with.
#[test]
fn rs2_git3_the_commands_of_the_tab() {
    let new = "1\nTWO\n3\n4\nFIVE\n6\n7\n8\nNINE\n";
    let source = Fake::new("1\n2\n3\n4\n5\n6\n7\n8\n9\n", new);
    let (mut rt, view, _) = open(&source, &DiffKey::working(PATH));
    assert_eq!(current(&view), None);
    for expected in [0, 1, 2, 0] {
        run(&mut rt, NEXT_DIFFERENCE);
        assert_eq!(current(&view), Some(expected), "next, round");
    }
    for expected in [2, 1] {
        run(&mut rt, PREVIOUS_DIFFERENCE);
        assert_eq!(current(&view), Some(expected), "previous, round");
    }

    run(&mut rt, TOGGLE_DIFF_LAYOUT);
    assert!(found(&rt, "diff-code").is_some() && found(&rt, "diff-code-old").is_none());
    assert!(!source.split(), "remembered");
    run(&mut rt, TOGGLE_DIFF_LAYOUT);
    assert!(found(&rt, "diff-code").is_none() && found(&rt, "diff-code-old").is_some());
    assert!(source.split());

    run(&mut rt, REVERT_DIFFERENCE);
    let reverts = source.reverts.lock().unwrap().clone();
    // The current group, the second one.
    let expected = Revert {
        lines: 4..5,
        text: "5\n".into(),
        on: Some(new.as_bytes().into()),
    };
    assert_eq!(reverts, [(PATH.to_owned(), Some(3), expected)]);
    let refused = rt.state.view.run("git.commit-window", Vec::new());
    assert!(refused.is_err(), "a command of another view");
}

/// GIT-3, UI-4: every group of the working file has its arrow in the lane; a press on one makes its group the current
/// one and runs Revert Difference as a command of the registry, as Find Action does.
#[test]
fn rs2_git3_ui4_the_arrow_of_a_group_reverts_it_through_the_registry() {
    let source = Fake::new("1\n2\n3\n4\n5\n6\n", "1\nTWO\n3\n4\n5\nSIX\n");
    let (mut rt, view, host) = open(&source, &DiffKey::working(PATH));
    assert_eq!(
        label(&rt, &group_key(0)).as_deref(),
        Some("Revert this change")
    );
    click(&mut rt, &group_key(1));
    assert_eq!(host.take_ran(), [REVERT_DIFFERENCE]);
    assert_eq!(current(&view), Some(1));
    // The numbers of the line of the group are at both sides of the arrow.
    let arrow = element(&rt, &group_key(1)).rect;
    let numbers = element(&rt, "diff-numbers").rect;
    assert!(numbers[0] + 10. < arrow[0] && arrow[0] + arrow[2] + 10. < numbers[0] + numbers[2]);
}

/// GIT-3: a difference of two revisions has nothing to revert: no arrows, and the command does nothing. The group the
/// person went to is marked instead.
#[test]
fn rs2_git3_only_the_working_file_is_reverted() {
    let source = Fake::new("a\n", "b\n");
    let (mut rt, _, _) = open(&source, &DiffKey::staged(PATH));
    assert!(found(&rt, &group_key(0)).is_none());
    run(&mut rt, REVERT_DIFFERENCE);
    a_while(&mut rt);
    assert!(source.reverts.lock().unwrap().is_empty());
    run(&mut rt, NEXT_DIFFERENCE);
    let mark = element(&rt, &group_key(0));
    assert_ne!(mark.role, "button");
}

/// GIT-3: why a revert or a jump did not happen is said in the bar; the next one takes the note away.
#[test]
fn rs2_git3_a_failure_is_said_in_the_bar() {
    let source = Fake::new("a\n", "b\n");
    let (mut rt, _, _) = open(&source, &DiffKey::working(PATH));
    let refusal = webcyclone_view_api::not_open("the document");
    let reason = refusal.message.clone();
    *source.refusal.lock().unwrap() = Some(refusal);
    run(&mut rt, REVERT_DIFFERENCE);
    wait_until(&mut rt, "the note of the revert", |rt| {
        found(rt, "diff-note").is_some()
    });
    let note = label(&rt, "diff-note").unwrap();
    assert!(note.contains(&reason) && note != reason, "{note}");
    *source.refusal.lock().unwrap() = None;
    run(&mut rt, JUMP_TO_SOURCE);
    wait_until(&mut rt, "no note", |rt| found(rt, "diff-note").is_none());
}

/// GIT-3: a change of a side reads the sides again; a reading that a newer change makes stale is dropped, and the same
/// texts again change nothing on the screen.
#[test]
fn rs2_git3_a_change_reads_again_and_a_stale_reading_is_dropped() {
    let source = Fake::new("a\n", "b\n");
    let (mut rt, view, _) = open(&source, &DiffKey::working(PATH));
    assert_eq!(view.applied(), 1);

    // Another file of the project: nothing.
    source.changes.file("src/other.ts");
    a_while(&mut rt);
    assert_eq!(source.reads.load(Ordering::SeqCst), 1);

    // A reading waits; a newer change comes meanwhile: the first one is never shown.
    source.close();
    source.set(Ok(sides("a\n", "stale\n")));
    wait_until(&mut rt, "the second reading", |_| {
        source.reads.load(Ordering::SeqCst) == 2
    });
    source.set(Ok(sides("a\n", "c\nd\n")));
    wait_until(&mut rt, "the third reading", |_| {
        source.reads.load(Ordering::SeqCst) == 3
    });
    source.open();
    read(&mut rt, &view, 2);
    assert_eq!(words(&code(&rt, "code-new")), ["c", "d"]);
    assert_eq!(view.applied(), 2, "the stale reading was not shown");
    assert_eq!(view.readings(), 2);

    // The same texts with another version: nothing new on the screen, the version is the new one.
    source.set(Ok(Sides {
        version: Some(9),
        ..sides("a\n", "c\nd\n")
    }));
    read(&mut rt, &view, 3);
    assert_eq!(view.applied(), 2);
    let inner = view.core.inner.borrow();
    assert_eq!(inner.compared().unwrap().sides.version, Some(9));
}

/// GIT-3: the tab keeps its place when the sides change, when the layout does and when folds open above it.
#[test]
fn rs2_git3_the_place_is_kept() {
    let old = numbered(400);
    let new = old.replacen("const line3 = 3;", "const line3 = 30;", 1);
    let source = Fake::new(&old, &new);
    source.set_collapsed(false);
    let (mut rt, view, _) = open(&source, &DiffKey::working(PATH));
    view.core.scroll_by(199. * LINE + 5.);
    settle(&mut rt, 3);
    let top = |rt: &Runtime<Stage>| {
        let body = element(rt, BODY).rect[1];
        let lines = code(rt, "code-new");
        let shown = lines.iter().find(|(y, _)| y + LINE > body).unwrap();
        (shown.1.clone(), (shown.0 - body).round())
    };
    // The text of a line is a little below the top of its row.
    let place = top(&rt);
    assert_eq!(place.0, "const line200 = 200;");

    // A line more above, and a change far below: the place stays.
    let changed = new.replacen("const line3 = 30;", "const line3 = 30;\nadded", 1);
    let changed = changed.replacen("line390 = 390", "line390 = 0", 1);
    source.set(Ok(sides(&old, &changed)));
    read(&mut rt, &view, 2);
    assert_eq!(groups(&view), 2);
    settle(&mut rt, 3);
    assert_eq!(top(&rt), place);

    // One column: the changed line takes two rows above, the place stays.
    source.set(Ok(sides(&old, &new)));
    read(&mut rt, &view, 3);
    run(&mut rt, TOGGLE_DIFF_LAYOUT);
    settle(&mut rt, 3);
    let body = element(&rt, BODY).rect[1];
    let lines = code(&rt, "code");
    let shown = lines.iter().find(|(y, _)| y + LINE > body).unwrap();
    assert_eq!((shown.1.clone(), (shown.0 - body).round()), place);
}

/// GIT-3: the keys of the arrows and of the pages scroll the tab, and stop at its ends.
#[test]
fn rs2_git3_the_keys_scroll() {
    let text = numbered(200);
    let source = Fake::new(&text, &text.replacen("line1 = 1", "line1 = 0", 1));
    source.set_collapsed(false);
    let (mut rt, _, _) = open(&source, &DiffKey::working(PATH));
    click(&mut rt, ROOT);
    let offset = |rt: &Runtime<Stage>| rt.scroll_offset_f64(BODY).unwrap().1 as f32;
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Down);
    assert_eq!(offset(&rt), 2. * LINE);
    press(&mut rt, Key::Up);
    assert_eq!(offset(&rt), LINE);
    let page = element(&rt, BODY).rect[3];
    press(&mut rt, Key::PageDown);
    assert_eq!(
        offset(&rt),
        page,
        "a page, with a line of the last one in sight"
    );
    press(&mut rt, Key::End);
    assert_eq!(offset(&rt), 200. * LINE - page);
    press(&mut rt, Key::PageUp);
    assert_eq!(offset(&rt), 201. * LINE - 2. * page);
    press(&mut rt, Key::Home);
    assert_eq!(offset(&rt), 0.);
    press(&mut rt, Key::Up);
    assert_eq!(offset(&rt), 0.);
}

/// RS-2: a wheel to a side moves the code of both sides together, no further than the longest line, and the numbers stay.
#[test]
fn rs2_git3_the_wheel_moves_the_code_to_a_side() {
    let long = "x".repeat(400);
    let source = Fake::new(&format!("{long}\nb\n"), &format!("{long}\nc\n"));
    let (mut rt, view, _) = open(&source, &DiffKey::working(PATH));
    let left =
        |rt: &Runtime<Stage>, column: &str| rt.presented(&format!("diff-{column}")).unwrap().0[0];
    let before = ["code-old", "code-new", "numbers"].map(|column| left(&rt, column));
    let (x, y) = rt.find("diff-code-old").unwrap();
    rt.wheel_xy(x.min(200.), y, -120., 0.);
    settle(&mut rt, 30);
    assert_eq!(view.core.together.across.get(), [-120., 0.]);
    let after = ["code-old", "code-new", "numbers"].map(|column| left(&rt, column));
    assert_eq!(after, [before[0] - 120., before[1] - 120., before[2]]);
    rt.wheel_xy(x.min(200.), y, -100_000., 0.);
    settle(&mut rt, 30);
    let most = -view.core.together.across.get()[0];
    // The new side is the narrower one: it ends at the edge of the view.
    let column = SIZE.0 - before[1];
    let width = element(&rt, "diff-code-old").rect[2];
    assert!(
        (most - (width - column)).abs() < 1.,
        "{most} of {width} in {column}"
    );
    rt.wheel_xy(x.min(200.), y, 100_000., 0.);
    settle(&mut rt, 30);
    assert_eq!(view.core.together.across.get(), [0., 0.]);
}

/// Where the thumb under a side is; `None`: the code of the side is in sight whole.
fn across_thumb(rt: &Runtime<Stage>, old: bool) -> Option<[f32; 4]> {
    let path = format!("{}/thumb", across::bar_key(old));
    let mut elements = rt.elements().into_iter();
    let thumb = elements.find(|element| element.path.ends_with(&path))?;
    (thumb.rect[2] > 0.).then_some(thumb.rect)
}

/// E18, GT-140: each side has a bar at the lower edge of its code; they go together with the code, whichever is dragged, and
/// a press beside a thumb brings it there. Without a long line there is none.
#[test]
fn e18_gt140_each_side_has_a_bar_and_they_go_together() {
    let long = "x".repeat(400);
    let source = Fake::new(&format!("{long}\nb\n"), &format!("{long}\nc\n"));
    let (mut rt, view, _) = open(&source, &DiffKey::working(PATH));
    settle(&mut rt, 3);
    let thumbs = |rt: &Runtime<Stage>| {
        [true, false].map(|old| across_thumb(rt, old).expect("the code goes on to the right"))
    };
    let body = element(&rt, BODY).rect;
    let before = thumbs(&rt);
    let numbers = element(&rt, "diff-numbers").rect;
    assert!(before[0][0] < numbers[0] && before[1][0] >= numbers[0] + numbers[2] - 1.);
    for thumb in before {
        let bottom = body[1] + body[3];
        assert!(thumb[1] + thumb[3] <= bottom && thumb[1] > bottom - 20.);
    }
    let [x, y, width, height] = before[1];
    let (x, y) = (x + width / 2., y + height / 2.);
    rt.pointer_down(x, y);
    settle(&mut rt, 1);
    assert_eq!(
        view.core.together.across.get(),
        [0., 0.],
        "a press on the thumb moves nothing"
    );
    rt.pointer_move(x + 40., y);
    rt.pointer_up(x + 40., y);
    settle(&mut rt, 30);
    let moved = thumbs(&rt);
    assert!((moved[1][0] - before[1][0] - 40.).abs() < 1., "{moved:?}");
    assert!(moved[0][0] > before[0][0] + 20., "both go: {moved:?}");
    let shown = -view.core.together.across.get()[0];
    assert!(shown > 40., "{shown}");
    // The wheel moves the thumbs too.
    rt.wheel_xy(200., body[1] + 10., 100_000., 0.);
    settle(&mut rt, 30);
    assert_eq!(thumbs(&rt), before);
    // The end of the track.
    let [left, ..] = before[1];
    let end = SIZE.0 - 3.;
    assert!(left + width < end);
    rt.pointer_down(end, y);
    rt.pointer_up(end, y);
    settle(&mut rt, 30);
    let most = view.core.across_most.get();
    assert_eq!(view.core.together.across.get(), [-most, 0.]);
    let short = Fake::new("a\n", "b\n");
    let (rt, ..) = open(&short, &DiffKey::working(PATH));
    assert_eq!([true, false].map(|old| across_thumb(&rt, old)), [None; 2]);
}

/// RS-2: a selection over the lines of a side is copied as the text of that side, without the numbers and the other
/// side, and with the lines of the folds it goes over.
#[test]
fn rs2_git3_the_lines_of_a_side_are_copied() {
    let old = numbered(20).replacen("line2 = 2", "line2 = two", 1);
    let new = numbered(20).replacen("line18 = 18", "line18 = 0", 1);
    let source = Fake::new(&old, &new);
    let (mut rt, _, _) = open(&source, &DiffKey::working(PATH));
    let elements = rt.elements();
    let line = |text: &str| {
        let mut lines = elements
            .iter()
            .filter(|line| line.path.contains("diff-code-new/"));
        lines
            .find(|line| line.text.as_deref() == Some(text))
            .unwrap()
            .rect
    };
    let (from, to) = (line("const line2 = 2;"), line("const line18 = 0;"));
    rt.pointer_down(from[0] + 1., from[1] + 8.);
    settle(&mut rt, 1);
    rt.pointer_move(to[0] + 200., to[1] + 8.);
    settle(&mut rt, 2);
    rt.pointer_up(to[0] + 200., to[1] + 8.);
    settle(&mut rt, 2);
    let expected: Vec<&str> = new.lines().skip(1).take(17).collect();
    assert_eq!(copied(&mut rt), expected.join("\n"));

    // A part of the first and of the last line: after "const " and up to "const". In a tab of its own: a press in a text
    // that is selected takes hold of the selection.
    let (mut rt, _, _) = open(&source, &DiffKey::working(PATH));
    let sign = from[2] / "const line2 = 2;".len() as f32;
    let at = |rect: [f32; 4], signs: f32| (rect[0] + signs * sign, rect[1] + 8.);
    let (start, end) = (at(from, 6.), at(to, 5.));
    rt.pointer_down(start.0, start.1);
    settle(&mut rt, 1);
    rt.pointer_move(end.0, end.1);
    settle(&mut rt, 2);
    rt.pointer_up(end.0, end.1);
    settle(&mut rt, 2);
    let mut parts = expected;
    parts[0] = "line2 = 2;";
    parts[16] = "const";
    assert_eq!(copied(&mut rt), parts.join("\n"));
}

/// GIT-3: "Show Diff" at a line of the editor goes to the group there.
#[test]
fn rs2_git3_show_diff_at_a_line_goes_to_its_group() {
    let old = numbered(200);
    let new = old
        .replacen("line2 = 2", "line2 = 0", 1)
        .replacen("line80 = 80", "line80 = 0", 1);
    let source = Fake::new(&old, &new);
    source.set_collapsed(false);
    *source.line.lock().unwrap() = Some(79);
    let (mut rt, view, _) = open(&source, &DiffKey::working(PATH));
    assert_eq!(current(&view), Some(1));
    settle(&mut rt, 3);
    let body = element(&rt, BODY).rect[1];
    let lines = code(&rt, "code-new");
    let shown = lines
        .iter()
        .find(|(_, line)| line == "const line80 = 0;")
        .unwrap();
    assert!(
        (shown.0 - body - 2. * LINE).abs() < LINE,
        "two lines above it: {shown:?}"
    );
}

/// GIT-3: what is not a difference of text is said: no repository, a binary file, the same texts, a file that cannot be
/// read; a new, a deleted, an untracked and a renamed file are said above the sides.
#[test]
fn rs2_git3_what_is_not_a_difference_of_text_is_said() {
    let source = Fake::new("a\n", "a\n");
    let (mut rt, view, _) = open(&source, &DiffKey::working(PATH));
    assert!(
        view.summary().ends_with("Unchanged -/0"),
        "{}",
        view.summary()
    );
    let identical = label(&rt, "diff-message").unwrap();
    let binary = Sides {
        new: Side::new(PATH, Message::new("diff.side.working"), Content::Binary),
        ..sides("a\n", "")
    };
    let mut said = vec![identical];
    let mut readings = 1;
    let mut show = |rt: &mut Runtime<Stage>, shown: Result<Sides, Problem>| {
        source.set(shown);
        readings += 1;
        read(rt, &view, readings);
        view.summary()
    };
    for (shown, expected) in [
        (Err(Problem::NoRepository), "NoRepository"),
        (
            Err(Problem::OutsideOfTheRepository),
            "OutsideOfTheRepository",
        ),
        (Err(Problem::UnknownRevision), "UnknownRevision"),
        (
            Err(Problem::Unreadable("denied".into())),
            "Unreadable(\"denied\")",
        ),
        (Ok(binary), "Modified -/0"),
    ] {
        let summary = show(&mut rt, shown);
        assert!(summary.ends_with(expected), "{summary}");
        said.push(label(&rt, "diff-message").unwrap());
    }
    assert!(said[4].contains("denied"), "{said:?}");
    said.sort();
    said.dedup();
    assert_eq!(said.len(), 6, "each has words of its own: {said:?}");

    let absent = Side::new(PATH, Message::new("diff.side.index"), Content::Absent);
    let untracked = Sides {
        old: absent.clone(),
        untracked: true,
        ..sides("", "new\n")
    };
    let summary = show(&mut rt, Ok(untracked));
    assert!(summary.ends_with("Added -/1"), "{summary}");
    let old = label(&rt, "diff-header-old").unwrap();
    assert!(old.ends_with(", Not in git: every line is new"), "{old}");
    let renamed = Sides {
        old: Side::bytes("src/old.ts", Message::new("diff.side.index"), b"a\n"),
        ..sides("", "a\n")
    };
    let summary = show(&mut rt, Ok(renamed));
    assert!(summary.ends_with("Renamed -/0"), "{summary}");
    let new = label(&rt, "diff-header-new").unwrap();
    assert!(new.contains("src/old.ts"), "{new}");
    let deleted = Sides {
        new: absent,
        ..sides("a\n", "")
    };
    let summary = show(&mut rt, Ok(deleted));
    assert!(summary.ends_with("Deleted -/1"), "{summary}");
    assert_eq!(
        view.core
            .inner
            .borrow()
            .compared()
            .unwrap()
            .difference
            .change(),
        Change::Deleted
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

/// UI-28: the bar of the reference, left to right: the previous and the next difference, Jump to Source, the previous
/// file, the count of the files, the next file, Collapse Unchanged Fragments; at the right the count of the differences
/// and the two layouts, the shown one marked. A toolbar for a reader of the screen, each button named by its command.
#[test]
fn rs2_ui28_the_bar_is_the_one_of_the_reference() {
    let source = Fake::new("", "");
    let keys = a_list(&source);
    let (mut rt, view, host) = open(&source, &keys[1]);
    let order = [
        (PREVIOUS_DIFFERENCE, "Previous Difference"),
        (NEXT_DIFFERENCE, "Next Difference"),
        (JUMP_TO_SOURCE, "Jump to Source"),
        (PREVIOUS_FILE, "Compare Previous File"),
        ("diff-files", "2/3 files"),
        (NEXT_FILE, "Compare Next File"),
        (COLLAPSE_UNCHANGED, "Collapse Unchanged Fragments"),
        ("diff-differences", "2 differences"),
        ("diff-split", "Side by Side"),
        ("diff-unified", "Unified"),
    ];
    let shown = order.map(|(key, _)| element(&rt, key).rect[0]);
    assert!(
        shown.windows(2).all(|pair| pair[0] < pair[1]),
        "left to right: {shown:?}"
    );
    for (key, name) in order {
        assert_eq!(label(&rt, key).as_deref(), Some(name));
    }
    assert!(
        shown[7] > SIZE.0 / 2. && shown[6] < SIZE.0 / 2.,
        "{shown:?}"
    );
    let toolbar = element(&rt, "diff-toolbar");
    assert_eq!(toolbar.role, "toolbar");
    assert_eq!(label(&rt, "diff-toolbar").as_deref(), Some("Difference"));
    let marks = |rt: &Runtime<Stage>| {
        ["diff-split", "diff-unified", COLLAPSE_UNCHANGED]
            .map(|key| is_checked(rt, key).as_deref() == Some("checked"))
    };
    assert_eq!(marks(&rt), [true, false, true]);
    // A press runs the command where the keys of the tab go.
    for (key, command) in [
        (NEXT_DIFFERENCE, NEXT_DIFFERENCE),
        (NEXT_FILE, NEXT_FILE),
        ("diff-unified", TOGGLE_DIFF_LAYOUT),
    ] {
        click(&mut rt, key);
        assert_eq!(host.take_ran(), [command]);
        assert!(element(&rt, ROOT).focused, "{key}");
    }
    // The layout that is shown is no button to press.
    assert!(is_off(&rt, "diff-split") && !is_off(&rt, "diff-unified"));
    run(&mut rt, TOGGLE_DIFF_LAYOUT);
    assert_eq!(marks(&rt), [false, true, true]);
    assert!(!is_off(&rt, "diff-split") && is_off(&rt, "diff-unified"));
    drop(view);
}

/// UI-28: a reading that ends just when the tab goes to another file is of the file before: nothing of it is shown.
#[test]
fn rs2_ui28_a_reading_that_ends_after_the_tab_went_on_is_dropped() {
    for (goes_on, readings) in [(false, 1), (true, 0)] {
        let key = DiffKey::working(PATH);
        let shared = Shared::new(Data {
            key: key.clone(),
            epoch: 0,
            read: None,
            dress: None,
            files: None,
            wanted: None,
            failed: None,
            pictures: Vec::new(),
            authors: None,
            is_reading: false,
            readings: 0,
        });
        let source = Fake::new("a\n", "b\n");
        let tab = shared.clone();
        *source.at_the_end.lock().unwrap() = Some(Box::new(move || match goes_on {
            true => tab.data().epoch += 1,
            // The view is gone: the thread ends after this reading.
            false => tab.close(),
        }));
        read::read_sides(&shared, &*source, &key, 0, None);
        let data = shared.data();
        assert_eq!(
            (data.read.is_some(), data.readings),
            (readings == 1, readings)
        );
    }
}

/// UI-28: a list of one file says "1 file" and has no previous or next file; a file that left the list says how many
/// files it has and goes nowhere; a difference of one file has no arrows and no count of files.
#[test]
fn rs2_ui28_the_count_of_the_files() {
    let source = Fake::new("a\n", "b\n");
    let key = DiffKey::working(PATH);
    *source.files.lock().unwrap() = Some(vec![key.clone()]);
    let (rt, view, _) = open(&source, &key);
    assert_eq!(label(&rt, "diff-files").as_deref(), Some("1 file"));
    assert!(is_off(&rt, PREVIOUS_FILE) && is_off(&rt, NEXT_FILE));
    assert!(view.summary().contains(" file 1/1 "));

    let others = vec![DiffKey::working("src/x.ts"), DiffKey::working("src/y.ts")];
    *source.files.lock().unwrap() = Some(others);
    let (rt, view, _) = open(&source, &key);
    assert_eq!(label(&rt, "diff-files").as_deref(), Some("2 files"));
    assert!(is_off(&rt, PREVIOUS_FILE) && is_off(&rt, NEXT_FILE));
    assert!(view.summary().contains(" file -/2 "));

    // A file of the list without differences: the arrows of the differences go on to the files beside it.
    let (first, last) = (DiffKey::working("src/x.ts"), DiffKey::working("src/y.ts"));
    source.with_files(&[(&first, "a\n", "a\n"), (&last, "b\n", "b\n")]);
    let (rt, _, _) = open(&source, &first);
    assert!(is_off(&rt, PREVIOUS_DIFFERENCE) && !is_off(&rt, NEXT_DIFFERENCE));
    let (rt, _, _) = open(&source, &last);
    assert!(!is_off(&rt, PREVIOUS_DIFFERENCE) && is_off(&rt, NEXT_DIFFERENCE));

    *source.files.lock().unwrap() = None;
    let (rt, view, _) = open(&source, &key);
    for id in ["diff-files", PREVIOUS_FILE, NEXT_FILE] {
        assert!(found(&rt, id).is_none(), "{id}");
    }
    assert!(!view.summary().contains(" file "));
}

/// UI-28: the previous and the next file of the list in the same tab — its title and its sides follow, the buttons of
/// the ends are off, and the tab says that it has a file before or after the shown one in its key context, which the
/// conditions of Compare Previous File and Compare Next File ask for.
#[test]
fn rs2_ui28_the_files_of_the_list_in_the_same_tab() {
    let source = Fake::new("", "");
    let keys = a_list(&source);
    let (mut rt, view, _) = open(&source, &keys[1]);
    click(&mut rt, "diff-toolbar");
    click(&mut rt, NEXT_DIFFERENCE);
    let context = |rt: &Runtime<Stage>| {
        let context = rt.active_key_context();
        [HAS_PREVIOUS_FILE, HAS_NEXT_FILE].map(|tag| context.has_tag(tag))
    };
    assert_eq!(context(&rt), [true, true]);

    run(&mut rt, NEXT_FILE);
    read(&mut rt, &view, 2);
    assert_eq!(key_of(&view), keys[2]);
    assert_eq!(view.title(), "after.ts: HEAD vs Working Tree");
    assert_eq!(
        words(&code(&rt, "code-new")),
        ["P", "q", "R"],
        "the sides of after.ts"
    );
    assert_eq!(context(&rt), [true, false]);
    assert!(is_off(&rt, NEXT_FILE));
    run(&mut rt, NEXT_FILE);
    assert_eq!(key_of(&view), keys[2], "the end");

    run(&mut rt, PREVIOUS_FILE);
    read(&mut rt, &view, 3);
    run(&mut rt, PREVIOUS_FILE);
    read(&mut rt, &view, 4);
    assert_eq!(key_of(&view), keys[0]);
    assert_eq!(context(&rt), [false, true]);
    assert!(is_off(&rt, PREVIOUS_FILE));
    assert_eq!(label(&rt, "diff-files").as_deref(), Some("1/3 files"));
}

/// UI-27 with UI-28 (docs/decisions/0153): a file of a tab of the window Commit that leaves the list — its last change
/// reverted, rolled back, committed — leaves the tab where it is, saying how many files the list has; the next file is
/// the one that took its place, the previous one the file before that place.
#[test]
fn rs2_ui27_after_the_file_left_the_list_the_tab_goes_on_from_its_place() {
    let keys = ["src/before.ts", PATH, "src/after.ts"].map(DiffKey::for_commit);
    let commit = Commit::new();
    let source = Fake::new("", "");
    *source.commit.lock().unwrap() = Some(commit.clone());
    for forward in [false, true] {
        source.with_files(&[
            (&keys[0], "x\n", "y\n"),
            (&keys[1], "1\n", "ONE\n"),
            (&keys[2], "p\n", "P\n"),
        ]);
        let (mut rt, view, _) = open(&source, &keys[1]);
        assert_eq!(label(&rt, "diff-files").as_deref(), Some("2/3 files"));
        // The window Commit lists the two others now: its state changed, and the tab reads its list again.
        *source.files.lock().unwrap() = Some(vec![keys[0].clone(), keys[2].clone()]);
        commit.set_message(format!("the list changed {forward}"));
        wait_until(&mut rt, "the new list", |rt| {
            label(rt, "diff-files").as_deref() == Some("2 files")
        });
        assert_eq!(key_of(&view), keys[1], "the tab stays");
        assert!(!is_off(&rt, PREVIOUS_FILE) && !is_off(&rt, NEXT_FILE));
        let (command, then) = match forward {
            true => (NEXT_FILE, &keys[2]),
            false => (PREVIOUS_FILE, &keys[0]),
        };
        run(&mut rt, command);
        assert_eq!(&key_of(&view), then, "{command}");
    }
}

/// UI-28, as the reference does it: Next Difference at the last difference of a file of a list says that once more goes
/// to the next file, and once more goes to its first difference; Previous Difference at the first one goes to the last
/// difference of the file before. A tab of one file goes round, as before (GIT-3).
#[test]
fn rs2_ui28_next_difference_goes_to_the_next_file_when_pressed_again() {
    let source = Fake::new("", "");
    let keys = a_list(&source);
    let (mut rt, view, _) = open(&source, &keys[1]);
    let at = |rt: &Runtime<Stage>| (key_of(&view).path, current(&view), label(rt, "diff-hint"));
    let again = |file: &str| Some(format!("Press again to go to the {file} file"));
    let here = |group: usize, hint: Option<String>| (PATH.to_owned(), Some(group), hint);
    run(&mut rt, NEXT_DIFFERENCE);
    run(&mut rt, NEXT_DIFFERENCE);
    assert_eq!(at(&rt), here(1, None));
    run(&mut rt, NEXT_DIFFERENCE);
    assert_eq!(at(&rt), here(1, again("next")));
    run(&mut rt, NEXT_DIFFERENCE);
    read(&mut rt, &view, 2);
    assert_eq!(at(&rt), ("src/after.ts".to_owned(), Some(0), None));

    run(&mut rt, PREVIOUS_DIFFERENCE);
    assert_eq!(
        at(&rt),
        ("src/after.ts".to_owned(), Some(0), again("previous"))
    );
    run(&mut rt, PREVIOUS_DIFFERENCE);
    read(&mut rt, &view, 3);
    assert_eq!(at(&rt), here(1, None), "its last one");

    // A step that stays in the file forgets the first press: at the end again, the next press only says it again.
    run(&mut rt, NEXT_DIFFERENCE);
    run(&mut rt, PREVIOUS_DIFFERENCE);
    run(&mut rt, NEXT_DIFFERENCE);
    assert_eq!(at(&rt), here(1, None), "forgotten");
    run(&mut rt, NEXT_DIFFERENCE);
    assert_eq!(at(&rt), here(1, again("next")), "pressed once at the end");
}

/// UI-28: what each side is, above it: at the left a lock, the revision and the name of the file — a new file says so
/// there; at the right the current version, or a revision with a lock.
#[test]
fn rs2_ui28_the_headers_of_the_sides() {
    let source = Fake::new("a\n", "b\n");
    let (rt, _, _) = open(&source, &DiffKey::working(PATH));
    let (old, new) = (
        element(&rt, "diff-header-old"),
        element(&rt, "diff-header-new"),
    );
    assert_eq!(old.role, "heading");
    assert_eq!(
        label(&rt, "diff-header-old").as_deref(),
        Some("Index, read-only, src/a.ts")
    );
    assert_eq!(
        label(&rt, "diff-header-new").as_deref(),
        Some("Current version")
    );
    assert!(
        old.rect[0] + old.rect[2] <= new.rect[0] + 1.,
        "side by side"
    );

    let mut added = sides("", "b\n");
    added.old.content = Content::Absent;
    *source.sides.lock().unwrap() = Ok(added);
    let (rt, _, _) = open(&source, &DiffKey::staged(PATH));
    assert_eq!(
        label(&rt, "diff-header-new").as_deref(),
        Some("Working Tree, read-only")
    );
    assert_eq!(
        label(&rt, "diff-header-old").as_deref(),
        Some("Index, read-only, src/a.ts, New file")
    );

    // What happened to the file is said where it is not there any more, or has another name.
    let mut deleted = sides("a\n", "");
    deleted.new.content = Content::Absent;
    let mut renamed = sides("a\n", "b\n");
    renamed.old.path = "src/before.ts".into();
    for (shown, said) in [
        (deleted, "Current version, Deleted"),
        (renamed, "Current version, Renamed from src/before.ts"),
    ] {
        *source.sides.lock().unwrap() = Ok(shown);
        let (rt, _, _) = open(&source, &DiffKey::working(PATH));
        assert_eq!(label(&rt, "diff-header-new").as_deref(), Some(said));
    }
}

/// A commit with one file that git calls modified, and a tab of it with two groups.
fn a_tab_of_a_commit() -> (Arc<Fake>, Arc<Commit>) {
    let commit = Commit::new();
    commit.set_changes(vec![Changed {
        path: PATH.into(),
        in_project: PATH.into(),
        kind: Kind::Modified,
    }]);
    let source = Fake::new("1\n2\n3\n4\n5\n6\n", "ONE\n2\n3\n4\n5\nSIX\n");
    *source.commit.lock().unwrap() = Some(commit.clone());
    (source, commit)
}

/// UI-28: in a tab of a commit the header of the current version has the flag of the whole file, in three states as its
/// flag in the window Commit, and agrees with the flags of the groups; the bar says how many differences are in the
/// commit: "2 differences, 1 included".
#[test]
fn rs2_ui28_the_flag_of_the_whole_file_and_the_count_of_the_included() {
    let (source, commit) = a_tab_of_a_commit();
    let (mut rt, view, _) = open(&source, &DiffKey::for_commit(PATH));
    let in_the_tree = || {
        let mut state = commit.lock();
        let rows = state.rows();
        let row = rows.rows.iter().find(|row| row.id == file_id(PATH));
        row.map(|row| row.check)
    };
    let shown = |rt: &Runtime<Stage>| {
        let flag = is_checked(rt, "diff-file-flag").unwrap();
        let differences = label(rt, "diff-differences").unwrap();
        (flag, differences, view.core.chosen_groups().unwrap())
    };
    let expected = |flag: &str, included: usize, chosen: [bool; 2]| {
        let differences = format!("2 differences, {included} included");
        (flag.to_owned(), differences, chosen.to_vec())
    };
    assert_eq!(shown(&rt), expected("checked", 2, [true, true]));
    assert!(view.summary().ends_with(" chosen 2"));

    click(&mut rt, &choose_key(1));
    assert_eq!(in_the_tree(), Some(Check::Partial));
    assert_eq!(shown(&rt), expected("mixed", 1, [true, false]));
    assert_eq!(
        is_checked(&rt, &choose_key(1)).as_deref(),
        Some("unchecked")
    );
    assert_eq!(current(&view), Some(1));

    // The flag of the file checks it whole, then leaves it out: the groups and the window Commit follow.
    click(&mut rt, "diff-file-flag");
    assert_eq!(in_the_tree(), Some(Check::Checked));
    assert_eq!(shown(&rt), expected("checked", 2, [true, true]));
    click(&mut rt, "diff-file-flag");
    assert_eq!(in_the_tree(), Some(Check::Unchecked));
    assert_eq!(shown(&rt), expected("unchecked", 0, [false, false]));

    // The window Commit checks it again: the tab follows.
    commit.toggle(&file_id(PATH));
    wait_until(&mut rt, "the flag follows", |rt| {
        shown(rt) == expected("checked", 2, [true, true])
    });
}

/// UI-28: in a narrow tab, such as half of the editors, what is at the right of the bar goes to a line of its own: no button is
/// behind the edge. In a wide one the bar has one line, and the buttons stand in its middle.
#[test]
fn g1_ui28_a_narrow_bar_has_two_lines() {
    let (source, _commit) = a_tab_of_a_commit();
    let (mut rt, _, _) = open_in(&source, &DiffKey::for_commit(PATH), true);
    let right = [
        "diff-differences",
        "diff-split",
        "diff-unified",
        SHOW_OPTIONS,
    ];
    let middle = |rect: [f32; 4]| rect[1] + rect[3] / 2.;
    let bar = element(&rt, "diff-toolbar").rect;
    let first = element(&rt, PREVIOUS_DIFFERENCE).rect;
    assert_eq!(
        bar[3],
        crate::views::parts::bar_height(&Look::standard(true), 29.)
    );
    assert!(
        (middle(bar) - middle(first)).abs() <= 1.,
        "{bar:?} {first:?}"
    );
    for key in right {
        let rect = element(&rt, key).rect;
        assert!(
            (middle(rect) - middle(first)).abs() <= 1.,
            "{key}: {rect:?}"
        );
    }
    for width in [560., 420.] {
        rt.set_viewport((width, 600.), 2.);
        settle(&mut rt, 5);
        let bar = element(&rt, "diff-toolbar").rect;
        for key in right
            .into_iter()
            .chain([PREVIOUS_DIFFERENCE, IGNORE_DIFFERENCES])
        {
            let rect = element(&rt, key).rect;
            assert!(
                rect[0] >= 0. && rect[0] + rect[2] <= width,
                "{key}: {rect:?} of {width}"
            );
            assert!(
                rect[1] >= bar[1] && rect[1] + rect[3] <= bar[1] + bar[3],
                "{key}: {rect:?}"
            );
        }
        let options = element(&rt, SHOW_OPTIONS).rect;
        let previous = element(&rt, PREVIOUS_DIFFERENCE).rect;
        assert!(options[1] >= previous[1] + previous[3], "{options:?}");
        assert!(
            options[0] + options[2] >= width - 12.,
            "at the right edge: {options:?}"
        );
    }
}

/// RS-12, UI-28: the pictures of a difference are the ones of `main`: the buttons of the bar with the sizes they have
/// there, the boxes with a mark that can be seen on the accent, the arrow that takes a group back.
#[test]
fn rs12_ui28_the_pictures_of_a_difference_are_the_ones_of_main() {
    for dark in [false, true] {
        let (source, commit) = a_tab_of_a_commit();
        let (mut rt, _, _) = open_in(&source, &DiffKey::for_commit(PATH), dark);
        let look = Look::standard(dark);
        let none = rune::Color::TRANSPARENT;
        let bar = pictures_in(&rt, "diff-toolbar");
        let icon = |name: &str| (format!("Action({name})"), 16., none);
        assert_eq!(bar[..2], [icon("Previous"), icon("Next")], "dark: {dark}");
        let wide = [PREVIOUS_DIFFERENCE, NEXT_DIFFERENCE, "diff-split"];
        assert!(wide.iter().all(|key| element(&rt, key).rect[2] == 32.));
        // What is on has a ground of its own; the layout that is shown is only pale.
        let folds = element(&rt, COLLAPSE_UNCHANGED);
        assert_eq!(folds.fill, look.button_on(), "dark: {dark}");
        let shown = element(&rt, "diff-split");
        assert!(shown.disabled && shown.fill == none, "dark: {dark}");
        let mark = |name: &str| vec![(name.to_owned(), 12., look.on_accent())];
        assert_eq!(pictures_in(&rt, "diff-file-flag"), mark("Check"));
        assert_eq!(pictures_in(&rt, &choose_key(0)), mark("Check"));
        assert_eq!(element(&rt, "diff-file-flag").rect[2], 12.);
        let arrow = pictures_in(&rt, &group_key(0));
        assert_eq!(arrow, [("Revert".to_owned(), 12., look.muted())]);
        commit.toggle(&file_id(PATH));
        commit.toggle(&file_id(PATH));
        click(&mut rt, &choose_key(1));
        assert_eq!(pictures_in(&rt, "diff-file-flag"), mark("Minus"));
    }
}

/// UI-28, UI-4: a tab of a commit has the flag and the arrow of a group between the numbers; Space puts the current
/// group in the commit and leaves it out, as its flag does; while an operation waits the flags cannot be changed.
#[test]
fn rs2_ui28_ui4_the_flags_of_the_groups_by_the_pointer_and_by_space() {
    let (source, commit) = a_tab_of_a_commit();
    let (mut rt, view, host) = open(&source, &DiffKey::for_commit(PATH));
    let (flag, arrow) = (
        element(&rt, &choose_key(0)).rect,
        element(&rt, &group_key(0)).rect,
    );
    assert!(flag[0] + flag[2] <= arrow[0], "{flag:?} {arrow:?}");
    assert_eq!(flag[1], arrow[1]);
    click(&mut rt, &group_key(0));
    assert_eq!(
        host.take_ran(),
        [REVERT_DIFFERENCE],
        "a tab of a commit reverts too"
    );

    let chosen = || view.core.chosen_groups().unwrap();
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(chosen(), [false, true]);
    run(&mut rt, NEXT_DIFFERENCE);
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(chosen(), [false, false]);
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(chosen(), [false, true]);

    commit.set_operation(Some(crate::repository::Operation::Merge));
    wait_until(&mut rt, "the flags are off", |rt| {
        is_off(rt, &choose_key(0))
    });
    assert!(is_off(&rt, "diff-file-flag"));
    let before = chosen();
    press(&mut rt, Key::Text(" ".into()));
    click(&mut rt, &choose_key(0));
    assert_eq!(chosen(), before);
}

/// RS-12, GIT-3: the words of a fold are at the edge of the tab, before the numbers in one column too, whole over the
/// columns after them, and a press on their end shows the lines.
#[test]
fn rs12_the_words_of_a_fold_begin_at_the_edge_of_the_tab() {
    let old = numbered(30);
    let new = old.replace("const line20 = 20;", "const line20 = 0;");
    for split in [true, false] {
        let source = Fake::new(&old, &new);
        source.set_split(split);
        let (mut rt, _, _) = open(&source, &DiffKey::working(PATH));
        let edge = element(&rt, BODY).rect[0];
        let words = element(&rt, &fold_key(0)).rect;
        assert_eq!(words[0], edge + 8., "split: {split}");
        assert!(words[2] > 100., "split: {split}: {words:?}");
        // The thin grounds of the bands of the columns do not lie over each other.
        let column = if split { "signs" } else { "numbers" };
        let place = element(&rt, &format!("diff-{column}")).rect;
        let path = format!("diff-{column}/band-0/#0");
        let band = rt.elements().into_iter();
        let mut band = band.filter(|it| it.path.ends_with(&path));
        assert_eq!(band.next().unwrap().rect[2], place[2], "split: {split}");
        // At the very end of the button: the lines of the fold are there after the press.
        let (x, y) = (words[0] + words[2] - 3., words[1] + words[3] / 2.);
        rt.pointer_move(x, y);
        settle(&mut rt, 30);
        let ground = element(&rt, &fold_key(0)).effective_fill;
        let hovered = Look::standard(false).button_hover();
        assert_eq!(ground, Some(hovered), "split: {split}");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt, 30);
        assert!(found(&rt, &fold_key(0)).is_none(), "split: {split}");
    }
}

/// GIT-3: a tab that is not of a commit has no flags, and Space does nothing in it.
#[test]
fn rs2_git3_no_flags_outside_of_a_commit() {
    let (source, _) = a_tab_of_a_commit();
    let (mut rt, view, _) = open(&source, &DiffKey::working(PATH));
    assert!(found(&rt, "diff-file-flag").is_none() && found(&rt, &choose_key(0)).is_none());
    assert_eq!(
        label(&rt, "diff-differences").as_deref(),
        Some("2 differences")
    );
    click(&mut rt, ROOT);
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(view.core.chosen_groups(), None);
}

/// UI-28: Jump to Source goes to the first line of the current group on the new side, of the first one when the person
/// went to none; a file that is not on the new side, such as a deleted one, has nowhere to go and the button is off.
#[test]
fn rs2_ui28_jump_to_source_goes_to_the_line_of_the_current_group() {
    let source = Fake::new("0\n1\n2\n3\n4\n5\n6\n", "0\nONE\n2\n3\n4\nnew\n5\nSIX\n");
    let key = DiffKey::working(PATH);
    let (mut rt, _, _) = open(&source, &key);
    run(&mut rt, JUMP_TO_SOURCE);
    run(&mut rt, NEXT_DIFFERENCE);
    run(&mut rt, NEXT_DIFFERENCE);
    run(&mut rt, JUMP_TO_SOURCE);
    assert_eq!(
        *source.jumps.lock().unwrap(),
        [(key.clone(), 1), (key.clone(), 5)]
    );
    assert!(!is_off(&rt, JUMP_TO_SOURCE));

    let mut deleted = sides("a\n", "");
    deleted.new.content = Content::Absent;
    *source.sides.lock().unwrap() = Ok(deleted);
    let (mut rt, _, _) = open(&source, &key);
    run(&mut rt, JUMP_TO_SOURCE);
    assert_eq!(source.jumps.lock().unwrap().len(), 2, "nowhere to go");
    assert!(is_off(&rt, JUMP_TO_SOURCE));
}

/// UI-28: a tab that went to another file of its list comes back to the file it was opened with when the plugin opens
/// that file again (`DiffTabs`), and the plugin knows which file each tab shows, until the tab is closed.
#[test]
fn rs2_ui28_a_tab_shows_the_file_the_plugin_opens_again() {
    let source = Fake::new("", "");
    let keys = a_list(&source);
    let tabs = DiffTabs::new();
    *source.tabs.lock().unwrap() = Some(tabs.clone());
    let (mut rt, view, _) = open(&source, &keys[1]);
    run(&mut rt, NEXT_FILE);
    assert_eq!(tabs.tab_for(&keys[2]), keys[1].encode(), "the tab shows it");
    assert_eq!(tabs.tab_for(&keys[1]), keys[1].encode());
    let shown = view.clone();
    wait_until(&mut rt, "the file it was opened with", |_| {
        key_of(&shown) == keys[1]
    });
    assert_eq!(view.title(), "a.ts: HEAD vs Working Tree");
    run(&mut rt, NEXT_FILE);
    drop((rt, view, shown));
    assert_eq!(
        tabs.tab_for(&keys[2]),
        keys[2].encode(),
        "a closed tab shows nothing"
    );
}

/// RS-12 (docs/decisions/0173): a line that goes has a `−` before its code and a line that comes a `+`, in the colors of
/// an error and of a success, in two columns and in one; an unchanged line has none.
#[test]
fn rs12_the_changed_lines_have_their_signs() {
    use webcyclone_plugin_api::themes::ColorRole;
    for (split, dark) in [(true, false), (false, false), (true, true), (false, true)] {
        let source = Fake::new("a\nb\nc\n", "a\nB\nc\nd\n");
        source.set_split(split);
        let (rt, _, _) = open_in(&source, &DiffKey::working(PATH), dark);
        let look = Look::standard(dark);
        let sign = |row: usize, old: bool| {
            found(&rt, &sign_key(row, old)).map(|it| (it.text.unwrap(), it.text_color.unwrap()))
        };
        let gone = ("\u{2212}".to_owned(), look.color(ColorRole::Error));
        let came = ("+".to_owned(), look.color(ColorRole::Success));
        assert_eq!(sign(1, true), Some(gone), "split: {split}");
        // In one column the line that comes is in a row of its own.
        let (new, added) = if split { (1, 3) } else { (2, 4) };
        assert_eq!(sign(new, false), Some(came.clone()));
        assert_eq!(sign(added, false), Some(came));
        assert_eq!((sign(0, true), sign(0, false)), (None, None));
        assert_eq!(sign(added, true), None, "the old side has no line there");
    }
}

/// RS-12: the arrow that takes a group back is on the new side: right of the line between the sides and before the
/// number of the line.
#[test]
fn rs12_the_arrow_of_a_group_is_on_the_new_side() {
    let source = Fake::new("a\nb\nc\n", "a\nB\nc\n");
    let (rt, _, _) = open(&source, &DiffKey::working(PATH));
    let arrow = element(&rt, &group_key(0)).rect;
    let numbers = element(&rt, "diff-numbers").rect;
    let new = element(&rt, "diff-code-new").rect;
    let old = element(&rt, "diff-code-old").rect;
    assert!(
        arrow[0] > numbers[0] + numbers[2] / 3.,
        "{arrow:?} {numbers:?}"
    );
    let of_new: Vec<f32> = rt
        .elements()
        .into_iter()
        .filter(|it| it.path.contains("diff-numbers/") && it.text.as_deref() == Some("2"))
        .map(|it| it.rect[0])
        .collect();
    assert_eq!(of_new.len(), 2, "both numbers of the line");
    assert!(of_new[0].min(of_new[1]) < arrow[0]);
    assert!(arrow[0] + arrow[2] <= of_new[0].max(of_new[1]) + 1.);
    // The two sides are as wide as each other: the line between them is in the middle.
    let body = element(&rt, BODY).rect;
    let edge = old[0] + old[2];
    assert!(edge < body[0] + body[2] / 2. && new[0] > body[0] + body[2] / 2.);
}

/// RS-12: the band of a fold is one line high with an arrow before its words; one of more than twenty lines has an arrow
/// for the next lines and one for the ones before, twenty each.
#[test]
fn rs12_a_fold_has_an_arrow_and_a_long_one_opens_by_parts() {
    let old = numbered(100);
    let new = old
        .replace("const line10 = 10;", "const line10 = 0;")
        .replace("const line90 = 90;", "const line90 = 0;");
    let source = Fake::new(&old, &new);
    let (mut rt, _, _) = open(&source, &DiffKey::working(PATH));
    let words = |rt: &Runtime<Stage>, row: usize| label(rt, &fold_key(row));
    assert_eq!(words(&rt, 0).as_deref(), Some("6 unchanged lines"));
    assert!(found(&rt, &part_key(0, true)).is_none(), "a short one");
    assert_eq!(words(&rt, 8).as_deref(), Some("73 unchanged lines"));
    let band = element(&rt, &fold_key(8)).rect;
    assert!(band[3] <= LINE, "{band:?}");
    assert!(element(&rt, &part_key(8, true)).rect[0] < band[0]);
    // The band goes through the signs and the numbers without a gap.
    let elements = rt.elements();
    let ground = |column: &str| {
        let path = format!("diff-{column}/band-8/#0");
        let band = elements.iter().find(|it| it.path.ends_with(&path));
        band.unwrap_or_else(|| panic!("no band in {column}")).fill
    };
    assert!(ground("code-old").a > 0.);
    for column in ["signs", "numbers", "code-new"] {
        assert_eq!(ground(column), ground("code-old"), "{column}");
    }
    // The band there was is gone when its fade is over; in the window it goes at once with the rest of the card.
    let press_and_wait = |rt: &mut Runtime<Stage>, key: &str| {
        click(rt, key);
        settle(rt, 30);
    };
    press_and_wait(&mut rt, &part_key(8, false));
    assert_eq!(words(&rt, 8).as_deref(), Some("53 unchanged lines"));
    press_and_wait(&mut rt, &part_key(8, true));
    // The next lines are above what is left of the fold.
    assert_eq!(words(&rt, 8), None);
    press(&mut rt, Key::PageDown);
    assert_eq!(words(&rt, 28).as_deref(), Some("33 unchanged lines"));
    press_and_wait(&mut rt, &fold_key(28));
    let folds = |rt: &Runtime<Stage>| {
        (1..120)
            .filter_map(|row| words(rt, row))
            .collect::<Vec<_>>()
    };
    assert_eq!(folds(&rt), [""; 0], "all of them");
    press(&mut rt, Key::PageDown);
    press(&mut rt, Key::PageDown);
    assert_eq!(
        folds(&rt),
        ["7 unchanged lines"],
        "only the ones at the end"
    );
}

/// G14, GT-112: a tab of one version of a file shows it whole, once, with one number of a line, and is only read: there are
/// no differences to go to, to fold and to lay out, and the commands of these change nothing for the other tabs. Jump to
/// Source goes to the line at the top.
#[test]
fn g14_gt112_one_version_of_a_file_is_shown_whole() {
    let text: String = (0..200).map(|line| format!("line{line}\n")).collect();
    let source = Fake::new(&text, &text);
    let key = DiffKey::at(&"0123456789".repeat(4), PATH);
    let (mut rt, view, _) = open(&source, &key);
    assert_eq!(view.title(), "a.ts (0123456)");
    assert!(found(&rt, "diff-message").is_none());
    assert!(found(&rt, "diff-code").is_some() && found(&rt, "diff-code-old").is_none());
    assert_eq!(
        view.core.inner.borrow().rows.count(),
        200,
        "nothing is folded"
    );
    assert_eq!(words(&code(&rt, "code"))[..2], ["line0", "line1"]);
    assert_eq!(words(&code(&rt, "numbers"))[..2], ["1", "2"]);
    assert!(found(&rt, "diff-header-old").is_none());
    let header = label(&rt, "diff-header-new").unwrap();
    assert!(
        header.contains("read-only") && header.contains(PATH),
        "{header}"
    );
    let differences = [
        PREVIOUS_DIFFERENCE,
        NEXT_DIFFERENCE,
        COLLAPSE_UNCHANGED,
        "diff-split",
        "diff-unified",
    ];
    for button in differences {
        assert!(found(&rt, button).is_none(), "{button}");
    }
    for command in [COLLAPSE_UNCHANGED, TOGGLE_DIFF_LAYOUT, NEXT_DIFFERENCE] {
        run(&mut rt, command);
    }
    assert!(source.collapsed() && source.split());
    assert!(found(&rt, "diff-code").is_some());

    click(&mut rt, ROOT);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Down);
    click(&mut rt, JUMP_TO_SOURCE);
    run(&mut rt, JUMP_TO_SOURCE);
    assert_eq!(*source.jumps.lock().unwrap(), [(key, 2)]);
}

/// G14, GT-112: a file that is not in the commit, and one that is not text, say so.
#[test]
fn g14_gt112_a_version_that_cannot_be_shown() {
    let said = |content: Content| {
        let source = Fake::new("", "");
        let side = Side::new(PATH, Message::new("diff.side.index"), content);
        source.set(Ok(Sides {
            old: side.clone(),
            new: side,
            ..sides("", "")
        }));
        let key = DiffKey::at(&"0123456789".repeat(4), PATH);
        let (rt, ..) = open(&source, &key);
        label(&rt, "diff-message").unwrap()
    };
    assert_eq!(
        said(Content::Absent),
        "There is no such file in this commit."
    );
    let words = "A binary file: its contents are not shown.";
    assert_eq!(said(Content::Binary), words);
}

/// U19, U48: Swap Sides is in the bar of two files or texts, never of the versions of one file; from a text that is in no
/// file Jump to Source has nowhere to go.
#[test]
fn u19_the_bar_of_two_sides() {
    let source = Fake::new("a\n", "b\n");
    let shown = |key: &DiffKey| {
        let (rt, ..) = open(&source, key);
        (rt.find(SWAP_SIDES).is_some(), !is_off(&rt, JUMP_TO_SOURCE))
    };
    assert_eq!(shown(&DiffKey::working(PATH)), (false, true));
    assert_eq!(shown(&DiffKey::files("b.ts", PATH)), (true, true));
    assert_eq!(shown(&DiffKey::clipboard(PATH)), (true, true));
    assert_eq!(shown(&DiffKey::selection(PATH)), (true, false));
}

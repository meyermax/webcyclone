//! The window Git (GIT-6, step 8 of stage 3) without the application (docs/decisions/0052, "how to test a view"):
//! a source of the test instead of git, a host of views of the test, the view in a window of the test. The test
//! gives the parts of a reading itself, so it sees what the view does while the rest is not read yet (AR-4).

use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use gpui_kit::{
    AnyView, Context, Entity, IntoElement, KeyBinding, Render, TestAppContext, VisualTestContext,
    Window,
    base::actions::{
        Confirm, SelectDown, SelectFirst, SelectLast, SelectLeft, SelectPageDown, SelectPageUp,
        SelectRight, SelectUp,
    },
    px, size,
    test::TestWindowExt as _,
};
use webcyclone_builtin_git::{
    log::{
        ChangeKind, ChangedFile, Commit, Date, Details, Fed, Feed, Filter, Label, LabelKind,
        LogSource, LogState, ObjectId, Part, Reading, References, Timestamp, Zone,
        commands::{CHOOSE_BRANCH, CHOOSE_USER, COPY_REVISION, WINDOW},
        graph::Layout,
    },
    views::{GitWindow, LogView, add_log_with, log::Place},
};
use webcyclone_core::api::BoxFuture;
use webcyclone_view_api::{NativeViews, ViewHost, testing::TestViewHost};

fn id(number: u32) -> ObjectId {
    let mut bytes = [0u8; 20];
    bytes[..4].copy_from_slice(&number.to_be_bytes());
    bytes[19] = 1;
    ObjectId::from_bytes_or_panic(&bytes)
}

/// A reading of the test: the view's end of it is dropped when the view stops reading.
struct Given {
    filter: Filter,
    feed: Arc<Feed>,
    stopped: Arc<AtomicBool>,
}

struct Stops(Arc<AtomicBool>);

impl Drop for Stops {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// The source of the test: the readings the view started, the references the test sets, the details of any
/// commit at once, what the view opened.
struct Fake {
    state: Arc<LogState>,
    readings: Mutex<Vec<Given>>,
    refs: Mutex<Arc<References>>,
    opened: Mutex<Vec<String>>,
    jumped: Mutex<Vec<String>>,
}

impl Fake {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: LogState::new(),
            readings: Mutex::default(),
            refs: Mutex::default(),
            opened: Mutex::default(),
            jumped: Mutex::default(),
        })
    }

    fn readings(&self) -> usize {
        self.readings.lock().unwrap().len()
    }

    /// The feed of the reading the view started last.
    fn feed(&self) -> Arc<Feed> {
        self.readings.lock().unwrap().last().unwrap().feed.clone()
    }

    fn give(&self, fed: Fed) {
        self.feed().send(fed);
    }
}

impl LogSource for Fake {
    fn read(&self, filter: &Filter) -> Reading {
        let feed = Arc::new(Feed::default());
        let stopped = Arc::new(AtomicBool::new(false));
        self.readings.lock().unwrap().push(Given {
            filter: filter.clone(),
            feed: feed.clone(),
            stopped: stopped.clone(),
        });
        Reading::new(feed, Box::new(Stops(stopped)))
    }

    fn refs(&self) -> BoxFuture<'static, Option<Arc<References>>> {
        let refs = self.refs.lock().unwrap().clone();
        Box::pin(async move { Some(refs) })
    }

    fn details(&self, commit: ObjectId) -> BoxFuture<'static, Result<Details, String>> {
        let file = |kind, path: &str, old_path: Option<&str>| ChangedFile {
            kind,
            path: path.into(),
            old_path: old_path.map(str::to_owned),
        };
        Box::pin(async move {
            Ok(Details {
                id: commit,
                parents: Vec::new(),
                author: "Анна".into(),
                email: "anna@example.org".into(),
                time: 1_700_000_000,
                committer: None,
                message: format!("Message of {}\n\nMore", commit.to_hex_with_len(6)),
                files: vec![
                    file(ChangeKind::Modified, "src/a.ts", None),
                    file(ChangeKind::Added, "src/views/b.ts", None),
                    file(ChangeKind::Renamed, "c.ts", Some("old/c.ts")),
                ],
            })
        })
    }

    fn state(&self) -> &Arc<LogState> {
        &self.state
    }

    fn open_diff(&self, commit: ObjectId, file: &ChangedFile) {
        let opened = format!("{} {}", commit.to_hex_with_len(6), file.path);
        self.opened.lock().unwrap().push(opened);
    }

    fn jump_to_source(&self, path: &str) {
        self.jumped.lock().unwrap().push(path.to_owned());
    }

    fn absolute_path(&self, path: &str) -> Option<String> {
        Some(format!("/work/{path}"))
    }

    fn root_name(&self) -> Option<String> {
        Some("work".into())
    }
}

/// The references of the test: `main` on the first commit.
fn refs(first: u32) -> Arc<References> {
    let mut labels = HashMap::new();
    labels.insert(
        id(first),
        vec![Label {
            kind: LabelKind::Current,
            name: "main".into(),
        }],
    );
    Arc::new(References {
        labels,
        names: vec![("refs/heads/main".into(), id(first))],
        head: Some(id(first)),
    })
}

/// Commits `from..to` of a linear history by parts of `size`, with their graph; commit `n` is `id(n)`, its
/// parent `id(n + 1)`.
fn parts(from: u32, to: u32, size: usize) -> Vec<Part> {
    let mut layout = Layout::default();
    let mut parts = Vec::new();
    let mut commits = Vec::new();
    for number in from..to {
        let parents: Vec<u32> = if number + 1 < to {
            vec![number + 1]
        } else {
            vec![]
        };
        layout.push(number, &parents);
        commits.push(Commit {
            id: id(number),
            subject: format!("commit {number}").into(),
            author: 0,
            time: 1_700_000_000 + i64::from(number),
            merge: false,
        });
        if commits.len() == size || number + 1 == to {
            let authors = match parts.is_empty() {
                true => vec!["Анна".to_owned()],
                false => Vec::new(),
            };
            parts.push(Part {
                commits: std::mem::take(&mut commits),
                graph: Some(layout.take()),
                authors,
            });
        }
    }
    parts
}

fn start(source: &Fake, first: u32) {
    source.give(Fed::Start {
        refs: refs(first),
        tips: vec![id(first)],
        zone: Zone::UTC,
    });
}

struct Holder(AnyView);

impl Render for Holder {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0.clone()
    }
}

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

/// The window Git in a window of the test, with the keys of the lists the core binds for tool windows.
fn open(source: Arc<Fake>, cx: &mut TestAppContext) -> (Entity<LogView>, &mut VisualTestContext) {
    let (view, window, _) = open_with_host(source, cx);
    (view, window)
}

/// [`open`], with the host of views of the test: what the view ran.
fn open_with_host(
    source: Arc<Fake>,
    cx: &mut TestAppContext,
) -> (Entity<LogView>, &mut VisualTestContext, Rc<TestViewHost>) {
    cx.update(gpui_kit::init);
    cx.update(|cx| {
        cx.bind_keys([
            KeyBinding::new("up", SelectUp, None),
            KeyBinding::new("down", SelectDown, None),
            KeyBinding::new("left", SelectLeft, None),
            KeyBinding::new("right", SelectRight, None),
            KeyBinding::new("enter", Confirm { secondary: false }, None),
            KeyBinding::new("pageup", SelectPageUp, None),
            KeyBinding::new("pagedown", SelectPageDown, None),
            KeyBinding::new("home", SelectFirst, None),
            KeyBinding::new("end", SelectLast, None),
        ]);
    });
    let mut views = NativeViews::new();
    add_log_with(&mut views, source);
    let factory = views.factory(WINDOW).unwrap().clone();
    let made = Rc::new(RefCell::new(None));
    let keep = made.clone();
    let test_host = host();
    let host: Rc<dyn ViewHost> = test_host.clone();
    let (_, window) = cx.add_window_view(|window, cx| {
        let view = factory("", &host, window, cx);
        let shown = view.view().clone();
        // Into the log, the tab the window shows first (UI-25).
        window.focus(&view.focus_target(cx), cx);
        *keep.borrow_mut() = Some(view);
        Holder(shown)
    });
    window.simulate_resize(size(px(1200.), px(500.)));
    let view = made.borrow_mut().take().unwrap();
    let entity: Entity<GitWindow> = view.view().clone().downcast().unwrap();
    let entity = window.read(|cx| entity.read(cx).log().clone());
    window.run_until_parked();
    (entity, window, test_host)
}

fn frame(window: &mut VisualTestContext) {
    window.update(|window, cx| window.render_frame(cx));
    window.run_until_parked();
}

fn read<R>(
    view: &Entity<LogView>,
    window: &mut VisualTestContext,
    read: impl FnOnce(&LogView) -> R,
) -> R {
    window.update(|_, cx| read(view.read(cx)))
}

fn press(window: &mut VisualTestContext, keys: &str) {
    for key in keys.split(' ') {
        window.update(|window, cx| window.press(key, cx));
        window.run_until_parked();
    }
}

/// AR-4, GIT-6: the window is there at once and draws frames while nothing is read; the first part shows with
/// the first row selected and its commit in the panel while the rest is read; the status says how far it is.
#[gpui_kit::test]
fn ar4_git6_the_first_rows_show_while_the_rest_is_read(cx: &mut TestAppContext) {
    let source = Fake::new();
    let (view, window) = open(source.clone(), cx);
    assert_eq!(source.readings(), 1, "reading at once");
    for _ in 0..3 {
        frame(window);
    }
    assert_eq!(
        read(&view, window, |view| (view.len(), view.is_reading())),
        (0, true)
    );
    let mut given = parts(0, 2_100, 100).into_iter();
    start(&source, 0);
    source.give(Fed::Part(given.next().unwrap()));
    window.run_until_parked();
    frame(window);
    read(&view, window, |view| {
        assert_eq!(view.len(), 100);
        assert_eq!(view.selected(), Some(0));
        assert_eq!(view.status(), "100 commits, reading…");
        assert_eq!(view.row_text(0), "* commit 0 [main] — Анна");
        assert!(
            view.panel_text().contains("Message of"),
            "{}",
            view.panel_text()
        );
        // The root, `src`, `views`, then the file, one level deeper each (UI-26).
        assert!(
            view.panel_text().contains("      A b.ts"),
            "{}",
            view.panel_text()
        );
    });
    for part in given {
        source.give(Fed::Part(part));
    }
    source.give(Fed::Done {
        took: std::time::Duration::from_millis(1),
    });
    source.feed().close();
    window.run_until_parked();
    frame(window);
    read(&view, window, |view| {
        assert_eq!(view.len(), 2_100);
        assert_eq!(view.status(), "2100 commits");
        assert!(view.is_done() && !view.is_reading());
    });
}

/// GIT-6: the keys move in the log and in the files of the commit: the arrows, Page Down, End, Home; Enter and
/// Right go to the files, Enter on a file opens its difference against the first parent, Left goes back.
#[gpui_kit::test]
fn git6_the_keys_move_in_the_log_and_in_the_files(cx: &mut TestAppContext) {
    let source = Fake::new();
    let (view, window) = open(source.clone(), cx);
    start(&source, 0);
    for part in parts(0, 500, 500) {
        source.give(Fed::Part(part));
    }
    source.give(Fed::Done {
        took: std::time::Duration::ZERO,
    });
    source.feed().close();
    window.run_until_parked();
    frame(window);
    press(window, "down down down");
    assert_eq!(read(&view, window, LogView::selected), Some(3));
    press(window, "up");
    assert_eq!(read(&view, window, LogView::selected), Some(2));
    press(window, "pagedown");
    let paged = read(&view, window, LogView::selected).unwrap();
    assert!(paged > 10, "a page down: {paged}");
    press(window, "end");
    assert_eq!(read(&view, window, LogView::selected), Some(499));
    press(window, "home");
    assert_eq!(read(&view, window, LogView::selected), Some(0));
    frame(window);
    press(window, "enter");
    let place = window.update(|window, cx| view.read(cx).place(window));
    assert_eq!(place, Some(Place::Files));
    // The files are a tree: `c.ts`, then `src` with `a.ts` and `views/b.ts`; Enter opens the selected one.
    press(window, "down");
    press(window, "enter");
    assert_eq!(
        *source.opened.lock().unwrap(),
        [format!("{} src/a.ts", id(0).to_hex_with_len(6))]
    );
    press(window, "left");
    let place = window.update(|window, cx| view.read(cx).place(window));
    assert_eq!(place, Some(Place::Log));
    press(window, "right");
    let place = window.update(|window, cx| view.read(cx).place(window));
    assert_eq!(place, Some(Place::Files));
}

/// GIT-6, AR-4: when the references move, the log is read again into the side; the shown rows stay until the
/// new reading has the selected commit and the one at the top, then the selection and the place are the same
/// commits; the older reading is stopped. A label that moves without a new commit is taken without a reading.
#[gpui_kit::test]
fn git6_a_new_reading_keeps_the_place_and_the_selection(cx: &mut TestAppContext) {
    let source = Fake::new();
    *source.refs.lock().unwrap() = refs(1);
    let (view, window) = open(source.clone(), cx);
    start(&source, 1);
    for part in parts(1, 3_001, 2_000) {
        source.give(Fed::Part(part));
    }
    source.give(Fed::Done {
        took: std::time::Duration::ZERO,
    });
    source.feed().close();
    window.run_until_parked();
    frame(window);
    window.update(|_, cx| view.update(cx, |view, cx| view.move_by(1_200, cx)));
    frame(window);
    let selected = read(&view, window, LogView::selected_commit).unwrap();
    assert_eq!(selected, id(1_201));

    // A label only: no reading.
    let mut moved = (*refs(1)).clone();
    moved.labels.entry(id(5)).or_default().push(Label {
        kind: LabelKind::Local,
        name: "topic".into(),
    });
    *source.refs.lock().unwrap() = Arc::new(moved);
    source.state.repository_changed();
    window.run_until_parked();
    assert_eq!(source.readings(), 1);
    assert_eq!(
        read(&view, window, |view| view.row_text(4)),
        "* commit 5 [topic] — Анна"
    );

    // A new commit on top.
    *source.refs.lock().unwrap() = refs(0);
    source.state.repository_changed();
    window.run_until_parked();
    assert_eq!(source.readings(), 2, "read again");
    start(&source, 0);
    let mut given = parts(0, 3_001, 100).into_iter();
    source.give(Fed::Part(given.next().unwrap()));
    window.run_until_parked();
    frame(window);
    read(&view, window, |view| {
        assert_eq!(
            view.len(),
            3_000,
            "the old rows until the new ones have the place"
        );
        assert_eq!(view.selected_commit(), Some(selected));
    });
    for part in given.by_ref().take(12) {
        source.give(Fed::Part(part));
    }
    window.run_until_parked();
    frame(window);
    read(&view, window, |view| {
        assert!(view.len() > 1_201 && view.len() < 3_001, "{}", view.len());
        assert_eq!(view.selected_commit(), Some(selected));
        assert_eq!(view.selected(), Some(1_201));
        assert!(!view.is_done());
    });
    // Another change while it reads: the reading is stopped, a newer one starts.
    source.state.reload();
    window.run_until_parked();
    assert_eq!(source.readings(), 3);
    assert!(
        source.readings.lock().unwrap()[1]
            .stopped
            .load(Ordering::SeqCst),
        "stopped"
    );
    assert!(
        !source.readings.lock().unwrap()[2]
            .stopped
            .load(Ordering::SeqCst)
    );
}

/// GIT-6: the filters come from the commands of the lists: another branch is read with its filter and shown from
/// its first row; the commits of an author are a flat list; the buttons run the commands that show the lists of the
/// core (UI-4, UI-26).
#[gpui_kit::test]
fn git6_the_filters_come_from_the_commands(cx: &mut TestAppContext) {
    let source = Fake::new();
    let (view, window, host) = open_with_host(source.clone(), cx);
    start(&source, 0);
    for part in parts(0, 50, 50) {
        source.give(Fed::Part(part));
    }
    window.run_until_parked();
    source.state.set_branch(Some("refs/heads/topic".into()));
    window.run_until_parked();
    {
        let readings = source.readings.lock().unwrap();
        assert_eq!(readings.len(), 2);
        assert_eq!(
            readings[1].filter.branch.as_deref(),
            Some("refs/heads/topic")
        );
        assert!(readings[0].stopped.load(Ordering::SeqCst));
    }
    frame(window);
    assert_eq!(read(&view, window, LogView::len), 0, "another list");
    source.state.set_author(Some("Анна".into()));
    window.run_until_parked();
    start(&source, 0);
    let mut flat = parts(10, 20, 10).remove(0);
    flat.graph = None;
    source.give(Fed::Part(flat));
    window.run_until_parked();
    frame(window);
    read(&view, window, |view| {
        assert_eq!(view.filter().author.as_deref(), Some("Анна"));
        assert_eq!(view.row_text(0), "commit 10 — Анна", "no graph");
        assert_eq!(view.selected(), Some(0));
    });
    host.take_ran();
    window.update(|window, cx| {
        window.click("log-branch", cx);
        window.click("log-author", cx);
    });
    window.run_until_parked();
    assert_eq!(host.take_ran(), [CHOOSE_BRANCH, CHOOSE_USER]);
}

/// GIT-6: an annotation of the editor asks for a commit that is not read yet: it is selected when it comes; one
/// that the filter does not have makes the log show every branch.
#[gpui_kit::test]
fn git6_an_annotation_selects_its_commit_once_it_is_read(cx: &mut TestAppContext) {
    let source = Fake::new();
    let (view, window) = open(source.clone(), cx);
    start(&source, 0);
    let mut given = parts(0, 3_000, 1_000).into_iter();
    source.give(Fed::Part(given.next().unwrap()));
    window.run_until_parked();
    source.state.select(id(2_500).to_string());
    window.run_until_parked();
    assert_eq!(read(&view, window, LogView::selected), Some(0));
    for part in given {
        source.give(Fed::Part(part));
    }
    window.run_until_parked();
    assert_eq!(
        read(&view, window, LogView::selected_commit),
        Some(id(2_500))
    );

    // Not in the commits of the branch shown: every branch is read.
    source.state.set_branch(Some("refs/heads/topic".into()));
    window.run_until_parked();
    start(&source, 0);
    for part in parts(0, 10, 10) {
        source.give(Fed::Part(part));
    }
    source.give(Fed::Done {
        took: std::time::Duration::ZERO,
    });
    window.run_until_parked();
    source.state.select(id(2_000).to_string());
    window.run_until_parked();
    assert_eq!(source.state.filter(), Filter::default(), "every branch");
    start(&source, 0);
    for part in parts(0, 3_000, 3_000) {
        source.give(Fed::Part(part));
    }
    window.run_until_parked();
    assert_eq!(
        read(&view, window, LogView::selected_commit),
        Some(id(2_000))
    );
}

/// GIT-6, UI-26: the id of the commit is copied by its button, which is the command Copy Revision Number (UI-4).
#[gpui_kit::test]
fn git6_the_id_of_the_commit_is_copied(cx: &mut TestAppContext) {
    let source = Fake::new();
    let (view, window, host) = open_with_host(source.clone(), cx);
    start(&source, 7);
    for part in parts(7, 9, 2) {
        source.give(Fed::Part(part));
    }
    window.run_until_parked();
    frame(window);
    host.take_ran();
    window.update(|window, cx| window.click("copy-id", cx));
    window.run_until_parked();
    assert_eq!(host.take_ran(), [COPY_REVISION]);
    // What the command does in the view.
    window.update(|_, cx| view.update(cx, |view, cx| view.copy_revision(cx)));
    let copied = window.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(copied, Some(id(7).to_string()));
}

/// The commits of the parts of [`parts`] at other times: `times[n]` for commit `from + n`.
fn at_times(mut parts: Vec<Part>, times: &[i64]) -> Vec<Part> {
    let mut times = times.iter();
    for part in &mut parts {
        for commit in &mut part.commits {
            if let Some(time) = times.next() {
                commit.time = *time;
            }
        }
    }
    parts
}

/// UI-26: the list writes the dates of today and of yesterday in words in the time zone of the reading, the others as
/// before; a reader of the screen hears the words.
#[gpui_kit::test]
fn ui26_today_and_yesterday_are_words(cx: &mut TestAppContext) {
    let source = Fake::new();
    let (view, window) = open(source.clone(), cx);
    let today: Date = Timestamp::now().to_zoned_datetime(Zone::UTC).date();
    let midnight = |date: Date| {
        date.to_zoned_datetime(Zone::UTC)
            .unwrap()
            .timestamp()
            .as_second()
    };
    let yesterday = today.yesterday().unwrap();
    let before = yesterday.yesterday().unwrap();
    let times = [
        midnight(today) + 60,
        midnight(yesterday) + (14 * 60 + 30) * 60,
        midnight(today) - 1 - 24 * 60 * 60,
    ];
    start(&source, 0);
    for part in at_times(parts(0, 3, 3), &times) {
        source.give(Fed::Part(part));
    }
    window.run_until_parked();
    frame(window);
    let dates: Vec<String> = window.update(|_, cx| {
        view.update(cx, |view, _| {
            (0..3).map(|row| view.row_date(row).to_string()).collect()
        })
    });
    assert_eq!(
        dates,
        [
            "Today 00:01".to_owned(),
            "Yesterday 14:30".to_owned(),
            format!("{before} 23:59"),
        ]
    );
    let spoken = window.update(|window, _| {
        let row = window.find(webcyclone_builtin_git::views::log::log_row_id(1));
        row.label().map(str::to_owned)
    });
    assert_eq!(spoken.as_deref(), Some("commit 1, Анна, Yesterday 14:30"));
}

/// UI-26: the labels of the references are after the subject; when the room is short they are cut first, and the
/// subject keeps its width until they are gone.
#[gpui_kit::test]
fn ui26_the_labels_give_their_room_before_the_subject(cx: &mut TestAppContext) {
    let source = Fake::new();
    let (view, window) = open(source.clone(), cx);
    let mut refs = (*refs(0)).clone();
    refs.labels.entry(id(0)).or_default().extend([
        Label {
            kind: LabelKind::Remote,
            name: "origin/a-long-name-of-a-branch".into(),
        },
        Label {
            kind: LabelKind::Tag,
            name: "v1.0.0-a-long-tag".into(),
        },
    ]);
    source.give(Fed::Start {
        refs: Arc::new(refs),
        tips: vec![id(0)],
        zone: Zone::UTC,
    });
    let mut given = parts(0, 2, 2);
    given[0].commits[0].subject = "A subject long enough to see where it ends".into();
    for part in given {
        source.give(Fed::Part(part));
    }
    // Wide enough for the subject and every label.
    let wide = px(2400.);
    window.simulate_resize(size(wide, px(500.)));
    window.run_until_parked();
    frame(window);
    let widths = |window: &mut VisualTestContext| {
        window.update(|window, _| {
            let subject = window.find("log-subject:0").bounds();
            let labels = window.find("log-labels:0").bounds();
            (
                subject.size.width,
                labels.size.width,
                subject.right() <= labels.left() + px(1.),
            )
        })
    };
    let (subject, labels, after) = widths(window);
    assert!(after, "the labels are after the subject");
    assert!(labels > px(100.), "{labels:?}");
    // Narrower: the labels shrink, the subject keeps its width.
    let gap = window.update(|window, _| window.find("log-gap:0").bounds().size.width);
    let narrow = wide - (gap - px(8.)) - (labels - px(40.));
    window.simulate_resize(size(narrow, px(500.)));
    frame(window);
    let (narrow_subject, narrow_labels, _) = widths(window);
    assert!(
        narrow_labels < labels - px(20.),
        "{narrow_labels:?} of {labels:?}"
    );
    assert!(
        (narrow_subject - subject).abs() < px(1.),
        "{narrow_subject:?} of {subject:?}"
    );
    // Narrower still: the labels are gone and the subject is cut.
    window.simulate_resize(size(narrow - px(200.), px(500.)));
    frame(window);
    let (cut_subject, cut_labels, _) = widths(window);
    assert!(cut_labels < px(1.), "{cut_labels:?}");
    assert!(cut_subject < subject, "{cut_subject:?} of {subject:?}");
    let _ = view;
}

/// UI-26: the subject of a merge is muted.
#[gpui_kit::test]
fn ui26_a_merge_is_muted(cx: &mut TestAppContext) {
    let source = Fake::new();
    let (view, window) = open(source.clone(), cx);
    start(&source, 0);
    let mut given = parts(0, 2, 2);
    given[0].commits[0].merge = true;
    for part in given {
        source.give(Fed::Part(part));
    }
    window.run_until_parked();
    let colors = window.update(|_, cx| {
        use gpui_kit::component::ActiveTheme as _;
        let theme = cx.theme().clone();
        let view = view.read(cx);
        (
            view.row_subject_color(0, cx) == Some(theme.muted_foreground),
            view.row_subject_color(1, cx) == Some(theme.foreground),
        )
    });
    assert_eq!(colors, (true, true));
}

/// UI-26: the files of the commit are under its root by folders with their counts; Left closes an open folder (on the
/// root it goes back to the log), Right opens a closed one, Enter opens or closes it; Collapse All leaves the root open.
#[gpui_kit::test]
fn ui26_the_folders_of_the_files_open_and_close_by_keys(cx: &mut TestAppContext) {
    let source = Fake::new();
    let (view, window) = open(source.clone(), cx);
    start(&source, 0);
    for part in parts(0, 5, 5) {
        source.give(Fed::Part(part));
    }
    window.run_until_parked();
    frame(window);
    let files = |window: &mut VisualTestContext| {
        let text = read(&view, window, LogView::panel_text);
        text.lines()
            .skip_while(|line| !line.starts_with('v') && !line.starts_with('>'))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let all = [
        "v work 3 files",
        "  v src 2 files",
        "    v views 1 file",
        "      A b.ts",
        "    M a.ts",
        "  R c.ts",
    ];
    assert_eq!(files(window), all);
    // Into the files: the first file is selected; up to its folder, Left closes it and stays on it.
    press(window, "enter");
    let place =
        |window: &mut VisualTestContext| window.update(|window, cx| view.read(cx).place(window));
    assert_eq!(place(window), Some(Place::Files));
    press(window, "up left");
    assert_eq!(
        files(window),
        [
            "v work 3 files",
            "  v src 2 files",
            "    > views 1 file",
            "    M a.ts",
            "  R c.ts"
        ]
    );
    press(window, "right");
    assert_eq!(files(window), all);
    press(window, "enter");
    assert_eq!(files(window)[2], "    > views 1 file");
    press(window, "enter");
    assert_eq!(files(window), all);
    // On the root Left goes back to the log.
    press(window, "up up left");
    assert_eq!(place(window), Some(Place::Log));
    // Collapse All and Expand All, as their commands do.
    window.update(|_, cx| view.update(cx, |view, cx| view.collapse_all(cx)));
    assert_eq!(
        files(window),
        ["v work 3 files", "  > src 2 files", "  R c.ts"]
    );
    window.update(|_, cx| view.update(cx, |view, cx| view.expand_all(cx)));
    assert_eq!(files(window), all);
}

/// UI-26, AR-4: typing in the field "Text or hash" never waits for the log: every key is a new reading in the
/// background that stops the one before, while the window draws; the status says that it searches; a query that is
/// not a regular expression is said.
#[gpui_kit::test]
fn ar4_ui26_typing_does_not_wait_for_the_reading(cx: &mut TestAppContext) {
    let source = Fake::new();
    let (view, window) = open(source.clone(), cx);
    start(&source, 0);
    for part in parts(0, 50, 50) {
        source.give(Fed::Part(part));
    }
    window.run_until_parked();
    let field = read(&view, window, |view| view.search_field().clone());
    window.update(|window, cx| field.update(cx, |field, cx| field.focus(window, cx)));
    for (typed, key) in ["l", "lo", "log"].into_iter().zip(["l", "o", "g"]) {
        let before = source.readings();
        window.update(|window, cx| window.press(key, cx));
        window.run_until_parked();
        frame(window);
        assert_eq!(
            source.readings(),
            before + 1,
            "{typed}: a new reading at once"
        );
        let readings = source.readings.lock().unwrap();
        assert!(
            readings[before - 1].stopped.load(Ordering::SeqCst),
            "{typed}"
        );
        let text = readings[before].filter.text.clone().unwrap();
        assert_eq!(text.query, typed);
    }
    // Down from the field goes into the log.
    let place =
        |window: &mut VisualTestContext| window.update(|window, cx| view.read(cx).place(window));
    assert_eq!(place(window), None, "in the field");
    window.update(|_, cx| {
        cx.bind_keys([KeyBinding::new(
            "down",
            gpui_kit::component::input::MoveDown,
            Some("Input"),
        )]);
    });
    press(window, "down");
    assert_eq!(place(window), Some(Place::Log));
    // Nothing came yet: the window is there and says that it searches.
    start(&source, 0);
    let mut found = parts(3, 5, 2).remove(0);
    found.graph = None;
    source.give(Fed::Part(found));
    window.run_until_parked();
    frame(window);
    assert_eq!(
        read(&view, window, LogView::status),
        "2 commits found, searching…"
    );
    // `.*` with a query that is not a regular expression.
    source.state.toggle_regex();
    window.update(|window, cx| field.update(cx, |field, cx| field.focus(window, cx)));
    window.update(|window, cx| window.press("(", cx));
    window.run_until_parked();
    source.give(Fed::WrongPattern(
        "regex parse error: unclosed group".into(),
    ));
    source.feed().close();
    window.run_until_parked();
    frame(window);
    let status = read(&view, window, LogView::status);
    assert_eq!(
        status,
        "This is not a regular expression: regex parse error: unclosed group"
    );
    assert_eq!(read(&view, window, LogView::len), 0);
}

/// UI-26, GIT-6: Show Commit of an annotation asks for a commit that the filters leave out: every filter goes, the
/// field "Text or hash" is emptied, and the commit is selected once the log of every branch has it.
#[gpui_kit::test]
fn ui26_show_commit_clears_every_filter(cx: &mut TestAppContext) {
    let source = Fake::new();
    let (view, window) = open(source.clone(), cx);
    source.state.set_query("nothing");
    source.state.set_path(Some("src".into()));
    window.run_until_parked();
    start(&source, 0);
    let mut flat = parts(0, 2, 2).remove(0);
    flat.graph = None;
    source.give(Fed::Part(flat));
    source.give(Fed::Done {
        took: std::time::Duration::ZERO,
    });
    window.run_until_parked();
    let field = read(&view, window, |view| view.search_field().clone());
    let typed = window.update(|_, cx| field.read(cx).value().to_string());
    assert_eq!(typed, "nothing", "the field shows the query of the state");
    source.state.select(id(40).to_string());
    window.run_until_parked();
    assert!(
        source.state.filter().is_empty(),
        "{:?}",
        source.state.filter()
    );
    let typed = window.update(|_, cx| field.read(cx).value().to_string());
    assert_eq!(typed, "");
    start(&source, 0);
    for part in parts(0, 50, 50) {
        source.give(Fed::Part(part));
    }
    window.run_until_parked();
    assert_eq!(read(&view, window, LogView::selected_commit), Some(id(40)));
}

/// UI-26: as on the picture of the reference, the branches are at the left the whole height of the window, their field
/// in one row with the bar of the filters at their right: the same top, the same height; the log and the panel of the
/// commit are under the bar. With the branches hidden the bar starts after their column of buttons.
#[gpui_kit::test]
fn ui26_the_bar_of_the_filters_is_right_of_the_branches_in_a_row_with_their_field(
    cx: &mut TestAppContext,
) {
    use webcyclone_builtin_git::{
        log::TreeRequest,
        views::log::branches::{PANEL_ID, SEARCH_ID as BRANCHES_SEARCH},
    };
    let source = Fake::new();
    let (_, window) = open(source.clone(), cx);
    start(&source, 0);
    for part in parts(0, 5, 5) {
        source.give(Fed::Part(part));
    }
    window.run_until_parked();
    frame(window);
    let bounds = |window: &mut VisualTestContext, id: &'static str| {
        window.update(|window, _| window.find(id).bounds())
    };
    let panel = bounds(window, PANEL_ID);
    let search = bounds(window, BRANCHES_SEARCH);
    let bar = bounds(window, "log-bar");
    let list = bounds(window, "log-list");
    assert!(panel.right() <= bar.left() + px(1.), "{panel:?} {bar:?}");
    assert!(
        (search.top() - bar.top()).abs() < px(1.),
        "{search:?} {bar:?}"
    );
    assert!(
        (search.size.height - bar.size.height).abs() < px(1.),
        "{search:?} {bar:?}"
    );
    assert!(
        panel.bottom() > bar.bottom() + px(100.),
        "the branches go down the window"
    );
    assert!(
        list.top() >= bar.bottom() - px(1.),
        "the log is under the bar"
    );
    assert!((list.left() - bar.left()).abs() < px(1.));
    // Hidden: the bar starts after the column of buttons.
    source.state.tree(TreeRequest::Toggle);
    window.run_until_parked();
    frame(window);
    let panel = bounds(window, PANEL_ID);
    let bar = bounds(window, "log-bar");
    assert!(panel.size.width < px(40.), "only the column: {panel:?}");
    assert!(
        (panel.right() - bar.left()).abs() < px(1.),
        "{panel:?} {bar:?}"
    );
}

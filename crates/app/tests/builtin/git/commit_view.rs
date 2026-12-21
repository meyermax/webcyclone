//! The window Commit and the flags of the groups of a difference (GIT-2, UI-2, step 6 of stage 3) without the
//! application (docs/decisions/0052, "how to test a view"): the state of the plugin made by the test, a host of
//! views of the test, the view in a window of the test. In the tests of the application, not of the plugin: the
//! test macro of GPUI quits the application, which Clippy forbids in a plugin.

use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, Mutex},
};

use gpui_kit::{
    AnyView, Context, Entity, Focusable as _, IntoElement, Render, TestAppContext,
    VisualTestContext, Window,
    base::actions::{
        Confirm, SelectDown, SelectFirst, SelectLast, SelectLeft, SelectPageDown, SelectRight,
        SelectUp,
    },
    px, size,
    test::TestWindowExt as _,
};
use webcyclone_builtin_git::{
    commit::{COMMIT, COMMIT_AND_PUSH, Change, Check, Commit, Kind, SHOW_COMMIT_DIFF, WINDOW},
    diff::{Changes, DiffKey, DiffSource, Problem, Revert, Side, Sides, commands::DIFF},
    failure::{Failure, Reason},
    views::{CommitView, CommitWindow, DiffView, add_with, commit::add},
};
use webcyclone_plugin_api::{BoxFuture, errors::ApiError, texts::Message};
use webcyclone_view_api::{NativeViews, ViewHost, testing::TestViewHost};

pub(crate) struct Holder(pub(crate) AnyView);

impl Render for Holder {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0.clone()
    }
}

/// The texts of the resources of the plugin.
pub(crate) fn host() -> Rc<TestViewHost> {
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

pub(crate) fn change(path: &str, kind: Kind) -> Change {
    Change {
        path: path.into(),
        in_project: path.into(),
        kind,
    }
}

/// The window Commit of a state, in a window of the test, with the focus in its tree.
fn open<'a>(
    commit: &Arc<Commit>,
    host: Rc<TestViewHost>,
    cx: &'a mut TestAppContext,
) -> (Entity<CommitView>, &'a mut VisualTestContext) {
    cx.update(gpui_kit::init);
    let mut views = NativeViews::new();
    add(&mut views, commit.clone());
    let factory = views.factory(WINDOW).unwrap().clone();
    let made = Rc::new(RefCell::new(None));
    let keep = made.clone();
    let host: Rc<dyn ViewHost> = host;
    let (_, window) = cx.add_window_view(|window, cx| {
        let view = factory("", &host, window, cx);
        let shown = view.view().clone();
        *keep.borrow_mut() = Some(view);
        Holder(shown)
    });
    window.simulate_resize(size(px(400.), px(600.)));
    let view = made.borrow_mut().take().unwrap();
    let whole: Entity<CommitWindow> = view.view().clone().downcast().unwrap();
    let entity: Entity<CommitView> = window.update(|_, cx| whole.read(cx).commit_tab().clone());
    window.update(|window, cx| {
        let focus = entity.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        window.render_frame(cx);
    });
    window.run_until_parked();
    (entity, window)
}

fn describe(view: &Entity<CommitView>, window: &mut VisualTestContext) -> String {
    window.update(|_, cx| view.read(cx).describe(cx))
}

fn act(window: &mut VisualTestContext, action: impl gpui_kit::Action) {
    window.dispatch_action(action);
    window.run_until_parked();
}

fn cursor(commit: &Commit) -> Option<String> {
    commit.lock().cursor.clone()
}

/// UI-2: what the window says before the changes are read, without a repository and without changes.
#[gpui_kit::test]
fn ui2_the_window_says_why_it_has_no_tree(cx: &mut TestAppContext) {
    let commit = Commit::new();
    let (view, window) = open(&commit, host(), cx);
    assert_eq!(describe(&view, window), "loading at \"\"");
    window.update(|window, _| assert!(window.try_find("commit-empty").is_some()));
    commit.no_repository();
    window.run_until_parked();
    assert_eq!(describe(&view, window), "no repository at \"\"");
    commit.set_changes(Vec::new());
    window.run_until_parked();
    assert_eq!(describe(&view, window), "no changes at \"\"");
    window.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("commit-empty").is_some());
        assert!(window.try_find("commit-tree").is_none());
    });
}

/// GIT-2, UI-2: the keys of the tree: Down and Up through the rows, Left collapses and goes to the parent,
/// Right expands and goes in, Home and End, Page Down; Space checks and unchecks; Enter runs Show Diff of the
/// file, or collapses a directory; a click on a flag and on the buttons.
#[gpui_kit::test]
fn git2_ui2_the_keys_the_flags_and_the_buttons_of_the_window(cx: &mut TestAppContext) {
    let commit = Commit::new();
    commit.set_changes(vec![
        change("src/a.ts", Kind::Modified),
        change("src/b.ts", Kind::Deleted),
        change("n.txt", Kind::Untracked),
    ]);
    // The tree by directories (UI-27: the window shows a list until the person groups the changes by directory).
    commit.set_grouped(true);
    let host = host();
    let (view, window) = open(&commit, host.clone(), cx);
    assert_eq!(describe(&view, window), "2 of 3 chosen at \"\"");
    // Changes, src/, a.ts, b.ts, Unversioned Files, n.txt.
    act(window, SelectDown);
    assert_eq!(cursor(&commit).as_deref(), Some("section:changes"));
    act(window, SelectDown);
    act(window, SelectDown);
    assert_eq!(cursor(&commit).as_deref(), Some("file:src/a.ts"));
    window.simulate_keystrokes("space");
    window.run_until_parked();
    assert_eq!(
        describe(&view, window),
        "1 of 3 chosen at \"file:src/a.ts\""
    );
    window.simulate_keystrokes("space");
    window.run_until_parked();
    assert_eq!(
        describe(&view, window),
        "2 of 3 chosen at \"file:src/a.ts\""
    );
    act(window, Confirm { secondary: false });
    assert_eq!(host.take_ran(), [SHOW_COMMIT_DIFF]);

    // Left: to the directory, then it collapses; Right expands it and goes in.
    act(window, SelectLeft);
    assert_eq!(
        cursor(&commit).as_deref(),
        Some("directory:section:changes:src")
    );
    act(window, SelectLeft);
    assert_eq!(commit.lock().rows().rows.len(), 4, "src/ is collapsed");
    act(window, SelectRight);
    act(window, SelectRight);
    assert_eq!(cursor(&commit).as_deref(), Some("file:src/a.ts"));
    // A directory: Enter collapses it, Space unchecks all that is in it.
    act(window, SelectUp);
    window.simulate_keystrokes("space");
    window.run_until_parked();
    assert_eq!(
        describe(&view, window),
        "0 of 3 chosen at \"directory:section:changes:src\""
    );
    act(window, Confirm { secondary: false });
    assert!(host.take_ran().is_empty());
    assert_eq!(commit.lock().rows().rows.len(), 4);
    act(window, SelectLast);
    assert_eq!(cursor(&commit).as_deref(), Some("file:n.txt"));
    act(window, SelectFirst);
    assert_eq!(cursor(&commit).as_deref(), Some("section:changes"));
    act(window, SelectPageDown);
    assert_eq!(
        cursor(&commit).as_deref(),
        Some("file:n.txt"),
        "a page is more than the rows"
    );

    // The flag of the section of the untracked files, clicked; the buttons run the commands of the registry.
    window.update(|window, cx| {
        window.render_frame(cx);
        window.click(("commit-check", 2usize), cx);
    });
    window.run_until_parked();
    assert_eq!(describe(&view, window), "1 of 3 chosen at \"file:n.txt\"");
    window.update(|window, cx| {
        window.render_frame(cx);
        window.click("commit-commit", cx);
        window.click("commit-and-push", cx);
    });
    window.run_until_parked();
    assert_eq!(host.take_ran(), [COMMIT, COMMIT_AND_PUSH]);
}

/// GIT-2: why a commit did not happen is said next to the buttons, the words of a hook all of them; a project
/// that is not trusted has the button that trusts it. The message the user types is the plugin's, and the field
/// is cleared when the plugin clears it after a commit.
#[gpui_kit::test]
fn git2_the_window_says_why_not_and_follows_the_message(cx: &mut TestAppContext) {
    let commit = Commit::new();
    commit.set_changes(vec![change("a.txt", Kind::Modified)]);
    let host = host();
    let (view, window) = open(&commit, host.clone(), cx);
    let hook = Failure {
        reason: Reason::HookRejected,
        text: "lint: 2 errors\n  a.txt:1 no semicolon".into(),
        code: Some(1),
    };
    commit.refused(hook);
    window.run_until_parked();
    window.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("commit-said").is_some());
        assert!(
            window.try_find("commit-git-words").is_some(),
            "the words of the hook"
        );
        assert!(window.try_find("commit-trust").is_none());
    });
    assert!(describe(&view, window).ends_with("refused: failures.hook-rejected"));
    commit.refused(Failure {
        reason: Reason::Untrusted,
        text: String::new(),
        code: None,
    });
    window.run_until_parked();
    window.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("commit-git-words").is_none());
        window.click("commit-trust", cx);
    });
    window.run_until_parked();
    assert_eq!(host.take_ran(), ["app.trust-project"]);

    // The field and the state of the plugin.
    let field = window.update(|_, cx| view.read(cx).message_field().clone());
    window.update(|window, cx| {
        let focus = field.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    });
    window.simulate_input("Fix it");
    window.run_until_parked();
    assert_eq!(commit.lock().message, "Fix it");
    let plan = commit.plan(false).unwrap();
    commit.committed(
        &plan,
        "1234567".into(),
        "Fix it".into(),
        &Default::default(),
    );
    window.run_until_parked();
    window.update(|_, cx| assert_eq!(field.read(cx).value(), ""));
}

/// AR-4, UI-2: a tree of ten thousand changed files draws the rows that are in sight only; End goes to the last
/// one and it is drawn.
#[gpui_kit::test]
fn ar4_ui2_thousands_of_changes_draw_the_rows_in_sight_only(cx: &mut TestAppContext) {
    let commit = Commit::new();
    let changes = (0..10_000)
        .map(|n| change(&format!("src/dir{}/file{n}.ts", n % 100), Kind::Modified))
        .collect();
    commit.set_changes(changes);
    let (view, window) = open(&commit, host(), cx);
    assert_eq!(describe(&view, window), "10000 of 10000 chosen at \"\"");
    // The list without directories (UI-27, decision 58): the section and the files.
    assert_eq!(commit.lock().rows().rows.len(), 1 + 10_000);
    // Grouped by directory, as before UI-27.
    commit.set_grouped(true);
    window.run_until_parked();
    let rows = commit.lock().rows().rows.len();
    assert_eq!(
        rows,
        1 + 1 + 100 + 10_000,
        "the section, src/, the directories, the files"
    );
    window.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(("commit-row", 0usize)).is_some());
        assert!(
            window.try_find(("commit-row", 60usize)).is_none(),
            "not in sight"
        );
        assert!(window.try_find(("commit-row", rows - 1)).is_none());
    });
    act(window, SelectLast);
    window.update(|window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(
            window.try_find(("commit-row", rows - 1)).is_some(),
            "the last one is drawn"
        );
        assert!(window.try_find(("commit-row", 0usize)).is_none());
    });
}

/// A source of differences of the test with the state of the window Commit.
struct Fake {
    changes: Arc<Changes>,
    sides: Mutex<Sides>,
    commit: Arc<Commit>,
}

impl DiffSource for Fake {
    fn read(&self, _: &DiffKey) -> BoxFuture<'static, Result<Sides, Problem>> {
        let sides = self.sides.lock().unwrap().clone();
        Box::pin(async move { Ok(sides) })
    }

    fn changes(&self) -> &Arc<Changes> {
        &self.changes
    }

    fn revert(
        &self,
        _: &str,
        _: Option<u32>,
        _: Revert,
    ) -> BoxFuture<'static, Result<(), ApiError>> {
        unreachable!("a tab of a commit reverts nothing")
    }

    fn take_line(&self, _: &DiffKey) -> Option<usize> {
        None
    }

    fn split(&self) -> bool {
        true
    }

    fn set_split(&self, _: bool) {}

    fn commit(&self) -> Option<Arc<Commit>> {
        Some(self.commit.clone())
    }
}

const PATH: &str = "src/a.ts";

fn sides(old: &str, new: &str) -> Sides {
    let side = |label: &str, text: &str| Side::bytes(PATH, Message::new(label), text.as_bytes());
    Sides {
        old: side("diff.side.head", old),
        new: side("diff.side.working", new),
        version: Some(1),
        language: "typescript".into(),
        untracked: false,
    }
}

/// GIT-2: a tab of a commit has a flag for each group in the lane of the markers; a click leaves the group out,
/// and the tree shows the file partly chosen; a new reading keeps the choice of a group that is still there;
/// the tree checking the file whole and unchecking it sets every flag.
#[gpui_kit::test]
fn git2_the_flags_of_the_groups_and_the_tree_agree(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let commit = Commit::new();
    commit.set_changes(vec![change(PATH, Kind::Modified)]);
    let source = Arc::new(Fake {
        changes: Changes::new(),
        sides: Mutex::new(sides("1\n2\n3\n4\n5\n6\n", "ONE\n2\n3\n4\n5\nSIX\n")),
        commit: commit.clone(),
    });
    let mut views = NativeViews::new();
    add_with(&mut views, source.clone());
    let factory = views.factory(DIFF).unwrap().clone();
    let made = Rc::new(RefCell::new(None));
    let keep = made.clone();
    let host: Rc<dyn ViewHost> = host();
    let key = DiffKey::for_commit(PATH).encode();
    let (_, window) = cx.add_window_view(|window, cx| {
        let view = factory(&key, &host, window, cx);
        let shown = view.view().clone();
        *keep.borrow_mut() = Some(view);
        Holder(shown)
    });
    window.simulate_resize(size(px(1000.), px(600.)));
    let view = made.borrow_mut().take().unwrap();
    let diff: Entity<DiffView> = view.view().clone().downcast().unwrap();
    window.run_until_parked();
    let chosen =
        |window: &mut VisualTestContext| window.update(|_, cx| diff.read(cx).chosen_groups());
    let check = || {
        let mut state = commit.lock();
        state
            .rows()
            .rows
            .iter()
            .find(|row| row.id == "file:src/a.ts")
            .map(|row| row.check)
    };
    assert_eq!(chosen(window), Some(vec![true, true]));
    window.update(|window, cx| {
        window.render_frame(cx);
        window.click(("diff-choose", 1usize), cx);
    });
    window.run_until_parked();
    assert_eq!(chosen(window), Some(vec![true, false]));
    assert_eq!(check(), Some(Check::Partial));
    assert!(
        window
            .update(|_, cx| diff.read(cx).summary(cx))
            .ends_with("chosen 1")
    );

    // A new group above, the left-out one is still left out.
    *source.sides.lock().unwrap() = sides("1\n2\n3\n4\n5\n6\n", "ONE\n2\nTHREE\n4\n5\nSIX\n");
    source.changes.everything();
    window.run_until_parked();
    assert_eq!(chosen(window), Some(vec![true, true, false]));

    // The tree checks the file that is partly chosen whole, then unchecks it: the flags follow, and the tab is
    // told to draw them again.
    let told = Rc::new(std::cell::Cell::new(0));
    let counted = told.clone();
    let _observed =
        window.update(|_, cx| cx.observe(&diff, move |_, _| counted.set(counted.get() + 1)));
    commit.toggle("file:src/a.ts");
    window.run_until_parked();
    assert!(told.get() > 0, "the tab is told");
    assert_eq!(chosen(window), Some(vec![true, true, true]));
    assert_eq!(check(), Some(Check::Checked));
    commit.toggle("file:src/a.ts");
    window.run_until_parked();
    assert_eq!(chosen(window), Some(vec![false, false, false]));
    assert_eq!(check(), Some(Check::Unchecked));
}

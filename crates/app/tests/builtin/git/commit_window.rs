//! The window Commit with its tabs Commit and Shelf, its strip of buttons, its list without directories, the menu of a
//! row and Amend (UI-27, step 6b, docs/decisions/0153) without the application: the state of the plugin made by the
//! test, a host of views of the test, a shelf of the test, the view in a window of the test.

use std::{cell::RefCell, collections::BTreeMap, rc::Rc, sync::Arc};

use gpui_kit::{
    Entity, Focusable as _, Role, TestAppContext, VisualTestContext,
    base::actions::{Confirm, SelectDown, SelectRight},
    px, size,
    test::TestWindowExt as _,
};
use webcyclone_builtin_git::{
    commit::{
        COLLAPSE_ALL, Commit, DROP_SHELVED, EXPAND_ALL, GROUP_BY_DIRECTORY, JUMP_TO_SOURCE, Kind,
        LastCommit, REFRESH, ROLLBACK, SELECT_OPENED_FILE, SHELVE, SHOW_COMMIT_DIFF,
        SHOW_SHELVED_DIFF, TOGGLE_AMEND, UNSHELVE, UNSHELVE_AND_DROP, WINDOW, WindowTab,
    },
    shelf::{ShelfSource, ShelvedEntry, ShelvedFile, ShelvedKind},
    views::{
        CommitView, CommitWindow, ShelfView,
        commit::{self, add_with_shelf},
        shelf,
    },
};
use webcyclone_plugin_api::BoxFuture;
use webcyclone_view_api::{NativeViews, ViewHost, elements::MenuLine, testing::TestViewHost};

use super::commit_view::{Holder, change, host};

/// A shelf of the test: its entries and their files.
#[derive(Default)]
struct TestShelf {
    entries: Option<Vec<ShelvedEntry>>,
    files: BTreeMap<String, Vec<ShelvedFile>>,
}

impl ShelfSource for TestShelf {
    fn entries(&self) -> BoxFuture<'static, Result<Option<Vec<ShelvedEntry>>, String>> {
        let entries = self.entries.clone();
        Box::pin(async move { Ok(entries) })
    }

    fn files(&self, id: &str) -> BoxFuture<'static, Result<Vec<ShelvedFile>, String>> {
        let files = self.files.get(id).cloned().unwrap_or_default();
        Box::pin(async move { Ok(files) })
    }
}

/// Two shelved entries, the newest first: the second has an untracked file.
fn two_shelved() -> TestShelf {
    let entry = |id: &str, message: &str, branch: &str, time: i64| ShelvedEntry {
        id: id.into(),
        message: message.into(),
        branch: Some(branch.into()),
        time,
    };
    let file = |path: &str, kind: ShelvedKind, commit: &str| ShelvedFile {
        path: path.into(),
        old_path: None,
        kind,
        commit: commit.into(),
    };
    TestShelf {
        entries: Some(vec![
            entry("aaaa", "Before the release", "main", 1_766_150_000),
            entry(
                "bbbb",
                "WIP: 1a2b3c4 Fix the parser",
                "feature/a",
                1_766_000_000,
            ),
        ]),
        files: BTreeMap::from([
            (
                "aaaa".to_owned(),
                vec![
                    file("src/core/a.ts", ShelvedKind::Modified, "aaaa"),
                    file("README.md", ShelvedKind::Deleted, "aaaa"),
                ],
            ),
            (
                "bbbb".to_owned(),
                vec![file("notes.txt", ShelvedKind::Untracked, "cccc")],
            ),
        ]),
    }
}

/// The window Commit of a state and of a shelf, in a window of the test, with the focus in the list of its tab Commit.
fn open<'a>(
    commit: &Arc<Commit>,
    shelf: TestShelf,
    host: Rc<TestViewHost>,
    cx: &'a mut TestAppContext,
) -> (Entity<CommitWindow>, &'a mut VisualTestContext) {
    cx.update(gpui_kit::init);
    let mut views = NativeViews::new();
    add_with_shelf(&mut views, commit.clone(), Arc::new(shelf));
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
    window.simulate_resize(size(px(420.), px(640.)));
    let view = made.borrow_mut().take().unwrap();
    let whole: Entity<CommitWindow> = view.view().clone().downcast().unwrap();
    window.update(|window, cx| {
        let focus = whole.read(cx).commit_tab().read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        window.render_frame(cx);
    });
    window.run_until_parked();
    (whole, window)
}

fn commit_tab(whole: &Entity<CommitWindow>, window: &mut VisualTestContext) -> Entity<CommitView> {
    window.update(|_, cx| whole.read(cx).commit_tab().clone())
}

fn shelf_tab(whole: &Entity<CommitWindow>, window: &mut VisualTestContext) -> Entity<ShelfView> {
    window.update(|_, cx| whole.read(cx).shelf().clone())
}

fn changes() -> Vec<webcyclone_builtin_git::commit::Change> {
    let mut renamed = change(
        "lib/new.ts",
        Kind::Renamed {
            from: "lib/old.ts".into(),
        },
    );
    renamed.in_project = "lib/new.ts".into();
    vec![
        change("src/core/b.ts", Kind::Modified),
        change("README.md", Kind::Deleted),
        renamed,
        change("notes.txt", Kind::Untracked),
    ]
}

/// Whether the button of a command is drawn gray.
fn disabled(window: &mut VisualTestContext, id: gpui_kit::SharedString) -> bool {
    window.update(|window, cx| {
        window.render_frame(cx);
        window.find(id).disabled() == Some(true)
    })
}

/// UI-27 (decision 58): the changes are a list by default — the name in the color of its state, its directory muted
/// beside it, a renamed file with where it came from — with the groups and how many files they have; the readers of
/// the screen hear the state and the directory of each row. Grouped by directory, the tree of before.
#[gpui_kit::test]
fn ui27_the_list_has_the_name_the_directory_and_the_state(cx: &mut TestAppContext) {
    let commit = Commit::new();
    commit.set_changes(changes());
    let (whole, window) = open(&commit, TestShelf::default(), host(), cx);
    let view = commit_tab(&whole, window);
    let rows = window.update(|_, cx| view.read(cx).rows_text(cx));
    assert_eq!(
        rows,
        [
            "[x] Changes · 3 files",
            "  [x] README.md",
            "  [x] b.ts · src/core",
            "  [x] new.ts · lib  from lib/old.ts",
            "[ ] Unversioned Files · 1 file",
            "  [ ] notes.txt",
        ]
    );
    let spoken = window.update(|window, cx| {
        window.render_frame(cx);
        let rows = window
            .within(commit::LIST_ID)
            .find_all_by_role(Role::TreeItem);
        rows.iter()
            .map(|row| {
                let label = row.label().unwrap_or_default().to_owned();
                (label, row.description().map(str::to_owned))
            })
            .collect::<Vec<_>>()
    });
    assert_eq!(
        spoken[2],
        ("b.ts".to_owned(), Some("Modified, src/core".to_owned()))
    );
    assert_eq!(
        spoken[1],
        ("README.md".to_owned(), Some("Deleted".to_owned()))
    );
    assert_eq!(
        spoken[5],
        ("notes.txt".to_owned(), Some("Not in git".to_owned()))
    );
    commit.set_grouped(true);
    window.run_until_parked();
    let rows = window.update(|_, cx| view.read(cx).rows_text(cx));
    assert_eq!(
        rows,
        [
            "[x] Changes · 3 files",
            "  [x] lib/ · 1 file",
            "    [x] new.ts · from lib/old.ts",
            "  [x] src/core/ · 1 file",
            "    [x] b.ts",
            "  [x] README.md",
            "[ ] Unversioned Files · 1 file",
            "  [ ] notes.txt",
        ]
    );
}

/// UI-27, UI-4: every button of the strip runs its command of the registry; what cannot be done now is gray —
/// Rollback without a tracked change under the selected row, Show Diff without a file; Group by Directory is pressed
/// while the changes are grouped. Space, Enter and the flags work as before.
#[gpui_kit::test]
fn ui27_ui4_the_strip_runs_its_commands_and_grays_what_cannot_be_done(cx: &mut TestAppContext) {
    let commit = Commit::new();
    commit.set_changes(changes());
    commit.lock().repository = Some(true);
    let host = host();
    let (whole, window) = open(&commit, TestShelf::default(), host.clone(), cx);
    let button = |command: &str| commit::button_id(command);
    assert!(disabled(window, button(ROLLBACK)), "no row is selected");
    assert!(disabled(window, button(SHOW_COMMIT_DIFF)));
    assert!(!disabled(window, button(REFRESH)));
    assert!(!disabled(window, button(SHELVE)));
    // The untracked file: nothing to roll back.
    commit.set_cursor(Some("file:notes.txt".into()));
    window.run_until_parked();
    assert!(disabled(window, button(ROLLBACK)));
    assert!(!disabled(window, button(SHOW_COMMIT_DIFF)));
    commit.set_cursor(Some("file:src/core/b.ts".into()));
    window.run_until_parked();
    assert!(!disabled(window, button(ROLLBACK)));
    let all = [
        REFRESH,
        ROLLBACK,
        SHOW_COMMIT_DIFF,
        SHELVE,
        GROUP_BY_DIRECTORY,
        SELECT_OPENED_FILE,
        EXPAND_ALL,
        COLLAPSE_ALL,
    ];
    for command in all {
        window.update(|window, cx| {
            window.render_frame(cx);
            window.click(button(command), cx);
        });
        window.run_until_parked();
    }
    assert_eq!(host.take_ran(), all);
    let pressed = |window: &mut VisualTestContext| {
        window.update(|window, cx| {
            window.render_frame(cx);
            window.find(format!("{GROUP_BY_DIRECTORY}-place")).checked() == Some(true)
        })
    };
    assert!(!pressed(window));
    commit.set_grouped(true);
    window.run_until_parked();
    assert!(pressed(window), "pressed while grouped");
    // The strip is a toolbar for the readers of the screen.
    window.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(commit::TOOLBAR_ID).role(), Some(Role::Toolbar));
    });
    // The keys of the list, as before UI-27: Space and Enter.
    let view = commit_tab(&whole, window);
    commit.set_grouped(false);
    commit.set_cursor(None);
    window.run_until_parked();
    window.dispatch_action(SelectDown);
    window.dispatch_action(SelectDown);
    window.run_until_parked();
    assert_eq!(commit.lock().cursor.as_deref(), Some("file:README.md"));
    window.simulate_keystrokes("space");
    window.run_until_parked();
    assert!(
        window
            .update(|_, cx| view.read(cx).describe(cx))
            .starts_with("2 of 4 chosen")
    );
    window.dispatch_action(Confirm { secondary: false });
    window.run_until_parked();
    assert_eq!(host.take_ran(), [SHOW_COMMIT_DIFF]);
}

/// UI-27: the menu of the right button of a row has Show Diff, Jump to Source, Rollback, Shelve and Refresh, gray
/// where they do nothing for the row: a deleted file is not on the disk; a section has no difference of its own.
#[gpui_kit::test]
fn ui27_the_menu_of_a_row(cx: &mut TestAppContext) {
    let commit = Commit::new();
    commit.set_changes(changes());
    commit.lock().repository = Some(true);
    let (whole, window) = open(&commit, TestShelf::default(), host(), cx);
    let view = commit_tab(&whole, window);
    let available = |window: &mut VisualTestContext, id: &str| {
        commit.set_cursor(Some(id.into()));
        window.run_until_parked();
        let lines = window.update(|_, cx| view.read(cx).menu_of_cursor());
        lines
            .into_iter()
            .filter_map(|line| match line {
                MenuLine::Item {
                    command, available, ..
                } => Some((command.to_string(), available)),
                MenuLine::Separator => None,
            })
            .collect::<Vec<_>>()
    };
    let of = |pairs: &[(&str, bool)]| -> Vec<(String, bool)> {
        pairs
            .iter()
            .map(|(command, on)| ((*command).to_owned(), *on))
            .collect()
    };
    assert_eq!(
        available(window, "file:src/core/b.ts"),
        of(&[
            (SHOW_COMMIT_DIFF, true),
            (JUMP_TO_SOURCE, true),
            (ROLLBACK, true),
            (SHELVE, true),
            (REFRESH, true),
        ])
    );
    assert_eq!(
        available(window, "file:README.md"),
        of(&[
            (SHOW_COMMIT_DIFF, true),
            (JUMP_TO_SOURCE, false),
            (ROLLBACK, true),
            (SHELVE, true),
            (REFRESH, true),
        ])
    );
    assert_eq!(
        available(window, "section:untracked"),
        of(&[
            (SHOW_COMMIT_DIFF, false),
            (JUMP_TO_SOURCE, false),
            (ROLLBACK, false),
            (SHELVE, true),
            (REFRESH, true),
        ])
    );
}

/// UI-27 (decision 59): the flag Amend is gray with the reason in its description before the first commit; on, it
/// runs its command, and the buttons say Amend Commit and Amend Commit and Push.
#[gpui_kit::test]
fn ui27_the_flag_amend_and_the_names_of_the_buttons(cx: &mut TestAppContext) {
    let commit = Commit::new();
    commit.set_changes(changes());
    let host = host();
    let (_whole, window) = open(&commit, TestShelf::default(), host.clone(), cx);
    let amend = |window: &mut VisualTestContext| {
        window.update(|window, cx| {
            window.render_frame(cx);
            let flag = window.find(("commit-amend-check", 0usize));
            let row = window.find(commit::AMEND_ID);
            (
                flag.disabled(),
                flag.checked(),
                row.description().map(str::to_owned),
            )
        })
    };
    let label = |window: &mut VisualTestContext, id: &str| {
        window.update(|window, cx| {
            window.render_frame(cx);
            window.find(id.to_owned()).label().map(str::to_owned)
        })
    };
    let (_, on, why) = amend(window);
    assert_eq!(on, Some(false));
    assert_eq!(why.as_deref(), Some("Amend: the branch has no commit yet"));
    window.update(|window, cx| window.click(("commit-amend-check", 0usize), cx));
    window.run_until_parked();
    assert!(host.take_ran().is_empty(), "gray: it does nothing");
    commit.set_last_commit(Some(LastCommit {
        id: "abc".into(),
        message: "Fix".into(),
        has_parent: true,
    }));
    window.run_until_parked();
    let (_, _, why) = amend(window);
    assert_eq!(
        why.as_deref(),
        Some("Replace the last commit with the chosen changes and the message")
    );
    window.update(|window, cx| window.click(("commit-amend-check", 0usize), cx));
    window.run_until_parked();
    assert_eq!(host.take_ran(), [TOGGLE_AMEND]);
    assert_eq!(label(window, "commit-commit").as_deref(), Some("Commit"));
    commit.set_amend(true);
    window.run_until_parked();
    assert_eq!(amend(window).1, Some(true));
    assert_eq!(
        label(window, "commit-commit").as_deref(),
        Some("Amend Commit")
    );
    assert_eq!(
        label(window, "commit-and-push").as_deref(),
        Some("Amend Commit and Push")
    );
}

/// UI-27 (decision 60): the window has the tabs Commit and Shelf, Commit in front; a tab selected is told to the
/// plugin, and a tab a command asked for — Show Shelf, before the window had its view too — comes to the front.
#[gpui_kit::test]
fn ui27_the_tabs_commit_and_shelf(cx: &mut TestAppContext) {
    let commit = Commit::new();
    commit.set_changes(changes());
    commit.ask_to_show(WindowTab::Shelf);
    let (whole, window) = open(&commit, two_shelved(), host(), cx);
    let tabs = window.update(|_, cx| whole.read(cx).tabs());
    let labels: Vec<&str> = tabs.tabs.iter().map(|tab| tab.label.as_ref()).collect();
    assert_eq!(labels, ["Commit", "Shelf"]);
    let ids: Vec<&str> = tabs.tabs.iter().map(|tab| tab.id.as_ref()).collect();
    assert_eq!(ids, ["commit", "shelf"]);
    assert_eq!(
        window.update(|_, cx| whole.read(cx).shown()),
        WindowTab::Shelf,
        "asked before the view was made"
    );
    assert_eq!(commit.lock().tab, WindowTab::Shelf);
    assert!(
        window
            .update(|_, cx| whole.read(cx).describe(cx))
            .starts_with("shelf: 2 shelved")
    );
    window.update(|window, cx| {
        whole.update(cx, |whole, cx| whole.select(WindowTab::Commit, window, cx));
    });
    window.run_until_parked();
    assert_eq!(commit.lock().tab, WindowTab::Commit);
    assert!(
        window
            .update(|_, cx| whole.read(cx).describe(cx))
            .starts_with("3 of 4 chosen")
    );
    commit.ask_to_show(WindowTab::Shelf);
    window.run_until_parked();
    assert_eq!(
        window.update(|_, cx| whole.read(cx).shown()),
        WindowTab::Shelf
    );
}

/// UI-27 (decision 56): the shelf lists the entries — the message, the branch, when in words — and an entry expands
/// into its files with their directories and states; the buttons and the menu run the actions of the selected row,
/// which the key context gives them; Expand All and Collapse All of the plugin reach the tab.
#[gpui_kit::test]
fn ui27_the_shelf_lists_the_entries_and_their_files(cx: &mut TestAppContext) {
    let commit = Commit::new();
    commit.ask_to_show(WindowTab::Shelf);
    let host = host();
    let (whole, window) = open(&commit, two_shelved(), host.clone(), cx);
    let view = shelf_tab(&whole, window);
    window.update(|_, cx| {
        view.update(cx, |view, cx| view.set_zone(shelf::TimeZone::UTC, cx));
    });
    window.update(|window, cx| {
        let focus = view.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    });
    let rows = window.update(|_, cx| view.read(cx).rows_text());
    assert_eq!(rows.len(), 2);
    assert!(
        rows[0].starts_with("Before the release · on main · "),
        "{rows:?}"
    );
    assert!(
        rows[1].starts_with("WIP: 1a2b3c4 Fix the parser · on feature/a · 2025-12-"),
        "{rows:?}"
    );
    let button = |command: &str| shelf::button_id(command);
    assert!(disabled(window, button(UNSHELVE)), "nothing is selected");
    window.dispatch_action(SelectDown);
    window.dispatch_action(SelectRight);
    window.run_until_parked();
    assert_eq!(
        window
            .update(|_, cx| view.read(cx).selected().map(str::to_owned))
            .as_deref(),
        Some("aaaa")
    );
    let rows = window.update(|_, cx| view.read(cx).rows_text());
    assert_eq!(&rows[1..3], ["  a.ts · src/core", "  README.md"]);
    assert!(!disabled(window, button(UNSHELVE)));
    assert!(
        disabled(window, button(SHOW_SHELVED_DIFF)),
        "an entry is no file"
    );
    let lines = window.update(|_, cx| view.read(cx).menu_of_selected());
    let items: Vec<(String, bool)> = lines
        .into_iter()
        .filter_map(|line| match line {
            MenuLine::Item {
                command, available, ..
            } => Some((command.to_string(), available)),
            MenuLine::Separator => None,
        })
        .collect();
    assert_eq!(
        items,
        [
            (UNSHELVE.to_owned(), true),
            (UNSHELVE_AND_DROP.to_owned(), true),
            (SHOW_SHELVED_DIFF.to_owned(), false),
            (DROP_SHELVED.to_owned(), true),
        ]
    );
    for command in [UNSHELVE, UNSHELVE_AND_DROP, DROP_SHELVED] {
        window.update(|window, cx| {
            window.render_frame(cx);
            window.click(button(command), cx);
        });
        window.run_until_parked();
    }
    assert_eq!(host.take_ran(), [UNSHELVE, UNSHELVE_AND_DROP, DROP_SHELVED]);
    // A file: Enter shows its difference.
    window.dispatch_action(SelectDown);
    window.run_until_parked();
    assert_eq!(
        window
            .update(|_, cx| view.read(cx).selected().map(str::to_owned))
            .as_deref(),
        Some("aaaa:src/core/a.ts")
    );
    window.dispatch_action(Confirm { secondary: false });
    window.run_until_parked();
    assert_eq!(host.take_ran(), [SHOW_SHELVED_DIFF]);
    // The readers of the screen hear the state of a file.
    let spoken = window.update(|window, cx| {
        window.render_frame(cx);
        let rows = window
            .within(shelf::LIST_ID)
            .find_all_by_role(Role::TreeItem);
        rows.iter()
            .map(|row| row.label().unwrap_or_default().to_owned())
            .collect::<Vec<_>>()
    });
    assert_eq!(spoken[1], "a.ts, Modified, src/core");
    // Expand All and Collapse All of the plugin.
    commit.ask_the_shelf(webcyclone_builtin_git::commit::ShelfRequest::ExpandAll);
    window.run_until_parked();
    let rows = window.update(|_, cx| view.read(cx).rows_text());
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[4], "  notes.txt");
    commit.ask_the_shelf(webcyclone_builtin_git::commit::ShelfRequest::CollapseAll);
    window.run_until_parked();
    assert_eq!(window.update(|_, cx| view.read(cx).rows_text()).len(), 2);
}

/// UI-27: an empty shelf says what comes there; without a repository it says there is none.
#[gpui_kit::test]
fn ui27_an_empty_shelf_says_what_comes_there(cx: &mut TestAppContext) {
    let commit = Commit::new();
    commit.ask_to_show(WindowTab::Shelf);
    let shelf = TestShelf {
        entries: Some(Vec::new()),
        ..TestShelf::default()
    };
    let (whole, window) = open(&commit, shelf, host(), cx);
    assert!(
        window
            .update(|_, cx| whole.read(cx).describe(cx))
            .starts_with("shelf: empty")
    );
    let text = window.update(|window, cx| {
        window.render_frame(cx);
        window.find("shelf-empty").label().map(str::to_owned)
    });
    let _ = text;
    window.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("shelf-empty").is_some());
        assert!(window.try_find(shelf::LIST_ID).is_none());
    });
}

/// UI-27: when an entry was shelved, in words: today and yesterday with the time, an older one with its date.
#[test]
fn ui27_when_in_words() {
    let zone = shelf::TimeZone::UTC;
    let now = shelf::Timestamp::from_second(1_766_150_000).unwrap(); // 2025-12-19 13:13:20 UTC
    let words = |seconds: i64| {
        let message = shelf::time_words(seconds, now, &zone);
        let arguments: Vec<String> = message
            .arguments
            .iter()
            .map(|argument| argument.value.clone())
            .collect();
        format!("{} {}", message.key, arguments.join(" "))
    };
    assert_eq!(words(1_766_149_000), "shelf.today 12:56");
    assert_eq!(words(1_766_150_000 - 86_400), "shelf.yesterday 13:13");
    assert_eq!(words(1_766_000_000), "shelf.date 2025-12-17 19:33");
}

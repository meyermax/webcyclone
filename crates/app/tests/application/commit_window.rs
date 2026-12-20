//! The window Commit with its tabs, its strip and its shelf in the application (UI-27, step 6b, docs/decisions/0153):
//! the tabs Commit and Shelf in the title of the window, by the mechanism of the window Git (UI-25); Show Shelf; the
//! commands of the window from Find Action, by the keys of the keymap data and from the buttons of the core's real
//! host — the place of the scenario where these commands are checked (`AVAILABLE_ELSEWHERE` of `scenario.rs`). With
//! the plugin `git` and its views and the system `git` of the test.

use gpui_kit::{Entity, Role, TestAppContext, test::TestWindowExt as _};
use webcyclone_builtin_git::{
    commit::{
        COLLAPSE_ALL, EXPAND_ALL, GROUP_BY_DIRECTORY, JUMP_TO_SOURCE, REFRESH, ROLLBACK,
        SELECT_OPENED_FILE, SHELVE, SHOW_SHELF, SHOW_SHELVED_DIFF, TOGGLE_AMEND, UNSHELVE,
        UNSHELVE_AND_DROP, WINDOW, WindowTab,
    },
    views::{ShelfView, commit as commit_view, shelf as shelf_view},
};
use webcyclone_core::{Condition, ContextKeys};
use webcyclone_ui::{
    content_tabs_id,
    pick_lists::{CONFIRM_CANCEL_ID, CONFIRM_DO_ID, CONFIRM_TITLE_ID},
};

use crate::{
    commit::{git, plugin, repository, summary, window_view, with_git_views},
    support::{FILE, Running},
};

/// The text of [`FILE`] in HEAD.
const HEAD: &str = "let a;\nlet b;\nlet c;\n";

fn holds(context: &ContextKeys, condition: &str) -> bool {
    Condition::parse(condition).unwrap().holds(context)
}

fn shown_tab(running: &Running) -> WindowTab {
    let view = window_view(running).expect("the window Commit has its view");
    running.cx.borrow().read(|cx| view.read(cx).shown())
}

fn shelf(running: &Running) -> Entity<ShelfView> {
    let view = window_view(running).expect("the window Commit has its view");
    running.cx.borrow().read(|cx| view.read(cx).shelf().clone())
}

fn shelf_said(running: &Running) -> String {
    let view = shelf(running);
    running.cx.borrow().read(|cx| view.read(cx).describe())
}

/// The tabs of the title of the window as a reader of the screen hears them: the label, and whether it is selected.
fn tabs_read(running: &Running) -> Vec<(String, bool)> {
    let tabs = running.update(|window, _| {
        window
            .within(content_tabs_id(WINDOW))
            .find_all_by_role(Role::Tab)
    });
    let tabs = tabs.iter().map(|tab| {
        let label = tab.label().unwrap_or_default().to_owned();
        (label, tab.selected() == Some(true))
    });
    tabs.collect()
}

fn shown_label(running: &Running, id: &'static str) -> Option<String> {
    running.update(|window, _| {
        let found = window.try_find(id)?;
        Some(found.label().unwrap_or_default().to_owned())
    })
}

fn click(running: &Running, id: impl Into<gpui_kit::ElementId>) {
    let id = id.into();
    running.update(|window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    });
    running.settle();
}

/// A trusted repository with [`FILE`] changed, the window Commit shown with the focus in its list on the file.
fn started(
    cx: &mut TestAppContext,
) -> (
    std::rc::Rc<crate::support::Profile>,
    Running,
    tempfile::TempDir,
) {
    let (profile, running, home) = repository(HEAD, cx);
    let root = profile.project().to_owned();
    std::fs::write(root.join(FILE), HEAD.replace("let a;", "let A;")).unwrap();
    running.app.watcher.saw(&root.join(FILE), false);
    running.wait_for_the_plugin("the changes are known", |running| {
        running.known_changes().first().map(String::as_str) == Some("src/main.ts Modified")
    });
    running.execute("git.toggle-commit-window", Vec::new());
    running.wait_for_the_plugin("the window shows the changes", |running| {
        summary(running).is_some_and(|summary| summary.starts_with("1 of"))
    });
    running.focus_tool_window(WINDOW);
    // The section, then the file: the list has no directories.
    running.press("down down");
    assert_eq!(
        plugin().commit().lock().cursor.as_deref(),
        Some("file:src/main.ts")
    );
    (profile, running, home)
}

/// UI-27 (decision 60): the window Commit has the tabs Commit and Shelf in its title, Commit in front; Next Tab of
/// Tool Window goes to Shelf and its key context says so; Show Shelf, from Find Action anywhere, shows the window
/// with the shelf in front and the focus in it.
#[gpui_kit::test]
fn ui27_the_tabs_commit_and_shelf_in_the_title_and_show_shelf(cx: &mut TestAppContext) {
    let (_profile, running, _home) = started(cx);
    assert_eq!(
        tabs_read(&running),
        [("Commit".to_owned(), true), ("Shelf".to_owned(), false)]
    );
    // The name of the window is its first tab: it is not said twice in the title, as on the picture of the owner.
    assert!(
        running
            .update(|window, _| window.try_find(webcyclone_ui::tool_window_name_id(WINDOW)))
            .is_none()
    );
    assert!(holds(
        &running.context(),
        "tool-window == git.commit-window && tool-window-tab == commit"
    ));
    let next = running.shortcut("ui.next-tool-window-tab");
    running.press_keys(&next);
    assert_eq!(shown_tab(&running), WindowTab::Shelf);
    assert!(holds(
        &running.context(),
        "tool-window-tab == shelf && git-shelf"
    ));
    running.wait_for_the_plugin("the shelf is read", |running| {
        shelf_said(running).starts_with("empty")
    });
    assert_eq!(
        tabs_read(&running),
        [("Commit".to_owned(), false), ("Shelf".to_owned(), true)]
    );
    running.press_keys(&next);
    assert_eq!(shown_tab(&running), WindowTab::Commit);
    // Show Shelf from the editor.
    running.open_file(FILE);
    assert!(!holds(&running.context(), "tool-window"));
    running.run_from_palette("Show Shelf");
    assert_eq!(shown_tab(&running), WindowTab::Shelf);
    assert!(
        holds(
            &running.context(),
            "tool-window == git.commit-window && git-shelf"
        ),
        "with the focus"
    );
    assert!(summary(&running).is_some_and(|summary| summary.starts_with("shelf: empty")));
}

/// UI-27, UI-1, UI-4: the commands of the tab Commit run from Find Action, by the keys of the keymap data and from the
/// buttons of the strip: Rollback asks and then rolls back, Shelve asks for a message, Amend takes the message of the
/// last commit, Jump to Source opens the file, Select Opened File selects it, Group by Directory groups, Expand All
/// and Collapse All, Refresh.
#[gpui_kit::test]
fn ui27_the_commands_of_the_tab_commit_from_find_action_the_keys_and_the_buttons(
    cx: &mut TestAppContext,
) {
    let (profile, running, _home) = started(cx);
    let root = profile.project().to_owned();

    // Rollback: Find Action asks; Cancel keeps the change; the keys ask again, and the button of the question rolls
    // back.
    running.run_from_palette("Rollback…");
    assert_eq!(
        shown_label(&running, CONFIRM_TITLE_ID).as_deref(),
        Some("Rollback")
    );
    click(&running, CONFIRM_CANCEL_ID);
    assert_eq!(
        std::fs::read_to_string(root.join(FILE)).unwrap(),
        HEAD.replace("let a;", "let A;")
    );
    if cfg!(target_os = "macos") {
        let keys = running.app.keymap.keymap();
        let keys: Vec<String> = keys
            .shortcuts(ROLLBACK)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(keys, ["alt-cmd-z"], "vcs.rollback of the data");
    }
    running.focus_tool_window(WINDOW);
    running.press_keys(&running.shortcut(ROLLBACK));
    assert_eq!(
        shown_label(&running, CONFIRM_TITLE_ID).as_deref(),
        Some("Rollback")
    );
    click(&running, CONFIRM_DO_ID);
    running.wait_for_the_plugin("the file is rolled back", |_| {
        std::fs::read_to_string(root.join(FILE)).unwrap() == HEAD
    });
    // A change again, for the rest.
    std::fs::write(root.join(FILE), HEAD.replace("let b;", "let B;")).unwrap();
    running.app.watcher.saw(&root.join(FILE), false);
    running.wait_for_the_plugin("the change is known", |running| {
        summary(running).is_some_and(|summary| summary.starts_with("1 of"))
    });
    running.focus_tool_window(WINDOW);
    plugin()
        .commit()
        .set_cursor(Some("file:src/main.ts".into()));

    // Shelve with an empty message: the field asks for one.
    running.press_keys(&running.shortcut(SHELVE));
    assert_eq!(
        running.text_prompt_title().as_deref(),
        Some("Shelve Changes")
    );
    running.press("escape");
    running.focus_tool_window(WINDOW);
    running.run_from_palette("Shelve Changes…");
    assert_eq!(
        running.text_prompt_title().as_deref(),
        Some("Shelve Changes")
    );
    running.press("escape");

    // Amend by its keys and from Find Action.
    running.wait_for_the_plugin("the last commit is known", |_| {
        plugin().commit().lock().last_commit.is_some()
    });
    running.focus_tool_window(WINDOW);
    running.press_keys(&running.shortcut(TOGGLE_AMEND));
    assert!(plugin().commit().lock().amend);
    assert_eq!(plugin().commit().lock().message, "first");
    running.run_from_palette("Amend Commit");
    assert!(!plugin().commit().lock().amend);
    assert_eq!(plugin().commit().lock().message, "");

    // Group by Directory, Expand All and Collapse All from Find Action and from their buttons.
    running.focus_tool_window(WINDOW);
    running.run_from_palette("Group Changes by Directory");
    assert!(plugin().commit().lock().grouped);
    click(&running, commit_view::button_id(GROUP_BY_DIRECTORY));
    assert!(
        !plugin().commit().lock().grouped,
        "the button groups no more"
    );
    running.run_from_palette("Collapse All in Commit Window");
    assert_eq!(
        plugin().commit().lock().rows().rows.len(),
        1,
        "the section only"
    );
    click(&running, commit_view::button_id(EXPAND_ALL));
    assert_eq!(plugin().commit().lock().rows().rows.len(), 2);
    click(&running, commit_view::button_id(COLLAPSE_ALL));
    assert_eq!(plugin().commit().lock().rows().rows.len(), 1);
    running.run_from_palette("Expand All in Commit Window");
    assert_eq!(plugin().commit().lock().rows().rows.len(), 2);

    // Jump to Source by its keys: the file opens in the editor; Select Opened File selects it again.
    plugin()
        .commit()
        .set_cursor(Some("file:src/main.ts".into()));
    running.focus_tool_window(WINDOW);
    running.press_keys(&running.shortcut(JUMP_TO_SOURCE));
    running.wait_for_the_plugin("the file is open", |running| {
        running
            .documents()
            .iter()
            .any(|document| document.0 == FILE)
    });
    plugin().commit().set_cursor(None);
    running.focus_tool_window(WINDOW);
    running.run_from_palette("Select Opened File in Changes");
    assert_eq!(
        plugin().commit().lock().cursor.as_deref(),
        Some("file:src/main.ts")
    );
    plugin().commit().set_cursor(None);
    click(&running, commit_view::button_id(SELECT_OPENED_FILE));
    assert_eq!(
        plugin().commit().lock().cursor.as_deref(),
        Some("file:src/main.ts")
    );
    // Refresh: from Find Action and from its button, the shelf is read again.
    let news = plugin().commit().lock().shelf_news;
    running.run_from_palette("Refresh Commit Window");
    click(&running, commit_view::button_id(REFRESH));
    assert!(plugin().commit().lock().shelf_news >= news + 2);
    // Jump to Source from Find Action too.
    running.focus_tool_window(WINDOW);
    plugin()
        .commit()
        .set_cursor(Some("file:src/main.ts".into()));
    running.run_from_palette("Jump to Source of Change");
}

/// UI-27, UI-1, UI-4: the actions of the tab Shelf run on the selected entry or file from Find Action, by the keys of
/// the keymap data and from the buttons of its strip: Show Diff of a file opens its difference, Unshelve applies,
/// Unshelve and Drop applies and drops, Drop asks first; Expand All and Collapse All of the window reach the shelf.
#[gpui_kit::test]
fn ui27_the_actions_of_the_shelf_from_find_action_the_keys_and_the_buttons(
    cx: &mut TestAppContext,
) {
    let (profile, running, _home) = started(cx);
    let root = profile.project().to_owned();
    git(&root, &["stash", "push", "-q", "-m", "Saved"]);
    running.app.watcher.saw(&root.join(FILE), false);
    running.execute(SHOW_SHELF, Vec::new());
    running.execute(REFRESH, Vec::new());
    running.wait_for_the_plugin("the shelf has the entry", |running| {
        shelf_said(running).starts_with("1 shelved")
    });
    running.focus_tool_window(WINDOW);
    running.press("down");
    let selected = |running: &Running| {
        let view = shelf(running);
        running
            .cx
            .borrow()
            .read(|cx| view.read(cx).selected().map(str::to_owned))
    };
    let entry = selected(&running).expect("the entry is selected");
    // Expand All of the window: the files of the entry.
    running.run_from_palette("Expand All in Commit Window");
    running.wait_for_the_plugin("the files of the entry are read", |running| {
        let view = shelf(running);
        running
            .cx
            .borrow()
            .read(|cx| view.read(cx).rows_text().len())
            == 2
    });
    running.press("down");
    assert_eq!(selected(&running), Some(format!("{entry}:src/main.ts")));
    running.press_keys(&running.shortcut(SHOW_SHELVED_DIFF));
    running.wait_for_the_plugin("the difference of the shelved file", |running| {
        crate::diff::summaries(running)
            .iter()
            .any(|summary| summary.contains(&entry))
    });
    running.focus_tool_window(WINDOW);
    running.run_from_palette("Collapse All in Commit Window");
    let view = shelf(&running);
    assert_eq!(
        running
            .cx
            .borrow()
            .read(|cx| view.read(cx).rows_text().len()),
        1
    );
    // Unshelve by its keys: the change is back, the entry stays.
    running.focus_tool_window(WINDOW);
    running.press_keys(&running.shortcut(UNSHELVE));
    running.wait_for_the_plugin("the entry is applied", |_| {
        std::fs::read_to_string(root.join(FILE)).unwrap() == HEAD.replace("let a;", "let A;")
    });
    git(&root, &["checkout", "--", FILE]);
    // Drop from Find Action asks first; Cancel keeps it.
    running.focus_tool_window(WINDOW);
    running.run_from_palette("Drop Shelved Changes…");
    assert!(shown_label(&running, CONFIRM_TITLE_ID).is_some());
    click(&running, CONFIRM_CANCEL_ID);
    // Unshelve and Drop from its button.
    running.focus_tool_window(WINDOW);
    click(&running, shelf_view::button_id(UNSHELVE_AND_DROP));
    running.wait_for_the_plugin("the entry is applied and dropped", |_| {
        git(&root, &["stash", "list"]).is_empty()
    });
    assert_eq!(
        std::fs::read_to_string(root.join(FILE)).unwrap(),
        HEAD.replace("let a;", "let A;")
    );
}

/// UI-27 (decision 58): Group Changes by Directory is kept for the next start of the project: the window shows the
/// tree again then.
#[gpui_kit::test]
fn ui27_the_grouping_by_directory_is_kept_for_the_next_start(cx: &mut TestAppContext) {
    let (profile, running, _home) = started(cx);
    running.focus_tool_window(WINDOW);
    running.run_from_palette("Group Changes by Directory");
    assert!(plugin().commit().lock().grouped);
    running
        .app
        .runner
        .run("app.close-project", &running.context());
    running.settle();
    let startup = webcyclone_app::Startup {
        register_plugins_with_views: with_git_views,
        ..profile.startup()
    };
    let again = profile.start_with(startup, cx);
    again.app.trust.set(true);
    again.execute("git.toggle-commit-window", Vec::new());
    let rows = |running: &Running| {
        let Some(view) = window_view(running) else {
            return Vec::new();
        };
        running.cx.borrow().read(|cx| {
            let tab = view.read(cx).commit_tab().clone();
            tab.read(cx).rows_text(cx)
        })
    };
    again.wait_for_the_plugin("the tree of directories at the next start", |running| {
        rows(running)
            .iter()
            .any(|row| row.trim_start().starts_with("[x] src/"))
    });
}

/// The summaries of the tabs of differences, which say the file of each and its place in its list (`DiffView::summary`).
fn diff_shown(running: &Running) -> Vec<String> {
    crate::diff::summaries(running)
}

/// UI-27 with UI-28 (decision 62, docs/decisions/0153, 0154): the tab of a difference opened from the window Commit goes
/// through the files in the order the window shows them — by name in the list, under their directories in the tree —
/// and follows when the person changes the view; opened from the tab Shelf, through the files of the entry, its
/// untracked files too.
#[gpui_kit::test]
fn ui27_the_files_of_a_difference_are_the_ones_of_the_window_in_its_order(cx: &mut TestAppContext) {
    use webcyclone_builtin_git::diff::commands::NEXT_FILE;

    let (profile, running, _home) = repository(HEAD, cx);
    let root = profile.project().to_owned();
    std::fs::write(root.join("b.ts"), "let b;\n").unwrap();
    git(&root, &["add", "b.ts"]);
    git(&root, &["commit", "-q", "-m", "b"]);
    std::fs::write(root.join("b.ts"), "let B;\n").unwrap();
    std::fs::write(root.join(FILE), HEAD.replace("let a;", "let A;")).unwrap();
    std::fs::write(root.join(crate::support::OTHER_FILE), "let O;\n").unwrap();
    for path in ["b.ts", FILE, crate::support::OTHER_FILE] {
        running.app.watcher.saw(&root.join(path), false);
    }
    running.wait_for_the_plugin("the three changes are known", |running| {
        running.known_changes()
            == [
                "b.ts Modified",
                "src/main.ts Modified",
                "src/other.ts Modified",
            ]
    });
    running.execute("git.toggle-commit-window", Vec::new());
    plugin()
        .commit()
        .set_cursor(Some("file:src/main.ts".into()));
    running.execute("git.show-commit-diff", Vec::new());
    let at = |running: &Running, path: &str, place: &str| {
        diff_shown(running).iter().any(|shown| {
            shown.contains(&format!(" {path}")) && shown.contains(&format!(" file {place} "))
        })
    };
    // The list by name: b.ts, main.ts, other.ts.
    running.wait_for_the_plugin("main.ts, the second of the list", |running| {
        at(running, "src/main.ts", "2/3")
    });
    running.press_shortcut(NEXT_FILE);
    running.wait_for_the_plugin("other.ts after it", |running| {
        at(running, "src/other.ts", "3/3")
    });
    // Grouped by directory: main.ts, other.ts, b.ts; the tab follows the window.
    plugin().commit().set_grouped(true);
    running.wait_for_the_plugin("other.ts the second in the tree", |running| {
        at(running, "src/other.ts", "2/3")
    });
    running.press_shortcut(NEXT_FILE);
    running.wait_for_the_plugin("b.ts last in the tree", |running| {
        at(running, "b.ts", "3/3")
    });

    // The shelf: an entry with the three files and an untracked one.
    std::fs::write(root.join("n.txt"), "new\n").unwrap();
    git(&root, &["stash", "push", "-q", "-u", "-m", "Saved"]);
    running.execute(SHOW_SHELF, Vec::new());
    running.execute(REFRESH, Vec::new());
    running.wait_for_the_plugin("the shelf has the entry", |running| {
        shelf_said(running).starts_with("1 shelved")
    });
    running.focus_tool_window(WINDOW);
    running.press("down");
    running.run_from_palette("Expand All in Commit Window");
    running.wait_for_the_plugin("the files of the entry", |running| {
        let view = shelf(running);
        running
            .cx
            .borrow()
            .read(|cx| view.read(cx).rows_text().len())
            == 5
    });
    running.press("down");
    running.press_keys(&running.shortcut(SHOW_SHELVED_DIFF));
    running.wait_for_the_plugin("b.ts, the first of the entry", |running| {
        at(running, "b.ts", "1/4")
    });
    for (path, place) in [
        ("src/main.ts", "2/4"),
        ("src/other.ts", "3/4"),
        ("n.txt", "4/4"),
    ] {
        running.press_shortcut(NEXT_FILE);
        running.wait_for_the_plugin(path, |running| at(running, path, place));
    }
}

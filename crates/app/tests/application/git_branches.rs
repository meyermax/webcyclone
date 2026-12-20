//! The tree of the branches at the left of the log of the window Git with the real plugin git (UI-24, step 6b,
//! docs/decisions/0149): a real repository with folders of branches, a remote, an upstream with commits on both sides
//! and a tag; the tree, its search, its selection as the filter of the log, its menu, its column of buttons, its width
//! and whether it is hidden for the next start. The plugin reads git on threads of its own: these tests allow the
//! executor of GPUI to wait for them and wait in real time.

use std::{
    cell::Cell,
    path::Path,
    process::Command,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{Entity, Modifiers, TestAppContext, px, test::TestWindowExt as _};
use tempfile::TempDir;
use webcyclone_builtin_git::{
    branch_actions as actions,
    log::commands::{FILTER_BRANCH, TOGGLE, WINDOW},
    views::{
        GitWindow, LogView,
        log::branches::{self, BranchesPanel},
    },
};
use webcyclone_core::api::commands::Argument;
use webcyclone_view_api::elements::MenuLine;

use crate::support::{Profile, Running};

/// `git` with a configuration of the test, each commit a minute after the one before.
struct Git {
    home: TempDir,
    clock: Cell<i64>,
}

impl Git {
    fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(
            home.path().join("gitconfig"),
            "[user]\n\tname = Tester\n\temail = tester@example.org\n[init]\n\tdefaultBranch = main\n\
             [core]\n\tautocrlf = false\n",
        )
        .unwrap();
        Self {
            home,
            clock: Cell::new(1_700_000_000),
        }
    }

    fn run(&self, directory: &Path, arguments: &[&str]) -> String {
        let home = self.home.path();
        self.clock.set(self.clock.get() + 60);
        let date = format!("@{} +0000", self.clock.get());
        let output = Command::new("git")
            .args(arguments)
            .current_dir(directory)
            .env("HOME", home)
            .env("XDG_CONFIG_HOME", home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", home.join("gitconfig"))
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .env("LC_ALL", "C")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .output()
            .expect("git is installed");
        assert!(output.status.success(), "git {arguments:?}: {output:?}");
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    fn commit(&self, root: &Path, file: &str, text: &str, message: &str) {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        self.run(root, &["add", file]);
        self.run(root, &["commit", "-q", "-m", message]);
    }
}

/// A project in a repository: `main` (current) one commit ahead of `origin/main` and one behind it; `feature/login`
/// with `origin/feature/login` as its upstream, even with it; `feature/search/fast`, `topic`; the tag `v1.0`.
fn repository(git: &Git) -> Rc<Profile> {
    let profile = Profile::new();
    let root = profile.project();
    git.run(root, &["init", "-q", "-b", "main"]);
    git.run(root, &["add", "."]);
    git.run(root, &["commit", "-q", "-m", "first"]);
    git.run(root, &["tag", "v1.0"]);
    git.run(root, &["branch", "topic"]);
    git.commit(root, "src/two.ts", "let two;\n", "second");
    git.run(root, &["switch", "-q", "-c", "feature/login"]);
    git.commit(root, "src/login.ts", "let login;\n", "login");
    git.run(root, &["switch", "-q", "-c", "feature/search/fast"]);
    git.commit(root, "src/search.ts", "let search;\n", "search");
    git.run(root, &["switch", "-q", "main"]);
    let second = git.run(root, &["rev-parse", "HEAD"]);
    git.commit(root, "src/three.ts", "let three;\n", "third");
    // A remote without a server: its branches are references, the upstreams the configuration.
    for (key, value) in [
        ("remote.origin.url", "/nonexistent/origin.git"),
        ("remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*"),
        ("branch.main.remote", "origin"),
        ("branch.main.merge", "refs/heads/main"),
        ("branch.feature/login.remote", "origin"),
        ("branch.feature/login.merge", "refs/heads/feature/login"),
    ] {
        git.run(root, &["config", key, value]);
    }
    git.run(root, &["switch", "-q", "--detach", &second]);
    git.commit(root, "src/remote.ts", "let remote;\n", "on the remote");
    let remote = git.run(root, &["rev-parse", "HEAD"]);
    git.run(root, &["switch", "-q", "main"]);
    git.run(root, &["update-ref", "refs/remotes/origin/main", &remote]);
    git.run(
        root,
        &[
            "update-ref",
            "refs/remotes/origin/feature/login",
            "feature/login",
        ],
    );
    profile
}

fn start(profile: &Rc<Profile>, cx: &mut TestAppContext) -> Running {
    // The plugin reads git on threads of its own.
    cx.executor().allow_parking();
    profile.start(cx)
}

impl Running {
    fn git_window(&self) -> Option<Entity<LogView>> {
        self.cx.borrow().read(|cx| {
            let panel = self.app.main_window.read(cx).tool_window(WINDOW, cx)?;
            let view = panel.read(cx).native_view()?.view().clone();
            // The log is a tab of the window (UI-25, docs/decisions/0150).
            let window: Entity<GitWindow> = view.downcast().ok()?;
            Some(window.read(cx).log().clone())
        })
    }

    fn in_log<R>(&self, read: impl FnOnce(&LogView) -> R) -> R {
        let view = self.git_window().expect("the window Git is shown");
        self.cx.borrow().read(|cx| read(view.read(cx)))
    }

    fn tree<R>(&self, read: impl FnOnce(&BranchesPanel) -> R) -> R {
        let view = self.git_window().expect("the window Git is shown");
        self.cx
            .borrow()
            .read(|cx| read(view.read(cx).branches().read(cx)))
    }

    fn wait_for_the_tree(&self, what: &str, done: impl Fn(&Running) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            self.settle();
            if done(self) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "{what} did not happen; the messages: {:?}",
                self.messages()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Shows the window Git and waits for the log and the tree.
    fn show_the_tree(&self) {
        self.execute(TOGGLE, Vec::new());
        // Taller, as a person makes it with the focus in it: every row of the tree is in sight.
        for _ in 0..12 {
            self.execute("ui.stretch-tool-window", Vec::new());
        }
        self.wait_for_the_tree("the log and the tree", |running| {
            running.in_log(LogView::is_done) && running.tree(BranchesPanel::is_ready)
        });
    }

    fn focus_the_tree(&self) {
        let focus = self.tree(|tree| tree.tree_focus().clone());
        self.update(|window, cx| window.focus(&focus, cx));
        self.settle();
    }

    fn tree_rows(&self) -> Vec<String> {
        self.tree(BranchesPanel::rows_text)
    }

    fn filter(&self) -> Option<String> {
        self.in_log(|view| view.filter().branch.clone())
    }

    fn click_branch(&self, id: &str) {
        self.update(|window, cx| window.click(branches::row_id(id), cx));
        self.settle();
    }
}

/// UI-24: the tree has HEAD, Local with the folders of the names with `/`, the current branch marked and the commits
/// behind and ahead of its upstream, Remote with a node for its remote, and Tags; a reader of the screen hears the
/// tree, each row and its state.
#[gpui_kit::test]
fn ui24_the_tree_has_head_the_groups_the_folders_and_the_current_branch(cx: &mut TestAppContext) {
    let git = Git::new();
    let profile = repository(&git);
    let running = start(&profile, cx);
    running.show_the_tree();
    assert_eq!(
        running.tree_rows(),
        [
            "HEAD (Current Branch)",
            "v Local",
            "  > feature",
            "  main * ↓1 ↑1",
            "  topic",
            "v Remote",
            "  v origin",
            "    > feature",
            "    main",
            "> Tags",
        ]
    );
    let heard = running.update(|window, _| {
        let rows = window
            .within(branches::TREE_ID)
            .find_all_by_role(gpui_kit::Role::TreeItem);
        rows.iter()
            .filter_map(|row| row.label().map(str::to_owned))
            .collect::<Vec<_>>()
    });
    assert!(
        heard.contains(
            &"main, the current branch, 1 commits behind and 1 ahead of origin/main".to_owned()
        ),
        "{heard:?}"
    );
    let tree = running.update(|window, _| window.find(branches::TREE_ID));
    assert_eq!(tree.role(), Some(gpui_kit::Role::Tree));
    assert_eq!(tree.label(), Some("Branches and tags"));
}

/// UI-24: choosing a branch — a click, the arrows, Enter — filters the log by it, HEAD by HEAD, a group or a folder
/// shows every branch; the filter chosen in the list of the log selects the row in the tree, opening its folder; a
/// click with Cmd on the selected row selects nothing and shows every branch.
#[gpui_kit::test]
fn ui24_choosing_a_branch_filters_the_log_and_is_its_filter(cx: &mut TestAppContext) {
    let git = Git::new();
    let profile = repository(&git);
    let running = start(&profile, cx);
    running.show_the_tree();
    assert_eq!(running.filter(), None);

    running.click_branch("refs/heads/topic");
    running.wait_for_the_tree("the log of topic", |running| {
        running.in_log(|view| {
            view.is_done() && view.filter().branch.as_deref() == Some("refs/heads/topic")
        })
    });
    assert_eq!(running.in_log(LogView::len), 1, "topic is the first commit");
    assert_eq!(
        running
            .tree(|tree| tree.selected().map(str::to_owned))
            .as_deref(),
        Some("refs/heads/topic")
    );

    // The arrows: up to main, up to the folder feature (every branch), up to Local, to HEAD.
    running.press("up");
    assert_eq!(running.filter().as_deref(), Some("refs/heads/main"));
    running.press("up");
    assert_eq!(running.filter(), None, "a folder shows every branch");
    running.press("right");
    assert!(
        running.tree_rows().contains(&"    login".to_owned()),
        "{:?}",
        running.tree_rows()
    );
    running.press("down down");
    assert_eq!(
        running.filter().as_deref(),
        Some("refs/heads/feature/login")
    );
    running.press("home");
    assert_eq!(running.filter().as_deref(), Some("HEAD"));
    running.wait_for_the_tree("the log of HEAD", |running| {
        running.in_log(|view| view.is_done() && view.filter().branch.as_deref() == Some("HEAD"))
    });
    assert_eq!(running.in_log(LogView::len), 3, "first, second, third");
    running.press("down");
    assert_eq!(running.filter(), None, "Local shows every branch");
    running.press("down enter");
    assert_eq!(
        running.filter(),
        None,
        "Enter on a folder opens or closes it"
    );
    assert!(
        !running.tree_rows().contains(&"    login".to_owned()),
        "{:?}",
        running.tree_rows()
    );

    // The list of the filter of the log: the row of its branch is selected, its folders open.
    running.execute(
        FILTER_BRANCH,
        vec![Argument::new("branch", "refs/remotes/origin/feature/login")],
    );
    assert_eq!(
        running
            .tree(|tree| tree.selected().map(str::to_owned))
            .as_deref(),
        Some("refs/remotes/origin/feature/login")
    );
    let selected = format!("> {}login", " ".repeat(6));
    assert!(
        running.tree_rows().contains(&selected),
        "{:?}",
        running.tree_rows()
    );
    running.execute(FILTER_BRANCH, vec![Argument::new("branch", "")]);
    assert_eq!(
        running.tree(|tree| tree.selected().map(str::to_owned)),
        None
    );

    // Cmd+click on the selected row.
    running.click_branch("refs/heads/topic");
    assert_eq!(running.filter().as_deref(), Some("refs/heads/topic"));
    running.update(|window, cx| {
        window.click_with_modifiers(
            branches::row_id("refs/heads/topic"),
            Modifiers::command(),
            cx,
        );
    });
    running.settle();
    assert_eq!(running.filter(), None);
    assert_eq!(
        running.tree(|tree| tree.selected().map(str::to_owned)),
        None
    );
}

/// UI-24: the search keeps the branches and tags whose names have the text and the folders above them, all open, and
/// marks the text; nothing found is said.
#[gpui_kit::test]
fn ui24_the_search_narrows_the_tree(cx: &mut TestAppContext) {
    let git = Git::new();
    let profile = repository(&git);
    let running = start(&profile, cx);
    running.show_the_tree();
    let field = running.tree(|tree| tree.search_field().clone());
    running.update(|window, cx| {
        let focus = gpui_kit::Focusable::focus_handle(field.read(cx), cx);
        window.focus(&focus, cx);
    });
    running.input_at_once("LOG");
    assert_eq!(
        running.tree_rows(),
        [
            "v Local",
            "  v feature",
            "    [log]in",
            "v Remote",
            "  v origin",
            "    v feature",
            "      [log]in",
        ]
    );
    running.input_at_once("xyz");
    assert!(running.tree_rows().is_empty());
    let status = running.update(|window, _| {
        window
            .find("git-branches-status")
            .label()
            .map(str::to_owned)
    });
    assert_eq!(status.as_deref(), Some("Nothing matches"));
}

/// UI-24: Hide Branches hides the tree and shows it again; the edge dragged makes it wider; both are kept for the next
/// start of the project.
#[gpui_kit::test]
fn ui24_hidden_and_the_width_are_kept_for_the_next_start(cx: &mut TestAppContext) {
    let git = Git::new();
    let profile = repository(&git);
    let running = start(&profile, cx);
    running.show_the_tree();
    assert_eq!(running.tree(BranchesPanel::width), branches::WIDTH);
    let edge = running.update(|window, _| window.find(branches::EDGE_ID).bounds().center());
    running.update(|window, cx| window.drag(edge, edge + gpui_kit::point(px(60.), px(0.)), cx));
    running.settle();
    assert_eq!(
        running.tree(BranchesPanel::width),
        branches::WIDTH + px(60.)
    );
    running.update(|window, cx| window.click(branches::TOGGLE_ID, cx));
    running.settle();
    assert!(running.tree(BranchesPanel::is_hidden));
    assert!(running.update(|window, _| window.try_find(branches::TREE_ID).is_none()));

    running
        .app
        .runner
        .run("app.close-project", &running.context());
    running.settle();
    let again = start(&profile, cx);
    again.show_the_tree();
    assert!(
        again.tree(BranchesPanel::is_hidden),
        "hidden at the next start"
    );
    assert_eq!(again.tree(BranchesPanel::width), branches::WIDTH + px(60.));
    again.update(|window, cx| window.click(branches::TOGGLE_ID, cx));
    again.settle();
    assert!(!again.tree(BranchesPanel::is_hidden));
    drop(again);
    drop(running);
}

/// UI-24: a new branch made by an operation of the plugin is in the tree after the plugin reads the references again,
/// as the log is.
#[gpui_kit::test]
fn ui24_the_tree_follows_the_references(cx: &mut TestAppContext) {
    let git = Git::new();
    let profile = repository(&git);
    let running = start(&profile, cx);
    running.show_the_tree();
    git.run(profile.project(), &["branch", "fresh"]);
    running.execute("git.refresh-log", Vec::new());
    running.wait_for_the_tree("the new branch", |running| {
        running.tree_rows().contains(&"  fresh".to_owned())
    });
}

/// UI-24: the right button on a branch opens the menu of the tool windows with its actions, titled with the names of
/// the branches; the current branch has no action about itself; a branch of a remote checks out a local branch.
#[gpui_kit::test]
fn ui24_the_menu_of_a_branch(cx: &mut TestAppContext) {
    let git = Git::new();
    let profile = repository(&git);
    let running = start(&profile, cx);
    running.show_the_tree();
    let titles = |running: &Running| {
        running.tree(|tree| {
            tree.menu_lines()
                .map(|lines| {
                    lines
                        .iter()
                        .map(|line| match line {
                            MenuLine::Separator => "—".to_owned(),
                            MenuLine::Item {
                                title, available, ..
                            } => match available {
                                true => title.to_string(),
                                false => format!("{title} (gray)"),
                            },
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        })
    };
    running.update(|window, cx| window.right_click(branches::row_id("refs/heads/topic"), cx));
    running.settle();
    assert_eq!(
        running.filter().as_deref(),
        Some("refs/heads/topic"),
        "selected"
    );
    assert_eq!(
        titles(&running),
        [
            "Checkout",
            "New Branch from 'topic'…",
            "Checkout and Rebase onto 'main'",
            "Checkout and Update",
            "—",
            "Compare with 'main'",
            "Show Diff with Working Tree",
            "—",
            "Rebase 'main' onto 'topic'",
            "Merge 'topic' into 'main'",
            "—",
            "Update",
            "Push",
            "—",
            "Rename…",
            "Delete",
        ]
    );
    running.press("escape");
    assert!(
        running.tree(|tree| tree.menu_lines().is_none()),
        "Escape closes it"
    );
    running.update(|window, cx| window.right_click(branches::row_id("refs/heads/main"), cx));
    running.settle();
    assert_eq!(
        titles(&running),
        [
            "New Branch from 'main'…",
            "—",
            "Show Diff with Working Tree",
            "—",
            "Update",
            "Push",
            "—",
            "Rename…",
            "Delete (gray)",
        ]
    );
    running.press("escape");
    running
        .update(|window, cx| window.right_click(branches::row_id("refs/remotes/origin/main"), cx));
    running.settle();
    assert_eq!(
        titles(&running),
        [
            "Checkout",
            "New Branch from 'origin/main'…",
            "—",
            "Compare with 'main'",
            "Show Diff with Working Tree",
            "—",
            "Rebase 'main' onto 'origin/main'",
            "Merge 'origin/main' into 'main'",
        ]
    );
    running.press("escape");
    // An item of the menu runs its command with the branch of the row: Compare shows the commits of either.
    running.update(|window, cx| window.right_click(branches::row_id("refs/heads/topic"), cx));
    running.settle();
    running.update(|window, cx| {
        window.click(
            webcyclone_ui::tool_window_menu_item_id(actions::COMPARE),
            cx,
        )
    });
    running.wait_for_the_tree("the comparison", |running| {
        running.in_log(|view| {
            view.is_done()
                && view.filter().branch.as_deref() == Some("refs/heads/topic...refs/heads/main")
        }) && running.tree(|tree| tree.menu_lines().is_none())
    });
    // first..third on main and topic at first: the commits of main that topic does not have.
    assert_eq!(running.in_log(LogView::len), 2);
    assert_eq!(
        running
            .tree(|tree| tree.selected().map(str::to_owned))
            .as_deref(),
        Some("refs/heads/topic"),
        "the tree keeps the branch compared"
    );
}

/// UI-24, UI-4, UI-1: the actions of the tree are commands of the registry: Find Action with the focus in the tree offers
/// them and runs them with the selected branch; Compare with Current has the keys of Show Diff there (the reference
/// gives it those), and the menu shows them at the right of its item; the buttons of the column run them and are gray
/// where they do nothing.
#[gpui_kit::test]
fn ui24_the_actions_of_the_tree_from_find_action_the_keys_and_the_buttons(cx: &mut TestAppContext) {
    let git = Git::new();
    let profile = repository(&git);
    let running = start(&profile, cx);
    running.show_the_tree();
    let button = |running: &Running, command: &str| {
        running.update(|window, _| window.find(branches::button_id(command)))
    };
    let gray = |running: &Running, command: &str| button(running, command).disabled() == Some(true);
    // Nothing selected: what needs a branch is gray.
    for command in [actions::UPDATE, actions::DELETE, actions::COMPARE] {
        assert!(gray(&running, command), "{command}");
    }
    assert!(!gray(&running, actions::NEW));

    running.click_branch("refs/heads/topic");
    for command in [actions::UPDATE, actions::DELETE, actions::COMPARE] {
        assert!(!gray(&running, command), "{command}");
    }
    // The keys of Compare in the tree: the commits of either.
    running.press_shortcut(actions::COMPARE);
    assert_eq!(
        running.filter().as_deref(),
        Some("refs/heads/topic...refs/heads/main")
    );
    assert_eq!(running.shortcut(actions::COMPARE).to_string(), "cmd-d");
    running.update(|window, cx| window.right_click(branches::row_id("refs/heads/topic"), cx));
    running.settle();
    let keys = running.update(|window, _| {
        let item = window.find(webcyclone_ui::tool_window_menu_item_id(actions::COMPARE));
        item.description().map(str::to_owned)
    });
    assert_eq!(
        keys.as_deref(),
        Some("⌘D"),
        "the keys at the right of the item"
    );
    running.press("escape");

    // The current branch: Delete and Compare are gray.
    running.click_branch("refs/heads/main");
    assert!(gray(&running, actions::DELETE));
    assert!(gray(&running, actions::COMPARE));

    // Collapse All and Expand All from the column.
    running.update(|window, cx| window.click(branches::button_id(actions::COLLAPSE_ALL), cx));
    running.settle();
    assert_eq!(
        running.tree_rows(),
        ["HEAD (Current Branch)", "> > Local", "> Remote", "> Tags"],
        "the selection goes to the group, which shows every branch"
    );
    assert_eq!(running.filter(), None);
    running.update(|window, cx| window.click(branches::button_id(actions::EXPAND_ALL), cx));
    running.settle();
    assert!(
        running.tree_rows().contains(&"      fast".to_owned()),
        "{:?}",
        running.tree_rows()
    );

    // Find Action with the focus in the tree: the actions of a branch, run with the selected one.
    running.click_branch("refs/heads/topic");
    running.open_palette();
    running.type_text("Selected Branch");
    let found = running.found();
    for title in [
        "Checkout Selected Branch",
        "Compare Selected Branch with Current",
        "Delete Selected Branch",
        "Merge Selected Branch into Current",
        "Push Selected Branch",
        "Rebase Current onto Selected Branch",
    ] {
        assert!(
            found.iter().any(|row| row.starts_with(title)),
            "{title} in {found:?}"
        );
    }
    running.press("escape");
    // Run from Find Action, it gets the selected branch: the comparison of topic.
    running.focus_the_tree();
    running.execute(FILTER_BRANCH, vec![Argument::new("branch", "")]);
    running.click_branch("refs/heads/topic");
    running.run_from_palette("Compare Selected Branch with Current");
    assert_eq!(
        running.filter().as_deref(),
        Some("refs/heads/topic...refs/heads/main")
    );
    running.focus_the_tree();
    running.settle();
    running.run_from_palette("Collapse All Branches");
    assert_eq!(running.tree_rows()[1], "> > Local");
    running.focus_the_tree();
    running.run_from_palette("Show or Hide Branches");
    assert!(running.tree(BranchesPanel::is_hidden));
    running.run_from_palette("Show or Hide Branches");
    assert!(!running.tree(BranchesPanel::is_hidden));
}

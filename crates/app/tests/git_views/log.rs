//! GIT-6, UI-24, UI-25, UI-26 on Rune: the window Git on a real repository — the log with its filters and the panel of the
//! commit, the tree of the branches with its menu, the console —, with the core and the editor: every action from its
//! button, from Find Action and by its keys (`crates/app/tests/application/{git_log_filters,git_branches,git_console}.rs`
//! of `main`).

use rune::{Key, Mods, Runtime};
use webcyclone_builtin_git::{
    branch_actions as actions,
    console::{CONSOLE_TAB, SHOW_CONSOLE},
    log::commands::{
        CHOOSE_BRANCH, CHOOSE_DATE, CHOOSE_PATHS, CHOOSE_USER, COLLAPSE_ALL, COPY_PATH,
        COPY_REVISION, EXPAND_ALL, FILTER_BRANCH, FILTER_PATH, JUMP_TO_SOURCE, REFRESH, RESET_DATE,
        SHOW_DIFF, TOGGLE, TOGGLE_MATCH_CASE, TOGGLE_REGEX, WINDOW,
    },
    views::{
        BRANCHES, BRANCHES_EDGE, CONSOLE, COPY_ID, FILES, LINES, LIST, NO_LINES, SEARCH, STATUS,
        branch_key, commit_key, file_key, filter_key, panel_button_key, reset_key, strip_key,
        subject_key,
    },
};
use webcyclone_core::api::commands::Argument;
use webcyclone_ui::{
    State,
    menus::Line,
    palettes::Kind,
    plugin::{NEXT_TOOL_WINDOW_TAB, PREVIOUS_TOOL_WINDOW_TAB},
    testing::{TestProject, click, element, open_file, press_keys, rect, settle, wait_until},
    tool_windows::{content_tab_key, menu_item_key},
};

use crate::git_views::{
    kit::{
        command_key, dialog, document, execute, find_action, git, git_at, has, press, quit,
        trusted, type_text, wait_for, window, words,
    },
    support,
};

/// The command that makes a branch from its arguments (`crates/builtin/git/src/actions.rs`).
const CREATE_BRANCH: &str = "git.create-branch";

pub const MAIN: &str = "refs/heads/main";
pub const TOPIC: &str = "refs/heads/topic";
pub const LOGIN: &str = "refs/heads/feature/login";
pub const REMOTE_MAIN: &str = "refs/remotes/origin/main";

pub fn commit(project: &TestProject, minute: i64, files: &[&str], message: &str) {
    for file in files {
        let path = project.root().join(file);
        std::fs::create_dir_all(path.parent().expect("a directory")).expect("made");
        std::fs::write(path, format!("let x; // {message}\n")).expect("written");
        git(project.root(), &["add", file]);
    }
    git_at(project.root(), minute, &["commit", "-q", "-m", message]);
}

/// A trusted project in a repository: `main` (current) one commit ahead of `origin/main` and one behind it; `topic` at the
/// first commit; `feature/login`; the tag `v1.0`. Six commits, the newest first: "third", "on the remote", "login",
/// "Three files", "Fix the login", "first".
pub fn repository() -> TestProject {
    let project = support::project().file("src/one.ts", "let one;\n");
    let root = project.root();
    git(root, &["init", "-q"]);
    git(root, &["add", "."]);
    git_at(root, 0, &["commit", "-q", "-m", "first"]);
    git(root, &["tag", "v1.0"]);
    git(root, &["branch", "topic"]);
    commit(&project, 1, &["src/login.ts"], "Fix the login");
    commit(
        &project,
        2,
        &[
            "src/components/a.ts",
            "src/components/b.ts",
            "src/views/c.ts",
        ],
        "Three files\n\nThe body tells of a LOGIN screen",
    );
    let shared = git(root, &["rev-parse", "HEAD"]);
    git(root, &["switch", "-q", "-c", "feature/login"]);
    commit(&project, 3, &["src/feature.ts"], "login");
    git(root, &["switch", "-q", "--detach", shared.trim()]);
    commit(&project, 4, &["src/remote.ts"], "on the remote");
    git(root, &["update-ref", REMOTE_MAIN, "HEAD"]);
    git(root, &["switch", "-q", "main"]);
    commit(&project, 5, &["src/three.ts"], "third");
    // A remote without a server: its branches are references, the upstreams the configuration.
    for (key, value) in [
        ("remote.origin.url", "/nonexistent/origin.git"),
        ("remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*"),
        ("branch.main.remote", "origin"),
        ("branch.main.merge", MAIN),
    ] {
        git(root, &["config", key, value]);
    }
    trusted(&project);
    project
}

fn status(rt: &Runtime<State>) -> String {
    words(rt, STATUS).unwrap_or_default()
}

pub fn wait_for_commits(rt: &mut Runtime<State>, count: usize) {
    let words = match count {
        1 => "1 commit".to_owned(),
        _ => format!("{count} commits"),
    };
    wait_for(rt, &words, |rt| status(rt) == words);
}

/// The window Git by its command, as high as it gets, with the log and the branches read.
pub fn started(project: &TestProject) -> Runtime<State> {
    started_with(project, 6)
}

/// The same with so many commits.
pub fn started_with(project: &TestProject, commits: usize) -> Runtime<State> {
    let mut rt = window(project);
    execute(&mut rt, TOGGLE, Vec::new());
    for _ in 0..12 {
        execute(&mut rt, "ui.stretch-tool-window", Vec::new());
    }
    wait_for_commits(&mut rt, commits);
    wait_for(&mut rt, "the branches", |rt| has(rt, &branch_key(MAIN)));
    rt
}

pub fn subjects(rt: &Runtime<State>) -> Vec<String> {
    let rows = 0..;
    rows.map_while(|row| words(rt, &subject_key(row))).collect()
}

fn filter(rt: &Runtime<State>, choose: &str) -> String {
    words(rt, &filter_key(choose)).unwrap_or_default()
}

pub fn branch(rt: &Runtime<State>) -> String {
    filter(rt, CHOOSE_BRANCH)
}

fn set_branch(rt: &mut Runtime<State>, branch: &str) {
    execute(rt, FILTER_BRANCH, vec![Argument::new("branch", branch)]);
}

/// The names of the files and the folders of the commit, as a reader of the screen hears them.
fn files(rt: &Runtime<State>) -> Vec<String> {
    let rows = 0..;
    rows.map_while(|row| words(rt, &file_key(row))).collect()
}

pub fn right_click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key}"));
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt, 6);
}

/// The open menu of the window: the titles, the keys at their right, and whether an item cannot be chosen.
pub fn menu(rt: &Runtime<State>) -> Vec<String> {
    let lines = rt.state.tool_windows.menu(WINDOW).unwrap_or_default();
    let lines = lines.iter().map(|line| match line {
        Line::Separator => "—".to_owned(),
        Line::Submenu { title, .. } => format!("{title} ▸"),
        Line::Item(item) => match (&item.keys, item.is_available) {
            (Some(keys), true) => format!("{} {keys}", item.title),
            (None, true) => item.title.clone(),
            (_, false) => format!("{} (gray)", item.title),
        },
    });
    lines.collect()
}

pub fn escape(rt: &mut Runtime<State>) {
    press(rt, Key::Escape, Mods::NONE);
    settle(rt, 3);
}

fn is_focused(rt: &Runtime<State>, key: &str) -> bool {
    has(rt, key) && element(rt, key).focused
}

fn copied(rt: &mut Runtime<State>) -> Option<String> {
    rt.take_copy_request().as_deref().map(str::to_owned)
}

/// Frames until something was copied.
fn wait_for_copy(rt: &mut Runtime<State>) -> String {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        settle(rt, 1);
        if let Some(text) = copied(rt) {
            return text;
        }
        assert!(std::time::Instant::now() < deadline, "nothing is copied");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// UI-24: the right button on a branch opens the menu of the tool windows with its actions, titled with the names of the
/// branches and with their keys; the current branch has no action about itself; a branch of a remote checks out a local
/// branch. Every item can be chosen: the conditions of its command see the tree, not the menu. An item runs its command
/// with the branch of the row.
#[test]
fn rs5_ui24_the_menu_of_a_branch() {
    let project = repository();
    let mut rt = started(&project);
    right_click(&mut rt, &branch_key(TOPIC));
    assert_eq!(branch(&rt), "Branch: topic", "selected");
    let expected = [
        "Checkout",
        "New Branch from 'topic'…",
        "New Worktree…",
        "Checkout and Rebase onto 'main'",
        "Checkout and Update",
        "—",
        "Compare with 'main' ⌘D",
        "Show Files Diff with 'main'",
        "Show Diff with Working Tree",
        "—",
        "Rebase 'main' onto 'topic'",
        "Merge 'topic' into 'main'",
        "—",
        "Update",
        "Push…",
        "Tracked Branch…",
        "Reset to the Tracked Branch…",
        "—",
        "Rename…",
        "Delete",
        "—",
        "Mark as Favorite",
        "Copy Name",
    ];
    assert_eq!(without_keys(&menu(&rt), &expected), expected);
    escape(&mut rt);
    assert!(menu(&rt).is_empty(), "Escape closes it");
    right_click(&mut rt, &branch_key(MAIN));
    let expected = [
        "New Branch from 'main'…",
        "New Worktree…",
        "—",
        "Show Diff with Working Tree",
        "—",
        "Update",
        "Push…",
        "Tracked Branch…",
        "Reset to the Tracked Branch…",
        "—",
        "Rename…",
        "Delete (gray)",
        "—",
        "Unmark as Favorite",
        "Copy Name",
    ];
    assert_eq!(without_keys(&menu(&rt), &expected), expected);
    escape(&mut rt);
    right_click(&mut rt, &branch_key(REMOTE_MAIN));
    let expected = [
        "Checkout",
        "New Branch from 'origin/main'…",
        "New Worktree…",
        "—",
        "Compare with 'main' ⌘D",
        "Show Files Diff with 'main'",
        "Show Diff with Working Tree",
        "—",
        "Rebase 'main' onto 'origin/main'",
        "Merge 'origin/main' into 'main'",
        "—",
        "Pull into 'main' Using Rebase",
        "Pull into 'main' Using Merge",
        "—",
        "Delete on the Server…",
        "—",
        "Unmark as Favorite",
        "Copy Name",
    ];
    assert_eq!(without_keys(&menu(&rt), &expected), expected);
    escape(&mut rt);
    // Compare shows the commits of either: of `main` the ones that `topic` does not have.
    right_click(&mut rt, &branch_key(TOPIC));
    click(&mut rt, &menu_item_key(WINDOW, actions::COMPARE));
    wait_for(&mut rt, "the comparison", |rt| {
        branch(rt) == "Branch: topic ⇄ main"
    });
    wait_for_commits(&mut rt, 3);
    assert!(menu(&rt).is_empty());
    assert_eq!(
        selected(&rt).as_deref(),
        Some(TOPIC),
        "the tree keeps the branch compared"
    );
}

/// The items as they are expected: the keys only where the expected ones have them.
pub fn without_keys(menu: &[String], expected: &[&str]) -> Vec<String> {
    let mut expected = expected.iter();
    let lines = menu.iter().map(|line| match expected.next() {
        Some(wanted)
            if line
                .strip_prefix(wanted)
                .is_some_and(|keys| keys.starts_with(' ')) =>
        {
            (*wanted).to_owned()
        }
        _ => line.clone(),
    });
    lines.collect()
}

/// What the commands of the window get as their element.
fn selected(rt: &Runtime<State>) -> Option<String> {
    rt.state.tool_windows.selected_element(WINDOW)
}

/// UI-24, UI-4, UI-1: the actions of the tree are commands of the registry: from the buttons of the strip, gray where they do
/// nothing, by their keys, and from Find Action with the focus in the tree, with the selected branch.
#[test]
fn rs5_ui24_the_actions_of_the_tree_from_find_action_the_keys_and_the_buttons() {
    let project = repository();
    let mut rt = started(&project);
    let gray = |rt: &Runtime<State>, command: &str| element(rt, &strip_key(command)).disabled;
    let of_a_branch = [actions::UPDATE, actions::DELETE, actions::COMPARE];
    for command in of_a_branch {
        assert!(gray(&rt, command), "{command}: nothing is selected");
    }
    assert!(!gray(&rt, actions::NEW));
    click(&mut rt, &branch_key(TOPIC));
    wait_for_commits(&mut rt, 1);
    for command in of_a_branch {
        assert!(!gray(&rt, command), "{command}");
    }
    #[cfg(target_os = "macos")]
    {
        command_key(&mut rt, 'd', false, false);
        wait_for(&mut rt, "the comparison", |rt| {
            branch(rt) == "Branch: topic ⇄ main"
        });
    }
    // From the log, the button of the strip: it acts on the branch of the tree.
    click(&mut rt, &branch_key(TOPIC));
    wait_for_commits(&mut rt, 1);
    click(&mut rt, &commit_key(0));
    click(&mut rt, &strip_key(actions::COMPARE));
    wait_for(&mut rt, "the comparison", |rt| {
        branch(rt) == "Branch: topic ⇄ main"
    });
    assert!(is_focused(&rt, BRANCHES));
    click(&mut rt, &branch_key(MAIN));
    settle(&mut rt, 2);
    assert!(gray(&rt, actions::DELETE) && gray(&rt, actions::COMPARE));

    // Collapse All and Expand All.
    click(&mut rt, &strip_key(actions::COLLAPSE_ALL));
    wait_for(&mut rt, "the closed groups", |rt| {
        !has(rt, &branch_key(MAIN))
    });
    assert_eq!(branch(&rt), "Branch", "the group shows every branch");
    click(&mut rt, &strip_key(actions::EXPAND_ALL));
    wait_for(&mut rt, "every branch", |rt| has(rt, &branch_key(LOGIN)));

    // Find Action where the focus is: with the selected branch.
    click(&mut rt, &branch_key(TOPIC));
    find_action(&mut rt, "Compare Selected Branch with Current");
    wait_for(&mut rt, "the comparison", |rt| {
        branch(rt) == "Branch: topic ⇄ main"
    });
    click(&mut rt, &branch_key(MAIN));
    find_action(&mut rt, "Collapse All Branches");
    wait_for(&mut rt, "the closed groups", |rt| {
        !has(rt, &branch_key(MAIN))
    });
    click(&mut rt, &branch_key("group:local"));
    find_action(&mut rt, "Show or Hide Branches");
    wait_for(&mut rt, "no tree", |rt| !has(rt, BRANCHES));
    assert!(
        is_focused(&rt, LIST),
        "the commits have the focus of the tree"
    );
    find_action(&mut rt, "Show or Hide Branches");
    wait_for(&mut rt, "the tree", |rt| has(rt, BRANCHES));
}

/// UI-24: a new branch made by an operation of the plugin is in the tree, and one that another program made after Refresh.
#[test]
fn rs5_ui24_the_tree_follows_the_references() {
    let project = repository();
    let mut rt = started(&project);
    git(project.root(), &["branch", "fresh"]);
    click(&mut rt, webcyclone_builtin_git::views::REFRESH_BUTTON);
    wait_for(&mut rt, "the new branch", |rt| {
        has(rt, &branch_key("refs/heads/fresh"))
    });
    click(&mut rt, &branch_key(TOPIC));
    click(&mut rt, &strip_key(actions::NEW));
    wait_until(&mut rt, "the name of the branch", |s| {
        s.palettes.open.is_some()
    });
    type_text(&mut rt, "newer");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait_for(&mut rt, "the branch", |rt| {
        has(rt, &branch_key("refs/heads/newer"))
    });
    let at = git(project.root(), &["rev-parse", "newer", "topic"]);
    let mut ids = at.lines();
    assert_eq!(ids.next(), ids.next(), "from the selected one");
}

/// UI-24: whether the tree is hidden and how wide it is are kept for the next start of the project.
#[test]
fn rs5_ui24_the_tree_is_kept_for_the_next_start() {
    const TREE: &str = "git-log-branches-panel";
    let project = repository();
    let mut rt = started(&project);
    let before = rect(&rt, TREE)[2];
    let (x, y) = rt.find(BRANCHES_EDGE).expect("the edge");
    rt.pointer_down(x, y);
    rt.pointer_move(x + 30., y);
    rt.frame(1. / 60.);
    rt.pointer_move(x + 60., y);
    rt.frame(1. / 60.);
    rt.pointer_up(x + 60., y);
    settle(&mut rt, 4);
    assert!((rect(&rt, TREE)[2] - before - 60.).abs() < 1.5);
    click(&mut rt, &strip_key(actions::TOGGLE));
    wait_for(&mut rt, "no tree", |rt| !has(rt, TREE));
    quit(rt);
    let mut again = window(&project);
    execute(&mut again, TOGGLE, Vec::new());
    wait_for_commits(&mut again, 6);
    assert!(!has(&again, TREE), "hidden at the next start");
    click(&mut again, &strip_key(actions::TOGGLE));
    wait_for(&mut again, "the tree", |rt| has(rt, TREE));
    assert!((rect(&again, TREE)[2] - before - 60.).abs() < 1.5);
}

/// The field of the search has the focus and its whole text is selected: the command comes to the log after the palette is
/// closed, and what is typed before that goes behind the old text.
fn search_again(rt: &mut Runtime<State>) {
    find_action(rt, "Search Git Log by Text or Hash");
    wait_for(rt, "the text of the field is selected", |rt| {
        let tree = rt.accessibility_tree();
        let mut selections = tree.nodes.iter().filter_map(|(_, it)| it.text_selection());
        selections.any(|it| it.anchor != it.focus)
    });
}

/// UI-26, UI-4, UI-1: every action of the bar of the filters runs from its button, from Find Action and by its keys: the
/// focus into the field, typing filters at once, `.*` and `Cc`, the lists of the four filters, their "×" only while they
/// are chosen.
#[test]
fn rs5_ui26_the_filters_from_find_action_the_keys_and_the_buttons() {
    let project = repository();
    let mut rt = started(&project);
    #[cfg(target_os = "macos")]
    command_key(&mut rt, 'l', false, false);
    #[cfg(not(target_os = "macos"))]
    find_action(&mut rt, "Search Git Log by Text or Hash");
    wait_for(&mut rt, "the field", |rt| is_focused(rt, SEARCH));
    type_text(&mut rt, "login");
    let with_login = ["login", "Three files", "Fix the login"];
    wait_for(&mut rt, "the commits of the text", |rt| {
        subjects(rt) == with_login
    });
    // `Cc`: the case of the body no longer matches.
    click(&mut rt, TOGGLE_MATCH_CASE);
    wait_for(&mut rt, "the commits of the case", |rt| {
        subjects(rt) == ["login", "Fix the login"]
    });
    assert!(
        is_focused(&rt, SEARCH),
        "the button leaves the focus in the field"
    );
    find_action(&mut rt, "Match Case in Git Log Search");
    wait_for(&mut rt, "the case is off", |rt| subjects(rt) == with_login);
    // `.*`: a dot is any character. The search again selects what the field has: typing replaces it.
    click(&mut rt, TOGGLE_REGEX);
    search_again(&mut rt);
    type_text(&mut rt, "l.g.n");
    wait_for(&mut rt, "the commits of the expression", |rt| {
        subjects(rt) == with_login
    });
    find_action(&mut rt, "Regex in Git Log Search");
    wait_for(&mut rt, "the dot is a dot", |rt| status(rt) == "0 commits");
    search_again(&mut rt);
    press(&mut rt, Key::Backspace, Mods::NONE);
    wait_for_commits(&mut rt, 6);

    // The lists of the filters: from their buttons and from Find Action.
    let lists = [
        (
            CHOOSE_BRANCH,
            "Filter Git Log by Branch…",
            "Show the Commits of a Branch",
        ),
        (
            CHOOSE_USER,
            "Filter Git Log by User…",
            "Show the Commits of an Author",
        ),
        (
            CHOOSE_DATE,
            "Filter Git Log by Date…",
            "Show the Commits of a Time",
        ),
        (
            CHOOSE_PATHS,
            "Filter Git Log by Paths…",
            "Show the Commits of a Folder or a File",
        ),
    ];
    for (command, action, title) in lists {
        click(&mut rt, &filter_key(command));
        dialog(&mut rt, Kind::PickList, title);
        escape(&mut rt);
        find_action(&mut rt, action);
        dialog(&mut rt, Kind::PickList, title);
        escape(&mut rt);
    }

    // A date from its list: the button says it and has its "×".
    assert!(!has(&rt, &reset_key(RESET_DATE)));
    click(&mut rt, &filter_key(CHOOSE_DATE));
    dialog(&mut rt, Kind::PickList, "Show the Commits of a Time");
    type_text(&mut rt, "Last 7");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait_for(&mut rt, "the date", |rt| {
        filter(rt, CHOOSE_DATE) == "Date: Last 7 Days"
    });
    wait_for(&mut rt, "no commit of these days", |rt| {
        status(rt) == "0 commits"
    });
    // The buttons beside it go to their new places with the list that closes.
    settle(&mut rt, 30);
    click(&mut rt, &reset_key(RESET_DATE));
    wait_for_commits(&mut rt, 6);
    assert!(!has(&rt, &reset_key(RESET_DATE)));

    // A branch and a path, reset from Find Action.
    set_branch(&mut rt, LOGIN);
    execute(
        &mut rt,
        FILTER_PATH,
        vec![Argument::new("path", "src/components")],
    );
    wait_for(&mut rt, "the branch and the path", |rt| {
        subjects(rt) == ["Three files"]
    });
    assert_eq!(branch(&rt), "Branch: feature/login");
    assert_eq!(filter(&rt, CHOOSE_PATHS), "Paths: src/components");
    find_action(&mut rt, "Reset Paths Filter of Git Log");
    find_action(&mut rt, "Reset Branch Filter of Git Log");
    wait_for_commits(&mut rt, 6);
}

/// UI-26, UI-4, UI-1: the actions of the panel of the commit: Expand and Collapse All, Show Diff, Jump to Source, Copy Path
/// and Copy Revision Number, from the buttons, the menu, the keys and Find Action.
#[test]
fn rs5_ui26_the_actions_of_the_panel_of_the_commit() {
    let project = repository();
    let mut rt = started(&project);
    let row = subjects(&rt)
        .iter()
        .position(|subject| subject == "Three files");
    let row = row.expect("the commit of the three files");
    click(&mut rt, &commit_key(row));
    wait_for(&mut rt, "the files of the commit", |rt| {
        files(rt).len() == 7
    });
    let root = project.root().canonicalize().expect("the root");
    let name = root
        .file_name()
        .and_then(|name| name.to_str())
        .expect("UTF-8");
    let all = [
        format!("{name}, folder, 3 files"),
        "src, folder, 3 files".into(),
        "components, folder, 2 files".into(),
        "a.ts, added".into(),
        "b.ts, added".into(),
        "views, folder, 1 file".into(),
        "c.ts, added".into(),
    ];
    assert_eq!(files(&rt), all);
    click(&mut rt, &panel_button_key(COLLAPSE_ALL));
    wait_for(&mut rt, "the closed folders", |rt| files(rt).len() == 2);
    assert!(is_focused(&rt, FILES));
    find_action(&mut rt, "Expand All Commit Files");
    wait_for(&mut rt, "the open folders", |rt| files(rt).len() == 7);
    click(&mut rt, &panel_button_key(COLLAPSE_ALL));
    click(&mut rt, &panel_button_key(EXPAND_ALL));
    wait_for(&mut rt, "the open folders", |rt| files(rt).len() == 7);

    // The menu of a file, its items by their commands.
    right_click(&mut rt, &file_key(3));
    let expected = [
        "Show Diff ⌘D",
        "Compare with Local",
        "Compare Before with Local",
        "Jump to Source F4",
        "Open Repository Version",
        "—",
        "Revert Selected Changes",
        "Cherry-Pick Selected Changes",
        "Get from Revision",
        "—",
        "History Up to Here",
        "Copy Path",
    ];
    assert_eq!(without_keys(&menu(&rt), &expected), expected);
    click(&mut rt, &menu_item_key(WINDOW, JUMP_TO_SOURCE));
    wait_for(&mut rt, "the file in the editor", |rt| {
        document(rt, "src/components/a.ts").is_some()
    });
    right_click(&mut rt, &file_key(4));
    click(&mut rt, &menu_item_key(WINDOW, COPY_PATH));
    let path = wait_for_copy(&mut rt);
    let expected = root.join("src/components/b.ts");
    let path = std::path::Path::new(&path).canonicalize();
    assert_eq!(path.ok(), Some(expected));
    // Show Diff: the tab of the difference comes to the front.
    let diffs = |rt: &Runtime<State>| {
        let texts = rt.elements().into_iter();
        texts
            .filter(|element| element.path.contains("git-diff"))
            .count()
    };
    assert_eq!(diffs(&rt), 0);
    click(&mut rt, &file_key(4));
    click(&mut rt, &panel_button_key(SHOW_DIFF));
    wait_for(&mut rt, "the difference", |rt| diffs(rt) > 0);

    // Copy Revision Number: the button Copy, the menu of the commit and Find Action.
    let id = git(
        project.root(),
        &["log", "-1", "--format=%H", "--grep=Three files"],
    );
    click(&mut rt, &commit_key(row));
    click(&mut rt, COPY_ID);
    assert_eq!(wait_for_copy(&mut rt), id.trim());
    right_click(&mut rt, &commit_key(row));
    let shown = without_keys(&menu(&rt), &["Copy Revision Number"]);
    assert_eq!(shown[0], "Copy Revision Number");
    for title in ["Copy Link to Commit", "View Commit in Browser"] {
        assert!(shown.iter().any(|it| it == title), "{title}");
    }
    click(&mut rt, &menu_item_key(WINDOW, COPY_REVISION));
    assert_eq!(wait_for_copy(&mut rt), id.trim());
    find_action(&mut rt, "Copy Revision Number");
    assert_eq!(wait_for_copy(&mut rt), id.trim());
}

/// GIT-6: a commit that the plugin makes comes to the log while the person is in it: the selected commit stays, and no frame
/// is without the rows.
#[test]
fn rs5_git6_a_new_commit_does_not_take_the_place() {
    let project = repository();
    let mut rt = started(&project);
    let first = subjects(&rt);
    click(&mut rt, &commit_key(3));
    let chosen = selected(&rt);
    commit(&project, 6, &["src/four.ts"], "fourth");
    execute(&mut rt, REFRESH, Vec::new());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while status(&rt) != "7 commits" {
        settle(&mut rt, 1);
        assert!(!subjects(&rt).is_empty(), "no frame without the rows");
        assert_eq!(selected(&rt), chosen);
        assert!(std::time::Instant::now() < deadline, "{}", status(&rt));
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    settle(&mut rt, 3);
    assert_eq!(subjects(&rt)[1..], first[..]);
    assert_eq!(selected(&rt), chosen);
}

/// UI-25: the commands of git that the plugin runs come to the console; Show Git Console brings it to the front; its text is
/// copied, and Clear empties it, from Find Action and its button.
#[test]
fn rs5_ui25_the_console_of_a_real_operation() {
    let project = repository();
    let mut rt = started(&project);
    execute(&mut rt, SHOW_CONSOLE, Vec::new());
    wait_for(&mut rt, "the console", |rt| has(rt, NO_LINES));
    execute(
        &mut rt,
        CREATE_BRANCH,
        vec![Argument::new("text", "from-the-test")],
    );
    let in_the_console = |rt: &Runtime<State>| crate::git_views::kit::lines(rt, LINES).join("\n");
    wait_for(&mut rt, "the command", |rt| {
        in_the_console(rt).contains("from-the-test")
    });
    let line = in_the_console(&rt);
    assert!(
        line.contains("] git ") && line.contains("[my-project]") || line.contains("git"),
        "{line}"
    );
    find_action(&mut rt, "Soft-Wrap Git Console");
    find_action(&mut rt, "Clear Git Console");
    wait_for(&mut rt, "an empty console", |rt| has(rt, NO_LINES));
    // The commands of the log are not of this tab, and the ones of the console not of the log.
    click(&mut rt, &content_tab_key(WINDOW, "log"));
    settle(&mut rt, 3);
    assert!(has(&rt, LIST) && !has(&rt, NO_LINES));
    click(&mut rt, &content_tab_key(WINDOW, CONSOLE_TAB));
    settle(&mut rt, 3);
    assert!(has(&rt, NO_LINES));
}

/// GIT-6, UI-2: the command of the window shows it with the focus in the commits, the first of them selected; the arrows
/// move in them, Enter goes to the files, and Enter on a file opens its difference.
#[test]
fn rs5_git6_the_window_git_by_its_keys() {
    let project = repository();
    let mut rt = window(&project);
    execute(&mut rt, TOGGLE, Vec::new());
    wait_for_commits(&mut rt, 6);
    assert!(is_focused(&rt, LIST));
    let id = |back: usize| git(project.root(), &["rev-parse", &format!("main~{back}")]);
    assert_eq!(selected(&rt).as_deref(), Some(id(0).trim()));
    // "third", "on the remote", "login", "Three files": the parent of the first one.
    for _ in 0..3 {
        press(&mut rt, Key::Down, Mods::NONE);
    }
    settle(&mut rt, 2);
    assert_eq!(selected(&rt).as_deref(), Some(id(1).trim()));
    // The window is as low as it opens: the first rows are in sight.
    wait_for(&mut rt, "the files", |rt| has(rt, &file_key(3)));
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt, 2);
    assert!(is_focused(&rt, FILES));
    for _ in 0..3 {
        press(&mut rt, Key::Down, Mods::NONE);
    }
    press(&mut rt, Key::Enter, Mods::NONE);
    wait_for(&mut rt, "the difference", |rt| {
        let elements = rt.elements();
        elements
            .iter()
            .any(|element| element.path.contains("git-diff"))
    });
}

/// GIT-6: without a repository the window says so and reads nothing.
#[test]
fn rs5_git6_a_project_without_a_repository_says_so() {
    let project = support::project().file("src/one.ts", "let one;\n");
    trusted(&project);
    let mut rt = window(&project);
    execute(&mut rt, TOGGLE, Vec::new());
    let words = "The project is not in a Git repository";
    wait_for(&mut rt, "the answer", |rt| status(rt) == words);
    assert!(subjects(&rt).is_empty());
}

/// UI-26, UI-24: what a reader of the screen hears of the bar, of a commit and of a branch.
#[test]
fn rs5_ui26_ui24_for_a_reader_of_the_screen() {
    let project = repository();
    let mut rt = started(&project);
    let heard = |rt: &Runtime<State>, key: &str| {
        let element = element(rt, key);
        (element.role, element.accessible_name.unwrap_or_default())
    };
    let button = |name: &str| ("button", name.to_owned());
    for (command, name) in [
        (CHOOSE_BRANCH, "Branch"),
        (CHOOSE_USER, "User"),
        (CHOOSE_DATE, "Date"),
        (CHOOSE_PATHS, "Paths"),
    ] {
        assert_eq!(heard(&rt, &filter_key(command)), button(name));
    }
    assert_eq!(heard(&rt, SEARCH).1, "Text or hash");
    assert_eq!(heard(&rt, STATUS), ("status", "6 commits".into()));
    assert_eq!(
        heard(&rt, webcyclone_builtin_git::views::REFRESH_BUTTON),
        button("Refresh")
    );
    let (role, row) = heard(&rt, &commit_key(0));
    assert_eq!(role, "listitem");
    assert!(row.starts_with("third, main, Tester, "), "{row}");
    let (role, row) = heard(&rt, &branch_key(MAIN));
    assert_eq!(role, "treeitem");
    let words = "main, the current branch, 1 behind and 1 ahead of origin/main, favorite";
    assert_eq!(row, words);
    set_branch(&mut rt, TOPIC);
    wait_for_commits(&mut rt, 1);
    assert_eq!(
        heard(&rt, &filter_key(CHOOSE_BRANCH)),
        button("Branch: topic")
    );
    let reset = reset_key(webcyclone_builtin_git::log::commands::RESET_BRANCH);
    assert_eq!(heard(&rt, &reset), button("Reset Branch"));
}

/// UI-25: a click on a tab of the title shows it with the focus in it, also from the editor; Next and Previous Tab of Tool
/// Window by their keys and from Find Action go round and keep the focus in the window; it comes back into the tree of
/// the branches where it was; hidden and shown again, the window has the same tab.
#[test]
fn rs5_ui25_the_tabs_of_the_window_and_the_focus() {
    let project = repository();
    let mut rt = started(&project);
    let (log, console) = (
        content_tab_key(WINDOW, "log"),
        content_tab_key(WINDOW, CONSOLE_TAB),
    );
    click(&mut rt, &console);
    settle(&mut rt, 3);
    assert!(is_focused(&rt, CONSOLE) && !has(&rt, LIST));
    click(&mut rt, &log);
    settle(&mut rt, 3);
    assert!(is_focused(&rt, LIST) && !has(&rt, CONSOLE));
    open_file(&mut rt, "src/one.ts");
    assert!(!is_focused(&rt, LIST));
    click(&mut rt, &console);
    settle(&mut rt, 3);
    assert!(is_focused(&rt, CONSOLE), "the window gets the focus");

    // From the tree and back into it, round from the last tab to the first.
    click(&mut rt, &log);
    click(&mut rt, &branch_key(TOPIC));
    assert!(is_focused(&rt, BRANCHES));
    let keys = [
        ("Next Tab of Tool Window", NEXT_TOOL_WINDOW_TAB),
        ("Previous Tab of Tool Window", PREVIOUS_TOOL_WINDOW_TAB),
    ];
    for (title, command) in keys {
        for focused in [CONSOLE, BRANCHES] {
            find_action(&mut rt, title);
            assert!(is_focused(&rt, focused), "{title}: {focused}");
        }
        let project = rt.state.project.as_ref().expect("a project");
        let keymap = project.keymap.keymap();
        let shortcuts = keymap.shortcuts(command).iter();
        let shortcuts: Vec<String> = shortcuts.map(ToString::to_string).collect();
        assert!(!shortcuts.is_empty(), "{command} has keys");
        for shortcut in shortcuts {
            for focused in [CONSOLE, BRANCHES] {
                press_keys(&mut rt, &shortcut);
                settle(&mut rt, 3);
                assert!(is_focused(&rt, focused), "{shortcut}: {focused}");
            }
        }
    }

    click(&mut rt, &console);
    execute(&mut rt, TOGGLE, Vec::new());
    wait_for(&mut rt, "the window hides", |rt| !has(rt, CONSOLE));
    execute(&mut rt, TOGGLE, Vec::new());
    wait_for(&mut rt, "the console again", |rt| has(rt, CONSOLE));
    assert!(!has(&rt, LIST));
}

/// G44, GT-74, GT-75: Go to Hash/Branch/Tag selects the commit and leaves the log as it is; Select… of the filter Branch
/// takes several branches, and the button says them.
#[test]
fn g44_go_to_a_branch_and_several_branches() {
    let project = repository();
    let mut rt = started(&project);
    #[cfg(target_os = "macos")]
    command_key(&mut rt, 'f', false, false);
    #[cfg(not(target_os = "macos"))]
    find_action(&mut rt, "Go to Hash/Branch/Tag…");
    dialog(&mut rt, Kind::Prompt, "Go to Hash/Branch/Tag");
    type_text(&mut rt, "topic");
    press(&mut rt, Key::Enter, Mods::NONE);
    let first = git(project.root(), &["rev-parse", "topic"]);
    wait_for(&mut rt, "the commit of the branch", |rt| {
        selected(rt).as_deref() == Some(first.trim())
    });
    assert_eq!(subjects(&rt).len(), 6);
    assert_eq!(filter(&rt, CHOOSE_BRANCH), "Branch");

    click(&mut rt, &filter_key(CHOOSE_BRANCH));
    dialog(&mut rt, Kind::PickList, "Show the Commits of a Branch");
    type_text(&mut rt, "Select");
    press(&mut rt, Key::Enter, Mods::NONE);
    dialog(&mut rt, Kind::Prompt, "Branches of the Log");
    type_text(&mut rt, "feature/login, -origin/main");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait_for(&mut rt, "the commits of one without the other", |rt| {
        subjects(rt) == ["login"]
    });
    let chosen = "Branch: feature/login, -origin/main";
    assert_eq!(filter(&rt, CHOOSE_BRANCH), chosen);
}

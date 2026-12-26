//! The menu of a commit of the log (G8, docs/decisions/0197) in the window, on a real repository: what it has, the menus
//! of the branches and the tags of the commit in it, and the actions from the menu and from Find Action with what they
//! ask.

use rune::{Key, Mods, PhysicalInput, Runtime};
use webcyclone_builtin_git::{
    branch_actions as actions,
    history::{
        self, compare, file, reset, rewrite,
        show::{CLOSE, SHOW_REPOSITORY},
    },
    hosting,
    log::commands::{COPY_REVISION, WINDOW},
    patch::{COPY_OF_COMMIT, CREATE_OF_COMMIT},
    views::{
        HISTORY_PATH, OPTIONS_BUTTON, PLAN_MESSAGE, branch_key, commit::MESSAGE, commit_key,
        file_key, hash_key, repository_key, subject_key,
    },
};
use webcyclone_ui::{
    State,
    menus::Line,
    palettes::{self, Kind},
    testing::{
        TestProject, click, element, open_the_submenu_of, rect, settle, shown_in_menu, wait_until,
    },
    tool_windows::{menu_item_key, menu_item_of_key, menu_key, submenu_key},
};

use crate::git_views::{
    kit::{answer, dialog, find_action, git, has, press, type_text, wait_for},
    log::{
        TOPIC, branch, commit, repository, right_click, started, started_with, subjects,
        wait_for_commits,
    },
};

const TAG: &str = "refs/tags/v1.0";

fn row_of(rt: &Runtime<State>, subject: &str) -> usize {
    let mut subjects = subjects(rt).into_iter();
    let found = subjects.position(|found| found == subject);
    found.unwrap_or_else(|| panic!("no commit {subject}"))
}

/// The lines of the menu of the commit.
fn menu_of(rt: &mut Runtime<State>, subject: &str) -> Vec<Line> {
    let row = row_of(rt, subject);
    right_click(rt, &commit_key(row));
    let menu = rt.state.tool_windows.menu(WINDOW);
    menu.expect("the menu is open")
}

/// Selects the commit.
fn select(rt: &mut Runtime<State>, subject: &str) {
    let row = row_of(rt, subject);
    click(rt, &commit_key(row));
    settle(rt, 2);
}

fn id(project: &TestProject, name: &str) -> String {
    let id = git(project.root(), &["rev-parse", name]);
    id.trim().to_owned()
}

fn head(project: &TestProject) -> String {
    let name = git(project.root(), &["rev-parse", "--abbrev-ref", "HEAD"]);
    name.trim().to_owned()
}

/// G8, GT-89, 90, 91, 96, 98, 99: the menu of the commit of the current branch and of one with a branch and a tag, which
/// have there the menus they have in the tree of the branches.
#[test]
fn g8_the_menu_of_a_commit_in_the_window() {
    let project = repository();
    let mut rt = started(&project);
    let third = id(&project, "main");
    let lines = menu_of(&mut rt, "third");
    let shown = shown_in_menu(&lines);
    let of_main = "Branch 'main' ▸ New Branch from 'main'…, New Worktree…, —, Show Diff with Working Tree, —, Update, Push…, \
                   Tracked Branch…, Reset to the Tracked Branch…, —, Rename…, Delete (off), —, Mark as Favorite, Copy Name";
    let expected = [
        "Copy Revision Number".to_owned(),
        "Create Patch…".into(),
        "Copy as Patch to Clipboard".into(),
        "Cherry-Pick (off)".into(),
        "—".into(),
        format!("Checkout Revision '{}'", &third[..8]),
        "Show Repository at Revision".into(),
        "Compare with Local".into(),
        "—".into(),
        "Reset Current Branch to Here…".into(),
        "Revert Commit".into(),
        "Undo Commit".into(),
        "—".into(),
        "Edit Commit Message…".into(),
        "Fixup…".into(),
        "Squash Into…".into(),
        "Drop Commit".into(),
        "Interactively Rebase from Here…".into(),
        "—".into(),
        "Rebase 'main' onto Selected Commit… (off)".into(),
        "Push All up to Here…".into(),
        "—".into(),
        of_main.into(),
        "New Branch…".into(),
        "New Tag…".into(),
        "—".into(),
        "Copy Link to Commit".into(),
        "View Commit in Browser".into(),
    ];
    assert_eq!(shown, expected);
    press(&mut rt, Key::Escape, Mods::NONE);

    let first = id(&project, "topic");
    let shown = shown_in_menu(&menu_of(&mut rt, "first"));
    assert_eq!(
        shown[5],
        format!("Checkout ▸ topic, Revision '{}'", &first[..8])
    );
    assert_eq!(shown[18], "Rebase 'main' onto Selected Commit…");
    let of_topic = "Branch 'topic' ▸ Checkout, New Branch from 'topic'…, New Worktree…, Checkout and Rebase onto 'main', ";
    assert!(shown[21].starts_with(of_topic), "{shown:?}");
    assert!(shown[22].starts_with("Tag 'v1.0' ▸ "), "{shown:?}");
    // The window Git is at the bottom, and the whole menu is in sight still.
    let lines =
        [COPY_REVISION, hosting::OPEN_COMMIT].map(|it| rect(&rt, &menu_item_key(WINDOW, it)));
    let menu = rect(&rt, &menu_key(WINDOW));
    assert!(lines.iter().all(|line| line[3] == 24.), "{lines:?}");
    assert!(menu[1] >= 8. && menu[1] + menu[3] <= 820. - 8., "{menu:?}");
    assert!(
        lines[1][1] + lines[1][3] <= menu[1] + menu[3],
        "{lines:?} in {menu:?}"
    );
}

/// G42, GT-66: the patch of the commit under the menu goes onto the clipboard, or into a file with its number, whose name
/// is asked for.
#[test]
fn g42_gt66_the_patch_of_a_commit_from_its_menu() {
    let project = repository();
    let mut rt = started(&project);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let choose = |rt: &mut Runtime<State>, command: &str| {
        menu_of(rt, "Fix the login");
        click(rt, &menu_item_key(WINDOW, command));
    };
    choose(&mut rt, COPY_OF_COMMIT);
    wait_for(&mut rt, "the patch", |_| {
        let text = clipboard.text().unwrap_or_default();
        text.contains("Subject: [PATCH] Fix the login")
    });
    choose(&mut rt, CREATE_OF_COMMIT);
    dialog(&mut rt, Kind::Prompt, "Create Patch");
    press(&mut rt, Key::Enter, Mods::NONE);
    let id = id(&project, "main~2");
    let file = project.root().join(format!("{}.patch", &id[..8]));
    // git makes the file first and writes into it after that.
    let read = || std::fs::read_to_string(&file).unwrap_or_default();
    wait_for(&mut rt, "the file", |_| !read().is_empty());
    let written = read();
    assert!(written.starts_with(&format!("From {id} ")), "{written}");
}

/// G8, GT-99: an item of the menu of a branch acts on this branch, though the commit is what is selected; so does one of
/// a tag.
#[test]
fn g8_gt99_the_menu_of_a_branch_of_the_commit_acts_on_the_branch() {
    let project = repository();
    let mut rt = started(&project);
    let choose = |rt: &mut Runtime<State>, command: &str, element: &str| {
        let lines = menu_of(rt, "first");
        let item = format!("{command} {element}");
        open_the_submenu_of(rt, &lines, &item, |name| submenu_key(WINDOW, name));
        click(rt, &menu_item_of_key(WINDOW, command, element));
        settle(rt, 2);
    };
    choose(&mut rt, actions::NEW, TAG);
    dialog(&mut rt, Kind::Prompt, "New Branch");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt, 3);
    choose(&mut rt, actions::COMPARE, TOPIC);
    wait_for(&mut rt, "the comparison", |rt| {
        branch(rt) == "Branch: topic ⇄ main"
    });
    assert!(rt.state.tool_windows.menu(WINDOW).is_none(), "it closes");
}

/// G8, GT-89: Checkout of the commit has its branches and the revision.
#[test]
fn g8_gt89_checkout_of_a_branch_and_of_the_revision_from_the_menu() {
    let project = repository();
    let mut rt = started(&project);
    let lines = menu_of(&mut rt, "first");
    open_the_submenu_of(&mut rt, &lines, history::CHECKOUT, |name| {
        submenu_key(WINDOW, name)
    });
    click(&mut rt, &menu_item_of_key(WINDOW, actions::CHECKOUT, TOPIC));
    wait_for(&mut rt, "the branch", |_| head(&project) == "topic");

    let second = id(&project, "main~2");
    menu_of(&mut rt, "Fix the login");
    click(&mut rt, &menu_item_key(WINDOW, history::CHECKOUT));
    wait_for(&mut rt, "the revision", |_| id(&project, "HEAD") == second);
    assert_eq!(head(&project), "HEAD");
}

/// G8, GT-91, GT-98: the actions of the selected commit from Find Action: the name of a tag is asked in a field, the
/// rebase in a question where Enter does nothing, and Undo takes the branch back. In the tree of the branches they are
/// not offered: what is selected there is a branch.
#[test]
fn g8_the_actions_of_the_selected_commit_from_find_action() {
    let project = repository();
    let mut rt = started(&project);
    let shared = id(&project, "main~1");
    select(&mut rt, "Three files");
    find_action(&mut rt, "New Tag on Selected Commit…");
    dialog(&mut rt, Kind::Prompt, "New Tag");
    type_text(&mut rt, "v2");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait_for(&mut rt, "the tag", |_| {
        git(project.root(), &["tag", "--list"]) == "v1.0\nv2\n"
    });
    assert_eq!(id(&project, "v2"), shared);

    let before = id(&project, "main");
    let theirs = id(&project, "origin/main");
    wait_for_commits(&mut rt, 6);
    select(&mut rt, "on the remote");
    find_action(&mut rt, "Rebase Current Branch onto Selected Commit…");
    let choices = dialog(&mut rt, Kind::Confirm, "Rebase onto Selected Commit");
    assert_eq!(choices, ["Cancel", "Rebase"]);
    answer(&mut rt, "Rebase");
    wait_for(&mut rt, "the rebase", |_| id(&project, "main~1") == theirs);
    wait_for(&mut rt, "the end of the operation", |rt| {
        subjects(rt).first().is_some_and(|first| first == "third")
    });
    find_action(&mut rt, "Undo Last Rebase or Reset");
    wait_for(&mut rt, "the way back", |_| id(&project, "main") == before);

    click(&mut rt, &branch_key(TOPIC));
    settle(&mut rt, 3);
    rt.update(|s, tx| palettes::open_palette(s, Kind::FindAction, tx));
    settle(&mut rt, 2);
    type_text(&mut rt, "New Tag on Selected Commit…");
    settle(&mut rt, 2);
    let rows = rt.state.palettes.open.iter().flat_map(|open| &open.rows);
    let mut found = rows.filter(|row| row.label.starts_with("New Tag on"));
    assert!(found.all(|row| !row.available), "gray, or not there");
}

/// G9, GT-94, GT-95: Undo Commit from the menu puts the commit into the window Commit with its message, and Undo makes it
/// again; Reset Current Branch from Find Action chooses the way in a list, and the hard one asks first.
#[test]
fn g9_undo_and_reset_in_the_window() {
    let project = repository();
    let mut rt = started(&project);
    let (last, shared) = (id(&project, "main"), id(&project, "main~1"));
    menu_of(&mut rt, "third");
    click(&mut rt, &menu_item_key(WINDOW, reset::UNDO_COMMIT));
    wait_for(&mut rt, "the message in the window Commit", |rt| {
        has(rt, MESSAGE) && element(rt, MESSAGE).text.as_deref() == Some("third")
    });
    assert_eq!(id(&project, "main"), shared);
    find_action(&mut rt, "Undo Last Rebase or Reset");
    wait_for(&mut rt, "the commit again", |_| {
        id(&project, "main") == last
    });
    wait_for(&mut rt, "no message", |rt| {
        element(rt, MESSAGE).text.unwrap_or_default().is_empty()
    });

    // The log stays below.
    wait_for_commits(&mut rt, 6);
    wait_for(&mut rt, "the last commit in the log", |rt| {
        subjects(rt).first().is_some_and(|first| first == "third")
    });
    select(&mut rt, "Three files");
    find_action(&mut rt, "Reset Current Branch to Selected Commit…");
    let ways = dialog(&mut rt, Kind::PickList, "Reset");
    let names: Vec<&str> = ways
        .iter()
        .filter_map(|way| way.split(':').next())
        .collect();
    assert_eq!(names, ["Soft", "Mixed", "Hard", "Keep"]);
    rt.update(|s, tx| palettes::choose(s, 2, tx));
    wait_until(&mut rt, "the question", |s| {
        let open = s.palettes.open.as_ref();
        open.is_some_and(|open| open.kind == Kind::Confirm)
    });
    let choices = dialog(&mut rt, Kind::Confirm, "Reset and Throw Changes Away");
    assert_eq!(choices, ["Cancel", "Reset"]);
    assert_eq!(id(&project, "main"), last, "not before the answer");
    answer(&mut rt, "Reset");
    wait_for(&mut rt, "the reset", |_| id(&project, "main") == shared);
    assert!(!project.root().join("src/three.ts").exists());
}

/// Whether Find Action has the command, and not gray.
fn is_offered(rt: &mut Runtime<State>, title: &str) -> bool {
    rt.update(|s, tx| palettes::open_palette(s, Kind::FindAction, tx));
    settle(rt, 2);
    type_text(rt, title);
    settle(rt, 2);
    let mut rows = rt.state.palettes.open.iter().flat_map(|open| &open.rows);
    let is_offered = rows.any(|row| row.label == title && row.available);
    press(rt, Key::Escape, Mods::NONE);
    settle(rt, 3);
    is_offered
}

/// G10, GT-73, GT-100: with Cmd a second commit is selected; the menu and Find Action have what is done with both, and
/// Compare Versions shows the files that differ in them.
#[test]
fn g10_two_commits_are_compared_in_the_window() {
    const NEW_TAG: &str = "New Tag on Selected Commit…";
    let project = repository();
    let mut rt = started(&project);
    select(&mut rt, "Three files");
    assert!(is_offered(&mut rt, NEW_TAG));
    assert!(!is_offered(&mut rt, "Compare Selected Commits"));
    let also = match cfg!(target_os = "macos") {
        true => Mods {
            cmd: true,
            ..Mods::NONE
        },
        false => Mods {
            ctrl: true,
            ..Mods::NONE
        },
    };
    rt.physical_input(PhysicalInput::Modifiers(also));
    select(&mut rt, "third");
    rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
    assert!(!is_offered(&mut rt, NEW_TAG), "of one commit");
    let lines = menu_of(&mut rt, "Three files");
    let expected = [
        "Copy Revision Numbers",
        "Cherry-Pick",
        "—",
        "Compare Versions",
        "—",
        "Revert Commits",
        "Squash Commits…",
        "Drop Commits",
    ];
    assert_eq!(shown_in_menu(&lines), expected);
    click(&mut rt, &menu_item_key(WINDOW, compare::COMPARE_VERSIONS));
    let files = dialog(&mut rt, Kind::PickList, "Differences of Two Commits");
    assert_eq!(files, ["src/three.ts"]);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt, 3);
    find_action(&mut rt, "Compare Selected Commits");
    dialog(&mut rt, Kind::PickList, "Differences of Two Commits");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait_until(&mut rt, "the difference", |s| s.palettes.open.is_none());
}

/// G10, GT-100: the keys of Compare Versions work with two commits selected, and with a file of a commit they are the ones
/// of its difference as before.
#[cfg(target_os = "macos")]
#[test]
fn g10_gt100_the_keys_of_compare_versions() {
    let project = repository();
    let mut rt = started(&project);
    select(&mut rt, "Three files");
    let shift = Mods {
        shift: true,
        ..Mods::NONE
    };
    press(&mut rt, Key::Up, shift);
    settle(&mut rt, 3);
    crate::git_views::kit::command_key(&mut rt, 'd', false, false);
    dialog(&mut rt, Kind::PickList, "Differences of Two Commits");
}

/// G14, GT-111, GT-113: from the menu of a file of the commit: the version of the commit opens in a tab, and it comes back
/// into the working tree, after a question when the working file has changes.
#[test]
fn g14_a_file_of_a_commit_in_the_window() {
    let project = repository();
    let path = project.root().join("src/login.ts");
    let before = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, "let mine;\n").unwrap();
    let mut rt = started(&project);
    select(&mut rt, "Fix the login");
    let choose = |rt: &mut Runtime<State>, command: &str| {
        wait_for(rt, "the files", |rt| has(rt, &file_key(2)));
        right_click(rt, &file_key(2));
        settle(rt, 3);
        click(rt, &menu_item_key(WINDOW, command));
        settle(rt, 3);
    };
    choose(&mut rt, file::OPEN_REVISION);
    wait_for(&mut rt, "the version of the commit", |rt| {
        let mut texts = rt.elements().into_iter();
        texts.any(|it| it.path.contains("git-diff") && it.text.as_deref() == Some(before.trim()))
    });
    choose(&mut rt, file::GET);
    dialog(&mut rt, Kind::Confirm, "Get from Revision");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "let mine;\n");
    answer(&mut rt, "Get");
    // Git takes the file away before it writes the other one.
    wait_for(&mut rt, "the file", |_| {
        std::fs::read_to_string(&path).is_ok_and(|text| text == before)
    });
}

/// G15, GT-115, GT-120: History Up to Here of a file of a commit opens the tab of its history, with what became of the file
/// in the selected commit beside the commits; another commit has its own, and its page on the server (G31). The tab closes.
#[test]
fn g15_the_history_of_a_file_in_the_window() {
    let project = repository();
    commit(&project, 6, &["src/login.ts"], "Again the login");
    let remote = "git@git.example.com:shop/web.git";
    git(project.root(), &["config", "remote.origin.url", remote]);
    let mut rt = started_with(&project, 7);
    select(&mut rt, "Again the login");
    wait_for(&mut rt, "the files", |rt| has(rt, &file_key(2)));
    right_click(&mut rt, &file_key(2));
    settle(&mut rt, 3);
    click(&mut rt, &menu_item_key(WINDOW, file::HISTORY));
    let subject = |rt: &Runtime<State>, row: usize| {
        let key = subject_key(row);
        has(rt, &key).then(|| element(rt, &key).text.unwrap_or_default())
    };
    wait_for(&mut rt, "the history", |rt| {
        has(rt, HISTORY_PATH) && subject(rt, 1).as_deref() == Some("Fix the login")
    });
    assert_eq!(subject(&rt, 0).as_deref(), Some("Again the login"));
    assert_eq!(subject(&rt, 2), None);
    let shows = |rt: &Runtime<State>, line: &str| {
        let mut texts = rt.elements().into_iter();
        texts.any(|it| it.path.contains("git-diff") && it.text.as_deref() == Some(line))
    };
    let (last, first) = ("let x; // Again the login", "let x; // Fix the login");
    wait_for(&mut rt, "both sides of the last one", |rt| {
        shows(rt, last) && shows(rt, first)
    });
    click(&mut rt, &commit_key(1));
    wait_for(&mut rt, "the first one alone", |rt| {
        shows(rt, first) && !shows(rt, last)
    });
    right_click(&mut rt, &commit_key(1));
    settle(&mut rt, 3);
    click(&mut rt, &menu_item_key(WINDOW, hosting::OPEN_COMMIT));
    wait_for(&mut rt, "the page of the commit", |_| {
        !project.links().is_empty()
    });
    let fix = git(
        project.root(),
        &["log", "--format=%H", "--grep=Fix the login"],
    );
    let page = format!("https://git.example.com/shop/web/-/commit/{}", fix.trim());
    assert_eq!(project.links(), [page]);
    click(&mut rt, CLOSE);
    wait_for(&mut rt, "the log again", |rt| !has(rt, HISTORY_PATH));
    assert_eq!(subjects(&rt).len(), 7);
}

/// G45, GT-80, GT-86: View Options from its button: what is chosen in the list is in the window, a column and the difference
/// of the selected file beside the commits, which goes along with the selection.
#[test]
fn g45_the_view_options_in_the_window() {
    let project = repository();
    let mut rt = started(&project);
    select(&mut rt, "Fix the login");
    wait_for(&mut rt, "the files", |rt| has(rt, &file_key(2)));
    let choose = |rt: &mut Runtime<State>, name: &str| {
        click(rt, OPTIONS_BUTTON);
        dialog(rt, Kind::PickList, "View Options");
        // The plugin gives the rows a little after the list is open.
        let row_of = |rt: &Runtime<State>| {
            let open = rt.state.palettes.open.as_ref()?;
            open.rows.iter().position(|row| row.label == name)
        };
        wait_for(rt, name, |rt| row_of(rt).is_some());
        let row = row_of(rt).unwrap();
        rt.update(|s, tx| palettes::choose(s, row, tx));
        settle(rt, 3);
    };
    assert!(!has(&rt, &hash_key(0)));
    choose(&mut rt, "Hash");
    wait_for(&mut rt, "the hashes", |rt| has(rt, &hash_key(0)));
    let shows = |rt: &Runtime<State>, line: &str| {
        let mut texts = rt.elements().into_iter();
        texts.any(|it| it.path.contains("git-diff") && it.text.as_deref() == Some(line))
    };
    let (login, third) = ("let x; // Fix the login", "let x; // third");
    assert!(!shows(&rt, login));
    choose(&mut rt, "Diff Preview");
    wait_for(&mut rt, "the difference", |rt| shows(rt, login));
    select(&mut rt, "third");
    wait_for(&mut rt, "the difference of the other", |rt| {
        shows(rt, third) && !shows(rt, login)
    });
    choose(&mut rt, "Diff Preview");
    wait_for(&mut rt, "no difference", |rt| !shows(rt, third));
}

/// G43, GT-88: Show Repository at Revision of a commit opens the tab with the files of the project as they were at it: a
/// folder opens, a file opens as it was, and the tab closes.
#[test]
fn g43_gt88_the_files_at_a_commit_in_the_window() {
    let project = repository();
    let mut rt = started(&project);
    menu_of(&mut rt, "Fix the login");
    click(&mut rt, &menu_item_key(WINDOW, SHOW_REPOSITORY));
    let row = |rt: &Runtime<State>, row: usize| {
        let key = repository_key(row);
        has(rt, &key).then(|| element(rt, &key).label.unwrap_or_default())
    };
    wait_for(&mut rt, "the root", |rt| {
        row(rt, 0).as_deref() == Some("src")
    });
    assert_eq!(
        row(&rt, 1),
        None,
        "the files of the first commit are in src"
    );
    click(&mut rt, &format!("{}-arrow", repository_key(0)));
    wait_for(&mut rt, "the folder", |rt| {
        row(rt, 2).as_deref() == Some("one.ts")
    });
    assert_eq!(row(&rt, 1).as_deref(), Some("login.ts"));
    assert_eq!(row(&rt, 3), None, "the later files are not there");
    click(&mut rt, &repository_key(1));
    press(&mut rt, Key::Enter, Mods::NONE);
    wait_for(&mut rt, "the file as it was", |rt| {
        let mut texts = rt.elements().into_iter();
        let line = "let x; // Fix the login";
        texts.any(|it| it.path.contains("git-diff") && it.text.as_deref() == Some(line))
    });
    click(&mut rt, CLOSE);
    wait_for(&mut rt, "the log again", |rt| has(rt, &commit_key(0)));
}

/// G11, GT-103: Edit Commit Message of an earlier commit: the tab has its message in a field with the focus, and once it is
/// saved the log has the commit with the new one; Undo of the notification takes the branch back.
#[test]
fn g11_gt103_the_message_of_an_earlier_commit_in_the_window() {
    let project = repository();
    let mut rt = started(&project);
    let before = id(&project, "main");
    menu_of(&mut rt, "Three files");
    click(&mut rt, &menu_item_key(WINDOW, rewrite::EDIT_MESSAGE));
    let whole = "Three files\n\nThe body tells of a LOGIN screen";
    wait_for(&mut rt, "the field of the message", |rt| {
        has(rt, PLAN_MESSAGE) && element(rt, PLAN_MESSAGE).text.as_deref() == Some(whole)
    });
    wait_for(&mut rt, "the focus", |rt| element(rt, PLAN_MESSAGE).focused);
    press(&mut rt, Key::Home, Mods::NONE);
    type_text(&mut rt, "All ");
    settle(&mut rt, 3);
    click(&mut rt, rewrite::START);
    wait_for(&mut rt, "the new commit in the log", |rt| {
        has(rt, &commit_key(0))
            && subjects(rt)
                .iter()
                .any(|it| it.ends_with("Three files") && it != "Three files")
    });
    // Said once it is over: a commit is in the log before the rebase has made the others.
    let said = "The commits of main have the new message";
    wait_for(&mut rt, "the end of the rebase", |rt| {
        let mut texts = rt.elements().into_iter();
        texts.any(|it| it.text.as_deref() == Some(said))
    });
    assert_ne!(id(&project, "main"), before);
    find_action(&mut rt, "Undo Last Rebase or Reset");
    wait_for(&mut rt, "the way back", |_| id(&project, "main") == before);
}

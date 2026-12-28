//! GIT-2, UI-27 on Rune: the window Commit on a real repository — its tabs in the title, its commands from Find Action,
//! by the keys and from the buttons, the shelf, a commit —, with the core and the editor
//! (`crates/app/tests/application/commit_window.rs` of `main`).

use rune::{Key, Mods, Runtime, rune_json::Value};
use webcyclone_builtin_git::{
    commit::{
        COLLAPSE_ALL, EXPAND_ALL, GROUP_BY_DIRECTORY, REFRESH, SELECT_OPENED_FILE,
        UNSHELVE_AND_DROP, WINDOW,
    },
    diff::commands::{NEXT_FILE, PREVIOUS_FILE},
    views::commit::{
        AMEND, CHANGES, CHECKS, COMMIT_BUTTON, FOUND, MESSAGE, SAID, SHELF, WRITE, change_key,
        check_key, shelf_key,
    },
};
use webcyclone_ui::{
    State,
    palettes::{self, Kind},
    testing::{TestProject, click, element, open_file, settle, wait_until},
    tool_windows::content_tab_key,
};

use crate::git_views::kit::{
    FILE, HEAD, OTHER_FILE, answer, command_key, dialog, document, execute, find_action, git, has,
    has_tag, lines, on_the_disk, press, quit, repository, trusted, type_text, wait_for, window,
    words, write,
};

/// The row of [`FILE`] in the changes.
fn row_of(path: &str) -> String {
    change_key(&format!("file:{path}"))
}

/// A trusted repository with [`FILE`] changed, the window Commit with the focus in its list on the file.
fn started() -> (TestProject, Runtime<State>) {
    let project = repository();
    trusted(&project);
    write(&project, FILE, &HEAD.replace("let a;", "let A;"));
    let mut rt = window(&project);
    show_the_window(&mut rt);
    // The section, then the file: the list has no directories.
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Down, Mods::NONE);
    assert_eq!(selected(&rt).as_deref(), Some("file:src/main.ts"));
    (project, rt)
}

/// The window Commit by its command, as `Cmd+0` does it: the focus is in the list.
fn show_the_window(rt: &mut Runtime<State>) {
    execute(rt, "git.toggle-commit-window", Vec::new());
    wait_for(rt, "the window shows the changes", |rt| {
        has(rt, &row_of(FILE))
    });
    wait_for(rt, "the focus in the list", |rt| {
        element(rt, CHANGES).focused
    });
}

/// The row selected in the tab in front, as the commands get it.
fn selected(rt: &Runtime<State>) -> Option<String> {
    rt.state.tool_windows.selected_element(WINDOW)
}

/// Whether a flag is on, as a reader of the screen is told.
fn is_on(rt: &Runtime<State>, key: &str) -> bool {
    fn find(value: &Value, key: &str) -> Option<bool> {
        if value.get("key").and_then(Value::as_str) == Some(key) {
            let states = value.get("states").and_then(Value::as_array)?;
            return Some(states.iter().any(|state| state.as_str() == Some("checked")));
        }
        let children = value.get("children").and_then(Value::as_array)?;
        children.iter().find_map(|child| find(child, key))
    }
    find(&rt.accessibility_json(), key) == Some(true)
}

fn head_of(project: &TestProject) -> String {
    git(project.root(), &["log", "-1", "--format=%s"])
        .trim()
        .to_owned()
}

/// UI-27, G38: the window is as wide as it is at first, and every button and flag of the tab Commit is in it.
#[test]
fn g38_ui27_every_button_is_in_sight() {
    let (_project, rt) = started();
    let window = element(&rt, "git-commit-window").rect;
    for key in [
        REFRESH,
        GROUP_BY_DIRECTORY,
        EXPAND_ALL,
        COLLAPSE_ALL,
        AMEND,
        "git.amend-earlier",
        "commit-hooks",
        "git.show-commit-checks",
        "git.message-history",
        COMMIT_BUTTON,
    ] {
        let [x, _, width, _] = element(&rt, key).rect;
        let is_in = window[0] <= x && x + width <= window[0] + window[2];
        assert!(is_in, "{key}: {x} and {width} wide in {window:?}");
    }
}

/// UI-27 (decision 60): the window Commit has the tabs Commit and Shelf in its title, Commit in front; a click and Next
/// Tab of Tool Window go to Shelf, and the conditions of the keys see it; Show Shelf, from Find Action anywhere, shows
/// the window with the shelf in front and the focus in it.
#[test]
fn rs2_ui27_the_tabs_commit_and_shelf_in_the_title_and_show_shelf() {
    let (_project, mut rt) = started();
    let tab = |rt: &Runtime<State>, id: &str| {
        let key = content_tab_key(WINDOW, id);
        (words(rt, &key).unwrap_or_default(), has(rt, &key))
    };
    assert_eq!(tab(&rt, "commit"), ("Commit".to_owned(), true));
    assert_eq!(tab(&rt, "shelf"), ("Shelf".to_owned(), true));
    assert!(has_tag(&rt, "git-changes") && !has_tag(&rt, "git-shelf"));
    execute(&mut rt, "ui.next-tool-window-tab", Vec::new());
    wait_for(&mut rt, "the shelf is empty", |rt| {
        lines(rt, SHELF)
            .first()
            .is_some_and(|line| line.starts_with("Nothing is shelved."))
    });
    assert!(has_tag(&rt, "git-shelf"), "the focus came with the tab");
    assert!(!has(&rt, CHANGES));
    click(&mut rt, &content_tab_key(WINDOW, "commit"));
    settle(&mut rt, 3);
    assert!(has(&rt, CHANGES) && has_tag(&rt, "git-changes"));
    // Show Shelf from the editor.
    open_file(&mut rt, FILE);
    settle(&mut rt, 3);
    assert!(!has_tag(&rt, "git-changes"));
    find_action(&mut rt, "Show Shelf");
    wait_for(&mut rt, "the shelf with the focus", |rt| {
        has(rt, SHELF) && element(rt, SHELF).focused
    });
    assert!(has_tag(&rt, "git-shelf"));
}

/// UI-27, UI-1, UI-4: Rollback asks and then rolls back: from Find Action, where Cancel keeps the change, and by its
/// keys; Shelve asks for a message.
#[cfg(target_os = "macos")]
#[test]
fn rs2_ui27_rollback_and_shelve_from_find_action_and_the_keys() {
    let (project, mut rt) = started();
    let changed = HEAD.replace("let a;", "let A;");
    find_action(&mut rt, "Rollback…");
    let choices = dialog(&mut rt, Kind::Confirm, "Rollback");
    assert_eq!(
        choices,
        ["Cancel", "Rollback"],
        "Cancel is the first: Enter loses nothing"
    );
    answer(&mut rt, "Cancel");
    assert_eq!(on_the_disk(&project, FILE), changed);
    assert!(element(&rt, CHANGES).focused, "the focus comes back");

    // Shelve: the field asks for a message; Escape shelves nothing.
    command_key(&mut rt, 'h', false, true);
    dialog(&mut rt, Kind::Prompt, "Shelve Changes");
    press(&mut rt, Key::Escape, Mods::NONE);
    wait_until(&mut rt, "it closes", |s| s.palettes.open.is_none());
    assert_eq!(git(project.root(), &["stash", "list"]), "");
    settle(&mut rt, 3);
    find_action(&mut rt, "Shelve Changes…");
    dialog(&mut rt, Kind::Prompt, "Shelve Changes");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt, 3);

    command_key(&mut rt, 'z', true, false);
    dialog(&mut rt, Kind::Confirm, "Rollback");
    answer(&mut rt, "Rollback");
    wait_for(&mut rt, "the file is rolled back", |_| {
        // Git takes the file away for a moment.
        let text = std::fs::read_to_string(project.root().join(FILE));
        text.is_ok_and(|text| text == HEAD)
    });
    wait_for(&mut rt, "the window follows", |rt| {
        words(rt, "commit-changes-empty").is_some()
    });
}

/// UI-27, UI-1, UI-4: Group by Directory, Expand All and Collapse All from Find Action and from their buttons; Jump to
/// Source by its keys opens the file, Select Opened File selects it; Amend by its keys takes the message of the last
/// commit and gives back what was there.
#[cfg(target_os = "macos")]
#[test]
fn rs2_ui27_the_other_commands_from_find_action_the_keys_and_the_buttons() {
    let (_project, mut rt) = started();
    let directory = change_key("directory:section:changes:src");
    find_action(&mut rt, "Group Changes by Directory");
    wait_for(&mut rt, "the tree", |rt| has(rt, &directory));
    find_action(&mut rt, "Collapse All in Commit Window");
    wait_for(&mut rt, "the section only", |rt| !has(rt, &directory));
    click(&mut rt, EXPAND_ALL);
    wait_for(&mut rt, "all is expanded", |rt| has(rt, &row_of(FILE)));
    click(&mut rt, GROUP_BY_DIRECTORY);
    wait_for(&mut rt, "the list", |rt| !has(rt, &directory));
    click(&mut rt, COLLAPSE_ALL);
    wait_for(&mut rt, "the section", |rt| !has(rt, &row_of(FILE)));
    find_action(&mut rt, "Expand All in Commit Window");
    wait_for(&mut rt, "the file", |rt| has(rt, &row_of(FILE)));

    // Amend, by its keys and from Find Action.
    wait_for(&mut rt, "the last commit is known", |rt| {
        !element(rt, AMEND).disabled
    });
    let ctrl_alt = Mods {
        ctrl: true,
        alt: true,
        ..Mods::NONE
    };
    press(&mut rt, Key::Command('m'), ctrl_alt);
    wait_for(&mut rt, "the message of the last commit", |rt| {
        element(rt, MESSAGE).text.as_deref() == Some("first")
    });
    assert_eq!(words(&rt, COMMIT_BUTTON).as_deref(), Some("Amend Commit"));
    find_action(&mut rt, "Amend Commit");
    wait_for(&mut rt, "the message of before", |rt| {
        element(rt, MESSAGE).text.unwrap_or_default().is_empty()
    });

    // Jump to Source, Select Opened File.
    click(&mut rt, &row_of(FILE));
    press(&mut rt, Key::Function(4), Mods::NONE);
    wait_for(&mut rt, "the file is open", |rt| {
        document(rt, FILE).is_some()
    });
    click(&mut rt, &change_key("section:changes"));
    find_action(&mut rt, "Select Opened File in Changes");
    wait_for(&mut rt, "the file is selected", |rt| {
        selected(rt).as_deref() == Some("file:src/main.ts")
    });
    click(&mut rt, &change_key("section:changes"));
    click(&mut rt, SELECT_OPENED_FILE);
    wait_for(&mut rt, "the file is selected again", |rt| {
        selected(rt).as_deref() == Some("file:src/main.ts")
    });
}

/// UI-27, UI-1, UI-4: the actions of the tab Shelf run on the selected entry or file from Find Action, by the keys of the
/// keymap data and from the buttons of its strip: Refresh reads what another program shelved, Show Diff of a file opens
/// its difference, Unshelve applies, Drop asks first, Unshelve and Drop applies and drops.
#[cfg(target_os = "macos")]
#[test]
fn rs2_ui27_the_actions_of_the_shelf_from_find_action_the_keys_and_the_buttons() {
    let (project, mut rt) = started();
    let changed = HEAD.replace("let a;", "let A;");
    git(project.root(), &["stash", "push", "-q", "-m", "Saved"]);
    execute(&mut rt, "git.show-shelf", Vec::new());
    click(&mut rt, REFRESH);
    let id = git(project.root(), &["rev-parse", "stash@{0}"]);
    let entry = shelf_key(id.trim());
    let file = shelf_key(&format!("{}:src/main.ts", id.trim()));
    wait_for(&mut rt, "the entry", |rt| has(rt, &entry));
    wait_for(&mut rt, "the focus", |rt| element(rt, SHELF).focused);
    press(&mut rt, Key::Down, Mods::NONE);
    assert_eq!(selected(&rt).as_deref(), Some(id.trim()));
    find_action(&mut rt, "Expand All in Commit Window");
    wait_for(&mut rt, "the files of the entry", |rt| has(rt, &file));
    press(&mut rt, Key::Down, Mods::NONE);
    command_key(&mut rt, 'd', false, false);
    wait_for(&mut rt, "the difference of the shelved file", |rt| {
        lines(rt, "diff-code-new")
            .iter()
            .any(|line| line == "let A;")
    });
    click(&mut rt, &entry);
    command_key(&mut rt, 'u', true, false);
    // Not by the file and the lock of the index, which the next command here needs: `git stash apply` takes the lock
    // twice more after it wrote the file. The plugin says when git is over.
    wait_until(&mut rt, "the entry is applied", |s| {
        let project = s.project.as_ref().unwrap();
        let shown = project.services.notifications.shown("en");
        shown.iter().any(|shown| shown.text.starts_with("Applied "))
    });
    assert_eq!(on_the_disk(&project, FILE), changed);
    git(project.root(), &["checkout", "-q", "--", FILE]);
    // Drop asks first; Cancel keeps the entry.
    click(&mut rt, &entry);
    find_action(&mut rt, "Drop Shelved Changes…");
    wait_until(&mut rt, "the question", |s| s.palettes.open.is_some());
    answer(&mut rt, "Cancel");
    assert!(!git(project.root(), &["stash", "list"]).is_empty());
    click(&mut rt, UNSHELVE_AND_DROP);
    // Not by `git stash list` while the plugin drops the entry: it fails between the log and the reference.
    let stash = project.root().join(".git/refs/stash");
    wait_for(&mut rt, "the entry is applied and dropped", |_| {
        !stash.exists()
    });
    assert_eq!(git(project.root(), &["stash", "list"]), "");
    assert_eq!(on_the_disk(&project, FILE), changed);
    wait_for(&mut rt, "the shelf is empty", |rt| !has(rt, &entry));
}

/// UI-27 (decision 58): Group Changes by Directory is kept for the next start of the project: the window shows the tree
/// again then.
#[test]
fn rs2_ui27_the_grouping_by_directory_is_kept_for_the_next_start() {
    let (project, mut rt) = started();
    let directory = change_key("directory:section:changes:src");
    assert!(!has(&rt, &directory));
    click(&mut rt, GROUP_BY_DIRECTORY);
    wait_for(&mut rt, "the tree", |rt| has(rt, &directory));
    quit(rt);
    let mut again = window(&project);
    execute(&mut again, "git.toggle-commit-window", Vec::new());
    wait_for(&mut again, "the tree at the next start", |rt| {
        has(rt, &directory)
    });
}

/// UI-27 with UI-28 (decision 62): the tab of a difference opened from the window Commit — a double click — goes through
/// the files in the order the window shows them, by name in the list, under their directories in the tree, and follows
/// when the person changes the view.
#[test]
fn rs2_ui27_ui28_the_files_of_a_difference_are_the_ones_of_the_window_in_its_order() {
    let project = repository();
    trusted(&project);
    write(&project, "b.ts", "let b;\n");
    git(project.root(), &["add", "b.ts"]);
    git(project.root(), &["commit", "-q", "-m", "b"]);
    write(&project, "b.ts", "let B;\n");
    write(&project, FILE, &HEAD.replace("let a;", "let A;"));
    write(&project, OTHER_FILE, "let O;\n");
    let mut rt = window(&project);
    show_the_window(&mut rt);
    wait_for(&mut rt, "the three files", |rt| {
        ["b.ts", FILE, OTHER_FILE]
            .iter()
            .all(|path| has(rt, &row_of(path)))
    });
    let at = |rt: &Runtime<State>, title: &str, place: &str| {
        let views = &rt.state.editor.views;
        words(rt, "diff-files") == Some(format!("{place} files"))
            && views.len() == 1
            && views[0].title().contains(title)
    };
    let row = row_of(FILE);
    click(&mut rt, &row);
    assert!(rt.state.editor.views.is_empty(), "one click selects");
    // Not a third click of the ones before.
    settle(&mut rt, 60);
    click(&mut rt, &row);
    click(&mut rt, &row);
    // The list by name: b.ts, main.ts, other.ts.
    wait_for(&mut rt, "main.ts, the second", |rt| {
        at(rt, "main.ts", "2/3")
    });
    execute(&mut rt, NEXT_FILE, Vec::new());
    wait_for(&mut rt, "other.ts after it", |rt| at(rt, "other.ts", "3/3"));
    // Grouped by directory: main.ts, other.ts, b.ts; the tab follows the window.
    click(&mut rt, GROUP_BY_DIRECTORY);
    wait_for(&mut rt, "other.ts, the second in the tree", |rt| {
        at(rt, "other.ts", "2/3")
    });
    // The button of the tab, while the focus is in the window Commit.
    assert!(element(&rt, CHANGES).focused);
    click(&mut rt, NEXT_FILE);
    wait_for(&mut rt, "b.ts, the last in the tree", |rt| {
        at(rt, "b.ts", "3/3")
    });
}

/// UI-28 with UI-1 and UI-4 (decision 62): the tab goes to the other files of the window by the keys of the data and from
/// Find Action, where the way that has no file is gray; the window that opens a file again brings the same tab with it.
#[cfg(target_os = "macos")]
#[test]
fn rs2_ui28_the_files_of_the_window_commit_by_the_keys_and_from_find_action() {
    let project = repository();
    write(&project, FILE, &HEAD.replace("let b;", "let B;"));
    write(&project, OTHER_FILE, &HEAD.replace("let f;", "let F;"));
    let mut rt = window(&project);
    show_the_window(&mut rt);
    wait_for(&mut rt, "both files", |rt| has(rt, &row_of(OTHER_FILE)));
    let at = |rt: &Runtime<State>, title: &str, place: &str| {
        let views = &rt.state.editor.views;
        words(rt, "diff-files") == Some(format!("{place} files"))
            && views.len() == 1
            && views[0].title() == title
    };
    let (first, second) = (
        "main.ts: HEAD vs Working Tree",
        "other.ts: HEAD vs Working Tree",
    );
    click(&mut rt, &row_of(FILE));
    command_key(&mut rt, 'd', false, false);
    wait_for(&mut rt, "the first file", |rt| at(rt, first, "1/2"));
    let offered = |rt: &mut Runtime<State>, title: &str| {
        rt.update(|s, tx| palettes::open_palette(s, Kind::FindAction, tx));
        settle(rt, 2);
        type_text(rt, title);
        settle(rt, 2);
        let open = rt.state.palettes.open.as_ref().expect("Find Action");
        let row = open.rows.iter().find(|row| row.label == title);
        let available = row.unwrap_or_else(|| panic!("no {title}")).available;
        press(rt, Key::Escape, Mods::NONE);
        wait_until(rt, "Find Action closes", |s| s.palettes.open.is_none());
        settle(rt, 3);
        available
    };
    assert!(offered(&mut rt, "Compare Next File"));
    assert!(!offered(&mut rt, "Compare Previous File"));
    let ctrl_shift = Mods {
        ctrl: true,
        shift: true,
        ..Mods::NONE
    };
    press(&mut rt, Key::Right, ctrl_shift);
    wait_for(&mut rt, "the second by the keys", |rt| {
        at(rt, second, "2/2")
    });
    assert!(!offered(&mut rt, "Compare Next File"));
    find_action(&mut rt, "Compare Previous File");
    wait_for(&mut rt, "the first from Find Action", |rt| {
        at(rt, first, "1/2")
    });
    press(&mut rt, Key::Right, ctrl_shift);
    wait_for(&mut rt, "the second again", |rt| at(rt, second, "2/2"));
    press(&mut rt, Key::Left, ctrl_shift);
    wait_for(&mut rt, "the first by the keys", |rt| at(rt, first, "1/2"));
    execute(&mut rt, NEXT_FILE, Vec::new());
    wait_for(&mut rt, "the second once more", |rt| at(rt, second, "2/2"));
    // The window opens the first file again: the same tab goes back to it.
    click(&mut rt, &row_of(FILE));
    command_key(&mut rt, 'd', false, false);
    wait_for(&mut rt, "the first, opened again", |rt| {
        at(rt, first, "1/2")
    });
    execute(&mut rt, NEXT_FILE, Vec::new());
    execute(&mut rt, PREVIOUS_FILE, Vec::new());
    wait_for(&mut rt, "there and back", |rt| at(rt, first, "1/2"));
}

/// UI-27 with UI-28: the difference opened from the tab Shelf goes through the files of the entry, its untracked file too.
#[test]
fn rs2_ui27_ui28_the_difference_of_a_shelved_file_goes_through_its_entry() {
    let project = repository();
    write(&project, FILE, &HEAD.replace("let a;", "let A;"));
    write(&project, OTHER_FILE, "let O;\n");
    write(&project, "n.txt", "new\n");
    git(
        project.root(),
        &["stash", "push", "-q", "-u", "-m", "Saved"],
    );
    let id = git(project.root(), &["rev-parse", "stash@{0}"]);
    let row = |path: &str| shelf_key(&format!("{}:{path}", id.trim()));
    let mut rt = window(&project);
    execute(&mut rt, "git.show-shelf", Vec::new());
    wait_for(&mut rt, "the entry", |rt| has(rt, &shelf_key(id.trim())));
    click(&mut rt, EXPAND_ALL);
    wait_for(&mut rt, "its files", |rt| has(rt, &row("n.txt")));
    click(&mut rt, &row(FILE));
    settle(&mut rt, 60);
    click(&mut rt, &row(FILE));
    click(&mut rt, &row(FILE));
    let at = |rt: &Runtime<State>, title: &str, place: &str| {
        let views = &rt.state.editor.views;
        words(rt, "diff-files") == Some(format!("{place} files"))
            && views.len() == 1
            && views[0].title().contains(title)
    };
    wait_for(&mut rt, "main.ts", |rt| at(rt, "main.ts", "1/3"));
    for (title, place) in [("other.ts", "2/3"), ("n.txt", "3/3")] {
        execute(&mut rt, NEXT_FILE, Vec::new());
        wait_for(&mut rt, title, |rt| at(rt, title, place));
    }
}

/// GIT-2: what the person sees is what is committed: a chosen file whose document has changes that are not saved is saved
/// first, and the commit has the text of the editor; the document of a file that is not chosen stays unsaved (question 17
/// of docs/decisions/0050).
#[test]
fn rs2_git2_the_documents_of_the_chosen_files_are_saved_before_the_commit() {
    let project = repository().settings("[editor]\nautosave = false\n");
    trusted(&project);
    write(&project, FILE, "let a1;\n");
    write(&project, OTHER_FILE, "let o2;\n");
    let mut rt = window(&project);
    for (path, typed) in [(FILE, "/* typed */ "), (OTHER_FILE, "/* not chosen */ ")] {
        open_file(&mut rt, path);
        type_text(&mut rt, typed);
    }
    show_the_window(&mut rt);
    wait_for(&mut rt, "both files", |rt| has(rt, &row_of(OTHER_FILE)));
    let modified = |rt: &Runtime<State>, path: &str| {
        let mut tabs = rt.state.editor.tabs.iter();
        let tab = tabs.find(|tab| tab.name == path);
        tab.expect("an open document").is_modified()
    };
    assert!(modified(&rt, FILE) && modified(&rt, OTHER_FILE));
    click(&mut rt, &check_key(&format!("file:{OTHER_FILE}")));
    click(&mut rt, MESSAGE);
    type_text(&mut rt, "Saved first");
    click(&mut rt, COMMIT_BUTTON);
    wait_for(&mut rt, "the commit", |rt| {
        words(rt, SAID).is_some_and(|said| said.contains(": Saved first"))
    });
    let committed = git(project.root(), &["show", "HEAD:src/main.ts"]);
    assert_eq!(committed, "/* typed */ let a1;\n", "the text of the editor");
    let files = git(
        project.root(),
        &["show", "--format=", "--name-only", "HEAD"],
    );
    assert_eq!(files, "src/main.ts\n");
    assert!(!modified(&rt, FILE), "saved");
    assert!(modified(&rt, OTHER_FILE), "not chosen: not saved");
    assert_eq!(on_the_disk(&project, OTHER_FILE), "let o2;\n");
}

/// G40, GT-53: the core and the plugin together: a new note holds the commit back, one that was there does not count; Commit
/// Anyway makes the commit.
#[test]
fn g40_a_new_note_holds_the_commit_back() {
    let project = repository();
    trusted(&project);
    let with_a_note = HEAD.replace("let g;", "let g; // TODO old");
    write(&project, FILE, &with_a_note);
    git(project.root(), &["commit", "-q", "-am", "an old note"]);
    let changed = with_a_note.replace("let a;", "let A; // TODO later");
    write(&project, FILE, &changed);
    let mut rt = window(&project);
    show_the_window(&mut rt);
    click(&mut rt, MESSAGE);
    type_text(&mut rt, "Checked");
    let ctrl = Mods {
        ctrl: true,
        ..Mods::NONE
    };
    press(&mut rt, Key::Command('o'), ctrl);
    wait_for(&mut rt, "the flags", |rt| has(rt, CHECKS));
    click(&mut rt, "git.check-notes");
    wait_for(&mut rt, "the flag is on", |rt| is_on(rt, "git.check-notes"));
    click(&mut rt, COMMIT_BUTTON);
    let first = format!("{FOUND}-0");
    wait_for(&mut rt, "what was found", |rt| has(rt, &first));
    let said = element(&rt, &first).label.map(|label| label.to_string());
    assert_eq!(said.as_deref(), Some("src/main.ts:1 TODO later"));
    assert!(!has(&rt, &format!("{FOUND}-1")), "the old one is not new");
    assert_eq!(head_of(&project), "an old note");
    click(&mut rt, "git.commit-anyway");
    wait_for(&mut rt, "the commit", |rt| {
        words(rt, SAID).is_some_and(|said| said.contains(": Checked"))
    });
    assert_eq!(head_of(&project), "Checked");
}

/// G40, RN-81: the core and the plugin together: the tests that the files have to do with run first, and a failed one holds
/// the commit back.
#[test]
fn g40_rn81_the_tests_run_before_the_commit() {
    use std::os::unix::fs::PermissionsExt;
    let project = repository();
    trusted(&project);
    let jest = concat!(
        "#!/bin/sh\n",
        "printf '{\"is\":\"test\",\"file\":\"%s/src/main.test.ts\",\"names\":[\"adds\"],",
        "\"state\":\"failed\",\"line\":2}\\n' \"$PWD\" >> \"$WEBCYCLONE_TESTS\"\nexit 1\n",
    );
    let program = project.root().join("node_modules/.bin/jest");
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    std::fs::write(&program, jest).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let manifest = r#"{ "devDependencies": { "jest": "29" } }"#;
    write(&project, "package.json", manifest);
    write(&project, ".gitignore", "node_modules\n");
    git(project.root(), &["add", "."]);
    git(project.root(), &["commit", "-q", "-m", "tools"]);
    write(&project, FILE, &HEAD.replace("let a;", "let A;"));
    let mut rt = window(&project);
    show_the_window(&mut rt);
    click(&mut rt, MESSAGE);
    type_text(&mut rt, "Tested");
    execute(&mut rt, "git.show-commit-checks", Vec::new());
    wait_for(&mut rt, "the flags", |rt| has(rt, CHECKS));
    click(&mut rt, "git.check-tests");
    wait_for(&mut rt, "the flag is on", |rt| is_on(rt, "git.check-tests"));
    click(&mut rt, COMMIT_BUTTON);
    let first = format!("{FOUND}-0");
    wait_for(&mut rt, "what was found", |rt| has(rt, &first));
    let said = element(&rt, &first).label.map(|label| label.to_string());
    assert_eq!(said.as_deref(), Some("src/main.test.ts:2 Tests: adds"));
    assert_eq!(head_of(&project), "tools");
}

/// GIT-2, UI-2: Enter in the window shows the difference with a flag for each group; a group left out there makes the file
/// partly checked in the window, and the commit has exactly the chosen group.
#[test]
fn rs2_git2_ui2_the_flags_of_a_difference_and_the_window_agree() {
    let project = repository();
    trusted(&project);
    let changed = HEAD.replace("let a;", "let A;").replace("let g;", "let G;");
    write(&project, FILE, &changed);
    let mut rt = window(&project);
    show_the_window(&mut rt);
    let row = check_key(&format!("file:{FILE}"));
    let checked = |rt: &Runtime<State>, key: &str| words(rt, key).unwrap_or_default();
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Down, Mods::NONE);
    let whole = checked(&rt, &row);
    press(&mut rt, Key::Text(" ".into()), Mods::NONE);
    let left_out = checked(&rt, &row);
    press(&mut rt, Key::Text(" ".into()), Mods::NONE);
    assert_eq!(checked(&rt, &row), whole);
    press(&mut rt, Key::Enter, Mods::NONE);
    wait_for(&mut rt, "the difference with its flags", |rt| {
        words(rt, "diff-differences").as_deref() == Some("2 differences, 2 included")
    });
    click(&mut rt, "diff-choose-0");
    wait_for(&mut rt, "the window follows", |rt| {
        let now = checked(rt, &row);
        now != whole && now != left_out
    });
    assert_eq!(
        words(&rt, "diff-differences").as_deref(),
        Some("2 differences, 1 included")
    );
    click(&mut rt, MESSAGE);
    type_text(&mut rt, "Only G");
    click(&mut rt, COMMIT_BUTTON);
    wait_for(&mut rt, "the commit", |rt| {
        words(rt, SAID).is_some_and(|said| said.contains(": Only G"))
    });
    let committed = git(project.root(), &["show", "HEAD:src/main.ts"]);
    assert_eq!(
        committed,
        HEAD.replace("let g;", "let G;"),
        "exactly the chosen group"
    );
    assert_eq!(on_the_disk(&project, FILE), changed, "the file stays");
}

/// GIT-2: a commit from the window takes the files with a flag and the message that was typed, says what it committed and
/// empties the field; Amend replaces it with the file that was left out.
#[test]
fn rs2_git2_a_commit_and_an_amend_from_the_window() {
    let project = repository();
    trusted(&project);
    write(&project, FILE, &HEAD.replace("let a;", "let A;"));
    write(&project, OTHER_FILE, "let O;\n");
    let mut rt = window(&project);
    show_the_window(&mut rt);
    wait_for(&mut rt, "both files", |rt| has(rt, &row_of(OTHER_FILE)));
    click(&mut rt, &check_key(&format!("file:{OTHER_FILE}")));
    wait_for(&mut rt, "one is left out", |rt| {
        words(rt, "commit-count").as_deref() == Some("1 of 2 files chosen")
    });
    click(&mut rt, MESSAGE);
    type_text(&mut rt, "Second");
    click(&mut rt, COMMIT_BUTTON);
    wait_for(&mut rt, "the commit", |rt| {
        words(rt, SAID).is_some_and(|said| said.contains(": Second"))
    });
    assert_eq!(head_of(&project), "Second");
    let left = git(project.root(), &["status", "--short"]);
    assert_eq!(left.trim(), "M src/other.ts");
    wait_for(&mut rt, "the committed file is gone", |rt| {
        !has(rt, &row_of(FILE)) && has(rt, &row_of(OTHER_FILE))
    });
    let message = element(&rt, MESSAGE).text.unwrap_or_default();
    assert_eq!(message, "");

    click(&mut rt, &check_key(&format!("file:{OTHER_FILE}")));
    wait_for(&mut rt, "Amend can be chosen", |rt| {
        !element(rt, AMEND).disabled
    });
    click(&mut rt, AMEND);
    wait_for(&mut rt, "the message of the last commit", |rt| {
        element(rt, MESSAGE).text.as_deref() == Some("Second")
    });
    click(&mut rt, COMMIT_BUTTON);
    wait_for(&mut rt, "nothing is left", |rt| {
        words(rt, "commit-changes-empty").is_some()
    });
    assert_eq!(git(project.root(), &["status", "--short"]), "");
    let commits = git(project.root(), &["log", "--format=%s"]);
    assert_eq!(commits.trim(), "Second\nfirst", "the commit was replaced");
}

/// A program in the place of Claude Code: it keeps its arguments and its input, and answers with `says`.
#[cfg(unix)]
pub fn with_an_agent(says: &str) -> (TestProject, tempfile::TempDir) {
    use std::os::unix::fs::PermissionsExt as _;
    let directory = tempfile::tempdir().expect("a directory");
    let place = directory.path().display();
    let program = directory.path().join("claude");
    let script = format!(
        "#!/bin/sh\nfor a in \"$@\"; do printf '[%s]' \"$a\"; done > '{place}/arguments'\ncat > '{place}/input.tmp'\n\
         mv '{place}/input.tmp' '{place}/input'\n{says}\n"
    );
    std::fs::write(&program, script).expect("written");
    let executable = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(&program, executable).expect("a program");
    let settings = format!(
        "[agent]\nclaude-path = {:?}\n",
        program.display().to_string()
    );
    let project = repository().settings(&settings);
    trusted(&project);
    write(&project, FILE, &HEAD.replace("let a;", "let A;"));
    write(&project, ".env", "TOKEN=of-the-test\n");
    (project, directory)
}

/// LG-127, GT-45 (L36): the button gives the agent the chosen changes and the last messages, and its answer stands in the
/// field; nothing is committed. A file with secrets is named only, and what is given is not among the arguments.
#[test]
#[cfg(unix)]
fn l36_lg127_an_agent_writes_the_message() {
    let (project, agent) = with_an_agent("printf 'Rename a\\n\\nIt was lower\\n'");
    let mut rt = window(&project);
    show_the_window(&mut rt);
    execute(&mut rt, "git.include-all-in-commit", Vec::new());
    wait_for(&mut rt, "the secret among the changes", |rt| {
        has(rt, &row_of(".env"))
    });
    click(&mut rt, WRITE);
    wait_for(&mut rt, "the message", |rt| {
        element(rt, MESSAGE).text.as_deref() == Some("Rename a\n\nIt was lower")
    });
    let kept = |name: &str| {
        std::fs::read_to_string(agent.path().join(name)).expect("the agent has kept it")
    };
    let input = kept("input");
    for words in ["first\n", "-let a;", "+let A;", ".env"] {
        assert!(input.contains(words), "{words}: {input}");
    }
    assert!(!input.contains("of-the-test"), "{input}");
    let arguments = kept("arguments");
    assert!(
        arguments.starts_with("[-p][") && arguments.contains("[--tools][]"),
        "{arguments}"
    );
    assert!(!arguments.contains("let A"), "{arguments}");
    assert_eq!(head_of(&project), "first", "nothing is committed");
}

/// What a program of [`with_an_agent`] that works for long says first: its number, for [`until_it_is_over`].
pub const LONG: &str = "echo $$ > \"${0%/*}/number\"; sleep 60";

/// Until the program that began with [`LONG`] is over, and a while more: who waited for it would say something by then.
pub fn until_it_is_over(rt: &mut Runtime<State>, agent: &tempfile::TempDir) {
    let number = std::fs::read_to_string(agent.path().join("number")).expect("it runs");
    wait_for(rt, "the program is over", |_| {
        let mut asked = std::process::Command::new("/bin/kill");
        let asked = asked.args(["-0", number.trim()]).output();
        !asked.expect("the answer").status.success()
    });
    for _ in 0..30 {
        settle(rt, 1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// L36: what the program could not do is said, and the message stays; a second press stops it.
#[test]
#[cfg(unix)]
fn l36_lg127_an_agent_that_does_not_write() {
    let (project, _agent) = with_an_agent("echo 'Not logged in' >&2; exit 1");
    let mut rt = window(&project);
    show_the_window(&mut rt);
    execute(&mut rt, "git.include-all-in-commit", Vec::new());
    click(&mut rt, WRITE);
    wait_for(&mut rt, "why", |rt| {
        webcyclone_ui::testing::tree_text(rt).contains("was not written: Not logged in")
    });
    assert_eq!(element(&rt, MESSAGE).text.unwrap_or_default(), "");
    drop(rt);

    let (project, agent) = with_an_agent(&format!("{LONG}; echo Late"));
    let mut rt = window(&project);
    show_the_window(&mut rt);
    execute(&mut rt, "git.include-all-in-commit", Vec::new());
    click(&mut rt, WRITE);
    wait_for(&mut rt, "the agent has the changes", |_| {
        std::fs::read_to_string(agent.path().join("number"))
            .is_ok_and(|number| number.ends_with('\n'))
    });
    assert_eq!(
        words(&rt, WRITE).as_deref(),
        Some("Stop Writing the Message")
    );
    click(&mut rt, WRITE);
    wait_for(&mut rt, "the end", |rt| {
        words(rt, WRITE).as_deref() == Some("Write with AI")
    });
    until_it_is_over(&mut rt, &agent);
    assert_eq!(element(&rt, MESSAGE).text.unwrap_or_default(), "");
    // The person has stopped it: that is no failure, and that it said nothing is no news.
    let shown = webcyclone_ui::testing::tree_text(&rt);
    for words in ["was not written", "said nothing"] {
        assert!(!shown.contains(words), "{words}: {shown}");
    }
}

/// G7, GT-40, GT-41: the keys of Commit… bring the person from the editor into the message, and commit from there; so do
/// Command and Enter. The list of the messages before gives one back, and the focus is in the message again.
#[cfg(target_os = "macos")]
#[test]
fn g7_gt40_the_keys_of_commit_go_to_the_message_first() {
    let (project, mut rt) = started();
    let subjects = |project: &TestProject| git(project.root(), &["log", "--format=%s"]);
    let before = subjects(&project);
    open_file(&mut rt, FILE);
    settle(&mut rt, 3);
    command_key(&mut rt, 'k', false, false);
    wait_for(&mut rt, "the message has the focus", |rt| {
        has(rt, MESSAGE) && element(rt, MESSAGE).focused
    });
    type_text(&mut rt, "By the keys");
    assert_eq!(subjects(&project), before, "nothing is committed yet");
    command_key(&mut rt, 'k', false, false);
    let said = |rt: &Runtime<State>, subject: &str| {
        words(rt, SAID).is_some_and(|said| said.contains(&format!(": {subject}")))
    };
    wait_for(&mut rt, "the commit", |rt| said(rt, "By the keys"));
    write(&project, FILE, "let other;\n");
    wait_for(&mut rt, "the next change", |rt| {
        has(rt, &change_key(&format!("file:{FILE}")))
    });
    let control = Mods {
        ctrl: true,
        ..Mods::NONE
    };
    let focus = webcyclone_ui::testing::focused(&mut rt);
    assert_eq!(focus.as_deref(), Some(MESSAGE), "a commit leaves it there");
    press(&mut rt, Key::Command('m'), control);
    let messages = dialog(&mut rt, Kind::PickList, "Commit Message History");
    assert_eq!(messages[0], "By the keys");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait_for(&mut rt, "the message has the focus again", |rt| {
        element(rt, MESSAGE).focused
    });
    let command = Mods {
        cmd: true,
        logo: true,
        ..Mods::NONE
    };
    press(&mut rt, Key::Enter, command);
    wait_for(&mut rt, "the second commit", |_| {
        let subjects = subjects(&project);
        subjects.matches("By the keys").count() == 2
    });
}

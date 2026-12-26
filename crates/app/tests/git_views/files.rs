//! Git ▸ (G4, UI-71, GT-22, GT-32, docs/decisions/0196) in the menus of the window Project, of a tab and of the text, with
//! the real plugin `git` on a real repository. What its commands do with git is in `tests/builtin/git/files.rs`.

use rune::{Mods, PhysicalInput, Runtime};
#[cfg(not(target_os = "macos"))]
use webcyclone_core::api::commands::Argument;
use webcyclone_core::api::vcs::FileState;
use webcyclone_ui::{
    State,
    editor::{
        menu::view as text_menu,
        tabs::{menu::Shown, overlay as tab_menu},
    },
    menus::Line,
    palettes::Kind,
    testing::{
        TestProject, click, open_file, open_the_submenu_of, settle, shown_in_menu, wait_until,
    },
    tool_windows::{menu_item_key, row_key, submenu_key},
};

use webcyclone_builtin_git::views::commit::{COMMIT_BUTTON, MESSAGE, SAID, change_key};

use crate::git_views::{
    diff::wait_for_differences,
    kit::{
        FILE, HEAD, OTHER_FILE, answer, dialog, git, has, on_the_disk, repository, trusted,
        type_text, wait_for, window, words, write,
    },
    support,
};

const TREE: &str = "project-tree.project";
const NEW: &str = "src/new.ts";

/// [`FILE`] is changed and [`NEW`] is not in git; the directory of both is expanded in the tree.
fn started() -> (TestProject, Runtime<State>) {
    let project = repository().settings("[editor]\nautosave = false\n");
    trusted(&project);
    write(&project, FILE, &HEAD.replace("let a;", "let A;"));
    write(&project, NEW, "n\n");
    let mut rt = window(&project);
    expand(&mut rt, "src", FILE);
    wait_until(&mut rt, "the statuses", |s| {
        let project = s.project.as_ref().expect("a project");
        project.services.vcs.statuses().len() == 2
    });
    settle(&mut rt, 2);
    (project, rt)
}

fn expand(rt: &mut Runtime<State>, directory: &str, child: &str) {
    let key = row_key(TREE, directory);
    wait_for(rt, "the directory", |rt| has(rt, &key));
    click(rt, &key);
    click(rt, &key);
    wait_for(rt, "what is in it", |rt| has(rt, &row_key(TREE, child)));
}

fn secondary_click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).expect("the element");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt, 2);
}

/// The line of the submenu, as a person reads it.
fn git_of(lines: &[Line]) -> Option<String> {
    let mut shown = shown_in_menu(lines).into_iter();
    shown.find(|line| line.starts_with("Git ▸"))
}

fn menu_of_row(rt: &mut Runtime<State>, path: &str) -> Vec<Line> {
    secondary_click(rt, &row_key(TREE, path));
    rt.state.tool_windows.menu(TREE).unwrap_or_default()
}

fn menu_of_tab(rt: &mut Runtime<State>, path: &str) -> Vec<Line> {
    let tab = rt.state.editor.named(path).expect("a tab").id;
    secondary_click(rt, &format!("tab-{tab}"));
    let open = rt.state.editor.parts.tabs.open.as_ref();
    match open.map(|open| &open.shown) {
        Some(Shown::Menu(menu)) => menu.lines().to_vec(),
        _ => panic!("the menu of the tab is open"),
    }
}

fn menu_of_text(rt: &mut Runtime<State>) -> Vec<Line> {
    let front = rt.state.editor.front.expect("a tab in front");
    secondary_click(rt, &format!("editor-text-{front}"));
    let open = rt.state.editor.parts.menu.open.as_ref();
    open.expect("the menu of the text is open").lines().to_vec()
}

fn close(rt: &mut Runtime<State>) {
    crate::git_views::kit::press(rt, rune::Key::Escape, Mods::NONE);
}

/// The files of the commit that the window makes with this message.
fn committed(project: &TestProject, rt: &mut Runtime<State>, message: &str) -> String {
    wait_for(rt, "the window Commit", |rt| has(rt, MESSAGE));
    click(rt, MESSAGE);
    type_text(rt, message);
    click(rt, COMMIT_BUTTON);
    wait_for(rt, "the commit", |rt| {
        words(rt, SAID).is_some_and(|said| said.contains(&format!(": {message}")))
    });
    git(
        project.root(),
        &["show", "--format=", "--name-only", "HEAD"],
    )
}

/// UI-71, GT-22: Git ▸ of a row of the window Project has what can be done with the file, gray where it has no changes for
/// it, and calls a directory and several files so. What is chosen is about the row.
#[test]
fn g4_ui71_git_in_the_menu_of_a_row() {
    let (project, mut rt) = started();
    let of = |rt: &mut Runtime<State>, path: &str| {
        let shown = git_of(&menu_of_row(rt, path)).expect("the submenu");
        close(rt);
        shown
    };
    let patches = "Create Patch…, Copy as Patch to Clipboard";
    let no_patches = "Create Patch… (off), Copy as Patch to Clipboard (off)";
    let rest = "—, Push…, Update Project, Fetch";
    let ignore = "Add to .gitignore, Add to .git/info/exclude";
    assert_eq!(
        of(&mut rt, FILE),
        format!(
            "Git ▸ Commit File…, Add (off), —, Show Diff, Compare with Revision…, Compare with Branch or Tag…, Get from Branch…, Show History, Show Current Revision, Rollback…, {patches}, {rest}"
        )
    );
    assert_eq!(
        of(&mut rt, NEW),
        format!(
            "Git ▸ Commit File…, Add, {ignore}, —, Show Diff (off), Compare with Revision…, Compare with Branch or Tag…, Get from Branch…, Show History, Show Current Revision, Rollback… (off), {patches}, {rest}"
        )
    );
    assert_eq!(
        of(&mut rt, OTHER_FILE),
        format!(
            "Git ▸ Commit File… (off), Add (off), —, Show Diff (off), Compare with Revision…, Compare with Branch or Tag…, Get from Branch…, Show History, Show Current Revision, Rollback… (off), {no_patches}, {rest}"
        )
    );
    assert_eq!(
        of(&mut rt, "src"),
        format!(
            "Git ▸ Commit Directory…, Add, —, Show Diff (off), Compare with Revision…, Compare with Branch or Tag…, Get from Branch…, Show History, Show Current Revision, Rollback…, {patches}, {rest}"
        )
    );
    click(&mut rt, &row_key(TREE, FILE));
    let held = Mods {
        cmd: cfg!(target_os = "macos"),
        logo: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        ..Mods::NONE
    };
    rt.physical_input(PhysicalInput::Modifiers(held));
    click(&mut rt, &row_key(TREE, NEW));
    rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
    settle(&mut rt, 1);
    assert_eq!(
        of(&mut rt, NEW),
        format!(
            "Git ▸ Commit Files…, Add, {ignore}, —, Show Diff (off), Compare with Revision…, Compare with Branch or Tag…, Get from Branch…, Show History, Show Current Revision, Rollback…, {patches}, {rest}"
        )
    );

    click(&mut rt, &row_key(TREE, OTHER_FILE));
    let lines = menu_of_row(&mut rt, NEW);
    open_the_submenu_of(&mut rt, &lines, "git.commit-file", |name| {
        submenu_key(TREE, name)
    });
    click(&mut rt, &menu_item_key(TREE, "git.commit-file"));
    wait_for(&mut rt, "the changes", |rt| {
        has(rt, &change_key(&format!("file:{NEW}")))
    });
    let files = committed(&project, &mut rt, "Only the new one");
    assert_eq!(files, "src/new.ts\n");
}

/// G6, GT-29, GT-31: the keys of Add put the selected row of the window Project into the index; Add to .gitignore of
/// Git ▸ makes the file, and the row has the color of what is ignored. Add is not gray for it: it asks.
#[test]
fn g6_gt29_gt31_add_and_ignore_in_the_window_project() {
    let (project, mut rt) = started();
    write(&project, "src/scratch.ts", "s\n");
    wait_for(&mut rt, "the new file", |rt| {
        has(rt, &row_key(TREE, "src/scratch.ts"))
    });
    let state_of = |rt: &Runtime<State>, path: &str| {
        let project = rt.state.project.as_ref().expect("a project");
        project.services.vcs.statuses().of(path)
    };
    click(&mut rt, &row_key(TREE, NEW));
    #[cfg(target_os = "macos")]
    crate::git_views::kit::command_key(&mut rt, 'a', true, false);
    #[cfg(not(target_os = "macos"))]
    crate::git_views::kit::execute(&mut rt, "git.add-file", vec![Argument::new("element", NEW)]);
    wait_for(&mut rt, "the file is added", |rt| {
        state_of(rt, NEW) == Some(FileState::Added)
    });

    let lines = menu_of_row(&mut rt, "src/scratch.ts");
    open_the_submenu_of(&mut rt, &lines, "git.ignore-file", |name| {
        submenu_key(TREE, name)
    });
    click(&mut rt, &menu_item_key(TREE, "git.ignore-file"));
    wait_for(&mut rt, "the file is ignored", |rt| {
        state_of(rt, "src/scratch.ts") == Some(FileState::Ignored)
    });
    assert_eq!(on_the_disk(&project, ".gitignore"), "/src/scratch.ts\n");
    let lines = menu_of_row(&mut rt, "src/scratch.ts");
    let shown = git_of(&lines).expect("the submenu");
    assert!(
        shown.starts_with("Git ▸ Commit File… (off), Add, —,"),
        "{shown}"
    );
    open_the_submenu_of(&mut rt, &lines, "git.add-file", |name| {
        submenu_key(TREE, name)
    });
    click(&mut rt, &menu_item_key(TREE, "git.add-file"));
    dialog(&mut rt, Kind::Confirm, "Add Ignored Files");
    answer(&mut rt, "Add");
    wait_for(&mut rt, "the file is added by force", |rt| {
        state_of(rt, "src/scratch.ts") == Some(FileState::Added)
    });
}

/// GT-22: a tab has the submenu too, about its own file and not about the one in front, and so has the text. What is
/// typed is a change that a commit of the file has.
#[test]
fn g4_gt22_git_in_the_menus_of_a_tab_and_of_the_text() {
    let (project, mut rt) = started();
    open_file(&mut rt, FILE);
    open_file(&mut rt, OTHER_FILE);
    let of_the_changed = "Git ▸ Commit File…, Add (off), —, Show Diff, Compare with Revision…, Compare with Branch or Tag…, Get from Branch…, Show History, Show Current Revision, Rollback…, Create Patch…, \
                          Copy as Patch to Clipboard, —, Push…, Update Project, Fetch";
    let of_the_same = "Git ▸ Commit File… (off), Add (off), —, Annotate with Git Blame, Show Diff (off), \
                       Compare with Revision…, Compare with Branch or Tag…, Get from Branch…, Show History, Show Current Revision, Show History for Selection, Rollback… (off), Create Patch… (off), Copy as \
                       Patch to Clipboard (off), —, Push…, Update Project, Fetch";
    let lines = menu_of_text(&mut rt);
    assert_eq!(git_of(&lines).as_deref(), Some(of_the_same));
    close(&mut rt);
    let lines = menu_of_tab(&mut rt, FILE);
    assert_eq!(git_of(&lines).as_deref(), Some(of_the_changed));
    open_the_submenu_of(&mut rt, &lines, "git.show-diff", tab_menu::submenu_key);
    click(&mut rt, &tab_menu::item_key("git.show-diff"));
    wait_for_differences(&mut rt, 1);

    open_file(&mut rt, OTHER_FILE);
    type_text(&mut rt, "/* typed */ ");
    let lines = menu_of_text(&mut rt);
    let shown = git_of(&lines).expect("the submenu");
    assert!(
        shown.starts_with(
            "Git ▸ Commit File…, Add (off), —, Annotate with Git Blame, Show Diff, Compare with Revision…, Compare with Branch or Tag…, Get from Branch…, Show History, Show Current Revision, Show History for Selection, Rollback… (off)"
        )
    );
    open_the_submenu_of(&mut rt, &lines, "git.commit-file", text_menu::submenu_key);
    click(&mut rt, &text_menu::item_key("git.commit-file"));
    wait_for(&mut rt, "the change is read", |rt| {
        has(rt, &change_key(&format!("file:{OTHER_FILE}")))
    });
    let files = committed(&project, &mut rt, "What was typed");
    assert_eq!(files, "src/other.ts\n");
    let text = git(project.root(), &["show", "HEAD:src/other.ts"]);
    assert!(text.contains("/* typed */ "), "{text}");
    assert_eq!(text.replacen("/* typed */ ", "", 1), HEAD);
}

/// G4: without a repository no menu has the submenu.
#[test]
fn g4_without_a_repository_there_is_no_submenu() {
    let project = support::project().file("a.ts", "a\n");
    let mut rt = window(&project);
    wait_for(&mut rt, "the file", |rt| has(rt, &row_key(TREE, "a.ts")));
    settle(&mut rt, 30);
    let lines = menu_of_row(&mut rt, "a.ts");
    assert!(!lines.is_empty() && git_of(&lines).is_none());
    close(&mut rt);
    open_file(&mut rt, "a.ts");
    let lines = menu_of_tab(&mut rt, "a.ts");
    assert!(!lines.is_empty() && git_of(&lines).is_none());
    close(&mut rt);
    let lines = menu_of_text(&mut rt);
    assert!(!lines.is_empty() && git_of(&lines).is_none());
}

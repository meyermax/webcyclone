//! GIT-3, UI-28 on Rune: `git.show-diff` on a real repository, with the documents of the core and the editor.

use std::time::Duration;

use rune::{Key, Mods, Runtime};
use webcyclone_core::api::commands::Argument;
use webcyclone_ui::{
    State,
    editor::views::content_key,
    testing::{TestProject, click, open_file, rect, settle, wait_until},
};

use crate::git_views::kit::{
    FILE, HEAD, OTHER_FILE, document, execute, git, is_on_the_disk, lines, on_the_disk, press,
    repository, trusted, wait_for, window, words, write,
};

const SHOW_DIFF: &str = "git.show-diff";
/// The document is not saved, and Enter in the comment that a test types before the code does not make the code a comment.
const WRITTEN_AS_TYPED: &str = "[editor]\nautosave = false\ncomment-continues = false\n";

fn show_the_diff(rt: &mut Runtime<State>, path: &str) {
    execute(rt, SHOW_DIFF, vec![Argument::new("path", path)]);
}

/// What the bar says of the differences: "2 differences".
pub fn differences(rt: &Runtime<State>) -> Option<String> {
    words(rt, "diff-differences")
}

pub fn wait_for_differences(rt: &mut Runtime<State>, count: usize) {
    let expected = match count {
        1 => "1 difference".to_owned(),
        count => format!("{count} differences"),
    };
    wait_for(rt, &expected, |rt| {
        differences(rt).as_deref() == Some(&expected)
    });
}

/// The titles of the tabs of views.
fn titles(rt: &Runtime<State>) -> Vec<String> {
    rt.state
        .editor
        .views
        .iter()
        .map(|tab| tab.title())
        .collect()
}

/// Whether the focus is in the tab of a view.
fn is_focused(rt: &Runtime<State>) -> bool {
    let mut elements = rt.elements().into_iter();
    elements.any(|element| element.focused && element.key.as_deref() == Some("git-diff"))
}

fn type_text(rt: &mut Runtime<State>, text: &str) {
    for sign in text.chars() {
        let key = match sign {
            '\n' => Key::Enter,
            sign => Key::Text(sign.to_string()),
        };
        press(rt, key, Mods::default());
    }
}

/// The file with two groups that differ, not open.
fn with_two_groups() -> (TestProject, String) {
    let project = repository();
    let changed = HEAD.replace("let b;", "let B;").replace("let f;", "let F;");
    write(&project, FILE, &changed);
    (project, changed)
}

/// GIT-3: Show Diff of the editor in front opens a tab of its file: the text of the document with the changes that are
/// not saved against HEAD, the focus in it; the tab follows the typing.
#[test]
fn rs2_git3_show_diff_compares_the_document_with_head() {
    let project = repository().settings(WRITTEN_AS_TYPED);
    let mut rt = window(&project);
    open_file(&mut rt, FILE);
    type_text(&mut rt, "// mine\n");
    execute(&mut rt, SHOW_DIFF, Vec::new());
    wait_for_differences(&mut rt, 1);
    assert_eq!(titles(&rt), ["main.ts: HEAD vs Working Tree"]);
    assert!(is_focused(&rt));
    assert_eq!(lines(&rt, "diff-code-new")[0], "// mine");
    assert_eq!(lines(&rt, "diff-code-old")[0], "let a;");
    let old = words(&rt, "diff-header-old").unwrap_or_default();
    assert!(old.contains("HEAD") && old.contains(FILE), "{old}");

    open_file(&mut rt, FILE);
    type_text(&mut rt, "let z;\n");
    let tab = rt.state.editor.views[0].id;
    rt.update(move |s, _| webcyclone_ui::editor::bring_to_front(&mut s.editor, tab));
    wait_for(&mut rt, "the typing", |rt| {
        lines(rt, "diff-code-new")
            .get(1)
            .is_some_and(|line| line == "let z;")
    });
}

/// GIT-3: the revert of a group of an open document is an edit of the document, one step of undo in its editor; the tab
/// then has no differences.
#[test]
fn rs2_git3_a_revert_in_an_open_document_is_one_step_of_undo() {
    // The document keeps its changes that are not saved: the revert edits the version it was compared with.
    let project = repository().settings(WRITTEN_AS_TYPED);
    let mut rt = window(&project);
    open_file(&mut rt, FILE);
    type_text(&mut rt, "// mine\n");
    execute(&mut rt, SHOW_DIFF, Vec::new());
    wait_for_differences(&mut rt, 1);
    click(&mut rt, "diff-group-0");
    wait_for(&mut rt, "the revert", |rt| {
        words(rt, "diff-message").is_some()
    });
    assert_eq!(document(&rt, FILE).as_deref(), Some(HEAD));
    assert_eq!(on_the_disk(&project, FILE), HEAD);

    open_file(&mut rt, FILE);
    execute(&mut rt, "editor.undo", Vec::new());
    let mine = format!("// mine\n{HEAD}");
    wait_for(&mut rt, "one step of undo takes the revert back", |rt| {
        document(rt, FILE).as_ref() == Some(&mine)
    });
}

/// GIT-3, SEC-2: a file that is not open is reverted on the disk, also in a project that is not trusted: it is an edit
/// of the person, not a run of a program. The tab follows the disk. The keys are the ones of the data: F7, ⌃⌘→ (UI-28).
#[test]
fn rs2_git3_ui28_sec2_a_file_that_is_not_open_is_reverted_on_the_disk() {
    let (project, _) = with_two_groups();
    let mut rt = window(&project);
    show_the_diff(&mut rt, FILE);
    wait_for_differences(&mut rt, 2);
    // The second group: the next difference twice.
    press(&mut rt, Key::Function(7), Mods::default());
    press(&mut rt, Key::Function(7), Mods::default());
    let mods = Mods {
        ctrl: true,
        cmd: true,
        ..Default::default()
    };
    press(&mut rt, Key::Right, mods);
    let expected = HEAD.replace("let b;", "let B;");
    wait_for(&mut rt, "the file on the disk", |_| {
        is_on_the_disk(&project, FILE, &expected)
    });
    wait_for_differences(&mut rt, 1);
    assert_eq!(document(&rt, FILE), None, "not opened");
}

/// GIT-3: the tab follows another program that writes the file, and HEAD: after a commit there is nothing to show.
#[test]
fn rs2_git3_the_tab_follows_the_disk_and_head() {
    let project = repository();
    write(&project, FILE, &HEAD.replace("let a;", "let A;"));
    let mut rt = window(&project);
    show_the_diff(&mut rt, FILE);
    wait_for_differences(&mut rt, 1);
    let changed = HEAD.replace("let a;", "let A;").replace("let g;", "let G;");
    write(&project, FILE, &changed);
    wait_for_differences(&mut rt, 2);
    git(project.root(), &["commit", "-q", "-am", "second"]);
    wait_for(&mut rt, "the new HEAD", |rt| {
        words(rt, "diff-message").is_some()
    });
}

/// GIT-3: "Show Diff" of the panel of a change on the margin (`diff-command` of the provider): the file and the line of
/// the document, the tab at the group there.
#[test]
fn rs2_git3_show_diff_at_a_line_of_the_margin() {
    let (project, _) = with_two_groups();
    let mut rt = window(&project);
    let arguments = vec![Argument::new("path", FILE), Argument::new("line", 5_i64)];
    execute(&mut rt, SHOW_DIFF, arguments);
    wait_for_differences(&mut rt, 2);
    // The second group is the current one: Revert Difference takes it back.
    execute(&mut rt, "git.revert-difference", Vec::new());
    let expected = HEAD.replace("let b;", "let B;");
    wait_for(&mut rt, "the file on the disk", |_| {
        is_on_the_disk(&project, FILE, &expected)
    });
}

/// GIT-3, question 28 of docs/decisions/0050 (docs/decisions/0061): Show Diff in a project that is not in a repository
/// says so with a notification, as the other actions of git do, and opens no tab.
#[test]
fn rs2_git3_show_diff_without_a_repository_is_a_notification_and_no_tab() {
    let project = crate::git_views::support::project().file(FILE, HEAD);
    let mut rt = window(&project);
    open_file(&mut rt, FILE);
    execute(&mut rt, SHOW_DIFF, Vec::new());
    wait_until(&mut rt, "the notification", |s| {
        let project = s.project.as_ref().unwrap();
        let shown = project.services.notifications.shown("en");
        shown.iter().any(|shown| {
            shown.text == "There is no difference to show: the project is not in a Git repository"
        })
    });
    settle(&mut rt, 5);
    assert!(titles(&rt).is_empty(), "no tab");
}

/// AR-4: Show Diff does not hold the main thread while git reads: with a filter of the repository that takes 2 s (a
/// trusted project), the tab is there at once and says that it compares, the editor takes keys, and the difference comes
/// later.
#[test]
fn rs2_ar4_show_diff_does_not_wait_for_git() {
    let project = repository();
    let root = project.root().to_owned();
    let filter = root.join(".git/slow-filter");
    // Without the standard error of the test: a filter that ends after the test is no leak of it.
    std::fs::write(&filter, "#!/bin/sh\nexec 2>/dev/null\nsleep 2\ncat\n").expect("written");
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(&filter, mode).expect("a program");
    let smudge = filter.to_str().expect("UTF-8");
    git(&root, &["config", "filter.slow.smudge", smudge]);
    git(&root, &["config", "filter.slow.clean", "cat"]);
    write(&project, ".gitattributes", "*.ts filter=slow\n");
    write(&project, FILE, &HEAD.replace("let a;", "let A;"));
    trusted(&project);
    let mut rt = window(&project);
    let began = std::time::Instant::now();
    show_the_diff(&mut rt, FILE);
    wait_for(&mut rt, "the tab says that it compares", |rt| {
        words(rt, "diff-message").as_deref() == Some("Comparing\u{2026}")
    });
    assert!(
        began.elapsed() < Duration::from_secs(1),
        "{:?}",
        began.elapsed()
    );
    open_file(&mut rt, OTHER_FILE);
    type_text(&mut rt, "typed ");
    let typed = document(&rt, OTHER_FILE).unwrap_or_default();
    assert!(typed.starts_with("typed "), "{typed}");
    assert!(
        began.elapsed() < Duration::from_secs(2),
        "{:?}",
        began.elapsed()
    );
    let tab = rt.state.editor.views[0].id;
    rt.update(move |s, _| webcyclone_ui::editor::bring_to_front(&mut s.editor, tab));
    wait_for_differences(&mut rt, 1);
    assert!(
        began.elapsed() >= Duration::from_secs(2),
        "{:?}",
        began.elapsed()
    );
}

/// UI-28: Jump to Source (F4) opens the working file in the editor at the first line of the current difference.
#[test]
fn rs2_ui28_jump_to_source_opens_the_working_file_at_the_line_of_the_difference() {
    let (project, _) = with_two_groups();
    let mut rt = window(&project);
    show_the_diff(&mut rt, FILE);
    wait_for_differences(&mut rt, 2);
    execute(&mut rt, "git.next-difference", Vec::new());
    execute(&mut rt, "git.next-difference", Vec::new());
    press(&mut rt, Key::Function(4), Mods::default());
    wait_until(&mut rt, "the editor", |s| {
        s.editor.front().is_some_and(|tab| tab.name == FILE)
    });
    type_text(&mut rt, "here");
    let expected = "let a;\nlet B;\nlet c;\nlet d;\nlet e;\nherelet F;\nlet g;\n";
    wait_for(&mut rt, "the caret at the line", |rt| {
        document(rt, FILE).as_deref() == Some(expected)
    });
}

/// UI-28, RS-2: the rows of the tab are as high as the lines of the editor, also with a line spacing of the person, and
/// the code has the colors of the editor (docs/decisions/0141, 0154).
#[test]
fn rs2_ui28_the_rows_are_as_high_as_the_lines_of_the_editor() {
    let (project, _) = with_two_groups();
    let project = project.settings("[editor]\nline-spacing = 2\n");
    let mut rt = window(&project);
    show_the_diff(&mut rt, FILE);
    wait_for_differences(&mut rt, 2);
    let rows = |rt: &Runtime<State>| {
        let elements = rt.elements().into_iter();
        let mut rows: Vec<f32> = elements
            .filter(|element| element.path.contains("/diff-code-new/"))
            .filter(|element| element.text.is_some())
            .map(|element| element.rect[1])
            .collect();
        rows.sort_by(f32::total_cmp);
        rows
    };
    let line = rt.state.code_font.style().line_px();
    let shown = rows(&rt);
    assert_eq!(shown[1] - shown[0], line);
    assert!(line > 25., "the spacing of the person: {line}");
}

/// The lines of the new side in sight with their places. Rune builds more of them, and how many beyond the edges is a
/// matter of the time a frame has.
fn in_sight(rt: &Runtime<State>) -> Vec<(String, f32)> {
    let [_, top, _, height] = rect(rt, "git-diff-body");
    let elements = rt.elements().into_iter();
    let lines = elements.filter(|element| element.path.contains("/diff-code-new/"));
    let mut lines: Vec<_> = lines
        .filter(|line| line.rect[1] + line.rect[3] > top + 1.)
        .filter(|line| line.rect[1] < top + height - 1.)
        .filter_map(|line| Some((line.text?, line.rect[1])))
        .collect();
    lines.sort_by(|a, b| a.1.total_cmp(&b.1));
    lines
}

/// RS-2: the tab of a difference that comes to the front again is where it was, and a closed one leaves no element.
#[test]
fn rs2_ui3_the_tab_comes_back_where_it_was_and_closes() {
    let project = repository();
    let text: String = (1..=300).map(|n| format!("let line{n};\n")).collect();
    write(&project, FILE, &text);
    git(project.root(), &["commit", "-q", "-am", "long"]);
    write(&project, FILE, &text.replace("line150;", "line150 = 1;"));
    let mut rt = window(&project);
    show_the_diff(&mut rt, FILE);
    wait_for_differences(&mut rt, 1);
    execute(&mut rt, "git.diff-collapse-unchanged", Vec::new());
    execute(&mut rt, "git.next-difference", Vec::new());
    wait_for(&mut rt, "the difference in sight", |rt| {
        let mut lines = in_sight(rt).into_iter();
        lines.any(|(line, _)| line == "let line150 = 1;")
    });
    settle(&mut rt, 5);
    let place = in_sight(&rt);
    let tab = rt.state.editor.views[0].id;
    open_file(&mut rt, OTHER_FILE);
    assert!(lines(&rt, "diff-code-new").is_empty());
    rt.update(move |s, _| webcyclone_ui::editor::bring_to_front(&mut s.editor, tab));
    settle(&mut rt, 5);
    let now = in_sight(&rt);
    let is_same = |(before, now): (&(String, f32), &(String, f32))| {
        before.0 == now.0 && (before.1 - now.1).abs() < 0.5
    };
    assert!(
        place.len() == now.len() && place.iter().zip(&now).all(is_same),
        "{place:?}\n{now:?}"
    );

    let key = content_key(tab);
    assert!(words(&rt, &key).is_some());
    execute(&mut rt, "editor.close-tab", Vec::new());
    assert!(titles(&rt).is_empty());
    assert!(words(&rt, &key).is_none());
}

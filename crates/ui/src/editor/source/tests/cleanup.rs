//! N58, NV-121 (docs/decisions/0184): Code Cleanup of many files, in tabs and on the disk, and its undo.

use rune::Key;
use webcyclone_core::api::{
    commands::Argument,
    documents::DocumentEdits,
    languages::{CodeAction, CodeActionKind},
    text::{Position, Range, TextEdit},
    vcs::FileState,
};

use super::bulk::{BEFORE, Desk, FILES, named};
use crate::{
    editor::{
        language::tests::{press, text},
        source::cleanup::{CARD, CLEANUP, DIRECTORY, LEAVE, PATH, RUN, SILENT, UNDO, choice_key},
        tests::run,
    },
    testing::{click, element, open_file, settle, wait_until},
};

/// The linter puts another name into the first line, then the text is formatted.
const CLEANED: &str = "import c\nimport a\nlet x = 1\n";

/// A desk whose linter corrects something in every file.
fn desk(is_trusted: bool) -> Desk {
    let desk = Desk::new();
    let fix = |path: &str| DocumentEdits {
        path: path.into(),
        version: None,
        edits: vec![TextEdit::new(
            Range::new(Position::new(0, 7), Position::new(0, 8)),
            "c",
        )],
    };
    desk.language.says(|answers| {
        answers.actions.push(CodeAction {
            title: "Fix current file".into(),
            kind: CodeActionKind::Source,
            preferred: true,
            data: "fix".into(),
        });
        let fixes = FILES.iter().map(|path| fix(path)).collect();
        answers.edits_of.insert("fix".into(), fixes);
    });
    let project = desk.rt.state.project.as_ref().expect("a project");
    project.trust.set(is_trusted);
    desk
}

fn said(desk: &Desk) -> Option<String> {
    desk.rt.state.editor.parts.source.cleanup.said()
}

fn until(desk: &mut Desk, expected: &str) {
    wait_until(&mut desk.rt, expected, |s| {
        s.editor.parts.source.cleanup.said().as_deref() == Some(expected)
    });
    settle(&mut desk.rt, 30);
}

/// The window is closed and the notification says this.
fn until_done(desk: &mut Desk, expected: &str) {
    wait_until(&mut desk.rt, expected, |s| {
        let project = s.project.as_ref().unwrap();
        let shown = project.services.notifications.shown("en").into_iter();
        let is_said = shown.map(|shown| shown.text).any(|text| text == expected);
        is_said && s.editor.parts.source.cleanup.said().is_none()
    });
    settle(&mut desk.rt, 30);
}

fn until_on_disk(desk: &mut Desk, path: &str, expected: &str) {
    let file = desk.project.root().join(path);
    wait_until(&mut desk.rt, path, |s| {
        std::fs::read_to_string(&file).unwrap() == expected
            && !s.editor.parts.source.cleanup.is_going_back()
    });
}

/// What can be chosen, in its order.
fn choices(desk: &Desk) -> Vec<String> {
    let keys = (0..9).map(choice_key);
    let there = keys.filter(|key| desk.rt.find(key).is_some());
    let labels = there.map(|key| element(&desk.rt, &key).label.unwrap_or_default());
    labels.collect()
}

fn choose(desk: &mut Desk, title: &str) {
    let choices = choices(desk);
    let at = choices.iter().position(|choice| choice == title);
    let at = at.unwrap_or_else(|| panic!("no {title} among {choices:?}"));
    click(&mut desk.rt, &choice_key(at));
    settle(&mut desk.rt, 1);
}

/// N58: the window says how many files it is about before anything is done; then the linter and the formatter do them, the
/// open one in its tab and the others on the disk, and one undo in the tab takes all of it back.
#[test]
fn n58_nv121_the_files_are_counted_cleaned_and_go_back_together() {
    let mut desk = desk(true);
    run(&desk.rt, CLEANUP, Vec::new());
    until(&mut desk, "1 file will be looked through");
    // There is no version control.
    let expected = ["Whole Project", "File 'src/a.ts'", "Directory 'src'"];
    assert_eq!(choices(&desk), expected);
    choose(&mut desk, "Whole Project");
    until(&mut desk, "4 files will be looked through");
    choose(&mut desk, "Directory 'src'");
    until(&mut desk, "3 files will be looked through");
    assert_eq!(desk.asked(), [""; 0], "nothing is done yet");
    press(&mut desk.rt, Key::Enter);
    until_done(&mut desk, "Code Cleanup changed 3 of 3 files");
    assert_eq!(desk.on_disk("src/b.ts"), CLEANED);
    assert_eq!(desk.on_disk("src/deep/c.ts"), CLEANED);
    assert_eq!(text(&desk.rt), CLEANED);
    assert_eq!(desk.on_disk("lib/d.ts"), BEFORE, "of another directory");
    assert_eq!(desk.known(), ["src/a.ts"]);

    run(&desk.rt, "editor.undo", Vec::new());
    until_on_disk(&mut desk, "src/b.ts", BEFORE);
    until_on_disk(&mut desk, "src/deep/c.ts", BEFORE);
    assert_eq!(text(&desk.rt), BEFORE, "one step");
}

/// N58: Silent Code Cleanup asks only when nothing was chosen before; then it does the same files again.
#[test]
fn n58_a_silent_cleanup_does_what_was_chosen_last() {
    let mut desk = desk(true);
    run(&desk.rt, SILENT, Vec::new());
    until(&mut desk, "1 file will be looked through");
    press(&mut desk.rt, Key::Escape);
    settle(&mut desk.rt, 30);
    assert!(desk.rt.find(CARD).is_none());

    run(&desk.rt, CLEANUP, vec![Argument::new(DIRECTORY, "lib")]);
    until(&mut desk, "1 file will be looked through");
    click(&mut desk.rt, RUN);
    until_done(&mut desk, "Code Cleanup changed 1 of 1 file");
    assert_eq!(desk.on_disk("lib/d.ts"), CLEANED);
    std::fs::write(desk.project.root().join("lib/d.ts"), BEFORE).unwrap();
    run(&desk.rt, SILENT, Vec::new());
    until_on_disk(&mut desk, "lib/d.ts", CLEANED);
    // The file is there a moment before the card that says how far it is goes.
    until_done(&mut desk, "Code Cleanup changed 1 of 1 file");
    assert!(desk.rt.find(CARD).is_none());

    // The file is the one that is in front now.
    run(&desk.rt, CLEANUP, vec![Argument::new(PATH, "src/a.ts")]);
    until(&mut desk, "1 file will be looked through");
    click(&mut desk.rt, RUN);
    wait_until(&mut desk.rt, "the file in front", |s| {
        s.editor.front().unwrap().edit.text == CLEANED
    });
    open_file(&mut desk.rt, "src/b.ts");
    run(&desk.rt, SILENT, Vec::new());
    wait_until(&mut desk.rt, "the other one", |s| {
        s.editor.front().unwrap().edit.text == CLEANED
    });
    assert_eq!(desk.on_disk("src/deep/c.ts"), BEFORE);
}

/// N58: without a tab the change goes back by the command, and a file that is another one by now stays.
#[test]
fn n58_the_command_takes_the_last_cleanup_back() {
    let mut desk = desk(true);
    let clean_up = |desk: &mut Desk| {
        run(&desk.rt, CLEANUP, vec![Argument::new(PATH, "lib/d.ts")]);
        until(desk, "1 file will be looked through");
        click(&mut desk.rt, RUN);
        until_on_disk(desk, "lib/d.ts", CLEANED);
        settle(&mut desk.rt, 5);
    };
    clean_up(&mut desk);
    run(&desk.rt, UNDO, Vec::new());
    until_on_disk(&mut desk, "lib/d.ts", BEFORE);

    clean_up(&mut desk);
    let mine = "let mine;\n";
    std::fs::write(desk.project.root().join("lib/d.ts"), mine).unwrap();
    run(&desk.rt, UNDO, Vec::new());
    settle(&mut desk.rt, 5);
    until_on_disk(&mut desk, "lib/d.ts", mine);
}

/// N58: until every file is ready nothing changes, neither a tab: Stop leaves all of it.
#[test]
fn n58_stop_changes_nothing() {
    let mut desk = desk(true);
    run(&desk.rt, CLEANUP, vec![Argument::new(DIRECTORY, "src")]);
    until(&mut desk, "3 files will be looked through");
    desk.language.hold();
    click(&mut desk.rt, RUN);
    until(&mut desk, "0 of 3 files");
    click(&mut desk.rt, LEAVE);
    settle(&mut desk.rt, 30);
    desk.language.release();
    settle(&mut desk.rt, 10);
    assert_eq!(said(&desk), None);
    assert_eq!(desk.with(BEFORE).len(), 6);
    assert_eq!(text(&desk.rt), BEFORE);
}

/// N58: a file that a tool refuses is named with the reason, the others are done.
#[test]
fn n58_the_files_that_stay_are_named() {
    let mut desk = desk(true);
    desk.language
        .says(|answers| answers.format_fails = Some("no such rule".into()));
    run(&desk.rt, CLEANUP, vec![Argument::new(DIRECTORY, "src")]);
    until(&mut desk, "3 files will be looked through");
    click(&mut desk.rt, RUN);
    until(&mut desk, "Code Cleanup changed 1 of 3 files");
    assert!(named(&desk, "src/b.ts: no such rule"));
    assert_eq!(desk.on_disk("src/b.ts"), BEFORE);
    // What the linter did in the tab is there, and goes back.
    assert_eq!(text(&desk.rt), BEFORE.replace("import b", "import c"));
    press(&mut desk.rt, Key::Enter);
    settle(&mut desk.rt, 30);
    assert_eq!(said(&desk), None);
}

/// N58: a file that may not be written stays, and the ones beside it are done.
#[test]
fn n58_a_read_only_file_stays() {
    let mut desk = desk(true);
    let file = desk.project.root().join("src/b.ts");
    let mut permissions = std::fs::metadata(&file).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&file, permissions).unwrap();
    run(&desk.rt, CLEANUP, vec![Argument::new(DIRECTORY, "src")]);
    until(&mut desk, "3 files will be looked through");
    click(&mut desk.rt, RUN);
    until(&mut desk, "Code Cleanup changed 2 of 3 files");
    assert!(named(&desk, "src/b.ts: the file is read-only"));
    assert_eq!(desk.on_disk("src/b.ts"), BEFORE);
    assert_eq!(desk.on_disk("src/deep/c.ts"), CLEANED);
}

/// N58, SEC-2: the linters are programs of the project: without trust nothing is asked.
#[test]
fn n58_sec2_nothing_runs_in_an_untrusted_project() {
    let mut desk = desk(false);
    for command in [CLEANUP, SILENT] {
        run(&desk.rt, command, Vec::new());
        settle(&mut desk.rt, 10);
        assert_eq!(said(&desk), None, "{command}");
    }
    assert_eq!(desk.asked(), [""; 0]);
}

/// N58, U50: the files that are not committed and the ones of a scope.
#[test]
fn n58_the_changed_files_and_a_scope() {
    let mut desk = desk(true);
    desk.has_changes(&[
        ("src/deep/c.ts", FileState::Modified),
        ("lib", FileState::Untracked),
    ]);
    let scopes = "[[scope]]\nname = \"Sources\"\nfiles = [\"src/\", \"!b.ts\"]\n";
    let folder = desk.project.root().join(".webcyclone");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("scopes.toml"), scopes).unwrap();
    wait_until(&mut desk.rt, "the scope", |s| {
        !s.editor.parts.scopes.all().is_empty()
    });
    run(&desk.rt, CLEANUP, Vec::new());
    until(&mut desk, "1 file will be looked through");
    choose(&mut desk, "Uncommitted Files");
    until(&mut desk, "2 files will be looked through");
    click(&mut desk.rt, RUN);
    until_done(&mut desk, "Code Cleanup changed 2 of 2 files");
    assert_eq!(desk.with(CLEANED), ["src/deep/c.ts", "lib/d.ts"]);

    run(&desk.rt, CLEANUP, Vec::new());
    until(&mut desk, "2 files will be looked through");
    choose(&mut desk, "Sources");
    until(&mut desk, "2 files will be looked through");
    let _ = desk.language.asked();
    click(&mut desk.rt, RUN);
    until_done(&mut desk, "Code Cleanup changed 2 of 2 files");
    assert_eq!(desk.on_disk("src/b.ts"), BEFORE, "the scope leaves it out");
}

//! The tests of the highlighting level and of the read-only attribute in the window (E57, docs/decisions/0177): on
//! `rune::Runtime` without a screen.

use std::fs;

use rune::Runtime;
use webcyclone_core::api::{
    diagnostics::{Diagnostic, Diagnostics as _, Severity},
    text::{Position, Range},
};

use super::{
    level::{self, Level},
    lock::TOGGLE_READ_ONLY,
    protection::{CLEAR_ID, FILE_ID, KEEP_ID},
};
use crate::{
    editor::{
        language::sample::{Answers, PROVIDER, SampleLanguage},
        menu::view::item_key,
        tests::{done, front_text, open, window},
    },
    shell::status_bar::LOCK_KEY,
    testing::{TestProject, click, press_keys, settle, type_text, wait_until},
    window::State,
};

fn problem(line: u32, severity: Severity) -> Diagnostic {
    let at = |character| Position { line, character };
    Diagnostic {
        range: Range {
            start: at(0),
            end: at(3),
        },
        severity,
        message: format!("{severity:?}"),
        code: None,
        source: None,
        tags: Vec::new(),
        related: Vec::new(),
    }
}

fn shown(rt: &Runtime<State>) -> Vec<Severity> {
    let shown = rt.state.editor.language.problems.shown();
    shown.into_iter().map(|(_, severity, _)| severity).collect()
}

fn chooses(rt: &mut Runtime<State>, row: &str) {
    click(rt, &item_key(row));
    settle(rt, 2);
    assert!(rt.state.editor.parts.menu.open.is_none(), "it closes");
}

/// The list opens by its keys; the level is about one file, and the text shows its problems by it at once.
#[test]
fn e57_the_level_of_a_file_says_what_its_text_shows() {
    let project = TestProject::new()
        .settings("[editor]\nautosave = false\n")
        .file("b.ts", "one\ntwo\n")
        .file("a.ts", "one\ntwo\n");
    let mut rt = window(&project);
    let registry = rt.state.project.as_ref().unwrap().registry.clone();
    let language = SampleLanguage::new(Answers::default());
    language.register(&registry).expect("the provider");
    open(&mut rt, "b.ts");
    open(&mut rt, "a.ts");
    for name in ["a.ts", "b.ts"] {
        let found = vec![problem(0, Severity::Error), problem(1, Severity::Warning)];
        let diagnostics = &rt.state.project.as_ref().unwrap().services.diagnostics;
        diagnostics
            .publish(PROVIDER.into(), name.into(), None, found)
            .expect("published");
    }
    wait_until(&mut rt, "the problems", |s| {
        !s.editor.language.problems.is_empty()
    });
    assert_eq!(shown(&rt), [Severity::Error, Severity::Warning]);
    press_keys(&mut rt, "alt-cmd-shift-h");
    wait_until(&mut rt, "the list", |s| s.editor.parts.menu.open.is_some());
    settle(&mut rt, 2);
    chooses(&mut rt, "level-essential");
    assert_eq!(shown(&rt), [Severity::Error]);
    assert!(level::has_colors(&rt.state.editor, "a.ts"));
    done(&mut rt, level::HIGHLIGHTING_LEVEL);
    chooses(&mut rt, "level-syntax");
    assert_eq!(shown(&rt), []);
    assert!(level::has_colors(&rt.state.editor, "a.ts"));
    done(&mut rt, level::HIGHLIGHTING_LEVEL);
    chooses(&mut rt, "level-none");
    assert!(!level::has_colors(&rt.state.editor, "a.ts"));
    // The other file is as it was, and this one keeps its level.
    open(&mut rt, "b.ts");
    assert_eq!(shown(&rt), [Severity::Error, Severity::Warning]);
    open(&mut rt, "a.ts");
    assert_eq!(shown(&rt), []);
    assert_eq!(rt.state.editor.parts.kinds.levels.of("a.ts"), Level::None);
    done(&mut rt, level::HIGHLIGHTING_LEVEL);
    chooses(&mut rt, "level-all");
    assert_eq!(shown(&rt), [Severity::Error, Severity::Warning]);
}

/// Whether the status bar has the lock: `presented` would also see the one that fades out.
fn is_locked(rt: &Runtime<State>) -> bool {
    rt.find(LOCK_KEY).is_some()
}

fn answers(rt: &mut Runtime<State>, button: &str) {
    // The card springs in.
    settle(rt, 30);
    click(rt, button);
    settle(rt, 3);
}

/// A file that the disk does not let be written has a lock in the status bar, and the first letter asks.
#[test]
fn e57_a_file_that_is_read_only_is_locked() {
    let project = TestProject::new()
        .settings("[editor]\nautosave = false\n")
        .file("a.txt", "one\n");
    let file = project.root().join("a.txt");
    let is_read_only = || fs::metadata(&file).unwrap().permissions().readonly();
    let mut rt = window(&project);
    open(&mut rt, "a.txt");
    settle(&mut rt, 2);
    assert!(!is_locked(&rt));
    done(&mut rt, TOGGLE_READ_ONLY);
    wait_until(&mut rt, "the lock", |s| {
        s.editor.parts.kinds.locked.has("a.txt")
    });
    settle(&mut rt, 2);
    assert!(is_locked(&rt) && is_read_only());
    type_text(&mut rt, "x");
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "one\n", "the question first");
    answers(&mut rt, KEEP_ID);
    assert_eq!(front_text(&rt), "one\n");
    assert!(is_read_only());
    type_text(&mut rt, "x");
    answers(&mut rt, CLEAR_ID);
    assert_eq!(front_text(&rt), "xone\n");
    wait_until(&mut rt, "the attribute is gone", |s| {
        !s.editor.parts.kinds.locked.has("a.txt") && !is_read_only()
    });
    settle(&mut rt, 2);
    assert!(!is_locked(&rt));
}

/// It is seen when the file opens; a press on the lock clears it; a library asks about itself first.
#[test]
fn e57_the_lock_is_seen_when_the_file_opens() {
    const LIBRARY: &str = "node_modules/lib/a.js";
    let project = TestProject::new()
        .settings("[editor]\nautosave = false\n")
        .file("a.txt", "one\n")
        .file(LIBRARY, "lib\n");
    let lock = |name: &str| {
        let file = project.root().join(name);
        let mut permissions = fs::metadata(&file).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&file, permissions).unwrap();
        file
    };
    let file = lock("a.txt");
    lock(LIBRARY);
    let mut rt = window(&project);
    open(&mut rt, "a.txt");
    wait_until(&mut rt, "the lock", |s| {
        s.editor.parts.kinds.locked.has("a.txt")
    });
    settle(&mut rt, 2);
    click(&mut rt, LOCK_KEY);
    wait_until(&mut rt, "the attribute is gone", |s| {
        !s.editor.parts.kinds.locked.has("a.txt")
            && !fs::metadata(&file).unwrap().permissions().readonly()
    });
    open(&mut rt, LIBRARY);
    wait_until(&mut rt, "the lock", |s| {
        s.editor.parts.kinds.locked.has(LIBRARY)
    });
    type_text(&mut rt, "x");
    answers(&mut rt, FILE_ID);
    assert_eq!(front_text(&rt), "lib\n", "the other question");
    answers(&mut rt, CLEAR_ID);
    assert_eq!(front_text(&rt), "xlib\n");
}

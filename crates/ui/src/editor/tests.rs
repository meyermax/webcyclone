//! The tests of the editors (RU-5, docs/decisions/0158): on `rune::Runtime` without a window, with the core on a
//! temporary project (`crate::testing`). The names keep the requirement of `main` they carry over (ED-5, PL-7…) and
//! add `ru5_`.

use std::{fs, sync::Mutex};

use rune::{Ime, Key, KeyEvent, Mods, Runtime};
use webcyclone_core::{
    Registry, TrustLevel,
    api::{
        Host,
        commands::Argument,
        documents::{DocumentEdits, Documents as _},
        errors::ApiError,
        listeners::DocumentListener,
        text::{Position, Range, TextEdit},
        themes::ColorRole,
    },
};

use super::{plugin, view};
use crate::{
    testing::{
        TestProject, golden, headless, open_file, press_keys, settle, tree_text, type_text,
        wait_until,
    },
    window::State,
};

/// The documents that are saved by themselves (U48).
mod autosave;
/// The marks of the changes against the base of version control (S2).
mod changes;
/// The commands of the files of the project (RS-13).
mod files;
/// The undo of a change of several files (RS-13).
mod group_undo;
/// How often a frame goes over a whole text (webcyclone-d2x.2).
mod walks;

/// A project with the plugins of the core and its window, open.
pub(super) fn window(project: &TestProject) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    settle(&mut rt, 1);
    rt
}

/// Runs a command as a person does, with arguments.
pub(super) fn run(rt: &Runtime<State>, command: &str, args: Vec<Argument>) {
    let project = rt.state.project.as_ref().expect("a project");
    project
        .runner
        .execute_by_person(command.into(), args)
        .unwrap_or_else(|error| panic!("{command}: {error}"));
}

/// Runs a command as a person does and waits until the window did it.
pub(super) fn done(rt: &mut Runtime<State>, command: &str) {
    let calls = rt.state.project.as_ref().expect("a project").calls.clone();
    let call = calls.run_command_by_person(command, Vec::new());
    let call = call.unwrap_or_else(|error| panic!("{command}: {error}"));
    answer_of(rt, call).unwrap_or_else(|error| panic!("{command}: {error}"));
    crate::testing::settle(rt, 2);
}

/// Waits for the text in front to be `expected`: a key or an item of a menu runs its command on a thread of the core.
pub(super) fn until_text(rt: &mut Runtime<State>, expected: &str) {
    crate::testing::wait_until(rt, expected, |s| {
        let front = s.editor.front();
        front.is_some_and(|tab| tab.edit.text.as_str() == expected)
    });
}

/// Opens a file with `editor.open-file` and waits for its tab in front.
pub(super) fn open(rt: &mut Runtime<State>, path: &str) {
    crate::testing::open_file(rt, path);
}

/// The id of the tab of a document.
pub(super) fn id_of(rt: &Runtime<State>, name: &str) -> u64 {
    rt.state
        .editor
        .named(name)
        .expect("a tab of the document")
        .id
}

pub(super) fn front_text(rt: &Runtime<State>) -> String {
    rt.state.editor.front().expect("a tab").edit.text.clone()
}

pub(super) fn typed(rt: &mut Runtime<State>, text: &str) {
    for character in text.chars() {
        let key = match character {
            '\n' => Key::Enter,
            other => Key::Text(other.to_string()),
        };
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(1. / 60.);
    }
}

pub(super) fn primary(key: char) -> KeyEvent {
    KeyEvent {
        key: Key::Text(key.to_string()),
        mods: Mods {
            cmd: true,
            logo: true,
            ..Mods::default()
        },
    }
}

/// Frames until a call of the core answers: the window answers the layer of documents in its `poll`.
pub(super) fn answer_of<T>(rt: &mut Runtime<State>, call: impl Future<Output = T>) -> T {
    let mut call = std::pin::pin!(call);
    let deadline = std::time::Instant::now() + crate::testing::WAIT;
    loop {
        if let Some(answer) =
            futures_lite::future::block_on(futures_lite::future::poll_once(&mut call))
        {
            return answer;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the call did not answer"
        );
        rt.frame(1. / 60.);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// The documents of the project as plugins see them.
pub(super) fn documents(rt: &Runtime<State>) -> webcyclone_core::documents::DocumentService {
    rt.state.project.as_ref().unwrap().documents.clone()
}

/// RU-5, UI-3: `editor.open-file` opens a tab in the central island with the text of the file and its field focused;
/// opening it again brings the same tab to the front, with the place selected.
#[test]
fn ru5_ui3_open_file_opens_a_tab_once_and_selects_the_place() {
    let project = TestProject::new()
        .file("src/a.ts", "let a = 1;\nlet b = 2;\n")
        .file("src/b.ts", "b\n");
    let mut rt = window(&project);
    open(&mut rt, "src/a.ts");
    assert_eq!(front_text(&rt), "let a = 1;\nlet b = 2;\n");
    assert!(
        rt.find(&view::tab_key(id_of(&rt, "src/a.ts"))).is_some(),
        "the tab"
    );
    assert!(
        rt.state.editor.front().unwrap().edit.focused,
        "the field has the focus"
    );
    open(&mut rt, "src/b.ts");
    assert_eq!(rt.state.editor.tabs.len(), 2);
    run(
        &rt,
        plugin::OPEN_FILE,
        vec![
            Argument::new(plugin::PATH, "src/a.ts"),
            Argument::new(plugin::LINE, 1i64),
            Argument::new(plugin::CHARACTER, 4i64),
            Argument::new(plugin::END_LINE, 1i64),
            Argument::new(plugin::END_CHARACTER, 5i64),
        ],
    );
    wait_until(&mut rt, "a.ts in front again", |s| {
        s.editor.front().is_some_and(|tab| tab.name == "src/a.ts")
    });
    assert_eq!(rt.state.editor.tabs.len(), 2, "the same tab");
    settle(&mut rt, 2);
    let tab = rt.state.editor.front().unwrap();
    assert_eq!(tab.edit.selected(), "b", "the place is selected");
    // The line of the caret is the second line; the caret on the first moves it there.
    let id = tab.id;
    assert_eq!(tab.caret_line, 1);
    let line = rt.state.code_font.style().line_px();
    let band = |rt: &Runtime<State>| {
        let top = |key: &str| {
            let found = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key));
            found.unwrap_or_else(|| panic!("no {key}")).rect[1]
        };
        top(&format!("editor-caret-line-{id}")) - top(&view::scroll_key(id))
    };
    assert!(
        (band(&rt) - (view::PAD_Y + line)).abs() < 0.5,
        "{}",
        band(&rt)
    );
    rt.update(|s: &mut State, _| {
        s.editor.tab_mut(id).unwrap().edit.set_caret(0);
        s.editor.touched();
    });
    settle(&mut rt, 2);
    assert_eq!(rt.state.editor.front().unwrap().caret_line, 0);
    assert!((band(&rt) - view::PAD_Y).abs() < 0.5, "{}", band(&rt));
}

/// UI-1, RS-2: the keymap sees the keys that move the caret with a modifier before the field does: Ctrl+Right and
/// Ctrl+Left are the next and the previous tab. A key without an action stays the field's: Alt+Right goes over a word.
#[test]
fn rs2_ui1_the_keymap_has_the_arrows_with_a_modifier_before_the_field() {
    let project = TestProject::new()
        .file("a.ts", "let one = 1;\n")
        .file("b.ts", "b\n");
    let mut rt = window(&project);
    open(&mut rt, "b.ts");
    open(&mut rt, "a.ts");
    let ctrl = Mods {
        ctrl: true,
        ..Mods::NONE
    };
    let front = |rt: &Runtime<State>| rt.state.editor.front().unwrap().name.clone();
    let caret = |rt: &Runtime<State>| {
        let edit = &rt.state.editor.front().unwrap().edit;
        (edit.anchor, edit.focus)
    };
    press(&mut rt, Key::Left, ctrl);
    assert_eq!(front(&rt), "b.ts");
    press(&mut rt, Key::Right, ctrl);
    assert_eq!(front(&rt), "a.ts");
    assert_eq!(caret(&rt), (0, 0), "the field did not hear of them");
    let alt = Mods {
        alt: true,
        ..Mods::NONE
    };
    press(&mut rt, Key::Right, alt);
    assert_eq!(caret(&rt), (3, 3), "over a word");
}

/// UI-3, NAV-7, RS-2: the place that `editor.open-file` selects comes into sight, in a new tab and in one that is open: its
/// line goes to the middle, and nothing moves when it is in sight already; a tab that comes back to the front shows the
/// lines it showed.
#[test]
fn rs2_ui3_the_place_of_a_jump_comes_into_sight() {
    let text: String = (0..400).map(|line| format!("line {line}\n")).collect();
    let project = TestProject::new()
        .file("long.txt", &text)
        .file("other.txt", "a\n");
    let mut rt = window(&project);
    let go = |rt: &mut Runtime<State>, line: usize| {
        let place = Argument::new(plugin::LINE, line as i64);
        run(
            rt,
            plugin::OPEN_FILE,
            vec![Argument::new(plugin::PATH, "long.txt"), place],
        );
        wait_until(rt, "the caret is there", |s| {
            let front = s.editor.front();
            front.is_some_and(|tab| tab.name == "long.txt" && tab.caret_line == line)
        });
        settle(rt, 5);
    };
    // How far below the top of the viewport the line of the caret is, and the height of the viewport.
    let caret = |rt: &Runtime<State>| {
        let id = id_of(rt, "long.txt");
        let body = crate::testing::rect(rt, &view::scroll_key(id));
        let line = crate::testing::rect(rt, &format!("editor-caret-line-{id}"));
        (line[1] - body[1], body[3])
    };
    go(&mut rt, 300);
    let (at, height) = caret(&rt);
    let line = rt.state.code_font.style().line_px();
    let middle = (height - line) / 2.;
    assert!((at - middle).abs() < 1., "in the middle: {at} of {height}");
    go(&mut rt, 302);
    let (at, _) = caret(&rt);
    let below = middle + 2. * line;
    assert!((at - below).abs() < 1., "nothing moved: {at}, {below}");
    go(&mut rt, 2);
    let (at, _) = caret(&rt);
    let start = view::PAD_Y + 2. * line;
    assert!((at - start).abs() < 1., "at the start of the text: {at}");
    go(&mut rt, 200);
    let before = caret(&rt);
    open(&mut rt, "other.txt");
    open(&mut rt, "long.txt");
    assert_eq!(caret(&rt), before, "the tab shows what it showed");
    // The tab it covers closes: the same.
    open(&mut rt, "other.txt");
    run(&rt, plugin::CLOSE_TAB, Vec::new());
    wait_until(&mut rt, "the tab closed", |s| s.editor.tabs.len() == 1);
    settle(&mut rt, 2);
    assert_eq!(caret(&rt), before, "after the other tab closed");
}

/// RU-5, PL-6, PL-7: typing in the field makes a new version of the document in the layer of documents, with the text
/// a plugin reads, and the tab is marked modified; Save writes the file with its own line breaks and encoding, and the
/// mark goes.
#[test]
fn ru5_ed5_typing_makes_versions_and_save_keeps_the_format_of_the_file() {
    let project = TestProject::new().file("src/a.ts", "\u{feff}one\r\ntwo\r\n");
    let mut rt = window(&project);
    open(&mut rt, "src/a.ts");
    let documents = documents(&rt);
    let before = documents.text("src/a.ts".into()).unwrap();
    assert_eq!(
        before.text, "one\ntwo\n",
        "a document has \\n for every break"
    );
    typed(&mut rt, "zero\n");
    settle(&mut rt, 1);
    let after = documents.text("src/a.ts".into()).unwrap();
    assert_eq!(after.text, "zero\none\ntwo\n");
    assert!(after.version > before.version);
    assert!(rt.state.editor.front().unwrap().is_modified());
    let store = documents.store().get("src/a.ts").unwrap();
    assert!(store.is_modified);
    let title = crate::testing::element_text(&rt, &view::tab_key(id_of(&rt, "src/a.ts"))).unwrap();
    assert!(title.contains("modified"), "the tab says so: {title}");

    run(&rt, plugin::SAVE, Vec::new());
    wait_until(&mut rt, "the file is written", |s| {
        !s.editor.front().unwrap().is_modified()
    });
    let bytes = fs::read(project.root().join("src/a.ts")).unwrap();
    assert_eq!(bytes, "\u{feff}zero\r\none\r\ntwo\r\n".as_bytes());
    assert!(!documents.store().get("src/a.ts").unwrap().is_modified);
}

/// RU-5: undo and redo of Rune's field go through the versions of the document; undo back to the text of the disk
/// takes the mark of changes away.
#[test]
fn ru5_undo_and_redo_of_the_field_are_versions_of_the_document() {
    let project = TestProject::new().file("a.ts", "a\n");
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    typed(&mut rt, "xyz");
    settle(&mut rt, 1);
    assert_eq!(front_text(&rt), "xyza\n");
    rt.key(primary('z'));
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "a\n");
    assert_eq!(documents(&rt).text("a.ts".into()).unwrap().text, "a\n");
    assert!(!rt.state.editor.front().unwrap().is_modified());
    run(&rt, plugin::REDO, Vec::new());
    wait_until(&mut rt, "redo", |s| {
        s.editor.front().unwrap().edit.text == "xyza\n"
    });
    settle(&mut rt, 1);
    assert_eq!(documents(&rt).text("a.ts".into()).unwrap().text, "xyza\n");
}

/// RU-5, PL-7: while an input method composes, the text of the document is the one before it, and edits of plugins are
/// refused as busy; the committed text is a version like typing.
#[test]
fn ru5_pl7_a_composition_is_not_in_the_document_until_it_is_committed() {
    let project = TestProject::new().file("a.ts", "\n");
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    rt.ime(Ime::Preedit("при".into(), Some((6, 6)), Vec::new()));
    settle(&mut rt, 2);
    let documents = documents(&rt);
    let text = documents.text("a.ts".into()).unwrap();
    assert_eq!(text.text, "\n", "not yet");
    let edits = DocumentEdits {
        path: "a.ts".into(),
        version: Some(text.version),
        edits: vec![TextEdit::new(
            Range::new(Position::new(0, 0), Position::new(0, 0)),
            "x",
        )],
    };
    let refused = answer_of(&mut rt, documents.apply(vec![edits])).unwrap_err();
    assert_eq!(refused.code, "documents.busy");
    rt.ime(Ime::Commit("привет".into()));
    settle(&mut rt, 2);
    assert_eq!(documents.text("a.ts".into()).unwrap().text, "привет\n");
}

/// PL-7: edits of a plugin in an open document are made in the field as one step of undo, with a new version; edits of
/// another version are refused as stale.
#[test]
fn ru5_pl7_edits_of_a_plugin_are_one_step_of_undo() {
    let project = TestProject::new().file("a.ts", "let a = 1;\nlet b = 2;\n");
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    let documents = documents(&rt);
    let version = documents.text("a.ts".into()).unwrap().version;
    let replace = |line: u32, text: &str| {
        TextEdit::new(
            Range::new(Position::new(line, 4), Position::new(line, 5)),
            text,
        )
    };
    let edits = DocumentEdits {
        path: "a.ts".into(),
        version: Some(version),
        edits: vec![replace(1, "second"), replace(0, "first")],
    };
    assert_eq!(
        answer_of(&mut rt, documents.apply(vec![edits.clone()])),
        Ok(())
    );
    settle(&mut rt, 1);
    let now = documents.text("a.ts".into()).unwrap();
    assert_eq!(now.text, "let first = 1;\nlet second = 2;\n");
    assert!(now.version > version);
    let stale = answer_of(&mut rt, documents.apply(vec![edits]));
    assert_eq!(stale.unwrap_err().code, "documents.stale");
    rt.key(primary('z'));
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "let a = 1;\nlet b = 2;\n", "one step");

    // The person typed after the core checked the version and before the window took the edits: they are stale too.
    let version = documents.text("a.ts".into()).unwrap().version;
    let edits = DocumentEdits {
        path: "a.ts".into(),
        version: Some(version),
        edits: vec![replace(0, "late")],
    };
    let late = documents.apply(vec![edits]);
    std::thread::sleep(std::time::Duration::from_millis(200));
    rt.update(|s: &mut State, _| {
        let id = s.editor.front.unwrap();
        s.editor.tab_mut(id).unwrap().edit.insert("x");
        s.editor.touched();
    });
    let late = answer_of(&mut rt, late);
    assert_eq!(late.unwrap_err().code, "documents.stale");
    assert!(front_text(&rt).contains('x'), "{}", front_text(&rt));
    assert!(!front_text(&rt).contains("late"));
}

/// ED-5: a file changed on the disk by another program comes into a tab without changes; a tab with changes asks, and
/// Keep Mine keeps them while Take from the Disk takes the text of the file.
#[test]
fn ru5_ed5_a_file_changed_on_the_disk_comes_in_or_is_asked_about() {
    let project = TestProject::new().file("a.ts", "one\ntwo\n");
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    let file = project.root().join("a.ts");
    fs::write(&file, "one\nTWO\n").unwrap();
    wait_until(&mut rt, "the text of the disk", |s| {
        s.editor.front().unwrap().edit.text == "one\nTWO\n"
    });
    assert!(!rt.state.editor.front().unwrap().is_modified());

    typed(&mut rt, "mine ");
    settle(&mut rt, 1);
    fs::write(&file, "theirs\n").unwrap();
    wait_until(&mut rt, "the conflict", |s| {
        s.editor.front().unwrap().conflict.is_some()
    });
    settle(&mut rt, 1);
    assert!(rt.find("editor-bar").is_some(), "the bar asks");
    assert_eq!(front_text(&rt), "mine one\nTWO\n", "mine stay");
    crate::testing::click(&mut rt, "editor-reload");
    settle(&mut rt, 1);
    assert_eq!(front_text(&rt), "theirs\n");
    assert!(rt.find("editor-bar").is_none());
    assert!(!rt.state.editor.front().unwrap().is_modified());
}

/// ED-5 (docs/decisions/0171): the system begins to watch the project a moment after it is opened, and tells nothing of
/// what happened before: a tab whose file changed meanwhile takes the text of the disk when the watching begins.
#[test]
fn sa_ed5_a_file_changed_before_the_watching_began_comes_in() {
    let project = TestProject::new().file("a.ts", "one\n");
    let mut startup = project.startup();
    startup.watch_the_disk = false;
    let mut rt = headless(State::opening(startup, None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    open(&mut rt, "a.ts");
    fs::write(project.root().join("a.ts"), "two\n").unwrap();
    settle(&mut rt, 5);
    assert_eq!(front_text(&rt), "one\n", "nobody watches");
    rt.state.project.as_ref().unwrap().watcher.begins();
    wait_until(&mut rt, "the text of the disk", |s| {
        s.editor.front().unwrap().edit.text == "two\n"
    });
    assert!(!rt.state.editor.front().unwrap().is_modified());
}

/// PL-6, ED-5: a file deleted on the disk leaves its tab with the text, marked as changed, with a bar that says so; Save
/// writes it again. What the editor writes itself is not a change from outside: no question comes after a save.
#[test]
fn ru5_pl6_ed5_a_deleted_file_stays_as_changes_and_an_own_write_is_no_question() {
    let project = TestProject::new().file("a.ts", "a\n");
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    let file = project.root().join("a.ts");
    fs::remove_file(&file).unwrap();
    wait_until(&mut rt, "the tab knows", |s| {
        s.editor.front().unwrap().is_deleted()
    });
    settle(&mut rt, 1);
    assert!(rt.state.editor.front().unwrap().is_modified());
    assert!(
        rt.find("editor-bar").is_some(),
        "the bar says the file is gone"
    );
    assert!(documents(&rt).store().get("a.ts").unwrap().is_modified);
    run(&rt, plugin::SAVE, Vec::new());
    wait_until(&mut rt, "written again", |s| {
        !s.editor.front().unwrap().is_modified()
    });
    assert_eq!(fs::read_to_string(&file).unwrap(), "a\n");
    // The watcher tells of the write after a pause of 50 ms: long after it no question came.
    let quiet = std::time::Instant::now() + std::time::Duration::from_millis(600);
    while std::time::Instant::now() < quiet {
        settle(&mut rt, 1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let tab = rt.state.editor.front().unwrap();
    assert!(tab.conflict.is_none() && !tab.is_modified());
    assert!(rt.find("editor-bar").is_none());
}

/// ED-5: a tab with changes closes after its text is written when the documents save themselves (the default); with
/// the setting off it asks, and Do Not Save closes it with the file as it was.
#[test]
fn ru5_ed5_closing_a_tab_with_changes_saves_it_or_asks() {
    let project = TestProject::new().file("a.ts", "a\n").file("b.ts", "b\n");
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    typed(&mut rt, "1");
    settle(&mut rt, 1);
    let close = view::close_key(id_of(&rt, "a.ts"));
    crate::testing::click(&mut rt, &close);
    wait_until(&mut rt, "the tab closed", |s| s.editor.tabs.is_empty());
    assert_eq!(
        fs::read_to_string(project.root().join("a.ts")).unwrap(),
        "1a\n"
    );
    assert!(documents(&rt).store().get("a.ts").is_none());

    let project = TestProject::new()
        .file("b.ts", "b\n")
        .settings("[editor]\nautosave = false\n");
    let mut rt = window(&project);
    wait_until(&mut rt, "the settings are read", |s| {
        s.project
            .as_ref()
            .is_some_and(|project| project.configuration_read.is_closed())
    });
    open(&mut rt, "b.ts");
    typed(&mut rt, "2");
    settle(&mut rt, 1);
    run(&rt, plugin::CLOSE_TAB, Vec::new());
    wait_until(&mut rt, "the question", |s| s.editor.closing.is_some());
    settle(&mut rt, 1);
    assert!(rt.find("editor-bar").is_some());
    crate::testing::click(&mut rt, "editor-discard");
    settle(&mut rt, 1);
    assert!(rt.state.editor.tabs.is_empty());
    assert_eq!(
        fs::read_to_string(project.root().join("b.ts")).unwrap(),
        "b\n"
    );
}

/// RU-5, UI-3: Select Next Tab and Select Previous Tab of the plugin `ui` go round the tabs.
#[test]
fn ru5_ui3_next_and_previous_tab_go_round() {
    let project = TestProject::new()
        .file("a.ts", "a\n")
        .file("b.ts", "b\n")
        .file("c.ts", "c\n");
    let mut rt = window(&project);
    for name in ["a.ts", "b.ts", "c.ts"] {
        open(&mut rt, name);
    }
    let front = |rt: &Runtime<State>| rt.state.editor.front().unwrap().name.clone();
    for (command, name) in [
        (crate::plugin::NEXT_TAB, "a.ts"),
        (crate::plugin::NEXT_TAB, "b.ts"),
        (crate::plugin::PREVIOUS_TAB, "a.ts"),
        (crate::plugin::PREVIOUS_TAB, "c.ts"),
    ] {
        run(&rt, command, Vec::new());
        wait_until(&mut rt, name, |s| {
            s.editor.front().is_some_and(|tab| tab.name == name)
        });
        assert_eq!(front(&rt), name);
    }
}

/// What the listener of [`register_listener`] heard, as the handlers of the tests of the core describe it.
static HEARD: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// A built-in plugin that listens to every document.
fn register_listener(registry: &Registry, _host: &Host) -> Vec<ApiError> {
    let mut listener = webcyclone_core::testing::plugin(
        "listener",
        vec![
            DocumentListener {
                languages: Vec::new(),
                selections: false,
            }
            .into(),
        ],
    );
    listener.handlers = webcyclone_core::testing::handlers(|call| {
        HEARD.lock().unwrap().push(call);
        async { Ok(()) }
    });
    registry
        .register(listener, TrustLevel::BuiltIn)
        .err()
        .into_iter()
        .collect()
}

/// RU-5, PL-6: plugins hear a document open, each change of its text with the edit, its save and its close.
#[test]
fn ru5_pl6_listeners_hear_the_documents_open_change_save_and_close() {
    let project = TestProject::new()
        .file("a.ts", "a\n")
        .with_plugins(register_listener, |_, _| (Vec::new(), Vec::new()));
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    typed(&mut rt, "b");
    settle(&mut rt, 1);
    run(&rt, plugin::SAVE, Vec::new());
    wait_until(&mut rt, "saved", |s| {
        !s.editor.front().unwrap().is_modified()
    });
    run(
        &rt,
        plugin::CLOSE_TAB,
        vec![Argument::new(plugin::PATH, "a.ts")],
    );
    wait_until(&mut rt, "closed", |s| s.editor.tabs.is_empty());
    let heard = || HEARD.lock().unwrap().clone();
    webcyclone_core::testing::eventually(|| heard().iter().any(|call| call.starts_with("closed")));
    let heard: Vec<String> = heard()
        .into_iter()
        .map(|call| call.split(' ').next().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(
        heard,
        ["opened", "changed", "saved", "closed"],
        "{:?}",
        HEARD.lock().unwrap()
    );
    let changed = HEARD.lock().unwrap()[1].clone();
    assert!(changed.ends_with(" b"), "the edit is told: {changed}");
    assert!(documents(&rt).open_documents().is_empty());
}

/// RU-5: the window with a file open — the tab bar, the tab with its close button, the code with the numbers of its
/// lines — as a screen reader is told it.
#[test]
fn ru5_the_tree_of_an_open_file() {
    let project = TestProject::new().file("src/greet.ts", "export const a = 1;\n");
    let mut rt = window(&project);
    open(&mut rt, "src/greet.ts");
    settle(&mut rt, 2);
    // The tooltip of the tab has the path of the temporary project.
    let file = &rt.state.editor.front().expect("a tab").file;
    let path = crate::shell::title_bar::home_relative(file);
    let element = |rt: &Runtime<State>, key: &str| {
        let text = crate::testing::element_text(rt, key).unwrap();
        text.replace(&path, "<project>/src/greet.ts")
    };
    let tabs = element(&rt, "editor-tabs");
    golden(env!("CARGO_MANIFEST_DIR"), "r3-tabs", &format!("{tabs}\n"));
    typed(&mut rt, "// ");
    settle(&mut rt, 2);
    let editors = element(&rt, "editors");
    golden(
        env!("CARGO_MANIFEST_DIR"),
        "r3-editors-typed",
        &format!("{editors}\n"),
    );
    assert!(tree_text(&rt).contains("\"editors\""));
}

/// Presses a key with modifiers, and lets the window answer.
pub(super) fn press(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt, 2);
}

/// What the status bar says of the document in front: the caret, the line breaks, the encoding.
fn document_status(rt: &Runtime<State>) -> [Option<String>; 3] {
    use crate::shell::status_bar::{CARET_KEY, ENCODING_KEY, LINE_BREAKS_KEY};
    [CARET_KEY, LINE_BREAKS_KEY, ENCODING_KEY].map(|key| {
        rt.find(key)
            .map(|_| crate::testing::element(rt, key).label.unwrap_or_default())
    })
}

fn status(caret: &str, line_breaks: &str, encoding: &str) -> [Option<String>; 3] {
    [caret, line_breaks, encoding].map(|text| Some(text.to_owned()))
}

/// RU-8, UI-7 (`main`: `ui7_the_status_bar_shows_the_caret_the_encoding_and_the_line_breaks`,
/// `ui7_the_status_bar_follows_the_current_tab`): the line and the column of the caret from 1, the column in UTF-16
/// units; what is selected; the encoding and the line breaks of the file; the ones of the tab in front, and nothing
/// without one.
#[test]
fn ru8_ui7_the_status_bar_says_where_the_caret_is_and_how_the_file_is_written() {
    let project = TestProject::new()
        .file("a.ts", "\u{feff}let a;\r\nlet bb;\r\n")
        .file("b.ts", "a😀b\n");
    let mut rt = window(&project);
    assert_eq!(document_status(&rt), [None, None, None], "no document");
    open(&mut rt, "a.ts");
    assert_eq!(
        document_status(&rt),
        status("1:1", "CRLF", "UTF-8 with BOM")
    );
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Right, Mods::NONE);
    press(&mut rt, Key::Right, Mods::NONE);
    assert_eq!(document_status(&rt)[0].as_deref(), Some("2:3"));
    press(&mut rt, Key::Right, Mods::SHIFT);
    assert_eq!(document_status(&rt)[0].as_deref(), Some("2:4 (1 char)"));
    press(&mut rt, Key::Right, Mods::SHIFT);
    press(&mut rt, Key::Right, Mods::SHIFT);
    assert_eq!(document_status(&rt)[0].as_deref(), Some("2:6 (3 chars)"));

    open(&mut rt, "b.ts");
    assert_eq!(document_status(&rt), status("1:1", "LF", "UTF-8"));
    press(&mut rt, Key::Right, Mods::NONE);
    press(&mut rt, Key::Right, Mods::NONE);
    assert_eq!(
        document_status(&rt)[0].as_deref(),
        Some("1:4"),
        "😀 is two units"
    );
    press(&mut rt, Key::Left, Mods::SHIFT);
    assert_eq!(document_status(&rt)[0].as_deref(), Some("1:2 (1 char)"));

    // The other tab again: what it had; without tabs nothing.
    open(&mut rt, "a.ts");
    assert_eq!(
        document_status(&rt),
        status("2:6 (3 chars)", "CRLF", "UTF-8 with BOM")
    );
    run(&rt, plugin::CLOSE_TAB, Vec::new());
    wait_until(&mut rt, "a tab closes", |s| s.editor.tabs.len() == 1);
    settle(&mut rt, 1);
    assert_eq!(document_status(&rt)[1].as_deref(), Some("LF"));
    run(&rt, plugin::CLOSE_TAB, Vec::new());
    wait_until(&mut rt, "no tab", |s| s.editor.tabs.is_empty());
    settle(&mut rt, 1);
    assert_eq!(document_status(&rt), [None, None, None]);
}

/// ED-1: Escape without anything to close leaves the focus in the text, as the editor of `main` does; with several
/// carets it leaves one.
#[test]
fn rs1_ed1_escape_keeps_the_focus_of_the_text() {
    let project = TestProject::new().file("src/a.ts", "one\ntwo\n");
    let mut rt = window(&project);
    open_file(&mut rt, "src/a.ts");
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);
    type_text(&mut rt, "x");
    let text = |rt: &Runtime<State>| rt.state.editor.front().unwrap().edit.text.clone();
    assert_eq!(text(&rt), "xone\ntwo\n");
    let carets = |rt: &Runtime<State>| rt.state.editor.front().unwrap().edit.carets().len();
    rt.update(|s, _| {
        let id = s.editor.front.unwrap();
        let edit = &mut s.editor.tab_mut(id).unwrap().edit;
        edit.set_caret(1);
        assert!(edit.add_caret(6));
        s.editor.touched();
    });
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), 2);
    press_keys(&mut rt, "escape");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), 1);
    type_text(&mut rt, "y");
    assert_eq!(text(&rt).matches('y').count(), 1);
}

/// The window with a file of two levels of indentation in a theme of the program.
fn indented(dark: bool) -> (TestProject, Runtime<State>) {
    let text = "export function a() {\n    if (b) {\n        c();\n    }\n}\n";
    let project = TestProject::new().file("src/a.ts", text).file("b.ts", "");
    let mut rt = window(&project);
    open(&mut rt, "b.ts");
    open(&mut rt, "src/a.ts");
    rt.update(|s, _| s.look = crate::theme::Look::standard(dark));
    settle(&mut rt, 4);
    (project, rt)
}

/// RS-12 (docs/decisions/0173): without a file the card of the editors has the ground of the bar of the tabs and no
/// words; a reader of the screen hears that no file is open.
#[test]
fn rs12_the_editors_without_a_file_show_no_words() {
    let project = TestProject::new();
    let mut rt = window(&project);
    for dark in [false, true] {
        rt.update(|s, _| s.look = crate::theme::Look::standard(dark));
        settle(&mut rt, 2);
        let look = rt.state.look.clone();
        let editors = crate::testing::element(&rt, "editors");
        assert_eq!(editors.fill, look.color(ColorRole::TabBarBackground));
        assert!(editors.label.is_some_and(|label| !label.is_empty()));
        let elements = rt.elements().into_iter();
        let texts = elements.filter(|it| it.path.starts_with(&editors.path) && it.text.is_some());
        assert_eq!(texts.count(), 0);
    }
}

/// RS-12: a tab is as high as its bar, has the icon of its file, its name at the size of the interface and a cross; the
/// one in front has its own ground and lines at its sides; a line is under the bar.
#[test]
fn rs12_the_tabs_look_as_in_main() {
    for dark in [false, true] {
        let (_project, mut rt) = indented(dark);
        let look = rt.state.look.clone();
        let element = |key: &str| crate::testing::element(&rt, key);
        let (front, other) = (id_of(&rt, "src/a.ts"), id_of(&rt, "b.ts"));
        let bar = element("editor-tabs");
        assert_eq!(bar.rect[3], 32.);
        assert_eq!(bar.fill, look.color(ColorRole::TabBarBackground));
        let line = element("editor-tabs-line");
        assert_eq!(line.fill, look.border());
        assert_eq!(line.rect[1] + line.rect[3], bar.rect[1] + bar.rect[3]);
        let tab = element(&view::tab_key(front));
        assert_eq!(tab.rect[3], 32.);
        assert_eq!(tab.fill, look.color(ColorRole::TabActiveBackground));
        assert_eq!(tab.border_color, Some(look.border()));
        assert_eq!(element(&view::tab_key(other)).fill.a, 0.);
        let icon = element(&view::tab_icon_key(front));
        assert_eq!(icon.rect[2], 14.);
        assert_eq!(icon.rect[0] - tab.rect[0], 1. + 12., "after the line");
        let names = rt.elements().into_iter();
        let mut names = names.filter(|it| it.path.starts_with(&tab.path) && it.text.is_some());
        let name = names.next().expect("the name");
        assert_eq!(name.text_style.unwrap().size, 13.);
        let words = crate::testing::words_under_pointer(&mut rt, &view::close_key(front));
        assert!(words.contains(&"Close the tab".into()), "{words:?}");
    }
}

/// The colors the parts of a painted line have, by the first letters of the line.
fn colors_of(rt: &mut Runtime<State>, line: &str) -> Vec<(String, rune::Color)> {
    let painted = rt.frame_snapshot(1. / 60.).snapshot;
    let runs = painted.commands.iter().filter_map(|command| match command {
        rune::PaintCommand::Text(run) if run.display.starts_with(line) => Some(run),
        _ => None,
    });
    runs.map(|run| {
        let part = &run.display[run.bytes.clone()];
        (part.trim().to_owned(), run.color)
    })
    .collect()
}

/// RS-12, NAV-5: the code that nothing uses stays faded: its words are not painted over.
#[test]
fn rs12_the_words_of_unused_code_stay_faded() {
    let text = "const a: string = b;\nconst c: number = d;\n";
    let project = TestProject::new().file("src/a.ts", text);
    let mut rt = window(&project);
    open(&mut rt, "src/a.ts");
    let tab = rt.state.editor.front().unwrap();
    let words = |faded: &[std::ops::Range<usize>]| -> Vec<&str> {
        let painted = super::words::painted(tab, &tab.rows(), &rt.state.look, 20., 600., faded);
        let places = painted.iter().map(|it| it.start as usize..it.end as usize);
        places.map(|at| text[at].trim()).collect()
    };
    assert_eq!(words(&[]), [":", "string", ":", "number"]);
    let unused = 0..20;
    assert_eq!(words(std::slice::from_ref(&unused)), [":", "number"]);
}

/// RS-12, UI-12: a type of the language, a constant and the colon before a type have the colors of `main` in the editor,
/// at the start of a long text and where the person scrolls to.
#[test]
fn rs12_ui12_the_words_in_sight_have_the_colors_of_main() {
    let lines = 2_000;
    let of_a_line = |at: usize| format!("const LINE_{at}: string = other;\n");
    let project =
        TestProject::new().file("src/a.ts", &(0..lines).map(of_a_line).collect::<String>());
    let mut rt = window(&project);
    open(&mut rt, "src/a.ts");
    let id = id_of(&rt, "src/a.ts");
    for (dark, at) in [(false, 0), (true, 0), (true, 1_000), (false, 1_990)] {
        rt.update(|s, _| s.look = crate::theme::Look::standard(dark));
        let line = rt.state.code_font.style().line_px();
        rt.update(move |_, tx| {
            tx.scroll_to_instant(view::scroll_key(id), 0., at as f32 * line);
        });
        settle(&mut rt, 6);
        let theme = super::code::syntax_theme(&rt.state.look, "typescript");
        let found = colors_of(&mut rt, &format!("const LINE_{at}:"));
        let color = |word: &str| {
            let part = found.iter().find(|(part, _)| part == word);
            part.unwrap_or_else(|| panic!("no {word} in {found:?}")).1
        };
        let keyword = theme.color(rune_kit::syntax::Syntax::Keyword);
        assert_eq!(color("string"), keyword, "line {at}, dark: {dark}");
        assert_eq!(color("const"), keyword);
        assert_eq!(color(":"), rt.state.look.text());
        let constant = theme.color(rune_kit::syntax::Syntax::Inserted);
        assert_eq!(color(&format!("LINE_{at}")), constant);
    }
}

/// RS-12: the numbers have room for three digits and the arrows that fold beside them, and the line of the caret goes
/// through them.
#[test]
fn rs12_the_line_of_the_caret_goes_through_the_numbers() {
    for dark in [false, true] {
        let (_project, rt) = indented(dark);
        let id = id_of(&rt, "src/a.ts");
        let element = |key: String| crate::testing::element(&rt, &key);
        let margin = element(format!("editor-margin-{id}"));
        let digit = rune::text::advance("0", rt.state.code_font.style());
        let text = element(view::text_key(id)).rect[0] + view::PAD_X;
        let after_the_digits = text - (margin.rect[0] + view::GUTTER_LEFT + 3. * digit);
        assert!(
            (24. ..25.).contains(&after_the_digits),
            "{after_the_digits}"
        );
        assert_eq!(margin.fill, rt.state.look.editor_card());
        let number = element(format!("editor-caret-number-{id}"));
        let line = element(format!("editor-caret-line-{id}"));
        assert_eq!(number.fill, line.fill);
        assert!((number.fill.a - 0.06).abs() < 1e-3, "dark: {dark}");
        assert_eq!(number.rect[0], margin.rect[0]);
        assert_eq!(number.rect[2], margin.rect[2]);
        assert_eq!(
            [number.rect[1], number.rect[3]],
            [line.rect[1], line.rect[3]]
        );
    }
}

/// RS-12: a guide goes down at each level a line is indented by.
#[test]
fn rs12_the_guides_of_the_indentation_are_drawn() {
    for dark in [false, true] {
        let (_project, rt) = indented(dark);
        let guide = |line, column| {
            let key = super::guides::guide_key(line, column);
            rt.presented(&key)
                .map(|_| crate::testing::element(&rt, &key))
        };
        assert!(guide(0, 0).is_none(), "not indented");
        let (outer, inner) = (guide(2, 0).unwrap(), guide(2, 4).unwrap());
        assert!(guide(2, 8).is_none());
        assert!(guide(1, 0).is_some() && guide(1, 4).is_none());
        assert_eq!(outer.rect[2], 1.);
        assert_eq!(outer.fill, rt.state.look.border().alpha(0.85));
        let above = guide(1, 0).unwrap().rect;
        assert_eq!(above[1] + above[3], outer.rect[1], "without a gap");
        assert!(inner.rect[0] > outer.rect[0] + 20., "four columns");
    }
}

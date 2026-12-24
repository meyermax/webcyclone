//! The tests of the undo of a change of several files (RS-13, PL-7, docs/decisions/0174): ported from
//! `crates/editor/tests/documents/apply.rs` of `gpui-final` and wider. What a Rename or a fix of a server changed goes
//! back in every file with one Cmd+Z, but for the files that changed since.

use std::{
    fs,
    sync::{Arc, Mutex},
    time::Duration,
};

use rune::{Key, KeyEvent, Mods, Runtime};
use webcyclone_core::{
    Runtime as _, TrustLevel,
    api::{
        BoxFuture, Handlers, Plugin,
        documents::{DocumentEdits, Documents as _},
        errors::ApiError,
        listeners::ProjectListener,
        project::ProjectEvent,
        project_handler::ProjectHandler,
        text::{Position, Range, TextEdit},
    },
};

use super::{answer_of, documents, id_of, open, primary, run, typed, window};
use crate::{
    editor::plugin,
    runtime::ThreadPool,
    testing::{TestProject, headless, settle, wait_until},
    window::State,
};

const A: &str = "let user = 1;\nuser++;\n";
const B: &str = "// 👋\nexport { user };\n";
/// Not open in the tests; its line breaks are its own.
const C: &str = "import { user } from './a';\r\nuse(user);\r\n";

/// Without the saves by themselves, so that only the undo writes to the disk.
fn project() -> TestProject {
    TestProject::new()
        .settings("[editor]\nautosave = false\n")
        .file("a.ts", A)
        .file("b.ts", B)
        .file("c.ts", C)
}

/// The project open with `b.ts` in the background and `a.ts` in front.
fn started(project: &TestProject) -> Runtime<State> {
    let mut rt = window(project);
    open(&mut rt, "b.ts");
    open(&mut rt, "a.ts");
    rt
}

/// The edits that change every `from` of the files to `to`, as a server gives them for Rename.
fn renaming(
    rt: &Runtime<State>,
    project: &TestProject,
    paths: &[&str],
    from: &str,
    to: &str,
) -> Vec<DocumentEdits> {
    let edits = |text: &str| {
        let lines = text.lines().enumerate();
        let found = lines.flat_map(|(at, line)| {
            line.match_indices(from).map(move |(start, _)| {
                let start = line[..start].encode_utf16().count() as u32;
                let end = start + from.encode_utf16().count() as u32;
                let line = at as u32;
                Range::new(Position::new(line, start), Position::new(line, end))
            })
        });
        found.map(|range| TextEdit::new(range, to)).collect()
    };
    let of_the_file = |path: &&str| {
        let open = documents(rt).text((*path).to_owned());
        let version = open.as_ref().map(|open| open.version);
        let text = match open {
            Some(open) => open.text,
            None => disk(project, path),
        };
        DocumentEdits {
            path: (*path).to_owned(),
            version,
            edits: edits(&text),
        }
    };
    paths.iter().map(of_the_file).collect()
}

fn apply(rt: &mut Runtime<State>, edits: Vec<DocumentEdits>) -> Result<(), ApiError> {
    let documents = documents(rt);
    let applied = answer_of(rt, documents.apply(edits));
    settle(rt, 2);
    applied
}

fn rename(rt: &mut Runtime<State>, project: &TestProject, paths: &[&str], from: &str, to: &str) {
    let edits = renaming(rt, project, paths, from, to);
    assert_eq!(apply(rt, edits), Ok(()));
}

fn disk(project: &TestProject, path: &str) -> String {
    fs::read_to_string(project.root().join(path)).unwrap()
}

fn text(rt: &Runtime<State>, path: &str) -> String {
    let tab = rt.state.editor.named(path).expect("a tab of the document");
    tab.edit.text.clone()
}

/// The cards of commands that did not do all they were asked.
fn cards(rt: &Runtime<State>) -> Vec<String> {
    let cards = rt.state.shell.cards.commands.iter();
    cards.map(|card| card.text.clone()).collect()
}

fn undo(rt: &mut Runtime<State>) {
    rt.key(primary('z'));
}

fn redo(rt: &mut Runtime<State>) {
    rt.key(KeyEvent {
        key: Key::Text("z".into()),
        mods: Mods {
            shift: true,
            ..primary('z').mods
        },
    });
}

fn on_the_disk(rt: &mut Runtime<State>, project: &TestProject, path: &str, text: &str) {
    wait_until(rt, &format!("{path} has its text on the disk"), |_| {
        disk(project, path) == text
    });
    // A card of the undo, if there is one, comes after the files.
    wait_until(rt, "the undo is over", |s| s.editor.groups.are_written());
    settle(rt, 2);
}

/// RS-13, PL-7: one Cmd+Z takes a change of three files — the one in front, one in the background, one that is not
/// open — back in all of them, and says nothing.
#[test]
fn rs13_pl7_one_undo_takes_a_change_of_several_files_back_in_all_of_them() {
    let project = project();
    let mut rt = started(&project);
    rename(
        &mut rt,
        &project,
        &["a.ts", "b.ts", "c.ts"],
        "user",
        "client",
    );
    assert_eq!(text(&rt, "a.ts"), A.replace("user", "client"));
    assert_eq!(text(&rt, "b.ts"), B.replace("user", "client"));
    assert_eq!(disk(&project, "c.ts"), C.replace("user", "client"));
    let version = documents(&rt).text("b.ts".into()).unwrap().version;

    undo(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(text(&rt, "a.ts"), A, "the document in front");
    assert_eq!(text(&rt, "b.ts"), B, "the one in the background");
    let told = documents(&rt).text("b.ts".into()).unwrap();
    assert_eq!(told.text, B, "the plugins have it too");
    assert!(told.version > version);
    on_the_disk(&mut rt, &project, "c.ts", C);
    assert_eq!(cards(&rt), [""; 0]);
}

/// A plugin that hears which files of the project changed, and whether an agent changed them.
#[derive(Clone, Default)]
struct FilesHeard(Arc<Mutex<Vec<(String, bool)>>>);

impl FilesHeard {
    fn register(rt: &Runtime<State>) -> Self {
        let heard = Self::default();
        let listener = ProjectListener { file_changes: true };
        let plugin = Plugin {
            handlers: Handlers {
                project_handler: Some(Arc::new(heard.clone())),
                ..Handlers::default()
            },
            ..webcyclone_core::testing::plugin("files-heard", vec![listener.into()])
        };
        let project = rt.state.project.as_ref().expect("a project");
        project
            .registry
            .register(plugin, TrustLevel::BuiltIn)
            .expect("the listener");
        heard
    }
}

impl ProjectHandler for FilesHeard {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        if let ProjectEvent::FilesChanged(changes) = event {
            let by_agent = webcyclone_core::is_for_agent();
            let mut heard = self.0.lock().unwrap();
            heard.extend(changes.into_iter().map(|change| (change.path, by_agent)));
        }
        Box::pin(async { Ok(()) })
    }
}

/// RS-13: the command Undo, which the menus and agents run, does as the key; what an agent took back is told as its.
#[test]
fn rs13_the_command_undo_takes_the_change_back_too() {
    let project = project();
    let mut rt = started(&project);
    let heard = FilesHeard::register(&rt);
    for by_agent in [false, true] {
        rename(
            &mut rt,
            &project,
            &["a.ts", "b.ts", "c.ts"],
            "user",
            "client",
        );
        match by_agent {
            true => webcyclone_core::for_agent(|| run(&rt, plugin::UNDO, Vec::new())),
            false => run(&rt, plugin::UNDO, Vec::new()),
        }
        wait_until(&mut rt, "the undo in front", |s| {
            s.editor.front().is_some_and(|tab| tab.edit.text == A)
        });
        assert_eq!(text(&rt, "b.ts"), B);
        on_the_disk(&mut rt, &project, "c.ts", C);
    }
    // The watcher of the disk tells the files too, but as nobody's: this is the event of the undo.
    let of_the_agent = ("c.ts".to_owned(), true);
    webcyclone_core::testing::eventually(|| heard.0.lock().unwrap().contains(&of_the_agent));
}

/// RS-13, PL-7: what the person typed since, what another program wrote and a tab that was closed keep the change; one
/// card names them, the rest goes back.
#[test]
fn rs13_pl7_undo_leaves_the_files_that_changed_since_and_says_which() {
    let project = project()
        .file("d.ts", "user.d();\n")
        .file("e.ts", "user.e();\n")
        .file("f.ts", "user.f();\n");
    let mut rt = window(&project);
    for path in ["b.ts", "d.ts", "e.ts", "a.ts"] {
        open(&mut rt, path);
    }
    let all = ["a.ts", "b.ts", "c.ts", "d.ts", "e.ts", "f.ts"];
    rename(&mut rt, &project, &all, "user", "client");
    // The person types into b.ts, closes d.ts; a formatter writes c.ts.
    open(&mut rt, "b.ts");
    typed(&mut rt, "x");
    settle(&mut rt, 1);
    let mine = text(&rt, "b.ts");
    assert!(mine.contains('x') && mine.contains("client"), "{mine}");
    let id = id_of(&rt, "d.ts");
    rt.update(|s: &mut State, _| crate::editor::close(&mut s.editor, id));
    fs::write(project.root().join("c.ts"), "formatted\n").unwrap();

    open(&mut rt, "a.ts");
    undo(&mut rt);
    wait_until(&mut rt, "a card", |s| !s.shell.cards.commands.is_empty());
    assert_eq!(text(&rt, "a.ts"), A);
    assert_eq!(text(&rt, "b.ts"), mine, "the person's text");
    assert_eq!(disk(&project, "c.ts"), "formatted\n", "the program's");
    assert_eq!(text(&rt, "e.ts"), "user.e();\n", "nobody changed it");
    assert_eq!(disk(&project, "f.ts"), "user.f();\n", "nor this one");
    let cards = cards(&rt);
    assert_eq!(cards.len(), 1, "{cards:?}");
    assert!(cards[0].contains("b.ts, d.ts, c.ts"), "{cards:?}");
    assert!(!cards[0].contains("e.ts"), "{cards:?}");
    assert!(!cards[0].contains("f.ts"), "{cards:?}");
}

/// RS-13: a file that was not open, was opened after the change and has changes of the person keeps them, and its file on
/// the disk stays what they were made of; one that was only looked at goes back.
#[test]
fn rs13_a_file_opened_since_keeps_the_changes_of_the_person() {
    let project = project().file("d.ts", "user.d();\n");
    let mut rt = started(&project);
    rename(
        &mut rt,
        &project,
        &["a.ts", "c.ts", "d.ts"],
        "user",
        "client",
    );
    open(&mut rt, "d.ts");
    open(&mut rt, "c.ts");
    typed(&mut rt, "x");
    settle(&mut rt, 1);
    let mine = text(&rt, "c.ts");
    let renamed = disk(&project, "c.ts");
    open(&mut rt, "a.ts");
    undo(&mut rt);
    wait_until(&mut rt, "a card", |s| !s.shell.cards.commands.is_empty());
    assert_eq!(disk(&project, "c.ts"), renamed);
    assert_eq!(text(&rt, "c.ts"), mine);
    let cards = cards(&rt);
    assert!(cards[0].contains("keep it: c.ts. "), "{cards:?}");
    assert_eq!(disk(&project, "d.ts"), "user.d();\n");
    wait_until(&mut rt, "the tab that was only looked at", |s| {
        let tab = s.editor.named("d.ts").unwrap();
        tab.edit.text == "user.d();\n" && !tab.is_modified()
    });
}

/// RS-13, PL-7: a change that failed half way is no change: the file written first has its text again, and Undo takes back
/// what the person did before it.
#[test]
fn rs13_pl7_a_change_that_failed_half_way_is_not_undone() {
    use std::os::unix::fs::PermissionsExt as _;

    let project = project().file("closed/d.ts", "user.d();\n");
    let mut rt = started(&project);
    typed(&mut rt, "x");
    settle(&mut rt, 1);
    let mine = text(&rt, "a.ts");
    let closed = project.root().join("closed");
    let permissions = |mode| fs::set_permissions(&closed, fs::Permissions::from_mode(mode));
    permissions(0o555).unwrap();
    let edits = renaming(
        &rt,
        &project,
        &["a.ts", "c.ts", "closed/d.ts"],
        "user",
        "client",
    );
    let failed = apply(&mut rt, edits);
    permissions(0o755).unwrap();
    assert!(failed.is_err(), "the directory takes no files");
    assert_eq!(disk(&project, "c.ts"), C, "taken back at once");
    assert_eq!(text(&rt, "a.ts"), mine);

    // The editors refuse after the disk was written: the text is another one by then.
    let edits = renaming(&rt, &project, &["a.ts", "c.ts"], "user", "client");
    let documents = documents(&rt);
    let late = documents.apply(edits);
    webcyclone_core::testing::eventually(|| disk(&project, "c.ts") != C);
    rt.update(|s: &mut State, _| {
        let id = s.editor.front.unwrap();
        s.editor.tab_mut(id).unwrap().edit.insert("y");
        s.editor.touched();
    });
    let late = answer_of(&mut rt, late);
    assert_eq!(late.unwrap_err().code, "documents.stale");
    assert_eq!(disk(&project, "c.ts"), C, "taken back again");

    // Another program makes c.ts what the change would have made it: no undo writes it.
    let renamed = C.replace("user", "client");
    fs::write(project.root().join("c.ts"), &renamed).unwrap();
    while text(&rt, "a.ts") != A {
        undo(&mut rt);
        settle(&mut rt, 2);
    }
    std::thread::sleep(std::time::Duration::from_millis(100));
    settle(&mut rt, 2);
    assert_eq!(disk(&project, "c.ts"), renamed);
    assert_eq!(cards(&rt), [""; 0]);
}

/// RS-13: two Renames and two undos, also when the second Cmd+Z comes before the files of the first are written: each
/// takes its own change back, the last one first.
#[test]
fn rs13_two_changes_go_back_one_after_another() {
    let project = project();
    let all = ["a.ts", "b.ts", "c.ts"];
    let mut rt = started(&project);
    let twice = |rt: &mut Runtime<State>| {
        rename(rt, &project, &all, "user", "client");
        rename(rt, &project, &all, "client", "customer");
        assert_eq!(disk(&project, "c.ts"), C.replace("user", "customer"));
    };
    twice(&mut rt);
    undo(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(text(&rt, "a.ts"), A.replace("user", "client"));
    assert_eq!(text(&rt, "b.ts"), B.replace("user", "client"));
    on_the_disk(&mut rt, &project, "c.ts", &C.replace("user", "client"));
    undo(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(text(&rt, "a.ts"), A);
    assert_eq!(text(&rt, "b.ts"), B);
    on_the_disk(&mut rt, &project, "c.ts", C);

    // Both in one frame.
    twice(&mut rt);
    undo(&mut rt);
    undo(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(text(&rt, "a.ts"), A);
    assert_eq!(text(&rt, "b.ts"), B);
    on_the_disk(&mut rt, &project, "c.ts", C);
    assert_eq!(cards(&rt), [""; 0]);
}

/// The threads of the program; the tasks it is given while it holds them start later, the last one first.
struct LastFirst {
    pool: ThreadPool,
    held: Mutex<Option<Vec<BoxFuture<'static, ()>>>>,
}

impl LastFirst {
    fn hold(&self) {
        *self.held.lock().unwrap() = Some(Vec::new());
    }

    fn release(&self) {
        let held = self.held.lock().unwrap().take();
        for task in held.unwrap_or_default().into_iter().rev() {
            self.pool.spawn(task);
            // Each has the time to come to its end before the one that was given earlier starts.
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl webcyclone_core::Runtime for LastFirst {
    fn spawn(&self, task: BoxFuture<'static, ()>) {
        match &mut *self.held.lock().unwrap() {
            Some(held) => held.push(task),
            None => self.pool.spawn(task),
        }
    }

    fn timer(&self, duration: Duration) -> BoxFuture<'static, ()> {
        self.pool.timer(duration)
    }
}

/// RS-13: the files of an undo are compared after the ones of the undo before are written, whichever thread comes first.
#[test]
fn rs13_an_undo_waits_for_the_files_of_the_one_before() {
    let project = project();
    let threads = Arc::new(LastFirst {
        pool: ThreadPool::shared(),
        held: Mutex::default(),
    });
    let mut startup = project.startup();
    startup.runtime = Some(threads.clone());
    let mut rt = headless(State::opening(startup, None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    open(&mut rt, "b.ts");
    open(&mut rt, "a.ts");
    let all = ["a.ts", "b.ts", "c.ts"];
    rename(&mut rt, &project, &all, "user", "client");
    rename(&mut rt, &project, &all, "client", "customer");
    threads.hold();
    undo(&mut rt);
    undo(&mut rt);
    settle(&mut rt, 1);
    assert_eq!(text(&rt, "b.ts"), B);
    threads.release();
    on_the_disk(&mut rt, &project, "c.ts", C);
    assert_eq!(cards(&rt), [""; 0]);
}

/// RS-13: Redo after the undo makes the change again in the one document it is pressed in, as `gpui-final` did; the next
/// undo takes back that one only, and touches no other file.
#[test]
fn rs13_redo_is_of_one_document_as_in_gpui_final() {
    let project = project();
    let mut rt = started(&project);
    rename(
        &mut rt,
        &project,
        &["a.ts", "b.ts", "c.ts"],
        "user",
        "client",
    );
    undo(&mut rt);
    on_the_disk(&mut rt, &project, "c.ts", C);
    redo(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(text(&rt, "a.ts"), A.replace("user", "client"));
    assert_eq!(text(&rt, "b.ts"), B);
    assert_eq!(disk(&project, "c.ts"), C);
    undo(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(text(&rt, "a.ts"), A);
    assert_eq!(text(&rt, "b.ts"), B);
    assert_eq!(cards(&rt), [""; 0]);
}

/// RS-13: only the undo of the change itself takes the others back: not one of what was typed after it, not one that
/// comes to the text before the change by another way.
#[test]
fn rs13_only_the_undo_of_the_change_takes_the_others_back() {
    let project = project();
    let mut rt = started(&project);
    let all = ["a.ts", "b.ts", "c.ts"];
    rename(&mut rt, &project, &all, "user", "client");
    let renamed = text(&rt, "a.ts");
    typed(&mut rt, "x");
    settle(&mut rt, 1);
    undo(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(text(&rt, "a.ts"), renamed);
    assert_eq!(text(&rt, "b.ts"), B.replace("user", "client"), "typing");

    // The text the change left, come to by typing and deleting: the undo is of the deleting.
    typed(&mut rt, "x");
    settle(&mut rt, 1);
    super::press(&mut rt, Key::Backspace, Mods::NONE);
    settle(&mut rt, 1);
    assert_eq!(text(&rt, "a.ts"), renamed);
    undo(&mut rt);
    settle(&mut rt, 2);
    assert_ne!(text(&rt, "a.ts"), renamed);
    assert_eq!(text(&rt, "b.ts"), B.replace("user", "client"), "deleting");
    undo(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(text(&rt, "a.ts"), renamed);

    // The person makes the text before the change by hand, types and takes the typing back.
    let id = id_of(&rt, "a.ts");
    rt.update(|s: &mut State, _| {
        let tab = s.editor.tab_mut(id).unwrap();
        crate::editor::tab::replace_by_lines(&mut tab.edit, A);
        s.editor.touched();
    });
    settle(&mut rt, 1);
    typed(&mut rt, "x");
    settle(&mut rt, 1);
    undo(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(text(&rt, "a.ts"), A);
    assert_eq!(text(&rt, "b.ts"), B.replace("user", "client"), "by hand");

    // Back over what was made by hand, and then the change itself.
    undo(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(text(&rt, "a.ts"), renamed);
    undo(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(text(&rt, "a.ts"), A);
    assert_eq!(text(&rt, "b.ts"), B);
    on_the_disk(&mut rt, &project, "c.ts", C);
}

/// RS-13: a key that makes the text before the change is no undo: the other files keep the new name.
#[test]
fn rs13_typing_the_old_name_is_no_undo() {
    let project = project().file("d.ts", "use(user);\n");
    let mut rt = started(&project);
    open(&mut rt, "d.ts");
    rename(
        &mut rt,
        &project,
        &["b.ts", "c.ts", "d.ts"],
        "user",
        "users",
    );
    let id = id_of(&rt, "d.ts");
    rt.update(|s: &mut State, _| {
        let tab = s.editor.tab_mut(id).unwrap();
        tab.edit.set_caret("use(users".len());
        s.editor.touched();
    });
    super::press(&mut rt, Key::Backspace, Mods::NONE);
    settle(&mut rt, 2);
    assert_eq!(text(&rt, "d.ts"), "use(user);\n");
    assert_eq!(text(&rt, "b.ts"), B.replace("user", "users"));
    assert_eq!(disk(&project, "c.ts"), C.replace("user", "users"));
}

/// RS-13: a file that the disk does not let write keeps the change, and the card says why.
#[test]
fn rs13_the_card_says_which_files_could_not_be_written() {
    use std::os::unix::fs::PermissionsExt as _;

    let project = project().file("closed/d.ts", "user.d();\n");
    let mut rt = started(&project);
    let all = ["a.ts", "c.ts", "closed/d.ts"];
    rename(&mut rt, &project, &all, "user", "client");
    let closed = project.root().join("closed");
    let permissions = |mode| fs::set_permissions(&closed, fs::Permissions::from_mode(mode));
    permissions(0o555).unwrap();
    undo(&mut rt);
    wait_until(&mut rt, "a card", |s| !s.shell.cards.commands.is_empty());
    permissions(0o755).unwrap();
    assert_eq!(disk(&project, "c.ts"), C, "the others go back");
    assert_eq!(disk(&project, "closed/d.ts"), "client.d();\n");
    let cards = cards(&rt);
    let said = "these files could not be written: closed/d.ts (";
    assert!(cards[0].contains(said), "{cards:?}");
    assert!(!cards[0].contains("keep it"), "{cards:?}");
}

/// RS-13, PL-7: a document that the edits left as it was is no part of the change: an undo in it is its own.
#[test]
fn rs13_pl7_a_document_without_a_change_does_not_take_the_others_back() {
    let project = project();
    let mut rt = started(&project);
    let mut edits = renaming(&rt, &project, &["b.ts", "c.ts"], "user", "client");
    edits.extend(renaming(&rt, &project, &["a.ts"], "user", "user"));
    assert_eq!(apply(&mut rt, edits), Ok(()));
    typed(&mut rt, "x");
    settle(&mut rt, 1);
    undo(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(text(&rt, "a.ts"), A);
    assert_eq!(text(&rt, "b.ts"), B.replace("user", "client"));
    assert_eq!(disk(&project, "c.ts"), C.replace("user", "client"));

    // The undo of the change is not about it either: what the person types in it since is no file that keeps the change.
    typed(&mut rt, "y");
    settle(&mut rt, 1);
    open(&mut rt, "b.ts");
    undo(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(text(&rt, "b.ts"), B);
    on_the_disk(&mut rt, &project, "c.ts", C);
    assert_eq!(cards(&rt), [""; 0]);
}

/// RS-13, PL-7: two imports that a fix adds at one place come in its order, before the name it changes there: the tab has
/// the text that the plugins are told.
#[test]
fn rs13_pl7_edits_at_one_place_keep_their_order() {
    let project = project();
    let mut rt = started(&project);
    let top = Range::at(Position::new(0, 0));
    let version = documents(&rt).text("a.ts".into()).map(|open| open.version);
    let word = Range::new(Position::new(0, 0), Position::new(0, 3));
    let edits = DocumentEdits {
        path: "a.ts".into(),
        version,
        edits: vec![
            TextEdit::new(top, "import a;\n"),
            TextEdit::new(word, "const"),
            TextEdit::new(top, "import b;\n"),
        ],
    };
    assert_eq!(apply(&mut rt, vec![edits]), Ok(()));
    let expected = format!("import a;\nimport b;\n{}", A.replace("let", "const"));
    assert_eq!(text(&rt, "a.ts"), expected);
    undo(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(text(&rt, "a.ts"), A);
}

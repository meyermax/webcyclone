//! A file of the disk that opens by itself (U23, docs/decisions/0193).

use rune::FileDialogKind;

use super::*;
use crate::{
    editor::kinds::protection::is_protected,
    testing::{focused, register_sample, type_text},
};

/// The system sends the files, as Open With of the Finder does.
fn sent(desk: &mut Desk, paths: &[&Path]) {
    let paths: Vec<PathBuf> = paths.iter().map(|path| path.to_path_buf()).collect();
    desk.front()
        .rt
        .update(move |s, _| opened_by_the_system(s, &paths));
}

/// The window in front does a command, by the registry as a key does.
fn does(desk: &mut Desk, command: &str) {
    let project = desk.front().rt.state.project.clone().expect("a project");
    let done = project.host.commands.execute(command.into(), Vec::new());
    assert!(done.is_ok(), "{command}: {done:?}");
}

/// The document in front of the window in front.
fn in_front(desk: &mut Desk) -> Option<String> {
    tabs(&desk.front().rt).1
}

fn wait_for(desk: &mut Desk, name: &str) {
    desk.wait(name, |desk| in_front(desk).as_deref() == Some(name));
}

/// Whether the plugins know of a document of the window in front: they are told and asked about it, and it is among the
/// open ones of their service.
fn is_known(desk: &mut Desk, name: &str) -> bool {
    use webcyclone_core::api::documents::Documents as _;
    let project = desk.front().rt.state.project.clone().expect("a project");
    let open = project.documents.open_documents().into_iter();
    let is_open = open.map(|document| document.path).any(|path| path == name);
    assert_eq!(is_open, !project.calls.is_alone(name), "{name}");
    is_open
}

fn path_of(directory: &Directory, file: &str) -> String {
    let path = directory.root().join(file).canonicalize();
    let path = path.expect("the file is there");
    path.to_str().expect("the path is a text").to_owned()
}

/// U23: a file from elsewhere opens in the window in front. The plugins hear nothing of it, and what they do is not there
/// for it, without a word; the person asked for it, so its first edit does not ask whether it is meant.
#[test]
fn u23_a_file_from_elsewhere_opens_in_the_window_in_front_without_the_plugins() {
    let person = Person::new();
    let [a, b, _] = three();
    let elsewhere = Directory::new("elsewhere").file("x.ts", "let x = 1;\n");
    let name = path_of(&elsewhere, "x.ts");
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open(b.root());
    sent(&mut desk, &[Path::new(&name)]);
    wait_for(&mut desk, &name);
    assert_eq!(desk.front_title(), "b");
    assert!(!is_known(&mut desk, &name));
    assert!(!is_protected(&desk.front().rt.state.editor, &name));
    type_text(&mut desk.front().rt, "// ");
    desk.settle(30);
    let text = |desk: &mut Desk| {
        desk.front()
            .rt
            .state
            .editor
            .front()
            .unwrap()
            .edit
            .text
            .clone()
    };
    assert_eq!(text(&mut desk), "// let x = 1;\n");
    assert_eq!(messages(&desk.front().rt), Vec::<String>::new());
    // Closed and opened again it is the same.
    does(&mut desk, "editor.save");
    desk.wait("the file is written", |_| {
        elsewhere.read("x.ts").starts_with("//")
    });
    does(&mut desk, "editor.close-tab");
    desk.wait("the tab goes", |desk| in_front(desk).is_none());
    does(&mut desk, crate::navigation::REOPEN_CLOSED_TAB);
    wait_for(&mut desk, &name);
    assert!(!is_known(&mut desk, &name));
}

/// U23: a file of an open project is a document of that project, whatever window is in front and by whatever path it
/// came; the innermost project has it when one is inside of another.
#[test]
fn u23_a_file_of_an_open_project_opens_there() {
    let person = Person::new();
    let a = Directory::new("a")
        .file("f.ts", "1\n")
        .file("in/g.ts", "2\n");
    let b = Directory::new("b").file("f.ts", "3\n");
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open(&a.root().join("in"));
    desk.open(b.root());
    let links = tempfile::tempdir().unwrap();
    let link = links.path().join("link.ts");
    std::os::unix::fs::symlink(a.root().join("f.ts"), &link).unwrap();
    for (path, title, name) in [
        (a.root().join("in/g.ts"), "in", "g.ts"),
        (link, "a", "f.ts"),
        (a.root().join("in/../f.ts"), "a", "f.ts"),
    ] {
        let in_b = desk.key_of(b.root());
        desk.focus(&in_b);
        sent(&mut desk, &[&path]);
        desk.wait(title, |desk| desk.front_title() == title);
        wait_for(&mut desk, name);
        assert!(is_known(&mut desk, name), "{name}");
    }
    let in_a = desk.key_of(a.root());
    assert_eq!(tabs(&desk.window(&in_a).rt).0.len(), 1, "one tab");
}

/// U23: a project that waits is put together for a file of it.
#[test]
fn u23_a_file_opens_in_a_project_that_waited() {
    let person = Person::new();
    let [a, b, _] = three();
    std::fs::write(b.root().join("g.ts"), "let g;\n").unwrap();
    person.write_set(&[a.root(), b.root()], a.root());
    let mut desk = Desk::start(&person, None);
    assert_eq!(desk.built(), [true, false]);
    sent(&mut desk, &[&b.root().join("g.ts")]);
    desk.wait("the other project", |desk| desk.front_title() == "b");
    wait_for(&mut desk, "g.ts");
    desk.wait("its tabs", |desk| tabs(&desk.front().rt).0.len() == 2);
    assert_eq!(in_front(&mut desk).as_deref(), Some("g.ts"));
}

/// U23: what the plugins know already they go on knowing: a declaration of a library is open, and the person opens the
/// same file by its path.
#[test]
fn u23_a_document_that_is_open_stays_the_one_of_the_plugins() {
    let person = Person::new();
    let [a, _, _] = three();
    let library = Directory::new("library").file("lib.d.ts", "declare const a: 1;\n");
    let name = path_of(&library, "lib.d.ts");
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open_file(&name);
    assert!(is_known(&mut desk, &name));
    assert!(is_protected(&desk.front().rt.state.editor, &name));
    sent(&mut desk, &[Path::new(&name)]);
    desk.wait("the person means it", |desk| {
        !is_protected(&desk.front().rt.state.editor, &name)
    });
    assert!(is_known(&mut desk, &name));
}

/// U23: without a project the file has a window for such files: no tool window, nothing to trust, not among the recent
/// projects and not open in the next run. The next file comes into it too, and a project opens beside it.
#[test]
fn u23_without_a_project_there_is_a_window_for_the_files() {
    let person = Person::new();
    let logs = Directory::new("logs")
        .file("a.log", "one\n")
        .file("b.log", "two\n");
    // Its tool window is open in a project from the start.
    let making = desk::Making {
        plugins: register_sample,
        ..desk::Making::default()
    };
    let mut desk = Desk::start_as(&person, None, making);
    desk.run(OPEN);
    let (kind, options) = desk.front().rt.file_dialog().expect("the dialog");
    assert_eq!(kind, FileDialogKind::Open);
    assert!(options.allow_directories, "a directory too, on macOS");
    desk.choose(Some(&logs.root().join("a.log")));
    wait_for(&mut desk, &path_of(&logs, "a.log"));
    assert_eq!((desk.windows.len(), desk.has_welcome()), (1, false));
    assert_eq!(desk.front_title(), "Files");
    let shown = |desk: &mut Desk| {
        let places = &desk.front().rt.state.shell.places;
        crate::shell::places::SIDES
            .into_iter()
            .any(|dock| places.is_side_open(dock))
    };
    assert!(!shown(&mut desk), "no tool window");
    desk.run(TRUST_PROJECT);
    assert!(desk.front().rt.find(TRUST_QUESTION_ID).is_none());
    sent(&mut desk, &[&logs.root().join("b.log")]);
    wait_for(&mut desk, &path_of(&logs, "b.log"));
    assert_eq!(desk.windows.len(), 1);

    let [a, _, _] = three();
    desk.run(OPEN);
    desk.choose(Some(a.root()));
    desk.wait("the project beside it", |desk| desk.front_title() == "a");
    assert_eq!(desk.titles(), ["Files", "a"]);
    desk.wait("its tool window", |desk| shown(desk));
    desk.wait("the recent ones", |_| person.recent() == [a.root()]);
    desk.quit();
    let desk = Desk::start(&person, None);
    assert_eq!(desk.titles(), ["a"], "the next run");
}

/// U23: the last window of the files closes as the one of a project does.
#[test]
fn u23_the_window_of_the_files_closes_like_a_project() {
    let person = Person::new();
    let logs = Directory::new("logs").file("a.log", "one\n");
    let mut desk = Desk::start(&person, None);
    sent(&mut desk, &[&logs.root().join("a.log")]);
    wait_for(&mut desk, &path_of(&logs, "a.log"));
    desk.run(CLOSE_PROJECT);
    assert!(desk.has_welcome());
    assert_eq!(desk.titles(), Vec::<String>::new());
    // It opens again with nothing of what was there.
    sent(&mut desk, &[&logs.root().join("a.log")]);
    wait_for(&mut desk, &path_of(&logs, "a.log"));
    assert_eq!(tabs(&desk.front().rt).0.len(), 1);
}

/// U23: a file on the command line opens as one the system sends, after the windows of the last run.
#[test]
fn u23_the_command_line_names_a_file() {
    let person = Person::new();
    let logs = Directory::new("logs").file("a.log", "one\n");
    let mut desk = Desk::start(&person, Some(&logs.root().join("a.log")));
    wait_for(&mut desk, &path_of(&logs, "a.log"));
    assert_eq!(desk.titles(), ["Files"]);
    assert_eq!(messages(&desk.front().rt), Vec::<String>::new());
    assert!(focused(&mut desk.front().rt).is_some());
}

/// U23: a file that is no text says so in the window, and nothing opens.
#[test]
fn u23_a_file_that_is_no_text_is_told() {
    let person = Person::new();
    let [a, _, _] = three();
    let elsewhere = tempfile::tempdir().unwrap();
    let file = elsewhere.path().join("data.bin");
    std::fs::write(&file, [0u8, 159, 146, 150, 0, 1]).unwrap();
    let mut desk = Desk::start(&person, Some(a.root()));
    sent(&mut desk, &[&file]);
    desk.wait("the message", |desk| !messages(&desk.front().rt).is_empty());
    let said = messages(&desk.front().rt).join("\n");
    assert!(said.contains("data.bin"), "{said}");
    assert!(tabs(&desk.front().rt).0.is_empty());
}

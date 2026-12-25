//! The scratch files in the window (U47, UI-157, docs/decisions/0193).

use std::{fs, path::PathBuf, time::Duration};

use rune::Runtime;
use webcyclone_core::writes;

use super::*;
use crate::{
    editor::{files::question, kinds::protection::is_protected},
    palettes,
    testing::{
        TestProject, click, headless, open_file, press_keys, select, settle, type_text, until_open,
        wait_until,
    },
};

fn window(project: &TestProject) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    until_open(&mut rt);
    settle(&mut rt, 2);
    rt
}

fn run(rt: &mut Runtime<State>, command: &str, args: &[(&str, &str)]) {
    let args = args.iter();
    let args = args.map(|(name, value)| Argument::new(*name, *value));
    let runner = &rt.state.project.as_ref().expect("a project").runner;
    runner
        .execute_by_person(command.into(), args.collect())
        .unwrap_or_else(|error| panic!("{command}: {error}"));
    settle(rt, 2);
}

fn scratch(project: &TestProject, name: &str) -> PathBuf {
    Directory::of(&project.paths()).file(name)
}

/// The names of the scratch files on the disk.
fn on_the_disk(project: &TestProject) -> Vec<String> {
    let all = Directory::of(&project.paths()).all().into_iter();
    let mut names: Vec<String> = all.map(|scratch| scratch.name).collect();
    names.sort();
    names
}

/// The scratch file with this name is in front.
#[track_caller]
fn until_in_front(rt: &mut Runtime<State>, name: &str) {
    let end = format!("/scratches/{name}");
    wait_until(rt, name, |s| {
        s.editor.front().is_some_and(|tab| tab.name.ends_with(&end))
    });
    settle(rt, 2);
}

fn text(rt: &Runtime<State>) -> &str {
    &rt.state.editor.front().expect("a tab").edit.text
}

/// What the plugin asks the person: `show-list…` or `ask-text…`.
fn asked(s: &State) -> Option<String> {
    let request = s.palettes.open.as_ref()?.request.as_ref()?;
    Some(request.described())
}

#[track_caller]
fn until_asked(rt: &mut Runtime<State>, what: &str) {
    wait_until(rt, what, |s| {
        asked(s).is_some_and(|asked| asked.starts_with(what))
    });
    settle(rt, 2);
}

/// The rows of the list, once the plugin gave them.
fn rows(rt: &mut Runtime<State>) -> Vec<String> {
    wait_until(rt, "the rows", |s| !palettes::labels(s).is_empty());
    palettes::labels(&rt.state)
}

/// UI-157: New Scratch File asks for a language, with every one there is; the file is a tab that can be typed into
/// without a question, saved in the directory of the program that only the person can read. The language of the last one
/// is the first one of the list.
#[test]
fn u47_ui157_a_scratch_file_has_the_language_the_person_chose() {
    let project = TestProject::new().file("a.ts", "a\n");
    let mut rt = window(&project);
    run(&mut rt, NEW, &[]);
    until_asked(&mut rt, "show-list scratches.languages");
    let languages = rows(&mut rt);
    // The ones of the parts of the window too: requests and Dockerfiles.
    assert_eq!(languages.len(), LANGUAGES.len() + 2);
    for name in ["HTTP Request", "Dockerfile"] {
        assert!(languages.iter().any(|it| it == name), "{languages:?}");
    }
    assert_eq!(languages[0], "CSS");
    type_text(&mut rt, "JSON with");
    press_keys(&mut rt, "enter");
    until_in_front(&mut rt, "scratch.jsonc");
    let tab = rt.state.editor.front().unwrap();
    let (name, language) = (tab.name.clone(), tab.language.clone());
    assert_eq!(language, "jsonc");
    assert!(!is_protected(&rt.state.editor, &name), "it is the person's");
    type_text(&mut rt, "{}");
    run(&mut rt, "editor.save", &[]);
    let file = scratch(&project, "scratch.jsonc");
    wait_until(&mut rt, "it is saved", |_| {
        fs::read_to_string(&file).is_ok_and(|text| text == "{}")
    });
    assert!(!project.root().join("scratches").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let directory = fs::metadata(file.parent().unwrap()).unwrap();
        assert_eq!(directory.permissions().mode() & 0o777, 0o700);
    }

    run(&mut rt, NEW, &[]);
    until_asked(&mut rt, "show-list scratches.languages");
    assert_eq!(rows(&mut rt)[0], "JSON with Comments");
    press_keys(&mut rt, "enter");
    until_in_front(&mut rt, "scratch_1.jsonc");
    assert_eq!(text(&rt), "", "nothing is written over");
    assert_eq!(on_the_disk(&project), ["scratch.jsonc", "scratch_1.jsonc"]);
}

/// UI-157: what is selected in the editor is the text of the new file, in the language of its document, without a
/// question; from a tool window the selection of the editor does not count.
#[test]
fn u47_ui157_the_selected_text_is_a_scratch_file() {
    let project = TestProject::new().file("a.ts", "let a;\nlet b;\n");
    let mut rt = window(&project);
    open_file(&mut rt, "a.ts");
    select(&mut rt, 7..13);
    run(&mut rt, NEW, &[]);
    until_in_front(&mut rt, "scratch.ts");
    assert_eq!(text(&rt), "let b;");
    assert_eq!(asked(&rt.state), None);

    open_file(&mut rt, "a.ts");
    let focus = Focus::ToolWindow("project-tree.project".into());
    rt.state.shell.places.focus_moved(focus);
    rt.update(|s, tx| {
        let done = super::run(s, NEW, Vec::new(), tx);
        assert!(matches!(done, Done::Did(Ok(()))));
    });
    until_asked(&mut rt, "show-list scratches.languages");
    assert_eq!(on_the_disk(&project), ["scratch.ts"]);
}

/// UI-157: every project has the same scratch files, after the next start too: the list says how each begins, the last
/// one first, and opens it. Without one the list offers a new one.
#[test]
fn u47_ui157_every_project_shows_the_scratch_files() {
    let (first, second) = (TestProject::new(), TestProject::new());
    let mut rt = window(&first);
    run(&mut rt, SHOW, &[]);
    until_asked(&mut rt, "show-list scratches.files");
    assert_eq!(rows(&mut rt), ["New Scratch File…"]);
    press_keys(&mut rt, "escape");
    let made = [(LANGUAGE, "typescript"), (TEXT, "\n  let first;\n")];
    run(&mut rt, MAKE, &made);
    until_in_front(&mut rt, "scratch.ts");
    drop(rt);
    // The clock of the disk may be slow.
    std::thread::sleep(Duration::from_millis(20));

    let mut startup = second.startup();
    startup.paths = Ok(first.paths());
    let mut rt = headless(State::opening(startup, None), false);
    until_open(&mut rt);
    run(&mut rt, MAKE, &[(LANGUAGE, "markdown")]);
    until_in_front(&mut rt, "scratch.md");
    run(&mut rt, SHOW, &[]);
    until_asked(&mut rt, "show-list scratches.files");
    assert_eq!(
        rows(&mut rt),
        ["New Scratch File…", "scratch.md", "scratch.ts"]
    );
    let all = Directory::of(&first.paths()).all();
    assert_eq!(all[1].begins.as_deref(), Some("let first;"));
    assert_eq!(all[0].begins, None);
    rt.update(|s, tx| palettes::choose(s, 2, tx));
    until_in_front(&mut rt, "scratch.ts");
    assert_eq!(text(&rt), "\n  let first;\n");
}

/// U47: another name says another language; the tab goes along with what is not saved. A name that cannot be is asked for
/// again, and nothing is written over.
#[test]
fn u47_a_scratch_file_gets_another_name() {
    let project = TestProject::new();
    let mut rt = window(&project);
    run(&mut rt, MAKE, &[(LANGUAGE, "json"), (TEXT, "{}")]);
    until_in_front(&mut rt, "scratch.json");
    run(&mut rt, MAKE, &[(LANGUAGE, "css")]);
    until_in_front(&mut rt, "scratch.css");
    type_text(&mut rt, "a");
    run(&mut rt, RENAME, &[]);
    until_asked(&mut rt, "ask-text scratches.new-name \"scratch.css\"");
    press_keys(&mut rt, "escape");
    let path = scratch(&project, "scratch.css");
    let path = path.to_str().unwrap();
    for (name, wrong) in [
        ("scratch.json", "scratches.is_taken"),
        ("", "scratches.no_name"),
        ("../a.css", "scratches.no_name"),
        (".hidden", "scratches.no_name"),
    ] {
        run(&mut rt, RENAME_AS, &[(TEXT, name), (PATH, path)]);
        until_asked(
            &mut rt,
            &format!("ask-text scratches.new-name \"{name}\" error {wrong}"),
        );
        press_keys(&mut rt, "escape");
    }
    assert_eq!(on_the_disk(&project), ["scratch.css", "scratch.json"]);
    run(&mut rt, RENAME_AS, &[(TEXT, "colors.scss"), (PATH, path)]);
    until_in_front(&mut rt, "colors.scss");
    let tab = rt.state.editor.front().unwrap();
    assert_eq!((tab.language.as_str(), &*tab.edit.text), ("scss", "a"));
    assert!(tab.is_modified(), "it is not saved by that");
    assert_eq!(rt.state.editor.tabs.len(), 2);
    assert_eq!(on_the_disk(&project), ["colors.scss", "scratch.json"]);
}

/// UI-157: a scratch file becomes a file of the project, where nothing is and a directory is there.
#[test]
fn u47_ui157_a_scratch_file_moves_into_the_project() {
    let project = TestProject::new().file("src/a.ts", "a\n");
    let mut rt = window(&project);
    run(
        &mut rt,
        MAKE,
        &[(LANGUAGE, "typescript"), (TEXT, "let s;\n")],
    );
    until_in_front(&mut rt, "scratch.ts");
    run(&mut rt, MOVE_TO_PROJECT, &[]);
    until_asked(&mut rt, "ask-text scratches.place \"scratch.ts\"");
    press_keys(&mut rt, "escape");
    let path = scratch(&project, "scratch.ts");
    let path = path.to_str().unwrap();
    for (to, wrong) in [
        ("src/a.ts", "scratches.is_taken"),
        ("lib/s.ts", "scratches.no_directory"),
        ("../s.ts", "scratches.not_in_the_project"),
        ("/tmp/s.ts", "scratches.not_in_the_project"),
    ] {
        run(&mut rt, MOVE_AS, &[(TEXT, to), (PATH, path)]);
        until_asked(
            &mut rt,
            &format!("ask-text scratches.place \"{to}\" error {wrong}"),
        );
        press_keys(&mut rt, "escape");
    }
    run(&mut rt, MOVE_AS, &[(TEXT, "src/s.ts"), (PATH, path)]);
    wait_until(&mut rt, "the tab has its new name", |s| {
        s.editor.front().is_some_and(|tab| tab.name == "src/s.ts")
    });
    assert_eq!(rt.state.editor.tabs.len(), 1);
    let moved = fs::read_to_string(project.root().join("src/s.ts")).unwrap();
    assert_eq!(moved, "let s;\n");
    assert_eq!(on_the_disk(&project), [""; 0]);
}

/// UI-157: a scratch file lives until the person deletes it: after the question it is in the Trash and its tab closes.
/// The command that finds the person elsewhere asks which file is meant, and takes no other file.
#[test]
fn u47_ui157_a_scratch_file_goes_when_the_person_says_so() {
    let trash = tempfile::tempdir().unwrap();
    let trashed = writes::trash_into(trash.path());
    let project = TestProject::new().file("a.ts", "a\n");
    let mut rt = window(&project);
    run(&mut rt, MAKE, &[(LANGUAGE, "html")]);
    until_in_front(&mut rt, "scratch.html");
    run(&mut rt, "editor.close-tab", &[]);
    wait_until(&mut rt, "the tab closed", |s| s.editor.tabs.is_empty());
    assert_eq!(on_the_disk(&project), ["scratch.html"], "it lives on");

    open_file(&mut rt, "a.ts");
    run(&mut rt, DELETE, &[]);
    until_asked(&mut rt, "show-list scratches.files scratches.delete");
    assert_eq!(rows(&mut rt), ["scratch.html"]);
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "the question", question::is_asked);
    settle(&mut rt, 30);
    click(&mut rt, question::KEEP_ID);
    assert_eq!(on_the_disk(&project), ["scratch.html"]);

    run(&mut rt, MAKE, &[(LANGUAGE, "html"), (TEXT, "<b>")]);
    until_in_front(&mut rt, "scratch_1.html");
    run(&mut rt, DELETE, &[]);
    wait_until(&mut rt, "the question", question::is_asked);
    settle(&mut rt, 30);
    click(&mut rt, question::DELETE_ID);
    wait_until(&mut rt, "the tab closed", |s| s.editor.tabs.len() == 1);
    assert_eq!(on_the_disk(&project), ["scratch.html"]);
    assert_eq!(trashed.trashed().len(), 1);

    let own = project.root().join("a.ts");
    run(&mut rt, DELETE, &[(PATH, own.to_str().unwrap())]);
    wait_until(&mut rt, "it is refused", |s| {
        let errors = s.shell.messages.iter().flat_map(|message| &message.errors);
        errors
            .into_iter()
            .any(|error| error.message == "there is no such scratch file")
    });
    assert!(!question::is_asked(&rt.state));
}

/// U47: the languages of plugins have the extension the plugin says; one without any is a text.
#[test]
fn u47_the_extension_is_the_one_of_the_language() {
    let of_a_plugin = |id: &str, extensions: &[&str]| {
        let language = Language {
            id: id.into(),
            name_key: String::new(),
            extensions: extensions.iter().map(|one| (*one).to_owned()).collect(),
            file_names: Vec::new(),
            comment: None,
            block_comment: None,
            brackets: Vec::new(),
            auto_closing: Vec::new(),
            grammar: None,
        };
        (language, id.to_owned())
    };
    let of_plugins = [
        of_a_plugin("toml", &["toml", "lock"]),
        of_a_plugin("jakefile", &[]),
    ];
    assert_eq!(extension_of("toml", &of_plugins), "toml");
    assert_eq!(extension_of("jakefile", &of_plugins), "txt");
    for language in LANGUAGES {
        let name = format!("scratch.{}", extension_of(language, &of_plugins));
        assert_eq!(webcyclone_core::language_of(&name), language);
    }
}

//! External Tools in the window (R32, RN-113, UI-185): the commands follow the file of the person. How a tool runs is in
//! `crates/app/tests/terminal/tools.rs`, with a terminal.

use rune::Runtime;
use webcyclone_core::{
    ContextKeys,
    api::text::{Position, Range},
};

use super::*;
use crate::testing::{TestProject, headless, until_open, wait_until};

const TOOLS: &str = r#"
[[tool]]
name = "Prettier: check"
program = "npx"
arguments = ["prettier", "--check", "$FilePath$"]

[[tool]]
name = "Build"
program = "make"
"#;

fn write(project: &TestProject, text: &str) {
    let path = project.paths().config_dir().join(FILE);
    fs::write(path, text).expect("the file is written");
}

fn window(project: &TestProject) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    until_open(&mut rt);
    rt
}

/// The commands of the tools with the menus they are in.
fn tools(s: &State) -> Vec<(String, Vec<Menu>)> {
    let registry = &s.project.as_ref().expect("a project").registry;
    let commands = registry.all::<Command>().into_iter();
    let ids = commands.map(|entry| entry.value.id.clone());
    let items = registry.all::<MenuItem>();
    let menus_of = |id: &String| {
        let items = items.iter().map(|entry| &entry.value);
        let items = items.filter(|item| item.command == *id);
        items.map(|item| item.menu.clone()).collect()
    };
    let mut tools: Vec<_> = ids
        .filter(|id| id.starts_with(RUN))
        .map(|id| (id.clone(), menus_of(&id)))
        .collect();
    tools.sort_by(|a, b| a.0.cmp(&b.0));
    tools
}

/// RN-113, UI-185: each tool is a command and an item of the menus; one that is not about a file is not in the menu of a
/// row. The file is read again when it changes, what is wrong in it is said, and what is corrected is taken back.
#[test]
fn r32_rn113_ui185_the_tools_are_commands() {
    let project = TestProject::new();
    write(&project, TOOLS);
    let mut rt = window(&project);
    wait_until(&mut rt, "the tools", |s| tools(s).len() == 2);
    let tree = Menu::ToolWindow(PROJECT_WINDOW.into());
    let expected = [
        ("external-tools.run-build".to_owned(), vec![Menu::Editor]),
        (
            "external-tools.run-prettier-check".to_owned(),
            vec![Menu::Editor, tree],
        ),
    ];
    assert_eq!(tools(&rt.state), expected);
    let catalog = rt.state.project.as_ref().unwrap().runner.catalog();
    let actions = catalog.actions(&ContextKeys::default(), "en");
    let titles: Vec<&str> = actions
        .iter()
        .filter(|action| action.id.starts_with(RUN))
        .map(|action| action.title.as_str())
        .collect();
    assert!(titles.contains(&"Prettier: check"), "{titles:?}");

    write(&project, &format!("{TOOLS}[[tool]]\nname = \"Mine\"\n"));
    let said = |s: &State| s.project.as_ref().unwrap().messages.on_screen();
    wait_until(&mut rt, "the error", |s| said(s).len() == 1);
    let error = &said(&rt.state)[0];
    assert_eq!(error.message, "`program` is missing");
    assert!(
        error.place.contains("external-tools.toml, line 10"),
        "{error}"
    );
    assert_eq!(tools(&rt.state), expected, "the others work");

    write(&project, "[[tool]]\nname = \"Mine\"\nprogram = \"mine\"\n");
    wait_until(&mut rt, "the corrected file", |s| {
        said(s).is_empty() && tools(s).len() == 1
    });
    assert_eq!(tools(&rt.state)[0].0, "external-tools.run-mine");

    fs::remove_file(project.paths().config_dir().join(FILE)).unwrap();
    wait_until(&mut rt, "no tools", |s| tools(s).is_empty());
}

/// RN-113: Edit External Tools makes the file that says how to write a tool, and leaves one that is there.
#[test]
fn r32_the_file_of_the_tools_opens() {
    for mine in [None, Some(TOOLS)] {
        let project = TestProject::new();
        if let Some(mine) = mine {
            write(&project, mine);
        }
        let mut rt = window(&project);
        let opened = Arc::new(std::sync::Mutex::new(Vec::new()));
        let heard = opened.clone();
        rt.state.settings_window.open_file = Arc::new(move |file, _| {
            heard.lock().unwrap().push(file.to_owned());
        });
        let runner = rt.state.project.as_ref().unwrap().runner.clone();
        runner.execute_by_person(EDIT.into(), Vec::new()).unwrap();
        let seen = opened.clone();
        wait_until(&mut rt, "the file opens", move |_| {
            !seen.lock().unwrap().is_empty()
        });
        let file = project.paths().config_dir().join(FILE);
        assert_eq!(*opened.lock().unwrap(), std::slice::from_ref(&file));
        let text = fs::read_to_string(file).unwrap();
        assert_eq!(text, mine.unwrap_or(NEW_FILE));
    }
}

/// RN-113: what the macros are, for a file of the project, one out of it and none.
#[test]
fn r32_the_macros() {
    let editor = ActiveEditor {
        path: "src/main.test.ts".into(),
        version: 1,
        selection: Range {
            start: Position {
                line: 1,
                character: 0,
            },
            end: Position {
                line: 1,
                character: 3,
            },
        },
        caret: Position {
            line: 1,
            character: 3,
        },
    };
    let about = About::of("/p", &editor.path, Some((&editor, "one\ntwo $FileName$")));
    for (text, expected) in [
        (
            "$FilePath$:$LineNumber$:$ColumnNumber$",
            "/p/src/main.test.ts:2:4",
        ),
        ("$FileRelativePath$", "src/main.test.ts"),
        (
            "$FileDir$/$FileNameWithoutExtension$.js",
            "/p/src/main.test.js",
        ),
        ("$FileName$ $FileExt$", "main.test.ts ts"),
        ("--grep=$SelectedText$", "--grep=two"),
        ("$ProjectFileDir$/out", "/p/out"),
        ("$$HOME; rm $$", "$HOME; rm $"),
    ] {
        assert_eq!(filled(text, "/p", Some(&about)), expected, "{text}");
    }
    // What is put in is not read again.
    let selected = About {
        selected: "$FilePath$".into(),
        ..about
    };
    assert_eq!(
        filled("$SelectedText$", "/p", Some(&selected)),
        "$FilePath$"
    );
    let outside = About::of("/p", "/etc/.profile", None);
    assert_eq!(outside.value("FilePath"), "/etc/.profile");
    assert_eq!(outside.value("FileNameWithoutExtension"), ".profile");
    assert_eq!(outside.value("FileExt"), "");
    assert_eq!(filled("$FilePath$", "/p", None), "");
}

/// RN-19: in a run only the macros that there are count; every other dollar is of the shell.
#[test]
fn r17_rn19_the_other_dollars_stay() {
    let value = |name: &str| format!("<{name}>");
    for (text, expected) in [
        (
            "$FileName$ $FileNameWithoutExtension$",
            "<FileName> <FileNameWithoutExtension>",
        ),
        ("$HOME/$FileName", "$HOME/$FileName"),
        ("$A$FileName$", "$A<FileName>"),
        ("kill $$; echo $", "kill $$; echo $"),
        ("$Unknown$", "$Unknown$"),
    ] {
        assert_eq!(file::with_known(text, value), expected, "{text}");
    }
}

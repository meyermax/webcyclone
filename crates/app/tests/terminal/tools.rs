//! External Tools (R32, RN-113, UI-185, docs/decisions/0202) and Install Packages (R26): a program of the person in a tab of
//! the terminal, in the whole window of the program.

use webcyclone_core::api::values::Value as Argued;
use webcyclone_ui::{
    State,
    testing::{open_file, select, settle},
};

use super::{
    editor_tab::{execute, until, window},
    *,
};

const TOOLS: &str = r#"
[[tool]]
name = "Look for it"
program = "grep"
arguments = ["-n", "$SelectedText$", "$FilePath$"]
directory = "$ProjectFileDir$/src"

[[tool]]
name = "Build"
program = "make"
"#;
const LOOK: &str = "external-tools.run-look-for-it";
const BUILD: &str = "external-tools.run-build";

fn with_tools() -> TestProject {
    let project = project()
        .file("src/a.ts", "one; $(two)\n")
        .file("src/b.ts", "");
    let file = project.paths().config_dir().join("external-tools.toml");
    std::fs::write(file, TOOLS).unwrap();
    project
}

fn opened(project: &TestProject) -> Runtime<State> {
    let mut rt = window(project);
    until(&mut rt, "the tools", |rt| {
        let registry = &rt.state.project.as_ref().unwrap().registry;
        let commands = registry.all::<Command>();
        commands.iter().any(|command| command.value.id == LOOK)
    });
    rt
}

/// The words that the shell of the last run got after its own ones, and where it is.
fn last_run(words: usize) -> (Vec<String>, Option<String>) {
    let running = played().running();
    let (command, _) = running.last().expect("a run");
    let from = command.arguments.len().saturating_sub(words);
    (
        command.arguments[from..].to_vec(),
        command.directory.clone(),
    )
}

/// RN-113: the tool gets the file in front as it is on the screen, saved, and the selection as one word that no shell reads;
/// from a row of the window Project it gets the row.
#[test]
fn r32_rn113_a_tool_runs_in_a_tab() {
    let project = with_tools();
    let mut rt = opened(&project);
    open_file(&mut rt, "src/a.ts");
    select(&mut rt, 0..3);
    webcyclone_ui::testing::type_text(&mut rt, "none");
    settle(&mut rt, 2);
    select(&mut rt, 0..12);
    execute(&rt, LOOK, Vec::new());
    until(&mut rt, "the tab of the tool", |rt| {
        tabs(rt).last().is_some_and(|tab| tab == "Look for it*")
    });
    // The way without links, which is the one for other programs.
    let root = project.root().canonicalize().unwrap();
    let root = root.to_string_lossy().into_owned();
    let file = format!("{root}/src/a.ts");
    let (words, directory) = last_run(4);
    assert_eq!(words, ["grep", "-n", "none; $(two)", file.as_str()]);
    assert_eq!(directory, Some(format!("{root}/src")));
    let saved = std::fs::read_to_string(&file).unwrap();
    assert_eq!(saved, "none; $(two)\n", "the program reads what is seen");

    let row = Argument::new("element", "src/b.ts");
    assert_eq!(row.value, Argued::Text("src/b.ts".into()));
    let before = played().running().len();
    execute(&rt, LOOK, vec![row]);
    until(&mut rt, "the second run", |_| {
        played().running().len() == before + 1
    });
    let (words, _) = last_run(4);
    let other = format!("{root}/src/b.ts");
    assert_eq!(
        words,
        ["grep", "-n", "", other.as_str()],
        "nothing is selected in a row"
    );
}

/// UI-185: without a file a tool about one says so and starts nothing, and one that needs none runs.
#[test]
fn r32_ui185_a_tool_without_a_file() {
    let project = with_tools();
    let mut rt = opened(&project);
    let before = played().running().len();
    execute(&rt, LOOK, Vec::new());
    settle(&mut rt, 30);
    assert_eq!(played().running().len(), before);
    execute(&rt, BUILD, Vec::new());
    until(&mut rt, "the run", |_| {
        played().running().len() == before + 1
    });
    assert_eq!(last_run(1).0, ["make"]);
}

/// RN-86 (R26): Install Packages runs the package manager whose lock file the project has, beside the file.
#[test]
fn r26_rn86_the_packages_are_installed_in_a_tab() {
    let project = project()
        .file("package.json", "{\"dependencies\": {\"vite\": \"^5.0.0\"}}")
        .file("yarn.lock", "");
    let mut rt = window(&project);
    execute(&rt, "packages.install", Vec::new());
    until(&mut rt, "the tab of the install", |rt| {
        tabs(rt).last().is_some_and(|tab| tab == "yarn install*")
    });
    let (words, directory) = last_run(2);
    assert_eq!(words, ["yarn", "install"]);
    let root = project.root().canonicalize().unwrap();
    let directory = std::path::PathBuf::from(directory.expect("a directory"));
    assert_eq!(directory.canonicalize().unwrap(), root);
}

/// SEC-2: in a project that is not trusted no tool starts.
#[test]
fn r32_sec2_no_tool_in_a_project_that_is_not_trusted() {
    let project = with_tools();
    let mut rt = opened(&project);
    let before = played().running().len();
    rt.state.project.as_ref().unwrap().trust.set(false);
    execute(&rt, BUILD, Vec::new());
    settle(&mut rt, 60);
    assert_eq!(played().running().len(), before);
}

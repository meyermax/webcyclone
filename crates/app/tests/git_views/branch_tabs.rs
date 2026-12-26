//! The open files of each branch (G35, docs/decisions/0195), with the real program and the real git: a checkout in a
//! terminal, seen by the plugin.

use webcyclone_app::{
    program::{PluginStartup, Program, ProgramStartup},
    register_builtin_plugins, register_builtin_views,
};
use webcyclone_core::UserPath;
use webcyclone_ui::{
    projects::{
        branch_of_the_tabs,
        desk::{Desk, Directory, Making, Person},
    },
    shell::title_branch,
    testing::type_text,
};

use crate::git_views::kit::{git, words};

const BOTH: &str = "both.ts";
/// In both branches, open on `main` only.
const NOTES: &str = "notes.ts";
const OF_MAIN: &str = "main.ts";
const OF_OTHER: &str = "other.ts";

/// `main` with [`BOTH`], [`NOTES`] and [`OF_MAIN`], `other` with [`OF_OTHER`] instead of the last one; the project
/// is trusted.
fn repository(person: &Person) -> Directory {
    let project = Directory::new("work")
        .file(BOTH, "let both;\n")
        .file(NOTES, "let notes;\n")
        .file(OF_MAIN, "let main;\n");
    let root = project.root();
    git(root, &["init", "-q", "-b", "main"]);
    git(root, &["add", "."]);
    git(root, &["commit", "-q", "-m", "main"]);
    git(root, &["switch", "-q", "-c", "other"]);
    git(root, &["mv", OF_MAIN, OF_OTHER]);
    git(root, &["commit", "-q", "-m", "other"]);
    git(root, &["switch", "-q", "main"]);
    let real = root.canonicalize().expect("the root");
    let settings = person.paths().settings();
    let directory = settings.parent().expect("the directory of the settings");
    let text = format!("projects = [{:?}]\n", real.to_str().expect("UTF-8"));
    std::fs::write(directory.join("trusted-projects.toml"), text).expect("written");
    project
}

fn desk(person: &Person, project: &Directory, branch: &str) -> Desk {
    let behind = ProgramStartup {
        user: Some(person.paths()),
        plugins: PluginStartup {
            user_path: Some(UserPath::given("/usr/bin:/bin:/usr/sbin:/sbin")),
            ..PluginStartup::default()
        },
        control: None,
        runtime: None,
        secrets: None,
    };
    let making = Making {
        behind: Some(Box::new(move |main| Program::start(main, behind))),
        plugins: register_builtin_plugins,
        with_views: register_builtin_views,
        // The checkout is made by another program.
        watches: true,
        ..Making::default()
    };
    let mut desk = Desk::start_as(person, Some(project.root()), making);
    desk.wait("the project", |desk| desk.built() == [true]);
    is_on(&mut desk, branch);
    desk
}

fn is_on(desk: &mut Desk, branch: &str) {
    desk.wait(branch, |desk| {
        let rt = &desk.front().rt;
        words(rt, title_branch::KEY).as_deref() == Some(branch)
            && branch_of_the_tabs(&rt.state) == Some(branch)
    });
}

/// The open files, the one in front with `*`.
fn open(desk: &mut Desk) -> Vec<String> {
    let editor = &desk.front().rt.state.editor;
    let front = editor.front().map(|tab| tab.id);
    let tabs = editor.tabs.iter().map(|tab| match Some(tab.id) == front {
        true => format!("*{}", tab.name),
        false => tab.name.clone(),
    });
    let mut tabs: Vec<String> = tabs.collect();
    tabs.sort();
    tabs
}

fn goes_to(desk: &mut Desk, project: &Directory, branch: &str, expected: &[&str]) {
    git(project.root(), &["switch", "-q", branch]);
    is_on(desk, branch);
    let mut seen = Vec::new();
    desk.wait(&format!("the tabs of {branch}"), |desk| {
        let now = open(desk);
        if now != seen {
            eprintln!("{branch}: {now:?}");
            seen.clone_from(&now);
        }
        now == expected
    });
    desk.settle(3);
    assert_eq!(open(desk), expected, "{branch}");
}

/// GT-20: a branch the project was not on leaves the tabs, but for a file it does not have; back on a branch its tabs are back, with the one that was in
/// front; also after the program was started again. A file with an edit that is not saved stays.
#[test]
fn g35_gt20_each_branch_has_its_tabs() {
    let person = Person::new().settings("[editor]\nautosave = false\n");
    let project = repository(&person);
    let mut there = desk(&person, &project, "main");
    there.open_file(BOTH);
    there.open_file(OF_MAIN);
    let of_main = ["*main.ts", "both.ts"];
    assert_eq!(open(&mut there), of_main);

    // Nothing is known of `other`: the tabs stay, but for the file it does not have.
    goes_to(&mut there, &project, "other", &["*both.ts"]);
    there.open_file(OF_OTHER);
    let of_other = ["*other.ts", "both.ts"];
    goes_to(&mut there, &project, "main", &of_main);
    goes_to(&mut there, &project, "other", &of_other);
    there.quit();

    let mut again = desk(&person, &project, "other");
    again.wait("the tabs of the last run", |desk| open(desk) == of_other);
    again.settle(5);
    goes_to(&mut again, &project, "main", &of_main);
    again.open_file(BOTH);
    type_text(&mut again.front().rt, "// mine\n");
    again.open_file(NOTES);
    type_text(&mut again.front().rt, "// mine\n");
    // `other` never had the notes open: only the edit keeps them.
    let with_notes = ["*other.ts", "both.ts", "notes.ts"];
    goes_to(&mut again, &project, "other", &with_notes);
    let editor = &again.front().rt.state.editor;
    for name in [BOTH, NOTES] {
        assert!(editor.named(name).expect("the tab").is_modified(), "{name}");
    }
    again.crashes();
}

//! ED-5, UI-8 (docs/decisions/0073, 0164): a program that runs in the terminal of the build is asked about before the
//! window of its project closes. How the question is answered is tested beside it (`crates/ui/src/leaving/tests.rs`).

use webcyclone_ui::{
    leaving::questions::{KEEP_WORKING_ID, LEAVE_ANYWAY_ID, MARKS_LIST_ID},
    projects::desk::{Desk, Directory, Making, Person},
    testing::{click, element_text, press_keys, type_text},
};

/// What the terminal says that it would lose.
fn marks(desk: &mut Desk) -> String {
    let project = desk.front().rt.state.project.clone().expect("the project");
    let marks = project.own.leaving.shown("en");
    let doing: Vec<String> = marks.into_iter().map(|mark| mark.doing).collect();
    doing.join("\n")
}

/// Close Project asks; the text of the question.
fn asked(desk: &mut Desk) -> String {
    desk.run("app.close-project");
    let text = |desk: &mut Desk| element_text(&desk.front().rt, MARKS_LIST_ID);
    desk.wait("the question", |desk| text(desk).is_some());
    text(desk).unwrap_or_default()
}

#[test]
fn rs3_ed5_ui8_a_program_in_the_terminal_is_asked_about_before_its_project_closes() {
    // The first call of a process to the log of macOS and a `fork` meanwhile do not go together
    // (`run1_rel1_ru7_the_real_shell_of_the_user`).
    assert!(!rune::text::installed_families().is_empty());
    let person = Person::new().settings("[terminal]\nshell-path = \"/bin/sh\"\n");
    let project = Directory::new("sample").file("f.ts", "let a;\n");
    let making = Making {
        plugins: webcyclone_app::register_builtin_plugins,
        with_views: webcyclone_app::register_builtin_views,
        ..Making::default()
    };
    let mut desk = Desk::start_as(&person, Some(project.root()), making);
    let project = desk.front().rt.state.project.clone().expect("the project");
    project.trust.set(true);
    drop(project);
    desk.run("terminal.toggle");
    let screen = "terminal-screen";
    desk.wait("the terminal", |desk| {
        desk.front().rt.find(screen).is_some()
    });
    desk.settle(30);
    click(&mut desk.front().rt, screen);
    // The shell may drop what was typed before its first prompt: typed again until the program runs.
    let mut tries = 0;
    desk.wait("the program runs", |desk| {
        if tries % 100 == 0 {
            type_text(&mut desk.front().rt, "sleep 300");
            press_keys(&mut desk.front().rt, "enter");
        }
        tries += 1;
        marks(desk).contains("sleep")
    });
    let text = asked(&mut desk);
    assert!(
        text.contains("Terminal: ") && text.contains("sleep"),
        "{text}"
    );
    click(&mut desk.front().rt, KEEP_WORKING_ID);
    desk.settle(10);
    assert_eq!(desk.titles(), ["sample"]);
    assert!(marks(&mut desk).contains("sleep"), "it runs on");
    asked(&mut desk);
    click(&mut desk.front().rt, LEAVE_ANYWAY_ID);
    desk.wait("the project closes", |desk| desk.titles() != ["sample"]);
    desk.quit();
}

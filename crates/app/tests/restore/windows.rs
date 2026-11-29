//! REL-3 with UI-8 (docs/decisions/0040, 0041): the projects of the last run, also the ones that wait for the
//! user to look at them, are projects for the windows and the commands of the projects; the directories the
//! command line and the system name at the start; the list of recent projects.

use std::path::{Path, PathBuf};

use gpui_kit::{TestAppContext, test::TestWindowExt as _};
use webcyclone_app::{
    CLOSE_PROJECT, NEXT_PROJECT, PREVIOUS_PROJECT, QUIT, RECENT_PROJECTS, open_directory,
    open_from_system,
};
use webcyclone_core::api::text::Position;
use webcyclone_editor::QUIT_QUESTION_ID;

use crate::support::{Project, User, file_url};

/// The set of the last run, written by hand: the projects open in this order, `active` in front, each with
/// one tab `f.ts` and its caret on line `index`.
fn write_set(user: &User, open: &[&Path], active: &Path) {
    let quoted = |root: &Path| format!("{:?}", root.to_str().unwrap());
    let roots: Vec<_> = open.iter().map(|root| quoted(root)).collect();
    let mut text = format!(
        "version = 1\nopen = [{}]\nactive = {}\n",
        roots.join(", "),
        quoted(active)
    );
    for (line, root) in open.iter().enumerate() {
        text.push_str(&format!(
            "[[project]]\nroot = {}\nactive-tab = \"f.ts\"\ntab = [{{ path = \"f.ts\", line = {line} }}]\n",
            quoted(root)
        ));
    }
    std::fs::write(user.session(), text).unwrap();
}

/// Three projects, each with `f.ts` of three lines.
fn three() -> [Project; 3] {
    [1, 2, 3].map(|_| Project::new(&[("f.ts", "let a;\nlet b;\nlet c;\n")]))
}

fn roots(projects: &[Project]) -> Vec<PathBuf> {
    projects
        .iter()
        .map(|project| project.root.clone())
        .collect()
}

/// The roots in the list of recent projects of the user, the last first.
fn recent(user: &User) -> Vec<PathBuf> {
    let file = user.config().join("recent-projects.toml");
    let Ok(text) = std::fs::read_to_string(file) else {
        return Vec::new();
    };
    let table: toml::Table = text.parse().unwrap();
    let list = table["projects"].as_array().unwrap();
    let roots = list
        .iter()
        .map(|root| PathBuf::from(root.as_str().unwrap()));
    roots.collect()
}

/// UI-8, REL-3: Next and Previous Project go through the projects that wait too, in the order of the set,
/// and the one they come to is put together, with its tab as it was left.
#[gpui_kit::test]
fn ui8_rel3_next_and_previous_project_go_through_the_ones_that_wait(cx: &mut TestAppContext) {
    let user = User::new();
    let projects = three();
    let roots = roots(&projects);
    write_set(&user, &[&roots[0], &roots[1], &roots[2]], &roots[1]);
    let run = user.launch(None, cx);
    assert_eq!(run.built(), [false, true, false]);

    run.command_in(run.window_of(&roots[1]), NEXT_PROJECT);
    assert_eq!(run.front_window(), Some(run.window_of(&roots[2])));
    assert_eq!(run.built(), [false, true, true], "the one it came to");
    let in_c = run.app(&roots[2]);
    assert_eq!(
        run.carets(&in_c),
        [("f.ts".to_owned(), Position::new(2, 0))]
    );

    run.command_in(in_c.window, NEXT_PROJECT);
    assert_eq!(run.front_window(), Some(run.window_of(&roots[0])), "round");
    assert_eq!(run.built(), [true, true, true]);

    run.command_in(run.window_of(&roots[0]), PREVIOUS_PROJECT);
    assert_eq!(run.front_window(), Some(in_c.window));
}

/// UI-8, REL-3: Close Project and the close button close a project that waits without a question; the last
/// project closed, built or waiting, leaves the window without a project, and the set is empty: the next
/// start shows the window without a project.
#[gpui_kit::test]
fn ui8_rel3_closing_the_projects_that_wait_ends_in_the_window_without_a_project(
    cx: &mut TestAppContext,
) {
    let user = User::new();
    let projects = three();
    let roots = roots(&projects);
    write_set(&user, &[&roots[0], &roots[1], &roots[2]], &roots[1]);
    let run = user.launch(None, cx);

    // Close Project in the window of the one that waits: its project goes, nobody is asked.
    run.update(run.window_of(&roots[0]), webcyclone_app::close_project);
    run.settle();
    assert_eq!(run.roots(), [roots[1].clone(), roots[2].clone()]);
    // The close button of a window that waits.
    run.close_button(run.window_of(&roots[2]));
    assert_eq!(run.roots(), vec![roots[1].clone()]);
    assert_eq!(run.welcome(), None, "a project is open");
    // The last one, built: the window without a project takes its place.
    run.command_in(run.window_of(&roots[1]), CLOSE_PROJECT);
    assert_eq!(run.roots(), Vec::<PathBuf>::new());
    assert!(run.welcome().is_some(), "the window without a project");
    assert_eq!(run.quits.get(), 0, "the application stays");
    run.quit_without_project();

    let next = user.launch(None, cx);
    assert_eq!(next.roots(), Vec::<PathBuf>::new(), "the set is empty");
    assert!(next.welcome().is_some());
}

/// UI-8, REL-3: the last project that waits closed while the built one is closed already leaves the window
/// without a project too.
#[gpui_kit::test]
fn ui8_rel3_the_last_project_closed_may_be_one_that_waits(cx: &mut TestAppContext) {
    let user = User::new();
    let projects = three();
    let roots = roots(&projects);
    write_set(&user, &[&roots[0], &roots[1]], &roots[1]);
    let run = user.launch(None, cx);
    run.command_in(run.window_of(&roots[1]), CLOSE_PROJECT);
    assert_eq!(run.roots(), vec![roots[0].clone()]);
    assert_eq!(run.welcome(), None, "the one that waits is a project");
    run.close_button(run.window_of(&roots[0]));
    assert!(run.welcome().is_some());
    assert_eq!(run.quits.get(), 0);
}

/// UI-8, REL-3: Recent Projects marks the projects that wait "open"; choosing one brings its window to the
/// front and puts it together, nothing opens twice.
#[gpui_kit::test]
fn ui8_rel3_recent_projects_brings_a_project_that_waits_to_the_front(cx: &mut TestAppContext) {
    let user = User::new();
    let projects = three();
    let roots = roots(&projects);
    // The projects were opened by the user once: they are among the recent ones.
    let first = user.launch(Some(&roots[0]), cx);
    first.open_project(&user, &roots[1]);
    first.show(&roots[1]);
    first.quit(&first.app(&roots[1]));
    drop(first);

    let run = user.launch(None, cx);
    assert_eq!(run.built(), [false, true]);
    let in_b = run.app(&roots[1]);
    run.command_in(in_b.window, RECENT_PROJECTS);
    let rows = run.recent_rows(&in_b).expect("the palette");
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(rows.iter().all(|row| row.ends_with("(open)")), "{rows:?}");
    // B is first, A — the one that waits — second.
    run.press(in_b.window, "down");
    run.press(in_b.window, "enter");
    assert_eq!(run.front_window(), Some(run.window_of(&roots[0])));
    assert_eq!(run.built(), [true, true]);
    assert_eq!(run.cx.read(|cx| cx.windows().len()), 2, "nothing twice");
}

/// UI-8, REL-3: the directory of a project that waits, opened again any way — Open Project…, from the
/// system, through a symbolic link — brings its window to the front, put together; no second set.
#[gpui_kit::test]
fn ui8_rel3_the_directory_of_a_project_that_waits_brings_its_window_to_the_front(
    cx: &mut TestAppContext,
) {
    let user = User::new();
    let projects = three();
    let roots = roots(&projects);
    write_set(&user, &[&roots[0], &roots[1], &roots[2]], &roots[1]);
    let run = user.launch(None, cx);

    // Open Project… and Recent Projects open a directory this way.
    run.cx.update(|cx| open_directory(roots[0].clone(), cx));
    run.settle();
    assert_eq!(run.front_window(), Some(run.window_of(&roots[0])));
    assert_eq!(run.built(), [true, true, false]);

    run.cx
        .update(|cx| open_from_system(vec![file_url(&roots[2])], cx));
    run.settle();
    assert_eq!(run.front_window(), Some(run.window_of(&roots[2])));
    assert_eq!(run.built(), [true, true, true]);

    let links = tempfile::tempdir().unwrap();
    let link = links.path().join("b-link");
    std::os::unix::fs::symlink(&roots[1], &link).unwrap();
    run.cx.update(|cx| open_directory(link, cx));
    run.settle();
    assert_eq!(run.front_window(), Some(run.window_of(&roots[1])));
    assert_eq!(run.cx.read(|cx| cx.windows().len()), 3, "no second set");
    assert_eq!(run.roots(), roots);
}

/// UI-8, REL-3: the titles of the windows tell namesakes apart, the projects that wait among them.
#[gpui_kit::test]
fn ui8_rel3_namesakes_are_told_apart_also_while_they_wait(cx: &mut TestAppContext) {
    let user = User::new();
    let place = tempfile::tempdir().unwrap();
    let base = place.path().canonicalize().unwrap();
    let roots: Vec<PathBuf> = ["x/app", "y/app", "lib"]
        .iter()
        .map(|path| base.join(path))
        .collect();
    for root in &roots {
        std::fs::create_dir_all(root).unwrap();
        std::fs::write(root.join("f.ts"), "let a;\n").unwrap();
    }
    write_set(&user, &[&roots[0], &roots[1], &roots[2]], &roots[2]);
    let run = user.launch(None, cx);
    assert_eq!(run.built(), [false, false, true]);
    let titles: Vec<String> = roots
        .iter()
        .map(|root| run.title(run.window_of(root)))
        .collect();
    assert_eq!(titles, ["app — x", "app — y", "lib"]);

    run.update(run.window_of(&roots[1]), webcyclone_app::close_project);
    run.settle();
    assert_eq!(
        run.title(run.window_of(&roots[0])),
        "app",
        "no namesake now"
    );
}

/// UI-8, ED-5, REL-3: Cmd+Q asks once about the documents of the projects that are put together; the ones
/// that wait have none. The set stays as it was when the application quit.
#[gpui_kit::test]
fn ui8_rel3_quitting_asks_about_the_projects_that_are_put_together(cx: &mut TestAppContext) {
    let user = User::new();
    let projects = three();
    let roots = roots(&projects);
    user.write_settings("[editor]\nautosave = false\n");
    write_set(&user, &[&roots[0], &roots[1]], &roots[1]);
    let run = user.launch(None, cx);
    let in_b = run.app(&roots[1]);
    run.update(in_b.window, |window, cx| window.input("x", cx));
    run.settle();
    run.command_in(in_b.window, QUIT);
    let question = run.update(in_b.window, |window, _| {
        let question = window.try_find(QUIT_QUESTION_ID)?;
        Some(question.label().unwrap_or_default().to_owned())
    });
    assert_eq!(question.as_deref(), Some("f.ts"), "one question, B only");
    assert_eq!(run.quits.get(), 0, "it waits for the answer");
    assert_eq!(
        run.built(),
        [false, true],
        "the one that waits is not put together"
    );
}

/// UI-8, REL-3: the directories the system sends at the start are named directories: the set opens, they
/// open in front of it, and no window without a project shows even for a moment; a file the system sends is
/// not opened, and the project in front says so.
#[gpui_kit::test]
fn ui8_rel3_the_directories_of_the_system_at_the_start_open_in_front_of_the_set(
    cx: &mut TestAppContext,
) {
    let user = User::new();
    let projects = three();
    let roots = roots(&projects);
    write_set(&user, &[&roots[0], &roots[1]], &roots[1]);
    let urls = vec![file_url(&roots[2])];
    let run = user.launch_with(None, urls, cx);
    assert_eq!(run.roots(), roots);
    assert_eq!(run.built(), [false, false, true], "the named one in front");
    assert_eq!(run.front_window(), Some(run.window_of(&roots[2])));
    assert_eq!(run.welcome(), None);
    assert_eq!(*run.closed.borrow(), [], "not even for a moment");
    drop(run);

    // The one named by the command line and by the system: both put together, the system's in front.
    let both = user.launch_with(Some(&roots[0]), vec![file_url(&roots[2])], cx);
    assert_eq!(both.roots(), roots);
    assert_eq!(both.built(), [true, false, true]);
    assert_eq!(both.front_window(), Some(both.window_of(&roots[2])));
    drop(both);

    let file = roots[0].join("f.ts");
    let run = user.launch_with(None, vec![file_url(&file)], cx);
    assert_eq!(run.welcome(), None, "the set opens");
    let in_front = run.front_window().expect("a project in front");
    let messages = run.messages(in_front);
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(
        messages[0].contains("opens a directory as a project"),
        "{messages:?}"
    );
}

/// UI-8, REL-3: a project opened by a command, from Recent Projects or by the system opens where it was and
/// as it was left when it was closed.
#[gpui_kit::test]
fn ui8_rel3_a_project_opened_any_way_is_as_it_was_left(cx: &mut TestAppContext) {
    let user = User::new();
    let projects = three();
    let roots = roots(&projects);
    let first = user.launch(Some(&roots[0]), cx);
    for root in &roots[1..] {
        first.open_project(&user, root);
    }
    for (line, root) in roots.iter().enumerate() {
        let app = first.app(root);
        first.open(&app, "f.ts", line as i64, 1);
    }
    first.cx.simulate_window_resize(
        first.app(&roots[2]).window,
        gpui_kit::size(gpui_kit::px(1100.), gpui_kit::px(640.)),
    );
    first.settle();
    let bounds = first.bounds(first.app(&roots[2]).window);
    for root in roots.iter().rev() {
        first.update(first.window_of(root), webcyclone_app::close_project);
        first.settle();
    }
    first.quit_without_project();
    drop(first);

    let run = user.launch(None, cx);
    assert!(run.welcome().is_some(), "the set is empty");
    // The system sends one, Open Project… and Recent Projects open the others by their directory.
    run.cx
        .update(|cx| open_from_system(vec![file_url(&roots[2])], cx));
    run.settle();
    run.cx.update(|cx| open_directory(roots[1].clone(), cx));
    run.settle();
    for (line, root) in roots.iter().enumerate().skip(1) {
        let app = run.app(root);
        let caret = ("f.ts".to_owned(), Position::new(line as u32, 1));
        assert_eq!(run.carets(&app), [caret], "{}", root.display());
    }
    assert_eq!(run.bounds(run.app(&roots[2]).window), bounds);
}

/// UI-8, REL-3: the projects the start opens again do not change the order of the recent projects; the ones
/// the user opens do, also the directory named at the start.
#[gpui_kit::test]
fn ui8_rel3_the_projects_opened_again_do_not_change_the_recent_ones(cx: &mut TestAppContext) {
    let user = User::new();
    let projects = three();
    let roots = roots(&projects);
    let d = Project::new(&[("f.ts", "let d;\n")]);
    let first = user.launch(Some(&roots[0]), cx);
    first.open_project(&user, &roots[1]);
    first.open_project(&user, &roots[2]);
    first.settle();
    assert_eq!(
        recent(&user),
        [roots[2].clone(), roots[1].clone(), roots[0].clone()]
    );
    // A in front when the user quits.
    first.show(&roots[0]);
    first.quit(&first.app(&roots[0]));
    drop(first);

    let run = user.launch(None, cx);
    assert_eq!(run.built(), [true, false, false]);
    run.show(&roots[1]);
    assert_eq!(
        recent(&user),
        [roots[2].clone(), roots[1].clone(), roots[0].clone()],
        "opened again, not by the user"
    );
    run.open_project(&user, &d.root);
    assert_eq!(
        recent(&user),
        [
            d.root.clone(),
            roots[2].clone(),
            roots[1].clone(),
            roots[0].clone()
        ]
    );
    run.quit(&run.app(&roots[0]));
    drop(run);

    let named = user.launch(Some(&roots[0]), cx);
    named.settle();
    assert_eq!(
        recent(&user)[0],
        roots[0],
        "the directory of the command line is opened by the user"
    );
}

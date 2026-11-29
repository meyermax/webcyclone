//! REL-3, UI-8: the projects, their order, the one in front, the tabs with their carets and scrolls, the
//! current tab, the tool windows and their sizes, the place of the window; the projects behind the one in
//! front are put together when they are looked at; quitting and closing.

use std::path::PathBuf;

use gpui_kit::{TestAppContext, WindowBounds, point, px, size};
use webcyclone_core::api::{text::Position, tool_windows::Location};
use webcyclone_editor::TOGGLE_PROBLEMS;
use webcyclone_ui::STRETCH_TOOL_WINDOW;

use crate::support::{Project, Run, User, lines};

/// The first run of the user: A from the command line, then B opened in it; in A two files, the second
/// one in front with its caret and scroll, Problems shown and stretched, the window smaller; in B one file.
/// B is in front when the user quits.
fn first_run(user: &User, a: &Project, b: &Project, cx: &TestAppContext) -> Run {
    let run = user.launch(Some(&a.root), cx);
    let in_b = run.open_project(user, &b.root);
    let in_a = run.app(&a.root);
    run.open(&in_a, "src/one.ts", 2, 4);
    run.open(&in_a, "src/long.ts", 40, 3);
    run.scroll(&in_a, "src/long.ts", -300.);
    run.execute(&in_a, TOGGLE_PROBLEMS, Vec::new());
    run.execute(&in_a, STRETCH_TOOL_WINDOW, Vec::new());
    run.cx
        .simulate_window_resize(in_a.window, size(px(1200.), px(700.)));
    run.open(&in_b, "b.ts", 1, 1);
    run.show(&b.root);
    run
}

fn projects_a_and_b() -> (Project, Project) {
    let long = lines(200);
    let a = Project::new(&[
        ("src/one.ts", "let one = 1;\nlet two = 2;\nlet three = 3;\n"),
        ("src/long.ts", long.as_str()),
    ]);
    let b = Project::new(&[("b.ts", "let b = 1;\nlet bb = 2;\n")]);
    (a, b)
}

/// REL-3, UI-8: after quitting, a start without a directory opens the same projects in the same order, the
/// one that was in front in front and put together; the other one waits for the user, who sees its name;
/// shown, it is put together with its tabs. In each project the tabs are the same, with the carets and the
/// scroll where they were, the same one is current, the tool windows are the same and as big, and the
/// window is where it was and as big.
#[gpui_kit::test]
fn rel3_ui8_two_projects_open_again_as_they_were_left(cx: &mut TestAppContext) {
    let user = User::new();
    let (a, b) = projects_a_and_b();
    let first = first_run(&user, &a, &b, cx);
    let in_a = first.app(&a.root);
    let (layout_a, carets_a) = (first.layout(&in_a), first.carets(&in_a));
    let places_a = first.places(&in_a);
    let bounds_a = first.bounds(in_a.window);
    let in_b = first.app(&b.root);
    let (layout_b, carets_b) = (first.layout(&in_b), first.carets(&in_b));
    assert_eq!(layout_a, "[src/one.ts src/long.ts*!]");
    assert_eq!(first.active(), Some(b.root.clone()));
    let bottom = places_a
        .iter()
        .find(|place| place.location == Location::Bottom);
    let bottom = bottom.expect("Problems is shown");
    assert!(bottom.is_open);
    assert_eq!(bottom.front.as_deref(), Some("editor.problems"));
    first.quit(&in_b);
    drop((in_a, in_b));

    let second = user.launch(None, cx);
    assert_eq!(
        second.roots(),
        [a.root.clone(), b.root.clone()],
        "in the same order"
    );
    assert_eq!(
        second.built(),
        [false, true],
        "the one in front is put together, the other waits"
    );
    assert_eq!(second.active(), Some(b.root.clone()));
    let in_b = second.app(&b.root);
    assert_eq!(second.layout(&in_b), layout_b);
    assert_eq!(second.carets(&in_b), carets_b);
    assert_eq!(
        second.carets(&in_b),
        [("b.ts".to_owned(), Position::new(1, 1))]
    );
    let waiting = second.waiting(second.window_of(&a.root));
    assert_eq!(
        waiting.as_deref(),
        Some("The project opens when this window is in front")
    );

    second.show(&a.root);
    assert_eq!(second.built(), [true, true]);
    let in_a = second.app(&a.root);
    assert_eq!(second.waiting(in_a.window), None, "the project instead");
    assert_eq!(
        second.layout(&in_a),
        layout_a,
        "the same tabs, the same one current"
    );
    assert_eq!(second.carets(&in_a), carets_a);
    assert_eq!(
        second.carets(&in_a),
        [
            ("src/one.ts".to_owned(), Position::new(2, 4)),
            ("src/long.ts".to_owned(), Position::new(40, 3)),
        ]
    );
    assert_eq!(second.active_tab(&in_a).as_deref(), Some("src/long.ts"));
    assert_eq!(
        second.scroll_of(&in_a, "src/long.ts"),
        point(px(0.), px(-300.))
    );
    assert_eq!(
        second.places(&in_a),
        places_a,
        "the tool windows, shown and as big"
    );
    assert_eq!(
        second.bounds(in_a.window),
        bounds_a,
        "where it was and as big"
    );
    let WindowBounds::Windowed(bounds) = bounds_a else {
        panic!("a window");
    };
    assert_eq!(bounds.size, size(px(1200.), px(700.)));
    assert_eq!(second.messages(in_a.window), [""; 0]);
}

/// REL-3: three projects with the one in front in the middle; the two others wait, without a registry,
/// documents, a watcher or a server of their own: they have no parts at all until they are shown.
#[gpui_kit::test]
fn rel3_three_projects_open_again_and_only_the_one_in_front_is_put_together(
    cx: &mut TestAppContext,
) {
    let user = User::new();
    let projects = [1, 2, 3].map(|number| Project::new(&[("f.ts", &format!("let x{number};\n"))]));
    let first = user.launch(Some(&projects[0].root), cx);
    for project in &projects[1..] {
        first.open_project(&user, &project.root);
    }
    for (line, project) in projects.iter().enumerate() {
        let app = first.app(&project.root);
        first.open(&app, "f.ts", 0, line as i64 + 1);
    }
    first.show(&projects[1].root);
    first.quit(&first.app(&projects[2].root));

    let second = user.launch(None, cx);
    let roots: Vec<_> = projects
        .iter()
        .map(|project| project.root.clone())
        .collect();
    assert_eq!(second.roots(), roots);
    assert_eq!(second.built(), [false, true, false]);
    assert_eq!(second.active(), Some(roots[1].clone()));
    assert_eq!(
        second.cx.update(|cx| webcyclone_app::projects(cx).len()),
        1,
        "one set of parts"
    );
    let in_front = second.app(&roots[1]);
    assert_eq!(
        second.carets(&in_front),
        [("f.ts".to_owned(), Position::new(0, 2))]
    );

    for (index, root) in [(0, &roots[0]), (2, &roots[2])] {
        second.show(root);
        let app = second.app(root);
        assert_eq!(
            second.carets(&app),
            [("f.ts".to_owned(), Position::new(0, index + 1))]
        );
    }
    assert_eq!(second.built(), [true, true, true]);
}

/// REL-3: quitting while a project waits keeps how it was left: the next run has it the same, also its
/// tabs, which nobody has seen in between.
#[gpui_kit::test]
fn rel3_quitting_while_a_project_waits_keeps_how_it_was_left(cx: &mut TestAppContext) {
    let user = User::new();
    let (a, b) = projects_a_and_b();
    let first = first_run(&user, &a, &b, cx);
    let in_a = first.app(&a.root);
    let (layout_a, carets_a, places_a) = (
        first.layout(&in_a),
        first.carets(&in_a),
        first.places(&in_a),
    );
    let bounds_a = first.bounds(in_a.window);
    first.quit(&first.app(&b.root));
    drop(in_a);

    let second = user.launch(None, cx);
    assert_eq!(second.built(), [false, true]);
    second.quit(&second.app(&b.root));

    let third = user.launch(None, cx);
    assert_eq!(third.built(), [false, true]);
    third.show(&a.root);
    let in_a = third.app(&a.root);
    assert_eq!(third.layout(&in_a), layout_a);
    assert_eq!(third.carets(&in_a), carets_a);
    assert_eq!(third.places(&in_a), places_a);
    assert_eq!(third.bounds(in_a.window), bounds_a);
    assert_eq!(
        third.scroll_of(&in_a, "src/long.ts"),
        point(px(0.), px(-300.))
    );
}

/// REL-3: the current tab is current again, also when it is not the last one.
#[gpui_kit::test]
fn rel3_the_tab_that_was_current_is_current_again(cx: &mut TestAppContext) {
    let user = User::new();
    let a = Project::new(&[
        ("a.ts", "let a;\n"),
        ("b.ts", "let b;\n"),
        ("c.ts", "let c;\n"),
    ]);
    let first = user.launch(Some(&a.root), cx);
    let in_a = first.app(&a.root);
    for path in ["a.ts", "b.ts", "c.ts", "a.ts"] {
        first.open(&in_a, path, 0, 2);
    }
    assert_eq!(first.layout(&in_a), "[a.ts*! b.ts c.ts]");
    first.quit(&in_a);

    let second = user.launch(None, cx);
    let in_a = second.app(&a.root);
    assert_eq!(second.layout(&in_a), "[a.ts*! b.ts c.ts]");
    assert_eq!(second.active_tab(&in_a).as_deref(), Some("a.ts"));
}

/// REL-3: once the application quits, what is open is what the next run opens: windows that close after
/// that change nothing.
#[gpui_kit::test]
fn rel3_what_closes_after_quitting_stays_in_the_set(cx: &mut TestAppContext) {
    let user = User::new();
    let (a, b) = projects_a_and_b();
    let first = first_run(&user, &a, &b, cx);
    first.quit(&first.app(&b.root));
    first.close(&a.root);
    first.close(&b.root);
    first.wait(5);

    let second = user.launch(None, cx);
    assert_eq!(second.roots(), [a.root.clone(), b.root.clone()]);
    assert_eq!(second.active(), Some(b.root.clone()));
}

/// REL-3: a tab that is not in front keeps its scroll while it is not drawn, and has it when it is.
#[gpui_kit::test]
fn rel3_a_tab_behind_another_keeps_its_scroll(cx: &mut TestAppContext) {
    let user = User::new();
    let long = lines(200);
    let a = Project::new(&[("long.ts", long.as_str()), ("short.ts", "let s;\n")]);
    let first = user.launch(Some(&a.root), cx);
    let in_a = first.app(&a.root);
    first.open(&in_a, "long.ts", 100, 0);
    first.scroll(&in_a, "long.ts", -500.);
    first.open(&in_a, "short.ts", 0, 0);
    first.quit(&in_a);

    let second = user.launch(None, cx);
    let in_a = second.app(&a.root);
    assert_eq!(second.layout(&in_a), "[long.ts short.ts*!]");
    let tabs = second.tabs(&in_a);
    assert_eq!(tabs[0].scroll, (0., -500.), "kept while it is not drawn");
    second.open(&in_a, "long.ts", 100, 0);
    assert_eq!(second.scroll_of(&in_a, "long.ts"), point(px(0.), px(-500.)));
}

/// REL-3: closing a project takes it out of the set; how it was left is kept, and opening it again in a
/// later run gives its tabs back.
#[gpui_kit::test]
fn rel3_a_closed_project_is_not_opened_again_and_keeps_how_it_was_left(cx: &mut TestAppContext) {
    let user = User::new();
    let (a, b) = projects_a_and_b();
    let first = first_run(&user, &a, &b, cx);
    let in_a = first.app(&a.root);
    let (layout_a, carets_a) = (first.layout(&in_a), first.carets(&in_a));
    drop(in_a);
    first.close(&a.root);
    assert_eq!(first.roots(), vec![b.root.clone()]);
    first.quit(&first.app(&b.root));

    let second = user.launch(None, cx);
    assert_eq!(
        second.roots(),
        vec![b.root.clone()],
        "the closed one is not opened"
    );
    let in_a = second.open_project(&user, &a.root);
    assert_eq!(second.layout(&in_a), layout_a, "as it was left");
    assert_eq!(second.carets(&in_a), carets_a);
}

/// REL-3: a crash keeps what was written last: what the user did meanwhile is in the file within the
/// interval of the writes, what came after the last write is not.
#[gpui_kit::test]
fn rel3_after_a_crash_the_last_written_is_opened(cx: &mut TestAppContext) {
    let user = User::new();
    let a = Project::new(&[("a.ts", "let a;\nlet b;\nlet c;\n"), ("b.ts", "let b;\n")]);
    let first = user.launch(Some(&a.root), cx);
    let in_a = first.app(&a.root);
    first.open(&in_a, "a.ts", 2, 1);
    first.wait(3);
    assert!(user.session().exists(), "written while it runs");
    first.open(&in_a, "b.ts", 0, 0);
    // The process ends without quitting: nothing more is written, and the lock of the set goes with it.
    drop(in_a);
    drop(first);

    let second = user.launch(None, cx);
    let in_a = second.app(&a.root);
    assert_eq!(second.layout(&in_a), "[a.ts*!]");
    assert_eq!(
        second.carets(&in_a),
        [("a.ts".to_owned(), Position::new(2, 1))]
    );
}

/// REL-3: a directory named at the start opens in front of the set, one more project behind which the set
/// waits; a named directory that is one of the set is that one, in front.
#[gpui_kit::test]
fn rel3_a_named_directory_opens_in_front_of_the_set(cx: &mut TestAppContext) {
    let user = User::new();
    let (a, b) = projects_a_and_b();
    let c = Project::new(&[("c.ts", "let c;\n")]);
    let first = first_run(&user, &a, &b, cx);
    first.quit(&first.app(&b.root));

    let second = user.launch(Some(&c.root), cx);
    let roots = [a.root.clone(), b.root.clone(), c.root.clone()];
    assert_eq!(second.roots(), roots);
    assert_eq!(second.built(), [false, false, true]);
    assert_eq!(second.active(), Some(c.root.clone()));
    second.quit(&second.app(&c.root));

    // A symbolic link to A names A.
    let links = tempfile::tempdir().unwrap();
    let link = links.path().join("a-link");
    std::os::unix::fs::symlink(&a.root, &link).unwrap();
    let third = user.launch(Some(&link), cx);
    assert_eq!(third.roots(), roots, "nothing opened twice");
    assert_eq!(third.built(), [true, false, false]);
    assert_eq!(third.active(), Some(a.root.clone()));
    let in_a = third.app(&a.root);
    assert_eq!(third.layout(&in_a), "[src/one.ts src/long.ts*!]");
}

/// REL-3, decision 11: with `app.reopen-projects` off in the settings of the user the start opens nothing of
/// the last run, but a project that is opened again is as it was left; the same setting in the settings of
/// a project does not count.
#[gpui_kit::test]
fn rel3_with_the_setting_off_only_a_project_opened_again_is_as_it_was_left(
    cx: &mut TestAppContext,
) {
    let user = User::new();
    let (a, b) = projects_a_and_b();
    let first = first_run(&user, &a, &b, cx);
    let in_a = first.app(&a.root);
    let layout_a = first.layout(&in_a);
    drop(in_a);
    first.quit(&first.app(&b.root));
    // A project says off: not for it to say.
    let in_project = a.root.join(".webcyclone");
    std::fs::create_dir_all(&in_project).unwrap();
    std::fs::write(
        in_project.join("settings.toml"),
        "[app]\nreopen-projects = false\n",
    )
    .unwrap();

    let second = user.launch(None, cx);
    assert_eq!(
        second.roots(),
        [a.root.clone(), b.root.clone()],
        "on for the user"
    );
    second.quit(&second.app(&b.root));

    user.write_settings("[app]\nreopen-projects = false\n");
    let third = user.launch(None, cx);
    assert_eq!(
        third.roots(),
        Vec::<PathBuf>::new(),
        "nothing of the last run"
    );
    assert!(third.welcome().is_some(), "the window without a project");
    third.quit_without_project();

    let fourth = user.launch(Some(&a.root), cx);
    assert_eq!(fourth.roots(), vec![a.root.clone()]);
    let in_a = fourth.app(&a.root);
    assert_eq!(fourth.layout(&in_a), layout_a, "the project as it was left");
    let in_b = fourth.open_project(&user, &b.root);
    assert_eq!(
        fourth.carets(&in_b),
        [("b.ts".to_owned(), Position::new(1, 1))]
    );
}

/// REL-3, UI-8: without a set and without a directory the start opens the window without a project, not the
/// current directory; the file is written when the application quits.
#[gpui_kit::test]
fn rel3_ui8_without_a_set_the_window_without_a_project_opens(cx: &mut TestAppContext) {
    let user = User::new();
    let run = user.launch(None, cx);
    assert_eq!(run.roots(), Vec::<PathBuf>::new());
    let welcome = run.welcome().expect("the window without a project");
    assert_eq!(run.cx.read(|cx| cx.windows()), [welcome]);
    assert!(
        !user.session().exists(),
        "nothing written before something changes"
    );
    run.quit_without_project();
    assert!(user.session().exists(), "written when it quits");
}

/// The window of a project that waits closes without a question, and its project leaves the set.
#[gpui_kit::test]
fn rel3_ui8_a_project_that_waits_closes_and_leaves_the_set(cx: &mut TestAppContext) {
    let user = User::new();
    let (a, b) = projects_a_and_b();
    let first = first_run(&user, &a, &b, cx);
    first.quit(&first.app(&b.root));

    let second = user.launch(None, cx);
    assert_eq!(second.built(), [false, true]);
    second.close(&a.root);
    assert_eq!(second.roots(), vec![b.root.clone()]);
    assert_eq!(second.quits.get(), 0, "the application goes on");
    assert_eq!(second.cx.read(|cx| cx.windows().len()), 1);
    second.quit(&second.app(&b.root));

    let third = user.launch(None, cx);
    assert_eq!(third.roots(), vec![b.root.clone()]);
    let in_a = third.open_project(&user, &a.root);
    assert_eq!(
        third.layout(&in_a),
        "[src/one.ts src/long.ts*!]",
        "as it was left"
    );
}

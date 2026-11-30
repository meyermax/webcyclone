//! REL-3, AR-4 (docs/decisions/0044): how a project was left is not replaced by less than that. While its
//! tabs are opened again, the set keeps the state they come from; a project that waits and whose directory
//! cannot be reached is not put together; a tab whose file the disk refuses to read stays in the set.

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    App, AppContext as _, TestAppContext, component::WindowExt as _, test::TestWindowExt as _,
};
use webcyclone_app::{Launching, QUIT, Reports, WAITING_RETRY_ID, launch_any, projects};
use webcyclone_core::Paths;

use crate::support::{Project, Run, User, startup_of};

/// The first run: `a.ts` and `b.ts` open in A, the caret in `b.ts`; the user quits.
fn first_run_of_a(user: &User, a: &Project, cx: &TestAppContext) {
    let first = user.launch(Some(&a.root), cx);
    let in_a = first.app(&a.root);
    first.open(&in_a, "a.ts", 1, 1);
    first.open(&in_a, "b.ts", 0, 2);
    first.quit(&in_a);
}

fn tabs_in_the_file(user: &User) -> usize {
    let text = std::fs::read_to_string(user.session()).unwrap();
    text.matches("[[project.tab]]").count()
}

/// The start without a directory, stepped by the executor until the project in front is there; its tabs
/// are still being read then.
fn started_until_the_project_is_there(user: &User, cx: &TestAppContext) -> Run {
    let cx = cx.new_app();
    let config = user.config().to_owned();
    let launching = Launching {
        project: None,
        from_the_system: Vec::new(),
        paths: Ok(Paths::new(&config)),
        opening: Rc::new(move |project| startup_of(&config, project)),
    };
    let quits = Rc::new(Cell::new(0));
    let counted = quits.clone();
    cx.update(|cx: &mut App| {
        let quit = move |_: &App| counted.set(counted.get() + 1);
        launch_any(launching, Reports::default(), quit, cx);
    });
    let mut steps = 0;
    while cx.update(|cx| projects(cx).is_empty()) {
        cx.executor().tick();
        steps += 1;
        assert!(steps < 100_000, "the project opens");
    }
    Run {
        cx,
        quits,
        closed: Rc::default(),
    }
}

/// REL-3: quitting right after the start, while the files of the tabs are still being read, keeps the tabs
/// in the set; so does the write every two seconds meanwhile.
#[gpui_kit::test]
fn rel3_quitting_while_the_tabs_are_read_again_keeps_them(cx: &mut TestAppContext) {
    let user = User::new();
    let a = Project::new(&[("a.ts", "let a = 1;\nlet aa = 2;\n"), ("b.ts", "let b;\n")]);
    first_run_of_a(&user, &a, cx);
    assert_eq!(tabs_in_the_file(&user), 2);

    let second = started_until_the_project_is_there(&user, cx);
    let in_a = second.cx.update(|cx| projects(cx).remove(0));
    assert!(second.tabs(&in_a).is_empty(), "the tabs are being read");
    let mut window = second.cx.clone();
    window
        .update_window(in_a.window, |_, window, cx| {
            let quit = webcyclone_ui::commands::RunCommand::new(QUIT);
            window.dispatch_action(Box::new(quit), cx);
        })
        .unwrap();
    second.settle();
    assert_eq!(second.quits.get(), 1);
    assert_eq!(tabs_in_the_file(&user), 2, "the tabs are kept");

    let third = user.launch(None, cx);
    let in_a = third.app(&a.root);
    let tabs: Vec<String> = third.tabs(&in_a).into_iter().map(|tab| tab.path).collect();
    assert_eq!(tabs, ["a.ts", "b.ts"]);
}

/// REL-3: Close Project right after the start keeps the tabs for when the project opens again. The project
/// closes as soon as it is there, step by step; on the executor of the tests its files are read before the
/// closing ends, so the race itself is pinned by the test of quitting, which takes the same state.
#[gpui_kit::test]
fn rel3_closing_while_the_tabs_are_read_again_keeps_them(cx: &mut TestAppContext) {
    let user = User::new();
    let a = Project::new(&[("a.ts", "let a = 1;\nlet aa = 2;\n"), ("b.ts", "let b;\n")]);
    first_run_of_a(&user, &a, cx);

    let second = started_until_the_project_is_there(&user, cx);
    let in_a = second.cx.update(|cx| projects(cx).remove(0));
    let mut window = second.cx.clone();
    window
        .update_window(in_a.window, |_, window, cx| {
            webcyclone_app::close_project(window, cx)
        })
        .unwrap();
    let mut steps = 0;
    while !second.roots().is_empty() {
        second.cx.executor().tick();
        steps += 1;
        assert!(steps < 100_000, "the project closes");
    }
    second.settle();
    let in_a = second.open_project(&user, &a.root);
    let tabs: Vec<String> = second.tabs(&in_a).into_iter().map(|tab| tab.path).collect();
    assert_eq!(tabs, ["a.ts", "b.ts"], "opened again as it was left");
}

/// REL-3: a project that waits, whose directory cannot be reached when the user looks at it (a disk that
/// is away), is not put together: its window says so and offers to try again, and the set keeps how it
/// was left. Once the directory is there, "Try Again" opens it with its tabs.
#[gpui_kit::test]
fn rel3_a_project_that_waits_whose_directory_is_away_keeps_how_it_was_left(
    cx: &mut TestAppContext,
) {
    let user = User::new();
    let a = Project::new(&[("a.ts", "let a;\n")]);
    let b = Project::new(&[("b.ts", "let b = 1;\nlet bb = 2;\n"), ("c.ts", "let c;\n")]);
    let first = user.launch(Some(&a.root), cx);
    let in_b = first.open_project(&user, &b.root);
    first.open(&in_b, "b.ts", 1, 1);
    first.open(&in_b, "c.ts", 0, 2);
    first.show(&a.root);
    first.quit(&first.app(&a.root));
    drop((first, in_b));
    assert_eq!(tabs_in_the_file(&user), 2);
    let away = b.root.with_extension("away");

    // The disk of B is away: B stays waiting, nothing is lost when the user quits.
    let second = user.launch(None, cx);
    assert_eq!(second.built(), [true, false]);
    std::fs::rename(&b.root, &away).unwrap();
    second.show(&b.root);
    second.wait(3);
    assert_eq!(second.built(), [true, false], "not put together");
    let line = second.waiting(second.window_of(&b.root)).unwrap();
    assert!(line.contains("cannot be reached"), "{line}");
    second.show(&a.root);
    second.quit(&second.app(&a.root));
    assert_eq!(tabs_in_the_file(&user), 2, "how B was left is kept");
    std::fs::rename(&away, &b.root).unwrap();

    // Away again when the user looks; it comes back: "Try Again" puts B together with its tabs.
    let third = user.launch(None, cx);
    assert_eq!(third.built(), [true, false]);
    std::fs::rename(&b.root, &away).unwrap();
    third.show(&b.root);
    let window = third.window_of(&b.root);
    assert!(third.waiting(window).unwrap().contains("cannot be reached"));
    std::fs::rename(&away, &b.root).unwrap();
    third.update(window, |window, cx| window.click(WAITING_RETRY_ID, cx));
    third.settle();
    let in_b = third.app(&b.root);
    let tabs: Vec<String> = third.tabs(&in_b).into_iter().map(|tab| tab.path).collect();
    assert_eq!(tabs, ["b.ts", "c.ts"]);
}

/// REL-3: a tab whose file the disk refuses to read is not opened, and it stays in the set for the next
/// run; a tab whose file is gone does not (decision 9 of the plan).
#[cfg(unix)]
#[gpui_kit::test]
fn rel3_a_tab_the_disk_refuses_to_read_stays_in_the_set(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    let user = User::new();
    let a = Project::new(&[("a.ts", "let a = 1;\nlet aa = 2;\n"), ("b.ts", "let b;\n")]);
    first_run_of_a(&user, &a, cx);
    let b = a.root.join("b.ts");
    let mode = |mode| std::fs::set_permissions(&b, std::fs::Permissions::from_mode(mode)).unwrap();
    mode(0o000);
    if std::fs::read(&b).is_ok() {
        mode(0o644);
        eprintln!("SKIPPED: the user of the test reads files without permission");
        return;
    }

    let second = user.launch(None, cx);
    let in_a = second.app(&a.root);
    let tabs: Vec<String> = second.tabs(&in_a).into_iter().map(|tab| tab.path).collect();
    assert_eq!(tabs, ["a.ts"], "the one that can be read");
    second.quit(&in_a);
    assert_eq!(tabs_in_the_file(&user), 2, "the other one is kept");
    mode(0o644);

    let third = user.launch(None, cx);
    let in_a = third.app(&a.root);
    let tabs: Vec<String> = third.tabs(&in_a).into_iter().map(|tab| tab.path).collect();
    assert_eq!(tabs, ["a.ts", "b.ts"]);
}

/// REL-3: a set that cannot be written is said once, and written again until it can be (docs/decisions/0044):
/// after a pause that grows from one look of two seconds to a minute while it fails (docs/decisions/0047).
#[gpui_kit::test]
fn rel3_a_set_that_cannot_be_written_is_said_once_and_written_again(cx: &mut TestAppContext) {
    let user = User::new();
    let a = Project::new(&[("a.ts", "let a;\n")]);
    // Something that is not a file takes the place of the file: nothing can be written there.
    let blocked = user.session();
    std::fs::create_dir_all(blocked.join("in the way")).unwrap();
    let run = user.launch(Some(&a.root), cx);
    let in_a = run.app(&a.root);
    run.open(&in_a, "a.ts", 0, 1);
    for _ in 0..4 {
        run.open(&in_a, "a.ts", 0, 2);
        run.wait(3);
    }
    let said = || {
        let messages = run.messages(in_a.window);
        let said = messages
            .iter()
            .filter(|message| message.contains("cannot be remembered"));
        said.count()
    };
    assert_eq!(said(), 1);
    // The user closes the card: the writes that fail after it do not bring it back.
    run.update(in_a.window, |window, cx| {
        for card in window.notifications(cx).iter() {
            card.update(cx, |card, cx| card.dismiss(window, cx));
        }
    });
    run.wait(1);
    assert_eq!(said(), 0, "closed");
    for _ in 0..3 {
        run.open(&in_a, "a.ts", 0, 3);
        run.wait(3);
    }
    assert_eq!(said(), 0, "said once");
    std::fs::remove_dir_all(&blocked).unwrap();
    // Within the longest pause: 30 looks of two seconds.
    for _ in 0..32 {
        run.wait(2);
        if blocked.is_file() {
            break;
        }
    }
    let text = std::fs::read_to_string(&blocked).expect("written once it can be");
    assert!(text.contains(a.root.to_str().unwrap()));
}

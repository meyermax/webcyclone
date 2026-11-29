//! UI-8, REL-3 (docs/decisions/0044): one WebCyclone keeps the set, and one directory is one project, by
//! whatever path it comes and whenever: also while the start still reads the set.

use std::{cell::Cell, path::PathBuf, rc::Rc};

use gpui_kit::{App, TestAppContext};
use webcyclone_app::{Launching, Reports, launch_any, open_from_system};
use webcyclone_core::Paths;

use crate::support::{Project, Run, User, file_url, startup_of};

/// UI-8, REL-3: while a WebCyclone runs, a second one of the same user (the binary from the terminal)
/// neither opens nor writes the set of the first: it opens the directory it is given, without one the
/// window without a project, and says why. Once the first one quits, the next start opens the set.
#[gpui_kit::test]
fn ui8_rel3_a_second_webcyclone_neither_opens_nor_writes_the_set_of_the_first(
    cx: &mut TestAppContext,
) {
    let user = User::new();
    let a = Project::new(&[("a.ts", "let a;\n")]);
    let b = Project::new(&[("b.ts", "let b;\n")]);
    let c = Project::new(&[("c.ts", "let c;\n")]);
    let first = user.launch(Some(&a.root), cx);
    first.open_project(&user, &b.root);
    first.wait(3);
    let set = std::fs::read_to_string(user.session()).unwrap();
    assert!(set.contains(b.root.to_str().unwrap()));

    let second = user.launch(Some(&c.root), cx);
    assert_eq!(
        second.roots(),
        std::slice::from_ref(&c.root),
        "only the named directory"
    );
    let in_c = second.app(&c.root);
    let messages = second.messages(in_c.window);
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("another WebCyclone"), "{messages:?}");
    second.wait(3);
    second.quit(&in_c);
    assert_eq!(
        std::fs::read_to_string(user.session()).unwrap(),
        set,
        "the set of the first one stays as it wrote it"
    );

    let third = user.launch(None, cx);
    assert!(third.roots().is_empty());
    assert!(third.welcome().is_some(), "the window without a project");

    first.quit(&first.app(&a.root));
    let fourth = user.launch(None, cx);
    assert_eq!(fourth.roots(), [a.root.clone(), b.root.clone()]);
    drop((second, third));
}

/// UI-8: one directory by two real paths — every file of the disk of the system of macOS is under
/// `/System/Volumes/Data` too, by a link that is not a symbolic one — is one project.
#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn ui8_one_directory_by_the_path_of_the_data_volume_is_one_project(cx: &mut TestAppContext) {
    let user = User::new();
    let a = Project::new(&[("a.ts", "let a;\n")]);
    let run = user.launch(Some(&a.root), cx);
    let other = PathBuf::from("/System/Volumes/Data").join(a.root.strip_prefix("/").unwrap());
    if !other.is_dir() {
        eprintln!("SKIPPED: no data volume at {}", other.display());
        return;
    }
    let opened = run.open_project(&user, &other);
    assert_eq!(opened.window, run.window_of(&a.root), "the open one");
    assert_eq!(
        run.roots(),
        std::slice::from_ref(&a.root),
        "one project of one directory"
    );
}

/// UI-8: a directory the system sends while the start still reads the set opens once, whichever of the two
/// is done first: the start finds it open, or the system finds the project of the set.
#[gpui_kit::test(iterations = 30)]
fn ui8_a_directory_from_the_system_while_the_start_reads_the_set_opens_once(
    cx: &mut TestAppContext,
) {
    let user = User::new();
    let a = Project::new(&[("a.ts", "let a;\n")]);
    let b = Project::new(&[("b.ts", "let b;\n")]);
    let first = user.launch(Some(&a.root), cx);
    let in_b = first.open_project(&user, &b.root);
    first.show(&b.root);
    first.quit(&in_b);
    drop(first);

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
    let url = file_url(&a.root);
    cx.update(|cx: &mut App| {
        let quit = move |_: &App| counted.set(counted.get() + 1);
        launch_any(launching, Reports::default(), quit, cx);
        // `open -a WebCyclone <a>` a moment after the start.
        open_from_system(vec![url], cx);
    });
    let second = Run {
        cx,
        quits,
        closed: Rc::default(),
    };
    second.settle();
    let roots = second.roots();
    let of_a = roots.iter().filter(|root| **root == a.root).count();
    assert_eq!(of_a, 1, "A is open once: {roots:?}");
    assert_eq!(roots.len(), 2, "{roots:?}");
}

/// UI-8: Open Project… while the system already asks for a directory asks no second time: the system would
/// open a second panel beside the first. Once answered, it asks again.
#[gpui_kit::test]
fn ui8_open_project_asks_for_one_directory_at_a_time(cx: &mut TestAppContext) {
    let user = User::new();
    let a = Project::new(&[("a.ts", "let a;\n")]);
    let run = user.launch(Some(&a.root), cx);
    let window = run.window_of(&a.root);
    run.command_in(window, webcyclone_app::OPEN_PROJECT);
    run.command_in(window, webcyclone_app::OPEN_PROJECT);
    assert!(run.cx.did_prompt_for_paths());
    run.cx.simulate_path_prompt_response(|_| None);
    run.settle();
    assert!(!run.cx.did_prompt_for_paths(), "one question, not two");
    run.command_in(window, webcyclone_app::OPEN_PROJECT);
    assert!(
        run.cx.did_prompt_for_paths(),
        "asked again after the answer"
    );
    run.cx.simulate_path_prompt_response(|_| None);
    run.settle();
}

//! UI-9 (docs/decisions/0048): the title bar the window draws itself, through AppKit. Three projects are tabs of
//! one window; the events of the mouse go into the queue of the application and the way of the events of the
//! system — the title bar and the tab bar of AppKit, then the view of GPUI:
//!
//! - a click on the button of the project opens the list of projects, Escape closes it;
//! - a double click on the empty title bar does what the system is set to do (`AppleActionOnDoubleClick`, the
//!   zoom by default): the frame changes, and a second double click gives it back;
//! - a click on a tab of the tab bar of the system shows its project: the tab bar lies over what the window
//!   draws and still takes its clicks;
//! - a drag of the empty title bar: what the window server does with it is printed, not judged — the
//!   events of the test move no pointer, and the window server moves the window after the pointer.
//!
//! One run of the application, a child process of the test, as the test of the restart.

use std::{
    path::PathBuf,
    process::{Command, exit},
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{App, AsyncApp};
use webcyclone_app::{
    Launching, Reports, Startup, active_project, gpui_application, launch_any, open_directory,
    project_list, projects,
};
use webcyclone_core::Paths;

use crate::{appkit, keys};

pub const TEST: &str = "ui9_the_title_bar_through_appkit";
/// The run of the application of this test.
pub const PHASE: &str = "title-bar";

const ROOT: &str = "WEBCYCLONE_TEST_TITLE_BAR_ROOT";

pub fn run() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let root = directory.path().canonicalize().expect("the directory");
    for name in ["alpha", "beta", "gamma"] {
        let project = root.join(name);
        std::fs::create_dir_all(&project).expect("the project");
        std::fs::write(project.join("main.ts"), "const one = 1;\n").expect("the file");
    }
    std::fs::create_dir_all(root.join("config")).expect("the configuration");
    let me = std::env::current_exe().expect("the test binary");
    let output = Command::new(me)
        .env(crate::restart::PHASE, PHASE)
        .env(ROOT, &root)
        .output()
        .expect("the run of the application");
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    print!("{text}");
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    let failures: Vec<&str> = text
        .lines()
        .filter_map(|line| line.strip_prefix("FAILED "))
        .collect();
    if !output.status.success() || !failures.is_empty() || !text.contains("DONE") {
        eprintln!(
            "{TEST}: {failures:#?}, the run ended with {}",
            output.status
        );
        exit(1);
    }
}

/// The run of the application.
pub fn phase() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(120));
        eprintln!("the run took more than two minutes");
        exit(1);
    });
    let root = PathBuf::from(std::env::var(ROOT).expect("the directory of the test"));
    let paths = Ok(Paths::new(root.join("config")));
    let launching = Launching {
        project: Some(root.join("alpha")),
        from_the_system: Vec::new(),
        paths: paths.clone(),
        opening: Rc::new(move |project| Startup {
            paths: paths.clone(),
            ..Startup::new(project)
        }),
    };
    gpui_application().run(move |cx| {
        launch_any(launching, Reports::default(), App::quit, cx);
        cx.spawn(async move |cx| {
            title_bar(&root, cx).await;
            println!("DONE");
            exit(0);
        })
        .detach();
    });
}

async fn wait(cx: &AsyncApp, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

async fn until(cx: &mut AsyncApp, what: &str, mut done: impl FnMut(&mut App) -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !cx.update(&mut done) {
        if Instant::now() > deadline {
            println!("FAILED {what}");
            return false;
        }
        wait(cx, 50).await;
    }
    true
}

fn front(cx: &mut AsyncApp) -> Option<gpui_kit::AnyWindowHandle> {
    cx.update(|cx| active_project(cx).map(|app| app.window))
}

fn list_is_open(cx: &mut AsyncApp) -> bool {
    let Some(window) = front(cx) else {
        return false;
    };
    cx.update(|cx| project_list(window.window_id(), cx).is_some())
}

async fn title_bar(root: &std::path::Path, cx: &mut AsyncApp) {
    if !until(cx, "alpha opens", |cx| !projects(cx).is_empty()).await {
        return;
    }
    for (name, count) in [("beta", 2), ("gamma", 3)] {
        let directory = root.join(name);
        cx.update(|cx| open_directory(directory, cx));
        until(cx, name, |cx| projects(cx).len() == count).await;
        wait(cx, 300).await;
    }
    until(cx, "three tabs", |_| appkit::tab_titles("alpha").len() == 3).await;
    appkit::activate();
    wait(cx, 800).await;
    // Another station may take the key window for a moment: the step is tried again.
    let key = appkit::key_window_title();
    println!("KEY WINDOW {key}");

    // The button of the project: in the title bar, after the buttons of the window.
    let mut opened = false;
    for _ in 0..3 {
        appkit::activate();
        appkit::click("gamma", (100., 16.), 1);
        wait(cx, 600).await;
        opened = list_is_open(cx);
        if opened {
            break;
        }
    }
    println!("BUTTON list open {opened}");
    if !opened {
        println!("FAILED a click on the button of the project opens no list");
    }
    appkit::press(&keys::stroke("escape").expect("escape"));
    wait(cx, 500).await;
    let closed = !list_is_open(cx);
    println!("ESCAPE list closed {closed}");
    if !closed {
        println!("FAILED Escape leaves the list open");
    }

    // A double click on the empty title bar: the zoom, and back.
    let before = appkit::frame("gamma");
    let mut zoomed = before;
    for _ in 0..3 {
        appkit::activate();
        appkit::click("gamma", (600., 16.), 2);
        wait(cx, 1500).await;
        zoomed = appkit::frame("gamma");
        if zoomed != before {
            break;
        }
    }
    appkit::activate();
    appkit::click("gamma", (600., 16.), 2);
    wait(cx, 1500).await;
    let back = appkit::frame("gamma");
    println!("DOUBLE CLICK {before:?} -> {zoomed:?} -> {back:?}");
    if zoomed == before || back != before {
        println!("FAILED a double click on the title bar does not zoom the window and back");
    }

    // A click on the first tab of the tab bar of the system, under the title bar. The tests of this binary
    // run side by side and take the key window from each other: the tab shown is asked of its group.
    let width = before.map_or(1440., |frame| frame.2);
    let mut in_front = String::new();
    for _ in 0..3 {
        appkit::activate();
        appkit::click("gamma", (width / 6., 32. + 18.), 1);
        wait(cx, 800).await;
        in_front = appkit::selected_tab("gamma");
        if in_front == "alpha" {
            break;
        }
    }
    println!("TAB in front {in_front}");
    if in_front != "alpha" {
        println!("FAILED a click on the tab of alpha leaves {in_front} in front");
    }

    // A drag of the empty title bar.
    let before = appkit::frame("alpha");
    appkit::drag("alpha", (600., 16.), (80., 40.));
    wait(cx, 800).await;
    let after = appkit::frame("alpha");
    println!("DRAG {before:?} -> {after:?}");
}

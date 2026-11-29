//! UI-8, REL-3: the projects are tabs of one window of the system, and a restart gives them back as they were:
//! in the order of the tab bar after the user dragged a tab, with the tab that was in front in front, in the
//! frame the user gave the window. The set of projects remembers a place for each project, and the tabs of one
//! window have one frame.
//!
//! Two runs of the application, each a child process of this test: `arrange` opens three projects as tabs,
//! moves the window, drags a tab to the front of the tab bar (`-[NSWindowTabGroup insertWindow:atIndex:]`,
//! what the tab bar does) and quits; `restore` starts without a directory, as from the Dock, and says what it
//! shows. Between them the test reads the file of the set of projects.

use std::{
    path::{Path, PathBuf},
    process::{Command, exit},
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{App, AppContext as _, AsyncApp};
use webcyclone_app::{
    Launching, Reports, Startup, active_project, gpui_application, launch_any, open_directory,
    project_windows, projects,
};
use webcyclone_core::{Paths, api::commands::Commands as _};

use crate::appkit;

/// The order of the tabs, the one in front, one window on the screen, only the one in front put together.
pub const TEST: &str = "ui8_rel3_the_tabs_keep_their_order_after_a_restart";
/// The frame of the window: the place of each tab in the set is the one of their window.
pub const FRAME_TEST: &str = "ui8_rel3_the_window_of_the_tabs_keeps_its_frame_after_a_restart";

/// The run of the application a child process is: `arrange` or `restore`.
pub const PHASE: &str = "WEBCYCLONE_TEST_RESTART_PHASE";
const ROOT: &str = "WEBCYCLONE_TEST_RESTART_ROOT";

/// The frame the window gets in `arrange`, as AppKit writes it.
const MOVED: (f64, f64, f64, f64) = (180., 140., 1100., 720.);

type Frame = (f64, f64, f64, f64);

/// `frame`: the test of the frame of the window, else the one of the order.
pub fn run(frame_test: bool) {
    let name = if frame_test { FRAME_TEST } else { TEST };
    let directory = tempfile::tempdir().expect("a temporary directory");
    let root = directory.path().canonicalize().expect("the directory");
    for name in ["alpha", "beta", "gamma"] {
        let project = root.join(name);
        std::fs::create_dir_all(&project).expect("the project");
        std::fs::write(project.join("main.ts"), "const one = 1;\n").expect("the file");
    }
    std::fs::create_dir_all(root.join("config")).expect("the configuration");
    let mut failures = Vec::new();

    let arranged = child("arrange", &root);
    let lines = |output: &[String], name: &str| -> Option<String> {
        let prefix = format!("{name} ");
        let line = output.iter().find(|line| line.starts_with(&prefix))?;
        Some(line[prefix.len()..].to_owned())
    };
    let order = lines(&arranged, "ORDER");
    if order.as_deref() != Some("gamma alpha beta") {
        failures.push(format!("the tab bar after the drag: {order:?}"));
    }
    let mut frame_failures = Vec::new();
    let moved = lines(&arranged, "FRAME").and_then(|frame| parse_frame(&frame));

    // What the file of the set says.
    let file = root.join("config").join("session.toml");
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let saved: toml::Table = text.parse().unwrap_or_default();
    let name_of = |value: &toml::Value| {
        let path = Path::new(value.as_str().unwrap_or_default());
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let open: Vec<String> = saved
        .get("open")
        .and_then(toml::Value::as_array)
        .map(|open| open.iter().map(name_of).collect())
        .unwrap_or_default();
    let active = saved.get("active").map(name_of);
    println!("SAVED open {open:?} active {active:?}");
    if open != ["gamma", "alpha", "beta"] || active.as_deref() != Some("beta") {
        failures.push(format!("the set remembers {open:?}, {active:?} in front"));
    }
    let projects = saved.get("project").and_then(toml::Value::as_array);
    let mut places = Vec::new();
    for project in projects.into_iter().flatten() {
        let root = project.get("root").map(name_of).unwrap_or_default();
        let window = project.get("window").and_then(toml::Value::as_table);
        let number = |key: &str| {
            let value = window.and_then(|window| window.get(key));
            value.and_then(|value| value.as_float().or(value.as_integer().map(|n| n as f64)))
        };
        let place = (number("x"), number("y"), number("width"), number("height"));
        println!("SAVED PLACE {root} {place:?}");
        places.push(place);
    }
    if places.len() != 3 || places.iter().any(|place| *place != places[0]) {
        frame_failures.push(format!(
            "the tabs of one window have places of their own: {places:?}"
        ));
    }

    let restored = child("restore", &root);
    let order = lines(&restored, "ORDER");
    if order.as_deref() != Some("gamma alpha beta") {
        failures.push(format!("the tab bar after the restart: {order:?}"));
    }
    let front = lines(&restored, "FRONT");
    if front.as_deref() != Some("beta") {
        failures.push(format!("in front after the restart: {front:?}"));
    }
    let frame = lines(&restored, "FRAME").and_then(|frame| parse_frame(&frame));
    let near = |a: Frame, b: Frame| {
        (a.0 - b.0).abs() < 2.
            && (a.1 - b.1).abs() < 2.
            && (a.2 - b.2).abs() < 2.
            && (a.3 - b.3).abs() < 2.
    };
    match (moved, frame) {
        (Some(moved), Some(frame)) if near(moved, frame) => {}
        other => frame_failures.push(format!(
            "the frame of the window, before and after: {other:?}"
        )),
    }
    let windows = lines(&restored, "WINDOWS");
    if windows.as_deref() != Some("1") {
        failures.push(format!(
            "windows of the projects on the screen after the restart: {windows:?}"
        ));
    }
    // Only the one in front is put together (REL-3): merging did not show the tabs one by one.
    let built = lines(&restored, "BUILT").unwrap_or_default();
    let built: Vec<&str> = built.split(' ').collect();
    if built != ["gamma=false", "alpha=false", "beta=true"] {
        failures.push(format!("put together after the restart: {built:?}"));
    }
    drop(directory);
    let failures = if frame_test { frame_failures } else { failures };
    if failures.is_empty() {
        println!("test {name}: ok");
        exit(0);
    }
    for failure in &failures {
        eprintln!("FAILED {failure}");
    }
    eprintln!("test {name} failed");
    exit(1);
}

fn parse_frame(text: &str) -> Option<Frame> {
    let numbers: Vec<f64> = text.split(' ').filter_map(|n| n.parse().ok()).collect();
    match numbers[..] {
        [x, y, width, height] => Some((x, y, width, height)),
        _ => None,
    }
}

/// Runs this test binary as one run of the application and returns what it said.
fn child(phase: &str, root: &Path) -> Vec<String> {
    let me = std::env::current_exe().expect("the test binary");
    let output = Command::new(me)
        .env(PHASE, phase)
        .env(ROOT, root)
        .output()
        .expect("the run of the application");
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    for line in text.lines() {
        println!("{phase}: {line}");
    }
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    if !output.status.success() {
        eprintln!("the run {phase} ended with {}", output.status);
        exit(1);
    }
    text.lines().map(str::to_owned).collect()
}

/// One run of the application, in a child process.
pub fn phase(phase: String) {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(120));
        eprintln!("the run took more than two minutes");
        exit(1);
    });
    let root = PathBuf::from(std::env::var(ROOT).expect("the directory of the test"));
    let paths = Ok(Paths::new(root.join("config")));
    let project = (phase == "arrange").then(|| root.join("alpha"));
    let launching = Launching {
        project,
        from_the_system: Vec::new(),
        paths: paths.clone(),
        opening: Rc::new(move |project| Startup {
            paths: paths.clone(),
            ..Startup::new(project)
        }),
    };
    gpui_application().run(move |cx| {
        launch_any(launching, Reports::default(), App::quit, cx);
        cx.spawn(async move |cx| match phase.as_str() {
            "arrange" => arrange(&root, cx).await,
            _ => restore(cx).await,
        })
        .detach();
    });
}

async fn wait(cx: &AsyncApp, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

async fn until(cx: &mut AsyncApp, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !cx.update(&mut done) {
        if Instant::now() > deadline {
            println!("TIMEOUT {what}");
            exit(1);
        }
        wait(cx, 50).await;
    }
}

fn frame_line(frame: Option<Frame>) -> String {
    frame.map_or("none".to_owned(), |(x, y, width, height)| {
        format!("{x} {y} {width} {height}")
    })
}

async fn arrange(root: &Path, cx: &mut AsyncApp) {
    until(cx, "alpha", |cx| !projects(cx).is_empty()).await;
    for (name, count) in [("beta", 2), ("gamma", 3)] {
        let directory = root.join(name);
        cx.update(|cx| open_directory(directory, cx));
        until(cx, name, |cx| projects(cx).len() == count).await;
        wait(cx, 300).await;
    }
    until(cx, "three tabs", |_| appkit::tab_titles("alpha").len() == 3).await;
    // Beta in front, and the user moves the window.
    let beta = cx.update(|cx| {
        let windows = project_windows(cx);
        let beta = windows.iter().find(|shown| shown.root.ends_with("beta"));
        beta.map(|shown| shown.window).expect("beta")
    });
    let _ = cx.update_window(beta, |_, window, _| window.activate_window());
    appkit::activate();
    wait(cx, 500).await;
    appkit::set_frame("beta", MOVED);
    wait(cx, 500).await;
    println!("FRAME {}", frame_line(appkit::frame("beta")));
    for name in ["alpha", "gamma"] {
        println!("FRAME OF {name} {}", frame_line(appkit::frame(name)));
    }
    // The user drags gamma to the front of the tab bar.
    appkit::move_tab("gamma", 0);
    wait(cx, 500).await;
    println!("ORDER {}", appkit::tab_titles("beta").join(" "));
    println!("WINDOWS {}", appkit::on_screen_windows());
    // The set is written every two seconds, and when quitting.
    wait(cx, 2500).await;
    let quit = cx.update(|cx| active_project(cx).expect("a project").runner);
    if let Err(error) = quit.execute("app.quit".into(), Vec::new()) {
        println!("REFUSED quit: {error}");
        exit(1);
    }
}

async fn restore(cx: &mut AsyncApp) {
    until(cx, "three projects", |cx| project_windows(cx).len() == 3).await;
    until(cx, "three tabs", |_| appkit::tab_titles("alpha").len() == 3).await;
    wait(cx, 1000).await;
    let front = cx.update(|cx| {
        let app = active_project(cx)?;
        cx.update_window(app.window, |_, window, _| window.window_title())
            .ok()
    });
    let front = front.unwrap_or_default();
    println!("FRONT {front}");
    println!("ORDER {}", appkit::tab_titles(&front).join(" "));
    println!("FRAME {}", frame_line(appkit::frame(&front)));
    println!("WINDOWS {}", appkit::on_screen_windows());
    let built: Vec<String> = cx.update(|cx| {
        project_windows(cx)
            .into_iter()
            .map(|shown| {
                let name = shown
                    .root
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                format!("{name}={}", shown.application.is_some())
            })
            .collect()
    });
    println!("BUILT {}", built.join(" "));
    exit(0);
}

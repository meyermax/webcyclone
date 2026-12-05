//! UI-8, REL-1: a project that is closed leaves nothing behind in the process: a hundred times "open a second
//! project, open a file in it, run the command of a third-party plugin, close it" and the memory the process
//! holds and the number of its threads do not grow. The projects are the real ones: the built-in plugins, the
//! watcher of the system, which has a thread of its own, and a global third-party plugin of TypeScript, which has
//! an instance of the engine in each project (PL-17, docs/decisions/0076).
//!
//! A binary of its own: it measures the memory of its process, which other tests would change.

use std::{cell::RefCell, path::Path, rc::Rc, sync::Arc, time::Duration};

use gpui_kit::TestAppContext;
use webcyclone_app::{Opened, PluginStartup, Startup, close_project, open_project, start};
use webcyclone_core::{Paths, api::commands::Argument};
use webcyclone_plugin_host::lifecycle::PluginState;

/// The tests of the application do not use the network.
struct NoNetwork;

impl webcyclone_core::Fetch for NoNetwork {
    fn fetch(&self, url: &str, _: &Path, _: &dyn Fn() -> bool) -> Result<(), String> {
        Err(format!(
            "the tests of the application do not download {url}"
        ))
    }
}

fn startup(project: &Path, config: &Path) -> Startup {
    Startup {
        paths: Ok(Paths::new(config)),
        fetch: Arc::new(NoNetwork),
        open_file: Rc::new(|_, _, _| {}),
        // The real one, as in `Startup::new`.
        watch_the_disk: true,
        plugins: PluginStartup {
            // Compiled once for the tests of a run.
            cache: Some(
                std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
                    .join("plugin-lifecycle-cache"),
            ),
            ..PluginStartup::default()
        },
        ..Startup::new(project.to_owned())
    }
}

/// The global plugin of the user: a command that writes a line with `console`.
fn write_plugin(config: &Path) {
    let plugin = Paths::new(config).plugins().join("acme.cycle");
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    std::fs::create_dir_all(plugin.join("strings")).unwrap();
    let manifest = "id = \"acme.cycle\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n\
                    implementation = \"ts\"\n[[command]]\nid = \"acme.cycle.go\"\ntitle-key = \"name\"\n";
    std::fs::write(plugin.join("plugin.toml"), manifest).unwrap();
    std::fs::write(plugin.join("strings/en.toml"), "name = \"Cycle\"\n").unwrap();
    let main = "const kept = new Array(10000).fill(\"x\");\n\
                export default { commandHandler: { run(): void { console.log(\"ran\", kept.length); } } };\n";
    std::fs::write(plugin.join("src/main.ts"), main).unwrap();
}

/// The resident memory of this process, in KiB, as `ps` says it.
fn resident() -> usize {
    let listed = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&listed.stdout);
    text.trim().parse().expect("a number of KiB")
}

/// The threads of this process.
fn threads() -> usize {
    #[cfg(target_os = "macos")]
    {
        let listed = std::process::Command::new("ps")
            .args(["-M", "-p", &std::process::id().to_string()])
            .output()
            .unwrap();
        // A line of names, then one line for each thread.
        String::from_utf8_lossy(&listed.stdout).lines().count() - 1
    }
    #[cfg(not(target_os = "macos"))]
    {
        std::fs::read_dir("/proc/self/task").map_or(0, Iterator::count)
    }
}

/// Lets everything run; the watcher of the system wakes tasks from its thread.
fn settle(cx: &TestAppContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(100));
        std::thread::sleep(Duration::from_millis(2));
    }
    cx.run_until_parked();
}

/// Opens the second project, a file in it, and closes it.
fn open_and_close(project: &Path, config: &Path, cx: &TestAppContext) {
    let task = cx.update(|cx| open_project(startup(project, config), cx));
    let opened = Rc::new(RefCell::new(None));
    let put = opened.clone();
    cx.update(|cx| {
        cx.spawn(async move |_| *put.borrow_mut() = Some(task.await))
            .detach();
    });
    settle(cx);
    let opened = opened
        .borrow_mut()
        .take()
        .expect("opened")
        .expect("it opens");
    let Opened::New(app) = opened else {
        panic!("the project was open already");
    };
    let arguments = vec![Argument::new("path", "src/main.ts")];
    app.runner
        .catalog()
        .run("editor.open-file", arguments, &Default::default())
        .expect("the file opens")
        .detach();
    settle(cx);
    // The first frame lets the plugin run; its command wakes it in this project.
    cx.update(|cx| {
        app.window
            .update(cx, |_, window, cx| window.simulate_next_frame(cx))
    })
    .expect("the window is open");
    settle(cx);
    let go = || {
        app.runner
            .catalog()
            .run("acme.cycle.go", Vec::new(), &Default::default())
            .expect("the command of the plugin")
            .detach();
    };
    go();
    let mut again = true;
    for _ in 0..2000 {
        let statuses = app.plugins.statuses();
        // The first command of the process makes the engine and the converter (review B, finding 4): in a debug
        // build with nothing compiled yet that takes longer than the 5 s of a command, and the call ends while the
        // plugin goes on loading. Then the command runs once more; the subject here is memory, not time.
        let stopped = statuses
            .iter()
            .any(|status| status.state == PluginState::Running && status.account.errors > 0);
        if stopped && again {
            again = false;
            go();
        }
        let ran = statuses.iter().any(|status| {
            status.state == PluginState::Running
                && app
                    .plugins
                    .console(&status.id, 10)
                    .is_some_and(|lines| !lines.is_empty())
        });
        if ran {
            break;
        }
        settle(cx);
    }
    let statuses = app.plugins.statuses();
    assert!(
        statuses.iter().any(|status| app
            .plugins
            .console(&status.id, 10)
            .is_some_and(|lines| lines.len() == 1)),
        "the plugin ran in the project: {statuses:?}"
    );
    let window = app.window;
    let (main_window, tabs) = (app.main_window.downgrade(), app.tabs.downgrade());
    drop(app);
    cx.update(|cx| window.update(cx, |_, window, cx| close_project(window, cx)))
        .expect("the window is open");
    settle(cx);
    let still_open = cx.update(|cx| cx.windows().contains(&window));
    assert!(!still_open, "the project is closed");
    let released = (main_window.upgrade().is_none(), tabs.upgrade().is_none());
    assert_eq!(
        released,
        (true, true),
        "the window and the tabs are let go of"
    );
}

#[gpui_kit::test]
fn ui8_rel1_a_hundred_projects_opened_and_closed_leave_no_memory_and_no_threads(
    cx: &mut TestAppContext,
) {
    let config = tempfile::tempdir().unwrap();
    let [first, second] = [(); 2].map(|()| {
        let project = tempfile::tempdir().unwrap();
        let file = project.path().join("src/main.ts");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "export const a = 1;\n").unwrap();
        project
    });
    write_plugin(config.path());
    cx.executor().allow_parking();
    let quits = Rc::new(std::cell::Cell::new(0));
    let counted = quits.clone();
    let quit = move |_: &gpui_kit::App| counted.set(counted.get() + 1);
    let app = cx.update(|cx| start(startup(first.path(), config.path()), quit, cx));
    let app = app.expect("the first project opens");
    settle(cx);

    // The first ones make what a process makes once: caches, the pools of threads.
    for _ in 0..10 {
        open_and_close(second.path(), config.path(), cx);
    }
    let (held, running) = (resident(), threads());
    for _ in 0..90 {
        open_and_close(second.path(), config.path(), cx);
    }
    let (held_after, running_after) = (resident(), threads());
    let grown = held_after.saturating_sub(held);
    println!("resident {held} → {held_after} KiB, threads {running} → {running_after}");
    // An open project holds about 800 KiB here: 90 that stay would be 70 MiB, a part of each one megabytes.
    assert!(
        grown < 4 * 1024,
        "90 more projects opened and closed: the process holds {grown} KiB more ({held} → {held_after})"
    );
    assert!(
        running_after <= running + 2,
        "threads: {running} → {running_after}"
    );
    assert_eq!(quits.get(), 0, "the first project stays");
    let windows = cx.update(|cx| cx.windows());
    assert_eq!(windows, [app.window]);
}

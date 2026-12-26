//! UI-8, REL-1 (docs/decisions/0164): a project that is closed leaves nothing behind in the process: a hundred times "open
//! a second project, open a file in it, run the command of a third-party plugin, close it" and the memory the process
//! holds and the number of its threads do not grow. The projects have the built-in plugins — also the languages, whose
//! servers are looked for —, the watcher of the system, which has a thread of its own, and a global third-party plugin of
//! TypeScript, which has an instance of the engine in each project (PL-17).
//!
//! A binary of its own: it measures the memory of its process, which other tests would change.

use std::{path::Path, sync::Arc, time::Duration};

use webcyclone_app::{
    program::{PluginStartup, Program, ProgramStartup},
    projects::projects_in_open_order,
};
use webcyclone_core::{UserPath, api::commands::Commands as _};
use webcyclone_plugin_host::lifecycle::PluginState;
use webcyclone_ui::projects::desk::{Desk, Directory, Making, Person};

/// What `/bin/ps` says of this process with these arguments: by its path, or a program that fails to start is a child of
/// this process for a moment (docs/decisions/0123).
fn ps(arguments: &[&str]) -> String {
    let listed = std::process::Command::new("/bin/ps")
        .args(arguments)
        .args(["-p", &std::process::id().to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&listed.stdout).into_owned()
}

/// The resident memory of this process, in KiB.
fn resident() -> usize {
    ps(&["-o", "rss="]).trim().parse().expect("a number of KiB")
}

/// The threads of this process.
fn threads() -> usize {
    #[cfg(target_os = "macos")]
    {
        // A line of names, then one line for each thread.
        ps(&["-M"]).lines().count() - 1
    }
    #[cfg(not(target_os = "macos"))]
    {
        std::fs::read_dir("/proc/self/task").map_or(0, Iterator::count)
    }
}

/// The global plugin of the person: a command that writes a line with `console`.
fn write_plugin(plugins: &Path) {
    let plugin = plugins.join("acme.cycle");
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

/// Opens the second project, a file in it, runs the command of the plugin there, and closes the project.
fn open_and_close(desk: &mut Desk, second: &Directory) {
    desk.open(second.root());
    desk.open_file("src/main.ts");
    let app = {
        let open = projects_in_open_order(&desk.front().rt.state).into_iter();
        let mut second = open.filter(|app| app.root == second.root());
        second.next().expect("the project with its plugins")
    };
    let ran = |lines: usize| {
        let lines_of = app.plugins.console("acme.cycle", 10);
        lines_of.is_some_and(|console| console.len() == lines)
    };
    desk.wait("the plugin may run", |_| {
        let mut statuses = app.plugins.statuses().into_iter();
        statuses.any(|status| status.state == PluginState::Registered)
    });
    let go = || app.runner.execute("acme.cycle.go".into(), Vec::new());
    go().expect("the command of the plugin");
    let mut again = true;
    desk.wait("the plugin ran", |_| {
        // The first command of the process makes the engine and the converter: with nothing compiled yet that takes
        // longer than the time of a command, which ends while the plugin goes on loading. Then it runs once more; the
        // subject here is memory, not time.
        let mut statuses = app.plugins.statuses().into_iter();
        let stopped = statuses
            .any(|status| status.state == PluginState::Running && status.account.errors > 0);
        if stopped && std::mem::take(&mut again) {
            go().expect("the command of the plugin");
        }
        ran(1)
    });
    let services = Arc::downgrade(&app.own);
    drop(app);
    desk.run("app.close-project");
    desk.wait("the project is closed", |desk| {
        desk.windows.len() == 1 && services.strong_count() == 0
    });
}

#[test]
fn rs3_ui8_rel1_a_hundred_projects_opened_and_closed_leave_no_memory_and_no_threads() {
    let person = Person::new();
    let [first, second] = ["first", "second"]
        .map(|name| Directory::new(name).file("src/main.ts", "export const a = 1;\n"));
    write_plugin(&person.paths().plugins());
    let behind = ProgramStartup {
        user: Some(person.paths()),
        plugins: PluginStartup {
            // Compiled once for the tests of a run.
            cache: Some(Path::new(env!("CARGO_TARGET_TMPDIR")).join("plugin-lifecycle-cache")),
            user_path: Some(UserPath::given("/usr/bin:/bin:/usr/sbin:/sbin")),
            ..PluginStartup::default()
        },
        control: None,
        runtime: None,
        secrets: None,
    };
    let making = Making {
        behind: Some(Box::new(move |main| Program::start(main, behind))),
        plugins: webcyclone_app::register_builtin_plugins,
        with_views: webcyclone_app::register_builtin_views,
        watches: true,
        ..Making::default()
    };
    let mut desk = Desk::start_as(&person, Some(first.root()), making);
    desk.wait("the first project", |desk| desk.built() == [true]);
    // The first ones make what a process makes once: caches, the pools of threads.
    for _ in 0..25 {
        open_and_close(&mut desk, &second);
    }
    // What a closed project leaves is there after each row of them. What the process makes once, and what the system brings
    // back into the memory after a sleep, is there after one row: the least of them counts.
    const ROWS: usize = 3;
    const PROJECTS: usize = 25;
    let running = threads();
    let mut held = vec![resident()];
    for _ in 0..ROWS {
        for _ in 0..PROJECTS {
            open_and_close(&mut desk, &second);
        }
        held.push(resident());
    }
    let rows = held.windows(2).map(|it| it[1].saturating_sub(it[0]));
    let grown = rows.min().expect("a row") * 90 / PROJECTS;
    // A thread of a pool ends a little after its work.
    let mut running_after = threads();
    for _ in 0..50 {
        if running_after <= running + 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
        running_after = threads();
    }
    println!("resident {held:?} KiB, threads {running} → {running_after}");
    // The limit of `main`, for 90 projects. What a closed project kept for half a minute (docs/decisions/0171) was 11 MiB
    // here.
    assert!(
        grown < 4 * 1024,
        "90 projects opened and closed hold {grown} KiB more at least: {held:?}"
    );
    assert!(
        running_after <= running + 2,
        "threads: {running} → {running_after}"
    );
    assert_eq!(desk.roots(), [first.root()]);
}

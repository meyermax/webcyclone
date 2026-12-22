//! UI-8, REL-1 (docs/decisions/0164): a project that is closed leaves nothing behind in the process: a hundred times "open
//! a second project, open a file in it, close it" and the memory the process holds and the number of its threads do not
//! grow. The projects have the built-in plugins and the watcher of the system, which has a thread of its own. (The
//! third-party plugin of the test of `main` comes with the host of plugins.)
//!
//! A binary of its own: it measures the memory of its process, which other tests would change.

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

/// Opens the second project, a file in it, and closes it.
fn open_and_close(desk: &mut Desk, second: &Directory) {
    desk.open(second.root());
    desk.open_file("src/main.ts");
    let project = desk.front().rt.state.project.as_ref().unwrap();
    let services = std::sync::Arc::downgrade(&project.own);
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
    let making = Making {
        plugins: webcyclone_app::register_builtin_plugins,
        with_views: webcyclone_app::register_builtin_views,
        watches: true,
        ..Making::default()
    };
    let mut desk = Desk::start_as(&person, Some(first.root()), making);
    desk.wait("the first project", |desk| desk.built() == [true]);
    // The first ones make what a process makes once: caches, the pools of threads.
    for _ in 0..10 {
        open_and_close(&mut desk, &second);
    }
    let (held, running) = (resident(), threads());
    for _ in 0..90 {
        open_and_close(&mut desk, &second);
    }
    let (held_after, running_after) = (resident(), threads());
    let grown = held_after.saturating_sub(held);
    println!("resident {held} → {held_after} KiB, threads {running} → {running_after}");
    assert!(
        grown < 8 * 1024,
        "90 more projects opened and closed: the process holds {grown} KiB more ({held} → {held_after})"
    );
    assert!(
        running_after <= running + 2,
        "threads: {running} → {running_after}"
    );
    assert_eq!(desk.roots(), [first.root()]);
}

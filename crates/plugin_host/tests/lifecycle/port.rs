//! Stage 6, step 2 (docs/decisions/0125): what the host knows of the port of a plugin to Rust before any version in
//! Rust runs — whether its folder has `rust/` — and the time of the code of a plugin, the measure of the threshold that
//! suggests a port (AG-17, docs/decisions/0124, decision 6); step 8 (docs/decisions/0128): the busiest ten seconds of
//! that time, which the threshold is compared with, and the signal when a plugin reaches it.

use std::{
    fs,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use webcyclone_core::api::plugins::PortState;

use super::*;

const ID: &str = "acme.port";

/// A plugin whose command `acme.port.spin` keeps its code running for 300 ms, whose `acme.port.wait` waits 600 ms
/// for a service without running any of its code, and whose `acme.port.busy` spins 300 ms and then waits 3 s.
fn spinning(global: &Path) {
    let manifest = format!(
        "{}[[command]]\nid = \"{ID}.spin\"\ntitle-key = \"go\"\n\
         [[command]]\nid = \"{ID}.wait\"\ntitle-key = \"go\"\n\
         [[command]]\nid = \"{ID}.busy\"\ntitle-key = \"go\"\n",
        command(ID)
    );
    let main = format!(
        "import {{ background, type Plugin }} from \"webcyclone:plugin\";\n\
         const spin = (ms: number): void => {{ const until = Date.now() + ms; while (Date.now() < until) {{}} }};\n\
         export default {{\n  commandHandler: {{\n    async run(command: string): Promise<void> {{\n      \
         if (command === \"{ID}.spin\") spin(300);\n      \
         if (command === \"{ID}.wait\") await background.sleep(600);\n      \
         if (command === \"{ID}.busy\") {{ spin(300); await background.sleep(3000); }}\n    }},\n  }},\n\
         }} satisfies Plugin;\n"
    );
    write_plugin(global, ID, &manifest, &main);
}

fn world() -> World {
    let world = World::with(Options {
        before: Box::new(|global, _| spinning(global)),
        ..Options::default()
    });
    world.wait_for(ID, Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    world
}

fn port(world: &World) -> PortState {
    world.status(ID, Origin::Global).unwrap().port
}

/// Waits until the host says `expected` of the port; else fails with what it says.
fn port_becomes(world: &World, expected: PortState, why: &str) {
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while port(world) != expected {
        assert!(
            std::time::Instant::now() < deadline,
            "{why}: the port is {:?}, not {expected:?}",
            port(world)
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Waits until the host has read the folder of the plugin again since `looks`.
fn looked_again(world: &World, looks: u64) {
    eventually(|| world.plugins.looks_at_folders() > looks);
}

/// AG-12: the state of the port the host gives is what the folder of the plugin says: `project` while it has the
/// directory `rust/`, `none` without it — also when `rust` is a file, or a link to a directory, through which nothing
/// of a plugin is read. No version in Rust runs before step 6, and none is said to.
#[test]
fn ag12_the_project_of_a_port_is_read_from_the_folder() {
    let world = world();
    let folder = world.global().join(ID);
    assert_eq!(port(&world), PortState::None);
    fs::create_dir_all(folder.join("rust/src")).unwrap();
    write(&folder.join("rust/src/lib.rs"), "// the port\n");
    port_becomes(&world, PortState::Project, "rust/ was made");
    fs::remove_dir_all(folder.join("rust")).unwrap();
    port_becomes(&world, PortState::None, "rust/ was removed");

    let looks = world.plugins.looks_at_folders();
    write(&folder.join("rust"), "a file, not a project\n");
    looked_again(&world, looks);
    assert_eq!(port(&world), PortState::None, "a file named rust");
    fs::remove_file(folder.join("rust")).unwrap();

    // The plugin works on as it did: the port is not its code.
    world.run(&format!("{ID}.go")).unwrap();

    // A link out of the folder is refused by the reader of a draft anyway (`plugin.outside`); it is no port either.
    let elsewhere = world.config.path().join("elsewhere");
    fs::create_dir_all(elsewhere.join("src")).unwrap();
    let looks = world.plugins.looks_at_folders();
    std::os::unix::fs::symlink(&elsewhere, folder.join("rust")).unwrap();
    looked_again(&world, looks);
    assert_eq!(port(&world), PortState::None, "a link to a directory");
}

/// AG-17: the account of a third-party plugin has the time its code ran: a command that runs its code for 300 ms
/// adds about that, one that waits 600 ms for a service adds far less than its own time, which the time of its
/// calls has whole. It is the plugin's in the project, every version of its code together: a reload keeps it.
#[test]
fn ag17_the_account_has_the_time_of_the_code_without_the_waits_for_services() {
    let world = world();
    let account = || world.status(ID, Origin::Global).unwrap().account;
    world.run(&format!("{ID}.go")).unwrap();
    let loaded = account();

    world.run(&format!("{ID}.wait")).unwrap();
    let waited = account();
    let total = waited.time - loaded.time;
    let code = waited.code_time - loaded.code_time;
    assert!(
        total >= Duration::from_millis(600),
        "the call waited: {total:?}"
    );
    assert!(
        code < total / 2,
        "a wait for a service is not the time of the code: {code:?} of {total:?}"
    );

    world.run(&format!("{ID}.spin")).unwrap();
    let spun = account();
    let code = spun.code_time - waited.code_time;
    // `Date.now()` of the plugin counts whole milliseconds of another clock: most of the 300 ms, not all of them.
    assert!(code >= Duration::from_millis(250), "the code ran: {code:?}");

    wait(world.plugins.reload(ID)).unwrap();
    world.run(&format!("{ID}.go")).unwrap();
    let reloaded = account();
    assert_eq!(reloaded.reloads, 1);
    assert!(
        reloaded.code_time >= spun.code_time,
        "the versions of its code add up: {:?} after {:?}",
        reloaded.code_time,
        spun.code_time
    );
}

/// AG-17 (docs/decisions/0128): the busiest ten seconds of the code of a plugin — what the threshold of a suggested
/// port is compared with — have the time its code ran, not the waits for services: 300 ms of a loop count, 600 ms of a
/// wait for a service hardly do; two loops a moment apart are in one window; it is never more than the time of the
/// code, and a reload keeps it.
#[test]
fn ag17_the_busiest_ten_seconds_have_the_code_and_not_the_waits() {
    let world = world();
    let account = || world.status(ID, Origin::Global).unwrap().account;
    world.run(&format!("{ID}.spin")).unwrap();
    let spun = account();
    assert!(
        spun.busiest_code_time >= Duration::from_millis(250),
        "the code ran: {:?}",
        spun.busiest_code_time
    );

    world.run(&format!("{ID}.wait")).unwrap();
    let waited = account();
    let added = waited.busiest_code_time - spun.busiest_code_time;
    assert!(
        added < Duration::from_millis(100),
        "a wait of 600 ms for a service is not the time of the code: {added:?}"
    );

    world.run(&format!("{ID}.spin")).unwrap();
    let twice = account();
    assert!(
        twice.busiest_code_time >= Duration::from_millis(500),
        "two loops within ten seconds: {:?}",
        twice.busiest_code_time
    );
    assert!(
        twice.busiest_code_time <= twice.code_time,
        "{:?} of {:?}",
        twice.busiest_code_time,
        twice.code_time
    );

    wait(world.plugins.reload(ID)).unwrap();
    world.run(&format!("{ID}.go")).unwrap();
    assert!(
        account().busiest_code_time >= twice.busiest_code_time,
        "the versions of its code share it"
    );
}

/// AG-17 (docs/decisions/0128): the ones who hear of the statuses hear when the busiest ten seconds of a plugin reach
/// the level the application set — in a call that has not ended, which no end of a call would tell — and not before
/// it, nor without a level.
#[test]
fn ag17_the_statuses_tell_when_the_code_of_a_plugin_reaches_the_level() {
    let world = world();
    world.run(&format!("{ID}.go")).unwrap();
    world.wait_for(ID, Origin::Global, |state| *state == PluginState::Running);
    let statuses = world.plugins.subscribe();
    let quiet = |why: &str| {
        std::thread::sleep(Duration::from_millis(200));
        assert!(statuses.try_recv().is_err(), "{why}: a signal");
    };
    while statuses.try_recv().is_ok() {}
    let busiest = || {
        world
            .status(ID, Origin::Global)
            .unwrap()
            .account
            .busiest_code_time
    };
    // In a thread: the call spins 300 ms and then waits 3 s, which the test does not wait for.
    let busy = |ended: Arc<AtomicBool>| {
        let call = world
            .test
            .calls
            .run_command(&format!("{ID}.busy"), Vec::new())
            .unwrap();
        std::thread::spawn(move || {
            let _ = wait(call);
            ended.store(true, Ordering::SeqCst);
        })
    };

    let first = Arc::new(AtomicBool::new(false));
    let running = busy(first.clone());
    eventually(|| busiest() >= Duration::from_millis(250));
    quiet("no level");

    world
        .plugins
        .tell_when_code_reaches(Some(Duration::from_millis(500)));
    let second = Arc::new(AtomicBool::new(false));
    let also = busy(second.clone());
    eventually(|| busiest() >= Duration::from_millis(500));
    assert!(
        wait(async { statuses.recv().await.is_ok() }),
        "the level is reached"
    );
    assert!(
        !second.load(Ordering::SeqCst),
        "told before the call that reached it ended"
    );
    quiet("told once");
    running.join().unwrap();
    also.join().unwrap();
    assert!(first.load(Ordering::SeqCst) && second.load(Ordering::SeqCst));
}

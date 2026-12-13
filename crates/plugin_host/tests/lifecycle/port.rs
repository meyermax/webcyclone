//! Stage 6, step 2 (docs/decisions/0125): what the host knows of the port of a plugin to Rust before any version in
//! Rust runs — whether its folder has `rust/` — and the time of the code of a plugin, the measure of the threshold that
//! suggests a port (AG-17, docs/decisions/0124, decision 6).

use std::{fs, time::Duration};

use webcyclone_core::api::plugins::PortState;

use super::*;

const ID: &str = "acme.port";

/// A plugin whose command `acme.port.spin` keeps its code running for 300 ms, and whose `acme.port.wait` waits 600 ms
/// for a service without running any of its code.
fn spinning(global: &Path) {
    let manifest = format!(
        "{}[[command]]\nid = \"{ID}.spin\"\ntitle-key = \"go\"\n\
         [[command]]\nid = \"{ID}.wait\"\ntitle-key = \"go\"\n",
        command(ID)
    );
    let main = format!(
        "import {{ background, type Plugin }} from \"webcyclone:plugin\";\n\
         const spin = (ms: number): void => {{ const until = Date.now() + ms; while (Date.now() < until) {{}} }};\n\
         export default {{\n  commandHandler: {{\n    async run(command: string): Promise<void> {{\n      \
         if (command === \"{ID}.spin\") spin(300);\n      \
         if (command === \"{ID}.wait\") await background.sleep(600);\n    }},\n  }},\n\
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

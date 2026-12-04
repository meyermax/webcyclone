//! The time from the write of the source of a third-party plugin to its new behaviour (PL-21, docs/decisions/0076):
//! the application in a real window with a global plugin of TypeScript in a folder of its own, measured from
//! inside the process. The window does not take the focus; run it with `-NSAppSleepDisabled YES` after the
//! arguments, else the system puts an inactive process to sleep (App Nap).
//!
//!   cargo run --release -p webcyclone-app --example plugin_reload -- <work directory> [edits] -NSAppSleepDisabled YES
//!
//! The work directory gets `config/` (the files of the user, `WEBCYCLONE_CONFIG_DIR` of a run) with the plugin
//! `acme.reload` and `project/`. The command of the plugin shows a notification with the number of its version.
//! The example wakes the plugin, then writes `src/main.ts` with the next number `edits` times (20 by default)
//! and runs the command every millisecond until the notification has the new number: from the write to that is
//! the time of one reload — the watcher of the folder, its pause, the converter of TypeScript, the engine.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui_kit::{App, AsyncApp};
use webcyclone_app::{Application, Startup, start};
use webcyclone_core::Paths;
use webcyclone_plugin_host::lifecycle::PluginState;

const ID: &str = "acme.reload";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: plugin_reload <work directory> [edits]";
    let work = PathBuf::from(
        args.first()
            .filter(|arg| !arg.starts_with('-'))
            .expect(usage),
    );
    let edits: usize = args
        .get(1)
        .filter(|arg| !arg.starts_with('-'))
        .map_or(20, |edits| edits.parse().expect(usage));
    let (config, project) = (work.join("config"), work.join("project"));
    std::fs::create_dir_all(&project).expect("the project");
    write_plugin(&Paths::new(&config).plugins().join(ID), 0);
    webcyclone_app::gpui_application().run(move |cx| {
        let startup = Startup {
            paths: Ok(Paths::new(&config)),
            ..Startup::new(project.clone())
        };
        let app = start(startup, App::quit, cx).expect("the project opens");
        let folder = Paths::new(&config).plugins().join(ID);
        cx.spawn(async move |cx| {
            measure(&app, &folder, edits, cx).await;
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

fn write_plugin(folder: &Path, version: usize) {
    std::fs::create_dir_all(folder.join("src")).expect("the folder of the plugin");
    std::fs::create_dir_all(folder.join("strings")).expect("the texts");
    let manifest = format!(
        "id = \"{ID}\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\nimplementation = \"ts\"\n\n\
         [[command]]\nid = \"{ID}.go\"\ntitle-key = \"go\"\n\n\
         [[notification]]\nid = \"{ID}.version\"\nseverity = \"information\"\ntext-key = \"version\"\n"
    );
    std::fs::write(folder.join("plugin.toml"), manifest).expect("plugin.toml");
    let strings =
        "name = \"Reload\"\ngo = \"Show the Version\"\nversion = \"Version %{version}\"\n";
    std::fs::write(folder.join("strings/en.toml"), strings).expect("the texts");
    write_source(folder, version);
}

fn write_source(folder: &Path, version: usize) {
    let main = format!(
        "import {{ notifications, type Plugin }} from \"webcyclone:plugin\";\n\n\
         export default {{\n  commandHandler: {{\n    run(): void {{\n      \
         notifications.show(\"{ID}.version\", [{{ name: \"version\", value: \"{version}\" }}]);\n    }},\n  }},\n\
         }} satisfies Plugin;\n"
    );
    std::fs::write(folder.join("src/main.ts"), main).expect("the source");
}

async fn pause(cx: &AsyncApp, millis: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(millis))
        .await;
}

/// Runs the command until the notification says `version`; how long it took.
async fn until_version(app: &Application, version: usize, cx: &AsyncApp) -> Duration {
    let started = Instant::now();
    let expected = format!("Version {version}");
    loop {
        let call = app
            .runner
            .catalog()
            .run(&format!("{ID}.go"), Vec::new(), &Default::default());
        if let Ok(call) = call {
            let _ = call.await;
        }
        let shown = app.services.notifications.shown("en");
        if shown.iter().any(|shown| shown.text == expected) {
            return started.elapsed();
        }
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "the version {version} did not come: {shown:?}, {:?}",
            app.plugins.statuses()
        );
        pause(cx, 1).await;
    }
}

async fn measure(app: &Application, folder: &Path, edits: usize, cx: &AsyncApp) {
    let started = Instant::now();
    while !app
        .plugins
        .statuses()
        .iter()
        .any(|status| status.state == PluginState::Registered)
    {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{:?}",
            app.plugins.statuses()
        );
        pause(cx, 1).await;
    }
    println!("registered after {:.1} ms", millis(started.elapsed()));
    // The window of an inactive process may draw no frame: the measure does not wait for one.
    app.plugins.first_frame();
    let first = until_version(app, 0, cx).await;
    println!(
        "first command (engine, converter, activation): {:.1} ms",
        millis(first)
    );
    let mut times = Vec::new();
    for version in 1..=edits {
        // Apart from the edit before, more than the pause of the watcher.
        pause(cx, 200).await;
        let written = Instant::now();
        write_source(folder, version);
        let found = until_version(app, version, cx).await;
        times.push(written.elapsed().max(found));
    }
    times.sort();
    let median = times[times.len() / 2];
    let p95 = times[(times.len() * 95 / 100).min(times.len() - 1)];
    let worst = times[times.len() - 1];
    println!(
        "reload, write to new behaviour, {} edits: median {:.1} ms, p95 {:.1} ms, worst {:.1} ms",
        times.len(),
        millis(median),
        millis(p95),
        millis(worst)
    );
    let reloads = app
        .plugins
        .statuses()
        .iter()
        .map(|status| status.account.reloads)
        .sum::<u64>();
    println!("reloads counted by the host: {reloads}");
}

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

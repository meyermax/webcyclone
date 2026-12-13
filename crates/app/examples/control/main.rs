//! The channel of the control API in a real window (step 3 of stage 5, docs/decisions/0093): the application with a
//! project and its socket, for the measures of the report — the idle process, `webcyclone ctl` against it, a real
//! client of MCP, two processes — and for the runs of an agent against it (review B and the acceptance of stage 5).
//! The window does not take the focus.
//!
//!   cargo run -p webcyclone-app --example control -- <work directory> [seconds]
//!
//! The work directory gets `config/` — the `WEBCYCLONE_CONFIG_DIR` of `ctl` — and `project/`. The example prints
//! `listening <socket>` once the server runs (`off` when `app.control-api = false` is in the settings there), and
//! quits after `seconds` (600 by default) or when its standard input ends.
//!
//! Each line of the standard input is what the person of the run does (`person.rs`): `allow <plugin|*>
//! <permission>…` — the person allows a plugin that asks for these permissions and nothing else, with the button
//! Allow of its question in the window; `trust` — the person trusts the project with the button of its question;
//! `allow-rust-compiler` — when WebCyclone asks for the compiler of Rust, the person allows its download
//! (`allowed the rust compiler`). The example says on its standard output `asks <plugin> <permissions>`,
//! then `allowed <plugin>`, or `waits <plugin> <permissions>` when the person leaves it waiting. `run <command>
//! [name=text]…` — the person runs a command, as from Find Action or a key (`ran <command>` or `not run <command>:
//! <error>`); `activate <tool window> <element>` — the person presses Enter on an element or a row of a tool window
//! (`activated <window> <element>` or `not activated …`): what a check of a run cannot do as an agent, whose calls
//! move no focus and open no file from the code of a plugin (docs/decisions/0102). `picture <file>` —
//! and `search <text|files|symbols|actions> <text>` — not the person's — write a frame of the window to a PNG file
//! and say what every source of a search finds (`found <source> <result>`, then `searched`), for the checks of a run.
//! `plugins run after <ms> ms` says when the code of third-party plugins of the project may run (PL-3).

mod person;

use std::{
    io::{BufRead as _, Write as _},
    path::PathBuf,
    time::Duration,
};

use gpui_kit::{AnyWindowHandle, App, AppContext as _, AsyncApp};
use webcyclone_app::{
    Startup,
    control::{self, ControlStartup},
    start,
};
use webcyclone_core::{
    Paths, SearchResults, SearchUpdate,
    api::{
        commands::Argument,
        search::{SearchKind, SearchOptions},
        tool_windows::ToolWindowEvent,
    },
};
use webcyclone_ui::commands::CommandRunner;

use person::{Answer, Person};

/// What the loop of the person hears.
enum Heard {
    /// A line of the standard input.
    Line(String),
    /// The statuses of the plugins of the project changed, or whether WebCyclone asks for the compiler of Rust.
    Plugins,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: control <work directory> [seconds]";
    let work = args
        .first()
        .filter(|arg| !arg.starts_with('-'))
        .expect(usage);
    let work = PathBuf::from(work);
    let seconds: u64 = args
        .get(1)
        .filter(|arg| !arg.starts_with('-'))
        .map_or(600, |seconds| seconds.parse().expect(usage));
    let (config, project) = (work.join("config"), work.join("project"));
    std::fs::create_dir_all(&project).expect("the project");
    std::fs::create_dir_all(&config).expect("the files of the user");
    let file = project.join("index.ts");
    if !file.exists() {
        std::fs::write(&file, "export const a = 1;\n").expect("a file");
    }
    // The lines of the standard input, and its end, which quits: a thread that waits in `read`, which wakes nothing.
    let (heard, hearing) = async_channel::unbounded::<Heard>();
    let (ended, input_ended) = async_channel::bounded::<()>(1);
    let lines = heard.clone();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if lines.try_send(Heard::Line(line)).is_err() {
                break;
            }
        }
        let _ = ended.try_send(());
    });
    webcyclone_app::gpui_application().run(move |cx| {
        let paths = Paths::new(&config);
        let mut startup = Startup {
            paths: Ok(paths.clone()),
            ..Startup::new(project.clone())
        };
        // Agent: Start Claude Code gives the session `webcyclone ctl` and the bridge of MCP of the running program
        // (AG-18, docs/decisions/0112); this program is not the command, `webcyclone` of the same build is.
        startup.plugins.agent.executable = webcyclone_of_this_build();
        let app = start(startup, App::quit, cx).expect("the project opens");
        // Nothing is drawn by hand: the code of third-party plugins waits for the first frame of the window (PL-3),
        // and a window the screen does not draw lets them run a second after it opens (docs/decisions/0104). The
        // window is drawn only for `picture`, and the core asks a tool window for its rows when it is drawn, as for
        // a person, who does not see a window that is not on the screen either.
        report_the_gate(&app.plugins, cx);
        let data = paths.data_dir().to_owned();
        let mut channel = ControlStartup::new(data, Some(paths.settings()), false);
        // As the product: the repository of the configuration comes with the server (docs/decisions/0094).
        channel.configuration = Some(paths.clone());
        let started = control::start(channel, cx);
        cx.spawn(async move |cx| {
            started.await;
            match cx.update(|cx| control::socket_path(cx)) {
                Some(socket) => println!("listening {}", socket.display()),
                None => println!("off"),
            }
            let _ = std::io::stdout().flush();
            let _ = input_ended.recv().await;
            cx.update(|cx| cx.quit());
        })
        .detach();
        // The person: the statuses of the plugins wake the loop as the lines do; nothing polls.
        let changes = app.plugins.subscribe();
        let asked = heard.clone();
        cx.background_executor()
            .spawn(async move {
                while changes.recv().await.is_ok() {
                    if heard.send(Heard::Plugins).await.is_err() {
                        return;
                    }
                }
            })
            .detach();
        let mut toolchain = app.rust_toolchain.subscribe();
        cx.background_executor()
            .spawn(async move {
                while toolchain.next().await.is_some() {
                    if asked.send(Heard::Plugins).await.is_err() {
                        return;
                    }
                }
            })
            .detach();
        let rust_toolchain = app.rust_toolchain.clone();
        let (plugins, runner, window) = (app.plugins.clone(), app.runner.clone(), app.window);
        let searches = app.services.search.clone();
        cx.spawn(async move |cx| {
            let mut person = Person::default();
            while let Ok(heard) = hearing.recv().await {
                match heard {
                    Heard::Line(line) if line.starts_with("picture ") => {
                        picture(window, line["picture ".len()..].trim(), cx).await;
                    }
                    Heard::Line(line) if line.starts_with("search ") => {
                        search(&searches, line["search ".len()..].trim()).await;
                    }
                    Heard::Line(line) if line.starts_with("run ") => {
                        run(&runner, line["run ".len()..].trim());
                    }
                    Heard::Line(line) if line.starts_with("activate ") => {
                        activate(&runner, line["activate ".len()..].trim());
                    }
                    Heard::Line(line) => {
                        if let Err(error) = person.hear(&line) {
                            println!("{error}");
                        }
                    }
                    Heard::Plugins => {}
                }
                if person.trusts_now() {
                    match person::press_trust(&runner, window, cx).await {
                        true => println!("trusted"),
                        false => println!("no question of trust"),
                    }
                }
                if person.allows_rust_compiler_now(rust_toolchain.is_asking()) {
                    match person::press_download_rust_compiler(&runner, window, cx).await {
                        true => println!("allowed the rust compiler"),
                        false => println!("no question of the rust compiler"),
                    }
                }
                for answer in person.look(&plugins.statuses()) {
                    match answer {
                        Answer::Allow { plugin, asked } => {
                            println!("asks {plugin} {}", asked.join(" "));
                            match person::press_allow(&runner, window, &plugin, cx).await {
                                true => println!("allowed {plugin}"),
                                false => println!("no question for {plugin}"),
                            }
                        }
                        Answer::Wait { plugin, asked } => {
                            println!("waits {plugin} {}", asked.join(" "))
                        }
                    }
                }
                let _ = std::io::stdout().flush();
            }
        })
        .detach();
        cx.spawn(async move |cx| {
            cx.background_executor()
                .timer(Duration::from_secs(seconds))
                .await;
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

/// The person runs a command, as from Find Action or a key: `<command> [name=text]…`. The command is started, not
/// waited for; what it did is read by the checks of the run.
fn run(runner: &CommandRunner, line: &str) {
    let mut words = line.split_whitespace();
    let command = words.next().unwrap_or_default();
    let arguments = words
        .filter_map(|word| word.split_once('='))
        .map(|(name, text)| Argument::new(name, text))
        .collect();
    match runner.execute_by_person(command.to_owned(), arguments) {
        Ok(()) => println!("ran {command}"),
        Err(error) => println!("not run {command}: {}: {}", error.code, error.message),
    }
}

/// The person presses Enter on an element or a row of a tool window: `<tool window> <element>`, the id of the
/// element to the end of the line. The same call the panel of the window makes for Enter and a double click.
fn activate(runner: &CommandRunner, line: &str) {
    let (window, element) = line.split_once(' ').unwrap_or((line, ""));
    let event = ToolWindowEvent::Activated(element.to_owned());
    match runner.calls().tool_window_event_by_person(window, event) {
        Ok(call) => {
            call.detach();
            println!("activated {window} {element}");
        }
        Err(error) => println!(
            "not activated {window} {element}: {}: {}",
            error.code, error.message
        ),
    }
}

/// Says `plugins run after <ms> ms` once the code of the plugins of the project may run: the first frame of the window
/// came, or the window was not on the screen for a second without one. Woken by the statuses of the plugins, which
/// change then; nothing polls.
/// `target/<profile>/webcyclone` next to `target/<profile>/examples/control`, when it is there.
fn webcyclone_of_this_build() -> Option<PathBuf> {
    let this = std::env::current_exe().ok()?;
    let binary = this.parent()?.parent()?.join("webcyclone");
    binary.is_file().then_some(binary)
}

fn report_the_gate(plugins: &webcyclone_plugin_host::lifecycle::ProjectPlugins, cx: &mut App) {
    let (plugins, began) = (plugins.clone(), std::time::Instant::now());
    let changes = plugins.subscribe();
    cx.spawn(async move |_| {
        while !plugins.gate_is_open() {
            if changes.recv().await.is_err() {
                return;
            }
        }
        println!("plugins run after {} ms", began.elapsed().as_millis());
        let _ = std::io::stdout().flush();
    })
    .detach();
}

/// A frame of the renderer of the window into a PNG file, without the focus and without the screen: the checks of a run
/// see the status bar and the tool windows. Says `picture <file>` or `no picture <file>: <why>`.
async fn picture(window: AnyWindowHandle, file: &str, cx: &mut AsyncApp) {
    for _ in 0..4 {
        cx.background_executor()
            .timer(Duration::from_millis(150))
            .await;
        let _ = cx.update(|cx| {
            cx.update_window(window, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })
        });
    }
    let frame = cx.update(|cx| cx.update_window(window, |_, window, _| window.render_to_image()));
    match frame {
        Ok(Ok(image)) => match image.save(file) {
            Ok(()) => println!("picture {file}"),
            Err(error) => println!("no picture {file}: {error}"),
        },
        Ok(Err(error)) | Err(error) => println!("no picture {file}: {error}"),
    }
}

/// Every result of a search as Search Everywhere or Find in Files starts it: `<kind> <text>`.
async fn search(searches: &SearchResults, line: &str) {
    let (kind, text) = line.split_once(' ').unwrap_or((line, ""));
    let kind = match kind {
        "text" => SearchKind::Text,
        "files" => SearchKind::Files,
        "symbols" => SearchKind::Symbols,
        "actions" => SearchKind::Actions,
        other => {
            println!("no search {other:?}: text, files, symbols or actions");
            return;
        }
    };
    let options = SearchOptions {
        directory: None,
        match_case: false,
        whole_word: false,
        regular_expression: false,
        files: Vec::new(),
    };
    match searches.start(kind, text, 100, &options) {
        Ok(mut run) => {
            while let Some(update) = run.next().await {
                match update {
                    SearchUpdate::Results {
                        results, source, ..
                    } => {
                        for result in results {
                            println!("found {source} {result:?}");
                        }
                    }
                    SearchUpdate::Ended { result, source } => {
                        println!("ended {source} {result:?}")
                    }
                }
            }
            println!("searched");
        }
        Err(error) => println!("no search: {error:?}"),
    }
}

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
//! Allow of its question in the window; `trust` — the person trusts the project with the button of its question. The example says on its standard output `asks <plugin> <permissions>`,
//! then `allowed <plugin>`, or `waits <plugin> <permissions>` when the person leaves it waiting. `picture <file>` —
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
    api::search::{SearchKind, SearchOptions},
};

use person::{Answer, Person};

/// What the loop of the person hears.
enum Heard {
    /// A line of the standard input.
    Line(String),
    /// The statuses of the plugins of the project changed.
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
        let startup = Startup {
            paths: Ok(paths.clone()),
            ..Startup::new(project.clone())
        };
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
        cx.background_executor()
            .spawn(async move {
                while changes.recv().await.is_ok() {
                    if heard.send(Heard::Plugins).await.is_err() {
                        return;
                    }
                }
            })
            .detach();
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

/// Says `plugins run after <ms> ms` once the code of the plugins of the project may run: the first frame of the window
/// came, or the window was not on the screen for a second without one. Woken by the statuses of the plugins, which
/// change then; nothing polls.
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

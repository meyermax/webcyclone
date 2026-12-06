//! What the methods of the control API that read cost the main thread, small and large, and the typing in the editor
//! while an agent reads without a pause (step 4 of stage 5, AR-4, docs/decisions/0096). The window does not take the
//! focus, its frames are drawn on purpose after each keystroke (`benchmark_without_focus`, docs/decisions/0083). Pass
//! `-NSAppSleepDisabled YES`, else the system puts the inactive process to sleep (App Nap).
//!
//!   cargo build --release -p webcyclone-app --example control_reading
//!   WEBCYCLONE_CONFIG_DIR=<work>/config target/release/examples/control_reading <work> <part> -NSAppSleepDisabled YES
//!
//! The work directory gets `config/` and `project/` with the files of the measure: a small file, a text of 15 MiB, one
//! of 30 MiB (the editor opens at most 32), a thousand small files, the file that is typed into, a global plugin that fills its console. The main
//! thread is the one of the product with a clock around each job the server sends it (`ControlStartup::main_thread`);
//! the agent is a thread of this process on the real socket, one request at a time.
//!
//! `<part>`: `methods` — each method 30 times on the small and on the large, the time of the main thread and of the
//! whole call; `typing` — 2000 keystrokes alone, then 2000 while the agent reads the five methods in a loop; `idle` —
//! the time of the processor of the process in 60 s of rest before the reads of `methods` and in 60 s after them.

use std::{
    io::{BufRead as _, BufReader, Write as _},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use gpui_kit::{App, AppContext as _};
use serde_json::{Value, json};
use webcyclone_app::{
    Application, Measurement, Scenario, Startup, benchmark_without_focus,
    control::{self, ControlStartup},
    start,
};
use webcyclone_control_api::server::{Gone, Job, MainThread};
use webcyclone_core::{
    Paths, TrustLevel,
    api::commands::Commands as _,
    api::{
        diagnostics::{Diagnostic, Diagnostics as _, Severity},
        text::{Position, Range},
    },
};

/// The jobs of the server, run on the main thread by a task of GPUI with a clock around each.
struct Timed(async_channel::Sender<Job<App>>);

impl MainThread<App> for Timed {
    fn post(&self, job: Job<App>) -> Result<(), Gone> {
        self.0.try_send(job).map_err(|_| Gone)
    }
}

/// The measure downloads nothing: the language server of TypeScript is not fetched, its absence is said once.
struct NoNetwork;

impl webcyclone_core::Fetch for NoNetwork {
    fn fetch(&self, url: &str, _file: &Path, _cancelled: &dyn Fn() -> bool) -> Result<(), String> {
        Err(self.refuses(url).unwrap_or_default())
    }

    fn refuses(&self, url: &str) -> Option<String> {
        Some(format!("the measure does not download {url}"))
    }
}

/// The times of the jobs of the main thread, in the order they ran.
type Times = Arc<Mutex<Vec<Duration>>>;

const MANY: usize = 1000;

fn main() {
    let mut args = Vec::new();
    let mut given = std::env::args().skip(1);
    while let Some(arg) = given.next() {
        if arg.starts_with("-NS") {
            given.next();
            continue;
        }
        args.push(arg);
    }
    let usage = "usage: control_reading <work> methods|typing|idle -NSAppSleepDisabled YES";
    let [work, part] = args.as_slice() else {
        panic!("{usage}");
    };
    let part = part.clone();
    assert!(
        ["methods", "typing", "idle"].contains(&part.as_str()),
        "{usage}"
    );
    let work = PathBuf::from(work);
    let (config, project) = (work.join("config"), work.join("project"));
    prepare(&config, &project);
    webcyclone_app::gpui_application().run(move |cx| {
        let paths = Paths::new(&config);
        let mut startup = Startup {
            paths: Ok(paths.clone()),
            ..Startup::new(project.clone())
        };
        startup.plugins.cache = Some(work.join("cache"));
        startup.fetch = Arc::new(NoNetwork);
        // The keychain of the person who runs the measure is never reached.
        startup.secrets = webcyclone_core::testing::secrets_in_memory();
        let app = start(startup, App::quit, cx).expect("the project opens");
        let times: Times = Arc::default();
        let (jobs, taken) = async_channel::unbounded::<Job<App>>();
        let clock = times.clone();
        cx.spawn(async move |cx| {
            while let Ok(job) = taken.recv().await {
                let started = Instant::now();
                cx.update(job);
                if let Ok(mut times) = clock.lock() {
                    times.push(started.elapsed());
                }
            }
        })
        .detach();
        let mut channel =
            ControlStartup::new(paths.data_dir().to_owned(), Some(paths.settings()), false);
        channel.main_thread = Some(Arc::new(Timed(jobs)));
        let started = control::start(channel, cx);
        cx.spawn(async move |cx| {
            started.await;
            // The name in the data directory may be a link to a shorter path: a socket path has at most 103 bytes.
            let socket = cx.update(|cx| control::socket_path(cx)).expect("the socket");
            let socket = std::fs::canonicalize(&socket).unwrap_or(socket);
            fill(&app, part != "typing", cx).await;
            match part.as_str() {
                "methods" => methods(socket, times, cx).await,
                "idle" => {
                    let before = rest(cx).await;
                    methods(socket, times, cx).await;
                    let after = rest(cx).await;
                    println!("rest of 60 s: processor {before:.2} s before the reads, {after:.2} s after them");
                }
                _ => typing(&app, socket, times, cx).await,
            }
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

/// The files of the measure, written once.
fn prepare(config: &Path, project: &Path) {
    let write = |path: PathBuf, text: &str| {
        if !path.exists() {
            std::fs::create_dir_all(path.parent().unwrap()).expect("a directory");
            std::fs::write(&path, text).expect("a file");
        }
    };
    let line = "const value = compute(\"мир 👋\", 42); // a line of the measure, 64 b\n";
    write(project.join("src/small.ts"), &line.repeat(100));
    write(project.join("src/typing.ts"), &line.repeat(5000));
    write(
        project.join("large.txt"),
        &line.repeat(15 * 1024 * 1024 / line.len()),
    );
    write(
        project.join("huge.txt"),
        // The editor opens a file of at most 32 MiB (`core::documents::disk::TEXT_LIMIT`).
        &line.repeat(30 * 1024 * 1024 / line.len()),
    );
    for file in 0..MANY {
        write(
            project.join(format!("many/f{file:04}.ts")),
            "export const a = 1;\n",
        );
    }
    // A plugin that fills its console: 1000 lines of a kilobyte, the 1 MiB an instance keeps.
    let plugin = config.join("plugins/acme.chatty");
    write(
        plugin.join("plugin.toml"),
        "id = \"acme.chatty\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\n\n[[command]]\nid = \"acme.chatty.go\"\ntitle-key = \"go\"\n",
    );
    write(
        plugin.join("strings/en.toml"),
        "name = \"Chatty\"\ngo = \"Fill the console\"\n",
    );
    write(
        plugin.join("src/main.ts"),
        "import { type Plugin } from \"webcyclone:plugin\";\n\
         export default { commandHandler: { run(): void {\n\
           for (let line = 0; line < 1000; line += 1) { console.log(`line ${line} `.padEnd(1000, \"x\")); }\n\
         } } } satisfies Plugin;\n",
    );
}

/// Opens the documents — the thousand small ones with `many` — publishes the diagnostics and fills the console of the plugin.
async fn fill(app: &Application, many: bool, cx: &mut gpui_kit::AsyncApp) {
    let open = |path: String, cx: &mut gpui_kit::AsyncApp| {
        let argument = webcyclone_core::api::commands::Argument::new("path", path.as_str());
        if let Err(error) = app
            .runner
            .execute("editor.open-file".into(), vec![argument])
        {
            eprintln!("open-file: {error:?}");
        }
        let _ = cx;
    };
    for path in ["src/small.ts", "large.txt", "huge.txt", "src/typing.ts"] {
        open(path.to_owned(), cx);
    }
    // A thousand tabs make every keystroke slow by themselves (about 50 ms, report of step 4): not for the typing.
    let many = if many { MANY } else { 0 };
    for file in 0..many {
        open(format!("many/f{file:04}.ts"), cx);
    }
    let store = app.documents.store().clone();
    wait("the documents open", cx, || {
        store.documents().len() == many + 4
    })
    .await;
    // A provider of diagnostics: 3 on the small file, 3 × 10 000 on three of the many.
    let mut plugin = webcyclone_core::testing::plugin(
        "measure",
        vec![webcyclone_core::testing::language_provider("measure.typescript").into()],
    );
    plugin.handlers = webcyclone_core::testing::handlers(|_| async { Ok(()) });
    app.registry
        .register(plugin, TrustLevel::BuiltIn)
        .expect("the provider");
    let diagnostic = |line: u32| Diagnostic {
        range: Range::new(Position::new(line, 6), Position::new(line, 11)),
        severity: Severity::Warning,
        message: "'value' is declared but its value is never read.".into(),
        code: Some("6133".into()),
        source: Some("ts".into()),
        tags: Vec::new(),
        related: Vec::new(),
    };
    let diagnostics = &app.services.diagnostics;
    let publish = |path: &str, count: u32| {
        let all = (0..count).map(diagnostic).collect();
        diagnostics
            .publish("measure.typescript".into(), path.into(), None, all)
            .expect("published");
    };
    publish("src/small.ts", 3);
    for file in 0..3 {
        publish(&format!("many/f{file:04}.ts"), 10_000);
    }
    let plugins = app.plugins.clone();
    wait("the plugin is registered", cx, || {
        plugins
            .statuses()
            .iter()
            .any(|status| status.id == "acme.chatty")
    })
    .await;
    plugins.first_frame();
    let _ = app.runner.execute("acme.chatty.go".into(), Vec::new());
    wait("the console is full", cx, || {
        plugins
            .console("acme.chatty", 1000)
            .is_some_and(|lines| lines.len() >= 1000)
    })
    .await;
}

/// How long a rest lasts.
const REST: Duration = Duration::from_secs(60);

/// The time of the processor this process used in a rest in which nothing is asked of it, as `ps` says it (to
/// 10 ms).
async fn rest(cx: &mut gpui_kit::AsyncApp) -> f64 {
    let used = || {
        let pid = std::process::id().to_string();
        let output = std::process::Command::new("/bin/ps")
            .args(["-o", "time=", "-p", &pid])
            .output()
            .expect("ps");
        let text = String::from_utf8_lossy(&output.stdout);
        let (minutes, seconds) = text.trim().split_once(':').unwrap_or(("0", "0"));
        minutes.parse::<f64>().unwrap_or_default() * 60.0
            + seconds.parse::<f64>().unwrap_or_default()
    };
    // Whatever the step before left settles first.
    cx.background_executor().timer(Duration::from_secs(5)).await;
    let before = used();
    cx.background_executor().timer(REST).await;
    let after = used();
    println!("  ps: {before:.2} s, then {after:.2} s");
    after - before
}

async fn wait(what: &str, cx: &mut gpui_kit::AsyncApp, done: impl Fn() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(
            started.elapsed() < Duration::from_secs(300),
            "not in time: {what}"
        );
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
    }
    println!("{what}: {} ms", started.elapsed().as_millis());
}

/// The calls of the measure: the method, its parameters on the small and on the large.
fn calls() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        ("documents.list", "1004 open", json!({})),
        ("documents.text", "small", json!({"path": "src/small.ts"})),
        ("documents.text", "15 MiB", json!({"path": "large.txt"})),
        (
            "documents.text",
            "30 MiB, refused",
            json!({"path": "huge.txt"}),
        ),
        ("diagnostics.list", "small", json!({"path": "src/small.ts"})),
        (
            "diagnostics.list",
            "30 000, limit 10 000",
            json!({"limit": 10000}),
        ),
        ("plugins.list", "all", json!({})),
        ("plugins.log", "built-in", json!({"plugin": "editor"})),
        (
            "plugins.log",
            "1000 lines, 1 MiB",
            json!({"plugin": "acme.chatty", "count": 1000}),
        ),
    ]
}

/// One request on the socket: the answer's size and whether it is an error.
fn request(
    stream: &mut BufReader<UnixStream>,
    id: u64,
    method: &str,
    params: &Value,
) -> (usize, bool) {
    let line =
        json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string() + "\n";
    stream
        .get_mut()
        .write_all(line.as_bytes())
        .expect("written");
    let mut answer = String::new();
    stream.read_line(&mut answer).expect("an answer");
    (answer.len(), answer.contains("\"error\""))
}

fn connect(socket: &Path) -> BufReader<UnixStream> {
    BufReader::new(UnixStream::connect(socket).expect("connects"))
}

fn summary(mut times: Vec<f64>) -> String {
    if times.is_empty() {
        return "none".to_owned();
    }
    times.sort_by(f64::total_cmp);
    let at = |percent: usize| times[(times.len() * percent).div_ceil(100) - 1];
    format!(
        "p50 {:.3}  p99 {:.3}  max {:.3} ms of {}",
        at(50),
        at(99),
        times[times.len() - 1],
        times.len()
    )
}

async fn methods(socket: PathBuf, times: Times, cx: &mut gpui_kit::AsyncApp) {
    let measured = cx
        .background_spawn(async move {
            let mut stream = connect(&socket);
            let mut lines = Vec::new();
            for (id, (method, size, params)) in calls().into_iter().enumerate() {
                let (mut main, mut whole) = (Vec::new(), Vec::new());
                let mut answer = (0, false);
                for round in 0..30 {
                    let before = times.lock().map(|times| times.len()).unwrap_or_default();
                    let started = Instant::now();
                    answer = request(&mut stream, (id * 100 + round) as u64, method, &params);
                    whole.push(started.elapsed().as_secs_f64() * 1e3);
                    let jobs = times
                        .lock()
                        .map(|times| times[before..].to_vec())
                        .unwrap_or_default();
                    main.push(jobs.iter().map(|time| time.as_secs_f64() * 1e3).sum());
                }
                lines.push(format!(
                    "{method} ({size}): answer {} bytes{}\n  main thread {}\n  whole call  {}",
                    answer.0,
                    if answer.1 { ", an error" } else { "" },
                    summary(main),
                    summary(whole)
                ));
            }
            lines
        })
        .await;
    for line in measured {
        println!("{line}");
    }
}

async fn typing(app: &Application, socket: PathBuf, times: Times, cx: &mut gpui_kit::AsyncApp) {
    for with_agent in [false, true] {
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let reader = with_agent.then(|| {
            let (stop, socket) = (stop.clone(), socket.clone());
            std::thread::spawn(move || {
                let mut stream = connect(&socket);
                let mut done = 0u64;
                let reads = [
                    ("documents.list", json!({})),
                    ("documents.text", json!({"path": "src/typing.ts"})),
                    ("diagnostics.list", json!({"limit": 10000})),
                    ("plugins.list", json!({})),
                    (
                        "plugins.log",
                        json!({"plugin": "acme.chatty", "count": 1000}),
                    ),
                ];
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    let (method, params) = &reads[done as usize % reads.len()];
                    request(&mut stream, done, method, params);
                    done += 1;
                }
                done
            })
        });
        let jobs_before = times.lock().map(|times| times.len()).unwrap_or_default();
        let (said, measurements) = async_channel::unbounded();
        let scenario: Scenario = "typing:2000:src/typing.ts".parse().expect("a scenario");
        cx.update(|cx| {
            benchmark_without_focus(
                app,
                scenario,
                move |measurement| {
                    let _ = said.try_send(measurement);
                },
                cx,
            )
        });
        let mut keystrokes = Vec::new();
        while let Ok(measurement) = measurements.recv().await {
            match measurement {
                Measurement::Keystroke(times) => keystrokes
                    .push((times.queued + times.handled + times.drawn).as_secs_f64() * 1e3),
                Measurement::Done | Measurement::Disturbed | Measurement::Failed(_) => {
                    println!("{measurement}");
                    break;
                }
                _ => {}
            }
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let reads = reader.map(|reader| reader.join().unwrap_or_default());
        let jobs: Vec<f64> = times
            .lock()
            .map(|times| {
                times[jobs_before..]
                    .iter()
                    .map(|time| time.as_secs_f64() * 1e3)
                    .collect()
            })
            .unwrap_or_default();
        println!(
            "typing {}: keystroke to its frame {}\n  calls of the agent meanwhile: {}; their jobs on the main thread {}",
            if with_agent {
                "while an agent reads"
            } else {
                "alone"
            },
            summary(keystrokes),
            reads.map_or("none".to_owned(), |reads| reads.to_string()),
            summary(jobs)
        );
    }
}

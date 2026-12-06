//! The repository of the configuration beside the real application (questions 3 and 5 of the probe): a window
//! that does not take the focus, the three examples of the SDK as global plugins, the directory of the settings
//! and the data directory in a work directory, the secrets in memory (the keychain is never reached).
//!
//!   app_probe <work directory> <separate|inside|merged> [-NSAppSleepDisabled YES]
//!
//! - separate: `<work>/settings` and `<work>/data`, the repository in `data/configuration.git` (recommended);
//! - inside: the same, the repository in `settings/.git` (the plan);
//! - merged: one directory, as with `WEBCYCLONE_CONFIG_DIR`: the repository in `settings/configuration.git`.
//!
//! What it prints, each line starting with `RESULT`:
//! 1. 100 runs of `git status` of the repository (`record_found` with nothing found): folders of plugins looked
//!    at again, reloads of woken plugins, readings of the settings — expected 0 each;
//! 2. 100 edits of a file of a plugin, each committed: looks and reloads — expected one look per edit, none for a
//!    commit;
//! 3. 20 changes of a setting and their rollbacks: readings of the settings — one per change of the file;
//! 4. the time of the main thread late at its 16 ms timer during all of it;
//! 5. 30 s idle after it: CPU time of the process, looks, reloads, readings;
//! 6. a plugin created and rolled back: registered, then gone; a freeze rolled back: a draft again; a narrowing
//!    of `plugin.toml` rolled back: the wider request is granted again without a question; a widening rolled back:
//!    the question goes.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use gpui_kit::{App, AsyncApp};
use webcyclone_app::{Application, Startup, start};
use webcyclone_core::{Paths, SecretService};
use webcyclone_plugin_host::lifecycle::{Origin, PluginState, PluginStatus};
use webcyclone_stage5_config_repo::{
    Actor, Git, Layout, Repository, Scope, Target, repository::write_file,
};

const EXAMPLES: [&str; 3] = ["acme.hello", "acme.todo", "acme.no-console"];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: app_probe <work directory> <separate|inside|merged>";
    let work = PathBuf::from(args.first().filter(|a| !a.starts_with('-')).expect(usage));
    let variant = args.get(1).cloned().expect(usage);
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).unwrap();
    let work = fs::canonicalize(&work).unwrap();
    let settings = work.join("settings");
    let data = match variant.as_str() {
        "merged" => settings.clone(),
        _ => work.join("data"),
    };
    let project = work.join("project");
    for dir in [&settings, &data, &project] {
        fs::create_dir_all(dir).unwrap();
    }
    fs::write(project.join("notes.md"), "# Notes\n").unwrap();
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../plugins/examples");
    for id in EXAMPLES {
        copy(&examples.join(id), &settings.join("plugins").join(id));
    }
    fs::write(
        settings.join("settings.toml"),
        "[editor]\nautosave = false\n",
    )
    .unwrap();
    // A person answered before: the two examples that ask have what they ask for.
    fs::write(
        data.join("plugin-permissions.toml"),
        "format = 1\n\n[[plugin]]\nid = \"acme.todo\"\nplace = \"global\"\ngranted = [\"files.read:project\"]\n\n\
         [[plugin]]\nid = \"acme.no-console\"\nplace = \"global\"\ngranted = [\"files.read:project\", \"files.write:project\"]\n",
    )
    .unwrap();
    let layout = match variant.as_str() {
        "separate" => Layout::separate(&settings, &data),
        "inside" => Layout::inside(&settings),
        "merged" => Layout::separate(&settings, &settings),
        other => panic!("{other}: {usage}"),
    };
    let git = Git::find(
        None,
        Some(std::ffi::OsStr::new("/opt/homebrew/bin:/usr/bin:/bin")),
    )
    .expect("git");
    let repo = Arc::new(Repository::new(git, layout));
    // Made before the application starts, as the probe recommends: before an agent can change anything.
    repo.ensure().expect("the repository");
    println!(
        "RESULT variant {variant}: git dir {}",
        repo.layout().git_dir.display()
    );

    webcyclone_app::gpui_application().run(move |cx| {
        let store = keyring_core::mock::Store::new().expect("a store in memory");
        let startup = Startup {
            paths: Ok(Paths::with_data(&settings, &data, None)),
            secrets: SecretService::in_the_caller(store),
            ..Startup::new(project.clone())
        };
        let app = start(startup, App::quit, cx).expect("the project opens");
        app.plugins.first_frame();
        let late = Arc::new(Mutex::new(Vec::<Duration>::new()));
        let ticking = Arc::new(AtomicBool::new(true));
        {
            let late = late.clone();
            let ticking = ticking.clone();
            cx.spawn(async move |cx| {
                while ticking.load(Ordering::Relaxed) {
                    let expected = Instant::now() + Duration::from_millis(16);
                    cx.background_executor()
                        .timer(Duration::from_millis(16))
                        .await;
                    late.lock()
                        .unwrap()
                        .push(Instant::now().saturating_duration_since(expected));
                }
            })
            .detach();
        }
        let settings = settings.clone();
        cx.spawn(async move |cx| {
            probe(&app, &repo, &settings, &late, &ticking, cx).await;
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

/// Runs a blocking operation of the repository on a thread of its own; the main thread goes on.
async fn off_main<T: Send + 'static>(
    cx: &AsyncApp,
    work: impl FnOnce() -> T + Send + 'static,
) -> T {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(work());
    });
    loop {
        match receiver.try_recv() {
            Ok(value) => return value,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                panic!("the operation of the repository failed")
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => pause(cx, 2).await,
        }
    }
}

async fn pause(cx: &AsyncApp, millis: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(millis))
        .await;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Counts {
    looks: u64,
    reloads: u64,
    readings: u64,
}

impl std::ops::Sub for Counts {
    type Output = Counts;
    fn sub(self, before: Counts) -> Counts {
        Counts {
            looks: self.looks - before.looks,
            reloads: self.reloads - before.reloads,
            readings: self.readings - before.readings,
        }
    }
}

/// The readings of the settings files, counted by a task that waits for each: the channel of the store keeps one
/// signal, so a look from time to time would see one for many.
fn counts(app: &Application, readings: &std::sync::atomic::AtomicU64) -> Counts {
    Counts {
        looks: app.plugins.looks_at_folders(),
        reloads: app
            .plugins
            .statuses()
            .iter()
            .map(|status| status.account.reloads)
            .sum(),
        readings: readings.load(Ordering::SeqCst),
    }
}

fn status(app: &Application, id: &str) -> Option<PluginStatus> {
    app.plugins
        .statuses()
        .into_iter()
        .find(|status| status.id == id && status.origin == Origin::Global)
}

async fn until(
    app: &Application,
    what: &str,
    cx: &AsyncApp,
    done: impl Fn(&Application) -> bool,
) -> Duration {
    let started = Instant::now();
    while !done(app) {
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "not in a minute: {what}: {:#?}",
            app.plugins.statuses()
        );
        pause(cx, 5).await;
    }
    started.elapsed()
}

fn cpu_time() -> Duration {
    let output = Command::new("/bin/ps")
        .args(["-o", "time=", "-p", &std::process::id().to_string()])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    // `m:ss.cc` or `h:mm:ss.cc`.
    let mut seconds = 0.0;
    for part in text.split(':') {
        seconds = seconds * 60.0 + part.parse::<f64>().unwrap_or(0.0);
    }
    Duration::from_secs_f64(seconds)
}

async fn probe(
    app: &Application,
    repo: &Arc<Repository>,
    settings: &Path,
    late: &Arc<Mutex<Vec<Duration>>>,
    ticking: &Arc<AtomicBool>,
    cx: &mut AsyncApp,
) {
    let agent = Actor::Agent("app-probe".into());
    until(app, "three plugins registered", cx, |app| {
        EXAMPLES.iter().all(|id| {
            status(app, id)
                .is_some_and(|s| matches!(s.state, PluginState::Registered | PluginState::Running))
        })
    })
    .await;
    // Wake acme.hello: a reload of a woken plugin is counted by the host.
    let call = app
        .runner
        .catalog()
        .run("acme.hello.greet", Vec::new(), &Default::default());
    if let Ok(call) = call {
        let _ = call.await;
    }
    until(app, "acme.hello running", cx, |app| {
        status(app, "acme.hello").is_some_and(|s| s.state == PluginState::Running)
    })
    .await;
    pause(cx, 1500).await;
    let readings = Arc::new(std::sync::atomic::AtomicU64::new(0));
    {
        let mut files = app.settings.subscribe_files();
        let readings = readings.clone();
        cx.spawn(async move |_| {
            while files.next().await.is_some() {
                readings.fetch_add(1, Ordering::SeqCst);
            }
        })
        .detach();
    }
    late.lock().unwrap().clear();

    // 1. Statuses only.
    let before = counts(app, &readings);
    let started = Instant::now();
    {
        let repo = repo.clone();
        off_main(cx, move || {
            for _ in 0..100 {
                let applied = repo.record_found().unwrap();
                assert!(applied.found.is_none(), "{applied:?}");
            }
        })
        .await;
    }
    let took = started.elapsed();
    pause(cx, 1500).await;
    let delta = counts(app, &readings) - before;
    println!(
        "RESULT 1. 100 statuses in {:.0} ms: {delta:?}",
        took.as_secs_f64() * 1000.0
    );

    // 2. Edits of a plugin, each committed.
    let before = counts(app, &readings);
    let readme = settings.join("plugins/acme.hello/README.md");
    let original = fs::read_to_string(&readme).unwrap();
    let mut commit_times = Vec::new();
    for number in 0..100 {
        fs::write(&readme, format!("{original}\nEdit {number}.\n")).unwrap();
        pause(cx, 150).await;
        let repo = repo.clone();
        let agent = agent.clone();
        let started = Instant::now();
        off_main(cx, move || {
            repo.commit_agent(
                &agent,
                "Edit the README",
                "",
                &Scope::Plugin("acme.hello".into()),
                &[],
            )
            .unwrap()
        })
        .await;
        commit_times.push(started.elapsed());
        pause(cx, 150).await;
    }
    pause(cx, 1000).await;
    let delta = counts(app, &readings) - before;
    println!(
        "RESULT 2. 100 edits of a file of a plugin, each committed: {delta:?}; commit {}",
        stats(commit_times)
    );

    // 3. Settings changed and rolled back.
    let before = counts(app, &readings);
    for number in 0..20 {
        let (repo_set, agent_set) = (repo.clone(), agent.clone());
        off_main(cx, move || {
            repo_set
                .change(
                    &agent_set,
                    "settings.set",
                    "font",
                    &["settings.toml"],
                    |root| {
                        let text = format!(
                            "[editor]\nautosave = false\nfontSize = {}\n",
                            12 + number % 4
                        );
                        Ok(vec![write_file(root, "settings.toml", text.as_bytes())?])
                    },
                )
                .unwrap();
        })
        .await;
        pause(cx, 700).await;
        let repo = repo.clone();
        let agent = agent.clone();
        off_main(cx, move || repo.rollback(&agent, &Target::Last).unwrap()).await;
        pause(cx, 700).await;
    }
    let delta = counts(app, &readings) - before;
    println!("RESULT 3. 20 settings.set and 20 rollbacks: {delta:?} (40 changes of settings.toml)");

    let mut lateness = late.lock().unwrap().clone();
    println!(
        "RESULT 4. main thread late at its 16 ms timer over {} ticks: {}",
        lateness.len(),
        {
            lateness.sort();
            let p99 = lateness[(lateness.len() * 99 / 100).min(lateness.len() - 1)];
            format!(
                "median {:.1} ms, p99 {:.1} ms, max {:.1} ms",
                lateness[lateness.len() / 2].as_secs_f64() * 1000.0,
                p99.as_secs_f64() * 1000.0,
                lateness.last().unwrap().as_secs_f64() * 1000.0
            )
        }
    );

    // 5. Idle: the timer of the measure stops too, it would wake the process 60 times a second.
    ticking.store(false, Ordering::Relaxed);
    pause(cx, 100).await;
    let before = counts(app, &readings);
    let cpu = cpu_time();
    pause(cx, 30_000).await;
    let used = cpu_time().saturating_sub(cpu);
    let delta = counts(app, &readings) - before;
    println!(
        "RESULT 5. 30 s idle after it: CPU {:.2} s ({:.2} % of a core), {delta:?}",
        used.as_secs_f64(),
        used.as_secs_f64() / 30.0 * 100.0
    );

    // 6a. A plugin created and rolled back.
    let made = settings.join("plugins/acme.made");
    let files: Vec<(String, Vec<u8>)> = files_of(&settings.join("plugins/acme.hello"))
        .into_iter()
        .map(|(path, bytes)| {
            let text = String::from_utf8_lossy(&bytes).replace("acme.hello", "acme.made");
            (path, text.into_bytes())
        })
        .collect();
    {
        let repo = repo.clone();
        let agent = agent.clone();
        off_main(cx, move || {
            repo.change(
                &agent,
                "plugins.create",
                "plugins.create: acme.made",
                &["plugins/acme.made"],
                |root| {
                    files
                        .iter()
                        .map(|(path, bytes)| {
                            write_file(root, &format!("plugins/acme.made/{path}"), bytes)
                        })
                        .collect()
                },
            )
            .unwrap();
        })
        .await;
    }
    let registered = until(app, "acme.made registered", cx, |app| {
        status(app, "acme.made").is_some_and(|s| s.state == PluginState::Registered)
    })
    .await;
    let call = app
        .runner
        .catalog()
        .run("acme.made.greet", Vec::new(), &Default::default());
    let ran = match call {
        Ok(call) => call.await.is_ok(),
        Err(_) => false,
    };
    let started = Instant::now();
    {
        let repo = repo.clone();
        let agent = agent.clone();
        off_main(cx, move || repo.rollback(&agent, &Target::Last).unwrap()).await;
    }
    let gone = until(app, "acme.made gone", cx, |app| {
        status(app, "acme.made").is_none()
    })
    .await;
    let command_left = app
        .runner
        .catalog()
        .run("acme.made.greet", Vec::new(), &Default::default())
        .is_ok();
    println!(
        "RESULT 6a. created: registered after {:.0} ms, its command ran: {ran}; rolled back in {:.0} ms, gone from \
         the statuses {:.0} ms later; folder exists: {}; its command still runs: {command_left}",
        registered.as_secs_f64() * 1000.0,
        started.elapsed().saturating_sub(gone).as_secs_f64() * 1000.0,
        gone.as_secs_f64() * 1000.0,
        made.exists()
    );

    // 6b. A freeze rolled back.
    let froze = app.plugins.freeze("acme.hello").await;
    until(app, "acme.hello frozen", cx, |app| {
        status(app, "acme.hello").is_some_and(|s| s.frozen)
    })
    .await;
    {
        let repo = repo.clone();
        let agent = agent.clone();
        off_main(cx, move || {
            repo.commit_agent(
                &agent,
                "plugins.freeze: acme.hello",
                "",
                &Scope::Plugin("acme.hello".into()),
                &[],
            )
            .unwrap()
        })
        .await;
    }
    {
        let repo = repo.clone();
        let agent = agent.clone();
        off_main(cx, move || repo.rollback(&agent, &Target::Last).unwrap()).await;
    }
    let draft = until(app, "acme.hello a draft again", cx, |app| {
        status(app, "acme.hello").is_some_and(|s| !s.frozen)
    })
    .await;
    let call = app
        .runner
        .catalog()
        .run("acme.hello.greet", Vec::new(), &Default::default());
    let ran = match call {
        Ok(call) => call.await.is_ok(),
        Err(_) => false,
    };
    let state = status(app, "acme.hello").map(|s| s.state);
    println!(
        "RESULT 6b. freeze {froze:?}; rolled back: a draft again after {:.0} ms, frozen/ exists: {}; the command \
         ran: {ran}; state {state:?}",
        draft.as_secs_f64() * 1000.0,
        settings.join("plugins/acme.hello/frozen").exists()
    );

    // 6c. A narrowing of plugin.toml rolled back.
    let manifest = settings.join("plugins/acme.todo/plugin.toml");
    let wide = fs::read_to_string(&manifest).unwrap();
    let narrow: String = wide
        .lines()
        .filter(|line| !line.starts_with("files ="))
        .map(|line| format!("{line}\n"))
        .collect();
    fs::write(&manifest, narrow).unwrap();
    {
        let repo = repo.clone();
        let agent = agent.clone();
        off_main(cx, move || {
            repo.commit_agent(
                &agent,
                "Ask for less",
                "",
                &Scope::Plugin("acme.todo".into()),
                &[],
            )
            .unwrap()
        })
        .await;
    }
    until(app, "acme.todo narrowed", cx, |app| {
        status(app, "acme.todo").is_some_and(|s| !asks_files(&s))
    })
    .await;
    let narrowed = status(app, "acme.todo").unwrap();
    {
        let repo = repo.clone();
        let agent = agent.clone();
        off_main(cx, move || repo.rollback(&agent, &Target::Last).unwrap()).await;
    }
    until(app, "acme.todo wide again", cx, |app| {
        status(app, "acme.todo").is_some_and(|s| asks_files(&s))
    })
    .await;
    pause(cx, 500).await;
    let back = status(app, "acme.todo").unwrap();
    println!(
        "RESULT 6c. narrowed: state {:?}, granted {:?}, asking {}; rolled back: state {:?}, requested {:?}, granted \
         {:?}, asking {}",
        narrowed.state,
        narrowed.granted,
        narrowed.asking.is_some(),
        back.state,
        back.requested,
        back.granted,
        back.asking.is_some()
    );

    // 6d. A widening of plugin.toml rolled back.
    let widened = wide.replace(
        "files = { read = [\"project\"] }",
        "files = { read = [\"project\"] }\nprocesses = [\"sh\"]",
    );
    assert_ne!(widened, wide);
    fs::write(&manifest, widened).unwrap();
    {
        let repo = repo.clone();
        let agent = agent.clone();
        off_main(cx, move || {
            repo.commit_agent(
                &agent,
                "Ask for sh",
                "",
                &Scope::Plugin("acme.todo".into()),
                &[],
            )
            .unwrap()
        })
        .await;
    }
    until(app, "acme.todo asks", cx, |app| {
        status(app, "acme.todo").is_some_and(|s| s.asking.is_some())
    })
    .await;
    let asking = status(app, "acme.todo").unwrap();
    {
        let repo = repo.clone();
        let agent = agent.clone();
        off_main(cx, move || repo.rollback(&agent, &Target::Last).unwrap()).await;
    }
    until(app, "acme.todo asks no more", cx, |app| {
        status(app, "acme.todo").is_some_and(|s| s.asking.is_none())
    })
    .await;
    let after = status(app, "acme.todo").unwrap();
    println!(
        "RESULT 6d. widened: state {:?}, granted {:?}, asking {}; rolled back: state {:?}, granted {:?}, asking {}",
        asking.state,
        asking.granted,
        asking.asking.is_some(),
        after.state,
        after.granted,
        after.asking.is_some()
    );
    let changes = repo.changes(5).unwrap();
    for change in changes {
        println!("RESULT changes: {} {:?}", &change.id[..10], change.subject);
    }
}

/// Whether the manifest the host read asks to read the files of the project.
fn asks_files(status: &PluginStatus) -> bool {
    format!("{:?}", status.requested)
        .to_lowercase()
        .contains("project")
}

fn stats(mut times: Vec<Duration>) -> String {
    times.sort();
    format!(
        "median {:.1} ms, max {:.1} ms",
        times[times.len() / 2].as_secs_f64() * 1000.0,
        times.last().unwrap().as_secs_f64() * 1000.0
    )
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn files_of(folder: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    collect(folder, "", &mut files);
    files
}

fn collect(folder: &Path, prefix: &str, into: &mut Vec<(String, Vec<u8>)>) {
    for entry in fs::read_dir(folder).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name == "frozen" {
            continue;
        }
        let relative = format!("{prefix}{name}");
        if entry.file_type().unwrap().is_dir() {
            collect(&entry.path(), &format!("{relative}/"), into);
        } else {
            into.push((relative, fs::read(entry.path()).unwrap()));
        }
    }
}

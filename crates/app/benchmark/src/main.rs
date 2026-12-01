//! See the library and `scripts/benchmark.sh`.

use std::{
    env,
    path::Path,
    process::{Command, ExitCode},
};

use webcyclone_app_benchmark::{
    Application, Fixture, Method, Places, REPOSITORY_CHURN,
    conditions::{self, Conditions},
    fetch, measure, reference, source, targets, trend,
};

const USAGE: &str = "\
Usage: webcyclone-app-benchmark [--quick] BINARY REPOSITORY CACHE

  BINARY      the release build of webcyclone
  REPOSITORY  its sources; docs/benchmarks/trend.tsv gets a row with the numbers
  CACHE       where the reference project and the language server are kept between runs; they are
              downloaded into it once

  --quick     a few launches that only check that the measurement works; no row, no targets";

fn main() -> ExitCode {
    let (options, paths): (Vec<String>, Vec<String>) = env::args()
        .skip(1)
        .partition(|argument| argument.starts_with('-'));
    let is_quick = match options.as_slice() {
        [] => false,
        [option] if option == "--quick" => true,
        _ => return usage(),
    };
    let [binary, repository, cache] = paths.as_slice() else {
        return usage();
    };
    let paths = (Path::new(binary), Path::new(repository), Path::new(cache));
    match run(paths, is_quick) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("benchmark: {error}");
            ExitCode::FAILURE
        }
    }
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}

/// Whether the numbers are within the targets.
fn run((binary, sources, cache): (&Path, &Path, &Path), is_quick: bool) -> Result<bool, String> {
    let trend = sources.join(trend::FILE);
    trend::check(&trend)?;
    conditions::check_screen()?;
    // The application gets absolute paths: its directory of the user links into the cache.
    let made = std::fs::create_dir_all(cache).and_then(|()| std::fs::canonicalize(cache));
    let cache = &made.map_err(|error| format!("cannot make {}: {error}", cache.display()))?;
    let mut say = |what: &str| println!("{what}");
    let reference = reference::prepare(cache, &mut say)?;
    let downloads = fetch::language_server(cache, &mut say)?;
    let commits = if is_quick { 2_000 } else { 50_000 };
    let repository = big_repository(sources, cache, commits, &mut say)?;
    say(&format!(
        "kept in {}: the reference project {}, the language server {}",
        cache.display(),
        size(&reference),
        size(&downloads)
    ));
    let method = if is_quick {
        Method::QUICK
    } else {
        Method::TREND
    };
    fn cannot(what: &'static str) -> impl Fn(std::io::Error) -> String {
        move |error| format!("cannot write {what}: {error}")
    }
    let fixture = Fixture::new().map_err(cannot("the project"))?;
    say(&format!(
        "writing the project of {} files",
        method.large_project_files
    ));
    let large = fixture
        .large_project(method.large_project_files)
        .map_err(cannot("the large project"))?;
    say(&format!("it is {} in {}", size(&large), large.display()));
    let without_server = fixture
        .trusting_config(&reference, None)
        .map_err(cannot("the files of the user"))?;
    let with_server = fixture
        .trusting_config(&reference, Some(&downloads))
        .map_err(cannot("the files of the user"))?;
    let (project, config) = (fixture.project(), fixture.config());
    let with_repository = fixture
        .trusting_config_named("config-repository", &repository, None)
        .map_err(cannot("the files of the user"))?;
    let trusted = fixture
        .trusting_config_named("config-trusted", &project, None)
        .map_err(cannot("the files of the user"))?;
    fixture
        .stream_file()
        .map_err(cannot("the file of the stream"))?;
    // Now: what was downloaded and written above would make the machine look busy.
    let mut conditions = Conditions::now(sources)?;
    let places = Places {
        fixture: Application {
            binary,
            project: &project,
            config: &config,
        },
        reference: Application {
            binary,
            project: &reference,
            config: &without_server,
        },
        with_server: Application {
            binary,
            project: &reference,
            config: &with_server,
        },
        large: Application {
            binary,
            project: &large,
            config: &config,
        },
        repository: Application {
            binary,
            project: &repository,
            config: &with_repository,
        },
        trusted: Application {
            binary,
            project: &project,
            config: &trusted,
        },
    };
    // The status of the repository is read again and again while the keys are typed (docs/decisions/0061).
    let churn = Churn::start(repository.join(REPOSITORY_CHURN));
    let mut before = |what: &str| {
        if let Err(error) = conditions.look_again(&format!("before {what}")) {
            conditions
                .busy
                .push(format!("cannot look at the machine: {error}"));
        }
    };
    let numbers = measure(
        &places,
        &method,
        &mut |what| println!("{what}"),
        &mut before,
    )?;
    drop(churn);
    drop(fixture);

    if let Some(first) = &numbers.first {
        println!(
            "\nthe first launch of the run, no target: {:.0} ms, {:.0} ms of them before main",
            first.content.as_secs_f64() * 1e3,
            first.main.as_secs_f64() * 1e3
        );
    }
    println!("\n{}", trend::describe(&conditions, &numbers));
    if !conditions.busy.is_empty() {
        println!(
            "the machine was busy: {}.\nWhether this run counts is for a person to decide \
             (docs/decisions/0034)\n",
            conditions.busy.join("; ")
        );
    }
    if is_quick {
        println!("a quick run: nothing is written, nothing is judged");
        return Ok(true);
    }
    trend::add(&trend, &conditions, &numbers)?;
    println!("a row is added to {}", trend.display());
    let judged = targets::judge(&numbers);
    println!(
        "\nthe targets of decision 2 of the plan of stage 2:\n{}",
        targets::describe(&judged)
    );
    let over: Vec<_> = judged.iter().filter(|judged| !judged.is_met()).collect();
    for judged in &over {
        eprintln!("benchmark: over the target: {judged}");
    }
    Ok(over.is_empty())
}

/// The repository of `commits` commits of `scripts/make-big-repository.py`, made once into the cache (about a
/// minute), with the file of 5 thousand lines of the scenarios in its working tree.
fn big_repository(
    sources: &Path,
    cache: &Path,
    commits: usize,
    say: &mut dyn FnMut(&str),
) -> Result<std::path::PathBuf, String> {
    let repository = cache.join(format!("repository-{commits}"));
    if !repository.join(".git").is_dir() {
        say(&format!("making a repository of {commits} commits"));
        let _ = std::fs::remove_dir_all(&repository);
        let made = Command::new("python3")
            .arg(sources.join("scripts/make-big-repository.py"))
            .arg(&repository)
            .args(["--commits", &commits.to_string()])
            .status();
        match made {
            Ok(status) if status.success() => {}
            Ok(status) => return Err(format!("make-big-repository.py ended with {status}")),
            Err(error) => return Err(format!("cannot run make-big-repository.py: {error}")),
        }
    }
    let file = repository.join(source::MEDIUM.path);
    let written = std::fs::create_dir_all(file.parent().unwrap_or(&repository))
        .and_then(|()| std::fs::write(&file, source::MEDIUM.text()));
    written.map_err(|error| format!("cannot write {}: {error}", file.display()))?;
    Ok(repository)
}

/// Changes a file of the repository on the disk twice a second until it is dropped, and puts it back then.
struct Churn {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Churn {
    fn start(file: std::path::PathBuf) -> Self {
        use std::sync::atomic::Ordering;
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = std::thread::spawn(move || {
            let Ok(original) = std::fs::read(&file) else {
                return;
            };
            let mut count = 0u64;
            while !stopped.load(Ordering::SeqCst) {
                count += 1;
                let mut changed = original.clone();
                changed.extend(format!("// changed {count}\n").bytes());
                let _ = std::fs::write(&file, changed);
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            let _ = std::fs::write(&file, original);
        });
        Self {
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for Churn {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// What `du` says, such as `627M`.
fn size(path: &Path) -> String {
    let output = Command::new("/usr/bin/du").arg("-sh").arg(path).output();
    let text = output.map(|output| String::from_utf8_lossy(&output.stdout).into_owned());
    let text = text.unwrap_or_default();
    text.split_whitespace().next().unwrap_or("?").to_owned()
}

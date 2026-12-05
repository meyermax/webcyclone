//! See the library and `scripts/benchmark.sh`.

use std::{
    env,
    path::Path,
    process::{Command, ExitCode},
};

use webcyclone_app_benchmark::{
    Application, Fixture, Method, Places, Plugins, REPOSITORY_CHURN,
    conditions::{self, Conditions},
    fetch, measure, reference, source, targets, trend,
};

const USAGE: &str = "\
Usage: webcyclone-app-benchmark [--quick] BINARY REPOSITORY CACHE
       webcyclone-app-benchmark --fixture DIRECTORY REPOSITORY

  BINARY      the release build of webcyclone
  REPOSITORY  its sources; docs/benchmarks/trend.tsv gets a row with the numbers
  CACHE       where the reference project and the language server are kept between runs; they are
              downloaded into it once

  --quick     a few launches that only check that the measurement works; no row, no targets
  --fixture   writes the project of stage 1 and the files of the user with the third-party plugins of
              stage 4 into DIRECTORY and keeps them, for measures without the screen (docs/decisions/0083)";

fn main() -> ExitCode {
    let (options, paths): (Vec<String>, Vec<String>) = env::args()
        .skip(1)
        .partition(|argument| argument.starts_with('-'));
    let is_quick = match options.as_slice() {
        [] => false,
        [option] if option == "--quick" => true,
        [option] if option == "--fixture" => {
            let [directory, repository] = paths.as_slice() else {
                return usage();
            };
            return match write_fixture(Path::new(directory), Path::new(repository)) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("benchmark: {error}");
                    ExitCode::FAILURE
                }
            };
        }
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

/// The files of the measures of stage 4 in a directory that stays, and what is where.
fn write_fixture(directory: &Path, repository: &Path) -> Result<(), String> {
    if directory.exists() {
        return Err(format!("{} is there already", directory.display()));
    }
    let written = Fixture::kept(directory.to_owned())
        .and_then(|fixture| Ok((fixture.plugin_places(repository)?, fixture)));
    let (places, fixture) =
        written.map_err(|error| format!("cannot write {}: {error}", directory.display()))?;
    let lines = [
        ("the project of stage 1", fixture.project()),
        ("its files of the user, no plugin", fixture.config()),
        ("the three examples", places.examples),
        ("the small plugins", places.small),
        ("the plugin that loops", places.looping),
        ("the plugin with a grammar", places.grammar),
        ("the project of the grammar", places.grammar_project),
    ];
    for (what, path) in lines {
        println!("{what}: {}", path.display());
    }
    Ok(())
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
    let with_plugins = fixture
        .plugin_places(sources)
        .map_err(cannot("the third-party plugins"))?;
    // Now: what was downloaded and written above would make the machine look busy.
    let mut conditions = Conditions::now(sources)?;
    let application = |project, config, plugins| Application {
        binary,
        project,
        config,
        plugins,
    };
    let places = Places {
        fixture: application(&project, &config, Plugins::None),
        reference: application(&reference, &without_server, Plugins::None),
        with_server: application(&reference, &with_server, Plugins::None),
        large: application(&large, &config, Plugins::None),
        repository: application(&repository, &with_repository, Plugins::None),
        trusted: application(&project, &trusted, Plugins::None),
        examples: application(&project, &with_plugins.examples, Plugins::Some),
        examples_without_cache: application(
            &project,
            &with_plugins.examples,
            Plugins::WithoutCache,
        ),
        small_plugins: application(&project, &with_plugins.small, Plugins::Some),
        looping_plugin: application(&project, &with_plugins.looping, Plugins::Some),
        grammar_plugin: application(
            &with_plugins.grammar_project,
            &with_plugins.grammar,
            Plugins::Some,
        ),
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
    println!("{}", numbers.stage_4.describe());
    // wasmtime is in the binary since stage 4: the numbers without plugins against the rows before it.
    match trend::before_stage_4(&trend, &conditions) {
        Ok(Some(before)) => println!("{}", before.compare(&numbers)),
        Ok(None) => println!(
            "no row before stage 4 of this machine with this power to compare the numbers without plugins with\n"
        ),
        Err(error) => println!("the rows before stage 4 are not compared: {error}\n"),
    }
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
        "\nthe targets of decision 2 of the plan of stage 2, of stage 3 and of stage 4:\n{}",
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

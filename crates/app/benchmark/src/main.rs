//! See the library and `scripts/benchmark.sh`.

use std::{
    env,
    path::Path,
    process::{Command, ExitCode},
};

use webcyclone_app_benchmark::{
    Application, Fixture, Method, Places,
    conditions::{self, Conditions},
    fetch, measure, reference, targets, trend,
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
fn run((binary, repository, cache): (&Path, &Path, &Path), is_quick: bool) -> Result<bool, String> {
    let trend = repository.join(trend::FILE);
    trend::check(&trend)?;
    conditions::check_screen()?;
    // The application gets absolute paths: its directory of the user links into the cache.
    let made = std::fs::create_dir_all(cache).and_then(|()| std::fs::canonicalize(cache));
    let cache = &made.map_err(|error| format!("cannot make {}: {error}", cache.display()))?;
    let mut say = |what: &str| println!("{what}");
    let reference = reference::prepare(cache, &mut say)?;
    let downloads = fetch::language_server(cache, &mut say)?;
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
    // Now: what was downloaded and written above would make the machine look busy.
    let mut conditions = Conditions::now(repository)?;
    let (project, config) = (fixture.project(), fixture.config());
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
    };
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

/// What `du` says, such as `627M`.
fn size(path: &Path) -> String {
    let output = Command::new("/usr/bin/du").arg("-sh").arg(path).output();
    let text = output.map(|output| String::from_utf8_lossy(&output.stdout).into_owned());
    let text = text.unwrap_or_default();
    text.split_whitespace().next().unwrap_or("?").to_owned()
}

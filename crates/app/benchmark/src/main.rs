//! See the library and `scripts/benchmark.sh`.

use std::{env, path::Path, process::ExitCode};

use webcyclone_app_benchmark::{
    Application, Fixture, Method,
    conditions::{self, Conditions},
    measure, trend,
};

const USAGE: &str = "\
Usage: webcyclone-app-benchmark [--quick] BINARY REPOSITORY

  BINARY      the release build of webcyclone
  REPOSITORY  its sources; docs/benchmarks/trend.tsv gets a row with the numbers

  --quick     a few launches that only check that the measurement works; no row";

fn main() -> ExitCode {
    let (options, paths): (Vec<String>, Vec<String>) = env::args()
        .skip(1)
        .partition(|argument| argument.starts_with('-'));
    let is_quick = match options.as_slice() {
        [] => false,
        [option] if option == "--quick" => true,
        _ => return usage(),
    };
    let [binary, repository] = paths.as_slice() else {
        return usage();
    };
    match run(Path::new(binary), Path::new(repository), is_quick) {
        Ok(()) => ExitCode::SUCCESS,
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

fn run(binary: &Path, repository: &Path, is_quick: bool) -> Result<(), String> {
    let trend = repository.join(trend::FILE);
    trend::check(&trend)?;
    conditions::check_screen()?;
    let conditions = Conditions::now(repository)?;
    let fixture = Fixture::new().map_err(|error| format!("cannot write the project: {error}"))?;
    let application = Application {
        binary,
        project: &fixture.project(),
        config: &fixture.config(),
    };
    let method = if is_quick {
        Method::QUICK
    } else {
        Method::TREND
    };
    let numbers = measure(&application, &method, |what| println!("{what}"))?;

    if let Some(first) = &numbers.first {
        println!(
            "\nthe first launch: {:.0} ms, {:.0} ms of them before main",
            first.content.as_secs_f64() * 1e3,
            first.main.as_secs_f64() * 1e3
        );
    }
    println!("\n{}", trend::describe(&conditions, &numbers));
    if is_quick {
        println!("a quick run: nothing is written");
        return Ok(());
    }
    trend::add(&trend, &conditions, &numbers)?;
    println!("a row is added to {}", trend.display());
    Ok(())
}

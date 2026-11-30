//! Probe of stage 3, step 1: what `gix` reads correctly and how fast, against the system `git`.
//!
//! Throwaway reference code (docs/plans/stage-3.md, step 1). Run through `scripts/*.sh`: they give both
//! `git` and `gix` the same configuration, one of the probe and not of the owner.

mod bench;
mod cli;
mod hunks;
mod matrix;
mod read;
mod watch;

use std::process::ExitCode;

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type R<T> = Result<T, Error>;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let Some((command, rest)) = arguments.split_first() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let outcome = match command.as_str() {
        "matrix" => matrix::run(rest),
        "compare" => matrix::compare(rest),
        "bench" => bench::run(rest),
        "cancel" => bench::cancel(rest),
        "watch" => watch::run(rest),
        "hunks" => hunks::run(rest),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match outcome {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

const USAGE: &str = "usage:
  probe matrix <empty dir>                 builds the repositories of the matrix, compares gix with git
  probe compare <repo> [blame path]        the same comparisons on an existing repository
  probe bench <repo> <operation> [args]    one operation with gix, prints the time (see bench.rs)
  probe cancel <repo>                      how fast a status, a walk and a blame stop when asked
  probe watch <dir> <label> -- <command…>  the events of the file system inside .git while a command runs
  probe hunks <empty dir>                  staging of one hunk with git apply --cached, case by case";

//! `webcyclone-probe app …` and `webcyclone-probe ctl …`: see `webcyclone_stage5_control_probe::cli`.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    ExitCode::from(webcyclone_stage5_control_probe::cli::run(&args))
}

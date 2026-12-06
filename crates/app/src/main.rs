use std::{ffi::OsString, process::ExitCode};

use webcyclone_app::{
    Milestone, Reports,
    cli::{self, Parsed},
};

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    // `webcyclone ctl` before anything else: it starts no GPUI, no wasmtime and no window (docs/decisions/0093). A
    // directory named `ctl` opens as `./ctl`.
    if args.first().is_some_and(|first| first == "ctl") {
        return ExitCode::from(webcyclone_app::ctl::run(&args[1..]));
    }
    match cli::parse(args) {
        Ok(Parsed::Run(options)) => {
            let reports = Reports {
                startup: options.report_startup,
                benchmark: options.benchmark,
            };
            if reports.startup || reports.benchmark.is_some() {
                Milestone::Main.print();
            }
            webcyclone_app::run(options.project, reports, options.safe_mode);
        }
        Ok(Parsed::Help) => println!("{}", cli::help()),
        Ok(Parsed::Version) => println!("{}", cli::version()),
        Err(error) => {
            eprintln!("{}", cli::usage_error(&error));
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}

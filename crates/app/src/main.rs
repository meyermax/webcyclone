use std::{path::PathBuf, process::ExitCode};

use webcyclone_app::{
    Milestone, Reports, Startup,
    cli::{self, Parsed},
};

fn main() -> ExitCode {
    match cli::parse(std::env::args_os().skip(1)) {
        Ok(Parsed::Run(options)) => {
            let reports = Reports {
                startup: options.report_startup,
                benchmark: options.benchmark,
            };
            if reports.startup || reports.benchmark.is_some() {
                Milestone::Main.print();
            }
            // Without a directory: the projects of the last run, else the current directory (REL-3).
            let named = options.project.is_some();
            let project = options.project.unwrap_or_else(|| PathBuf::from("."));
            let startup = Startup {
                named,
                ..Startup::new(project)
            };
            webcyclone_app::run(startup, reports);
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

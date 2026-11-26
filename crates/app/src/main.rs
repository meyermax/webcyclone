use std::process::ExitCode;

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
            webcyclone_app::run(Startup::new(options.project), reports);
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

use std::process::ExitCode;

use webcyclone_app::{
    Milestone, Startup,
    cli::{self, Parsed},
};

fn main() -> ExitCode {
    match cli::parse(std::env::args_os().skip(1)) {
        Ok(Parsed::Run(options)) => {
            let report = options.report_startup.then_some(Milestone::print as fn(_));
            if let Some(report) = report {
                report(Milestone::Main);
            }
            webcyclone_app::run(Startup::new(options.project), report);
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

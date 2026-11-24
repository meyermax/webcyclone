use std::process::ExitCode;

use webcyclone_app::{
    Startup,
    cli::{self, Parsed},
};

fn main() -> ExitCode {
    match cli::parse(std::env::args_os().skip(1)) {
        Ok(Parsed::Run(options)) => webcyclone_app::run(Startup::new(options.project)),
        Ok(Parsed::Help) => println!("{}", cli::help()),
        Ok(Parsed::Version) => println!("{}", cli::version()),
        Err(error) => {
            eprintln!("{}", cli::usage_error(&error));
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}

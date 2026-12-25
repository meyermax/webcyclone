use std::{ffi::OsString, process::ExitCode};

use webcyclone_app::{
    cli::{self, Parsed},
    terminal_command,
};

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    // `webcyclone ctl` before anything else: it starts no window (docs/decisions/0093). A directory named `ctl` opens as
    // `./ctl`.
    if args.first().is_some_and(|first| first == "ctl") {
        return ExitCode::from(webcyclone_app::ctl::run(&args[1..]));
    }
    // The command of a terminal: it starts no window either (docs/decisions/0190).
    if args.first().is_some_and(|it| it == terminal_command::MARK) {
        return ExitCode::from(terminal_command::run(&args[1..]));
    }
    match cli::parse(args) {
        Ok(Parsed::Run(options)) => webcyclone_app::run(options),
        Ok(Parsed::Help) => println!("{}", cli::help()),
        Ok(Parsed::Version) => println!("{}", cli::version()),
        Err(error) => {
            eprintln!("{}", cli::usage_error(&error));
            return ExitCode::from(cli::WRONG_ARGUMENTS);
        }
    }
    ExitCode::SUCCESS
}

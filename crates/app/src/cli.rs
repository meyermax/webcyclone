//! The command line: which project to open. Based on `prototype/stage0/src/cli.rs`.

use std::{ffi::OsString, fmt, path::PathBuf};

use rust_i18n::t;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// The project directory, as given or the current directory.
    pub project: PathBuf,
    /// Print how far the startup is, see [`crate::Milestone`].
    pub report_startup: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parsed {
    Run(Options),
    Help,
    Version,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    UnknownOption(String),
    TooManyArguments { count: usize },
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::UnknownOption(option) => t!("cli.unknown_option", option = option),
            Self::TooManyArguments { count } => t!("cli.too_many_arguments", count = count),
        };
        f.write_str(&message)
    }
}

impl std::error::Error for ParseError {}

/// Parses the arguments after the program name.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Parsed, ParseError> {
    let mut positional = Vec::new();
    let mut report_startup = false;
    for arg in args {
        // Only a directory may be not valid UTF-8: the lossy text just finds the options.
        match &*arg.to_string_lossy() {
            "-h" | "--help" => return Ok(Parsed::Help),
            "-V" | "--version" => return Ok(Parsed::Version),
            "--report-startup" => {
                report_startup = true;
                continue;
            }
            option if option.starts_with('-') => {
                return Err(ParseError::UnknownOption(option.to_owned()));
            }
            _ => {}
        }
        positional.push(PathBuf::from(arg));
    }
    if positional.len() > 1 {
        return Err(ParseError::TooManyArguments {
            count: positional.len(),
        });
    }

    let project = positional.pop().unwrap_or_else(|| PathBuf::from("."));
    Ok(Parsed::Run(Options {
        project,
        report_startup,
    }))
}

/// The text of `--help`.
pub fn help() -> String {
    t!("cli.help").into_owned()
}

/// The text of `--version`.
pub fn version() -> String {
    t!("cli.version", version = env!("CARGO_PKG_VERSION")).into_owned()
}

/// The text printed when the arguments are wrong.
pub fn usage_error(error: &ParseError) -> String {
    format!("{}\n\n{}", t!("cli.error", reason = error), help())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_strs(args: &[&str]) -> Result<Parsed, ParseError> {
        parse(args.iter().map(OsString::from))
    }

    fn run(project: &str) -> Result<Parsed, ParseError> {
        Ok(Parsed::Run(Options {
            project: PathBuf::from(project),
            report_startup: false,
        }))
    }

    #[test]
    fn cli_opens_the_given_directory_or_the_current_one() {
        assert_eq!(parse_strs(&[]), run("."));
        assert_eq!(parse_strs(&["/work/app"]), run("/work/app"));
        assert_eq!(parse_strs(&["работа/проект 1"]), run("работа/проект 1"));
    }

    #[cfg(unix)]
    #[test]
    fn cli_keeps_a_directory_that_is_not_utf8() {
        use std::os::unix::ffi::OsStringExt as _;

        let dir = OsString::from_vec(b"/work/\xff".to_vec());
        assert_eq!(
            parse([dir.clone()]),
            Ok(Parsed::Run(Options {
                project: PathBuf::from(dir),
                report_startup: false,
            }))
        );
    }

    #[test]
    fn qa1_cli_reports_the_startup_only_when_it_is_asked_to() {
        for args in [
            &["--report-startup", "/work/app"][..],
            &["/work/app", "--report-startup"],
        ] {
            let expected = Options {
                project: PathBuf::from("/work/app"),
                report_startup: true,
            };
            assert_eq!(parse_strs(args), Ok(Parsed::Run(expected)));
        }
        assert_eq!(parse_strs(&["/work/app"]), run("/work/app"));
        assert!(parse_strs(&["--report-startup=1"]).is_err());
    }

    #[test]
    fn cli_recognizes_help_and_version_after_other_arguments() {
        assert_eq!(parse_strs(&["--help"]), Ok(Parsed::Help));
        assert_eq!(parse_strs(&["-h"]), Ok(Parsed::Help));
        assert_eq!(parse_strs(&["--version"]), Ok(Parsed::Version));
        assert_eq!(parse_strs(&["/work/app", "-V"]), Ok(Parsed::Version));
    }

    #[test]
    fn cli_rejects_unknown_options_and_extra_arguments() {
        assert_eq!(
            parse_strs(&["--bogus"]),
            Err(ParseError::UnknownOption("--bogus".into()))
        );
        assert_eq!(
            parse_strs(&["a", "b"]),
            Err(ParseError::TooManyArguments { count: 2 })
        );
    }

    /// QA-4: the texts come from the string resources, with the values filled in.
    #[test]
    fn cli_texts_come_from_the_string_resources() {
        assert!(
            help().starts_with("Usage: webcyclone [OPTIONS] [PROJECT_DIR]\n"),
            "{}",
            help()
        );
        for option in ["--help", "--version", "--report-startup"] {
            assert!(
                help().contains(option),
                "{option} is documented: {}",
                help()
            );
        }
        assert_eq!(
            version(),
            format!("webcyclone {}", env!("CARGO_PKG_VERSION"))
        );
        let error = usage_error(&ParseError::UnknownOption("--bogus".into()));
        assert!(
            error.starts_with("error: unknown option `--bogus`\n\nUsage:"),
            "{error}"
        );
        let error = ParseError::TooManyArguments { count: 2 }.to_string();
        assert_eq!(error, "expected at most one argument, got 2");
    }
}

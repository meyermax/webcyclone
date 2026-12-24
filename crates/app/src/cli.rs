//! The command line: which project to open, and what Rune is told (docs/decisions/0155).
//!
//! `webcyclone [OPTIONS] [PROJECT_DIR] [-- RUNE_FLAGS…]`: what follows `--` is Rune's own — a picture without a window
//! (`--snap`), a script of input (`--script`), the element tree (`--tree`), the scenes (`--scene`, `--list-scenes`),
//! the frames of a headless run (`--frames`) — and the program passes it to `App::args` untouched. What Rune does not
//! know either is refused as an option of the program is (docs/decisions/0171); a build without the tools of Rune
//! refuses them all.

use std::{ffi::OsString, fmt, path::PathBuf};

use rust_i18n::t;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// The project directory, as given; without one the window without a project opens (UI-8).
    pub project: Option<PathBuf>,
    /// No third-party plugin is looked for or run (PL-19).
    pub safe_mode: bool,
    /// What Rune is told: the arguments after `--`.
    pub rune: Vec<String>,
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
    /// After `--`: Rune does not know it, or not in this build — the tools of Rune are not in a release one.
    UnknownToRune(String),
    TooManyArguments {
        count: usize,
    },
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::UnknownOption(option) => t!("cli.unknown_option", option = option),
            Self::UnknownToRune(option) => t!("cli.unknown_to_rune", option = option),
            Self::TooManyArguments { count } => t!("cli.too_many_arguments", count = count),
        };
        f.write_str(&message)
    }
}

impl std::error::Error for ParseError {}

/// Whether the build has the tools of Rune: the arguments after `--` are for them.
const HAS_THE_TOOLS_OF_RUNE: bool = cfg!(any(debug_assertions, feature = "tooling"));

/// Parses the arguments after the program name.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Parsed, ParseError> {
    parse_for(args, HAS_THE_TOOLS_OF_RUNE)
}

/// `has_tools`: the build has the tools of Rune. Without them Rune still knows the names of its options and passes over
/// most of them in silence: `-- --scene x` would open a window of the person.
fn parse_for(
    args: impl IntoIterator<Item = OsString>,
    has_tools: bool,
) -> Result<Parsed, ParseError> {
    let mut positional = Vec::new();
    let mut safe_mode = false;
    let mut rune = Vec::new();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        // Only a directory may be not valid UTF-8: the lossy text just finds the options.
        match &*arg.to_string_lossy() {
            "-h" | "--help" => return Ok(Parsed::Help),
            "-V" | "--version" => return Ok(Parsed::Version),
            "--safe-mode" => {
                safe_mode = true;
                continue;
            }
            "--" => {
                rune.extend(args.by_ref().map(|arg| arg.to_string_lossy().into_owned()));
                break;
            }
            // What older systems of macOS give an application they start: not ours (UI-8).
            serial if serial.starts_with("-psn_") => continue,
            option if option.starts_with('-') => {
                return Err(ParseError::UnknownOption(option.to_owned()));
            }
            _ => {}
        }
        positional.push(PathBuf::from(arg));
    }
    if let Some(first) = rune.first()
        && !has_tools
    {
        return Err(ParseError::UnknownToRune(first.clone()));
    }
    if positional.len() > 1 {
        return Err(ParseError::TooManyArguments {
            count: positional.len(),
        });
    }
    Ok(Parsed::Run(Options {
        project: positional.pop(),
        safe_mode,
        rune,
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

/// The exit code of a run whose arguments are wrong.
pub const WRONG_ARGUMENTS: u8 = 2;

/// Says that Rune does not know an argument after `--`, and ends the process. The first one is named: the next one may
/// be its value.
pub fn refuse(unknown: &[String]) -> ! {
    let first = unknown.first().cloned().unwrap_or_default();
    eprintln!("{}", usage_error(&ParseError::UnknownToRune(first)));
    std::process::exit(WRONG_ARGUMENTS.into())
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
            project: Some(PathBuf::from(project)),
            safe_mode: false,
            rune: Vec::new(),
        }))
    }

    /// UI-8: without a directory there is no project, not the current directory.
    #[test]
    fn ui8_cli_opens_the_given_directory_or_none() {
        let none = Ok(Parsed::Run(Options {
            project: None,
            safe_mode: false,
            rune: Vec::new(),
        }));
        assert_eq!(parse_strs(&[]), none);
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
                project: Some(PathBuf::from(dir)),
                safe_mode: false,
                rune: Vec::new(),
            }))
        );
    }

    /// PL-19: the user starts the application without third-party plugins.
    #[test]
    fn pl19_cli_starts_in_safe_mode_when_it_is_asked_to() {
        for args in [
            &["--safe-mode", "/work/app"][..],
            &["/work/app", "--safe-mode"],
        ] {
            let expected = Options {
                project: Some(PathBuf::from("/work/app")),
                safe_mode: true,
                rune: Vec::new(),
            };
            assert_eq!(parse_strs(args), Ok(Parsed::Run(expected)));
        }
    }

    /// RU-2, RU-9: what follows `--` is Rune's, untouched, also what looks like our options; nothing before it is.
    #[test]
    fn ru2_ru9_cli_passes_what_follows_two_dashes_to_rune() {
        let parsed = parse_strs(&[
            "/work/app",
            "--",
            "--snap",
            "out.png",
            "--scene",
            "dark",
            "--help",
        ]);
        let expected = Options {
            project: Some(PathBuf::from("/work/app")),
            safe_mode: false,
            rune: ["--snap", "out.png", "--scene", "dark", "--help"]
                .map(String::from)
                .to_vec(),
        };
        assert_eq!(parsed, Ok(Parsed::Run(expected)));
        assert_eq!(
            parse_strs(&["--snap", "out.png"]),
            Err(ParseError::UnknownOption("--snap".into()))
        );
    }

    /// RU-2, UI-8 (docs/decisions/0171): a build without the tools of Rune takes nothing after `--`, also what Rune
    /// knows: it would do nothing and say nothing.
    #[test]
    fn sa_ru2_ui8_cli_of_a_build_without_the_tools_takes_nothing_for_rune() {
        let parse = |args: &[&str]| parse_for(args.iter().map(OsString::from), false);
        assert_eq!(
            parse(&["/work/app", "--", "--scene", "dark"]),
            Err(ParseError::UnknownToRune("--scene".into()))
        );
        assert_eq!(parse(&["/work/app", "--"]), run("/work/app"));
        assert_eq!(parse(&["/work/app"]), run("/work/app"));
    }

    /// UI-8: a number of the process that the system may add is not an option.
    #[test]
    fn ui8_cli_ignores_the_serial_number_of_the_process_of_macos() {
        assert_eq!(parse_strs(&["-psn_0_12345"]), parse_strs(&[]));
        assert_eq!(parse_strs(&["-psn_0_1", "/work/app"]), run("/work/app"));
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
            help().starts_with("Usage: webcyclone [OPTIONS] [PROJECT_DIR] [-- RUNE_FLAGS]\n"),
            "{}",
            help()
        );
        for option in ["--help", "--version", "--safe-mode", "--snap", "--script"] {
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
        let error = ParseError::UnknownToRune("--scene r1-busy".into()).to_string();
        assert!(
            error.starts_with("unknown option of Rune `--scene r1-busy`"),
            "{error}"
        );
        let error = ParseError::TooManyArguments { count: 2 }.to_string();
        assert_eq!(error, "expected at most one argument, got 2");
    }
}

//! The command line: which project to open. Based on `prototype/stage0/src/cli.rs`.

use std::{ffi::OsString, fmt, path::PathBuf};

use rust_i18n::t;

use crate::benchmark::Scenario;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// The project directory, as given; without one the window without a project opens (UI-8).
    pub project: Option<PathBuf>,
    /// Print how far the startup is, see [`crate::Milestone`].
    pub report_startup: bool,
    /// What to measure, see [`crate::Measurement`]. Reports the startup too.
    pub benchmark: Option<Scenario>,
    /// No third-party plugin is looked for or run (PL-19).
    pub safe_mode: bool,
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
    TooManyArguments {
        count: usize,
    },
    /// What follows `--benchmark`, empty if nothing does.
    UnknownScenario(String),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::UnknownOption(option) => t!("cli.unknown_option", option = option),
            Self::TooManyArguments { count } => t!("cli.too_many_arguments", count = count),
            Self::UnknownScenario(scenario) => t!("cli.unknown_scenario", scenario = scenario),
        };
        f.write_str(&message)
    }
}

impl std::error::Error for ParseError {}

/// Parses the arguments after the program name.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Parsed, ParseError> {
    let mut positional = Vec::new();
    let mut report_startup = false;
    let mut safe_mode = false;
    let mut benchmark = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        // Only a directory may be not valid UTF-8: the lossy text just finds the options.
        match &*arg.to_string_lossy() {
            "-h" | "--help" => return Ok(Parsed::Help),
            "-V" | "--version" => return Ok(Parsed::Version),
            "--report-startup" => {
                report_startup = true;
                continue;
            }
            "--safe-mode" => {
                safe_mode = true;
                continue;
            }
            "--benchmark" => {
                let scenario = args.next().unwrap_or_default();
                let scenario = scenario.to_string_lossy();
                let parsed = scenario.parse();
                let unknown = |()| ParseError::UnknownScenario(scenario.into_owned());
                benchmark = Some(parsed.map_err(unknown)?);
                continue;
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
    if positional.len() > 1 {
        return Err(ParseError::TooManyArguments {
            count: positional.len(),
        });
    }

    let project = positional.pop();
    Ok(Parsed::Run(Options {
        project,
        report_startup,
        benchmark,
        safe_mode,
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
    use crate::benchmark::Stream;

    fn typing_with_server_inner() -> Scenario {
        Scenario::Typing {
            keystrokes: 2000,
            path: "src/a:b.ts".into(),
        }
    }

    fn parse_strs(args: &[&str]) -> Result<Parsed, ParseError> {
        parse(args.iter().map(OsString::from))
    }

    fn run(project: &str) -> Result<Parsed, ParseError> {
        Ok(Parsed::Run(Options {
            project: Some(PathBuf::from(project)),
            report_startup: false,
            benchmark: None,
            safe_mode: false,
        }))
    }

    /// UI-8: without a directory there is no project, not the current directory.
    #[test]
    fn ui8_cli_opens_the_given_directory_or_none() {
        let none = Ok(Parsed::Run(Options {
            project: None,
            report_startup: false,
            benchmark: None,
            safe_mode: false,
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
                report_startup: false,
                benchmark: None,
                safe_mode: false,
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
                project: Some(PathBuf::from("/work/app")),
                report_startup: true,
                benchmark: None,
                safe_mode: false,
            };
            assert_eq!(parse_strs(args), Ok(Parsed::Run(expected)));
        }
        assert_eq!(parse_strs(&["/work/app"]), run("/work/app"));
        assert!(parse_strs(&["--report-startup=1"]).is_err());
    }

    /// PL-19: the user starts the application without third-party plugins; the help says how.
    #[test]
    fn pl19_cli_starts_in_safe_mode_when_it_is_asked_to() {
        for args in [
            &["--safe-mode", "/work/app"][..],
            &["/work/app", "--safe-mode"],
        ] {
            let expected = Options {
                project: Some(PathBuf::from("/work/app")),
                report_startup: false,
                benchmark: None,
                safe_mode: true,
            };
            assert_eq!(parse_strs(args), Ok(Parsed::Run(expected)));
        }
        assert_eq!(parse_strs(&["/work/app"]), run("/work/app"));
        assert!(parse_strs(&["--safe-mode=yes"]).is_err());
        assert!(help().contains("--safe-mode"), "{}", help());
    }

    /// Stage 4 (docs/decisions/0083): third-party plugins registered first, woken by their commands, a draft reloaded.
    #[test]
    fn pl3_pl21_qa1_cli_takes_what_to_measure_with_plugins() {
        let wake = |commands: &[&str]| Scenario::Wake {
            commands: commands
                .iter()
                .map(|command| (*command).to_owned())
                .collect(),
        };
        let with_plugins = |count, inner| Scenario::WithPlugins {
            count,
            inner: Box::new(inner),
        };
        for (argument, scenario) in [
            ("wake:acme.hello.greet", wake(&["acme.hello.greet"])),
            (
                "plugins:3:wake:a.b.go,c.d.go",
                with_plugins(3, wake(&["a.b.go", "c.d.go"])),
            ),
            (
                "plugins:50:reload:20:bench.plugin-01.version",
                with_plugins(
                    50,
                    Scenario::Reload {
                        edits: 20,
                        command: "bench.plugin-01.version".into(),
                    },
                ),
            ),
            (
                "plugins:1:typing:2000:a:b.ts",
                with_plugins(
                    1,
                    Scenario::Typing {
                        keystrokes: 2000,
                        path: "a:b.ts".into(),
                    },
                ),
            ),
        ] {
            let expected = Options {
                project: Some(PathBuf::from("/work/app")),
                report_startup: false,
                benchmark: Some(scenario),
                safe_mode: false,
            };
            let args = ["--benchmark", argument, "/work/app"];
            assert_eq!(parse_strs(&args), Ok(Parsed::Run(expected)), "{argument}");
        }
    }

    #[test]
    fn qa1_cli_takes_what_to_measure() {
        let typing = Scenario::Typing {
            keystrokes: 2000,
            path: "src/a:b.ts".into(),
        };
        let open = Scenario::Open {
            path: "файл 1.ts".into(),
        };
        let search = Scenario::Search {
            query: "главная:12".into(),
        };
        let with_server = |scenario: &Scenario| Scenario::WithServer(Box::new(scenario.clone()));
        let (typing_with_server, open_with_server) = (with_server(&typing), with_server(&open));
        for (argument, scenario) in [
            ("typing:2000:src/a:b.ts", typing),
            ("open:файл 1.ts", open),
            ("search:главная:12", search),
            ("server:typing:2000:src/a:b.ts", typing_with_server),
            ("server:open:файл 1.ts", open_with_server.clone()),
            (
                "git:typing:2000:src/a:b.ts",
                Scenario::WithGit(Box::new(typing_with_server_inner())),
            ),
            (
                "terminal:git:open:файл 1.ts",
                Scenario::WithTerminal(Box::new(Scenario::WithGit(Box::new(Scenario::Open {
                    path: "файл 1.ts".into(),
                })))),
            ),
            (
                "stream:yes:typing:2000:src/a:b.ts",
                Scenario::WithStream {
                    stream: Stream::Yes,
                    inner: Box::new(typing_with_server_inner()),
                },
            ),
            (
                "stream:cat:../big file.txt:open:файл 1.ts",
                Scenario::WithStream {
                    stream: Stream::Cat("../big file.txt".into()),
                    inner: Box::new(Scenario::Open {
                        path: "файл 1.ts".into(),
                    }),
                },
            ),
        ] {
            for args in [
                ["--benchmark", argument, "/work/app"],
                ["/work/app", "--benchmark", argument],
            ] {
                let expected = Options {
                    project: Some(PathBuf::from("/work/app")),
                    report_startup: false,
                    benchmark: Some(scenario.clone()),
                    safe_mode: false,
                };
                assert_eq!(parse_strs(&args), Ok(Parsed::Run(expected)));
            }
        }
        for wrong in [
            "",
            "typing",
            "typing:a.ts",
            "typing:0:a.ts",
            "typing:-1:a.ts",
            "typing:5:",
            "open",
            "open:",
            "search:",
            "close:a.ts",
            "server:",
            "server:search:a",
            "server:server:open:a.ts",
            "server:open:",
            "git:",
            "git:typing",
            "terminal:",
            "stream:",
            "stream:no:typing:5:a.ts",
            "stream:cat::typing:5:a.ts",
            "stream:cat:a.txt",
            "plugins:",
            "plugins:3",
            "plugins:0:open:a.ts",
            "plugins:x:open:a.ts",
            "plugins:3:",
            "wake:",
            "wake:a.b.go,",
            "wake:a.b.go,,c.d.go",
            "reload:",
            "reload:5",
            "reload:0:a.b.go",
            "reload:5:",
        ] {
            let error = ParseError::UnknownScenario(wrong.into());
            assert_eq!(parse_strs(&["--benchmark", wrong]), Err(error), "{wrong}");
        }
        let error = ParseError::UnknownScenario(String::new());
        assert_eq!(parse_strs(&["/work/app", "--benchmark"]), Err(error));
    }

    /// UI-8: the executable of the bundle is the binary: a number of the process that the system may add is
    /// not an option.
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
            help().starts_with("Usage: webcyclone [OPTIONS] [PROJECT_DIR]\n"),
            "{}",
            help()
        );
        for option in ["--help", "--version", "--report-startup", "--benchmark"] {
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
        let error = ParseError::UnknownScenario("close:a.ts".into()).to_string();
        assert_eq!(
            error,
            "`close:a.ts` is not typing:KEYSTROKES:PATH, open:PATH, search:QUERY, one of the first \
             two after server:, or another one after git:, terminal:, stream:yes: or stream:cat:PATH:"
        );
    }
}

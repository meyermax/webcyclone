//! Bench mode of the prototype (stage 0, step 4): `--bench-*` flags turn a
//! normal launch into one measured scenario that writes its numbers to a
//! JSON file and quits. `scripts/bench.sh` runs all scenarios and merges the
//! files with `--bench-summarize`.
//!
//! The method is in `docs/plans/stage-0/research-lsp-bench.md`, section C.
//! Frame and input timings come from GPUI's own profiler (feature `profiler`
//! of `gpui-pre`), not from instrumentation of ours.
//!
//! A scenario is a label plus a launch. Without `--bench-lsp` the measured
//! code does not look at the language server: the script switches it off
//! with `WEBCYCLONE_TS_LSP=off`. With `--bench-lsp` the scenario first waits
//! for the server and then measures next to it, see [`lsp`].

mod driver;
mod frames;
mod lsp;
mod report;
mod stats;
mod summary;
mod sys;

use std::{path::PathBuf, time::Duration};

pub use driver::{Session, mark};
pub use lsp::LspMode;
pub use summary::summarize_dir;
pub use sys::ProcessClock;

pub const USAGE: &str = "\
Bench mode (one scenario per launch, see scripts/bench.sh):
  --bench-scenario <NAME>   startup | memory | typing | open | tour
  --bench-out <FILE>        where to write the JSON result (required)
  --bench-label <NAME>      name of this run in the summary (default: the scenario)
  --bench-settle-ms <MS>    idle time before measuring (default 1500, memory 5000)
  --bench-keystrokes <N>    typing: synthetic keystrokes to send (default 2000)
  --bench-line <N>          typing: put the cursor on this 1-based line first
  --bench-lsp <MODE>        typing, memory: measure with the language server.
                            running: the server answers while keys are typed
                            popup:   typing only; counts the keystrokes pressed
                                     while the completion menu is open
                            stopped: typing only; the server is suspended with
                                     SIGSTOP (kill -STOP) during the typing
  --bench-file <FILE>       open: the file to open and close repeatedly
  --bench-runs <N>          open: how many times to open the file (default 20)
  --bench-hold-ms <MS>      memory: keep running after the result is written,
                            so the script can run vmmap (default 0)
  --bench-timeout-ms <MS>   give up waiting for a frame after this (default 60000)
  --bench-summarize <DIR>   no window: merge the results in DIR into
                            summary.json and summary.md";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scenario {
    /// Process start to the first presented frame and to the ready window.
    Startup,
    /// Memory footprint with the project and one file open.
    Memory,
    /// Input latency of synthetic keystrokes in the opened file.
    Typing,
    /// Time to open one file, repeated.
    Open,
    /// Not a measurement: a scripted walk through the big-file check of
    /// step 2 in the live window (open from the tree, scroll, type).
    Tour,
}

impl Scenario {
    pub fn name(self) -> &'static str {
        match self {
            Scenario::Startup => "startup",
            Scenario::Memory => "memory",
            Scenario::Typing => "typing",
            Scenario::Open => "open",
            Scenario::Tour => "tour",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        [
            Scenario::Startup,
            Scenario::Memory,
            Scenario::Typing,
            Scenario::Open,
            Scenario::Tour,
        ]
        .into_iter()
        .find(|scenario| scenario.name() == name)
    }
}

/// One measured launch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BenchOptions {
    pub scenario: Scenario,
    pub out: PathBuf,
    pub label: String,
    pub settle: Duration,
    pub keystrokes: usize,
    /// 1-based line for the cursor before typing.
    pub line: Option<u32>,
    /// Measure with the language server in this state; `None`: the scenario
    /// does not look at the server.
    pub lsp: Option<LspMode>,
    /// The file the `open` scenario opens and closes.
    pub file: Option<PathBuf>,
    pub runs: usize,
    pub hold: Duration,
    pub timeout: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    Scenario(BenchOptions),
    /// Merge the result files of a directory; no window is opened.
    Summarize(PathBuf),
}

/// The command line split into the bench part and everything else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    /// `None` for a normal launch.
    pub mode: Option<Mode>,
    /// The arguments that are not bench flags, in order, for `cli::parse`.
    pub rest: Vec<String>,
}

/// Takes the `--bench-*` flags out of the arguments after the program name.
/// Values are given as `--flag value` or `--flag=value`.
pub fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let mut rest = Vec::new();
    let mut flags: Vec<(String, String)> = Vec::new();

    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if !arg.starts_with("--bench-") {
            rest.push(arg);
            continue;
        }
        let (name, value) = match arg.split_once('=') {
            Some((name, value)) => (name.to_string(), value.to_string()),
            None => {
                let value = args
                    .next()
                    .filter(|value| !value.starts_with("--"))
                    .ok_or_else(|| format!("option `{arg}` needs a value"))?;
                (arg, value)
            }
        };
        if flags.iter().any(|(seen, _)| *seen == name) {
            return Err(format!("option `{name}` is given twice"));
        }
        flags.push((name, value));
    }

    if flags.is_empty() {
        return Ok(Args { mode: None, rest });
    }

    let mut take = |name: &str| {
        let index = flags.iter().position(|(flag, _)| flag == name)?;
        Some(flags.remove(index).1)
    };

    let summarize = take("--bench-summarize");
    let scenario = take("--bench-scenario");
    let mode = match (summarize, scenario) {
        (Some(_), Some(_)) => {
            return Err("`--bench-summarize` cannot be combined with `--bench-scenario`".into());
        }
        (Some(dir), None) => Mode::Summarize(PathBuf::from(dir)),
        (None, None) => return Err("bench options need `--bench-scenario <NAME>`".into()),
        (None, Some(name)) => {
            let scenario = Scenario::from_name(&name).ok_or_else(|| {
                format!("unknown scenario `{name}`, expected startup, memory, typing, open or tour")
            })?;
            let out = take("--bench-out")
                .map(PathBuf::from)
                .ok_or("`--bench-scenario` needs `--bench-out <FILE>`")?;
            let default_settle = match scenario {
                Scenario::Memory => 5000,
                _ => 1500,
            };
            let file = take("--bench-file").map(PathBuf::from);
            if scenario == Scenario::Open && file.is_none() {
                return Err("scenario `open` needs `--bench-file <FILE>`".into());
            }
            let lsp = match take("--bench-lsp") {
                Some(name) => Some(LspMode::from_name(&name).ok_or_else(|| {
                    format!(
                        "unknown `--bench-lsp` mode `{name}`, expected {}",
                        LspMode::NAMES
                    )
                })?),
                None => None,
            };
            match (scenario, lsp) {
                (_, None) | (Scenario::Typing, _) | (Scenario::Memory, Some(LspMode::Running)) => {}
                (Scenario::Memory, Some(mode)) => {
                    return Err(format!(
                        "`--bench-lsp {}` applies to the typing scenario only",
                        mode.name()
                    ));
                }
                (_, Some(_)) => {
                    return Err(format!(
                        "`--bench-lsp` applies to the typing and memory scenarios, not to `{name}`"
                    ));
                }
            }
            Mode::Scenario(BenchOptions {
                scenario,
                out,
                lsp,
                label: take("--bench-label").unwrap_or_else(|| scenario.name().to_string()),
                settle: millis_flag(
                    take("--bench-settle-ms"),
                    "--bench-settle-ms",
                    default_settle,
                )?,
                keystrokes: count_flag(take("--bench-keystrokes"), "--bench-keystrokes", 2000)?,
                line: match take("--bench-line") {
                    Some(value) => Some(count_flag(Some(value), "--bench-line", 1)? as u32),
                    None => None,
                },
                file,
                runs: count_flag(take("--bench-runs"), "--bench-runs", 20)?,
                hold: millis_flag(take("--bench-hold-ms"), "--bench-hold-ms", 0)?,
                timeout: millis_flag(take("--bench-timeout-ms"), "--bench-timeout-ms", 60_000)?,
            })
        }
    };

    // Whatever is left was not consumed: an unknown flag, or one that does
    // not apply to the mode.
    if let Some((name, _)) = flags.first() {
        return Err(match mode {
            Mode::Summarize(_) => {
                format!("option `{name}` cannot be combined with `--bench-summarize`")
            }
            Mode::Scenario(_) => format!("unknown option `{name}`"),
        });
    }

    Ok(Args {
        mode: Some(mode),
        rest,
    })
}

fn millis_flag(value: Option<String>, name: &str, default: u64) -> Result<Duration, String> {
    let millis = match value {
        Some(value) => value.parse::<u64>().map_err(|_| {
            format!("option `{name}` needs a number of milliseconds, got `{value}`")
        })?,
        None => default,
    };
    Ok(Duration::from_millis(millis))
}

/// A count that must be at least 1.
fn count_flag(value: Option<String>, name: &str, default: usize) -> Result<usize, String> {
    match value {
        Some(value) => value
            .parse::<usize>()
            .ok()
            .filter(|count| *count >= 1)
            .ok_or_else(|| format!("option `{name}` needs a positive number, got `{value}`")),
        None => Ok(default),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Args, String> {
        parse_args(args.iter().map(|arg| arg.to_string()))
    }

    fn scenario(args: &[&str]) -> BenchOptions {
        match parse(args).unwrap().mode {
            Some(Mode::Scenario(options)) => options,
            other => panic!("expected a scenario, got {other:?}"),
        }
    }

    #[test]
    fn qa_1_bench_flags_without_bench_options_leave_the_command_line_untouched() {
        assert_eq!(
            parse(&["/work/app", "src/main.ts"]),
            Ok(Args {
                mode: None,
                rest: vec!["/work/app".into(), "src/main.ts".into()],
            })
        );
        // Flags of the normal command line are not ours to judge.
        assert_eq!(parse(&["--help"]).unwrap().rest, ["--help"]);
    }

    #[test]
    fn qa_1_bench_flags_scenario_gets_defaults_and_keeps_positional_arguments() {
        let args = parse(&[
            "/work/app",
            "--bench-scenario",
            "typing",
            "big.ts",
            "--bench-out=/tmp/typing.json",
        ])
        .unwrap();

        assert_eq!(args.rest, ["/work/app", "big.ts"]);
        assert_eq!(
            args.mode,
            Some(Mode::Scenario(BenchOptions {
                scenario: Scenario::Typing,
                out: PathBuf::from("/tmp/typing.json"),
                label: "typing".into(),
                settle: Duration::from_millis(1500),
                keystrokes: 2000,
                line: None,
                lsp: None,
                file: None,
                runs: 20,
                hold: Duration::ZERO,
                timeout: Duration::from_secs(60),
            }))
        );
    }

    #[test]
    fn qa_1_bench_flags_every_option_is_parsed() {
        let options = scenario(&[
            "--bench-scenario=open",
            "--bench-out",
            "out.json",
            "--bench-label",
            "open-big",
            "--bench-settle-ms",
            "250",
            "--bench-keystrokes",
            "3000",
            "--bench-line",
            "54500",
            "--bench-file",
            "/fixtures/big.ts",
            "--bench-runs",
            "5",
            "--bench-hold-ms",
            "60000",
            "--bench-timeout-ms",
            "9000",
        ]);

        assert_eq!(options.scenario, Scenario::Open);
        assert_eq!(options.label, "open-big");
        assert_eq!(options.settle, Duration::from_millis(250));
        assert_eq!(options.keystrokes, 3000);
        assert_eq!(options.line, Some(54500));
        assert_eq!(options.file, Some(PathBuf::from("/fixtures/big.ts")));
        assert_eq!(options.runs, 5);
        assert_eq!(options.hold, Duration::from_secs(60));
        assert_eq!(options.timeout, Duration::from_secs(9));
    }

    #[test]
    fn qa_1_bench_flags_every_scenario_name_round_trips() {
        for name in ["startup", "memory", "typing", "open", "tour"] {
            let options = scenario(&[
                "--bench-scenario",
                name,
                "--bench-out",
                "x.json",
                "--bench-file",
                "f.ts",
            ]);
            assert_eq!(options.scenario.name(), name);
            assert_eq!(options.label, name);
        }
    }

    #[test]
    fn qa_1_bench_flags_memory_settles_longer_by_default() {
        let options = scenario(&["--bench-scenario", "memory", "--bench-out", "m.json"]);
        assert_eq!(options.settle, Duration::from_secs(5));
        assert_eq!(options.label, "memory");
    }

    #[test]
    fn qa_1_bench_flags_summarize_takes_a_directory_and_nothing_else() {
        assert_eq!(
            parse(&["--bench-summarize", "/tmp/results"]).unwrap().mode,
            Some(Mode::Summarize(PathBuf::from("/tmp/results")))
        );
        assert!(parse(&["--bench-summarize", "/tmp/r", "--bench-runs", "3"]).is_err());
        assert!(parse(&["--bench-summarize", "/tmp/r", "--bench-scenario", "open"]).is_err());
    }

    #[test]
    fn qa_1_bench_flags_mistakes_are_reported_not_guessed() {
        let cases: &[(&[&str], &str)] = &[
            (&["--bench-out", "x.json"], "need `--bench-scenario"),
            (&["--bench-scenario", "typing"], "needs `--bench-out"),
            (
                &["--bench-scenario", "warp", "--bench-out", "x"],
                "unknown scenario `warp`",
            ),
            (
                &["--bench-scenario", "open", "--bench-out", "x"],
                "needs `--bench-file",
            ),
            (&["--bench-scenario"], "needs a value"),
            (&["--bench-scenario", "--bench-out", "x"], "needs a value"),
            (
                &[
                    "--bench-scenario",
                    "typing",
                    "--bench-out",
                    "x",
                    "--bench-keystrokes",
                    "0",
                ],
                "positive number",
            ),
            (
                &[
                    "--bench-scenario",
                    "typing",
                    "--bench-out",
                    "x",
                    "--bench-settle-ms",
                    "soon",
                ],
                "number of milliseconds",
            ),
            (
                &[
                    "--bench-scenario",
                    "typing",
                    "--bench-out",
                    "x",
                    "--bench-warp",
                    "9",
                ],
                "unknown option `--bench-warp`",
            ),
            (
                &[
                    "--bench-scenario",
                    "typing",
                    "--bench-scenario",
                    "open",
                    "--bench-out",
                    "x",
                ],
                "given twice",
            ),
        ];
        for (args, expected) in cases {
            let error = parse(args).expect_err(&format!("{args:?} must be rejected"));
            assert!(error.contains(expected), "{args:?}: {error}");
        }
    }

    #[test]
    fn ar_4_bench_flags_lsp_mode_is_parsed_for_typing_and_memory() {
        for (name, mode) in [
            ("running", LspMode::Running),
            ("popup", LspMode::Popup),
            ("stopped", LspMode::Stopped),
        ] {
            let options = scenario(&[
                "--bench-scenario",
                "typing",
                "--bench-out",
                "x.json",
                "--bench-lsp",
                name,
            ]);
            assert_eq!(options.lsp, Some(mode));
        }
        let memory = scenario(&[
            "--bench-scenario=memory",
            "--bench-out=m.json",
            "--bench-lsp=running",
        ]);
        assert_eq!(memory.lsp, Some(LspMode::Running));
        assert_eq!(memory.settle, Duration::from_secs(5));
    }

    #[test]
    fn ar_4_bench_flags_lsp_mode_is_rejected_where_it_means_nothing() {
        let cases: &[(&[&str], &str)] = &[
            (
                &[
                    "--bench-scenario",
                    "typing",
                    "--bench-out",
                    "x",
                    "--bench-lsp",
                    "paused",
                ],
                "unknown `--bench-lsp` mode `paused`, expected running, popup or stopped",
            ),
            (
                &[
                    "--bench-scenario",
                    "memory",
                    "--bench-out",
                    "x",
                    "--bench-lsp",
                    "stopped",
                ],
                "`--bench-lsp stopped` applies to the typing scenario only",
            ),
            (
                &[
                    "--bench-scenario",
                    "memory",
                    "--bench-out",
                    "x",
                    "--bench-lsp",
                    "popup",
                ],
                "`--bench-lsp popup` applies to the typing scenario only",
            ),
            (
                &[
                    "--bench-scenario",
                    "startup",
                    "--bench-out",
                    "x",
                    "--bench-lsp",
                    "running",
                ],
                "not to `startup`",
            ),
            (
                &[
                    "--bench-scenario",
                    "open",
                    "--bench-out",
                    "x",
                    "--bench-file",
                    "f.ts",
                    "--bench-lsp",
                    "running",
                ],
                "not to `open`",
            ),
            (
                &["--bench-summarize", "/tmp/r", "--bench-lsp", "running"],
                "cannot be combined with `--bench-summarize`",
            ),
        ];
        for (args, expected) in cases {
            let error = parse(args).expect_err(&format!("{args:?} must be rejected"));
            assert!(error.contains(expected), "{args:?}: {error}");
        }
    }
}

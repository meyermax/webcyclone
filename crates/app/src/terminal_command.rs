//! The command `webcyclone` of a terminal (U20, UI-175, docs/decisions/0190): opens files and projects in the program
//! that runs, and starts it when none does. No window starts in this process.
//!
//! The command is a script that WebCyclone puts into a directory of `PATH` ([`crate::launcher`]). It runs the binary of
//! the program with [`MARK`] before the arguments of the person: without the mark the binary is the program itself, as
//! the system starts it, and one that is built and run from its sources never sends its project to the installed one.
//!
//! The program that runs is found by its socket, as `webcyclone ctl` finds it. With the control API turned off
//! (`app.control-api`) there is none: then the system gives the paths, which has no words for a line.

use std::{
    ffi::{OsStr, OsString},
    fmt,
    os::unix::process::CommandExt as _,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use rust_i18n::t;
use webcyclone_control_api::person::{self, OpenPath, OpenPathsInput};
use webcyclone_core::{ErrorCode, Paths, api::errors::ApiError};

use crate::{cli, control};

/// The first argument of the binary when the script runs it.
pub const MARK: &str = "--from-terminal";

const DONE: u8 = 0;
const FAILED: u8 = 1;

/// How long a program that was started may take until it answers, and how often it is asked.
const PATIENCE: Duration = Duration::from_secs(30);
const INTERVAL: Duration = Duration::from_millis(100);

/// What the arguments ask for.
#[derive(Debug, PartialEq, Eq)]
enum Asked {
    Help,
    Version,
    /// `webcyclone ctl …`: the arguments after `ctl`.
    Ctl(Vec<OsString>),
    /// Without a path the program only comes to the front.
    Open(Vec<OpenPath>),
}

/// Why the arguments are wrong.
#[derive(Debug, PartialEq, Eq)]
enum Wrong {
    UnknownOption(String),
    /// An option whose value is not a number from one.
    NoNumber(String),
    /// `--line` or `--column` without a path.
    NoPath(String),
    NotThere(PathBuf),
    NotUtf8(PathBuf),
}

impl fmt::Display for Wrong {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::UnknownOption(option) => t!("cli.unknown_option", option = option),
            Self::NoNumber(option) => t!("terminal_command.no_number", option = option),
            Self::NoPath(option) => t!("terminal_command.no_path", option = option),
            Self::NotThere(path) => t!("terminal_command.not_there", path = path.display()),
            Self::NotUtf8(path) => t!("terminal_command.not_utf8", path = path.display()),
        };
        f.write_str(&message)
    }
}

/// Reads the arguments after [`MARK`]. A path may end with a place, as compilers and `grep` print it: `f.ts:12:3`,
/// `f.ts:12:`; a file that has such a name is itself. `--line` and `--column` are of the path after them.
fn parse(args: &[OsString], cwd: &Path) -> Result<Asked, Wrong> {
    if args.first().is_some_and(|first| first == "ctl") {
        return Ok(Asked::Ctl(args[1..].to_vec()));
    }
    let mut paths: Vec<OpenPath> = Vec::new();
    let mut line: Option<(String, u32)> = None;
    let mut column: Option<(String, u32)> = None;
    let mut has_options = true;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy();
        if !has_options || !text.starts_with('-') {
            let mut path = path_of(arg, cwd)?;
            path.line = line.take().map(|it| it.1).or(path.line);
            path.column = column.take().map(|it| it.1).or(path.column);
            paths.push(path);
            continue;
        }
        let (option, value) = match text.split_once('=') {
            Some((option, value)) => (option, Some(value.to_owned())),
            None => (&*text, None),
        };
        let number = match option {
            "--" => {
                has_options = false;
                continue;
            }
            "-h" | "--help" => return Ok(Asked::Help),
            "-V" | "--version" => return Ok(Asked::Version),
            "-l" | "--line" => &mut line,
            "-c" | "--column" => &mut column,
            _ => return Err(Wrong::UnknownOption(text.into_owned())),
        };
        let next = || args.next().map(|next| next.to_string_lossy().into_owned());
        let value = value.or_else(next).and_then(|value| value.parse().ok());
        let value = value.filter(|value| *value > 0);
        let value = value.ok_or_else(|| Wrong::NoNumber(option.to_owned()))?;
        *number = Some((option.to_owned(), value));
    }
    match line.or(column) {
        Some((option, _)) => Err(Wrong::NoPath(option)),
        None => Ok(Asked::Open(paths)),
    }
}

/// The path of an argument, with its place. What is not on the disk is refused: the program would open nothing.
fn path_of(arg: &OsStr, cwd: &Path) -> Result<OpenPath, Wrong> {
    let text = arg.to_string_lossy();
    let whole = std::iter::once((arg, None, None));
    let with_a_place = places(&text).map(|(path, line, column)| (OsStr::new(path), line, column));
    let there = whole
        .chain(with_a_place)
        .map(|(path, line, column)| (cwd.join(path), line, column))
        .find(|(path, ..)| path.exists());
    let (path, line, column) = there.ok_or_else(|| Wrong::NotThere(cwd.join(arg)))?;
    match path.into_os_string().into_string() {
        Ok(path) => Ok(OpenPath { path, line, column }),
        Err(path) => Err(Wrong::NotUtf8(path.into())),
    }
}

/// The ways to read a text as a path with a line, or with a line and a column.
fn places(text: &str) -> impl Iterator<Item = (&str, Option<u32>, Option<u32>)> {
    let text = text.strip_suffix(':').unwrap_or(text);
    let number = |text: &str| text.parse::<u32>().ok().filter(|number| *number > 0);
    let last = text
        .rsplit_once(':')
        .and_then(|(path, last)| Some((path, number(last)?)));
    let both = last.and_then(|(rest, column)| {
        let (path, line) = rest.rsplit_once(':')?;
        Some((path, Some(number(line)?), Some(column)))
    });
    let line = last.map(|(path, line)| (path, Some(line), None));
    both.into_iter().chain(line)
}

/// Runs the command with the arguments after [`MARK`]; the code of the exit.
pub fn run(args: &[OsString]) -> u8 {
    let cwd = std::env::current_dir().unwrap_or_default();
    let paths = match parse(args, &cwd) {
        Ok(Asked::Help) => {
            println!("{}", t!("terminal_command.help"));
            return DONE;
        }
        Ok(Asked::Version) => {
            println!("{}", cli::version());
            return DONE;
        }
        Ok(Asked::Ctl(args)) => return crate::ctl::run(&args),
        Ok(Asked::Open(paths)) => paths,
        Err(wrong) => {
            eprintln!("{}", t!("cli.error", reason = wrong));
            return cli::WRONG_ARGUMENTS;
        }
    };
    match Program::of_this_binary().and_then(|program| program.open(paths)) {
        Ok(()) => DONE,
        Err(error) => {
            let reason = format!("{}; {}", error.message, error.fix);
            eprintln!("{}", t!("cli.error", reason = reason));
            FAILED
        }
    }
}

/// The program of this binary, which runs or is to be started.
struct Program {
    binary: PathBuf,
    data: PathBuf,
    /// The control API is on: the program answers here.
    answers: bool,
}

impl Program {
    fn of_this_binary() -> Result<Self, ApiError> {
        let paths = Paths::of_user()?;
        let binary = std::env::current_exe().and_then(|binary| binary.canonicalize());
        Ok(Self {
            binary: binary.map_err(|error| not_started(&error))?,
            data: paths.data_dir().to_owned(),
            answers: control::switched_on(Some(&paths.settings())),
        })
    }

    fn open(&self, paths: Vec<OpenPath>) -> Result<(), ApiError> {
        if !self.answers {
            return self.open_by_the_system(&paths);
        }
        let input = OpenPathsInput { paths };
        match person::ask_to_open(&self.data, &input) {
            Err(error) if error.code == ErrorCode::ControlNotRunning.as_str() => {}
            answer => {
                // The system lets no program bring itself to the front: it is asked to.
                if answer.is_ok() && bundle_of(&self.binary).is_some() {
                    let _ = started(self.start());
                }
                return answer;
            }
        }
        started(self.start())?;
        let since = Instant::now();
        loop {
            match person::ask_to_open(&self.data, &input) {
                Err(error) if error.code != ErrorCode::ControlNotRunning.as_str() => {
                    return Err(error);
                }
                Err(_) if since.elapsed() > PATIENCE => return Err(silent()),
                Err(_) => std::thread::sleep(INTERVAL),
                Ok(()) => return Ok(()),
            }
        }
    }

    /// The command that starts the program apart from the terminal, or brings the installed one that runs to the front.
    fn start(&self) -> Command {
        match bundle_of(&self.binary) {
            Some(bundle) => by_the_system(bundle),
            None => {
                let mut command = Command::new(&self.binary);
                let nothing = Stdio::null;
                command.stdin(nothing()).stdout(nothing()).stderr(nothing());
                command.process_group(0);
                command
            }
        }
    }

    /// The control API is off: the system gives the paths to the installed program, without the places.
    fn open_by_the_system(&self, paths: &[OpenPath]) -> Result<(), ApiError> {
        let bundle = bundle_of(&self.binary).ok_or_else(does_not_answer)?;
        let mut command = by_the_system(bundle);
        command.args(paths.iter().map(|it| &it.path));
        started(command)?;
        if paths.iter().any(|it| it.line.is_some()) {
            eprintln!("{}", t!("terminal_command.without_the_line"));
        }
        Ok(())
    }
}

fn by_the_system(bundle: &Path) -> Command {
    let mut command = Command::new("/usr/bin/open");
    command.arg("-a").arg(bundle);
    command
}

/// The bundle of macOS a binary is in: `WebCyclone.app` of `WebCyclone.app/Contents/MacOS/webcyclone`.
fn bundle_of(binary: &Path) -> Option<&Path> {
    let folder = binary.parent().filter(|it| it.ends_with("Contents/MacOS"));
    let bundle = folder?.parent()?.parent()?;
    let is_one = bundle.extension().is_some_and(|it| it == "app");
    is_one.then_some(bundle)
}

/// Runs a command that starts the program: the one of the system ends at once, the program itself goes on.
fn started(mut command: Command) -> Result<(), ApiError> {
    let is_of_the_system = command.get_program() == "/usr/bin/open";
    let mut child = command.spawn().map_err(|error| not_started(&error))?;
    if !is_of_the_system {
        return Ok(());
    }
    match child.wait() {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(not_started(&status)),
        Err(error) => Err(not_started(&error)),
    }
}

fn failed(message: String, fix: String) -> ApiError {
    let place = t!("terminal_command.place");
    ErrorCode::ControlNotRunning.error(place, message, t!("terminal_command.expected"), fix)
}

fn not_started(reason: &dyn fmt::Display) -> ApiError {
    failed(
        t!("terminal_command.not_started", reason = reason).into_owned(),
        t!("terminal_command.start_it").into_owned(),
    )
}

fn silent() -> ApiError {
    let seconds = PATIENCE.as_secs();
    failed(
        t!("terminal_command.silent", seconds = seconds).into_owned(),
        t!("terminal_command.look_at_it").into_owned(),
    )
}

fn does_not_answer() -> ApiError {
    failed(
        t!("terminal_command.api_is_off").into_owned(),
        t!("terminal_command.turn_it_on", setting = control::SETTING).into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    fn path(cwd: &Path, name: &str, line: Option<u32>, column: Option<u32>) -> OpenPath {
        let path = cwd.join(name).to_str().unwrap().to_owned();
        OpenPath { path, line, column }
    }

    /// U20, UI-175: a path has its place in the options before it or after a colon, as compilers and `grep` print it; a
    /// file whose name looks so is itself; without a path the program comes to the front.
    #[test]
    fn u20_ui175_a_path_has_a_line_and_a_column() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path();
        for name in ["f.ts", "g.ts", "odd:7", "-dash"] {
            std::fs::write(cwd.join(name), "").unwrap();
        }
        let opens = |args: &[&str]| match parse(&strings(args), cwd) {
            Ok(Asked::Open(paths)) => paths,
            other => panic!("{args:?}: {other:?}"),
        };
        let one = |name, line, column| vec![path(cwd, name, line, column)];
        assert_eq!(opens(&[]), []);
        assert_eq!(opens(&["f.ts"]), one("f.ts", None, None));
        assert_eq!(opens(&["f.ts:12"]), one("f.ts", Some(12), None));
        assert_eq!(opens(&["f.ts:12:"]), one("f.ts", Some(12), None));
        assert_eq!(opens(&["f.ts:12:3"]), one("f.ts", Some(12), Some(3)));
        assert_eq!(opens(&["f.ts:12:3:"]), one("f.ts", Some(12), Some(3)));
        assert_eq!(opens(&["odd:7"]), one("odd:7", None, None));
        assert_eq!(opens(&["odd:7:3"]), one("odd:7", Some(3), None));
        let options = ["--line", "12", "--column=3", "f.ts"];
        assert_eq!(opens(&options), one("f.ts", Some(12), Some(3)));
        assert_eq!(opens(&["-l", "2", "f.ts:9"]), one("f.ts", Some(2), None));
        assert_eq!(opens(&["--", "-dash"]), one("-dash", None, None));
        let two = [
            path(cwd, "f.ts", Some(2), None),
            path(cwd, "g.ts", None, None),
        ];
        assert_eq!(opens(&["--line", "2", "f.ts", "g.ts"]), two);
        let absolute = cwd.join("f.ts:4");
        let absolute = absolute.to_str().unwrap();
        assert_eq!(opens(&[absolute]), one("f.ts", Some(4), None));
    }

    /// U20: what is wrong is said before the program is asked.
    #[test]
    fn u20_wrong_arguments_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("f.ts"), "").unwrap();
        let wrong = |args: &[&str]| parse(&strings(args), dir.path()).unwrap_err();
        let not_there = |name: &str| Wrong::NotThere(dir.path().join(name));
        assert_eq!(wrong(&["g.ts"]), not_there("g.ts"));
        assert_eq!(wrong(&["g.ts:3"]), not_there("g.ts:3"));
        assert_eq!(wrong(&["f.ts:0"]), not_there("f.ts:0"));
        assert_eq!(wrong(&["f.ts:x"]), not_there("f.ts:x"));
        assert_eq!(wrong(&["--wide"]), Wrong::UnknownOption("--wide".into()));
        for args in [&["--line"][..], &["--line", "x"], &["--line", "0", "f.ts"]] {
            assert_eq!(wrong(args), Wrong::NoNumber("--line".into()), "{args:?}");
        }
        let after = wrong(&["f.ts", "--line", "3"]);
        assert_eq!(after, Wrong::NoPath("--line".into()));
        let said = after.to_string();
        assert!(
            said.contains("`--line`") && said.contains("before"),
            "{said}"
        );
    }

    /// U20, AG-1: the command of the terminal is the one of `ctl` too, and says its help and its version.
    #[test]
    fn u20_the_command_has_ctl_and_its_help() {
        let asked = |args: &[&str]| parse(&strings(args), Path::new("/")).unwrap();
        let rest = strings(&["app.info", "--help"]);
        assert_eq!(asked(&["ctl", "app.info", "--help"]), Asked::Ctl(rest));
        assert_eq!(asked(&["--help"]), Asked::Help);
        assert_eq!(asked(&["-V"]), Asked::Version);
        let help = t!("terminal_command.help");
        assert!(help.starts_with("Usage: webcyclone "), "{help}");
        for option in ["--line", "--column", "--help", "--version", "ctl"] {
            assert!(help.contains(option), "{option}: {help}");
        }
    }

    /// U20: the installed program is started and brought to the front by the system, another one is a process of its own.
    #[test]
    fn u20_the_program_starts_apart_from_the_terminal() {
        let start = |binary: &str| {
            let program = Program {
                binary: binary.into(),
                data: PathBuf::new(),
                answers: true,
            };
            let command = program.start();
            let args: Vec<_> = command.get_args().map(OsStr::to_owned).collect();
            (command.get_program().to_owned(), args)
        };
        assert_eq!(
            start("/Applications/WebCyclone.app/Contents/MacOS/webcyclone"),
            (
                "/usr/bin/open".into(),
                strings(&["-a", "/Applications/WebCyclone.app"])
            )
        );
        for binary in [
            "/work/target/debug/webcyclone",
            "/x/Contents/MacOS/webcyclone",
        ] {
            assert_eq!(start(binary), (binary.into(), vec![]));
        }
    }

    /// U20: with the control API off a program that is not installed cannot be told: the person reads which setting.
    #[test]
    fn u20_without_the_control_api_the_person_is_told() {
        let program = Program {
            binary: "/work/target/debug/webcyclone".into(),
            data: PathBuf::new(),
            answers: false,
        };
        let error = program.open(Vec::new()).unwrap_err();
        assert!(error.fix.contains(control::SETTING), "{error:?}");
    }
}

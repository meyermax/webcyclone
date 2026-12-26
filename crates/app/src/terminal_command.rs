//! The command `webcyclone` of a terminal (U20, U49, UI-175, UI-176, docs/decisions/0190): opens files and projects in the
//! program that runs, and starts it when none does; compares two files (`diff`), opens the result of a merge (`merge`),
//! and waits until the person is done (`--wait`), as git needs it of an editor. No window starts in this process.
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
use webcyclone_control_api::person::{self, Ended, OpenPath, OpenPathsInput, Opened};
use webcyclone_core::{ErrorCode, Paths, api::errors::ApiError};

use crate::{cli, control, merge::Merge};

/// The first argument of the binary when the script runs it.
pub const MARK: &str = "--from-terminal";

const DIFF: &str = "diff";
const MERGE: &str = "merge";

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
    Open {
        paths: Vec<OpenPath>,
        /// The command ends when the person closed them.
        waits: bool,
    },
    Merge(Merge),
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
    /// `diff` or `merge` with another number of files.
    Files(&'static str),
    NotAFile(PathBuf),
}

impl fmt::Display for Wrong {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::UnknownOption(option) => t!("cli.unknown_option", option = option),
            Self::NoNumber(option) => t!("terminal_command.no_number", option = option),
            Self::NoPath(option) => t!("terminal_command.no_path", option = option),
            Self::NotThere(path) => t!("terminal_command.not_there", path = path.display()),
            Self::NotUtf8(path) => t!("terminal_command.not_utf8", path = path.display()),
            Self::Files(DIFF) => t!("terminal_command.files_of_diff"),
            Self::Files(_) => t!("terminal_command.files_of_merge"),
            Self::NotAFile(path) => t!("terminal_command.not_a_file", path = path.display()),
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
    if let Some(command) = [DIFF, MERGE]
        .into_iter()
        .find(|it| args.first().is_some_and(|arg| arg == it))
    {
        return of_files(command, &args[1..], cwd);
    }
    let mut waits = false;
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
            "-w" | "--wait" if value.is_none() => {
                waits = true;
                continue;
            }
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
        None if waits && paths.is_empty() => Err(Wrong::NoPath("--wait".into())),
        None => Ok(Asked::Open { paths, waits }),
    }
}

/// `webcyclone diff` and `webcyclone merge`: the arguments after the word. They always wait: git deletes the files it
/// gives when the command ends.
fn of_files(command: &'static str, args: &[OsString], cwd: &Path) -> Result<Asked, Wrong> {
    let mut files = Vec::new();
    let mut has_options = true;
    for arg in args {
        let text = arg.to_string_lossy();
        if !has_options || !text.starts_with('-') {
            files.push(cwd.join(arg));
            continue;
        }
        match &*text {
            "--" => has_options = false,
            "-h" | "--help" => return Ok(Asked::Help),
            "-w" | "--wait" => {}
            _ => return Err(Wrong::UnknownOption(text.into_owned())),
        }
    }
    let is_file = |path: &Path| match std::fs::metadata(path) {
        Ok(found) if found.is_dir() => Err(Wrong::NotAFile(path.to_owned())),
        Ok(_) => Ok(()),
        Err(_) => Err(Wrong::NotThere(path.to_owned())),
    };
    let text = |path: PathBuf| {
        let path = path.into_os_string().into_string();
        path.map_err(|path| Wrong::NotUtf8(path.into()))
    };
    if command == DIFF {
        // As the reference takes them: both sides, then what they have in common.
        let base = (files.len() == 3).then(|| files.pop()).flatten();
        let [old, new] = <[PathBuf; 2]>::try_from(files).map_err(|_| Wrong::Files(DIFF))?;
        for file in [&old, &new].into_iter().chain(&base) {
            is_file(file)?;
        }
        let path = OpenPath {
            path: text(new)?,
            against: Some(text(old)?),
            middle: base.map(text).transpose()?,
            ..OpenPath::default()
        };
        return Ok(Asked::Open {
            paths: vec![path],
            waits: true,
        });
    }
    let result = files.pop().ok_or(Wrong::Files(MERGE))?;
    let base = (files.len() == 3).then(|| files.pop()).flatten();
    let [ours, theirs] = <[PathBuf; 2]>::try_from(files).map_err(|_| Wrong::Files(MERGE))?;
    is_file(&ours)?;
    is_file(&theirs)?;
    // git names a base also when the file has none.
    let base = base.filter(|base| base.exists());
    if result.is_dir() {
        return Err(Wrong::NotAFile(result));
    }
    Ok(Asked::Merge(Merge {
        ours,
        theirs,
        base,
        result: text(result)?,
    }))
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
        Ok(path) => Ok(OpenPath {
            path,
            line,
            column,
            ..OpenPath::default()
        }),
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
    let done = match parse(args, &cwd) {
        Ok(Asked::Help) => {
            println!("{}", t!("terminal_command.help"));
            return DONE;
        }
        Ok(Asked::Version) => {
            println!("{}", cli::version());
            return DONE;
        }
        Ok(Asked::Ctl(args)) => return crate::ctl::run(&args),
        Ok(Asked::Open { paths, waits }) => open(paths, waits, &cwd),
        Ok(Asked::Merge(merge)) => merged(&merge, &cwd),
        Err(wrong) => {
            eprintln!("{}", t!("cli.error", reason = wrong));
            return cli::WRONG_ARGUMENTS;
        }
    };
    match done {
        Ok(()) => DONE,
        Err(reason) => {
            eprintln!("{}", t!("cli.error", reason = reason));
            FAILED
        }
    }
}

/// Opens the paths, and waits until the person closed them; the error is for the person.
fn open(paths: Vec<OpenPath>, waits: bool, cwd: &Path) -> Result<(), String> {
    let input = OpenPathsInput {
        paths,
        near: cwd.to_str().map(str::to_owned),
        waits,
    };
    let said = |error: ApiError| format!("{}; {}", error.message, error.fix);
    let opened = Program::of_this_binary().and_then(|program| program.open(&input));
    match opened.map_err(said)? {
        Some(opened) if waits => match opened.wait().map_err(said)? {
            Ended::Closed => Ok(()),
            Ended::NotOpened(reason) => Err(reason),
        },
        _ => Ok(()),
    }
}

/// Opens the result of a merge with the conflicts marked in it. Done when the person closed it without a conflict: git
/// takes the file as resolved then.
fn merged(merge: &Merge, cwd: &Path) -> Result<(), String> {
    merge.prepare()?;
    let path = OpenPath {
        path: merge.result.clone(),
        line: merge.first_conflict(),
        is_in_conflict: merge.is_in_conflict(),
        ..OpenPath::default()
    };
    open(vec![path], true, cwd)?;
    match merge.first_conflict() {
        None => Ok(()),
        Some(line) => {
            let left = t!(
                "terminal_command.conflicts_left",
                path = merge.result,
                line = line
            );
            Err(left.into_owned())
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

    /// Nothing comes back when the system gave the paths.
    fn open(&self, input: &OpenPathsInput) -> Result<Option<Opened>, ApiError> {
        if !self.answers {
            // The system says nothing of the end, and git would take a message that is not written yet.
            if input.waits {
                return Err(does_not_answer());
            }
            return self.open_by_the_system(&input.paths).map(|()| None);
        }
        match person::ask_to_open(&self.data, input) {
            Err(error) if error.code == ErrorCode::ControlNotRunning.as_str() => {}
            answer => {
                // The system lets no program bring itself to the front: it is asked to.
                if answer.is_ok() && bundle_of(&self.binary).is_some() {
                    let _ = started(self.start());
                }
                return answer.map(Some);
            }
        }
        started(self.start())?;
        let since = Instant::now();
        loop {
            match person::ask_to_open(&self.data, input) {
                Err(error) if error.code != ErrorCode::ControlNotRunning.as_str() => {
                    return Err(error);
                }
                Err(_) if since.elapsed() > PATIENCE => return Err(silent()),
                Err(_) => std::thread::sleep(INTERVAL),
                Ok(opened) => return Ok(Some(opened)),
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

    /// U20: the application of a binary, which `open` starts; a binary that is elsewhere has none.
    #[test]
    fn u20_ui177_the_application_of_a_binary() {
        let of = |binary: &str| bundle_of(Path::new(binary)).map(Path::to_owned);
        let app = Path::new("/Applications/WebCyclone.app");
        let binary = "/Applications/WebCyclone.app/Contents/MacOS/webcyclone";
        assert_eq!(of(binary).as_deref(), Some(app));
        for elsewhere in [
            "/Applications/WebCyclone.app/Contents/Helpers/webcyclone",
            "/work/target/Contents/MacOS/webcyclone",
            "/work/target/debug/webcyclone",
            "webcyclone",
        ] {
            assert_eq!(of(elsewhere), None, "{elsewhere}");
        }
    }

    fn path(cwd: &Path, name: &str, line: Option<u32>, column: Option<u32>) -> OpenPath {
        OpenPath {
            path: cwd.join(name).to_str().unwrap().to_owned(),
            line,
            column,
            ..OpenPath::default()
        }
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
            Ok(Asked::Open {
                paths,
                waits: false,
            }) => paths,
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
        for option in [
            "--line",
            "--column",
            "--wait",
            "--help",
            "--version",
            "ctl",
            "diff",
            "merge",
        ] {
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

    /// U20: it is the first of a group of its own, so Ctrl+C in the terminal does not end it.
    #[test]
    fn u20_the_program_is_in_a_group_of_its_own() {
        let program = Program {
            binary: "/usr/bin/yes".into(),
            data: PathBuf::new(),
            answers: true,
        };
        let mut child = program.start().spawn().unwrap();
        let number = child.id().to_string();
        let mut look = Command::new("/bin/ps");
        let group = look.args(["-o", "pgid=", "-p", &number]).output();
        child.kill().unwrap();
        child.wait().unwrap();
        let group = String::from_utf8(group.unwrap().stdout).unwrap();
        assert_eq!(group.trim(), number);
    }

    /// U20: with the control API off a program that is not installed cannot be told: the person reads which setting.
    #[test]
    fn u20_without_the_control_api_the_person_is_told() {
        let program = Program {
            binary: "/work/target/debug/webcyclone".into(),
            data: PathBuf::new(),
            answers: false,
        };
        for waits in [false, true] {
            let input = OpenPathsInput {
                waits,
                ..OpenPathsInput::default()
            };
            let error = program.open(&input).err().expect("an error");
            assert!(error.fix.contains(control::SETTING), "{error:?}");
        }
        // git would take a message that nobody wrote yet.
        let installed = Program {
            binary: "/none/WebCyclone.app/Contents/MacOS/webcyclone".into(),
            ..program
        };
        let input = OpenPathsInput {
            waits: true,
            ..OpenPathsInput::default()
        };
        let error = installed.open(&input).err().expect("an error");
        assert!(error.fix.contains(control::SETTING), "{error:?}");
    }

    /// U49, UI-176: `--wait` is for the files after and before it, and needs one.
    #[test]
    fn u49_ui176_the_command_waits() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path();
        std::fs::write(cwd.join("f.ts"), "").unwrap();
        let expected = Asked::Open {
            paths: vec![path(cwd, "f.ts", None, None)],
            waits: true,
        };
        for args in [["--wait", "f.ts"], ["f.ts", "--wait"], ["-w", "f.ts"]] {
            assert_eq!(
                parse(&strings(&args), cwd).as_ref(),
                Ok(&expected),
                "{args:?}"
            );
        }
        let wrong = |args: &[&str]| parse(&strings(args), cwd).unwrap_err();
        assert_eq!(wrong(&["--wait"]), Wrong::NoPath("--wait".into()));
        let with_a_value = Wrong::UnknownOption("--wait=no".into());
        assert_eq!(wrong(&["--wait=no", "f.ts"]), with_a_value);
    }

    /// U49, UI-176: `diff` takes two files, the old one first, `/dev/null` for one that is not there, and waits; a
    /// file of that name is opened by its path.
    #[test]
    fn u49_ui176_diff_takes_two_files() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path();
        for name in ["a", "b", "-c", "diff"] {
            std::fs::write(cwd.join(name), "").unwrap();
        }
        let of = |old: &str, new: &str| Asked::Open {
            paths: vec![OpenPath {
                against: path(cwd, old, None, None).path.into(),
                ..path(cwd, new, None, None)
            }],
            waits: true,
        };
        let asked = |args: &[&str]| parse(&strings(args), cwd);
        assert_eq!(asked(&["diff", "a", "b"]), Ok(of("a", "b")));
        assert_eq!(
            asked(&["diff", "--wait", "a", "--", "-c"]),
            Ok(of("a", "-c"))
        );
        assert_eq!(asked(&["diff", "/dev/null", "b"]), Ok(of("/dev/null", "b")));
        assert_eq!(asked(&["diff", "--help"]), Ok(Asked::Help));
        assert!(matches!(
            asked(&["./diff"]),
            Ok(Asked::Open { waits: false, .. })
        ));
        let mut three = of("a", "b");
        if let Asked::Open { paths, .. } = &mut three {
            paths[0].middle = path(cwd, "-c", None, None).path.into();
        }
        assert_eq!(asked(&["diff", "a", "b", "--", "-c"]), Ok(three));
        let too_many = &["diff", "a", "b", "a", "b"];
        for args in [&["diff"][..], &["diff", "a"], too_many] {
            assert_eq!(asked(args), Err(Wrong::Files(DIFF)), "{args:?}");
        }
        assert_eq!(
            asked(&["diff", "a", "z"]),
            Err(Wrong::NotThere(cwd.join("z")))
        );
        assert_eq!(
            asked(&["diff", "z", "a"]),
            Err(Wrong::NotThere(cwd.join("z")))
        );
        assert_eq!(asked(&["diff", "a", "/"]), Err(Wrong::NotAFile("/".into())));
        let unknown = Wrong::UnknownOption("--line".into());
        assert_eq!(asked(&["diff", "--line", "a", "b"]), Err(unknown));
        let said = [DIFF, MERGE].map(|command| Wrong::Files(command).to_string());
        assert!(
            said[0].contains("diff OLD NEW") && said[1].contains("merge "),
            "{said:?}"
        );
    }

    /// U49, UI-176: `merge` takes the two sides, maybe their base, and the result, which may be missing.
    #[test]
    fn u49_ui176_merge_takes_the_sides_and_the_result() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path();
        for name in ["ours", "theirs", "base"] {
            std::fs::write(cwd.join(name), "").unwrap();
        }
        let asked = |args: &[&str]| parse(&strings(args), cwd);
        let of = |base: Option<&str>| {
            Ok(Asked::Merge(Merge {
                ours: cwd.join("ours"),
                theirs: cwd.join("theirs"),
                base: base.map(|base| cwd.join(base)),
                result: cwd.join("out").to_str().unwrap().into(),
            }))
        };
        assert_eq!(
            asked(&["merge", "ours", "theirs", "base", "out"]),
            of(Some("base"))
        );
        assert_eq!(asked(&["merge", "ours", "theirs", "out"]), of(None));
        assert_eq!(asked(&["merge", "ours", "theirs", "none", "out"]), of(None));
        for args in [
            &["merge"][..],
            &["merge", "ours", "out"],
            &["merge", "a", "b", "c", "d", "e"],
        ] {
            assert_eq!(asked(args), Err(Wrong::Files(MERGE)), "{args:?}");
        }
        let gone = Err(Wrong::NotThere(cwd.join("gone")));
        assert_eq!(asked(&["merge", "gone", "theirs", "out"]), gone);
        assert_eq!(asked(&["merge", "ours", "gone", "out"]), gone);
        let directory = cwd.to_str().unwrap();
        let wrong = Err(Wrong::NotAFile(cwd.to_owned()));
        assert_eq!(asked(&["merge", "ours", "theirs", directory]), wrong);
    }
}

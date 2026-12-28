//! Create Command-Line Launcher (U20, UI-177, docs/decisions/0190): puts the command `webcyclone` into a directory where
//! the shell of the person looks for programs. The command is a script of a few lines that runs the binary of this
//! program ([`crate::terminal_command`]).
//!
//! The program asks for no rights of an administrator. It takes the first directory of [`places`] that is in the `PATH`
//! of the shell and that it may write to; when there is none, `~/.local/bin`, and the person reads what to add to the
//! settings of the shell, or the command to run with those rights. A file that is there and was not made here stays.

use std::{
    fs, io,
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
};

use rust_i18n::t;
use webcyclone_core::{
    UserPath,
    api::{notifications::Notifications as _, texts::MessageArgument},
    writes,
};
use webcyclone_ui::State;

use crate::{program, projects, terminal_command};

pub use webcyclone_ui::projects::plugin::CREATE_LAUNCHER;

/// The command is there and the shell finds it.
pub const LAUNCHER_CREATED: &str = "app.launcher-created";
/// It is there, but the shell does not look in its directory.
pub const LAUNCHER_NOT_IN_PATH: &str = "app.launcher-not-in-path";
/// It is not there: why.
pub const LAUNCHER_NOT_CREATED: &str = "app.launcher-not-created";

const NAME: &str = "webcyclone";
/// A line of the script: by it the program knows its own.
const OURS: &str = "# Made by WebCyclone: Create Command-Line Launcher.";

/// What was made.
#[derive(Debug, PartialEq, Eq)]
struct Created {
    file: PathBuf,
    is_in_path: bool,
}

/// [`CREATE_LAUNCHER`] in the window of the project `here`.
pub(crate) fn run(here: &Path, cx: &State) {
    let Some(project) = projects::project_of(here, cx) else {
        return;
    };
    let program = program::of_window(cx);
    let (given, home) = (
        program.startup.user_path.clone(),
        program.startup.home.clone(),
    );
    program::spawn(cx, async move {
        let path = given.unwrap_or_else(UserPath::of_the_user).get().await;
        let home = home.or_else(std::env::home_dir);
        let made = std::env::current_exe()
            .and_then(|binary| binary.canonicalize())
            .map_err(|error| error.to_string())
            .and_then(|binary| create(&binary, &path.path, home.as_deref()));
        let (notification, arguments) = told(made, home.as_deref());
        let arguments = arguments.into_iter().map(|(name, value)| MessageArgument {
            name: name.into(),
            value,
        });
        let notifications = &project.services.notifications;
        if let Err(error) = notifications.show(notification.into(), arguments.collect()) {
            project.messages.not_used(vec![error]);
        }
    });
}

/// The directories a command may be put into, the best first.
fn places(home: Option<&Path>) -> Vec<PathBuf> {
    let of_the_person = home
        .into_iter()
        .flat_map(|home| [home.join(".local/bin"), home.join("bin")]);
    of_the_person.chain(["/usr/local/bin".into()]).collect()
}

/// Puts the command that runs `binary` where a shell with this `PATH` finds it; why it did not, for the person.
fn create(binary: &Path, path: &str, home: Option<&Path>) -> Result<Created, String> {
    // The system runs a program that was just downloaded from a place that is gone after it ends.
    if binary
        .components()
        .any(|part| part.as_os_str() == "AppTranslocation")
    {
        return Err(t!("launcher.translocated").into_owned());
    }
    let in_path: Vec<PathBuf> = std::env::split_paths(path).collect();
    let places = places(home);
    for directory in places.iter().filter(|place| in_path.contains(place)) {
        match put(binary, directory) {
            Ok(file) => {
                let is_in_path = true;
                return Ok(Created { file, is_in_path });
            }
            // Not ours to write to: the next one.
            Err(NotPut::Failed(_, error)) if is_closed(&error) => {}
            Err(why) => return Err(why.to_string()),
        }
    }
    let own = home.and(places.first());
    let own = own.ok_or_else(|| t!("launcher.no_home").into_owned())?;
    let file = put(binary, own).map_err(|why| why.to_string())?;
    let is_in_path = in_path.contains(own);
    Ok(Created { file, is_in_path })
}

fn is_closed(error: &io::Error) -> bool {
    use io::ErrorKind::{PermissionDenied, ReadOnlyFilesystem};
    [PermissionDenied, ReadOnlyFilesystem].contains(&error.kind())
}

enum NotPut {
    /// Another file has the name.
    Taken(PathBuf),
    Failed(PathBuf, io::Error),
}

impl std::fmt::Display for NotPut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::Taken(file) => t!("launcher.taken", file = file.display()),
            Self::Failed(file, error) => {
                t!(
                    "launcher.not_written",
                    file = file.display(),
                    reason = error
                )
            }
        };
        f.write_str(&text)
    }
}

/// Writes the script whole: into a file next to it, which then takes its name.
fn put(binary: &Path, directory: &Path) -> Result<PathBuf, NotPut> {
    let file = directory.join(NAME);
    let failed = |error| NotPut::Failed(file.clone(), error);
    writes::create_dir_all(directory, None).map_err(failed)?;
    match fs::read(&file) {
        Ok(there) if !is_ours(&there) => return Err(NotPut::Taken(file)),
        Ok(_) => {}
        // A link to nowhere is a file of somebody too.
        Err(error) if error.kind() == io::ErrorKind::NotFound && !file.is_symlink() => {}
        Err(_) => return Err(NotPut::Taken(file)),
    }
    let partial = directory.join(format!(".{NAME}.{}", std::process::id()));
    let written = (|| {
        let mut out = writes::create_new(&partial)?;
        io::Write::write_all(&mut out, script(binary).as_bytes())?;
        out.set_permissions(fs::Permissions::from_mode(0o755))?;
        writes::rename(&partial, &file)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&partial);
    }
    written.map_err(failed)?;
    Ok(file)
}

fn is_ours(there: &[u8]) -> bool {
    let there = String::from_utf8_lossy(there);
    there.lines().any(|line| line == OURS)
}

/// The command: it runs the binary, or says that it moved.
fn script(binary: &Path) -> String {
    let program = binary.display().to_string();
    let moved = quoted(&t!("launcher.moved", program = program));
    let (program, mark) = (quoted(&program), terminal_command::MARK);
    format!(
        "#!/bin/sh\n{OURS}\nprogram={program}\nif [ ! -x \"$program\" ]; then\n  echo {moved} >&2\n  exit 127\nfi\n\
         exec \"$program\" {mark} \"$@\"\n"
    )
}

/// A text as one word of `sh`.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// The notification about what was made, with its arguments.
fn told(
    made: Result<Created, String>,
    home: Option<&Path>,
) -> (&'static str, Vec<(&'static str, String)>) {
    let Created { file, is_in_path } = match made {
        Ok(created) => created,
        Err(reason) => return (LAUNCHER_NOT_CREATED, vec![("reason", reason)]),
    };
    let shown = file.display().to_string();
    if is_in_path {
        return (LAUNCHER_CREATED, vec![("file", shown)]);
    }
    let directory = file.parent().unwrap_or(&file);
    let in_home = home.and_then(|home| directory.strip_prefix(home).ok());
    let directory = match in_home {
        Some(rest) => format!("$HOME/{}", rest.display()),
        None => directory.display().to_string(),
    };
    let line = format!("export PATH=\"{directory}:$PATH\"");
    let file = quoted(&shown);
    let command =
        format!("sudo mkdir -p /usr/local/bin && sudo ln -sf {file} /usr/local/bin/{NAME}");
    let arguments = vec![("file", shown), ("line", line), ("command", command)];
    (LAUNCHER_NOT_IN_PATH, arguments)
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    /// A program that prints its arguments, and a home without the directories of commands.
    fn person() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let (home, binary) = (dir.path().join("home"), dir.path().join("it's here"));
        fs::create_dir(&home).unwrap();
        fs::write(&binary, "#!/bin/sh\nprintf '%s|' \"$@\"\n").unwrap();
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).unwrap();
        (dir, home, binary)
    }

    fn path_with(directories: &[&Path]) -> String {
        let path = std::env::join_paths(directories).unwrap();
        path.into_string().unwrap()
    }

    /// U20, UI-177: the command goes where the shell of the person looks, runs the program with the arguments as they
    /// were given, and says it when the program is not there any more.
    #[test]
    fn u20_ui177_the_command_runs_the_program() {
        let (_dir, home, binary) = person();
        let bin = home.join("bin");
        let path = path_with(&[Path::new("/usr/bin"), &bin]);
        let made = create(&binary, &path, Some(&home)).unwrap();
        let file = bin.join("webcyclone");
        assert_eq!(made.file, file);
        assert!(made.is_in_path);
        let mode = fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        let names: Vec<_> = fs::read_dir(&bin).unwrap().flatten().collect();
        assert_eq!(names.len(), 1, "nothing is left beside it");

        let ran = Command::new(&file).args(["a b.ts:12", "$x"]).output();
        let printed = String::from_utf8(ran.unwrap().stdout).unwrap();
        assert_eq!(printed, "--from-terminal|a b.ts:12|$x|");

        // The program moved: its own command is written anew.
        let moved = binary.with_file_name("moved");
        fs::rename(&binary, &moved).unwrap();
        let ran = Command::new(&file).output().unwrap();
        assert_eq!(ran.status.code(), Some(127));
        let said = String::from_utf8(ran.stderr).unwrap();
        assert!(said.contains("it's here"), "{said}");
        create(&moved, &path, Some(&home)).unwrap();
        assert!(Command::new(&file).output().unwrap().status.success());
    }

    /// U20: `~/.local/bin` is the first; when the shell looks in none of the places, the command is there all the same,
    /// and the person reads the two ways to have it found.
    #[test]
    fn u20_the_person_reads_how_the_shell_finds_the_command() {
        let (_dir, home, binary) = person();
        let local = home.join(".local/bin");
        let path = path_with(&[&home.join("bin"), &local]);
        let made = create(&binary, &path, Some(&home)).unwrap();
        assert_eq!(made.file, local.join("webcyclone"));
        let (notification, arguments) = told(Ok(made), Some(&home));
        assert_eq!(notification, LAUNCHER_CREATED);
        assert_eq!(arguments.len(), 1);

        let made = create(&binary, "/usr/bin:/bin", Some(&home)).unwrap();
        let file = local.join("webcyclone");
        assert_eq!((&made.file, made.is_in_path), (&file, false));
        let (notification, arguments) = told(Ok(made), Some(&home));
        assert_eq!(notification, LAUNCHER_NOT_IN_PATH);
        let line = r#"export PATH="$HOME/.local/bin:$PATH""#;
        assert_eq!(arguments[1], ("line", line.to_owned()));
        let command = &arguments[2].1;
        let link = format!("ln -sf '{}' /usr/local/bin/webcyclone", file.display());
        assert!(command.ends_with(&link), "{command}");
    }

    /// U20: a directory the person may not write to is passed over without asking for rights.
    #[test]
    fn u20_a_closed_directory_is_passed_over() {
        let (_dir, home, binary) = person();
        let local = home.join(".local/bin");
        fs::create_dir_all(&local).unwrap();
        fs::set_permissions(&local, fs::Permissions::from_mode(0o555)).unwrap();
        let path = path_with(&[&local, &home.join("bin")]);
        let made = create(&binary, &path, Some(&home));
        fs::set_permissions(&local, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(made.unwrap().file, home.join("bin/webcyclone"));
    }

    /// U20: a file of somebody else with this name stays, also a link to nowhere; a program that the system runs from a
    /// temporary place gets no command; every reason is told.
    #[test]
    fn u20_a_file_of_somebody_else_stays() {
        let (_dir, home, binary) = person();
        let file = home.join(".local/bin/webcyclone");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let path = path_with(&[file.parent().unwrap()]);
        fs::write(&file, "#!/bin/sh\necho mine\n").unwrap();
        let why = create(&binary, &path, Some(&home)).unwrap_err();
        assert!(why.contains(&file.display().to_string()), "{why}");
        assert_eq!(fs::read_to_string(&file).unwrap(), "#!/bin/sh\necho mine\n");
        fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink("/nowhere/at/all", &file).unwrap();
        create(&binary, &path, Some(&home)).unwrap_err();
        assert!(file.is_symlink());
        let (notification, arguments) = told(Err(why.clone()), Some(&home));
        assert_eq!(notification, LAUNCHER_NOT_CREATED);
        assert_eq!(arguments, [("reason", why)]);

        let temporary = Path::new("/private/var/folders/x/AppTranslocation/1/d/W.app/w");
        let why = create(temporary, &path, Some(&home)).unwrap_err();
        assert!(why.contains("Applications"), "{why}");
        create(&binary, "/usr/bin", None).unwrap_err();
    }
}

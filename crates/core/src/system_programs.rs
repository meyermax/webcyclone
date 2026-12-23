//! The programs of the system that the application itself runs: `curl` of the downloads, `open` that opens
//! a file of the user with its own application (SEC-2).
//!
//! A name is never given to the system to look for: `Command::new("curl")` searches the `PATH` of the
//! application with its relative and empty directories, which name the current directory, and the user
//! may have started the application in the directory of a project someone else made. So a program is the
//! one at the known place of the system first, otherwise the first one in the absolute directories of
//! `PATH`, as the service `processes` looks (`docs/decisions/0025`); one that really lies inside the
//! project is never taken, trusted or not. It runs in a directory of the application, not in the current
//! one.

use std::{
    ffi::OsStr,
    io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// Finds the program `name`: the first of `known` that is there, then the first in the absolute
/// directories of `path`; one that really lies inside `project` is not taken. Reads the disk.
pub fn find_system_program(
    name: &str,
    known: &[PathBuf],
    path: Option<&OsStr>,
    project: Option<&Path>,
) -> Result<PathBuf, String> {
    let project = project.map(|root| root.canonicalize().unwrap_or_else(|_| root.to_owned()));
    // Relative directories are skipped, the empty one too: they name the current directory, which may be
    // the project.
    let in_path = path.into_iter().flat_map(std::env::split_paths);
    let in_path = in_path.filter(|directory| directory.is_absolute());
    let candidates = known
        .iter()
        .cloned()
        .chain(in_path.map(|dir| dir.join(name)));
    let mut skipped = None;
    for candidate in candidates.filter(|file| file.is_file()) {
        // Through any symbolic link: the program is where it really is.
        let real = candidate
            .canonicalize()
            .unwrap_or_else(|_| candidate.clone());
        match &project {
            Some(root) if real.starts_with(root) => skipped = Some(candidate),
            _ => return Ok(candidate),
        }
    }
    Err(match skipped {
        Some(skipped) => format!(
            "the program {name} is not installed, there is only {} of the project, which does not run",
            skipped.display()
        ),
        None => format!("the program {name} is not installed"),
    })
}

/// Opens a file of the user, such as the keymap file, with the application the system has for it:
/// `/usr/bin/open` on macOS, `xdg-open` elsewhere. Waits for the program: for a thread that may wait.
/// Never runs a program of `project`.
pub fn open_with_the_system(file: &Path, project: Option<&Path>) -> Result<(), String> {
    let directory = file.parent().filter(|parent| parent.is_dir());
    let arguments = [OsStr::new("--"), file.as_os_str()];
    run_the_opener(&arguments, directory, project)
}

/// Opens a link with the application the system has for its scheme, such as the browser: `/usr/bin/open -u`
/// on macOS, `xdg-open` elsewhere. Which links are allowed, the caller decides (`system.wit`). Waits for the
/// program: for a thread that may wait. Never runs a program of `project`.
pub fn open_url_with_the_system(url: &str, project: Option<&Path>) -> Result<(), String> {
    let arguments: &[&OsStr] = if cfg!(target_os = "macos") {
        &[OsStr::new("-u"), OsStr::new(url)]
    } else {
        &[OsStr::new(url)]
    };
    run_the_opener(arguments, None, project)
}

/// Shows a folder in the file manager of the system: selected in the folder it is in on macOS, opened elsewhere. Waits for
/// the program: for a thread that may wait. Never runs a program of `project`.
pub fn reveal_with_the_system(folder: &Path, project: Option<&Path>) -> Result<(), String> {
    let arguments: &[&OsStr] = if cfg!(target_os = "macos") {
        &[OsStr::new("-R"), folder.as_os_str()]
    } else {
        &[folder.as_os_str()]
    };
    run_the_opener(arguments, None, project)
}

/// Runs the program that opens things with their applications, with `arguments`, in `directory` or in the
/// root of the file system.
fn run_the_opener(
    arguments: &[&OsStr],
    directory: Option<&Path>,
    project: Option<&Path>,
) -> Result<(), String> {
    let (name, known): (&str, &[&str]) = if cfg!(target_os = "macos") {
        ("open", &["/usr/bin/open"])
    } else {
        ("xdg-open", &["/usr/bin/xdg-open", "/bin/xdg-open"])
    };
    let known: Vec<PathBuf> = known.iter().map(PathBuf::from).collect();
    let path = std::env::var_os("PATH");
    let program = find_system_program(name, &known, path.as_deref(), project)?;
    let mut command = Command::new(&program);
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    // Not the current directory of the application, which may be the project.
    command.current_dir(directory.unwrap_or(Path::new("/")));
    let output = command.output().map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => format!("the program {name} is not installed"),
        _ => format!("the program {name} does not start: {error}"),
    })?;
    if output.status.success() {
        return Ok(());
    }
    let told = String::from_utf8_lossy(&output.stderr);
    Err(match told.trim() {
        "" => format!("{name} ended with {}", output.status),
        told => told.to_owned(),
    })
}

#[cfg(all(test, unix))]
mod tests {
    use std::{fs, os::unix::fs::PermissionsExt};

    use super::*;

    /// A project with programs named `name` that write `marker` when they run, as a repository someone
    /// else made could have.
    struct Planted {
        dir: PathBuf,
        project: PathBuf,
        marker: PathBuf,
    }

    impl Planted {
        fn new(test: &str, name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("webcyclone-{test}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            let project = dir.join("project");
            let marker = dir.join("marker");
            for program in [name.to_owned(), format!("node_modules/.bin/{name}")] {
                let program = project.join(program);
                fs::create_dir_all(program.parent().unwrap()).unwrap();
                let script = format!("#!/bin/sh\necho \"$0 $*\" >> '{}'\n", marker.display());
                fs::write(&program, script).unwrap();
                fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
            }
            let project = project.canonicalize().unwrap();
            Self {
                dir,
                project,
                marker,
            }
        }

        fn ran(&self) -> Option<String> {
            fs::read_to_string(&self.marker).ok()
        }
    }

    impl Drop for Planted {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    /// Step 13 of stage 2: GPUI opens a file with `Command::new("open")`, which is looked for in the `PATH`
    /// of the application, relative and empty directories too. The test starts itself in the directory
    /// of a project with an `open` of its own and opens a file that is not there, which shows no window.
    #[cfg(target_os = "macos")]
    #[test]
    fn sec2_a_file_of_the_user_is_opened_by_the_open_of_the_system_not_of_the_project() {
        const NAME: &str = "system_programs::tests::sec2_a_file_of_the_user_is_opened_by_the_open_of_the_system_not_of_the_project";
        const CHILD: &str = "WEBCYCLONE_TEST_PLANTED_OPEN";

        if let Some(project) = std::env::var_os(CHILD) {
            let missing = Path::new("/webcyclone-test-no-such-file.toml");
            let error = open_with_the_system(missing, Some(Path::new(&project))).unwrap_err();
            // What /usr/bin/open says about a file that is not there.
            assert!(error.contains("does not exist"), "{error}");
            return;
        }
        let planted = Planted::new("open-planted", "open");
        let inside = format!("{}/node_modules/.bin:/usr/bin", planted.project.display());
        for path in [
            "node_modules/.bin:/usr/bin",
            "/no/such/directory::/usr/bin",
            &inside,
        ] {
            let output = Command::new(std::env::current_exe().unwrap())
                .args([NAME, "--exact", "--nocapture"])
                .current_dir(&planted.project)
                .env("PATH", path)
                .env(CHILD, &planted.project)
                .output()
                .unwrap();
            let text = String::from_utf8_lossy(&output.stdout);
            let errors = String::from_utf8_lossy(&output.stderr);
            assert_eq!(
                planted.ran(),
                None,
                "PATH={path}: the open of the project ran"
            );
            assert!(output.status.success(), "PATH={path}: {text}{errors}");
            assert!(text.contains("1 passed"), "PATH={path}: {text}");
        }
    }

    #[test]
    fn sec2_a_program_of_the_system_is_never_one_of_the_project() {
        let planted = Planted::new("program-lookup", "tool");
        let project = Some(planted.project.as_path());
        let inside = planted.project.join("node_modules/.bin");
        let system = planted.dir.join("system");
        fs::create_dir_all(&system).unwrap();
        fs::write(system.join("tool"), "").unwrap();
        let known = [system.join("tool")];
        for path in [
            "node_modules/.bin:{system}",
            ":{system}",
            "/no/such/directory::node_modules/.bin:{system}",
            "{inside}:{system}",
        ] {
            let path = path
                .replace("{system}", &system.display().to_string())
                .replace("{inside}", &inside.display().to_string());
            let path = std::ffi::OsString::from(&path);
            let found = find_system_program("tool", &[], Some(&path), project);
            assert_eq!(found, Ok(system.join("tool")), "PATH={path:?}");
            // The known place comes first.
            let first = find_system_program("tool", &known, Some(&path), project);
            assert_eq!(first, Ok(known[0].clone()), "PATH={path:?}");
        }
        let relative_only = std::ffi::OsString::from("/no/such/directory::node_modules/.bin");
        assert_eq!(
            find_system_program("tool", &[], Some(&relative_only), project),
            Err("the program tool is not installed".into())
        );
        let only_the_project = std::ffi::OsString::from(format!("{}:", inside.display()));
        let error = find_system_program("tool", &[], Some(&only_the_project), project).unwrap_err();
        assert!(error.contains("of the project"), "{error}");
        let in_the_project = [planted.project.join("tool")];
        let error = find_system_program("tool", &in_the_project, None, project).unwrap_err();
        assert!(
            error.contains("of the project"),
            "not even a known place of the system inside the project: {error}"
        );
        assert_eq!(planted.ran(), None);
    }
}

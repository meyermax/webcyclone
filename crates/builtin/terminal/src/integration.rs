//! The scripts that make the shell of a tab say where its commands are and complete them for the list of the terminal
//! (U29, docs/decisions/0190): zsh does both, bash the first. `fish` marks its commands itself.
//!
//! A script stands in the place of a file that the shell reads at its start, and reads that file of the person itself: the
//! files of the person stay as they are. The program keeps the scripts in its folder of the data ([`keep_with`]); without
//! them, with arguments of the person that ask for another start, and with any other shell a tab is as it was.

use std::{
    collections::hash_map::RandomState,
    hash::{BuildHasher, Hasher},
    path::{Path, PathBuf},
    sync::OnceLock,
};

use webcyclone_plugin_api::processes::{EnvironmentVariable, ProcessCommand};

/// The files, from the folder that [`keep_with`] says.
pub const FILES: [(&str, &str); 2] = [
    (ZSH, include_str!("../shell/zsh.zsh")),
    (BASH, include_str!("../shell/bash.sh")),
];
const ZSH: &str = "zsh/.zshenv";
const BASH: &str = "bash.sh";

/// The variables that the scripts take and that no program of the shell gets: the token of their marks, and the folder of
/// the files of zsh that the person has.
const TOKEN: &str = "WEBCYCLONE_SHELL";
const OWN_FOLDER: &str = "WEBCYCLONE_ZDOTDIR";
const ZSH_FOLDER: &str = "ZDOTDIR";

type Keep = Box<dyn Fn() -> Option<PathBuf> + Send + Sync>;

static KEEP: OnceLock<Keep> = OnceLock::new();
static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();

/// `keep` writes [`FILES`] and says their folder. It is called once, off the main thread, before the first shell starts.
pub fn keep_with(keep: impl Fn() -> Option<PathBuf> + Send + Sync + 'static) {
    let _ = KEEP.set(Box::new(keep));
}

/// The command of a shell with its script, and the token of the marks of the script; the command as it is when there is
/// nothing for it. Reads and writes the disk the first time: not for the main thread (AR-4).
pub fn with_marks(command: ProcessCommand) -> (ProcessCommand, Option<String>) {
    let folder = FOLDER.get_or_init(|| KEEP.get().and_then(|keep| keep()));
    let Some(folder) = folder else {
        return (command, None);
    };
    let token = token();
    match started_with(&command, folder, &token, std::env::var(ZSH_FOLDER).ok()) {
        Some(command) => (command, Some(token)),
        None => (command, None),
    }
}

/// Another one for each tab: what a program prints, such as a file with `cat`, does not know it.
fn token() -> String {
    // The keys of the hasher are of the random numbers of the system.
    let random = || RandomState::new().build_hasher().finish();
    format!("{:016x}{:016x}", random(), random())
}

fn started_with(
    command: &ProcessCommand,
    folder: &Path,
    token: &str,
    own_folder: Option<String>,
) -> Option<ProcessCommand> {
    let is_a_usual_start = |argument: &String| ["-l", "-i", "--login"].contains(&argument.as_str());
    if !command.arguments.iter().all(is_a_usual_start) {
        return None;
    }
    let mut command = command.clone();
    let mut set = |name: &str, value: String| {
        let variable = EnvironmentVariable::set(name, value);
        command.environment.push(variable);
    };
    set(TOKEN, token.to_owned());
    match command.program.rsplit('/').next()? {
        "zsh" => {
            let mut of_the_tab = command.environment.iter();
            let of_the_tab = of_the_tab.rfind(|it| it.name == ZSH_FOLDER);
            let own = of_the_tab.map_or(own_folder, |it| it.value.clone());
            let environment = &mut command.environment;
            environment.extend(own.map(|own| EnvironmentVariable::set(OWN_FOLDER, own)));
            let of_the_script = folder.join(ZSH).parent()?.to_str()?.to_owned();
            environment.push(EnvironmentVariable::set(ZSH_FOLDER, of_the_script));
        }
        "bash" => {
            // A login shell reads no file of ours: the script does what one does at its start.
            let script = folder.join(BASH).to_str()?.to_owned();
            command.arguments = vec!["--init-file".to_owned(), script, "-i".to_owned()];
            command.argv0 = Some("bash".to_owned());
        }
        _ => return None,
    }
    Some(command)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn started(program: &str, arguments: &[&str], own: Option<&str>) -> Option<ProcessCommand> {
        let command = ProcessCommand {
            argv0: Some("-shell".into()),
            environment: vec![EnvironmentVariable::set("A", "1")],
            ..ProcessCommand::new(program, arguments.iter().copied())
        };
        let own = own.map(str::to_owned);
        started_with(&command, Path::new("/data/shell"), "key", own)
    }

    fn set(command: &ProcessCommand) -> Vec<(&str, &str)> {
        let variables = command.environment.iter();
        let variables = variables.map(|it| (it.name.as_str(), it.value.as_deref().unwrap_or("-")));
        variables.collect()
    }

    /// U29: zsh reads the script as the first of its own files, and hears where the ones of the person are.
    #[test]
    fn u29_zsh_starts_with_the_script() {
        let command = started("/bin/zsh", &["-l"], None).unwrap();
        assert_eq!(command.argv0.as_deref(), Some("-shell"));
        assert_eq!(command.arguments, ["-l"]);
        let own = [("A", "1"), (TOKEN, "key"), (ZSH_FOLDER, "/data/shell/zsh")];
        assert_eq!(set(&command), own);
        let command = started("/opt/bin/zsh", &[], Some("/home/me/.zsh")).unwrap();
        assert!(set(&command).contains(&(OWN_FOLDER, "/home/me/.zsh")));

        // The variable of the settings is the one of the person.
        let of_the_settings = |value: EnvironmentVariable| {
            let command = ProcessCommand {
                environment: vec![value],
                ..ProcessCommand::new("zsh", [""; 0])
            };
            let folder = Path::new("/data/shell");
            let command = started_with(&command, folder, "key", Some("/other".into())).unwrap();
            let own = command.environment.iter().find(|it| it.name == OWN_FOLDER);
            (
                own.and_then(|it| it.value.clone()),
                set(&command).last().map(|it| it.1.to_owned()),
            )
        };
        let ours = Some("/data/shell/zsh".to_owned());
        let another = EnvironmentVariable::set(ZSH_FOLDER, "/mine");
        assert_eq!(
            of_the_settings(another),
            (Some("/mine".into()), ours.clone())
        );
        let without = EnvironmentVariable::remove(ZSH_FOLDER);
        assert_eq!(of_the_settings(without), (None, ours));
    }

    /// U29: bash reads the script in the place of `.bashrc`; the script reads the files of a login shell.
    #[test]
    fn u29_bash_starts_with_the_script() {
        let command = started("/bin/bash", &["--login"], None).unwrap();
        assert_eq!(
            command.arguments,
            ["--init-file", "/data/shell/bash.sh", "-i"]
        );
        assert_eq!(command.argv0.as_deref(), Some("bash"));
        assert_eq!(set(&command), [("A", "1"), (TOKEN, "key")]);
    }

    /// U29: a start that the person asked for with arguments, and every other shell, stay as they are.
    #[test]
    fn u29_another_start_has_no_script() {
        for (program, arguments) in [
            ("/bin/zsh", &["-f"][..]),
            ("/bin/zsh", &["-l", "-c", "top"]),
            ("/bin/bash", &["--norc"]),
            ("/bin/sh", &[]),
            ("/opt/bin/fish", &[]),
            ("/usr/bin/ssh", &["-l"]),
        ] {
            assert_eq!(started(program, arguments, None), None, "{program}");
        }
        assert_ne!(token(), token());
        assert_eq!(token().len(), 32);
    }

    /// U29: nobody has written the scripts: the shell starts as it is.
    #[test]
    fn u29_no_script_without_its_file() {
        let command = ProcessCommand::new("/bin/zsh", [""; 0]);
        assert_eq!(with_marks(command.clone()), (command, None));
    }
}

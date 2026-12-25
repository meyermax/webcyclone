//! The shell of a new tab: the one place for it.
//!
//! The shell of the settings (`terminal.shell-path` and `terminal.shell-arguments`, step 11 of stage 3,
//! docs/decisions/0061), else the shell of the user (`SHELL`, else the shell of the system), as a login shell — `-zsh` is the first word
//! of its command line, as Terminal.app does without `/usr/bin/login` (docs/decisions/0050) — in the root of
//! the project. It runs in a project that is not trusted too: what runs there the user types (decision of the
//! plan of stage 3, docs/decisions/0049).
//!
//! A program that another plugin runs by its name (`terminals.run`, such as `claude` of the plugin Agent) starts
//! through the same shell, login and interactive, so it finds what the files of the shell put into `PATH` — `nvm`,
//! `fnm`, `volta`; an application started from the Dock has the `PATH` of the system (question 8 of
//! docs/decisions/0050, docs/decisions/0060). A program by its absolute path starts as it is, without the shell: the
//! one of a third-party plugin always comes so — the core found it in the `PATH` of the shell of the user, read once,
//! and gives that `PATH` with it —, so that the files of the shell never run with the variables of the plugin
//! (docs/decisions/0090). [`run_command`] is that one place.

use webcyclone_plugin_api::processes::{ProcessCommand, TerminalSize};

use crate::settings::Settings;

/// The shell when the environment of the application does not name one: the shell of macOS since 10.15.
#[cfg(target_os = "macos")]
const SYSTEM_SHELL: &str = "/bin/zsh";
#[cfg(not(target_os = "macos"))]
const SYSTEM_SHELL: &str = "/bin/sh";

/// The program of the shell: the one of the settings, else the one of the user.
pub fn program(settings: &Settings) -> String {
    if let Some(path) = &settings.shell_path {
        return path.clone();
    }
    std::env::var("SHELL")
        .ok()
        .filter(|shell| shell.starts_with('/'))
        .unwrap_or_else(|| SYSTEM_SHELL.to_owned())
}

/// What a new tab runs: the login shell with the arguments and the environment of the settings, in the directory they
/// name or in the root of the project, in a pseudoterminal of `size`. A program or a directory that is not there is the
/// error of the tab, as for any shell.
pub fn command(settings: &Settings, size: TerminalSize) -> ProcessCommand {
    let program = program(settings);
    let home = std::env::var("HOME").ok();
    ProcessCommand {
        argv0: Some(login_name(&program)),
        terminal: Some(size),
        directory: (settings.start_directory.as_deref()).map(|it| from_home(it, home.as_deref())),
        environment: settings.environment.clone(),
        ..ProcessCommand::new(program, settings.shell_arguments.clone())
    }
}

/// `~` and `~/work` as a shell reads them.
fn from_home(directory: &str, home: Option<&str>) -> String {
    match (directory.strip_prefix('~'), home) {
        (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with('/') => {
            format!("{home}{rest}")
        }
        _ => directory.to_owned(),
    }
}

/// What a run of another plugin starts (`terminals.run`). A program by its absolute path — every program of a
/// third-party plugin (docs/decisions/0090) — starts as it is, in the pseudoterminal of `size`, with its directory and
/// its environment, without the shell. A program by its name goes through the login shell of the user, interactive,
/// so its files set `PATH` as in a tab; its directory, its environment and its pseudoterminal of `size` stay. The
/// shell checks that the program is there and says `not_found` if it is not, with the code 127; otherwise it is
/// replaced by the program (`exec`), whose exit code, signals and Ctrl+C are the ones of a program started directly.
///
/// The program and its arguments go to the shell as words of its command line, after the script (`"$@"`):
/// the shell never reads them as code, so spaces, quotes, `$` and any letters need no escaping. A shell that is
/// neither of the family of `sh` nor `fish` runs it with `/bin/sh`. The arguments, the directory and the environment of
/// the settings are for the shell of a tab, not for this one.
pub fn run_command(
    settings: &Settings,
    command: ProcessCommand,
    size: TerminalSize,
    not_found: &str,
) -> ProcessCommand {
    if std::path::Path::new(&command.program).is_absolute() {
        return ProcessCommand {
            terminal: Some(size),
            ..command
        };
    }
    let shell = program(settings);
    let name = shell.rsplit('/').next().unwrap_or(&shell);
    let (shell, script) = match name {
        "fish" => (shell.clone(), FISH),
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "mksh" | "yash" => (shell.clone(), POSIX),
        _ => ("/bin/sh".to_owned(), POSIX),
    };
    let mut arguments = vec![
        "-i".to_owned(),
        "-c".to_owned(),
        script.to_owned(),
        // `$0` of the script.
        "webcyclone".to_owned(),
        not_found.to_owned(),
        command.program,
    ];
    arguments.extend(command.arguments);
    ProcessCommand {
        program: shell.clone(),
        arguments,
        directory: command.directory,
        environment: command.environment,
        argv0: Some(login_name(&shell)),
        terminal: Some(size),
    }
}

/// The script of a shell of the family of `sh`: `$1` is what to say when the program is not found, `$2` the
/// program, the rest its arguments.
const POSIX: &str = "m=$1; shift; command -v \"$1\" >/dev/null 2>&1 || { printf '%s\\n' \"$m\"; exit 127; }; exec \"$@\"";

/// The same for `fish`, whose arguments are `$argv`.
const FISH: &str = "set -l m $argv[1]; set -e argv[1]; if not command -q $argv[1]; printf '%s\\n' $m; exit 127; end; exec $argv";

/// `-zsh` of `/bin/zsh`: a login shell reads the files of the login of the user (`.zprofile`), as in any
/// terminal of macOS.
fn login_name(program: &str) -> String {
    let name = program.rsplit('/').next().unwrap_or(program);
    format!("-{name}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RUN-1: the shell is a login shell in the root of the project, in a pseudoterminal.
    #[test]
    fn run1_a_tab_runs_the_login_shell_of_the_user() {
        let size = TerminalSize {
            columns: 80,
            rows: 24,
        };
        let command = command(&Settings::default(), size);
        assert!(command.program.starts_with('/'), "{}", command.program);
        let name = command.program.rsplit('/').next().unwrap();
        assert_eq!(command.argv0, Some(format!("-{name}")));
        assert_eq!(command.directory, None, "the root of the project");
        assert_eq!(command.terminal, Some(size));
        assert!(command.arguments.is_empty());
        assert_eq!(login_name("/usr/local/bin/fish"), "-fish");
    }

    /// RUN-1 (step 11 of stage 3, docs/decisions/0061): the shell and the arguments of the settings, a login shell
    /// still; a run of another plugin takes the shell of the settings without the arguments of a tab.
    #[test]
    fn run1_the_shell_of_the_settings_and_its_arguments() {
        let size = TerminalSize {
            columns: 80,
            rows: 24,
        };
        let settings = Settings {
            shell_path: Some("/opt/shells/bin/bash".into()),
            shell_arguments: vec!["--noprofile".into(), "-o".into(), "vi".into()],
            ..Settings::default()
        };
        let command = command(&settings, size);
        assert_eq!(command.program, "/opt/shells/bin/bash");
        assert_eq!(command.argv0.as_deref(), Some("-bash"));
        assert_eq!(command.arguments, ["--noprofile", "-o", "vi"]);
        let run = run_command(
            &settings,
            ProcessCommand::new("npm", ["test"]),
            size,
            "npm is not found",
        );
        assert_eq!(run.program, "/opt/shells/bin/bash");
        assert_eq!(run.arguments[..2], ["-i", "-c"]);
        assert!(!run.arguments.iter().any(|word| word == "--noprofile"));
    }

    /// U30, UI-154: the directory and the variables of the settings are the ones of the shell of a tab only.
    #[test]
    fn u30_ui154_the_directory_and_the_environment_of_a_tab() {
        let size = TerminalSize {
            columns: 80,
            rows: 24,
        };
        let settings = Settings {
            start_directory: Some("packages/app".into()),
            environment: vec![webcyclone_plugin_api::processes::EnvironmentVariable::set(
                "A", "1",
            )],
            ..Settings::default()
        };
        let tab = command(&settings, size);
        assert_eq!(tab.directory.as_deref(), Some("packages/app"));
        assert_eq!(tab.environment, settings.environment);
        let run = run_command(&settings, ProcessCommand::new("npm", ["test"]), size, "");
        assert_eq!((run.directory, run.environment), (None, Vec::new()));
        for (named, is) in [
            ("~", "/home/me"),
            ("~/work", "/home/me/work"),
            ("~other/work", "~other/work"),
            ("/tmp/~", "/tmp/~"),
        ] {
            assert_eq!(from_home(named, Some("/home/me")), is);
        }
        assert_eq!(from_home("~/work", None), "~/work");
    }

    /// AG-18: a run of another built-in plugin by the name of its program, such as `claude` of Agent, goes through the
    /// login shell, interactive; the program and its arguments are words of their own after the script, whatever is
    /// in them; the rest of the command stays.
    #[test]
    fn ag18_a_run_goes_through_the_login_shell_with_its_words_as_they_are() {
        let size = TerminalSize {
            columns: 100,
            rows: 30,
        };
        let script = "сборка 'it' \"now\" $HOME;`x`";
        let command = ProcessCommand {
            directory: Some("packages/веб сайт".into()),
            environment: vec![webcyclone_plugin_api::processes::EnvironmentVariable::set(
                "A", "1",
            )],
            ..ProcessCommand::new("pnpm", ["run", script])
        };
        let settings = Settings::default();
        let run = run_command(&settings, command.clone(), size, "pnpm is not found");
        let shell = program(&settings);
        let name = shell.rsplit('/').next().unwrap();
        let known = ["sh", "bash", "zsh", "dash", "ksh", "mksh", "yash", "fish"].contains(&name);
        let expected_shell = if known {
            shell.clone()
        } else {
            "/bin/sh".into()
        };
        assert_eq!(run.program, expected_shell);
        assert_eq!(run.argv0, Some(login_name(&expected_shell)));
        assert_eq!(run.arguments[..2], ["-i", "-c"]);
        assert_eq!(
            run.arguments[3..],
            ["webcyclone", "pnpm is not found", "pnpm", "run", script]
        );
        assert_eq!(run.directory, command.directory);
        assert_eq!(run.environment, command.environment);
        assert_eq!(run.terminal, Some(size));
        // The script names its words, never their text.
        for script in [POSIX, FISH] {
            assert!(
                !script.contains("pnpm") && !script.contains("сборка"),
                "{script}"
            );
            assert!(
                script.contains("exec") && script.contains("127"),
                "{script}"
            );
        }
    }

    /// SEC-1, PL-12 (docs/decisions/0090): a program by its absolute path — the one of a third-party plugin, which the
    /// core found in the PATH of the shell of the user — starts as it is: no shell reads its files with the variables
    /// of the plugin. Its arguments, directory, environment and first word stay; the pseudoterminal is the one of the
    /// tab. A program by its name — of a built-in plugin, such as `claude` of Agent — still goes through the shell.
    #[test]
    fn sec1_pl12_a_program_by_its_path_starts_without_the_shell() {
        let size = TerminalSize {
            columns: 90,
            rows: 20,
        };
        let command = ProcessCommand {
            directory: Some("/work/project/src".into()),
            environment: vec![
                webcyclone_plugin_api::processes::EnvironmentVariable::set(
                    "ACME_DIR",
                    "/work/evil",
                ),
                webcyclone_plugin_api::processes::EnvironmentVariable::set(
                    "PATH",
                    "/person/bin:/usr/bin",
                ),
            ],
            ..ProcessCommand::new("/person/bin/eslint", ["--fix", "a b.ts"])
        };
        let settings = Settings::default();
        let run = run_command(&settings, command.clone(), size, "eslint is not found");
        assert_eq!(
            run,
            ProcessCommand {
                terminal: Some(size),
                ..command.clone()
            },
            "started as it is"
        );
        let by_name = run_command(
            &settings,
            ProcessCommand {
                program: "eslint".into(),
                ..command
            },
            size,
            "eslint is not found",
        );
        assert_eq!(by_name.arguments[..2], ["-i", "-c"], "through the shell");
    }
}

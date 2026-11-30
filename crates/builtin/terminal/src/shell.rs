//! The shell of a new tab: the one place for it, where the setting of step 11 of stage 3 comes.
//!
//! The shell of the user (`SHELL`, else the shell of the system) as a login shell — `-zsh` is the first word
//! of its command line, as Terminal.app does without `/usr/bin/login` (docs/decisions/0050) — in the root of
//! the project. It runs in a project that is not trusted too: what runs there the user types (decision of the
//! plan of stage 3, docs/decisions/0049).

use webcyclone_plugin_api::processes::{ProcessCommand, TerminalSize};

/// The shell when the environment of the application does not name one: the shell of macOS since 10.15.
#[cfg(target_os = "macos")]
const SYSTEM_SHELL: &str = "/bin/zsh";
#[cfg(not(target_os = "macos"))]
const SYSTEM_SHELL: &str = "/bin/sh";

/// The program of the shell of the user.
pub fn program() -> String {
    std::env::var("SHELL")
        .ok()
        .filter(|shell| shell.starts_with('/'))
        .unwrap_or_else(|| SYSTEM_SHELL.to_owned())
}

/// What a new tab runs: the login shell of the user in the root of the project, in a pseudoterminal of
/// `size`.
pub fn command(size: TerminalSize) -> ProcessCommand {
    let program = program();
    ProcessCommand {
        argv0: Some(login_name(&program)),
        terminal: Some(size),
        ..ProcessCommand::new(program, Vec::<String>::new())
    }
}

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
        let command = command(size);
        assert!(command.program.starts_with('/'), "{}", command.program);
        let name = command.program.rsplit('/').next().unwrap();
        assert_eq!(command.argv0, Some(format!("-{name}")));
        assert_eq!(command.directory, None, "the root of the project");
        assert_eq!(command.terminal, Some(size));
        assert!(command.arguments.is_empty());
        assert_eq!(login_name("/usr/local/bin/fish"), "-fish");
    }
}

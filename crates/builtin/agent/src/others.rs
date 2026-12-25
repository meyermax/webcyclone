//! The agents that a person may have on this computer (L39, LG-137, docs/decisions/0212): the ones whose programs are there
//! are listed, and a row starts one in a tab of the terminal. What connects it to WebCyclone for that session the core
//! knows by the name of the agent (`plugins.agent-session`).

use webcyclone_plugin_api::processes::{ProcessCommand, ProcessOutput, Processes};

/// An agent: its name for the core, the name for the person, its program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Known {
    pub id: &'static str,
    pub title: &'static str,
    pub program: &'static str,
}

/// Besides Claude Code, whose program a setting names.
pub const KNOWN: [Known; 5] = [
    Known {
        id: "codex",
        title: "Codex",
        program: "codex",
    },
    Known {
        id: "junie",
        title: "Junie",
        program: "junie",
    },
    Known {
        id: "gemini",
        title: "Gemini CLI",
        program: "gemini",
    },
    Known {
        id: "copilot",
        title: "GitHub Copilot",
        program: "copilot",
    },
    Known {
        id: "cursor",
        title: "Cursor",
        program: "cursor-agent",
    },
];

/// Says which of the names are programs: in the `PATH` the process has, and where their installers put them.
const FIND: &str = r#"PATH=$PATH:$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin
for name in "$@"; do
  command -v "$name" >/dev/null 2>&1 && printf '%s\n' "$name"
done"#;

/// The process of the script.
pub const PROCESS: &str = "agent.find";
/// The names are short: more is not what the script says.
const SAID_LIMIT: usize = 4096;

/// The agents that are on this computer.
pub async fn installed(processes: &dyn Processes) -> Vec<Known> {
    let names = KNOWN.iter().map(|known| known.program.to_owned());
    let arguments = ["-c", FIND, "sh"]
        .map(str::to_owned)
        .into_iter()
        .chain(names);
    let command = ProcessCommand::new("/bin/sh", arguments.collect());
    let Ok(process) = processes.start(PROCESS.into(), command).await else {
        return Vec::new();
    };
    let mut said = Vec::new();
    loop {
        match processes.read(process).await {
            Ok(ProcessOutput::Standard(bytes)) if said.len() + bytes.len() <= SAID_LIMIT => {
                said.extend(bytes);
            }
            Ok(ProcessOutput::Error(_)) => {}
            Ok(ProcessOutput::Standard(_)) => {
                let _ = processes.kill(process);
                break;
            }
            Ok(ProcessOutput::Exited(_)) | Err(_) => break,
        }
    }
    named(&String::from_utf8_lossy(&said))
}

fn named(said: &str) -> Vec<Known> {
    let is_there = |known: &Known| said.lines().any(|name| name.trim() == known.program);
    KNOWN.into_iter().filter(is_there).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l39_lg137_the_agents_that_are_there() {
        let titles = |said: &str| named(said).iter().map(|one| one.title).collect::<Vec<_>>();
        assert_eq!(titles("gemini\ncodex\n"), ["Codex", "Gemini CLI"]);
        assert_eq!(titles("codex2\n"), [""; 0]);
        assert_eq!(titles(""), [""; 0]);
    }
}

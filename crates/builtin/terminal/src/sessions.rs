//! What a terminal may run besides the shell of the settings (U55, UI-149, docs/decisions/0190): another shell of this
//! computer, or `ssh` to a server. A person chooses it from a list, which the arrow beside `+` opens: the shells that are
//! there, the servers that the configuration of `ssh` names, and a field for another one.
//!
//! The connection is the business of the program `ssh`: it asks for passwords in the terminal, and the plugin neither
//! asks for them nor keeps them. Of `~/.ssh/config` it reads the names of the servers only.

use std::collections::{BTreeSet, VecDeque};

use webcyclone_plugin_api::{
    commands::Argument,
    pick_lists::PickItem,
    processes::{ProcessCommand, ProcessOutput, Processes},
    search::CommandTarget,
    texts::{Label, Message},
};

use crate::{NAME, NEW_SHELL_SESSION, NEW_SSH_SESSION, SHELL, SHELL_PATH, START_SSH_SESSION};

/// What a terminal runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Runs {
    /// The shell of the settings, else the one of the user.
    #[default]
    Shell,
    /// Another shell, by its path.
    ShellAt(String),
    /// `ssh` to a server: `name`, `person@name`, `name:port`, `ssh://…`, or a name of the configuration of `ssh`.
    Server(String),
}

impl Runs {
    /// As the store of the tabs has it (U27); the shell of the settings is not written.
    pub fn written(&self) -> Option<String> {
        match self {
            Self::Shell => None,
            Self::ShellAt(path) => Some(format!("shell {path}")),
            Self::Server(server) => Some(format!("ssh {server}")),
        }
    }

    pub fn read(written: &str) -> Option<Self> {
        let (kind, what) = written.split_once(' ')?;
        match kind {
            "shell" => Some(Self::ShellAt(what.to_owned())),
            "ssh" => Some(Self::Server(what.to_owned())),
            _ => None,
        }
    }

    /// The server a person typed; `None`: there is nothing in it.
    pub fn server(typed: &str) -> Option<Self> {
        let server: String = typed.chars().filter(|c| !c.is_control()).collect();
        let server = server.trim();
        // The whole command is what a person has at hand as often as the name.
        let server = server.strip_prefix("ssh ").unwrap_or(server).trim();
        (!server.is_empty()).then(|| Self::Server(server.to_owned()))
    }
}

/// The arguments of `ssh` for a server: what is typed is never an option of it, and a port may be after a colon, which
/// `ssh` itself reads in an address with `ssh://` only.
pub fn ssh_arguments(server: &str) -> Vec<String> {
    let port = server.rsplit_once(':').filter(|(name, port)| {
        // An address of IPv6 has more than one colon.
        !name.is_empty() && !name.contains(':') && port.parse::<u16>().is_ok()
    });
    let (server, port) = port.map_or((server, None), |(name, port)| (name, Some(port)));
    let port = port.map(|port| ["-p".to_owned(), port.to_owned()]);
    let server = ["--".to_owned(), server.to_owned()];
    port.into_iter().flatten().chain(server).collect()
}

/// The shells that are looked for, in the order of the list, where the systems and Homebrew have them. A directory that
/// is a link to another one of them, as `/bin` of Linux is, is looked through once.
const FIND_SHELLS: &str = r#"seen=:
for directory in /bin /usr/bin /usr/local/bin /opt/homebrew/bin; do
  directory=$(cd -P "$directory" 2>/dev/null && pwd -P) || continue
  case $seen in *":$directory:"*) continue ;; esac
  seen=$seen$directory:
  for name in zsh bash fish pwsh; do
    [ -f "$directory/$name" ] && [ -x "$directory/$name" ] && printf '%s\n' "$directory/$name"
  done
done"#;

/// The files that `$1` names, as `Include` of the configuration of `ssh` has them: `~` is the home, a relative name is
/// in `~/.ssh`, `*` and `?` stand for letters. Without `IFS` the shell does not cut a name at its spaces.
const READ_FILES: &str = r#"IFS=
case $1 in
  "~/"*) names=$HOME/${1#"~/"} ;;
  /*) names=$1 ;;
  *) names=$HOME/.ssh/$1 ;;
esac
for file in $names; do
  [ -f "$file" ] && [ -r "$file" ] && head -c 262144 < "$file" && echo
done"#;

/// The most that is read of what a script says.
const SAID_LIMIT: usize = 1024 * 1024;
/// How many names of files are read, and how many servers the list has.
const FILES: usize = 100;
const SERVERS: usize = 500;

/// What a script of `sh` says; nothing, when it cannot run.
async fn said(processes: &dyn Processes, script: &str, argument: &str) -> String {
    let arguments = ["-c", script, "sh", argument].map(str::to_owned);
    let command = ProcessCommand::new("/bin/sh", arguments.to_vec());
    let Ok(process) = processes.start(SHELL.into(), command).await else {
        return String::new();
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
    String::from_utf8_lossy(&said).into_owned()
}

/// The shells of this computer, `own` first: the one that a new tab has.
async fn shells(processes: &dyn Processes, own: &str) -> Vec<String> {
    let found = said(processes, FIND_SHELLS, "").await;
    let mut found: Vec<&str> = found.lines().filter(|path| *path != own).collect();
    let place = |path: &&str| {
        let name = name_of(path);
        ["zsh", "bash", "fish"].iter().position(|it| *it == name)
    };
    // The ones of one name stay in the order of the directories.
    found.sort_by_key(|path| place(path).unwrap_or(usize::MAX));
    let all = std::iter::once(own).chain(found);
    all.map(str::to_owned).collect()
}

/// `fish` of `/opt/homebrew/bin/fish`.
pub fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// A line of the configuration of `ssh` that says something of the servers there are.
#[derive(Debug, PartialEq)]
enum Line {
    /// The names of a `Host`, without the patterns.
    Servers(Vec<String>),
    /// The files of an `Include`.
    Files(Vec<String>),
}

/// The lines of a configuration, see `ssh_config(5)`: a keyword in letters of any case, a space or `=`, and words, which
/// may be in quotes; the rest of a line after a word with `#` is a comment.
fn lines(config: &str) -> Vec<Line> {
    let lines = config.lines().filter_map(|line| {
        let line = line.trim();
        let end = line.find(|c: char| c.is_whitespace() || c == '=')?;
        let (keyword, rest) = line.split_at(end);
        let rest = rest.trim_start();
        let words = words(rest.strip_prefix('=').unwrap_or(rest));
        match keyword.to_ascii_lowercase().as_str() {
            "host" => {
                // `!name` takes a name out of a pattern.
                let is_a_name = |word: &String| {
                    !word.starts_with(['!', '-']) && !word.contains(['*', '?']) && !word.is_empty()
                };
                Some(Line::Servers(words.into_iter().filter(is_a_name).collect()))
            }
            "include" => Some(Line::Files(words)),
            _ => None,
        }
    });
    lines.collect()
}

fn words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut rest = text.trim_start();
    while !rest.is_empty() && !rest.starts_with('#') {
        let (word, after) = match rest.strip_prefix('"') {
            Some(quoted) => quoted.split_once('"').unwrap_or((quoted, "")),
            None => {
                let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                rest.split_at(end)
            }
        };
        words.push(word.to_owned());
        rest = after.trim_start();
    }
    words
}

/// The servers that `~/.ssh/config` names and the files it includes, in their order.
async fn servers(processes: &dyn Processes) -> Vec<String> {
    let mut servers = Vec::new();
    let mut seen = BTreeSet::new();
    // Files may include each other.
    let mut read = BTreeSet::new();
    let mut left = VecDeque::from([Line::Files(vec!["config".into()])]);
    while let Some(line) = left.pop_front() {
        match line {
            Line::Servers(names) => {
                let new = names.into_iter().filter(|name| seen.insert(name.clone()));
                servers.extend(new);
            }
            Line::Files(names) => {
                let mut of_the_files = Vec::new();
                for name in names {
                    if read.len() < FILES && read.insert(name.clone()) {
                        of_the_files.extend(lines(&said(processes, READ_FILES, &name).await));
                    }
                }
                // What a file says is where its name is.
                for line in of_the_files.into_iter().rev() {
                    left.push_front(line);
                }
            }
        }
    }
    servers.truncate(SERVERS);
    servers
}

/// The list of what a new tab may run: the shells, the shell `own` of a new tab first, then the servers.
pub async fn items(processes: &dyn Processes, own: &str) -> Vec<PickItem> {
    let item = |group: &str, label, detail, command: &str, arguments| PickItem {
        label,
        detail,
        icon: None,
        group_key: Some(group.into()),
        pinned: false,
        command: CommandTarget {
            command: command.into(),
            arguments,
        },
    };
    let shells = shells(processes, own).await.into_iter().map(|path| {
        let arguments = vec![Argument::new(SHELL_PATH, path.clone())];
        let label = Label::Data(name_of(&path).to_owned());
        item(
            "sessions.shells",
            label,
            Some(path),
            NEW_SHELL_SESSION,
            arguments,
        )
    });
    let mut items: Vec<PickItem> = shells.collect();
    items.extend(servers(processes).await.into_iter().map(|server| {
        let arguments = vec![Argument::new(NAME, server.clone())];
        let label = Label::Data(server);
        item("sessions.servers", label, None, NEW_SSH_SESSION, arguments)
    }));
    let another = Label::Message(Message::new("sessions.another_server"));
    let another = item(
        "sessions.servers",
        another,
        None,
        START_SSH_SESSION,
        Vec::new(),
    );
    items.push(another);
    items
}

#[cfg(test)]
mod tests {
    use std::{
        pin::pin,
        sync::Mutex,
        task::{Context, Poll, Waker},
    };

    use webcyclone_plugin_api::{
        BoxFuture,
        errors::ApiError,
        processes::{ForegroundGroup, TerminalSize},
    };

    use super::*;

    /// The scripts of the test: each says what `says` has for its argument, in parts, and ends.
    struct Scripts<F> {
        says: F,
        /// What is left of the output of each one that was started.
        left: Mutex<Vec<VecDeque<Vec<u8>>>>,
        killed: Mutex<Vec<u32>>,
    }

    impl<F: Fn(&str) -> Vec<Vec<u8>>> Scripts<F> {
        fn new(says: F) -> Self {
            Self {
                says,
                left: Mutex::default(),
                killed: Mutex::default(),
            }
        }

        fn started(&self) -> usize {
            self.left.lock().unwrap().len()
        }
    }

    impl<F> Processes for Scripts<F>
    where
        F: Fn(&str) -> Vec<Vec<u8>> + Send + Sync + 'static,
    {
        fn start(
            &self,
            _: String,
            command: ProcessCommand,
        ) -> BoxFuture<'_, Result<u32, ApiError>> {
            let argument = command.arguments.last().cloned().unwrap_or_default();
            let mut left = self.left.lock().unwrap();
            left.push((self.says)(&argument).into());
            let process = left.len() as u32 - 1;
            Box::pin(async move { Ok(process) })
        }

        fn read(&self, process: u32) -> BoxFuture<'_, Result<ProcessOutput, ApiError>> {
            let part = self.left.lock().unwrap()[process as usize].pop_front();
            let output = part.map_or(ProcessOutput::Exited(Some(0)), ProcessOutput::Standard);
            Box::pin(async move { Ok(output) })
        }

        fn kill(&self, process: u32) -> Result<(), ApiError> {
            self.killed.lock().unwrap().push(process);
            Ok(())
        }

        fn write(&self, _: u32, _: Vec<u8>) -> Result<(), ApiError> {
            Ok(())
        }

        fn close_input(&self, _: u32) -> Result<(), ApiError> {
            Ok(())
        }

        fn finish_before_leaving(&self, _: u32, _: Message) -> Result<(), ApiError> {
            Ok(())
        }

        fn resize(&self, _: u32, _: TerminalSize) -> Result<(), ApiError> {
            Ok(())
        }

        fn foreground(&self, _: u32) -> Result<Option<ForegroundGroup>, ApiError> {
            Ok(None)
        }
    }

    /// The answer of a future that waits for nothing.
    fn now<T>(future: impl Future<Output = T>) -> T {
        match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(answer) => answer,
            Poll::Pending => panic!("it waits"),
        }
    }

    /// U55, UI-149: the shell of a new tab is first, then zsh, bash, fish and the others, the ones of a name in the order
    /// of the directories.
    #[test]
    fn u55_ui149_the_order_of_the_shells() {
        let found =
            "/bin/bash\n/bin/zsh\n/opt/bin/fish\n/opt/bin/pwsh\n/opt/bin/zsh\n/opt/bin/bash\n";
        let scripts = Scripts::new(move |_: &str| vec![found.into()]);
        assert_eq!(
            now(shells(&scripts, "/opt/bin/bash")),
            [
                "/opt/bin/bash",
                "/bin/zsh",
                "/opt/bin/zsh",
                "/bin/bash",
                "/opt/bin/fish",
                "/opt/bin/pwsh",
            ]
        );
    }

    /// U55, REL-1: files that include one another are read up to a limit, and the list has one too.
    #[test]
    fn u55_rel1_the_servers_have_their_limits() {
        let scripts = Scripts::new(|name: &str| {
            let number: usize = name.trim_start_matches("file").parse().unwrap_or(0);
            let next = match number {
                0..300 => format!("Include file{}\n", number + 1),
                _ => String::new(),
            };
            vec![format!("Host server{number}\n{next}").into_bytes()]
        });
        assert_eq!(now(servers(&scripts)).len(), FILES);
        assert_eq!(scripts.started(), FILES);
        let scripts = Scripts::new(|_: &str| {
            let hosts = (0..SERVERS + 5).map(|number| format!("Host server{number}\n"));
            vec![hosts.collect::<String>().into_bytes()]
        });
        assert_eq!(now(servers(&scripts)).len(), SERVERS);
    }

    /// U55, REL-1: a script that says more than anybody reads is ended, and what it said before counts.
    #[test]
    fn u55_rel1_what_a_script_says_has_its_limit() {
        const PART: usize = 64 * 1024;
        let scripts = Scripts::new(|_: &str| vec![vec![b'a'; PART]; 2 * SAID_LIMIT / PART]);
        assert_eq!(now(said(&scripts, FIND_SHELLS, "")).len(), SAID_LIMIT);
        assert_eq!(*scripts.killed.lock().unwrap(), [0]);
        let scripts = Scripts::new(|_: &str| vec![vec![b'a'; PART]; SAID_LIMIT / PART]);
        assert_eq!(now(said(&scripts, FIND_SHELLS, "")).len(), SAID_LIMIT);
        assert!(scripts.killed.lock().unwrap().is_empty());
    }

    fn servers_of(names: &[&str]) -> Line {
        Line::Servers(names.iter().map(|&name| name.to_owned()).collect())
    }

    /// U55, UI-149: the names of the servers of a configuration of `ssh`, and nothing else of it.
    #[test]
    fn u55_ui149_the_servers_of_a_configuration() {
        let config = "# Host commented\n\
                      Host build  stage.example.com # the two\n\
                      \tHostName 10.0.0.1\n\
                      \tIdentityFile ~/.ssh/secret\n\
                      host=\"with space\" *.corp !gate web? -oProxyCommand=x\n\
                      HOST = last\n\
                      Hostname no\n\
                      Match host other\n\
                      Include conf.d/* \"~/more servers\"\n\
                      Host";
        let files = vec!["conf.d/*".to_owned(), "~/more servers".to_owned()];
        assert_eq!(
            lines(config),
            [
                servers_of(&["build", "stage.example.com"]),
                servers_of(&["with space"]),
                servers_of(&["last"]),
                Line::Files(files),
            ]
        );
    }

    /// U55: what a person types is a server and never an option of `ssh`.
    #[test]
    fn u55_ui149_the_arguments_of_ssh() {
        for (server, arguments) in [
            ("build", vec!["--", "build"]),
            ("me@build:2222", vec!["-p", "2222", "--", "me@build"]),
            ("-oProxyCommand=x", vec!["--", "-oProxyCommand=x"]),
            ("ssh://me@build:22", vec!["--", "ssh://me@build:22"]),
            ("fe80::1", vec!["--", "fe80::1"]),
            ("build:http", vec!["--", "build:http"]),
            ("build:70000", vec!["--", "build:70000"]),
            (":22", vec!["--", ":22"]),
        ] {
            assert_eq!(ssh_arguments(server), arguments, "{server}");
        }
    }

    #[test]
    fn u55_ui149_the_server_a_person_typed() {
        let server = |name: &str| Some(Runs::Server(name.into()));
        assert_eq!(Runs::server(" me@build\n"), server("me@build"));
        assert_eq!(Runs::server("ssh me@build"), server("me@build"));
        assert_eq!(Runs::server("me@\x07build\x1b"), server("me@build"));
        for name in ["sshd", "ssh"] {
            assert_eq!(Runs::server(name), server(name));
        }
        for nothing in ["", "  ", "\t"] {
            assert_eq!(Runs::server(nothing), None, "{nothing:?}");
        }
    }

    /// U27: what a terminal ran comes back as it was.
    #[test]
    fn u55_ui147_what_runs_is_written_and_read() {
        assert_eq!(Runs::Shell.written(), None);
        for runs in [
            Runs::ShellAt("/opt/my shells/fish".into()),
            Runs::Server("me@build:22".into()),
        ] {
            assert_eq!(Runs::read(&runs.written().unwrap()), Some(runs));
        }
        assert_eq!(Runs::read("program /bin/sh"), None);
        assert_eq!(Runs::read("shell"), None);
    }
}

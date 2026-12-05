//! One launch of the application.

use std::{
    io::{BufRead as _, BufReader, Read as _},
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

/// The file where the application keeps the projects that were open, in the directory of the user.
const SESSION: &str = "session.toml";

/// What to start.
pub struct Application<'a> {
    pub binary: &'a Path,
    pub project: &'a Path,
    /// The files of the user: the benchmark neither depends on the real ones nor changes them.
    pub config: &'a Path,
    pub plugins: Plugins,
}

/// The third-party plugins of a launch (stage 4, docs/decisions/0083).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plugins {
    /// There are none: the application must not make anything of WASM (`startup wasm …`, PL-3).
    None,
    /// The folder of the plugins of the files of the user has some.
    Some,
    /// The same, and what wasmtime compiled for them is forgotten before each launch: the engine and the converter
    /// are compiled again ([`crate::plugins::CACHE`]).
    WithoutCache,
}

/// The application runs. It ends when this is dropped.
pub struct Running {
    child: Child,
    started: Instant,
    /// The lines of the standard output, with the time they came.
    lines: Receiver<(Instant, String)>,
    errors: Arc<Mutex<String>>,
    plugins: Plugins,
    /// What it said it started to make of WASM so far (`startup wasm …`), in that order.
    wasm: Vec<String>,
}

/// The project is on the screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    /// From the start of the process to `main`: the work of the system.
    pub main: Duration,
    /// From the start of the process to the frame with the project.
    pub content: Duration,
    /// Size and scale, such as `1440x900@2`.
    pub window: String,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Shown(Shown),
    /// The launch says nothing about the application; it is worth another try. And why.
    Disturbed(&'static str),
}

pub const OUT_OF_SIGHT: &str =
    "its window is out of sight: behind another window, or the display sleeps";

pub const OUT_OF_FOCUS: &str = "its window is out of sight or not active: frames come less often";

/// What the application found when it was asked to measure itself (`--benchmark`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Measured {
    pub keystrokes: Vec<Keystroke>,
    /// From the command that opens a file to the frame with its text.
    pub text: Option<Duration>,
    /// The same to the frame with the colours of the syntax.
    pub highlighting: Option<Duration>,
    /// From the frame with the project to the moment the list of files of the search is complete.
    pub list: Option<Duration>,
    /// From the last key of a query in Search Everywhere to the first frame with its files.
    pub searches: Vec<Duration>,
    /// From the frame with the text of the file to the first list of completions of the language server.
    pub server: Option<Duration>,
    /// The time of the processor that the language server took from that moment to the end.
    pub server_work: Option<Duration>,
    /// How many keystrokes had the list of completions in their frame.
    pub with_list: Option<usize>,
    /// From the command of each third-party plugin that was not woken to the end of its call, in their order.
    pub activations: Vec<Duration>,
    /// From each write of the source of a draft to its new behaviour.
    pub reloads: Vec<Duration>,
    /// What each third-party plugin cost while the scenario ran.
    pub plugins: Vec<PluginCost>,
}

/// What a third-party plugin cost while a scenario ran (`benchmark plugin …`): its state at the end, its calls and
/// how many of them ended with an error or were stopped by their limit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginCost {
    pub id: String,
    pub state: String,
    pub calls: u64,
    pub errors: u64,
}

/// Where the time of a keystroke went.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keystroke {
    /// The main thread was busy.
    pub queued: Duration,
    pub handled: Duration,
    pub drawn: Duration,
    /// From the keystroke to the end of showing its frame. The display was waited for, too.
    pub shown: Duration,
}

impl Keystroke {
    /// To the frame that is ready, without the wait for the display.
    pub fn latency(&self) -> Duration {
        self.queued + self.handled + self.drawn
    }
}

/// A line of `--benchmark`, besides the ones of `--report-startup`.
#[derive(Debug, PartialEq)]
enum Finding<'a> {
    Keystroke(Keystroke),
    Text(Duration),
    Highlighting(Duration),
    List(Duration),
    Search(Duration),
    Server(Duration),
    CompletionList(usize),
    Activation(Duration),
    Reload(Duration),
    Plugin {
        id: &'a str,
        state: &'a str,
        calls: u64,
        errors: u64,
    },
    Done,
    Disturbed,
    Failed(&'a str),
}

impl<'a> Finding<'a> {
    /// `None` for what the application prints about something else.
    fn parse(line: &'a str) -> Option<Self> {
        if let Some(reason) = line.strip_prefix("benchmark failed ") {
            return Some(Self::Failed(reason));
        }
        let time = |micros: &str| micros.parse().ok().map(Duration::from_micros);
        let words: Vec<&str> = line.strip_prefix("benchmark ")?.split(' ').collect();
        Some(match words.as_slice() {
            ["keystroke", queued, handled, drawn, shown] => Self::Keystroke(Keystroke {
                queued: time(queued)?,
                handled: time(handled)?,
                drawn: time(drawn)?,
                shown: time(shown)?,
            }),
            ["text", text] => Self::Text(time(text)?),
            ["highlighting", highlighting] => Self::Highlighting(time(highlighting)?),
            ["list", list] => Self::List(time(list)?),
            ["search", search] => Self::Search(time(search)?),
            ["server", server] => Self::Server(time(server)?),
            ["completion-list", keystrokes] => Self::CompletionList(keystrokes.parse().ok()?),
            ["activation", activation] => Self::Activation(time(activation)?),
            ["reload", reload] => Self::Reload(time(reload)?),
            ["plugin", id, state, calls, errors] => Self::Plugin {
                id,
                state,
                calls: calls.parse().ok()?,
                errors: errors.parse().ok()?,
            },
            ["done"] => Self::Done,
            ["disturbed"] => Self::Disturbed,
            _ => return None,
        })
    }
}

/// A line of `--report-startup`.
#[derive(Debug, PartialEq)]
enum Milestone<'a> {
    Main,
    FirstFrame,
    Content {
        is_active: bool,
        window: &'a str,
    },
    Failed(&'a str),
    Hidden,
    /// It started to make a module of WASM of the third-party plugins: `engine`, `converter`, `grammar`.
    Wasm(&'a str),
}

impl<'a> Milestone<'a> {
    /// `None` for what the application prints about something else.
    fn parse(line: &'a str) -> Option<Self> {
        if let Some(reason) = line.strip_prefix("startup failed ") {
            return Some(Self::Failed(reason));
        }
        let words: Vec<&str> = line.split(' ').collect();
        Some(match words.as_slice() {
            ["startup", "main"] => Self::Main,
            ["startup", "first-frame"] => Self::FirstFrame,
            ["startup", "hidden"] => Self::Hidden,
            ["startup", "wasm", part] => Self::Wasm(part),
            [
                "startup",
                "content",
                state @ ("active" | "inactive"),
                window,
            ] => Self::Content {
                is_active: *state == "active",
                window,
            },
            _ => return None,
        })
    }
}

impl Application<'_> {
    /// `scenario` is what it measures itself: `typing:KEYSTROKES:PATH`, `open:PATH` or `search:QUERY`, the
    /// first two also after `server:`.
    pub fn start(&self, scenario: Option<&str>) -> Result<Running, String> {
        // Every launch opens only its project: what an earlier launch left open would open again (REL-3,
        // docs/decisions/0041). The file may not be there.
        let _ = std::fs::remove_file(self.config.join(SESSION));
        if self.plugins == Plugins::WithoutCache {
            let cache = self.config.join(crate::plugins::CACHE);
            match std::fs::remove_dir_all(&cache) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(format!("cannot remove {}: {error}", cache.display()));
                }
                _ => {}
            }
        }
        let mut command = Command::new(self.binary);
        match scenario {
            Some(scenario) => command.args(["--benchmark", scenario]),
            None => command.arg("--report-startup"),
        };
        command
            .arg(self.project)
            .env("WEBCYCLONE_CONFIG_DIR", self.config)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let started = Instant::now();
        let mut child = command
            .spawn()
            .map_err(|error| format!("cannot start {}: {error}", self.binary.display()))?;

        let output = child.stdout.take().expect("it is piped");
        let (sender, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if sender.send((Instant::now(), line)).is_err() {
                    return;
                }
            }
        });
        let mut stderr = child.stderr.take().expect("it is piped");
        let errors = Arc::new(Mutex::new(String::new()));
        let written = errors.clone();
        thread::spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(read @ 1..) = stderr.read(&mut buffer) {
                let text = String::from_utf8_lossy(&buffer[..read]);
                written.lock().expect("nothing panics").push_str(&text);
            }
        });
        Ok(Running {
            child,
            started,
            lines,
            errors,
            plugins: self.plugins,
            wasm: Vec::new(),
        })
    }
}

impl Running {
    pub fn id(&self) -> u32 {
        self.child.id()
    }

    /// The processes the application started that run now, such as its language server.
    pub fn children(&self) -> Result<Vec<u32>, String> {
        children_of(self.id())
    }

    /// Takes down what a line says about WASM.
    fn note(&mut self, line: &str) {
        if let Some(Milestone::Wasm(part)) = Milestone::parse(line)
            && !self.wasm.iter().any(|made| made == part)
        {
            self.wasm.push(part.to_owned());
        }
    }

    /// What it said it started to make of WASM so far, with the lines that came since it was last asked. An error
    /// for an application without third-party plugins that made something (PL-3, docs/decisions/0083).
    pub fn wasm(&mut self) -> Result<Vec<String>, String> {
        let lines: Vec<String> = self.lines.try_iter().map(|(_, line)| line).collect();
        for line in lines {
            self.note(&line);
        }
        if self.plugins == Plugins::None && !self.wasm.is_empty() {
            return Err(self.failure(&format!(
                "started to make WASM without a third-party plugin: {} (PL-3)",
                self.wasm.join(", ")
            )));
        }
        Ok(self.wasm.clone())
    }

    /// Waits until the project is on the screen.
    pub fn wait_for_content(&mut self, limit: Duration) -> Result<Outcome, String> {
        let deadline = self.started + limit;
        let mut main = None;
        let mut last = "none";
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let (at, line) = match self.lines.recv_timeout(left) {
                Ok(line) => line,
                Err(RecvTimeoutError::Timeout) => {
                    return Err(self.failure(&format!(
                        "did not show the project within {} s (the last milestone: {last})",
                        limit.as_secs_f64()
                    )));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    let ended = self.ended();
                    return Err(self.failure(&format!(
                        "{ended} before it showed the project (the last milestone: {last})"
                    )));
                }
            };
            let elapsed = at - self.started;
            self.note(&line);
            match Milestone::parse(&line) {
                None | Some(Milestone::Wasm(_)) => {}
                Some(Milestone::Main) => {
                    main = Some(elapsed);
                    last = "main; it drew nothing, as without a screen";
                }
                Some(Milestone::FirstFrame) => last = "first frame",
                Some(Milestone::Failed(reason)) => {
                    return Err(self.failure(&format!("cannot show the project: {reason}")));
                }
                Some(Milestone::Hidden) => {
                    return Ok(Outcome::Disturbed(OUT_OF_SIGHT));
                }
                Some(Milestone::Content { is_active, window }) => {
                    let Some(main) = main else {
                        return Err(self.failure("showed the project without `startup main`"));
                    };
                    if !is_active {
                        return Ok(Outcome::Disturbed(
                            "its window is not active: frames come less often",
                        ));
                    }
                    return Ok(Outcome::Shown(Shown {
                        main,
                        content: elapsed,
                        window: window.to_owned(),
                    }));
                }
            }
        }
    }

    /// Waits until the application has measured itself. `None` if it was disturbed.
    pub fn wait_for_findings(&mut self, limit: Duration) -> Result<Option<Measured>, String> {
        let deadline = Instant::now() + limit;
        let mut measured = Measured::default();
        // The time the language server had taken when it answered first.
        let mut worked = None;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let line = match self.lines.recv_timeout(left) {
                Ok((_, line)) => line,
                Err(RecvTimeoutError::Timeout) => {
                    return Err(
                        self.failure(&format!("did not measure within {} s", limit.as_secs_f64()))
                    );
                }
                Err(RecvTimeoutError::Disconnected) => {
                    let ended = self.ended();
                    return Err(self.failure(&format!("{ended} while it measured")));
                }
            };
            self.note(&line);
            if Milestone::parse(&line) == Some(Milestone::Hidden) {
                return Ok(None);
            }
            match Finding::parse(&line) {
                None => {}
                Some(Finding::Keystroke(keystroke)) => measured.keystrokes.push(keystroke),
                Some(Finding::Text(text)) => measured.text = Some(text),
                Some(Finding::Highlighting(time)) => measured.highlighting = Some(time),
                Some(Finding::List(time)) => measured.list = Some(time),
                Some(Finding::Search(time)) => measured.searches.push(time),
                Some(Finding::Server(time)) => {
                    measured.server = Some(time);
                    worked = Some(self.work_of_children()?);
                }
                Some(Finding::CompletionList(count)) => measured.with_list = Some(count),
                Some(Finding::Activation(time)) => measured.activations.push(time),
                Some(Finding::Reload(time)) => measured.reloads.push(time),
                Some(Finding::Plugin {
                    id,
                    state,
                    calls,
                    errors,
                }) => measured.plugins.push(PluginCost {
                    id: id.to_owned(),
                    state: state.to_owned(),
                    calls,
                    errors,
                }),
                Some(Finding::Done) => {
                    if let Some(worked) = worked {
                        let work = self.work_of_children()?.saturating_sub(worked);
                        measured.server_work = Some(work);
                    }
                    return Ok(Some(measured));
                }
                Some(Finding::Disturbed) => return Ok(None),
                Some(Finding::Failed(reason)) => {
                    return Err(self.failure(&format!("cannot measure: {reason}")));
                }
            }
        }
    }

    /// Whether the window was in sight since the project was shown: a window that nobody sees is not
    /// what is measured. An error if the application is gone.
    pub fn was_in_sight(&mut self) -> Result<bool, String> {
        match self.child.try_wait() {
            Ok(None) => {
                let lines: Vec<String> = self.lines.try_iter().map(|(_, line)| line).collect();
                lines.iter().for_each(|line| self.note(line));
                let is_hidden = |line: &String| Milestone::parse(line) == Some(Milestone::Hidden);
                Ok(!lines.iter().any(is_hidden))
            }
            _ => {
                let ended = self.ended();
                Err(self.failure(&format!("{ended} after it showed the project")))
            }
        }
    }

    /// The time of the processor its children took: the language server.
    fn work_of_children(&mut self) -> Result<Duration, String> {
        let children = self.children()?;
        if children.is_empty() {
            return Err(self.failure("runs no language server next to it"));
        }
        children.into_iter().map(work_of).sum()
    }

    /// How it ended. It closes its output a moment earlier.
    fn ended(&mut self) -> String {
        for _ in 0..100 {
            if let Ok(Some(status)) = self.child.try_wait() {
                return format!("ended ({status})");
            }
            thread::sleep(Duration::from_millis(10));
        }
        "closed its output".to_owned()
    }

    fn failure(&self, what: &str) -> String {
        // What was written last may still be in the pipe.
        thread::sleep(Duration::from_millis(50));
        let errors = self.errors.lock().expect("nothing panics");
        match errors.trim() {
            "" => format!("the application {what}"),
            errors => format!("the application {what}; it wrote: {errors}"),
        }
    }
}

impl Drop for Running {
    /// Its own process and its children, such as the language server, and no other one: stations that work
    /// in parallel start binaries with this name. The children are found first: without their parent they
    /// would be another's.
    fn drop(&mut self) {
        let children = self.children().unwrap_or_default();
        let _ = self.child.kill();
        let _ = self.child.wait();
        for child in children {
            let _ = Command::new("/bin/kill")
                .args(["-KILL", &child.to_string()])
                .stderr(Stdio::null())
                .status();
        }
    }
}

/// The processes whose parent is `process`.
pub fn children_of(process: u32) -> Result<Vec<u32>, String> {
    let output = Command::new("/usr/bin/pgrep")
        .args(["-P", &process.to_string()])
        .output()
        .map_err(|error| format!("cannot run pgrep: {error}"))?;
    // 1: there are none.
    if !output.status.success() && output.status.code() != Some(1) {
        let errors = String::from_utf8_lossy(&output.stderr);
        return Err(format!("pgrep -P {process} failed: {}", errors.trim()));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let numbers = text.split_whitespace().map(str::parse);
    numbers
        .collect::<Result<_, _>>()
        .map_err(|_| format!("pgrep -P {process} printed something else: {text}"))
}

/// The time of the processor a process took so far, user and system, as `ps` says.
pub fn work_of(process: u32) -> Result<Duration, String> {
    let text = crate::conditions::output("/bin/ps", &["-o", "time=", "-p", &process.to_string()])?;
    parse_time(text.trim())
        .ok_or_else(|| format!("ps says the time of {process} is `{}`", text.trim()))
}

/// `1:02:03.45`, `2:03.45` or `3.45`.
fn parse_time(text: &str) -> Option<Duration> {
    let mut parts = text.rsplit(':');
    let seconds: f64 = parts.next()?.parse().ok()?;
    let mut total = seconds;
    for multiplier in [60., 3600.] {
        let Some(part) = parts.next() else { break };
        total += multiplier * part.parse::<f64>().ok()?;
    }
    if parts.next().is_some() || !total.is_finite() || total < 0. {
        return None;
    }
    Some(Duration::from_secs_f64(total))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines are the ones `webcyclone_app::Milestone` prints; its tests have them too.
    #[test]
    fn qa1_the_lines_of_the_report_are_understood_and_other_lines_are_not() {
        let content = |is_active, window| Some(Milestone::Content { is_active, window });
        for (line, milestone) in [
            ("startup main", Some(Milestone::Main)),
            ("startup first-frame", Some(Milestone::FirstFrame)),
            ("startup hidden", Some(Milestone::Hidden)),
            (
                "startup failed project /a b: there is no such directory",
                Some(Milestone::Failed(
                    "project /a b: there is no such directory",
                )),
            ),
            (
                "startup content active 1440x899.5@2",
                content(true, "1440x899.5@2"),
            ),
            (
                "startup content inactive 1440x899.5@2",
                content(false, "1440x899.5@2"),
            ),
            ("startup wasm engine", Some(Milestone::Wasm("engine"))),
            ("startup wasm", None),
            ("startup content", None),
            ("startup content soon 1440x899.5@2", None),
            ("a startup main", None),
            ("", None),
        ] {
            assert_eq!(Milestone::parse(line), milestone, "{line}");
        }
    }

    /// The lines are the ones `webcyclone_app::Measurement` prints; its tests have them too.
    #[test]
    fn qa1_the_lines_of_the_findings_are_understood_and_other_lines_are_not() {
        let micros = Duration::from_micros;
        for (line, finding) in [
            (
                "benchmark keystroke 15 140 1275 5578",
                Some(Finding::Keystroke(Keystroke {
                    queued: micros(15),
                    handled: micros(140),
                    drawn: micros(1275),
                    shown: micros(5578),
                })),
            ),
            ("benchmark text 48123", Some(Finding::Text(micros(48_123)))),
            (
                "benchmark highlighting 552000",
                Some(Finding::Highlighting(micros(552_000))),
            ),
            (
                "benchmark list 1200300",
                Some(Finding::List(micros(1_200_300))),
            ),
            (
                "benchmark search 31337",
                Some(Finding::Search(micros(31_337))),
            ),
            ("benchmark search", None),
            (
                "benchmark server 2500000",
                Some(Finding::Server(micros(2_500_000))),
            ),
            (
                "benchmark completion-list 692",
                Some(Finding::CompletionList(692)),
            ),
            ("benchmark completion-list -1", None),
            (
                "benchmark activation 3550",
                Some(Finding::Activation(micros(3550))),
            ),
            (
                "benchmark reload 62100",
                Some(Finding::Reload(micros(62_100))),
            ),
            (
                "benchmark plugin acme.endless running 120 117",
                Some(Finding::Plugin {
                    id: "acme.endless",
                    state: "running",
                    calls: 120,
                    errors: 117,
                }),
            ),
            ("benchmark plugin acme.endless running 120", None),
            ("benchmark plugin acme.endless running x 1", None),
            ("benchmark activation", None),
            ("benchmark server", None),
            ("benchmark done", Some(Finding::Done)),
            ("benchmark disturbed", Some(Finding::Disturbed)),
            (
                "benchmark failed the tab is gone",
                Some(Finding::Failed("the tab is gone")),
            ),
            ("benchmark keystroke 15 140 1275", None),
            ("benchmark keystroke 15 140 1275 x", None),
            ("benchmark text", None),
            ("benchmark text -1", None),
            ("a benchmark done", None),
            ("startup main", None),
        ] {
            assert_eq!(Finding::parse(line), finding, "{line}");
        }
    }

    #[test]
    fn qa1_the_time_of_the_processor_is_read_as_ps_writes_it() {
        let seconds = Duration::from_secs_f64;
        assert_eq!(parse_time("0:00.04"), Some(seconds(0.04)));
        assert_eq!(parse_time("2:03.50"), Some(seconds(123.5)));
        assert_eq!(parse_time("1:02:03.50"), Some(seconds(3723.5)));
        assert_eq!(parse_time("3.25"), Some(seconds(3.25)));
        for wrong in ["", "1:2:3:4.0", "a:00.1", "-1.0"] {
            assert_eq!(parse_time(wrong), None, "{wrong}");
        }
        assert!(work_of(std::process::id()).is_ok());
        let mut child = Command::new("/bin/sleep").arg("5").spawn().unwrap();
        let children = children_of(std::process::id()).unwrap();
        let _ = child.kill();
        let _ = child.wait();
        assert!(children.contains(&child.id()), "{children:?}");
    }

    #[test]
    fn qa1_the_wait_for_the_display_is_not_a_part_of_the_latency() {
        let keystroke = Keystroke {
            queued: Duration::from_millis(1),
            handled: Duration::from_millis(20),
            drawn: Duration::from_millis(300),
            shown: Duration::from_millis(4000),
        };
        assert_eq!(keystroke.latency(), Duration::from_millis(321));
    }
}

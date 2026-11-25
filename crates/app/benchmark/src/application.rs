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

/// What to start.
pub struct Application<'a> {
    pub binary: &'a Path,
    pub project: &'a Path,
    /// The files of the user: the benchmark neither depends on the real ones nor changes them.
    pub config: &'a Path,
}

/// The application runs. It ends when this is dropped.
pub struct Running {
    child: Child,
    started: Instant,
    /// The lines of the standard output, with the time they came.
    lines: Receiver<(Instant, String)>,
    errors: Arc<Mutex<String>>,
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

/// A line of `--report-startup`.
#[derive(Debug, PartialEq)]
enum Milestone<'a> {
    Main,
    FirstFrame,
    Content { is_active: bool, window: &'a str },
    Failed(&'a str),
    Hidden,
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
    pub fn start(&self) -> Result<Running, String> {
        let mut command = Command::new(self.binary);
        command
            .arg("--report-startup")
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
        })
    }
}

impl Running {
    pub fn id(&self) -> u32 {
        self.child.id()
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
            match Milestone::parse(&line) {
                None => {}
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

    /// Whether the window was in sight since the project was shown: a window that nobody sees is not
    /// what is measured. An error if the application is gone.
    pub fn was_in_sight(&mut self) -> Result<bool, String> {
        match self.child.try_wait() {
            Ok(None) => {
                let mut lines = self.lines.try_iter();
                Ok(!lines.any(|(_, line)| Milestone::parse(&line) == Some(Milestone::Hidden)))
            }
            _ => {
                let ended = self.ended();
                Err(self.failure(&format!("{ended} after it showed the project")))
            }
        }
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
    /// Its own process and no other one: stations that work in parallel start binaries with this name.
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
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
            ("startup content", None),
            ("startup content soon 1440x899.5@2", None),
            ("a startup main", None),
            ("", None),
        ] {
            assert_eq!(Milestone::parse(line), milestone, "{line}");
        }
    }
}

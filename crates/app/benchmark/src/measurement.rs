//! The launches of one run: the numbers of stage 1 (`docs/decisions/0014`), of the editor
//! (`docs/decisions/0023`) and of decision 2 of the plan of stage 2 (`docs/decisions/0034`). Each kind of
//! number is a method of [`Launcher`]; [`measure`] takes them all in the order of the trend.

use std::{fmt::Write as _, thread, time::Duration};

use crate::{
    application::{
        Application, Keystroke, Measured, OUT_OF_FOCUS, OUT_OF_SIGHT, Outcome, Running, Shown,
    },
    large_project::{FILES, QUERIES},
    memory::Memory,
    numbers::{Percentiles, Summary},
    reference::{self, FILE_OF_5K_LINES},
    source::{self, SourceFile},
};

/// Typing in a file. A scenario more is an element more at the end: the trend gets its columns at the end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TypingScenario {
    pub name: &'static str,
    pub file: SourceFile,
    /// In the reference project, once its language server answers; otherwise in the project of stage 1,
    /// where no server runs.
    pub with_server: bool,
}

pub const TYPING: [TypingScenario; 6] = [
    TypingScenario {
        name: "empty file",
        file: source::EMPTY,
        with_server: false,
    },
    TypingScenario {
        name: "5k lines",
        file: source::MEDIUM,
        with_server: false,
    },
    TypingScenario {
        name: "100k lines",
        file: source::LARGE,
        with_server: false,
    },
    TypingScenario {
        name: "empty file with the server",
        file: source::EMPTY,
        with_server: true,
    },
    TypingScenario {
        name: "5k lines with the server",
        file: source::MEDIUM,
        with_server: true,
    },
    TypingScenario {
        name: "100k lines with the server",
        file: source::LARGE,
        with_server: true,
    },
];

impl TypingScenario {
    /// What the application is asked to do.
    pub fn scenario(&self, keystrokes: usize) -> String {
        if self.with_server {
            let path = reference::path_of(self.file);
            format!("server:typing:{keystrokes}:{path}")
        } else {
            format!("typing:{keystrokes}:{}", self.file.path)
        }
    }
}

/// How many launches and how long the pauses are.
#[derive(Clone, Debug, PartialEq)]
pub struct Method {
    /// Launches that are not counted: the system checks a new binary and fills its caches.
    pub warm_ups: usize,
    pub startups: usize,
    pub memory_launches: usize,
    /// In each scenario of typing.
    pub keystrokes: usize,
    /// Launches that open the large file.
    pub opens: usize,
    /// From the project on the screen to the first look at the memory.
    pub settle: Duration,
    /// Between the looks at the memory of one launch; their median counts.
    pub memory_pause: Duration,
    /// An application that did not show the project by then does not work.
    pub limit: Duration,
    /// The same for one that measures itself. Besides that, a keystroke takes [`Self::LONG_KEYSTROKE`].
    pub measuring_limit: Duration,
    /// How long the language server may take to answer for the first time, besides that.
    pub server_limit: Duration,
    /// How many times a launch is tried when its window is hidden or not active.
    pub attempts: usize,
    /// How long the application runs after the project is shown and before it is ended, and how long it
    /// is quiet between launches.
    pub pause: Duration,
    /// Searches of Search Everywhere, each in launches of its own.
    pub queries: &'static [&'static str],
    pub search_launches: usize,
    /// Of the large project: all of them, or the first ones for a quick run.
    pub large_project_files: usize,
}

const ALL_QUERIES: [&str; 3] = [QUERIES[0].0, QUERIES[1].0, QUERIES[2].0];

impl Method {
    /// The numbers of the trend are taken in this way.
    pub const TREND: Self = Self {
        warm_ups: 3,
        startups: 20,
        memory_launches: 5,
        keystrokes: 2000,
        opens: 10,
        settle: Duration::from_secs(5),
        memory_pause: Duration::from_secs(1),
        limit: Duration::from_secs(30),
        measuring_limit: Duration::from_secs(30),
        // The application waits 90 s for it.
        server_limit: Duration::from_secs(120),
        attempts: 3,
        pause: Duration::from_millis(300),
        queries: &ALL_QUERIES,
        search_launches: 2,
        large_project_files: FILES,
    };

    /// Four times as long as the pause before a keystroke is.
    const LONG_KEYSTROKE: Duration = Duration::from_millis(200);

    /// A short run that checks that the measurement works. The first files of the large project have the
    /// file of its first query in the first package.
    pub const QUICK: Self = Self {
        warm_ups: 1,
        startups: 3,
        memory_launches: 1,
        keystrokes: 100,
        opens: 1,
        queries: &[QUERIES[0].0],
        search_launches: 1,
        large_project_files: 5_000,
        ..Self::TREND
    };
}

const LOOKS_AT_MEMORY: usize = 3;

/// What the run measures in: the project of stage 1 for the numbers of stage 1 and of the editor, so they
/// stay comparable with the rows before; the reference project and the large one for decision 2.
pub struct Places<'a> {
    /// The project of stage 1 with the files of the editor; no language server.
    pub fixture: Application<'a>,
    /// The reference project, trusted, without a language server.
    pub reference: Application<'a>,
    /// The same with the language server downloaded.
    pub with_server: Application<'a>,
    /// The project of 100 thousand files.
    pub large: Application<'a>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Numbers {
    /// The launch right after the build, if there are warm-ups. It is not a part of the trend.
    pub first: Option<Shown>,
    /// Milliseconds from the start of the process to the frame with the project.
    pub startup: Summary,
    /// Milliseconds to `main`.
    pub main: Summary,
    /// MiB.
    pub memory: Summary,
    pub without_graphics: Summary,
    pub peak: Summary,
    /// Milliseconds from the command that opens the large file to the frame with its text.
    pub open_text: Summary,
    /// The same to the frame with the colours of the syntax.
    pub open_highlighting: Summary,
    /// In the order of [`TYPING`].
    pub typing: Vec<Typing>,
    /// Size and scale of the window; more than one if they differ.
    pub window: String,
    /// Launches that were repeated because they were disturbed.
    pub repeated: usize,
    /// Milliseconds to the frame with the reference project.
    pub reference_startup: Summary,
    /// MiB with the reference project and its file of 5 thousand lines open, without a language server.
    pub project_memory: Summary,
    pub project_without_graphics: Summary,
    /// MiB with the reference project and a file of 100 thousand lines open, without a language server.
    pub large_file_memory: Summary,
    pub large_file_without_graphics: Summary,
    /// MiB of the language server with the reference project and its file of 5 thousand lines open.
    pub server_memory: Summary,
    /// Milliseconds from the frame with the text of that file to the first list of completions.
    pub server_answer: Summary,
    pub search: Searching,
}

/// Milliseconds of keystrokes.
#[derive(Clone, Debug, PartialEq)]
pub struct Typing {
    pub scenario: TypingScenario,
    /// To the frame that is ready, without the wait for the display.
    pub latency: Percentiles,
    /// To the frame on the screen.
    pub shown: Percentiles,
    pub queued: Percentiles,
    pub handled: Percentiles,
    pub drawn: Percentiles,
    /// With the server: how many keystrokes had the list of completions in their frame.
    pub with_list: Option<usize>,
    /// With the server: seconds of the processor it took while the keys were typed.
    pub server_work: Option<f64>,
}

impl Typing {
    fn of(scenario: TypingScenario, measured: &Measured) -> Option<Self> {
        let keystrokes = &measured.keystrokes;
        let of = |time: fn(&Keystroke) -> Duration| {
            Percentiles::of(keystrokes.iter().map(|keystroke| millis(time(keystroke))))
        };
        Some(Self {
            scenario,
            latency: of(Keystroke::latency)?,
            shown: of(|keystroke| keystroke.shown)?,
            queued: of(|keystroke| keystroke.queued)?,
            handled: of(|keystroke| keystroke.handled)?,
            drawn: of(|keystroke| keystroke.drawn)?,
            with_list: measured.with_list,
            server_work: measured.server_work.map(|work| work.as_secs_f64()),
        })
    }

    /// For a person: where the time goes.
    pub fn describe(&self) -> String {
        let rows = [
            ("latency", self.latency),
            ("  queued", self.queued),
            ("  handled", self.handled),
            ("  drawn", self.drawn),
            ("to the screen", self.shown),
        ];
        let mut text = format!("typing, {}, ms\n", self.scenario.name);
        for (name, Percentiles { p50, p95, p99, max }) in rows {
            let _ = writeln!(
                text,
                "  {name:<14} p50 {p50:6.2}  p95 {p95:6.2}  p99 {p99:6.2}  max {max:6.2}"
            );
        }
        if let (Some(with_list), Some(work)) = (self.with_list, self.server_work) {
            let _ = writeln!(
                text,
                "  the list of completions was in the frame of {with_list} keystrokes; the language \
                 server took {work:.1} s of the processor meanwhile"
            );
        }
        text
    }
}

/// Search Everywhere on the project of 100 thousand files (`large_project`; NAV-6).
#[derive(Clone, Debug, PartialEq)]
pub struct Searching {
    /// Milliseconds from the frame with the project to the complete list of files; no target.
    pub list: Summary,
    /// Milliseconds from the last key of the query to the first frame with its files; the target is 100.
    pub first_results: Percentiles,
}

/// Where the time to the project went.
#[derive(Clone, Debug, PartialEq)]
pub struct Startup {
    /// The first warm-up.
    pub first: Option<Shown>,
    pub content: Summary,
    pub main: Summary,
}

/// MiB, the medians of the launches.
#[derive(Clone, Debug, PartialEq)]
pub struct Memories {
    pub total: Summary,
    pub without_graphics: Summary,
    pub peak: Summary,
    /// Of the language server, when it runs.
    pub server: Option<Summary>,
    /// Milliseconds to its first answer, when it runs.
    pub server_answer: Option<Summary>,
}

/// Milliseconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Opening {
    pub text: Summary,
    pub highlighting: Summary,
}

fn millis(time: Duration) -> f64 {
    time.as_secs_f64() * 1e3
}

fn summary(numbers: Vec<f64>) -> Result<Summary, String> {
    Summary::of(numbers).ok_or_else(|| "nothing was measured".to_owned())
}

/// Runs all the launches. `say` is told what is going on; `before` is called before each kind of number
/// with its name, so the run can look at the machine.
pub fn measure(
    places: &Places,
    method: &Method,
    say: &mut dyn FnMut(&str),
    before: &mut dyn FnMut(&str),
) -> Result<Numbers, String> {
    let mut launcher = Launcher::new(method, say);

    before("the startup");
    let startup = launcher.startup(&places.fixture, "")?;
    before("the memory");
    let memory = launcher.memory(&places.fixture, None, "")?;
    before("the opening");
    let opening = launcher.opening(&places.fixture, source::LARGE.path)?;
    let mut typing = Vec::new();
    for scenario in TYPING.iter().filter(|scenario| !scenario.with_server) {
        before(&format!("typing, {}", scenario.name));
        typing.push(launcher.typing(&places.fixture, *scenario)?);
    }

    before("the startup on the reference project");
    let reference_startup = launcher.startup(&places.reference, " on the reference project")?;
    before("the memory with the reference project");
    let open = format!("open:{FILE_OF_5K_LINES}");
    let project = launcher.memory(
        &places.reference,
        Some(&open),
        " with the reference project",
    )?;
    before("the memory with a file of 100k lines");
    let open = format!("open:{}", reference::path_of(source::LARGE));
    let what = " with a file of 100k lines";
    let large_file = launcher.memory(&places.reference, Some(&open), what)?;
    before("the memory of the language server");
    let open = format!("server:open:{FILE_OF_5K_LINES}");
    let what = " with the language server";
    let with_server = launcher.memory(&places.with_server, Some(&open), what)?;
    for scenario in TYPING.iter().filter(|scenario| scenario.with_server) {
        before(&format!("typing, {}", scenario.name));
        typing.push(launcher.typing(&places.with_server, *scenario)?);
    }
    before("the search");
    let search = launcher.search(&places.large)?;

    let no_server = || "the language server was not measured".to_owned();
    Ok(Numbers {
        first: startup.first,
        startup: startup.content,
        main: startup.main,
        memory: memory.total,
        without_graphics: memory.without_graphics,
        peak: memory.peak,
        open_text: opening.text,
        open_highlighting: opening.highlighting,
        typing,
        window: launcher.windows.join(" "),
        repeated: launcher.repeated,
        reference_startup: reference_startup.content,
        project_memory: project.total,
        project_without_graphics: project.without_graphics,
        large_file_memory: large_file.total,
        large_file_without_graphics: large_file.without_graphics,
        server_memory: with_server.server.ok_or_else(no_server)?,
        server_answer: with_server.server_answer.ok_or_else(no_server)?,
        search,
    })
}

/// The memory a look found.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Looked {
    application: Memory,
    /// Bytes of the processes the application started.
    server: Option<u64>,
}

/// `None` if the window went out of sight. With `server`, a language server must run next to the
/// application, otherwise nothing may.
fn memory_of(
    running: &mut Running,
    method: &Method,
    server: bool,
) -> Result<Option<Looked>, String> {
    thread::sleep(method.settle);
    let mut looks = Vec::new();
    for look in 0..LOOKS_AT_MEMORY {
        if look > 0 {
            thread::sleep(method.memory_pause);
        }
        let memory = Memory::of(running.id());
        let children = running.children()?;
        let of_server = match (server, children.as_slice()) {
            (false, []) => None,
            (false, children) => {
                return Err(format!(
                    "the application runs a program next to it ({children:?}): its memory would be \
                     the one with a language server"
                ));
            }
            (true, []) => return Err("the application runs no language server next to it".into()),
            (true, children) => {
                let sizes = children.iter().map(|child| Memory::of(*child));
                Some(
                    sizes
                        .map(|size| size.map(|size| size.total))
                        .sum::<Result<u64, _>>()?,
                )
            }
        };
        // Looked at before the answer: a process that is gone has no memory.
        if !running.was_in_sight()? {
            return Ok(None);
        }
        looks.push(Looked {
            application: memory?,
            server: of_server,
        });
    }
    Ok(Some(middle(looks)))
}

/// The look whose total is the median, the one of the server when it runs: its other numbers were taken
/// at the same moment.
fn middle(mut looks: Vec<Looked>) -> Looked {
    looks.sort_by_key(|look| look.server.unwrap_or(look.application.total));
    looks[looks.len() / 2]
}

#[expect(clippy::cast_precision_loss, reason = "sizes are far below 2^52")]
fn mebibytes(bytes: u64) -> f64 {
    bytes as f64 / f64::from(1 << 20)
}

/// Launches the application again and again and keeps count of what was disturbed.
pub struct Launcher<'a> {
    method: &'a Method,
    say: &'a mut dyn FnMut(&str),
    pub repeated: usize,
    pub windows: Vec<String>,
}

impl<'a> Launcher<'a> {
    pub fn new(method: &'a Method, say: &'a mut dyn FnMut(&str)) -> Self {
        Self {
            method,
            say,
            repeated: 0,
            windows: Vec::new(),
        }
    }

    /// The warm-ups, then the startups. `where_` ends what is said.
    pub fn startup(&mut self, application: &Application, where_: &str) -> Result<Startup, String> {
        let method = self.method;
        (self.say)(&format!("{} warm-up launches{where_}", method.warm_ups));
        let warm_ups = self.run(application, method.warm_ups, |_, shown| Ok(Some(shown)))?;
        (self.say)(&format!(
            "{} launches for the startup{where_}",
            method.startups
        ));
        let startups = self.run(application, method.startups, |_, shown| Ok(Some(shown)))?;
        let of_startups = |time: fn(&Shown) -> Duration| {
            summary(startups.iter().map(|shown| millis(time(shown))).collect())
        };
        Ok(Startup {
            first: warm_ups.into_iter().next(),
            content: of_startups(|shown| shown.content)?,
            main: of_startups(|shown| shown.main)?,
        })
    }

    /// The memory once the project is shown, or once the application did `scenario`. With `server:` in
    /// it, the one of the language server too.
    pub fn memory(
        &mut self,
        application: &Application,
        scenario: Option<&str>,
        what: &str,
    ) -> Result<Memories, String> {
        let method = self.method;
        let launches = method.memory_launches;
        (self.say)(&format!("{launches} launches for the memory{what}"));
        let server = scenario.is_some_and(|scenario| scenario.starts_with("server:"));
        let looked = match scenario {
            None => self.run(application, launches, |running, _| {
                Ok(memory_of(running, method, false)?.map(|looked| (looked, None)))
            })?,
            Some(scenario) => {
                let limit = self.limit_of(scenario);
                self.run_scenario(
                    application,
                    launches,
                    Some(scenario),
                    OUT_OF_FOCUS,
                    |running, _| {
                        let Some(measured) = running.wait_for_findings(limit)? else {
                            return Ok(None);
                        };
                        let looked = memory_of(running, method, server)?;
                        Ok(looked.map(|looked| (looked, measured.server)))
                    },
                )?
            }
        };
        let of = |bytes: fn(&Memory) -> u64| {
            let sizes = looked
                .iter()
                .map(|(looked, _)| mebibytes(bytes(&looked.application)));
            summary(sizes.collect())
        };
        let servers: Option<Vec<f64>> = looked
            .iter()
            .map(|(looked, _)| looked.server.map(mebibytes))
            .collect();
        let answers: Option<Vec<f64>> = looked
            .iter()
            .map(|(_, answer)| answer.map(millis))
            .collect();
        Ok(Memories {
            total: of(|memory| memory.total)?,
            without_graphics: of(|memory| memory.without_graphics)?,
            peak: of(|memory| memory.peak)?,
            server: servers.filter(|_| server).map(summary).transpose()?,
            server_answer: answers.filter(|_| server).map(summary).transpose()?,
        })
    }

    /// From the command that opens `path` to its text and to its colours.
    pub fn opening(&mut self, application: &Application, path: &str) -> Result<Opening, String> {
        let method = self.method;
        (self.say)(&format!("{} launches that open a file", method.opens));
        let open = format!("open:{path}");
        let opens =
            self.measure_itself(application, method.opens, &open, method.measuring_limit)?;
        let of_opens = |time: fn(&Measured) -> Option<Duration>| {
            let times = opens.iter().map(|measured| time(measured).map(millis));
            let times = times.collect::<Option<_>>();
            summary(times.ok_or("the application did not measure how a file opens")?)
        };
        Ok(Opening {
            text: of_opens(|measured| measured.text)?,
            highlighting: of_opens(|measured| measured.highlighting)?,
        })
    }

    pub fn typing(
        &mut self,
        application: &Application,
        scenario: TypingScenario,
    ) -> Result<Typing, String> {
        let method = self.method;
        (self.say)(&format!(
            "{} keystrokes, {}",
            method.keystrokes, scenario.name
        ));
        let typed = scenario.scenario(method.keystrokes);
        let limit = self.limit_of(&typed)
            + Method::LONG_KEYSTROKE * u32::try_from(method.keystrokes).unwrap_or(u32::MAX);
        let measured = self.measure_itself(application, 1, &typed, limit)?;
        let typed = measured.first().and_then(|measured| {
            let is_whole = measured.keystrokes.len() == method.keystrokes;
            let is_whole = is_whole && (measured.server_work.is_some() == scenario.with_server);
            Typing::of(scenario, measured).filter(|_| is_whole)
        });
        let typed = typed.ok_or("the application did not measure every keystroke")?;
        (self.say)(&typed.describe());
        Ok(typed)
    }

    /// Each query in launches of their own: each launch builds the list once and searches
    /// `search::SEARCHES` times (in the application).
    pub fn search(&mut self, application: &Application) -> Result<Searching, String> {
        let method = self.method;
        // The list of a large project is built while the window opens; a cold disk takes longer.
        let limit = method.measuring_limit * 2;
        let (mut lists, mut searches) = (Vec::new(), Vec::new());
        for query in method.queries {
            let launches = method.search_launches;
            (self.say)(&format!("{launches} launches that search for `{query}`"));
            let scenario = format!("search:{query}");
            let measured = self.measure_itself(application, launches, &scenario, limit)?;
            for measured in measured {
                lists.push(
                    measured
                        .list
                        .ok_or("the application did not say when the list was built")?,
                );
                searches.extend(measured.searches);
            }
        }
        let first_results = Percentiles::of(searches.into_iter().map(millis));
        Ok(Searching {
            list: summary(lists.into_iter().map(millis).collect())?,
            first_results: first_results.ok_or("the application did not search")?,
        })
    }

    /// How long a launch that measures itself may take, besides its keystrokes.
    fn limit_of(&self, scenario: &str) -> Duration {
        let limit = self.method.measuring_limit;
        if scenario.starts_with("server:") {
            limit + self.method.server_limit
        } else {
            limit
        }
    }

    /// Launches the application `count` times. `look` is called while it shows the project; without an
    /// answer the launch is repeated.
    fn run<T>(
        &mut self,
        application: &Application,
        count: usize,
        look: impl FnMut(&mut Running, Shown) -> Result<Option<T>, String>,
    ) -> Result<Vec<T>, String> {
        self.run_scenario(application, count, None, OUT_OF_SIGHT, look)
    }

    /// The same with the application measuring itself.
    fn measure_itself(
        &mut self,
        application: &Application,
        count: usize,
        scenario: &str,
        limit: Duration,
    ) -> Result<Vec<Measured>, String> {
        self.run_scenario(
            application,
            count,
            Some(scenario),
            OUT_OF_FOCUS,
            |running, _| running.wait_for_findings(limit),
        )
    }

    /// `no_answer` is why `look` has no answer.
    fn run_scenario<T>(
        &mut self,
        application: &Application,
        count: usize,
        scenario: Option<&str>,
        no_answer: &'static str,
        mut look: impl FnMut(&mut Running, Shown) -> Result<Option<T>, String>,
    ) -> Result<Vec<T>, String> {
        let mut answers = Vec::new();
        let mut attempt = 1;
        while answers.len() < count {
            let mut running = application.start(scenario)?;
            let outcome = running.wait_for_content(self.method.limit)?;
            let disturbed = match outcome {
                Outcome::Disturbed(why) => why,
                Outcome::Shown(shown) => {
                    let window = shown.window.clone();
                    match look(&mut running, shown)? {
                        None => no_answer,
                        Some(answer) => {
                            if !self.windows.contains(&window) {
                                self.windows.push(window);
                            }
                            answers.push(answer);
                            attempt = 1;
                            self.end(running);
                            continue;
                        }
                    }
                }
            };
            self.end(running);
            let disturbed = format!("{disturbed}{}", in_front());
            if attempt == self.method.attempts {
                return Err(format!(
                    "{attempt} launches one after another were disturbed: {disturbed}. Leave the screen \
                     and the keyboard alone while the benchmark runs"
                ));
            }
            (self.say)(&format!("the launch is repeated: {disturbed}"));
            attempt += 1;
            self.repeated += 1;
        }
        Ok(answers)
    }

    fn end(&self, running: Running) {
        thread::sleep(self.method.pause);
        drop(running);
        thread::sleep(self.method.pause);
    }
}

/// ` (in front: Slack)`: who took the screen, for the person who reads why a launch was repeated. Empty
/// when the system does not say.
fn in_front() -> String {
    let script = "ObjC.import('AppKit'); $.NSWorkspace.sharedWorkspace.frontmostApplication.localizedName.js";
    let output = std::process::Command::new("/usr/bin/osascript")
        .args(["-l", "JavaScript", "-e", script])
        .output();
    let name = output.map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned());
    match name {
        Ok(name) if !name.is_empty() => format!(" (in front: {name})"),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(total: u64, server: Option<u64>) -> Looked {
        Looked {
            application: Memory {
                total,
                without_graphics: total - 1,
                peak: total + 1,
            },
            server,
        }
    }

    #[test]
    fn qa1_the_look_in_the_middle_is_taken_as_a_whole() {
        assert_eq!(
            middle(vec![look(30, None), look(10, None), look(20, None)]),
            look(20, None)
        );
        // With a server, by its memory: that is the number of the look.
        let looks = vec![look(30, Some(5)), look(10, Some(9)), look(20, Some(1))];
        assert_eq!(middle(looks), look(30, Some(5)));
    }

    /// As on stage 0: the numbers are compared with the ones of docs/decisions/0003.
    #[test]
    fn qa1_sizes_are_in_mebibytes() {
        assert!((mebibytes(3 << 19) - 1.5).abs() < 1e-9);
    }

    /// The scenarios with the server type in the reference project, the others in the one of stage 1.
    #[test]
    fn qa1_every_file_is_typed_in_with_the_server_and_without_it() {
        for file in source::FILES {
            let with: Vec<_> = TYPING.iter().filter(|it| it.file == file).collect();
            assert_eq!(with.len(), 2, "{}", file.path);
            assert_ne!(with[0].with_server, with[1].with_server);
        }
        assert_eq!(TYPING[1].scenario(5), "typing:5:package-00/medium.ts");
        assert_eq!(
            TYPING[4].scenario(5),
            "server:typing:5:webcyclone-benchmark/medium.ts"
        );
        let names: std::collections::BTreeSet<_> = TYPING.iter().map(|it| it.name).collect();
        assert_eq!(names.len(), TYPING.len());
    }
}

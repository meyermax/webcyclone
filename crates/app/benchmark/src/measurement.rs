//! The launches of one run.

use std::{fmt::Write as _, thread, time::Duration};

use crate::{
    application::{
        Application, Keystroke, Measured, OUT_OF_FOCUS, OUT_OF_SIGHT, Outcome, Running, Shown,
    },
    memory::Memory,
    numbers::{Percentiles, Summary},
    source::{self, SourceFile},
};

/// Typing in a file. A scenario more, such as the one with a language server of step 12 of stage 2, is an
/// element more at the end: the trend gets its columns at the end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TypingScenario {
    pub name: &'static str,
    pub file: SourceFile,
}

pub const TYPING: [TypingScenario; 3] = [
    TypingScenario {
        name: "empty file",
        file: source::EMPTY,
    },
    TypingScenario {
        name: "5k lines",
        file: source::MEDIUM,
    },
    TypingScenario {
        name: "100k lines",
        file: source::LARGE,
    },
];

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
    /// How many times a launch is tried when its window is hidden or not active.
    pub attempts: usize,
    /// How long the application runs after the project is shown and before it is ended, and how long it
    /// is quiet between launches.
    pub pause: Duration,
}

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
        attempts: 3,
        pause: Duration::from_millis(300),
    };

    /// Four times as long as the pause before a keystroke is.
    const LONG_KEYSTROKE: Duration = Duration::from_millis(200);

    /// A short run that checks that the measurement works.
    pub const QUICK: Self = Self {
        warm_ups: 1,
        startups: 3,
        memory_launches: 1,
        keystrokes: 100,
        opens: 1,
        ..Self::TREND
    };
}

const LOOKS_AT_MEMORY: usize = 3;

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
}

impl Typing {
    fn of(scenario: TypingScenario, keystrokes: &[Keystroke]) -> Option<Self> {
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
        text
    }
}

fn millis(time: Duration) -> f64 {
    time.as_secs_f64() * 1e3
}

/// Runs all the launches. `say` is told what is going on.
pub fn measure(
    application: &Application,
    method: &Method,
    say: impl FnMut(&str),
) -> Result<Numbers, String> {
    let mut launches = Launches {
        application,
        method,
        say,
        repeated: 0,
        windows: Vec::new(),
    };

    (launches.say)(&format!("{} warm-up launches", method.warm_ups));
    let warm_ups = launches.run(method.warm_ups, |_, shown| Ok(Some(shown)))?;

    (launches.say)(&format!("{} launches for the startup", method.startups));
    let startups = launches.run(method.startups, |_, shown| Ok(Some(shown)))?;

    (launches.say)(&format!(
        "{} launches for the memory",
        method.memory_launches
    ));
    let memory = launches.run(method.memory_launches, |running, _| {
        memory_of(running, method)
    })?;

    (launches.say)(&format!("{} launches that open a file", method.opens));
    let open = format!("open:{}", source::LARGE.path);
    let opens = launches.measure_itself(method.opens, &open, method.measuring_limit)?;

    let mut typing = Vec::new();
    for scenario in TYPING {
        let TypingScenario { name, file } = scenario;
        (launches.say)(&format!("{} keystrokes, {name}", method.keystrokes));
        let typed = format!("typing:{}:{}", method.keystrokes, file.path);
        let limit = method.measuring_limit
            + Method::LONG_KEYSTROKE * u32::try_from(method.keystrokes).unwrap_or(u32::MAX);
        let measured = launches.measure_itself(1, &typed, limit)?;
        let typed = measured.first().and_then(|measured| {
            let keystrokes = &measured.keystrokes;
            Typing::of(scenario, keystrokes).filter(|_| keystrokes.len() == method.keystrokes)
        });
        let typed = typed.ok_or("the application did not measure every keystroke")?;
        (launches.say)(&typed.describe());
        typing.push(typed);
    }

    let summary = |numbers: Vec<f64>| Summary::of(numbers).ok_or("nothing was measured");
    let of_startups = |time: fn(&Shown) -> Duration| {
        let times = startups.iter().map(|shown| millis(time(shown)));
        summary(times.collect())
    };
    let of_opens = |time: fn(&Measured) -> Option<Duration>| {
        let times = opens.iter().map(|measured| time(measured).map(millis));
        let times = times.collect::<Option<_>>();
        summary(times.ok_or("the application did not measure how a file opens")?)
    };
    let of_memory = |bytes: fn(&Memory) -> u64| {
        let sizes = memory.iter().map(|memory| mebibytes(bytes(memory)));
        summary(sizes.collect())
    };
    Ok(Numbers {
        first: warm_ups.into_iter().next(),
        startup: of_startups(|shown| shown.content)?,
        main: of_startups(|shown| shown.main)?,
        memory: of_memory(|memory| memory.total)?,
        without_graphics: of_memory(|memory| memory.without_graphics)?,
        peak: of_memory(|memory| memory.peak)?,
        open_text: of_opens(|measured| measured.text)?,
        open_highlighting: of_opens(|measured| measured.highlighting)?,
        typing,
        window: launches.windows.join(" "),
        repeated: launches.repeated,
    })
}

/// Search Everywhere on the project of 100 thousand files (`large_project`; NAV-6, decision 2 of the plan of
/// stage 2). Step 12 puts it into the trend: `application.project` is a project that
/// `large_project::write` made, `query` one of `large_project::QUERIES`.
#[derive(Clone, Debug, PartialEq)]
pub struct Searching {
    /// Milliseconds from the frame with the project to the complete list of files; no target.
    pub list: Summary,
    /// Milliseconds from the last key of the query to the first frame with its files; the target is 100.
    pub first_results: Percentiles,
}

/// Each launch builds the list once and searches `search::SEARCHES` times (in the application).
pub fn measure_search(
    application: &Application,
    method: &Method,
    query: &str,
    launches: usize,
    say: impl FnMut(&str),
) -> Result<Searching, String> {
    let mut launches_of = Launches {
        application,
        method,
        say,
        repeated: 0,
        windows: Vec::new(),
    };
    (launches_of.say)(&format!("{launches} launches that search for `{query}`"));
    let scenario = format!("search:{query}");
    // The list of a large project is built while the window opens; a cold disk takes longer.
    let limit = method.measuring_limit * 2;
    let measured = launches_of.measure_itself(launches, &scenario, limit)?;
    let lists = measured.iter().map(|measured| measured.list.map(millis));
    let lists: Option<Vec<f64>> = lists.collect();
    let list = Summary::of(lists.ok_or("the application did not say when the list was built")?);
    let searches = measured.iter().flat_map(|measured| &measured.searches);
    let first_results = Percentiles::of(searches.map(|time| millis(*time)));
    Ok(Searching {
        list: list.ok_or("nothing was measured")?,
        first_results: first_results.ok_or("the application did not search")?,
    })
}

/// `None` if the window went out of sight.
fn memory_of(running: &mut Running, method: &Method) -> Result<Option<Memory>, String> {
    thread::sleep(method.settle);
    let mut looks = Vec::new();
    for look in 0..LOOKS_AT_MEMORY {
        if look > 0 {
            thread::sleep(method.memory_pause);
        }
        let memory = Memory::of(running.id());
        // Looked at before the answer: a process that is gone has no memory.
        if !running.was_in_sight()? {
            return Ok(None);
        }
        looks.push(memory?);
    }
    Ok(Some(middle(looks)))
}

/// The look whose total is the median: its other numbers were taken at the same moment.
fn middle(mut looks: Vec<Memory>) -> Memory {
    looks.sort_by_key(|look| look.total);
    looks[looks.len() / 2]
}

#[expect(clippy::cast_precision_loss, reason = "sizes are far below 2^52")]
fn mebibytes(bytes: u64) -> f64 {
    bytes as f64 / f64::from(1 << 20)
}

struct Launches<'a, S> {
    application: &'a Application<'a>,
    method: &'a Method,
    say: S,
    repeated: usize,
    windows: Vec<String>,
}

impl<S: FnMut(&str)> Launches<'_, S> {
    /// Launches the application `count` times. `look` is called while it shows the project; without an
    /// answer the launch is repeated.
    fn run<T>(
        &mut self,
        count: usize,
        look: impl FnMut(&mut Running, Shown) -> Result<Option<T>, String>,
    ) -> Result<Vec<T>, String> {
        self.run_scenario(count, None, OUT_OF_SIGHT, look)
    }

    /// The same with the application measuring itself.
    fn measure_itself(
        &mut self,
        count: usize,
        scenario: &str,
        limit: Duration,
    ) -> Result<Vec<Measured>, String> {
        self.run_scenario(count, Some(scenario), OUT_OF_FOCUS, |running, _| {
            running.wait_for_findings(limit)
        })
    }

    /// `no_answer` is why `look` has no answer.
    fn run_scenario<T>(
        &mut self,
        count: usize,
        scenario: Option<&str>,
        no_answer: &'static str,
        mut look: impl FnMut(&mut Running, Shown) -> Result<Option<T>, String>,
    ) -> Result<Vec<T>, String> {
        let mut answers = Vec::new();
        let mut attempt = 1;
        while answers.len() < count {
            let mut running = self.application.start(scenario)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qa1_the_look_in_the_middle_is_taken_as_a_whole() {
        let look = |total| Memory {
            total,
            without_graphics: total - 1,
            peak: total + 1,
        };
        assert_eq!(middle(vec![look(30), look(10), look(20)]), look(20));
    }

    /// As on stage 0: the numbers are compared with the ones of docs/decisions/0003.
    #[test]
    fn qa1_sizes_are_in_mebibytes() {
        assert!((mebibytes(3 << 19) - 1.5).abs() < 1e-9);
    }
}

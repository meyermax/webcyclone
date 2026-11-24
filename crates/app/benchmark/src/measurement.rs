//! The launches of one run.

use std::{thread, time::Duration};

use crate::{
    application::{Application, OUT_OF_SIGHT, Outcome, Running, Shown},
    memory::Memory,
    numbers::Summary,
};

/// How many launches and how long the pauses are.
#[derive(Clone, Debug, PartialEq)]
pub struct Method {
    /// Launches that are not counted: the system checks a new binary and fills its caches.
    pub warm_ups: usize,
    pub startups: usize,
    pub memory_launches: usize,
    /// From the project on the screen to the first look at the memory.
    pub settle: Duration,
    /// Between the looks at the memory of one launch; their median counts.
    pub memory_pause: Duration,
    /// An application that did not show the project by then does not work.
    pub limit: Duration,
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
        settle: Duration::from_secs(5),
        memory_pause: Duration::from_secs(1),
        limit: Duration::from_secs(30),
        attempts: 3,
        pause: Duration::from_millis(300),
    };

    /// A short run that checks that the measurement works.
    pub const QUICK: Self = Self {
        warm_ups: 1,
        startups: 3,
        memory_launches: 1,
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
    /// Size and scale of the window; more than one if they differ.
    pub window: String,
    /// Launches that were repeated because they were disturbed.
    pub repeated: usize,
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

    let summary = |numbers: Vec<f64>| Summary::of(numbers).ok_or("nothing was measured");
    let of_startups = |time: fn(&Shown) -> Duration| {
        let times = startups.iter().map(|shown| time(shown).as_secs_f64() * 1e3);
        summary(times.collect())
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
        window: launches.windows.join(" "),
        repeated: launches.repeated,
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
        mut look: impl FnMut(&mut Running, Shown) -> Result<Option<T>, String>,
    ) -> Result<Vec<T>, String> {
        let mut answers = Vec::new();
        let mut attempt = 1;
        while answers.len() < count {
            let mut running = self.application.start()?;
            let outcome = running.wait_for_content(self.method.limit)?;
            let disturbed = match outcome {
                Outcome::Disturbed(why) => why,
                Outcome::Shown(shown) => {
                    let window = shown.window.clone();
                    match look(&mut running, shown)? {
                        None => OUT_OF_SIGHT,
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

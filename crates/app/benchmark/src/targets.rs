//! The targets of decision 2 of the plan of stage 2 (`docs/decisions/0034`), of stage 3 (`docs/decisions/0061`) and of
//! stage 4 (`docs/decisions/0083`), the one place they are written in. A run that measured everything fails when a
//! number is beyond its target; a quick run is not judged. What a number means is the definition of its decision,
//! not something to fit.

use std::fmt;

use crate::measurement::{Numbers, STAGE_3_TYPING, STAGE_4_TYPING, TYPING};

/// A number of the run and its limit: the number must not be above it.
#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub what: &'static str,
    pub limit: f64,
    pub unit: &'static str,
    value: fn(&Numbers) -> Option<f64>,
}

/// The p99 of the latency without the wait for the display, by the index of the scenario in [`TYPING`].
fn typing<const SCENARIO: usize>(numbers: &Numbers) -> Option<f64> {
    let typing = numbers.typing.get(SCENARIO)?;
    (typing.scenario == TYPING[SCENARIO]).then_some(typing.latency.p99)
}

/// The same for a scenario of stage 3, by its index in [`STAGE_3_TYPING`].
fn stage_3_typing<const SCENARIO: usize>(numbers: &Numbers) -> Option<f64> {
    let typing = numbers.stage_3.typing.get(SCENARIO)?;
    (typing.scenario == STAGE_3_TYPING[SCENARIO]).then_some(typing.latency.p99)
}

/// The same for a scenario of stage 4, by its index in [`STAGE_4_TYPING`].
fn stage_4_typing<const SCENARIO: usize>(numbers: &Numbers) -> Option<f64> {
    let typing = numbers.stage_4.typing.get(SCENARIO)?;
    (typing.scenario == STAGE_4_TYPING[SCENARIO]).then_some(typing.latency.p99)
}

/// Memory in MiB: the unit of the trend and of Activity Monitor, and the one the targets of stage 0 were
/// compared in (docs/decisions/0003). The targets of stage 3 (docs/decisions/0061) are the ones of decision 2 for
/// the same kind of number: the startup on a project, the memory with a file of 5 thousand lines, typing. Stage 4
/// (docs/decisions/0083): the same for the startup, the memory and typing with third-party plugins; the activation of
/// a plugin of TypeScript is the 50 ms of the ТЗ, a new version of a draft is seen in less than a second (the
/// acceptance of the stage).
pub const TARGETS: [Target; 23] = [
    Target {
        what: "startup on the reference project, median of 20",
        limit: 500.,
        unit: "ms",
        value: |numbers| Some(numbers.reference_startup.median),
    },
    Target {
        what: "memory with the reference project and a file of 5k lines, with graphics, median",
        limit: 300.,
        unit: "MiB",
        value: |numbers| Some(numbers.project_memory.median),
    },
    Target {
        what: "memory with a file of 100k lines, with graphics, median",
        limit: 500.,
        unit: "MiB",
        value: |numbers| Some(numbers.large_file_memory.median),
    },
    Target {
        what: "typing, empty file, p99",
        limit: 8.,
        unit: "ms",
        value: typing::<0>,
    },
    Target {
        what: "typing, 5k lines, p99",
        limit: 8.,
        unit: "ms",
        value: typing::<1>,
    },
    Target {
        what: "typing, 100k lines, p99",
        limit: 8.,
        unit: "ms",
        value: typing::<2>,
    },
    Target {
        what: "typing, empty file with the server, p99",
        limit: 8.,
        unit: "ms",
        value: typing::<3>,
    },
    Target {
        what: "typing, 5k lines with the server, p99",
        limit: 8.,
        unit: "ms",
        value: typing::<4>,
    },
    Target {
        what: "typing, 100k lines with the server, p99",
        limit: 8.,
        unit: "ms",
        value: typing::<5>,
    },
    Target {
        what: "opening a file of 100k lines to the frame with its text, median",
        limit: 300.,
        unit: "ms",
        value: |numbers| Some(numbers.open_text.median),
    },
    Target {
        what: "Search Everywhere in 100k files to the first results, p99",
        limit: 100.,
        unit: "ms",
        value: |numbers| Some(numbers.search.first_results.p99),
    },
    Target {
        what: "typing, 5k lines in a repository of 50k commits, p99",
        limit: 8.,
        unit: "ms",
        value: stage_3_typing::<0>,
    },
    Target {
        what: "typing, 5k lines with yes in the terminal, p99",
        limit: 8.,
        unit: "ms",
        value: stage_3_typing::<1>,
    },
    Target {
        what: "typing, 5k lines with cat in the terminal, p99",
        limit: 8.,
        unit: "ms",
        value: stage_3_typing::<2>,
    },
    Target {
        what: "startup in a repository of 50k commits, median of 20",
        limit: 500.,
        unit: "ms",
        value: |numbers| Some(numbers.stage_3.startup.median),
    },
    Target {
        what: "memory with the log of the repository and a terminal, with graphics, median",
        limit: 300.,
        unit: "MiB",
        value: |numbers| Some(numbers.stage_3.memory.median),
    },
    Target {
        what: "startup with the three examples in the folder of plugins, median of 20",
        limit: 500.,
        unit: "ms",
        value: |numbers| Some(numbers.stage_4.startup.median),
    },
    Target {
        what: "memory with the three examples in the folder of plugins, with graphics, median",
        limit: 300.,
        unit: "MiB",
        value: |numbers| Some(numbers.stage_4.memory.median),
    },
    Target {
        what: "activation of a plugin once the engine is made, the longest",
        limit: 50.,
        unit: "ms",
        value: |numbers| Some(numbers.stage_4.activation.max),
    },
    Target {
        what: "from the edit of the source of a draft to its new behaviour, the longest",
        limit: 1000.,
        unit: "ms",
        value: |numbers| Some(numbers.stage_4.reload.max),
    },
    Target {
        what: "typing, 5k lines with a plugin that loops at each edit, p99",
        limit: 8.,
        unit: "ms",
        value: stage_4_typing::<0>,
    },
    Target {
        what: "typing, 5k lines next to it, without the plugin, p99",
        limit: 8.,
        unit: "ms",
        value: stage_4_typing::<1>,
    },
    Target {
        what: "typing, 10k lines of a language of a plugin with a grammar, p99",
        limit: 8.,
        unit: "ms",
        value: stage_4_typing::<2>,
    },
];

/// A target and what the run got.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Judged {
    pub what: &'static str,
    /// `None`: the run has no such number, which is beyond every target.
    pub got: Option<f64>,
    pub limit: f64,
    pub unit: &'static str,
}

impl Judged {
    pub fn is_met(&self) -> bool {
        self.got.is_some_and(|got| got <= self.limit)
    }
}

/// `typing, 5k lines, p99: got 9.31 ms, the target is 8 ms`.
impl fmt::Display for Judged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            what, limit, unit, ..
        } = self;
        match self.got {
            Some(got) => write!(
                f,
                "{what}: got {got:.2} {unit}, the target is {limit} {unit}"
            ),
            None => write!(f, "{what}: not measured, the target is {limit} {unit}"),
        }
    }
}

pub fn judge(numbers: &Numbers) -> Vec<Judged> {
    let judged = TARGETS.iter().map(|target| Judged {
        what: target.what,
        got: (target.value)(numbers),
        limit: target.limit,
        unit: target.unit,
    });
    judged.collect()
}

/// For a person: every target, met or not.
pub fn describe(judged: &[Judged]) -> String {
    let lines = judged.iter().map(|judged| {
        let verdict = if judged.is_met() { "met" } else { "OVER" };
        format!("  {verdict:<5} {judged}\n")
    });
    lines.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        measurement::{Searching, Stage4, Typing, Woken},
        numbers::{Percentiles, Summary},
    };

    fn summary(median: f64) -> Summary {
        Summary {
            median,
            min: median,
            max: median,
        }
    }

    fn percentiles(p99: f64) -> Percentiles {
        Percentiles {
            p50: p99 / 2.,
            p95: p99,
            p99,
            max: p99 * 2.,
        }
    }

    /// Every number just at its target.
    fn at_the_targets() -> Numbers {
        let typing_of = |scenario: &crate::TypingScenario| Typing {
            scenario: *scenario,
            latency: percentiles(8.),
            shown: percentiles(20.),
            queued: percentiles(0.),
            handled: percentiles(0.),
            drawn: percentiles(0.),
            with_list: None,
            server_work: None,
            plugins: Vec::new(),
        };
        let typing = TYPING.iter().map(typing_of);
        Numbers {
            first: None,
            startup: summary(1000.),
            main: summary(10.),
            memory: summary(1000.),
            without_graphics: summary(1000.),
            peak: summary(1000.),
            open_text: summary(300.),
            open_highlighting: summary(1000.),
            typing: typing.collect(),
            window: String::new(),
            repeated: 0,
            reference_startup: summary(500.),
            project_memory: summary(300.),
            project_without_graphics: summary(1000.),
            large_file_memory: summary(500.),
            large_file_without_graphics: summary(1000.),
            server_memory: summary(1000.),
            server_answer: summary(10_000.),
            search: Searching {
                list: summary(10_000.),
                first_results: percentiles(100.),
            },
            stage_3: crate::Stage3 {
                typing: STAGE_3_TYPING.iter().map(typing_of).collect(),
                startup: summary(500.),
                memory: summary(300.),
                without_graphics: summary(1000.),
            },
            stage_4: Stage4 {
                typing: STAGE_4_TYPING.iter().map(typing_of).collect(),
                startup: summary(500.),
                memory: summary(300.),
                without_graphics: summary(1000.),
                wasm: Vec::new(),
                first_activation_without_cache: summary(10_000.),
                first_activation: summary(10_000.),
                activation: Percentiles {
                    p50: 50.,
                    p95: 50.,
                    p99: 50.,
                    max: 50.,
                },
                reload: Percentiles {
                    p50: 1000.,
                    p95: 1000.,
                    p99: 1000.,
                    max: 1000.,
                },
                woken: vec![Woken {
                    count: 0,
                    memory: summary(1000.),
                    without_graphics: summary(1000.),
                }],
                looping_calls: 0,
                looping_stopped: 0,
            },
        }
    }

    #[test]
    fn qa1_numbers_at_their_targets_meet_them() {
        let judged = judge(&at_the_targets());
        assert_eq!(judged.len(), TARGETS.len());
        assert!(judged.iter().all(Judged::is_met), "{judged:?}");
        assert!(!describe(&judged).contains("OVER"));
    }

    /// Each target by itself: a number a little over it fails it, and only it.
    #[test]
    fn qa1_a_number_over_its_target_fails_it_and_says_so() {
        let mut overs: Vec<fn(&mut Numbers)> = vec![
            |numbers| numbers.reference_startup.median = 500.1,
            |numbers| numbers.project_memory.median = 300.1,
            |numbers| numbers.large_file_memory.median = 500.1,
        ];
        overs.extend([
            (|numbers: &mut Numbers| numbers.typing[0].latency.p99 = 8.01) as fn(&mut Numbers),
            |numbers| numbers.typing[1].latency.p99 = 8.01,
            |numbers| numbers.typing[2].latency.p99 = 8.01,
            |numbers| numbers.typing[3].latency.p99 = 8.01,
            |numbers| numbers.typing[4].latency.p99 = 8.01,
            |numbers| numbers.typing[5].latency.p99 = 8.01,
            |numbers| numbers.open_text.median = 300.1,
            |numbers| numbers.search.first_results.p99 = 100.1,
            |numbers| numbers.stage_3.typing[0].latency.p99 = 8.01,
            |numbers| numbers.stage_3.typing[1].latency.p99 = 8.01,
            |numbers| numbers.stage_3.typing[2].latency.p99 = 8.01,
            |numbers| numbers.stage_3.startup.median = 500.1,
            |numbers| numbers.stage_3.memory.median = 300.1,
            |numbers| numbers.stage_4.startup.median = 500.1,
            |numbers| numbers.stage_4.memory.median = 300.1,
            |numbers| numbers.stage_4.activation.max = 50.1,
            |numbers| numbers.stage_4.reload.max = 1000.1,
            |numbers| numbers.stage_4.typing[0].latency.p99 = 8.01,
            |numbers| numbers.stage_4.typing[1].latency.p99 = 8.01,
            |numbers| numbers.stage_4.typing[2].latency.p99 = 8.01,
        ]);
        assert_eq!(overs.len(), TARGETS.len());
        for (index, over) in overs.into_iter().enumerate() {
            let mut numbers = at_the_targets();
            over(&mut numbers);
            let judged = judge(&numbers);
            let failed: Vec<&Judged> = judged.iter().filter(|it| !it.is_met()).collect();
            assert_eq!(failed.len(), 1, "{index}: {failed:?}");
            assert_eq!(failed[0].what, TARGETS[index].what);
            assert!(describe(&judged).contains(&format!("OVER  {}", failed[0])));
        }
        let mut numbers = at_the_targets();
        numbers.typing[4].latency.p99 = 9.314;
        let judged = judge(&numbers);
        let failed = judged.iter().find(|it| !it.is_met()).unwrap();
        assert_eq!(
            failed.to_string(),
            "typing, 5k lines with the server, p99: got 9.31 ms, the target is 8 ms"
        );
    }

    /// The numbers a person would not look at are not judged: they have no target.
    #[test]
    fn qa1_numbers_without_a_target_fail_nothing() {
        let mut numbers = at_the_targets();
        numbers.startup.median = 10_000.;
        numbers.server_memory.median = 10_000.;
        numbers.open_highlighting.median = 10_000.;
        numbers.search.list.median = 1e6;
        numbers.project_without_graphics.median = 1e6;
        // Stage 4: the first activation waits for the engine made in the background; the memory a plugin costs.
        numbers.stage_4.first_activation.median = 1e6;
        numbers.stage_4.first_activation_without_cache.max = 1e6;
        numbers.stage_4.activation.p99 = 1e6;
        numbers.stage_4.woken[0].memory.median = 1e6;
        assert!(judge(&numbers).iter().all(Judged::is_met));
    }

    /// A scenario that is not where the target looks for it is not measured, not met.
    #[test]
    fn qa1_a_missing_number_is_beyond_its_target() {
        let mut numbers = at_the_targets();
        numbers.typing.truncate(2);
        let judged = judge(&numbers);
        let failed: Vec<String> = judged
            .iter()
            .filter(|it| !it.is_met())
            .map(ToString::to_string)
            .collect();
        assert_eq!(failed.len(), 4, "{failed:?}");
        assert_eq!(
            failed[0],
            "typing, 100k lines, p99: not measured, the target is 8 ms"
        );
        // A scenario in the place of another one is not its number.
        let mut numbers = at_the_targets();
        numbers.typing.swap(1, 4);
        let failed = judge(&numbers)
            .into_iter()
            .filter(|it| !it.is_met())
            .count();
        assert_eq!(failed, 2);
        // The names of the targets of typing are the names of the scenarios.
        for (target, scenario) in TARGETS[3..9].iter().zip(TYPING) {
            assert_eq!(target.what, format!("typing, {}, p99", scenario.name));
        }
        for (target, scenario) in TARGETS[11..14].iter().zip(STAGE_3_TYPING) {
            assert_eq!(target.what, format!("typing, {}, p99", scenario.name));
        }
        for (target, scenario) in TARGETS[20..23].iter().zip(STAGE_4_TYPING) {
            assert_eq!(target.what, format!("typing, {}, p99", scenario.name));
        }
    }
}

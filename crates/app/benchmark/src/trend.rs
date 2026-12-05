//! The file of the trend: a table with a row for every run, fields are separated by tabs.
//!
//! Columns are only added at the end, so a row of an older tool is a shorter one and stays as it is. The
//! lengths such rows have are [`GENERATIONS`].

use std::{fs, io::Write as _, path::Path};

use crate::{
    conditions::Conditions,
    measurement::{
        Numbers, STAGE_3_TYPING, STAGE_4_TYPING, Searching, Stage3, Stage4, TYPING, Typing,
    },
    numbers::{Percentiles, Summary},
    plugins,
};

/// The trend of a repository.
pub const FILE: &str = "docs/benchmarks/trend.tsv";

/// The columns of stage 1: every row has them.
const FIRST_COLUMNS: [&str; 22] = [
    "date",
    "commit",
    "machine",
    "system",
    "power",
    "load average",
    "idle, %",
    "window",
    "repeated launches",
    "startup, ms",
    "startup min",
    "startup max",
    "before main, ms",
    "memory, MiB",
    "memory min",
    "memory max",
    "without graphics, MiB",
    "without graphics min",
    "without graphics max",
    "peak, MiB",
    "peak min",
    "peak max",
];

const OPEN_COLUMNS: [&str; 6] = [
    "open 100k lines: text, ms",
    "open text min",
    "open text max",
    "open 100k lines: highlighting, ms",
    "open highlighting min",
    "open highlighting max",
];

/// Of every scenario of typing. Without the wait for the display, except in the last two.
const TYPING_COLUMNS: [&str; 6] = [
    "p50, ms",
    "p95",
    "p99",
    "max",
    "to the screen p50",
    "to the screen p99",
];

/// Of every scenario of typing with the language server, after the groups of [`TYPING_COLUMNS`].
const SERVER_TYPING_COLUMNS: [&str; 2] = ["keystrokes with the list", "server CPU, s"];

/// Decision 2 of the plan of stage 2 (docs/decisions/0034), after the scenarios of typing.
const DECISION_2_COLUMNS: [&str; 28] = [
    "reference project: startup, ms",
    "reference project: startup min",
    "reference project: startup max",
    "first launch, ms",
    "reference project, 5k lines: memory, MiB",
    "reference project, 5k lines: memory min",
    "reference project, 5k lines: memory max",
    "reference project, 5k lines: without graphics, MiB",
    "reference project, 5k lines: without graphics min",
    "reference project, 5k lines: without graphics max",
    "100k lines: memory, MiB",
    "100k lines: memory min",
    "100k lines: memory max",
    "100k lines: without graphics, MiB",
    "100k lines: without graphics min",
    "100k lines: without graphics max",
    "language server: memory, MiB",
    "language server: memory min",
    "language server: memory max",
    "language server: first answer, ms",
    "search 100k files: first results p50, ms",
    "search 100k files: first results p95",
    "search 100k files: first results p99",
    "search 100k files: first results max",
    "search 100k files: list, ms",
    "search 100k files: list min",
    "search 100k files: list max",
    "busy machine",
];

/// Stage 3 (docs/decisions/0061), after the groups of [`TYPING_COLUMNS`] of [`STAGE_3_TYPING`].
const STAGE_3_COLUMNS: [&str; 9] = [
    "repository of 50k commits: startup, ms",
    "repository of 50k commits: startup min",
    "repository of 50k commits: startup max",
    "with the log and a terminal: memory, MiB",
    "with the log and a terminal: memory min",
    "with the log and a terminal: memory max",
    "with the log and a terminal: without graphics, MiB",
    "with the log and a terminal: without graphics min",
    "with the log and a terminal: without graphics max",
];

/// Stage 4 (docs/decisions/0083), before the columns of the memory with small plugins woken.
const STAGE_4_COLUMNS: [&str; 23] = [
    "examples of plugins: startup, ms",
    "examples of plugins: startup min",
    "examples of plugins: startup max",
    "examples of plugins: memory, MiB",
    "examples of plugins: memory min",
    "examples of plugins: memory max",
    "examples of plugins: without graphics, MiB",
    "examples of plugins: without graphics min",
    "examples of plugins: without graphics max",
    "examples of plugins: WASM made",
    "first activation, compiled again: ms",
    "first activation, compiled again: min",
    "first activation, compiled again: max",
    "first activation, from the cache: ms",
    "first activation, from the cache: min",
    "first activation, from the cache: max",
    "activation, the engine made: p50, ms",
    "activation, the engine made: p95",
    "activation, the engine made: p99",
    "activation, the engine made: max",
    "reload of a draft: p50, ms",
    "reload of a draft: p95",
    "reload of a draft: max",
];

/// Of each count of woken plugins, none first, after [`STAGE_4_COLUMNS`].
const WOKEN_COLUMNS: [&str; 2] = ["memory, MiB", "without graphics, MiB"];

/// After the memory with small plugins woken: what one adds.
const PER_PLUGIN_COLUMN: &str = "a woken plugin: without graphics, MiB";

/// At the end, after the groups of [`TYPING_COLUMNS`] of [`STAGE_4_TYPING`].
const LOOPING_COLUMNS: [&str; 2] = [
    "the plugin that loops: calls",
    "the plugin that loops: stopped by its limit",
];

/// The fields of the tool of step 12 of stage 2.
const STAGE_2_FIELDS: usize = FIRST_COLUMNS.len()
    + OPEN_COLUMNS.len()
    + TYPING.len() * TYPING_COLUMNS.len()
    + 3 * SERVER_TYPING_COLUMNS.len()
    + DECISION_2_COLUMNS.len();

/// The fields of the tool of step 11 of stage 3.
const STAGE_3_FIELDS: usize =
    STAGE_2_FIELDS + STAGE_3_TYPING.len() * TYPING_COLUMNS.len() + STAGE_3_COLUMNS.len();

/// How many fields the rows of each tool so far have: stage 1, step 5 of stage 2 (with three scenarios of
/// typing), step 12 of stage 2, step 11 of stage 3, step 13 of stage 4 (all the columns). A row of another length
/// is not of this trend.
pub const GENERATIONS: [usize; 5] = [
    FIRST_COLUMNS.len(),
    FIRST_COLUMNS.len() + OPEN_COLUMNS.len() + 3 * TYPING_COLUMNS.len(),
    STAGE_2_FIELDS,
    STAGE_3_FIELDS,
    STAGE_3_FIELDS
        + STAGE_4_COLUMNS.len()
        + (1 + plugins::WOKEN.len()) * WOKEN_COLUMNS.len()
        + 1
        + STAGE_4_TYPING.len() * TYPING_COLUMNS.len()
        + LOOPING_COLUMNS.len(),
];

/// The rows written before stage 4 brought wasmtime into the binary are shorter than this.
const STAGE_4_FIELDS: usize = GENERATIONS[4];

/// The counts of woken plugins of the columns: none, then [`plugins::WOKEN`].
fn woken_counts() -> impl Iterator<Item = usize> {
    [0].into_iter().chain(plugins::WOKEN)
}

fn columns() -> Vec<String> {
    let first = FIRST_COLUMNS.iter().chain(&OPEN_COLUMNS);
    let first = first.map(|column| (*column).to_owned());
    let typing = TYPING.iter().flat_map(|scenario| {
        let columns = TYPING_COLUMNS.iter();
        columns.map(|column| format!("typing {}: {column}", scenario.name))
    });
    let with_server = TYPING.iter().filter(|scenario| scenario.with_server);
    let server = with_server.flat_map(|scenario| {
        let columns = SERVER_TYPING_COLUMNS.iter();
        columns.map(|column| format!("typing {}: {column}", scenario.name))
    });
    let decision_2 = DECISION_2_COLUMNS.iter().map(|column| (*column).to_owned());
    let stage_3_typing = STAGE_3_TYPING.iter().flat_map(|scenario| {
        let columns = TYPING_COLUMNS.iter();
        columns.map(|column| format!("typing {}: {column}", scenario.name))
    });
    let stage_3 = STAGE_3_COLUMNS.iter().map(|column| (*column).to_owned());
    let stage_4 = STAGE_4_COLUMNS.iter().map(|column| (*column).to_owned());
    let woken = woken_counts().flat_map(|count| {
        let columns = WOKEN_COLUMNS.iter();
        let small = plugins::SMALL;
        columns.map(move |column| format!("{small} small plugins, {count} woken: {column}"))
    });
    let stage_4_typing = STAGE_4_TYPING.iter().flat_map(|scenario| {
        let columns = TYPING_COLUMNS.iter();
        columns.map(|column| format!("typing {}: {column}", scenario.name))
    });
    let looping = LOOPING_COLUMNS.iter().map(|column| (*column).to_owned());
    first
        .chain(typing)
        .chain(server)
        .chain(decision_2)
        .chain(stage_3_typing)
        .chain(stage_3)
        .chain(stage_4)
        .chain(woken)
        .chain([PER_PLUGIN_COLUMN.to_owned()])
        .chain(stage_4_typing)
        .chain(looping)
        .collect()
}

/// The fields of a row, in the order of the columns.
fn fields(conditions: &Conditions, numbers: &Numbers) -> Vec<String> {
    let number = |number: f64| format!("{number:.1}");
    let Conditions {
        date,
        commit,
        machine,
        system,
        power,
        load,
        idle,
        ..
    } = conditions.clone();
    let Numbers {
        startup,
        main,
        memory,
        without_graphics,
        peak,
        open_text,
        open_highlighting,
        ..
    } = numbers;
    let mut fields = vec![
        date,
        commit,
        machine,
        system,
        power,
        load,
        idle,
        numbers.window.clone(),
        numbers.repeated.to_string(),
        number(startup.median),
        number(startup.min),
        number(startup.max),
        number(main.median),
        number(memory.median),
        number(memory.min),
        number(memory.max),
        number(without_graphics.median),
        number(without_graphics.min),
        number(without_graphics.max),
        number(peak.median),
        number(peak.min),
        number(peak.max),
    ];
    for Summary { median, min, max } in [open_text, open_highlighting] {
        fields.extend([median, min, max].map(|value| number(*value)));
    }
    for Typing { latency, shown, .. } in &numbers.typing {
        let times = [latency.p50, latency.p95, latency.p99, latency.max];
        fields.extend(times.map(|time| format!("{time:.2}")));
        fields.extend([shown.p50, shown.p99].map(number));
    }
    let with_server = numbers
        .typing
        .iter()
        .filter(|typing| typing.scenario.with_server);
    for typing in with_server {
        let with_list = typing
            .with_list
            .map_or_else(String::new, |count| count.to_string());
        let work = typing.server_work.map_or_else(String::new, number);
        fields.extend([with_list, work]);
    }
    let summary = |Summary { median, min, max }: &Summary| [*median, *min, *max].map(number);
    fields.extend(summary(&numbers.reference_startup));
    let first = numbers.first.as_ref();
    fields.push(first.map_or_else(String::new, |first| {
        number(first.content.as_secs_f64() * 1e3)
    }));
    for memory in [
        &numbers.project_memory,
        &numbers.project_without_graphics,
        &numbers.large_file_memory,
        &numbers.large_file_without_graphics,
        &numbers.server_memory,
    ] {
        fields.extend(summary(memory));
    }
    fields.push(number(numbers.server_answer.median));
    let Searching {
        list,
        first_results: Percentiles { p50, p95, p99, max },
    } = &numbers.search;
    fields.extend([p50, p95, p99, max].map(|time| format!("{time:.2}")));
    fields.extend(summary(list));
    let busy = &conditions.busy;
    fields.push(if busy.is_empty() {
        "no".to_owned()
    } else {
        busy.join("; ")
    });
    let Stage3 {
        typing,
        startup,
        memory,
        without_graphics,
    } = &numbers.stage_3;
    for Typing { latency, shown, .. } in typing {
        let times = [latency.p50, latency.p95, latency.p99, latency.max];
        fields.extend(times.map(|time| format!("{time:.2}")));
        fields.extend([shown.p50, shown.p99].map(number));
    }
    for summary_of in [startup, memory, without_graphics] {
        fields.extend(summary(summary_of));
    }
    fields.extend(stage_4_fields(&numbers.stage_4));
    fields
}

/// The fields of stage 4, in the order of its columns.
fn stage_4_fields(stage_4: &Stage4) -> Vec<String> {
    let number = |number: f64| format!("{number:.1}");
    let summary = |Summary { median, min, max }: &Summary| [*median, *min, *max].map(number);
    let Stage4 {
        typing,
        startup,
        memory,
        without_graphics,
        wasm,
        first_activation_without_cache,
        first_activation,
        activation,
        reload,
        woken,
        looping_calls,
        looping_stopped,
    } = stage_4;
    let mut fields = Vec::new();
    for summary_of in [startup, memory, without_graphics] {
        fields.extend(summary(summary_of));
    }
    fields.push(if wasm.is_empty() {
        "nothing".to_owned()
    } else {
        wasm.join(" ")
    });
    fields.extend(summary(first_activation_without_cache));
    fields.extend(summary(first_activation));
    let Percentiles { p50, p95, p99, max } = activation;
    fields.extend([p50, p95, p99, max].map(|time| format!("{time:.2}")));
    fields.extend([reload.p50, reload.p95, reload.max].map(number));
    for count in woken_counts() {
        let of = woken.iter().find(|woken| woken.count == count);
        let medians = of.map(|woken| [woken.memory.median, woken.without_graphics.median]);
        fields.extend(medians.map_or_else(
            || [String::new(), String::new()],
            |medians| medians.map(number),
        ));
    }
    fields.push(
        stage_4
            .per_plugin()
            .map_or_else(String::new, |each| format!("{each:.2}")),
    );
    for Typing { latency, shown, .. } in typing {
        let times = [latency.p50, latency.p95, latency.p99, latency.max];
        fields.extend(times.map(|time| format!("{time:.2}")));
        fields.extend([shown.p50, shown.p99].map(number));
    }
    fields.extend([looping_calls, looping_stopped].map(ToString::to_string));
    fields
}

/// The last row before stage 4 brought wasmtime into the binary, of the same machine and power: what the numbers
/// without plugins of a run are compared with (docs/decisions/0083).
#[derive(Clone, Debug, PartialEq)]
pub struct Before {
    pub date: String,
    pub commit: String,
    /// Medians: milliseconds, then MiB.
    pub startup: f64,
    pub memory: f64,
    pub without_graphics: f64,
    pub peak: f64,
}

/// `None` when the file has no such row.
pub fn before_stage_4(file: &Path, conditions: &Conditions) -> Result<Option<Before>, String> {
    let text = fs::read_to_string(file)
        .map_err(|error| format!("cannot read {}: {error}", file.display()))?;
    let rows = text
        .lines()
        .skip(1)
        .map(|row| row.split('\t').collect::<Vec<_>>());
    let before = rows.filter(|fields| fields.len() < STAGE_4_FIELDS);
    let same = before.filter(|fields| {
        fields.get(2) == Some(&conditions.machine.as_str())
            && fields.get(4) == Some(&conditions.power.as_str())
    });
    let Some(row) = same.last() else {
        return Ok(None);
    };
    let at = |index: usize| {
        let field = row.get(index).copied().unwrap_or_default();
        field.parse::<f64>().map_err(|_| {
            format!(
                "the row of {} has `{field}` in the column {}",
                row[0],
                index + 1
            )
        })
    };
    Ok(Some(Before {
        date: row[0].to_owned(),
        commit: row[1].to_owned(),
        startup: at(9)?,
        memory: at(13)?,
        without_graphics: at(16)?,
        peak: at(19)?,
    }))
}

impl Before {
    /// For a person: the numbers of stage 1, without plugins, against this row.
    pub fn compare(&self, numbers: &Numbers) -> String {
        let mut text = format!(
            "without third-party plugins against the last row before stage 4 ({}, {}), medians:\n",
            self.date, self.commit
        );
        for (what, before, now, unit) in [
            ("startup", self.startup, numbers.startup.median, "ms"),
            ("memory", self.memory, numbers.memory.median, "MiB"),
            (
                "without graphics",
                self.without_graphics,
                numbers.without_graphics.median,
                "MiB",
            ),
            ("peak", self.peak, numbers.peak.median, "MiB"),
        ] {
            let more = now - before;
            text.push_str(&format!(
                "  {what:<17} {before:7.1} -> {now:7.1} {unit} ({more:+.1})\n"
            ));
        }
        text
    }
}

/// What a run found, for a person.
pub fn describe(conditions: &Conditions, numbers: &Numbers) -> String {
    let columns = columns();
    let width = columns
        .iter()
        .map(|name| name.chars().count())
        .max()
        .unwrap_or(0)
        + 2;
    let lines = columns.into_iter().zip(fields(conditions, numbers));
    lines
        .map(|(name, value)| format!("{name:<width$}{value}\n"))
        .collect()
}

/// An error if a row cannot be added. Looked at before the measurement, which takes a while.
pub fn check(file: &Path) -> Result<(), String> {
    let header = columns().join("\t");
    match fs::read_to_string(file) {
        Ok(text) if text.lines().next() != Some(&header) => Err(format!(
            "{} has other columns: the numbers are not comparable with its rows; move it away or correct \
             its first line",
            file.display()
        )),
        Ok(text) if !text.ends_with('\n') => {
            Err(format!("the last line of {} has no end", file.display()))
        }
        Ok(_) => Ok(()),
        Err(error) => Err(format!("cannot read {}: {error}", file.display())),
    }
}

/// Adds a row to the end of the file.
pub fn add(file: &Path, conditions: &Conditions, numbers: &Numbers) -> Result<(), String> {
    check(file)?;
    let fields = fields(conditions, numbers).into_iter();
    let fields: Vec<String> = fields
        .map(|field| field.replace(['\t', '\n'], " "))
        .collect();
    let mut row = fields.join("\t");
    row.push('\n');
    let opened = fs::OpenOptions::new().append(true).open(file);
    opened
        .and_then(|mut file| file.write_all(row.as_bytes()))
        .map_err(|error| format!("cannot write {}: {error}", file.display()))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::application::Shown;

    fn summary(median: f64) -> Summary {
        Summary {
            median,
            min: median - 1.,
            max: median + 1.,
        }
    }

    fn percentiles(p50: f64) -> Percentiles {
        Percentiles {
            p50,
            p95: p50 + 1.,
            p99: p50 + 2.,
            max: p50 + 3.,
        }
    }

    fn typing() -> Vec<Typing> {
        typing_of(
            TYPING
                .into_iter()
                .zip([1.25, 10., 20., 2., 3., 4.])
                .collect(),
        )
    }

    fn typing_of(scenarios: Vec<(crate::TypingScenario, f64)>) -> Vec<Typing> {
        let scenarios = scenarios.into_iter();
        let typing = scenarios.map(|(scenario, latency)| Typing {
            scenario,
            latency: percentiles(latency),
            shown: percentiles(latency * 2.),
            queued: percentiles(0.),
            handled: percentiles(0.),
            drawn: percentiles(0.),
            with_list: scenario.with_server.then_some(700),
            server_work: scenario.with_server.then_some(12.34),
            plugins: Vec::new(),
        });
        typing.collect()
    }

    fn woken(count: usize, memory: f64, without_graphics: f64) -> crate::Woken {
        crate::Woken {
            count,
            memory: summary(memory),
            without_graphics: summary(without_graphics),
        }
    }

    fn conditions() -> Conditions {
        Conditions {
            date: "2026-11-24T17:00:00+0500".into(),
            commit: "5835d0f+".into(),
            machine: "Mac16,8, Apple M4 Pro".into(),
            system: "macOS 26.2".into(),
            power: "AC Power, high power mode".into(),
            load: "2.5".into(),
            idle: "79".into(),
            busy: Vec::new(),
        }
    }

    fn numbers() -> Numbers {
        Numbers {
            first: Some(Shown {
                main: Duration::from_millis(100),
                content: Duration::from_millis(1234),
                window: "1440x900@2".into(),
            }),
            startup: summary(270.04),
            main: summary(10.),
            memory: summary(77.5),
            without_graphics: summary(30.),
            peak: summary(183.7),
            open_text: summary(50.),
            open_highlighting: summary(300.),
            typing: typing(),
            window: "1440x900@2".into(),
            repeated: 2,
            reference_startup: summary(310.),
            project_memory: summary(240.),
            project_without_graphics: summary(60.),
            large_file_memory: summary(400.),
            large_file_without_graphics: summary(200.),
            server_memory: summary(170.),
            server_answer: summary(2500.),
            search: Searching {
                list: summary(120.),
                first_results: percentiles(11.5),
            },
            stage_3: Stage3 {
                typing: typing_of(STAGE_3_TYPING.into_iter().zip([5., 6., 7.]).collect()),
                startup: summary(350.),
                memory: summary(250.),
                without_graphics: summary(70.),
            },
            stage_4: Stage4 {
                typing: typing_of(STAGE_4_TYPING.into_iter().zip([1.5, 1.25, 3.]).collect()),
                startup: summary(330.),
                memory: summary(260.),
                without_graphics: summary(80.),
                wasm: vec!["engine".into(), "converter".into()],
                first_activation_without_cache: summary(250.),
                first_activation: summary(12.),
                activation: percentiles(3.),
                reload: percentiles(70.),
                woken: vec![
                    woken(0, 100., 40.),
                    woken(1, 101., 40.5),
                    woken(10, 105., 45.),
                    woken(50, 125., 65.),
                ],
                looping_calls: 120,
                looping_stopped: 117,
            },
        }
    }

    const ROW: &str = "2026-11-24T17:00:00+0500\t5835d0f+\tMac16,8, Apple M4 Pro\tmacOS 26.2\t\
                       AC Power, high power mode\t2.5\t79\t1440x900@2\t2\t270.0\t269.0\t271.0\t10.0\t\
                       77.5\t76.5\t78.5\t30.0\t29.0\t31.0\t183.7\t182.7\t184.7\t\
                       50.0\t49.0\t51.0\t300.0\t299.0\t301.0\t\
                       1.25\t2.25\t3.25\t4.25\t2.5\t4.5\t\
                       10.00\t11.00\t12.00\t13.00\t20.0\t22.0\t\
                       20.00\t21.00\t22.00\t23.00\t40.0\t42.0\t\
                       2.00\t3.00\t4.00\t5.00\t4.0\t6.0\t\
                       3.00\t4.00\t5.00\t6.00\t6.0\t8.0\t\
                       4.00\t5.00\t6.00\t7.00\t8.0\t10.0\t\
                       700\t12.3\t700\t12.3\t700\t12.3\t\
                       310.0\t309.0\t311.0\t1234.0\t\
                       240.0\t239.0\t241.0\t60.0\t59.0\t61.0\t\
                       400.0\t399.0\t401.0\t200.0\t199.0\t201.0\t\
                       170.0\t169.0\t171.0\t2500.0\t\
                       11.50\t12.50\t13.50\t14.50\t120.0\t119.0\t121.0\t\
                       no\t\
                       5.00\t6.00\t7.00\t8.00\t10.0\t12.0\t\
                       6.00\t7.00\t8.00\t9.00\t12.0\t14.0\t\
                       7.00\t8.00\t9.00\t10.00\t14.0\t16.0\t\
                       350.0\t349.0\t351.0\t250.0\t249.0\t251.0\t70.0\t69.0\t71.0\t\
                       330.0\t329.0\t331.0\t260.0\t259.0\t261.0\t80.0\t79.0\t81.0\tengine converter\t\
                       250.0\t249.0\t251.0\t12.0\t11.0\t13.0\t\
                       3.00\t4.00\t5.00\t6.00\t70.0\t71.0\t73.0\t\
                       100.0\t40.0\t101.0\t40.5\t105.0\t45.0\t125.0\t65.0\t0.50\t\
                       1.50\t2.50\t3.50\t4.50\t3.0\t5.0\t\
                       1.25\t2.25\t3.25\t4.25\t2.5\t4.5\t\
                       3.00\t4.00\t5.00\t6.00\t6.0\t8.0\t\
                       120\t117\n";

    #[test]
    fn qa1_every_run_adds_a_row_and_keeps_the_rows_before() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("trend.tsv");
        // The rows of stage 1, of step 5, of stage 2 and of stage 3 are shorter and stay as they are.
        let older = GENERATIONS[..4]
            .iter()
            .map(|fields| vec!["1"; *fields].join("\t") + "\n");
        let header = columns().join("\t") + "\n" + &older.collect::<String>();
        fs::write(&file, &header).unwrap();
        add(&file, &conditions(), &numbers()).unwrap();
        let odd = Conditions {
            machine: "a\tb\nc".into(),
            busy: vec!["on battery".into(), "idle 40 %".into()],
            ..conditions()
        };
        add(&file, &odd, &numbers()).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        let second = ROW
            .replace("Mac16,8, Apple M4 Pro", "a b c")
            .replace("\tno\t", "\ton battery; idle 40 %\t");
        assert_eq!(text, format!("{header}{ROW}{second}"));
    }

    /// Numbers of another method must not continue the same columns.
    #[test]
    fn qa1_a_file_that_is_not_this_trend_is_left_alone() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("trend.tsv");
        let header = columns().join("\t");
        for (text, problem) in [
            (format!("{header}\tmore\n"), "other columns"),
            (FIRST_COLUMNS.join("\t") + "\n", "other columns"),
            (String::new(), "other columns"),
            (format!("{header}\nhalf a row"), "has no end"),
        ] {
            fs::write(&file, &text).unwrap();
            let error = add(&file, &conditions(), &numbers()).unwrap_err();
            assert!(error.contains(problem), "{error}");
            assert_eq!(fs::read_to_string(&file).unwrap(), text);
        }
        let error = check(&directory.path().join("missing.tsv")).unwrap_err();
        assert!(error.contains("cannot read"), "{error}");
    }

    /// The file of this repository: its rows are of the tools so far.
    #[test]
    fn qa1_the_trend_in_the_repository_has_the_columns_of_this_tool() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../..")
            .join(FILE);
        assert_eq!(check(&file), Ok(()));
        let text = fs::read_to_string(&file).unwrap();
        let columns = columns();
        assert_eq!(columns[..FIRST_COLUMNS.len()], FIRST_COLUMNS);
        assert_eq!(GENERATIONS.last(), Some(&columns.len()));
        for row in text.lines() {
            let fields = row.split('\t').count();
            assert!(GENERATIONS.contains(&fields), "{fields} fields: {row}");
        }
    }

    /// Columns are only added at the end: what an older tool wrote keeps its meaning.
    #[test]
    fn qa1_the_columns_of_older_rows_keep_their_places() {
        let columns = columns();
        assert_eq!(columns[21], "peak max");
        assert_eq!(columns[45], "typing 100k lines: to the screen p99");
        assert_eq!(columns[46], "typing empty file with the server: p50, ms");
        assert_eq!(
            columns[124],
            "with the log and a terminal: without graphics max"
        );
        assert_eq!(columns[125], "examples of plugins: startup, ms");
        assert_eq!(GENERATIONS[3], 125);
        let names: std::collections::BTreeSet<&String> = columns.iter().collect();
        assert_eq!(names.len(), columns.len(), "every name once");
    }

    #[test]
    fn qa1_a_row_has_a_field_for_every_column() {
        let fields = fields(&conditions(), &numbers());
        assert_eq!(fields.len(), columns().len());
    }

    #[test]
    fn qa1_a_person_reads_every_number_with_its_name() {
        let text = describe(&conditions(), &numbers());
        assert_eq!(text.lines().count(), columns().len());
        // The longest name: one of stage 4.
        let longest =
            "typing 10k lines of a language of a plugin with a grammar: to the screen p50";
        let width = longest.len() + 2;
        let line = |name: &str, value: &str| format!("{name:<width$}{value}\n");
        for line in [
            line("startup, ms", "270.0"),
            line("open text min", "49.0"),
            line("typing 5k lines: p99", "12.00"),
            line("typing 5k lines with the server: p99", "5.00"),
            line("language server: memory, MiB", "170.0"),
            line("search 100k files: first results p99", "13.50"),
            line("busy machine", "no"),
            line("typing 100k lines with the server: server CPU, s", "12.3"),
            line("typing 5k lines with cat in the terminal: p99", "9.00"),
            line("repository of 50k commits: startup, ms", "350.0"),
            line("with the log and a terminal: memory max", "251.0"),
            line("examples of plugins: WASM made", "engine converter"),
            line("first activation, from the cache: ms", "12.0"),
            line("activation, the engine made: max", "6.00"),
            line("reload of a draft: max", "73.0"),
            line("50 small plugins, 0 woken: without graphics, MiB", "40.0"),
            line("50 small plugins, 50 woken: memory, MiB", "125.0"),
            line("a woken plugin: without graphics, MiB", "0.50"),
            line(
                "typing 5k lines with a plugin that loops at each edit: p99",
                "3.50",
            ),
            line(
                "typing 10k lines of a language of a plugin with a grammar: max",
                "6.00",
            ),
            line("the plugin that loops: stopped by its limit", "117"),
        ] {
            assert!(text.contains(&line), "{text}");
        }
    }

    /// Stage 4 brought wasmtime into the binary (docs/decisions/0083): the numbers without plugins are compared with
    /// the last row written before it on the same machine with the same power.
    #[test]
    fn qa1_the_numbers_without_plugins_are_compared_with_the_last_row_before_stage_4() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("trend.tsv");
        let row = |fields: usize, machine: &str, power: &str, startup: &str| {
            let mut row = vec!["1"; fields];
            row[0] = "2026-11-26";
            row[1] = "abc";
            row[2] = machine;
            row[4] = power;
            row[9] = startup;
            row[13] = "99.0";
            row[16] = "31.5";
            row[19] = "205.5";
            row.join("\t") + "\n"
        };
        let (machine, power) = ("Mac16,8, Apple M4 Pro", "AC Power, high power mode");
        let text = columns().join("\t")
            + "\n"
            + &row(GENERATIONS[0], machine, power, "300")
            + &row(GENERATIONS[2], machine, power, "257.4")
            + &row(GENERATIONS[2], "another", power, "1")
            + &row(
                GENERATIONS[3],
                machine,
                "Battery Power, high power mode",
                "2",
            )
            + &row(GENERATIONS[4], machine, power, "3");
        fs::write(&file, text).unwrap();
        let before = before_stage_4(&file, &conditions()).unwrap().unwrap();
        assert_eq!(
            before,
            Before {
                date: "2026-11-26".into(),
                commit: "abc".into(),
                startup: 257.4,
                memory: 99.,
                without_graphics: 31.5,
                peak: 205.5,
            }
        );
        let text = before.compare(&numbers());
        assert!(text.contains("(2026-11-26, abc)"), "{text}");
        assert!(
            text.contains("  startup             257.4 ->   270.0 ms (+12.6)\n"),
            "{text}"
        );
        assert!(
            text.contains("  without graphics     31.5 ->    30.0 MiB (-1.5)\n"),
            "{text}"
        );
        let other = Conditions {
            machine: "a machine nobody has".into(),
            ..conditions()
        };
        assert_eq!(before_stage_4(&file, &other), Ok(None));
        fs::write(
            &file,
            columns().join("\t") + "\n" + &row(GENERATIONS[1], machine, power, "x"),
        )
        .unwrap();
        let error = before_stage_4(&file, &conditions()).unwrap_err();
        assert!(error.contains("has `x` in the column 10"), "{error}");
    }
}

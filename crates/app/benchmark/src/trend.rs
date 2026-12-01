//! The file of the trend: a table with a row for every run, fields are separated by tabs.
//!
//! Columns are only added at the end, so a row of an older tool is a shorter one and stays as it is. The
//! lengths such rows have are [`GENERATIONS`].

use std::{fs, io::Write as _, path::Path};

use crate::{
    conditions::Conditions,
    measurement::{Numbers, STAGE_3_TYPING, Searching, Stage3, TYPING, Typing},
    numbers::{Percentiles, Summary},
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

/// The fields of the tool of step 12 of stage 2.
const STAGE_2_FIELDS: usize = FIRST_COLUMNS.len()
    + OPEN_COLUMNS.len()
    + TYPING.len() * TYPING_COLUMNS.len()
    + 3 * SERVER_TYPING_COLUMNS.len()
    + DECISION_2_COLUMNS.len();

/// How many fields the rows of each tool so far have: stage 1, step 5 of stage 2 (with three scenarios of
/// typing), step 12 of stage 2, step 11 of stage 3 (all the columns). A row of another length is not of this
/// trend.
pub const GENERATIONS: [usize; 4] = [
    FIRST_COLUMNS.len(),
    FIRST_COLUMNS.len() + OPEN_COLUMNS.len() + 3 * TYPING_COLUMNS.len(),
    STAGE_2_FIELDS,
    STAGE_2_FIELDS + STAGE_3_TYPING.len() * TYPING_COLUMNS.len() + STAGE_3_COLUMNS.len(),
];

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
    first
        .chain(typing)
        .chain(server)
        .chain(decision_2)
        .chain(stage_3_typing)
        .chain(stage_3)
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
    fields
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
        });
        typing.collect()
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
                       350.0\t349.0\t351.0\t250.0\t249.0\t251.0\t70.0\t69.0\t71.0\n";

    #[test]
    fn qa1_every_run_adds_a_row_and_keeps_the_rows_before() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("trend.tsv");
        // The rows of stage 1, of step 5 and of stage 2 are shorter and stay as they are.
        let older = GENERATIONS[..3]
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
        // The longest name: one of stage 3.
        let longest = "typing 5k lines in a repository of 50k commits: to the screen p50";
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
        ] {
            assert!(text.contains(&line), "{text}");
        }
    }
}

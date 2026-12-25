//! How the runs of a project are kept (RN-14, docs/decisions/0201): one table of TOML for each, in a file of its own of the
//! folder `.webcyclone/runs` when it goes into version control, else all of them in the store of the person.
//!
//! ```toml
//! name = "api"
//! kind = "npm"
//! package = "apps/api"
//! script = "start:dev"
//! before = [{ run = "build" }, { script = "generate", package = "apps/api" }]
//!
//! [environment]
//! PORT = "3000"
//! ```
//!
//! What is as in a new run is not written.

use toml::{Table, Value};

use super::model::{Configuration, Kind, Step, Tests};

/// The folder of the runs that go into version control, from the root of the project.
pub const FOLDER: &str = ".webcyclone/runs";

/// What a table says; `Err`: what is wrong with it.
pub type Read = Result<Configuration, &'static str>;

fn text(table: &Table, key: &str) -> String {
    let text = table.get(key).and_then(Value::as_str);
    text.unwrap_or_default().to_owned()
}

fn is(table: &Table, key: &str) -> bool {
    table.get(key).and_then(Value::as_bool) == Some(true)
}

fn texts(table: &Table, key: &str) -> Vec<String> {
    let all = table.get(key).and_then(Value::as_array);
    let all = all.into_iter().flatten().filter_map(Value::as_str);
    all.map(str::to_owned).collect()
}

pub fn read(table: &Table) -> Read {
    let name = text(table, "name").trim().to_owned();
    if name.is_empty() {
        return Err("it has no `name`");
    }
    let of = |key: &str| text(table, key);
    let kind = match of("kind").as_str() {
        "node" => Kind::Node {
            file: of("file"),
            options: of("node-options"),
            arguments: of("arguments"),
        },
        "npm" => Kind::Npm {
            package: of("package"),
            script: of("script"),
            arguments: of("arguments"),
            options: of("node-options"),
        },
        "tests" => Kind::Tests(Tests {
            path: of("path"),
            names: texts(table, "names"),
            is_suite: is(table, "suite"),
        }),
        "command" => Kind::Command {
            line: of("command"),
        },
        "compound" => Kind::Compound {
            runs: texts(table, "runs"),
        },
        _ => return Err("its `kind` is not node, npm, tests, command or compound"),
    };
    let environment = table.get("environment").and_then(Value::as_table);
    let environment = environment
        .into_iter()
        .flatten()
        .filter_map(|(name, value)| {
            let value = match value {
                Value::String(value) => value.clone(),
                // `PORT = 3000` is as clear.
                Value::Integer(_) | Value::Boolean(_) | Value::Float(_) => value.to_string(),
                _ => return None,
            };
            Some((name.clone(), value))
        });
    let before = table.get("before").and_then(Value::as_array);
    let before = before.into_iter().flatten().filter_map(|step| {
        let step = step.as_table()?;
        let (run, script) = (text(step, "run"), text(step, "script"));
        match (run.is_empty(), script.is_empty()) {
            (false, _) => Some(Step::Run(run)),
            (true, false) => Some(Step::Script {
                package: text(step, "package"),
                script,
            }),
            (true, true) => None,
        }
    });
    Ok(Configuration {
        name,
        kind,
        directory: of("directory"),
        environment: environment.collect(),
        before: before.collect(),
        may_repeat: is(table, "several"),
        folder: of("folder"),
        is_temporary: is(table, "temporary"),
        is_shared: false,
        is_of_webstorm: false,
    })
}

pub fn written(configuration: &Configuration) -> Table {
    let mut table = Table::new();
    let mut put = |key: &str, value: Value| {
        let is_nothing = match &value {
            Value::String(text) => text.is_empty(),
            Value::Boolean(is_on) => !is_on,
            Value::Array(all) => all.is_empty(),
            Value::Table(all) => all.is_empty(),
            _ => false,
        };
        if !is_nothing {
            table.insert(key.to_owned(), value);
        }
    };
    let string = |text: &String| Value::String(text.clone());
    let strings = |all: &[String]| Value::Array(all.iter().map(string).collect());
    put("name", string(&configuration.name));
    put("kind", Value::String(configuration.kind.id().into()));
    match &configuration.kind {
        Kind::Node {
            file,
            options,
            arguments,
        } => {
            put("file", string(file));
            put("node-options", string(options));
            put("arguments", string(arguments));
        }
        Kind::Npm {
            package,
            script,
            arguments,
            options,
        } => {
            put("package", string(package));
            put("script", string(script));
            put("arguments", string(arguments));
            put("node-options", string(options));
        }
        Kind::Tests(tests) => {
            put("path", string(&tests.path));
            put("names", strings(&tests.names));
            put("suite", Value::Boolean(tests.is_suite));
        }
        Kind::Command { line } => put("command", string(line)),
        Kind::Compound { runs } => put("runs", strings(runs)),
    }
    put("directory", string(&configuration.directory));
    put("folder", string(&configuration.folder));
    put("several", Value::Boolean(configuration.may_repeat));
    put("temporary", Value::Boolean(configuration.is_temporary));
    let environment = configuration.environment.iter();
    let environment = environment.map(|(name, value)| (name.clone(), string(value)));
    put("environment", Value::Table(environment.collect()));
    let before = configuration.before.iter().map(|step| {
        let pairs = match step {
            Step::Run(run) => vec![("run", run)],
            Step::Script { package, script } => vec![("script", script), ("package", package)],
        };
        let pairs = pairs.into_iter().filter(|(_, text)| !text.is_empty());
        Value::Table(
            pairs
                .map(|(key, text)| (key.to_owned(), string(text)))
                .collect(),
        )
    });
    put("before", Value::Array(before.collect()));
    table
}

/// The name of the file of a run: its own letters, without what a file may not have.
pub fn file_name(name: &str) -> String {
    let letters = name.trim().chars().map(|letter| match letter {
        letter if letter.is_alphanumeric() || "-_. ".contains(letter) => letter,
        _ => '_',
    });
    let name: String = letters.collect();
    // A name with a dot first is hidden, and one of dots is a directory.
    let name = match name.starts_with('.') {
        true => format!("_{name}"),
        false => name,
    };
    format!("{name}.toml")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RN-14: every part of a run comes back; what is as in a new one is not written.
    #[test]
    fn r16_rn14_a_run_is_kept() {
        let whole = Configuration {
            directory: "apps/api".into(),
            environment: vec![("A".into(), "1 2".into()), ("PORT".into(), "3000".into())],
            before: vec![
                Step::Run("build".into()),
                Step::Script {
                    package: String::new(),
                    script: "generate".into(),
                },
            ],
            may_repeat: true,
            folder: "Services".into(),
            is_temporary: true,
            ..Configuration::new(
                "api \"dev\"",
                Kind::Npm {
                    package: "apps/api".into(),
                    script: "start:dev".into(),
                    arguments: "--watch".into(),
                    options: "--trace-warnings".into(),
                },
            )
        };
        let kinds = ["node", "npm", "tests", "command", "compound"];
        let others = kinds.map(|id| Configuration::new(id, Kind::empty(id).unwrap()));
        let tests = Configuration::new(
            "adds",
            Kind::Tests(Tests {
                path: "a.test.ts".into(),
                names: vec!["Shop".into(), "adds *".into()],
                is_suite: true,
            }),
        );
        let compound = Configuration::new(
            "all",
            Kind::Compound {
                runs: vec!["a".into(), "b".into()],
            },
        );
        for one in others.iter().chain([&whole, &tests, &compound]) {
            let text = written(one).to_string();
            let table: Table = text.parse().expect("TOML");
            assert_eq!(read(&table).as_ref(), Ok(one), "{text}");
        }
        assert_eq!(
            written(&others[1]).to_string(),
            "kind = \"npm\"\nname = \"npm\"\n"
        );
    }

    /// RN-14: a file that a person writes: a number is a value, and what is wrong is told.
    #[test]
    fn r16_rn14_a_run_that_a_person_wrote() {
        let of = |text: &str| read(&text.parse::<Table>().expect("TOML"));
        let own = of(
            "name = \"a\"\nkind = \"command\"\ncommand = \"ls\"\n[environment]\nPORT = 3000\nIS = true\n",
        );
        let environment = own.expect("a run").environment;
        assert_eq!(
            environment,
            [
                ("IS".to_owned(), "true".to_owned()),
                ("PORT".to_owned(), "3000".to_owned())
            ]
        );
        assert!(of("kind = \"node\"").is_err());
        assert!(of("name = \"a\"\nkind = \"java\"").is_err());
        for (name, file) in [
            ("api dev", "api dev.toml"),
            ("start:dev/a", "start_dev_a.toml"),
            ("..", "_...toml"),
            ("тест", "тест.toml"),
        ] {
            assert_eq!(file_name(name), file);
        }
    }
}

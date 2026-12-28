//! AG-1, AG-2, AG-3: the table describes every method of the stage once — a name, a text, schemas, limits, an
//! example its types read — and nothing else names the methods.

use std::{collections::BTreeSet, time::Duration};

use serde_json::{Value, json};
use webcyclone_control_api::{
    API_VERSION, Effect, Kind, NOT_YET, Runs, Scope, Source,
    table::{self, MIB, name_problem, parse},
    types::Nothing,
};

fn version(text: &str) -> (u64, u64, u64) {
    let parts: Vec<u64> = text
        .split('.')
        .map(|part| part.parse().unwrap_or_else(|_| panic!("a version: {text}")))
        .collect();
    assert_eq!(parts.len(), 3, "major.minor.patch: {text}");
    (parts[0], parts[1], parts[2])
}

/// Whether a schema refers anywhere: a client of MCP need not follow `$ref`.
fn refers(value: &Value) -> bool {
    match value {
        Value::Object(object) => object
            .iter()
            .any(|(key, value)| key == "$ref" || key == "$defs" || refers(value)),
        Value::Array(items) => items.iter().any(refers),
        _ => false,
    }
}

#[test]
fn ag1_every_method_has_a_text_object_schemas_limits_and_an_example_its_types_read() {
    let mut problems = Vec::new();
    let mut names = BTreeSet::new();
    for method in table::all() {
        let name = method.name;
        if !names.insert(name) {
            problems.push(format!("{name}: twice"));
        }
        if let Some(problem) = name_problem(name) {
            problems.push(problem);
        }
        let summary_ok = !method.summary.is_empty()
            && !method.summary.contains('\n')
            && method.summary.len() <= 120
            && method.summary.ends_with('.');
        if !summary_ok {
            problems.push(format!(
                "{name}: the summary is not one sentence of at most 120 characters"
            ));
        }
        if method.text.len() < 40 {
            problems.push(format!(
                "{name}: the text says too little for an agent without sources"
            ));
        }
        for (part, schema) in [
            ("input", method.input_schema()),
            ("output", method.output_schema()),
        ] {
            if schema["$schema"] != "https://json-schema.org/draft/2020-12/schema" {
                problems.push(format!("{name}: the {part} is not JSON Schema 2020-12"));
            }
            if schema["type"] != "object" {
                problems.push(format!("{name}: the {part} is not an object"));
            }
            if refers(&schema) {
                problems.push(format!("{name}: the {part} has `$ref`"));
            }
        }
        if method.input_schema()["additionalProperties"] != false {
            problems.push(format!("{name}: the input takes fields it does not know"));
        }
        if let Err(problem) = (method.types.check)(&method.example) {
            problems.push(format!("{name}: the example does not fit: {problem}"));
        }
        let limits = method.limits;
        if limits.input == 0 || limits.input > MIB || limits.output == 0 {
            problems.push(format!("{name}: the limits of the sizes"));
        }
        let quick = matches!(method.runs, Runs::Main | Runs::Snapshot | Runs::Server);
        let longest = if quick {
            Duration::from_secs(2)
        } else {
            Duration::from_secs(600)
        };
        if limits.time.is_zero() || limits.time > longest {
            problems.push(format!(
                "{name}: {:?} for a method of {:?}",
                limits.time, method.runs
            ));
        }
        if version(method.since) > version(API_VERSION) {
            problems.push(format!(
                "{name}: since {} is after {API_VERSION}",
                method.since
            ));
        }
        // The thread of the server has no state of a project (report of the probe of the channel, question 3).
        if !quick_and_of_the_application(method.runs, method.scope) {
            problems.push(format!(
                "{name}: {:?} for a method of a project",
                method.runs
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    assert!(names.len() >= 20, "the methods of the stage: {names:?}");
}

fn quick_and_of_the_application(runs: Runs, scope: Scope) -> bool {
    !matches!(runs, Runs::Snapshot | Runs::Server) || scope == Scope::Application
}

/// MCP: 1–128 characters of `A-Za-z0-9_.-`; Claude Code shows `plugins.list` as `plugins_list`, so the names stay
/// apart with `.` and `-` read as `_`.
#[test]
fn ag1_the_names_fit_the_tools_of_mcp_and_wrong_ones_are_refused() {
    let mut mangled = BTreeSet::new();
    for method in table::all() {
        let name = method.name;
        assert!((1..=128).contains(&name.len()), "{name}");
        let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-');
        assert!(name.chars().all(allowed), "{name}");
        assert!(
            mangled.insert(name.replace(['.', '-'], "_")),
            "{name} is another name mangled"
        );
    }
    for (name, expected) in [
        ("plugins", "not `<group>.<verb>`"),
        ("plugins.list.all", "not `<group>.<verb>`"),
        ("Plugins.list", "`Plugins` is not"),
        ("plugins.list_all", "`list_all` is not"),
        ("plugins.-list", "`-list` is not"),
        ("plugins.list--all", "`list--all` is not"),
        ("1plugins.list", "`1plugins` is not"),
        ("plugins.", "`` is not"),
    ] {
        let problem = name_problem(name).unwrap_or_else(|| panic!("{name} passed"));
        assert!(problem.contains(expected), "{name}: {problem}");
    }
    assert!(name_problem(&format!("a.{}", "b".repeat(70))).is_some());
    assert_eq!(name_problem("plugins.list"), None);
    assert_eq!(name_problem("recording.start-2"), None);
}

/// AG-2 and AG-3 by what the methods read and change: each source of the closed list is read by a method, each
/// effect is had by one — the points of extension, commands and keys, documents and the selection, diagnostics,
/// plugins with their log and costs; creating, reloading, running a command, testing, freezing, rolling back,
/// the settings and the keymap.
#[test]
fn ag2_ag3_every_thing_to_read_and_every_action_has_a_method() {
    let mut read = BTreeSet::new();
    let mut done = BTreeSet::new();
    for method in table::all() {
        match method.kind {
            Kind::Read(sources) => read.extend(sources.iter().copied()),
            Kind::Act(effects) => done.extend(effects.iter().copied()),
        }
    }
    for source in Source::ALL {
        assert!(read.contains(&source), "nothing reads {source:?}");
    }
    for effect in Effect::ALL {
        assert!(done.contains(&effect), "nothing does {effect:?}");
    }
}

/// A method that changes files of the configuration answers the change it made, for `changes.rollback` (AG-4).
#[test]
fn ag3_ag4_a_method_that_writes_the_configuration_answers_its_change() {
    for method in table::all() {
        let Kind::Act(effects) = method.kind else {
            continue;
        };
        if effects
            .iter()
            .all(|effect| effect.configuration().is_empty())
        {
            continue;
        }
        let output = method.output_schema();
        assert!(
            output["properties"].get("change").is_some(),
            "{}: changes the configuration and does not say which change",
            method.name
        );
    }
}

#[test]
fn ag1_a_method_of_a_project_takes_project_and_a_method_of_the_application_refuses_it() {
    let log = table::find("plugins.log").expect("plugins.log");
    assert_eq!(log.scope, Scope::Project);
    assert_eq!(
        log.input_schema()["properties"]["project"]["type"],
        "string"
    );
    let mut params = json!({"plugin": "acme.hello", "project": "/p"});
    assert_eq!(log.take_project(&mut params), Ok(Some("/p".to_owned())));
    assert_eq!(params, json!({"plugin": "acme.hello"}));
    let mut wrong = json!({"plugin": "acme.hello", "project": 3});
    let error = log.take_project(&mut wrong).unwrap_err();
    assert_eq!(error.code, "control.invalid-params");
    assert!(error.message.contains("project"), "{}", error.message);

    let info = table::find("app.info").expect("app.info");
    assert_eq!(info.scope, Scope::Application);
    assert!(info.input_schema()["properties"].get("project").is_none());
    let mut params = json!({"project": "/p"});
    assert_eq!(info.take_project(&mut params), Ok(None));
    let error = parse::<Nothing>("app.info", params).unwrap_err();
    assert_eq!(error.code, "control.invalid-params");
    assert!(error.message.contains("project"), "{}", error.message);
}

/// The values of `format` in a schema, with where they are.
fn formats(value: &Value, at: &str, found: &mut Vec<String>) {
    match value {
        Value::Object(object) => {
            if let Some(format) = object.get("format") {
                found.push(format!("{at}: {format}"));
            }
            for (key, value) in object {
                formats(value, &format!("{at}.{key}"), found);
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                formats(item, &format!("{at}[{index}]"), found);
            }
        }
        _ => {}
    }
}

/// AG-1 (review B of stage 5): a client of MCP checks the schemas of the tools by JSON Schema, whose validators warn
/// about a `format` it does not define — `uint32`, `uint64`, `int64`, `double`, which `schemars` writes for the
/// numbers of Rust. A schema names no `format` at all (none of the types has a string of a defined format); the
/// range of a number of 32 bits stays in `minimum` and `maximum`.
#[test]
fn ag1_the_schemas_name_no_format_json_schema_does_not_define() {
    let mut found = Vec::new();
    for method in table::all() {
        formats(
            &method.input_schema(),
            &format!("{} input", method.name),
            &mut found,
        );
        formats(
            &method.output_schema(),
            &format!("{} output", method.name),
            &mut found,
        );
    }
    assert!(
        found.is_empty(),
        "{} formats, the first ones: {:?}",
        found.len(),
        &found[..found.len().min(8)]
    );
    let pid = &table::find("app.info").unwrap().output_schema()["properties"]["pid"];
    assert_eq!(
        (&pid["type"], &pid["minimum"], &pid["maximum"]),
        (&json!("integer"), &json!(0), &json!(u32::MAX)),
        "{pid}"
    );
}

/// AG-1, AG-2 (review B of stage 5): a method of a project without parameters of its own still takes `project`, and
/// its schema says so — `additionalProperties: false` without `properties` would make a client that checks its
/// arguments refuse the project.
#[test]
fn ag1_ag2_a_method_of_a_project_without_parameters_names_project() {
    let list = table::find("plugins.list").expect("plugins.list");
    let schema = list.input_schema();
    assert_eq!(
        schema["properties"]["project"]["type"], "string",
        "{schema}"
    );
    assert_eq!(schema["additionalProperties"], false, "{schema}");
    assert_eq!(
        schema["description"], "No parameters but `project`.",
        "{schema}"
    );
    let info = table::find("app.info").expect("app.info");
    assert_eq!(info.input_schema()["description"], "No parameters.");
}

/// AG-6: parameters are an object by name; a field the method does not know, a missing one, a value of another
/// type: an error with the place and how to fix it.
#[test]
fn ag6_parameters_that_do_not_fit_are_refused_with_the_place_and_the_fix() {
    use webcyclone_control_api::plugins::PluginsLogInput;
    let read = |params| parse::<PluginsLogInput>("plugins.log", params);
    assert_eq!(
        read(json!({"plugin": "acme.hello", "count": 5})).map(|input| input.count),
        Ok(Some(5))
    );
    for (params, said) in [
        (json!(["acme.hello"]), "an array, not an object"),
        (json!("acme.hello"), "a string, not an object"),
        (json!({}), "missing field `plugin`"),
        (
            json!({"plugin": "acme.hello", "lines": 3}),
            "unknown field `lines`",
        ),
        (json!({"plugin": 7}), "invalid type"),
    ] {
        let error = match read(params.clone()) {
            Ok(input) => panic!("{params} was read as {input:?}: it must be refused"),
            Err(error) => error,
        };
        assert_eq!(error.code, "control.invalid-params", "{params}");
        assert!(error.message.contains(said), "{params}: {}", error.message);
        assert_eq!(error.place, "method plugins.log, params");
        assert!(
            error.fix.contains("webcyclone ctl plugins.log --help"),
            "{}",
            error.fix
        );
    }
    assert!(read(Value::Null).unwrap_err().message.contains("plugin"));
}

/// AG-6, AG-1 (task "Three faces", item 4): every range the input schema of a method names — the one the agent reads
/// in the reference, the tool of MCP and the help of `ctl` — is the range the method takes: a number below or above it
/// is refused with the place, the range and the fix before any handler runs, the bounds themselves are read.
/// `changes.list` took `limit: 0` and gave a change.
#[test]
fn ag6_ag1_a_number_outside_the_range_its_schema_names_is_refused() {
    let mut ranges = 0;
    for method in table::all() {
        let schema = method.input_schema();
        let Some(properties) = schema["properties"].as_object() else {
            continue;
        };
        for (name, property) in properties {
            let (Some(least), Some(most)) =
                (property["minimum"].as_i64(), property["maximum"].as_i64())
            else {
                assert!(
                    property.get("minimum").is_none() && property.get("maximum").is_none(),
                    "{}: {name} has one bound: test it here",
                    method.name
                );
                continue;
            };
            ranges += 1;
            // Before its type reads it: any method, whatever else its parameters need.
            let refused = |value: i64| parse::<Value>(method.name, json!({name.clone(): value}));
            for value in [least - 1, most + 1] {
                let error = refused(value).expect_err(&format!(
                    "{} took {name} {value} outside {least} to {most}",
                    method.name
                ));
                assert_eq!(
                    error.code, "control.invalid-params",
                    "{}: {error:?}",
                    method.name
                );
                assert_eq!(error.place, format!("method {}, params", method.name));
                assert!(
                    error
                        .message
                        .contains(&format!("`{name}` is {value}, not {least} to {most}")),
                    "{}: {}",
                    method.name,
                    error.message
                );
            }
            for value in [least, most] {
                if let Err(error) = refused(value) {
                    panic!(
                        "{} refused {name} {value} inside its range: {error:?}",
                        method.name
                    );
                }
            }
        }
    }
    assert_eq!(
        ranges, 23,
        "the ranges of diagnostics.list, plugins.log, changes.list, tool-windows.content (first, count), \
         search.results (limit, seconds), notifications.list, window.elements (first, count), code.symbol and \
         code.rename (line, character), code.usages and code.calls (line, character, limit), runs.start (wait), \
         tests.run (line, wait)"
    );
    // As the handler reads it.
    use webcyclone_control_api::changes::ChangesListInput;
    let error = parse::<ChangesListInput>("changes.list", json!({"limit": 0})).unwrap_err();
    assert_eq!(error.code, "control.invalid-params", "{error:?}");
    let read = parse::<ChangesListInput>("changes.list", json!({"limit": 1000})).unwrap();
    assert_eq!(read.count(), 1000);
}

/// The list of what does not answer yet names methods of the table, each once, by the steps 3 to 8 of the plan of
/// stage 6: the ones that make handlers.
#[test]
fn ag1_the_methods_that_wait_are_methods_of_the_table_by_their_steps() {
    let mut seen = BTreeSet::new();
    for waiting in NOT_YET {
        assert!((3..=8).contains(&waiting.step), "step {}", waiting.step);
        for name in waiting.methods {
            assert!(table::find(name).is_some(), "{name} is not in the table");
            assert!(seen.insert(*name), "{name} waits twice");
        }
    }
    let answering: Vec<&str> = table::answering().map(|method| method.name).collect();
    for name in &answering {
        assert!(!seen.contains(name), "{name}");
    }
    assert_eq!(seen.len() + answering.len(), table::all().count());
}

/// AG-1, AG-7: an example names the versions of this build — the one of the control API and the one of the contract of
/// plugins — by the names `Example::VERSIONS` replaces, never by a number that goes stale when the version grows.
#[test]
fn ag1_ag7_an_example_names_the_versions_of_this_build() {
    fn versions(value: &serde_json::Value, found: &mut Vec<(String, serde_json::Value)>) {
        match value {
            serde_json::Value::Object(map) => {
                for (key, value) in map {
                    if key == "api_version" || key == "contract_version" {
                        found.push((key.clone(), value.clone()));
                    }
                    versions(value, found);
                }
            }
            serde_json::Value::Array(items) => items.iter().for_each(|item| versions(item, found)),
            _ => {}
        }
    }
    let mut problems = Vec::new();
    let mut named = 0;
    for method in table::all() {
        let answer: serde_json::Value = serde_json::from_str(&method.example.answer()).unwrap();
        let mut found = Vec::new();
        versions(&answer, &mut found);
        for (key, value) in found {
            named += 1;
            let expected = match key.as_str() {
                "api_version" => webcyclone_control_api::API_VERSION,
                _ => webcyclone_core::api::VERSION,
            };
            if value != expected {
                problems.push(format!(
                    "{}: {key} is {value}, the build has {expected}",
                    method.name
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
    assert!(named >= 2, "the example of app.info names both versions");
}

/// AG-1, AG-6 (docs/decisions/0107): `ctl` prints an answer as its object and a refusal as `{"error": …}`, so no
/// answer has a property `error` at its top — an agent, or a program, that reads the line would take the answer for a
/// refusal (the first shape of `tool-windows.content` had one for the error of the handler of the plugin).
#[test]
fn ag1_ag6_no_answer_has_error_at_its_top_where_ctl_prints_a_refusal() {
    for method in table::all() {
        let schema = method.output_schema();
        let properties = schema["properties"].as_object();
        assert!(
            properties.is_none_or(|properties| !properties.contains_key("error")),
            "{}: its answer has `error` at the top, which ctl prints for a refusal",
            method.name
        );
    }
}

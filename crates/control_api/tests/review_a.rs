//! Review A of stage 5 (step 10): what the schemas of the inputs promise an agent is what the server keeps
//! (`table::parse`, finding 1 of the station "Three faces").

use serde_json::Value;
use webcyclone_control_api::table::{self, parse};

/// The keywords of a schema that limit a value.
const LIMITING: [&str; 14] = [
    "minimum",
    "maximum",
    "exclusiveMinimum",
    "exclusiveMaximum",
    "multipleOf",
    "minLength",
    "maxLength",
    "pattern",
    "minItems",
    "maxItems",
    "uniqueItems",
    "minProperties",
    "maxProperties",
    "contains",
];

/// Every limiting keyword of a schema, with the path of the object that has it.
fn limits(value: &Value, at: &str, found: &mut Vec<(String, String)>) {
    match value {
        Value::Object(object) => {
            for (key, inner) in object {
                if LIMITING.contains(&key.as_str()) {
                    found.push((at.to_owned(), key.clone()));
                }
                limits(inner, &format!("{at}/{key}"), found);
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                limits(item, &format!("{at}/{index}"), found);
            }
        }
        _ => {}
    }
}

/// AG-6, AG-1 (review A): the server checks `minimum` and `maximum` of the parameters at the top of an input schema,
/// and nothing else of a schema. Every limiting keyword of every input schema is one of those: a new one elsewhere —
/// a `maxLength`, a `pattern`, a range of a field inside an object — would be a promise to the agent that no one
/// checks.
#[test]
fn ag6_ag1_review_a_every_limit_an_input_schema_names_is_one_the_server_checks() {
    for method in table::all() {
        let mut found = Vec::new();
        limits(&method.input_schema(), "", &mut found);
        for (at, key) in found {
            let checked = matches!(key.as_str(), "minimum" | "maximum")
                && at.starts_with("/properties/")
                && at.matches('/').count() == 2;
            assert!(
                checked,
                "{}: `{key}` at {at} of the input schema is not checked by table::parse",
                method.name
            );
        }
    }
}

/// Reads the parameters of the method with its own input type, as its handler does.
fn read(method: &str, params: Value) -> Result<(), webcyclone_core::api::errors::ApiError> {
    use webcyclone_control_api::{
        changes, code, diagnostics, notifications, plugins, runs, search, tool_windows, window,
    };
    match method {
        "changes.list" => parse::<changes::ChangesListInput>(method, params).map(drop),
        "diagnostics.list" => parse::<diagnostics::DiagnosticsListInput>(method, params).map(drop),
        "plugins.log" => parse::<plugins::PluginsLogInput>(method, params).map(drop),
        // The reads of what the person sees (docs/decisions/0107): their other parameters are required, given here.
        "tool-windows.content" => {
            let mut params = params;
            params["window"] = Value::from("acme.x.window");
            parse::<tool_windows::ToolWindowsContentInput>(method, params).map(drop)
        }
        "search.results" => {
            let mut params = params;
            params["source"] = Value::from("acme.x.source");
            params["text"] = Value::from("x");
            parse::<search::SearchResultsInput>(method, params).map(drop)
        }
        "notifications.list" => {
            parse::<notifications::NotificationsListInput>(method, params).map(drop)
        }
        // The place of a name: its line is required.
        "code.symbol" | "code.usages" | "code.calls" | "code.rename" => {
            let mut params = params;
            params["path"] = Value::from("a.ts");
            if params.get("line").is_none() {
                params["line"] = Value::from(0);
            }
            match method {
                "code.symbol" => parse::<code::CodeSymbolInput>(method, params).map(drop),
                "code.usages" => parse::<code::CodeUsagesInput>(method, params).map(drop),
                "code.rename" => {
                    params["to"] = Value::from("b");
                    parse::<code::CodeRenameInput>(method, params).map(drop)
                }
                _ => parse::<code::CodeCallsInput>(method, params).map(drop),
            }
        }
        "window.elements" => parse::<window::WindowElementsInput>(method, params).map(drop),
        "runs.start" => {
            let mut params = params;
            params["name"] = Value::from("dev");
            parse::<runs::RunsStartInput>(method, params).map(drop)
        }
        "tests.run" => parse::<runs::TestsRunInput>(method, params).map(drop),
        other => panic!("{other} has a range now: read it here with its input type"),
    }
}

/// AG-6, AG-1, REL-1 (review A): a number of a range written any way — a fraction, an exponent, a negative zero, a
/// number beyond any integer — is refused before a handler with the code of the parameters, or read as the very number
/// written: an agent never gets an answer for another number than the one it sent.
#[test]
fn ag6_ag1_rel1_review_a_a_number_written_any_way_is_refused_or_read_as_written() {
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
                continue;
            };
            ranges += 1;
            for written in [
                (least - 1).to_string(),
                (most + 1).to_string(),
                least.to_string(),
                most.to_string(),
                "-0".to_owned(),
                "-0.0".to_owned(),
                "0.5".to_owned(),
                "1.0".to_owned(),
                "1e0".to_owned(),
                "1E1".to_owned(),
                format!("{most}.5"),
                format!("{least}.0"),
                "18446744073709551616".to_owned(),
                "-9223372036854775809".to_owned(),
                "1e308".to_owned(),
            ] {
                let params: Value = serde_json::from_str(&format!("{{\"{name}\": {written}}}"))
                    .unwrap_or_else(|error| panic!("{written}: {error}"));
                let as_written = params[name.as_str()].as_u64().filter(|number| {
                    written.parse::<u64>().ok() == Some(*number)
                        && (least as u64..=most as u64).contains(number)
                });
                match read(method.name, params) {
                    Ok(()) => assert!(
                        as_written.is_some(),
                        "{} took `{name}` written {written}",
                        method.name
                    ),
                    Err(error) => assert_eq!(
                        error.code, "control.invalid-params",
                        "{} `{name}` = {written}: {error:?}",
                        method.name
                    ),
                }
            }
        }
    }
    assert_eq!(
        ranges, 23,
        "the ranges of the table now: read each in `read`"
    );
}

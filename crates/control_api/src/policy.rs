//! What an agent may not do, in one place for every face (AG-5). The socket, `ctl` and the bridge of MCP are all
//! clients of the socket: the server asks [`allow`] before every method, so a new face or a program of its own
//! passes here too. The refusals of `commands.execute` (`core::PERSON_ONLY_COMMANDS`, the answers of
//! confirmations, the clipboard) are added here by step 5.
//!
//! What is not in the table cannot be called at all, and the table cannot get a method that grants a permission,
//! trusts a project, turns on a plugin a person turned off, answers a question of a person, reads a secret or the
//! clipboard without it being seen. [`table_problems`] checks:
//!
//! 1. Every method names what it reads or what it changes from the closed lists `table::Source` and
//!    `table::Effect`. Neither has those things: a method that needs one cannot be described honestly, and a new
//!    variant of either is a decision of the owner (the test `ag5_the_closed_lists_are_the_ones_the_owner_allowed`
//!    names every variant and fails on a new one).
//! 2. The words of the method itself: neither the name nor any property of the input of a method that acts, nor the
//!    name or any property of the answer of a method that reads, speaks of those things.

use serde_json::Value;
use webcyclone_core::{ErrorCode, api::errors::ApiError};

use crate::table::{Kind, Method};

/// May this call run `method`? In `--safe-mode` only the methods that read (decision of the owner 0089).
pub fn allow(method: &Method, safe_mode: bool) -> Result<(), ApiError> {
    if safe_mode && !method.kind.is_read() {
        return Err(ErrorCode::ControlSafeMode.error(
            format!("method {}", method.name),
            "WebCyclone runs with --safe-mode: the control API only reads",
            "a method that reads",
            "ask the person to start WebCyclone without --safe-mode",
        ));
    }
    Ok(())
}

/// Words of what an agent never does through the API (AG-5): in the name or the input of a method that acts.
const CLOSED_ACTS: [&str; 12] = [
    "permission",
    "grant",
    "revoke",
    "trust",
    "enable",
    "disable",
    "secret",
    "clipboard",
    "confirm",
    "answer",
    "password",
    "token",
];

/// Words of what an agent never reads: in the name or the answer of a method that reads.
const CLOSED_READS: [&str; 4] = ["secret", "clipboard", "password", "token"];

/// What is wrong in `methods` for AG-5: one line per problem, empty when nothing.
pub fn table_problems<'a>(methods: impl IntoIterator<Item = &'a Method>) -> Vec<String> {
    let mut problems = Vec::new();
    for method in methods {
        let name = method.name;
        let (words, schema, part): (&[&str], Value, &str) = match method.kind {
            Kind::Read(sources) => {
                if sources.is_empty() {
                    problems.push(format!("{name}: reads, and names nothing it reads"));
                }
                (&CLOSED_READS, method.output_schema(), "answer")
            }
            Kind::Act(effects) => {
                if effects.is_empty() {
                    problems.push(format!("{name}: acts, and names nothing it changes"));
                }
                (&CLOSED_ACTS, method.input_schema(), "input")
            }
        };
        let mut said = vec![("name".to_owned(), name.to_owned())];
        properties(&schema, part, &mut said);
        for (place, word) in said {
            let lower = word.to_lowercase();
            if let Some(closed) = words.iter().find(|closed| lower.contains(*closed)) {
                problems.push(format!(
                    "{name}: {place} `{word}` speaks of `{closed}`, which is closed to an agent (AG-5)"
                ));
            }
        }
    }
    problems
}

/// The names of the properties of a schema, at every depth, with where they are.
fn properties(schema: &Value, at: &str, found: &mut Vec<(String, String)>) {
    match schema {
        Value::Object(object) => {
            if let Some(Value::Object(named)) = object.get("properties") {
                for (key, value) in named {
                    let place = format!("{at}.{key}");
                    found.push((format!("property {place}"), key.clone()));
                    properties(value, &place, found);
                }
            }
            for (key, value) in object {
                if key != "properties" {
                    properties(value, at, found);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                properties(item, at, found);
            }
        }
        _ => {}
    }
}

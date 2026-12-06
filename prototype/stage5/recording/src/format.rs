//! The file of a recording: JSON that a person and an agent read and edit (AG-9). The keys in a fixed order, a
//! call into the plugin over several lines, each call of a service on one line: a diff of two recordings shows
//! the calls that changed.

use serde_json::Value;

/// The text of `recordings/<name>.json`.
pub fn write(recording: &Value) -> String {
    let mut text = String::from("{\n");
    let Value::Object(map) = recording else {
        return recording.to_string();
    };
    let mut first = true;
    for (key, value) in map {
        if !first {
            text.push_str(",\n");
        }
        first = false;
        text.push_str(&format!("  {}: ", Value::String(key.clone())));
        match (key.as_str(), value) {
            ("calls", Value::Array(calls)) => {
                text.push_str("[\n");
                for (index, call) in calls.iter().enumerate() {
                    write_call(call, &mut text);
                    text.push_str(if index + 1 < calls.len() { ",\n" } else { "\n" });
                }
                text.push_str("  ]");
            }
            _ => text.push_str(&value.to_string()),
        }
    }
    text.push_str("\n}\n");
    text
}

fn write_call(call: &Value, text: &mut String) {
    let Value::Object(map) = call else {
        text.push_str(&format!("    {call}"));
        return;
    };
    text.push_str("    {\n");
    let entries: Vec<_> = map.iter().collect();
    for (index, (key, value)) in entries.iter().enumerate() {
        text.push_str(&format!("      {}: ", Value::String((*key).clone())));
        match (key.as_str(), value) {
            ("host", Value::Array(hosts)) if !hosts.is_empty() => {
                text.push_str("[\n");
                for (at, host) in hosts.iter().enumerate() {
                    text.push_str(&format!("        {host}"));
                    text.push_str(if at + 1 < hosts.len() { ",\n" } else { "\n" });
                }
                text.push_str("      ]");
            }
            _ => text.push_str(&value.to_string()),
        }
        text.push_str(if index + 1 < entries.len() { ",\n" } else { "\n" });
    }
    text.push_str("    }");
}

/// Reads a recording back; the error says where it is not JSON.
pub fn read(text: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|error| format!("line {}, column {}: {error}", error.line(), error.column()))
}

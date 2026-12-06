//! Review B of stage 5 (the documentation and the API through the eyes of an agent without the sources,
//! docs/plans/stage-5/review-b.md): what the review found that a test can say. Each test fails now and is ignored
//! with the finding; the station that mends it removes the `ignore`.

use std::path::{Path, PathBuf};

use serde_json::Value;
use webcyclone_control_api::{documentation, table};

fn repository() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    dir.ancestors()
        .nth(2)
        .expect("crates/control_api is two levels down")
        .to_owned()
}

/// AG-1, AG-2 (review B): a method of a project takes `project` (methods.md, "Projects"), and the schema of its input
/// — what `--help` of `ctl`, the tool of MCP and methods.md show — says so. A method whose own input is empty shows
/// "No parameters." with `additionalProperties: false`, though the server takes `project`: a client of MCP that
/// checks its arguments against the schema cannot name the project when two are open.
#[test]
#[ignore = "review B: documents.list and plugins.list take `project`, their input schemas do not name it"]
fn ag1_ag2_the_schema_of_every_method_of_a_project_names_project() {
    let missing: Vec<&str> = table::answering()
        .filter(|method| method.is_project())
        .filter(|method| method.input_schema()["properties"].get("project").is_none())
        .map(|method| method.name)
        .collect();
    assert!(
        missing.is_empty(),
        "methods of a project whose input schema has no `project`: {missing:?} — an agent reads the schema and \
         cannot name the project (Method::input_schema adds it only where the input has `properties`)"
    );
}

/// The places of `needle` in `text`: the line, from 1, and the line itself.
fn lines_with(text: &str, found: impl Fn(&str) -> bool) -> Vec<(usize, &str)> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| found(line))
        .map(|(number, line)| (number + 1, line.trim()))
        .collect()
}

/// `(AG-6)`, `(PL-21)`, `(UI-5, …)`: an id of a requirement of the specification in parentheses.
fn has_requirement_id(line: &str) -> bool {
    line.match_indices('(').any(|(at, _)| {
        let rest = &line[at + 1..];
        let letters: String = rest.chars().take_while(char::is_ascii_uppercase).collect();
        (2..=4).contains(&letters.len())
            && rest[letters.len()..].starts_with('-')
            && rest[letters.len() + 1..].starts_with(|c: char| c.is_ascii_digit())
    })
}

/// What an agent that has only the documentation and the API cannot follow: ids of requirements, "the guide",
/// paths of the repository of WebCyclone.
fn unseen(line: &str) -> bool {
    has_requirement_id(line)
        || line.contains("listed in the guide")
        || line.contains("plugin-sdk/")
        || line.contains("crates/")
        || line.contains("GUIDE.md")
        || line.contains("docs/decisions")
}

/// AG-7 (review B): a page of `docs/agent` and the files `plugins.create` writes name nothing the reader cannot see:
/// the ids of requirements (`(AG-6)` on 27 pages, `(PL-9)`, `(PL-21)`, `(UI-5)`, `(QA-4)`), "the codes of the core are
/// listed in the guide" (there is no guide for the reader: it is errors.md), and paths of the repository in the
/// comment of the template's `plugin.toml` (`plugin-sdk/README.md`, `crates/plugin_api/GUIDE.md`), which is the first
/// file an agent reads after `plugins.create`.
#[test]
#[ignore = "review B: pages name requirement ids and \"the guide\"; the template names paths of the repository"]
fn ag7_the_documentation_and_the_template_name_nothing_the_reader_cannot_see() {
    let mut found = Vec::new();
    for (path, text) in documentation::files() {
        if !path.ends_with(".md") {
            continue;
        }
        for (line, words) in lines_with(text, unseen) {
            found.push(format!("docs/agent/{path}:{line}: {words}"));
        }
    }
    let template = repository().join("plugin-sdk/template");
    for file in ["plugin.toml", "src/main.ts", "strings/en.toml"] {
        let text = std::fs::read_to_string(template.join(file)).unwrap_or_default();
        for (line, words) in lines_with(&text, unseen) {
            found.push(format!("plugin-sdk/template/{file}:{line}: {words}"));
        }
    }
    assert!(
        found.is_empty(),
        "{} lines name what an agent without the sources cannot see, the first ones:\n{}",
        found.len(),
        found
            .iter()
            .take(12)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// AG-7 (review B): the table of the work cycle of the overview names the parameters a method needs. "`changes.commit`
/// with `plugin`" sends a reader of the overview to a refusal (`control.invalid-params: missing field message`); the
/// readers of the review took `message` from the schema of the tool of MCP instead.
#[test]
#[ignore = "review B: the work cycle of README.md says `changes.commit` with `plugin`; `message` is required"]
fn ag7_the_work_cycle_of_the_overview_names_the_required_parameters() {
    let overview = documentation::files()
        .find(|(path, _)| *path == "README.md")
        .map(|(_, text)| text)
        .expect("README.md");
    let mut wrong = Vec::new();
    for (number, line) in overview.lines().enumerate() {
        // | Step | `method` with `a` and `b` | …
        let Some(cell) = line.split('|').nth(2) else {
            continue;
        };
        let Some((method, named)) = cell.trim().split_once(" with ") else {
            continue;
        };
        let Some(method) = table::find(method.trim().trim_matches('`')) else {
            continue;
        };
        // What follows "then" is the next call.
        let named = named.split(" then ").next().unwrap_or(named);
        if named.contains(" or ") {
            continue;
        }
        // Named in code (`plugin`) or in words ("with its command").
        let schema = method.input_schema();
        let required = schema["required"].as_array().cloned().unwrap_or_default();
        for parameter in required.iter().filter_map(Value::as_str) {
            if !named.contains(parameter) {
                wrong.push(format!(
                    "README.md:{}: `{}` with {} — `{parameter}` is required",
                    number + 1,
                    method.name,
                    named.trim()
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

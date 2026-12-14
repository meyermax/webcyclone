//! The pages of the extension points (AG-7): `docs/agent/points/<point>.md` made of the answer of `contract.get`, so
//! that the page and the data say the same, and the index `docs/agent/points/README.md`. In English, for an agent that
//! reads one page alone: each page says what the point is, how a plugin writes it and shows a whole working plugin.
//! The words around the data are the frame of the page; what is about a point is data.

use std::fmt::Write as _;

use webcyclone_core::{
    ErrorCode,
    api::{
        VERSION,
        points::{API_ERROR, BUILT_IN_ONLY, NAMES, POINTS},
    },
};

use crate::contract::{Point, PointKind};

/// A value of JSON whose objects keep the order of their keys whatever the features of `serde_json` in the build:
/// the keys of a table in the order of the WIT file, the same page in every build.
#[derive(Clone, Debug, PartialEq)]
enum Value {
    Null,
    Bool(bool),
    Number(String),
    String(String),
    Array(Vec<Value>),
    Object(Vec<(String, Value)>),
}

impl Value {
    fn parse(text: &str) -> Self {
        serde_json::from_str(text).unwrap_or(Self::Null)
    }

    fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Self::Object(entries) => entries
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(text) => Some(text),
            _ => None,
        }
    }
}

impl<'de> serde::Deserialize<'de> for Value {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Value;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("JSON")
            }
            fn visit_unit<E>(self) -> Result<Value, E> {
                Ok(Value::Null)
            }
            fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
                Ok(Value::Bool(value))
            }
            fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
                Ok(Value::Number(value.to_string()))
            }
            fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
                Ok(Value::Number(value.to_string()))
            }
            fn visit_f64<E>(self, value: f64) -> Result<Value, E> {
                Ok(Value::Number(value.to_string()))
            }
            fn visit_str<E>(self, value: &str) -> Result<Value, E> {
                Ok(Value::String(value.to_owned()))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Value, A::Error> {
                let mut items = Vec::new();
                while let Some(item) = seq.next_element()? {
                    items.push(item);
                }
                Ok(Value::Array(items))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Value, A::Error> {
                let mut entries = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    entries.push(entry);
                }
                Ok(Value::Object(entries))
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

/// The folder of the pages, from the root of the repository.
pub const PAGES: &str = "docs/agent/points";
/// The index of the points.
pub const INDEX: &str = "docs/agent/points/README.md";
/// The folder of the examples: a folder of a plugin per point.
pub const EXAMPLES: &str = "docs/agent/examples";

const GENERATED: &str = "<!-- Generated from the contract of plugins; do not edit. -->";

/// What a person answers and an agent cannot.
const PERMISSIONS: &str = "A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a \
     person answers, the plugin is not loaded: `plugins.list` of the control API gives it `\"state\": \
     \"waits-for-permissions\"` and `\"asking\": true`. A call without the permission throws \
     `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.";

fn kind_name(kind: PointKind) -> &'static str {
    match kind {
        PointKind::Contribution => "contribution",
        PointKind::Handler => "handler",
        PointKind::Service => "service",
    }
}

/// For a contribution whose example has code: the handlers that code implements, with their declarations, so that
/// the page of the contribution stands alone (review B of stage 5): the reader of `[[document-listener]]` sees the
/// type of the event it gets without the page of `document-handler`.
fn handlers_of(point: &Point, out: &mut String) {
    let code: String = point
        .example
        .files
        .iter()
        .filter(|file| file.path.ends_with(".ts"))
        .map(|file| file.text.as_str())
        .collect();
    let handlers = super::names()
        .filter_map(|name| super::get(name).ok())
        .filter(|other| other.kind == PointKind::Handler)
        // The handler the contribution is for — named in its text or by its name, or the one its example implements
        // besides the handler of commands, which many examples use to show what they do.
        .filter(|other| {
            let script = other.script.as_deref().unwrap_or_default();
            let implemented = !script.is_empty() && code.contains(&format!("{script}:"));
            point.text.contains(&format!("`{}", other.name))
                || other.name == format!("{}-handler", point.name)
                || (implemented && other.name != "command-handler")
        });
    for handler in handlers {
        let script = handler.script.as_deref().unwrap_or_default();
        let _ = writeln!(
            out,
            "## Its handler: `{script}`\n\nThe code of the plugin implements `{script}` of its default export, the \
             handler [`{}`]({}.md); these are its functions and types, from `webcyclone.d.ts`.\n",
            handler.name, handler.name
        );
        let _ = writeln!(out, "```ts");
        for function in &handler.functions {
            let _ = writeln!(out, "{}\n", function.declaration);
        }
        for declared in &handler.types {
            let _ = writeln!(out, "{}\n", declared.declaration);
        }
        while out.ends_with("\n\n") {
            out.pop();
        }
        let _ = writeln!(out, "```\n");
    }
}

/// The page of a point.
/// How an agent sees what a point shows the person, by the name of the point: a method of the control API that reads
/// it (docs/decisions/0107). A point without a row shows nothing an agent reads this way.
pub const CHECKED_BY: [(&str, &str); 12] = [
    (
        "tool-window",
        "**Check it:** `tool-windows.content` of the control API reads what the window shows the person.",
    ),
    (
        "tool-window-handler",
        "**Check it:** `tool-windows.content` of the control API asks these functions as the window does and answers what it would draw.",
    ),
    (
        "tool-windows",
        "**Check it:** `tool-windows.content` of the control API reads what the window shows after `refresh`, `select` and `show`.",
    ),
    (
        "search-source",
        "**Check it:** `search.results` of the control API asks the source as Search Everywhere does and answers its results, with what each opens.",
    ),
    (
        "search-handler",
        "**Check it:** `search.results` of the control API calls `search` as Search Everywhere does and answers what it added.",
    ),
    (
        "search",
        "**Check it:** `search.results` of the control API answers the results `add` gave, in the order the palette shows them.",
    ),
    (
        "notification",
        "**Check it:** `notifications.list` of the control API reads what the person was shown, whether it is still on the screen, and its buttons.",
    ),
    (
        "notifications",
        "**Check it:** `notifications.list` of the control API reads what `show` showed the person and whether `hide` took it away.",
    ),
    (
        "status-item",
        "**Check it:** `status-bar.items` of the control API reads what the item shows, also its `initial` status before the code runs.",
    ),
    (
        "status-bar",
        "**Check it:** `status-bar.items` of the control API reads what `update` gave, and whether the item is visible.",
    ),
    (
        "command",
        "**Check it:** `commands.execute` of the control API runs the command; what it showed, `notifications.list`, `status-bar.items` and `tool-windows.content` read.",
    ),
    (
        "command-handler",
        "**Check it:** `commands.execute` of the control API runs the command; `plugins.log` reads what it wrote, `notifications.list` what it showed.",
    ),
];

/// The line of [`CHECKED_BY`] of a point.
pub fn checked_by(point: &str) -> Option<&'static str> {
    CHECKED_BY
        .iter()
        .find(|(name, _)| *name == point)
        .map(|(_, check)| *check)
}

pub fn page(point: &Point) -> String {
    let mut out = String::new();
    let kind = kind_name(point.kind);
    let _ = writeln!(out, "# `{}`: {kind}\n", point.name);
    let how = match point.kind {
        PointKind::Contribution => format!(
            "A contribution: an array of tables `[[{}]]` in the `plugin.toml` of a plugin, one table per entry. \
             What a person sees of it the core draws; code of the plugin runs only where a handler is named below.",
            point.name
        ),
        PointKind::Handler => format!(
            "A handler: the code of the plugin implements it as `{}` of its default export, and the core calls it.",
            point.script.as_deref().unwrap_or_default()
        ),
        PointKind::Service => format!(
            "A service: the code of the plugin calls it as `{}` of the module `webcyclone:plugin`.",
            point.script.as_deref().unwrap_or_default()
        ),
    };
    let _ = writeln!(out, "{how} Contract {VERSION}. {GENERATED}\n");

    let _ = writeln!(out, "## What it is\n\n{}\n", point.text);
    if let Some(check) = checked_by(&point.name) {
        let _ = writeln!(out, "{check}\n");
    }

    if let Some(manifest) = &point.manifest {
        let _ = writeln!(out, "## `[[{}]]` in `plugin.toml`\n", manifest.table);
        let _ = writeln!(
            out,
            "The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a \
             person reads is a key of `strings/en.toml` (`title-key = \"commands.hello\"` is `[commands]` with \
             `hello = \"…\"`), never the text itself.\n"
        );
        // The schema as the generator wrote it, with the keys in the order of the WIT file: the one of the answer
        // has the order of the build of `serde_json`.
        let written = POINTS.iter().find(|data| data.name == point.name);
        let written = written
            .and_then(|data| data.table)
            .map(|table| table.schema);
        let schema = Value::parse(written.unwrap_or_default());
        fields(&schema, 0, &mut out);
        out.push('\n');
        let _ = writeln!(
            out,
            "The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the \
             end of this page.\n"
        );
    }

    if !point.functions.is_empty() {
        let _ = writeln!(out, "## In the code\n");
        let _ = writeln!(out, "```ts\n{}```\n", skeleton(point));
        if point.kind == PointKind::Handler {
            let _ = writeln!(
                out,
                "A method may return its value or a promise of it. It ends with an error when it throws: an \
                 `ApiError` it makes, or anything else as `plugin.exception` with the place in the source. A method \
                 the plugin does not have is `plugin.missing-handler` when the core needs it.\n"
            );
        }
        let _ = writeln!(out, "## Functions\n");
        for function in &point.functions {
            let qualified = match point.kind {
                PointKind::Service => format!(
                    "{}.{}",
                    point.script.as_deref().unwrap_or_default(),
                    function.name
                ),
                _ => function.name.clone(),
            };
            let _ = writeln!(out, "### `{qualified}`\n");
            let _ = writeln!(out, "```ts\n{}\n```\n", function.declaration);
            let _ = writeln!(out, "{}\n", function.text);
            let mut facts = Vec::new();
            if point.kind == PointKind::Service {
                facts.push(match &function.permission {
                    Some(permission) => {
                        format!("Permission: `{permission}` in `[permissions]` of `plugin.toml`.")
                    }
                    None => "Permission: none.".to_owned(),
                });
                if let Some(rule) = &function.rule {
                    facts.push(format!("Rule: {rule}."));
                }
                facts.push(match function.throws {
                    true => "Throws `ApiError` when it fails.".to_owned(),
                    false => "Does not throw.".to_owned(),
                });
                // What does not throw cannot end with `permissions.not-granted` (review B of stage 5).
                if !function.throws && function.permission.is_some() {
                    facts.push(
                        "Without the permission: no error — the files the plugin may not read are left out, as if \
                         they were not open (`undefined`, an empty list)."
                            .to_owned(),
                    );
                }
            }
            let not_granted = ErrorCode::PermissionsNotGranted.as_str();
            let errors = function.errors.iter().filter(|code| {
                point.kind != PointKind::Service || function.throws || code.as_str() != not_granted
            });
            let codes: Vec<String> = errors.map(|code| format!("`{code}`")).collect();
            if !codes.is_empty() {
                facts.push(format!("Errors: {}.", codes.join(", ")));
            }
            if !facts.is_empty() {
                for fact in facts {
                    let _ = writeln!(out, "- {fact}");
                }
                out.push('\n');
            }
        }
        let asks = point
            .functions
            .iter()
            .any(|function| function.permission.is_some());
        if asks {
            let _ = writeln!(out, "{PERMISSIONS}\n");
        }
    }

    if !point.types.is_empty() || point.functions.iter().any(|function| function.throws) {
        let _ = writeln!(out, "## Types\n");
        let _ = writeln!(
            out,
            "From `webcyclone.d.ts` of the SDK, in the module `webcyclone:plugin`: import a type with \
             `import {{ type Name }} from \"webcyclone:plugin\";`. {NAMES}\n"
        );
        let _ = writeln!(out, "```ts");
        for declared in &point.types {
            let _ = writeln!(out, "{}\n", declared.declaration);
        }
        if point.functions.iter().any(|function| function.throws)
            || point.kind == PointKind::Handler
        {
            let _ = writeln!(out, "{API_ERROR}\n");
        }
        // One empty line before the end of the block is one too many.
        while out.ends_with("\n\n") {
            out.pop();
        }
        let _ = writeln!(out, "```\n");
    }

    if point.kind == PointKind::Contribution {
        handlers_of(point, &mut out);
    }

    if !point.errors.is_empty() {
        let codes: Vec<String> = point
            .errors
            .iter()
            .map(|code| format!("`{code}`"))
            .collect();
        let _ = writeln!(
            out,
            "## Errors\n\nWhat the text names: {}. What each code means: [errors](../errors.md).\n",
            codes.join(", ")
        );
    }

    let example = &point.example;
    let _ = writeln!(out, "## Example\n");
    let _ = writeln!(
        out,
        "The smallest plugin that uses `{}` and does something a person sees: every file of its folder, \
         [`examples/{}`](../examples/{}/). A plugin is a folder named by its id, here `{}`, among the plugins of \
         WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say \
         what it does and how to see it.\n",
        point.name, point.name, point.name, example.id
    );
    for file in &example.files {
        let language = match file.path.rsplit_once('.').map(|(_, extension)| extension) {
            Some("toml") => "toml",
            Some("ts") => "ts",
            Some("json") => "json",
            _ => "text",
        };
        let fence = if file.text.contains("```") {
            "````"
        } else {
            "```"
        };
        let text = file.text.trim_end_matches('\n');
        let _ = writeln!(
            out,
            "### `{}`\n\n{fence}{language}\n{text}\n{fence}\n",
            file.path
        );
    }
    let asks = example
        .files
        .iter()
        .any(|file| file.path == "plugin.toml" && file.text.contains("[permissions]"));
    if asks {
        let _ = writeln!(out, "{PERMISSIONS}\n");
    }
    if let Some(written) = POINTS
        .iter()
        .find(|data| data.name == point.name)
        .and_then(|data| data.table)
    {
        let _ = writeln!(
            out,
            "## JSON Schema of an entry of `[[{}]]`\n\n```json\n{}\n```\n",
            written.name, written.schema
        );
    }
    while out.ends_with("\n\n") {
        out.pop();
    }
    out
}

/// What the default export or the imports of a plugin look like for this point.
fn skeleton(point: &Point) -> String {
    let script = point.script.as_deref().unwrap_or_default();
    let mut out = String::new();
    match point.kind {
        PointKind::Handler => {
            let _ = writeln!(
                out,
                "import {{ type Plugin }} from \"webcyclone:plugin\";\n"
            );
            let _ = writeln!(out, "export default {{\n  {script}: {{");
            for function in &point.functions {
                let parameters = parameters(&function.declaration);
                let _ = writeln!(
                    out,
                    "    async {}({parameters}) {{\n      // …\n    }},",
                    function.name
                );
            }
            let _ = writeln!(out, "  }},\n}} satisfies Plugin;");
        }
        _ => {
            let _ = writeln!(out, "import {{ {script} }} from \"webcyclone:plugin\";\n");
            for function in &point.functions {
                let parameters = parameters(&function.declaration);
                let wait = if function.declaration.contains("): Promise<") {
                    "await "
                } else {
                    ""
                };
                let _ = writeln!(out, "{wait}{script}.{}({parameters});", function.name);
            }
        }
    }
    out
}

/// The names of the parameters of a declaration: `run(command: string, args: readonly Argument[])` gives
/// `command, args`.
fn parameters(declaration: &str) -> String {
    let Some(open) = declaration.find('(') else {
        return String::new();
    };
    let mut depth = 0;
    let mut names = Vec::new();
    let mut name = String::new();
    let mut in_name = true;
    for c in declaration[open + 1..].chars() {
        match c {
            '(' | '<' | '{' | '[' => depth += 1,
            ')' if depth == 0 => break,
            ')' | '>' | '}' | ']' => depth -= 1,
            ':' if depth == 0 && in_name => in_name = false,
            ',' if depth == 0 => {
                names.push(std::mem::take(&mut name));
                in_name = true;
            }
            c if in_name && !c.is_whitespace() => name.push(c),
            _ => {}
        }
    }
    if !name.is_empty() {
        names.push(name);
    }
    names
        .into_iter()
        .map(|name| name.trim_end_matches('?').to_owned())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The keys of a table of `plugin.toml`, as a list: the key, its value, whether it is required, what it is; the
/// keys of a table inside under it.
fn fields(schema: &Value, depth: usize, out: &mut String) {
    let indent = "  ".repeat(depth);
    let required: Vec<&str> = match schema.get("required") {
        Some(Value::Array(keys)) => keys.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    let Some(Value::Object(properties)) = schema.get("properties") else {
        return;
    };
    for (key, value) in properties {
        let needed = if required.contains(&key.as_str()) {
            ", required"
        } else {
            ""
        };
        let _ = write!(out, "{indent}- `{key}` ({}{needed})", value_of(value));
        describe(value, depth, out);
        nested(value, depth + 1, out);
    }
}

/// The description of a value after its key: the first paragraph on its line, the others under it.
fn describe(value: &Value, depth: usize, out: &mut String) {
    let text = value
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let mut paragraphs = text.split("\n\n");
    match paragraphs.next() {
        Some(first) if !first.is_empty() => {
            let _ = writeln!(out, ": {}", indented(first, depth + 1));
        }
        _ => out.push('\n'),
    }
    let inner = "  ".repeat(depth + 1);
    for paragraph in paragraphs {
        let _ = writeln!(out, "\n{inner}{}", indented(paragraph, depth + 1));
    }
}

/// The lines of a paragraph after its first one, indented to stay in their item.
fn indented(text: &str, depth: usize) -> String {
    let inner = "  ".repeat(depth);
    text.lines()
        .enumerate()
        .map(|(index, line)| match index {
            0 => line.to_owned(),
            _ => format!("{inner}{line}"),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The tables inside a value: of a table, of the items of an array, of the cases of a variant.
fn nested(value: &Value, depth: usize, out: &mut String) {
    if value.get("properties").is_some() {
        fields(value, depth, out);
        return;
    }
    if let Some(items) = value.get("items")
        && value.get("type").and_then(Value::as_str) == Some("array")
    {
        nested(items, depth, out);
        return;
    }
    let Some(Value::Array(cases)) = value.get("oneOf") else {
        return;
    };
    let indent = "  ".repeat(depth);
    for case in cases {
        let Some(Value::Object(properties)) = case.get("properties") else {
            continue;
        };
        for (key, payload) in properties {
            let _ = write!(out, "{indent}- `{key} = …` ({})", value_of(payload));
            let mut described = payload.clone();
            if let (Some(text), Value::Object(entries)) = (case.get("description"), &mut described)
            {
                entries.retain(|(name, _)| name != "description");
                entries.insert(0, ("description".to_owned(), text.clone()));
            }
            describe(&described, depth, out);
            nested(payload, depth + 1, out);
        }
    }
}

/// What a value of `plugin.toml` is, in words.
fn value_of(value: &Value) -> String {
    if let Some(Value::Array(cases)) = value.get("oneOf") {
        let cases: Vec<String> = cases
            .iter()
            .map(|case| match case.get("const") {
                Some(Value::String(name)) => format!("`\"{name}\"`"),
                _ => match case.get("properties") {
                    Some(Value::Object(properties)) => {
                        let key = properties
                            .first()
                            .map(|(key, _)| key.as_str())
                            .unwrap_or_default();
                        format!("`{{ {key} = … }}`")
                    }
                    _ => "a value".to_owned(),
                },
            })
            .collect();
        return format!("one of {}", cases.join(", "));
    }
    if let Some(Value::Array(names)) = value.get("enum") {
        let names: Vec<String> = names
            .iter()
            .filter_map(Value::as_str)
            .map(|name| format!("`\"{name}\"`"))
            .collect();
        return format!("one of {}", names.join(", "));
    }
    match value.get("type") {
        Some(Value::String(kind)) => match kind.as_str() {
            "array" => match value.get("items") {
                Some(items) => match value_of(items).as_str() {
                    "table" => "array of tables".to_owned(),
                    item => format!("array of: {item}"),
                },
                None => "array".to_owned(),
            },
            "object" => "table".to_owned(),
            other => other.to_owned(),
        },
        Some(Value::Array(_)) => {
            "the value of its kind: string, integer, number, boolean or array of strings".to_owned()
        }
        _ => "a value".to_owned(),
    }
}

/// The index of the points: what each is, of which kind, and its example.
pub fn index(points: &[Point]) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Extension points of the contract {VERSION}\n");
    let _ = writeln!(
        out,
        "What a plugin of WebCyclone can use, a page each. {GENERATED} The same data comes from the control API: \
         `contract.list` and `contract.get`.\n"
    );
    let _ = writeln!(
        out,
        "A plugin uses three kinds of points. A **contribution** is an array of tables in its `plugin.toml` that \
         declares something: a command, a window, a setting. A **handler** is what its code exports and the core \
         calls: the command runs, the window asks for its content. A **service** is what its code imports from \
         `webcyclone:plugin` and calls: show a notification, read a document. A command is all three: \
         [`command`](command.md), [`command-handler`](command-handler.md), [`commands`](commands.md).\n"
    );
    let _ = writeln!(out, "{NAMES}\n");
    let _ = writeln!(out, "| Point | Kind | What it is | Example |");
    let _ = writeln!(out, "| --- | --- | --- | --- |");
    for point in points {
        let _ = writeln!(
            out,
            "| [`{0}`]({0}.md) | {1} | {2} | [`{3}`](../examples/{0}/) |",
            point.name,
            kind_name(point.kind),
            point.summary.replace('|', "\\|"),
            point.example.id,
        );
    }
    let closed: Vec<String> = BUILT_IN_ONLY
        .iter()
        .map(|name| format!("`{name}`"))
        .collect();
    let _ = writeln!(
        out,
        "\nOnly the plugins built into WebCyclone use the other points of the contract: {}. A plugin that declares \
         or calls one is refused (`contribution.trust`, `permissions.not-granted`).",
        closed.join(", ")
    );
    debug_assert_eq!(points.len(), POINTS.len());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ag7_the_parameters_of_a_declaration_are_its_names() {
        assert_eq!(
            parameters("run(command: string, args: readonly Argument[]): Promise<void> | void;"),
            "command, args"
        );
        assert_eq!(
            parameters(
                "tableRows?(window: string, sort: TableSort | undefined, first: number): X;"
            ),
            "window, sort, first"
        );
        assert_eq!(parameters("openDocuments(): Document[];"), "");
    }

    #[test]
    fn ag7_a_value_of_plugin_toml_is_said_in_words() {
        let value =
            Value::parse(r#"{"type": "array", "items": {"type": "object", "properties": {}}}"#);
        assert_eq!(value_of(&value), "array of tables");
        let value = Value::parse(
            r#"{"oneOf": [{"const": "tree"}, {"type": "object", "properties": {"table": {}}}]}"#,
        );
        assert_eq!(value_of(&value), "one of `\"tree\"`, `{ table = … }`");
        let value = Value::parse(
            r#"{"properties": {"z": {"type": "string"}, "a": {"type": "boolean"}}, "required": ["z"]}"#,
        );
        let mut out = String::new();
        fields(&value, 0, &mut out);
        assert_eq!(
            out, "- `z` (string, required)\n- `a` (boolean)\n",
            "the order of the schema"
        );
    }
}

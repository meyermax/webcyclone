//! The places, the kinds and the texts of `tsserver` in the words of the protocol of language servers. A place there is counted
//! from one, in the same UTF-16 units.

use serde_json::{Value, json};

use crate::uri;

/// `{line, offset}` as a position.
pub(super) fn position(place: &Value) -> Option<Value> {
    let from_zero = |number: &Value| number.as_u64()?.checked_sub(1);
    let (line, character) = (from_zero(&place["line"])?, from_zero(&place["offset"])?);
    Some(json!({"line": line, "character": character}))
}

/// `{start, end}` as a range.
pub(super) fn range(span: &Value) -> Option<Value> {
    let (start, end) = (position(&span["start"])?, position(&span["end"])?);
    Some(json!({"start": start, "end": end}))
}

/// The arguments of a question about a place of a file.
pub(super) fn at(file: &str, position: &Value) -> Option<Value> {
    let from_one = |number: &Value| Some(number.as_u64()? + 1);
    let (line, offset) = (
        from_one(&position["line"])?,
        from_one(&position["character"])?,
    );
    Some(json!({"file": file, "line": line, "offset": offset}))
}

/// The same of a part of it.
pub(super) fn part(file: &str, range: &Value) -> Option<Value> {
    let (start, end) = (at(file, &range["start"])?, at(file, &range["end"])?);
    Some(json!({
        "file": file,
        "startLine": start["line"], "startOffset": start["offset"],
        "endLine": end["line"], "endOffset": end["offset"],
    }))
}

/// A place in a file.
pub(super) fn location(span: &Value) -> Option<Value> {
    let uri = uri::from_path(span["file"].as_str()?);
    Some(json!({"uri": uri, "range": range(span)?}))
}

/// A declaration: the place of its name and, when it is known, the whole of it.
pub(super) fn link(span: &Value) -> Option<Value> {
    let name = range(span)?;
    let whole = json!({"start": span["contextStart"], "end": span["contextEnd"]});
    let whole = range(&whole).unwrap_or_else(|| name.clone());
    Some(json!({
        "targetUri": uri::from_path(span["file"].as_str()?),
        "targetRange": whole,
        "targetSelectionRange": name,
    }))
}

/// `CodeEdit`.
pub(super) fn edit(edit: &Value) -> Option<Value> {
    Some(json!({"range": range(edit)?, "newText": edit["newText"].as_str()?}))
}

/// `FileCodeEdits` of several files; `None`: a file would be created — its only place is the line zero —, which the client
/// does not do for a server.
pub(super) fn edits(changes: &Value) -> Option<Value> {
    let mut files = serde_json::Map::new();
    for file in changes.as_array()? {
        let name = uri::from_path(file["fileName"].as_str()?);
        let edits = file["textChanges"].as_array()?.iter().map(edit);
        let edits: Vec<Value> = edits.collect::<Option<_>>()?;
        if !edits.is_empty() {
            files.insert(name, edits.into());
        }
    }
    Some(json!({"changes": files}))
}

/// `SymbolDisplayPart[]`, or the text of them.
pub(super) fn text(parts: &Value) -> String {
    match parts {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| part["text"].as_str())
            .collect(),
        _ => String::new(),
    }
}

/// The comment of a declaration with its tags, as Markdown.
pub(super) fn documentation(of: &Value) -> Option<Value> {
    let mut paragraphs = vec![text(&of["documentation"])];
    for tag in of["tags"].as_array().into_iter().flatten() {
        let name = tag["name"].as_str().unwrap_or_default();
        let said = text(&tag["text"]);
        let said = said.trim();
        paragraphs.push(match name {
            _ if said.is_empty() => format!("*@{name}*"),
            "param" | "template" | "typedef" | "property" => {
                let (of, rest) = said.split_once(char::is_whitespace).unwrap_or((said, ""));
                let rest = rest.trim_start().trim_start_matches('-').trim_start();
                match rest.is_empty() {
                    true => format!("*@{name}* `{of}`"),
                    false => format!("*@{name}* `{of}` — {rest}"),
                }
            }
            // The code of an example is code, unless it says so itself.
            "example" if !said.contains("```") => format!("*@{name}*\n```typescript\n{said}\n```"),
            _ => format!("*@{name}* — {said}"),
        });
    }
    paragraphs.retain(|paragraph| !paragraph.trim().is_empty());
    let value = paragraphs.join("\n\n");
    (!value.is_empty()).then(|| json!({"kind": "markdown", "value": value}))
}

/// `Diagnostic` of the events of `geterr`.
pub(super) fn diagnostic(found: &Value) -> Option<Value> {
    let severity = match found["category"].as_str() {
        Some("warning") => 2,
        Some("message") => 3,
        Some("suggestion") => 4,
        _ => 1,
    };
    let is = |key: &str| {
        let said = &found[key];
        !said.is_null() && *said != false
    };
    let mut tags = Vec::new();
    if is("reportsUnnecessary") {
        tags.push(1);
    }
    if is("reportsDeprecated") {
        tags.push(2);
    }
    let related = found["relatedInformation"].as_array().into_iter().flatten();
    let related = related.filter_map(|one| {
        let location = location(&one["span"])?;
        Some(json!({"location": location, "message": one["message"].as_str()?}))
    });
    Some(json!({
        "range": range(found)?,
        "severity": severity,
        "message": found["text"].as_str()?,
        "code": found["code"],
        "source": found["source"].as_str().unwrap_or("ts"),
        "tags": tags,
        "relatedInformation": related.collect::<Vec<_>>(),
    }))
}

/// Whether the modifiers of a declaration have a word.
pub(super) fn has_modifier(of: &Value, word: &str) -> bool {
    let modifiers = of["kindModifiers"].as_str().unwrap_or_default();
    modifiers.split(',').any(|modifier| modifier.trim() == word)
}

/// `ScriptKindName` by the id of a language.
pub(super) fn script_kind(language: &str) -> &'static str {
    match language {
        "typescriptreact" => "TSX",
        "javascript" => "JS",
        "javascriptreact" => "JSX",
        _ => "TS",
    }
}

/// `CompletionItemKind` by `ScriptElementKind`.
pub(super) fn completion_kind(kind: &str) -> u32 {
    match kind {
        "method" | "construct" | "call" | "index" => 2,
        "function" | "local function" => 3,
        "constructor" => 4,
        "property" | "getter" | "setter" | "accessor" | "JSX attribute" => 5,
        "var" | "let" | "local var" | "using" | "await using" | "alias" | "parameter" => 6,
        "class" | "local class" | "type" => 7,
        "interface" => 8,
        "module" | "external module name" => 9,
        "enum" => 13,
        "keyword" | "primitive type" => 14,
        "script" => 17,
        "directory" => 19,
        "enum member" => 20,
        "const" | "string" => 21,
        "type parameter" => 25,
        _ => 1,
    }
}

/// `SymbolKind` by `ScriptElementKind`. What a value may be called with is not a constructor: only a class has one.
pub(super) fn symbol_kind(kind: &str) -> u32 {
    match kind {
        "script" => 1,
        "module" | "external module name" => 2,
        "class" | "local class" | "type" => 5,
        "method" => 6,
        "property" | "getter" | "setter" | "accessor" | "JSX attribute" => 7,
        "constructor" => 9,
        "enum" => 10,
        "interface" => 11,
        "function" | "local function" | "construct" | "call" | "index" => 12,
        "const" => 14,
        "enum member" => 22,
        "type parameter" => 26,
        _ => 13,
    }
}

/// A file as a person reads its name: from the root of the project.
pub(super) fn in_the_project<'a>(path: &'a str, root: &str) -> &'a str {
    let inside = path.strip_prefix(root);
    inside
        .and_then(|path| path.strip_prefix('/'))
        .unwrap_or(path)
}

//! The questions of the client in the commands of `tsserver`, and its answers in the words of the client. What a question
//! gives is what TypeScript 7 gives to the same one: the client does not ask which of them it talks to.

use serde_json::{Value, json};
use webcyclone_plugin_api::positions::{Lines, utf16_len};

use super::{Bridge, Heard, Refusal, Step, convert};
use crate::{conversation, uri};

/// The most symbols of a search.
const MOST_SYMBOLS: u32 = 1000;
/// The problems of a place whose fixes are asked for.
const MOST_PROBLEMS: usize = 20;
/// The characters after which `tsserver` completes.
const TRIGGERS: [&str; 9] = [".", "\"", "'", "`", "/", "@", "<", "#", " "];
/// The fixes that are what a person means almost always, when there is only one of the kind.
const PREFERRED: [&str; 11] = [
    "addMissingAwait",
    "annotateWithTypeFromJSDoc",
    "constructorForDerivedNeedSuperCall",
    "extendsInterfaceBecomesImplements",
    "fixAwaitInSyncFunction",
    "fixClassDoesntImplementInheritedAbstractMember",
    "fixClassIncorrectlyImplementsInterface",
    "fixOverrideModifier",
    "import",
    "removeUnnecessaryAwait",
    "spelling",
];

/// The corrections of the whole file: the kind and the title by which the client knows them, the mode of `organizeImports`.
const OF_THE_FILE: [(&str, &str, &str); 3] = [
    ("source.organizeImports", "Organize Imports", "All"),
    ("source.sortImports", "Sort Imports", "SortAndCombine"),
    (
        "source.removeUnusedImports",
        "Remove Unused Imports",
        "RemoveUnused",
    ),
];

/// The refactorings of `tsserver` that the editor has none of its own for, by their kinds (N16): the ones of the editor know
/// more of the project. Convert parameters is there for the functions that the one of the editor leaves alone.
const REFACTORINGS: [&str; 6] = [
    "refactor.extract.typedef",
    "refactor.rewrite.function.overloadList",
    "refactor.rewrite.function.returnType",
    "refactor.rewrite.import.default",
    "refactor.rewrite.parameters.toDestructured",
    "refactor.rewrite.property.generateAccessors",
];

/// What the client is told that the server can.
pub(super) fn capabilities() -> Value {
    json!({
        "textDocumentSync": {"openClose": true, "change": 2, "save": false},
        "completionProvider": {"resolveProvider": true},
        "hoverProvider": true,
        "signatureHelpProvider": {},
        "definitionProvider": true,
        "typeDefinitionProvider": true,
        "implementationProvider": true,
        "referencesProvider": true,
        "documentHighlightProvider": true,
        "documentSymbolProvider": true,
        "workspaceSymbolProvider": true,
        "renameProvider": {"prepareProvider": true},
        "codeActionProvider": {"resolveProvider": true},
        "documentFormattingProvider": true,
        "documentRangeFormattingProvider": true,
        "inlayHintProvider": true,
        "callHierarchyProvider": true,
        "diagnosticProvider": {"interFileDependencies": true, "workspaceDiagnostics": false},
        "experimental": {"customSourceDefinitionProvider": true},
    })
}

/// The file that a question is about.
pub(super) fn file(params: &Value) -> Option<String> {
    uri::to_path(params["textDocument"]["uri"].as_str()?)
}

/// The file and the place of a question.
fn place(params: &Value) -> Option<Value> {
    convert::at(&file(params)?, &params["position"])
}

/// The items of an answer that is a list.
fn each<T>(body: &Value, make: impl Fn(&Value) -> Option<T>) -> Vec<T> {
    let items = body.as_array().into_iter().flatten();
    items.filter_map(make).collect()
}

impl Bridge {
    /// The first command of a question.
    pub(super) fn question(&self, method: &str, params: &Value) -> Step {
        let step = match method {
            "textDocument/completion" => self.completion(params),
            "completionItem/resolve" => details(params),
            "textDocument/hover" => hover(params),
            "textDocument/signatureHelp" => signatures(params),
            "textDocument/definition" => definition(params),
            "custom/textDocument/sourceDefinition" => links("findSourceDefinition", params),
            "textDocument/typeDefinition" => links("typeDefinition", params),
            "textDocument/implementation" => links("implementation", params),
            "textDocument/references" => references(params),
            "textDocument/documentHighlight" => highlights(params),
            "textDocument/prepareRename" => prepare_rename(params),
            "textDocument/rename" => rename(params),
            "textDocument/codeAction" => self.actions(params),
            "codeAction/resolve" => self.action(params),
            "textDocument/formatting" | "textDocument/rangeFormatting" => self.format(params),
            "textDocument/documentSymbol" => symbols(params),
            "workspace/symbol" => search(params),
            "textDocument/inlayHint" => self.hints(params),
            "textDocument/prepareCallHierarchy" => prepare_calls(params),
            "callHierarchy/incomingCalls" => {
                calls("provideCallHierarchyIncomingCalls", "from", params)
            }
            "callHierarchy/outgoingCalls" => {
                calls("provideCallHierarchyOutgoingCalls", "to", params)
            }
            _ => {
                let message = format!("tsserver has nothing for {method}");
                return Step::Done(Err(Refusal {
                    code: -32601,
                    message,
                }));
            }
        };
        step.unwrap_or_else(|| Step::Done(Err(Refusal::new("the place is not of a file"))))
    }

    fn completion(&self, params: &Value) -> Option<Step> {
        let mut asked = place(params)?;
        let context = &params["context"];
        let trigger = context["triggerCharacter"].as_str();
        if let Some(trigger) = trigger.filter(|trigger| TRIGGERS.contains(trigger)) {
            asked["triggerCharacter"] = trigger.into();
        }
        asked["triggerKind"] = context["triggerKind"].clone();
        // The names of the versions before the preferences had them.
        asked["includeExternalModuleExports"] = true.into();
        asked["includeInsertTextCompletions"] = true.into();
        let at = asked.clone();
        let is_private = self.is_after_a_hash(params);
        Some(Step::ask("completionInfo", asked, move |_, body| {
            let replaced = &body["optionalReplacementSpan"];
            let items = each(&body["entries"], |entry| {
                completion_item(entry, &at, replaced, is_private)
            });
            let is_incomplete = body["isIncomplete"].as_bool() == Some(true);
            json!({"isIncomplete": is_incomplete, "items": items})
        }))
    }

    /// Whether the word at the place of a question is the name of a private member, `#name`: the client replaces the word
    /// without its mark.
    fn is_after_a_hash(&self, params: &Value) -> bool {
        let text = file(params).and_then(|file| self.text(&file));
        let at = conversation::position(&params["position"]);
        let Some((text, at)) = text.zip(at) else {
            return false;
        };
        let word = crate::features::word_at(text, at);
        let start = Lines::new(text).offset(text, word.start);
        text[..start].ends_with('#')
    }

    fn format(&self, params: &Value) -> Option<Step> {
        let file = file(params)?;
        let mut asked = match params.get("range") {
            Some(range) => convert::part(&file, range)?,
            None => {
                let text = self.text(&file)?;
                let end = Lines::new(text).position(text, text.len());
                json!({
                    "startLine": 1, "startOffset": 1,
                    "endLine": end.line + 1, "endOffset": end.character + 1,
                })
            }
        };
        // The indent and the rules are the ones of `configure`: options of a question would take the place of all of them.
        let (line, offset) = (asked["startLine"].take(), asked["startOffset"].take());
        let asked = json!({
            "file": file, "line": line, "offset": offset,
            "endLine": asked["endLine"], "endOffset": asked["endOffset"],
        });
        Some(Step::ask("format", asked, |_, body| {
            each(body, convert::edit).into()
        }))
    }

    /// `tsserver` wants the part of the text as an offset and a length.
    fn hints(&self, params: &Value) -> Option<Step> {
        let file = file(params)?;
        let text = self.text(&file)?;
        let range = conversation::range(&params["range"])?;
        let offsets = Lines::new(text).offsets(text, range);
        let start = utf16_len(&text[..offsets.start]);
        let asked = json!({"file": file, "start": start, "length": utf16_len(&text[offsets])});
        Some(Step::ask("provideInlayHints", asked, |_, body| {
            each(body, hint).into()
        }))
    }

    fn actions(&self, params: &Value) -> Option<Step> {
        let file = file(params)?;
        let context = &params["context"];
        let only = context["only"][0].as_str();
        if let Some(source) = only.filter(|only| *only == "source" || only.starts_with("source.")) {
            return Some(Step::done(self.of_the_file(&file, source)));
        }
        if only.is_some_and(|only| only == "refactor" || only.starts_with("refactor.")) {
            return refactorings(&file, &params["range"]);
        }
        if only.is_some_and(|only| !only.starts_with("quickfix")) {
            return Some(Step::done(json!([])));
        }
        let mut problems: Vec<Value> = Vec::new();
        for problem in context["diagnostics"].as_array().into_iter().flatten() {
            let Some(code) = problem["code"].as_u64() else {
                continue; // not of TypeScript
            };
            let Some(mut asked) = convert::part(&file, &problem["range"]) else {
                continue;
            };
            asked["errorCodes"] = json!([code]);
            if !problems.contains(&asked) && problems.len() < MOST_PROBLEMS {
                problems.push(asked);
            }
        }
        problems.reverse();
        Some(fixes_of(problems, Vec::new()))
    }

    /// The corrections of the whole file say what they change when they are chosen.
    fn of_the_file(&self, file: &str, wanted: &str) -> Value {
        // Before TypeScript 4.9 there is one way only.
        let known = match self.is_at_least([4, 9]) {
            true => &OF_THE_FILE[..],
            false => &OF_THE_FILE[..1],
        };
        let known = known.iter().filter(|(kind, _, _)| {
            let is_inside = kind.strip_prefix(wanted);
            is_inside.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        });
        let actions = known.map(|(kind, title, mode)| {
            json!({"title": title, "kind": kind, "data": {"file": file, "mode": mode}})
        });
        actions.collect::<Vec<_>>().into()
    }

    fn action(&self, params: &Value) -> Option<Step> {
        let mut action = params.clone();
        let data = &params["data"];
        if data["refactor"].is_string() {
            return Some(refactored(action));
        }
        let mut asked =
            json!({"scope": {"type": "file", "args": {"file": data["file"].as_str()?}}});
        if self.is_at_least([4, 9]) {
            asked["mode"] = data["mode"].clone();
        }
        Some(Step::ask("organizeImports", asked, move |_, body| {
            action["edit"] = convert::edits(body).unwrap_or_else(|| json!({"changes": {}}));
            action
        }))
    }
}

/// What `tsserver` can make of a part of a file, or at a place in it. What it changes is asked for when one is chosen.
fn refactorings(file: &str, range: &Value) -> Option<Step> {
    let at = convert::part(file, range)?;
    let mut asked = at.clone();
    asked["triggerReason"] = "invoked".into();
    Some(Step::ask(
        "getApplicableRefactors",
        asked,
        move |_, body| {
            let mut found = Vec::new();
            for refactoring in body.as_array().into_iter().flatten() {
                let actions = refactoring["actions"].as_array().into_iter().flatten();
                for action in actions {
                    let kind = action["kind"].as_str().unwrap_or_default();
                    // One that cannot be done here says why.
                    let is_possible = action["notApplicableReason"].is_null();
                    if !is_possible || !REFACTORINGS.contains(&kind) {
                        continue;
                    }
                    found.push(json!({
                    "title": action["description"], "kind": kind,
                    "data": {"refactor": refactoring["name"], "action": action["name"], "at": at},
                }));
                }
            }
            found.into()
        },
    ))
}

/// The edits of a refactoring that was chosen.
fn refactored(mut action: Value) -> Step {
    let data = &action["data"];
    let mut asked = data["at"].clone();
    asked["refactor"] = data["refactor"].clone();
    asked["action"] = data["action"].clone();
    let then = move |_: &Bridge, heard: Heard| {
        Step::Done(heard.and_then(|body| {
            if let Some(why) = body["notApplicableReason"].as_str() {
                return Err(Refusal::new(why));
            }
            let edits = convert::edits(&body["edits"]);
            let edits = edits.ok_or_else(|| Refusal::new("The refactoring creates a file"))?;
            action["edit"] = edits;
            Ok(action)
        }))
    };
    Step::Ask("getEditsForRefactor", asked, Box::new(then))
}

/// Asks for the fixes of the problems, one after another: the last one of the list is the next.
fn fixes_of(mut problems: Vec<Value>, mut found: Vec<Value>) -> Step {
    let Some(asked) = problems.pop() else {
        return Step::done(fixes(&found));
    };
    let go_on = move |_: &Bridge, heard: Heard| {
        // A problem without fixes does not hide the ones of the others.
        let fixes = heard.unwrap_or_default();
        for fix in fixes.as_array().into_iter().flatten() {
            let is_known = |known: &Value| {
                known["description"] == fix["description"] && known["changes"] == fix["changes"]
            };
            if !found.iter().any(is_known) {
                found.push(fix.clone());
            }
        }
        fixes_of(problems, found)
    };
    Step::Ask("getCodeFixes", asked, Box::new(go_on))
}

/// `CodeFixAction`s as code actions with their edits.
fn fixes(found: &[Value]) -> Value {
    let actions = found.iter().filter_map(|fix| {
        // A command installs packages: only a person does, with the action of the editor (L18).
        let has_commands = fix["commands"].as_array().is_some_and(|it| !it.is_empty());
        let name = fix["fixName"].as_str().unwrap_or_default();
        let of_the_kind = found.iter().filter(|other| other["fixName"] == name);
        let is_preferred = PREFERRED.contains(&name) && of_the_kind.count() == 1;
        let edit = convert::edits(&fix["changes"]).filter(|_| !has_commands)?;
        Some(json!({
            "title": fix["description"].as_str()?, "kind": "quickfix",
            "isPreferred": is_preferred, "edit": edit,
        }))
    });
    actions.collect::<Vec<_>>().into()
}

/// An entry of `completionInfo`. `at`: the place of the question, which the details are asked for with.
fn completion_item(entry: &Value, at: &Value, replaced: &Value, is_private: bool) -> Option<Value> {
    let name = entry["name"].as_str()?;
    let kind = entry["kind"].as_str().unwrap_or_default();
    let is_optional = convert::has_modifier(entry, "optional");
    let label = match is_optional {
        true => format!("{name}?"),
        false => name.to_owned(),
    };
    let inserted = entry["insertText"].as_str().unwrap_or(name);
    let source = convert::text(&entry["sourceDisplay"]);
    let mut item = json!({
        "label": label,
        "kind": convert::completion_kind(kind),
        "sortText": entry["sortText"],
        "insertText": inserted,
        "data": {
            "at": at, "name": name, "source": entry["source"], "data": entry["data"],
        },
    });
    // A person types neither the question mark nor what makes a name private.
    let typed = entry["filterText"].as_str().unwrap_or(name);
    let typed = typed.strip_prefix('#').unwrap_or(typed);
    if typed != label {
        item["filterText"] = typed.into();
    }
    if entry["isSnippet"].as_bool() == Some(true) {
        item["insertTextFormat"] = 2.into();
    }
    if entry["isRecommended"].as_bool() == Some(true) {
        item["preselect"] = true.into();
    }
    if convert::has_modifier(entry, "deprecated") {
        item["tags"] = json!([1]);
    }
    let mut details = entry["labelDetails"].clone();
    if details.is_null() && !source.is_empty() {
        details = json!({"description": source});
    }
    if !details.is_null() {
        item["labelDetails"] = details;
    }
    if let Some(range) = convert::range(&entry["replacementSpan"]) {
        item["textEdit"] = json!({"range": range, "newText": inserted});
    } else if let Some(range) = convert::range(replaced) {
        let caret = convert::position(at)?;
        let before = json!({"start": range["start"], "end": caret});
        item["textEdit"] = json!({"insert": before, "replace": range, "newText": inserted});
    } else if is_private && let Some(rest) = inserted.strip_prefix('#') {
        // The mark is there already.
        item["insertText"] = rest.into();
    }
    Some(item)
}

fn details(item: &Value) -> Option<Step> {
    let item = item.clone();
    let mut asked = item["data"]["at"].clone();
    let entry = json!({
        "name": item["data"]["name"].as_str()?,
        "source": item["data"]["source"], "data": item["data"]["data"],
    });
    let asked_of = asked.as_object_mut()?;
    for of_the_list in ["triggerCharacter", "triggerKind"] {
        asked_of.remove(of_the_list);
    }
    asked_of.insert("entryNames".into(), json!([without_nothing(entry)]));
    let file = asked["file"].as_str()?.to_owned();
    Some(Step::ask(
        "completionEntryDetails",
        asked,
        move |_, body| {
            let mut item = item;
            let details = &body[0];
            let actions = details["codeActions"].as_array();
            let actions = actions.map(Vec::as_slice).unwrap_or_default();
            let what = actions
                .iter()
                .filter_map(|action| action["description"].as_str());
            let mut said: Vec<String> = what.map(str::to_owned).collect();
            said.push(convert::text(&details["displayParts"]));
            said.retain(|part| !part.is_empty());
            if !said.is_empty() {
                item["detail"] = said.join("\n\n").into();
            }
            if let Some(documentation) = convert::documentation(details) {
                item["documentation"] = documentation;
            }
            // The import goes into the file of the question; what a name changes in others is not for a completion.
            let changes = actions
                .iter()
                .filter_map(|action| action["changes"].as_array());
            let changes = changes
                .flatten()
                .filter(|change| change["fileName"] == file.as_str());
            let edits = changes.flat_map(|change| each(&change["textChanges"], convert::edit));
            let edits: Vec<Value> = edits.collect();
            if !edits.is_empty() {
                item["additionalTextEdits"] = edits.into();
            }
            item
        },
    ))
}

/// Without the fields that are `null`: `tsserver` takes them for a value.
fn without_nothing(mut value: Value) -> Value {
    if let Some(fields) = value.as_object_mut() {
        fields.retain(|_, value| !value.is_null());
    }
    value
}

fn hover(params: &Value) -> Option<Step> {
    Some(Step::ask("quickinfo", place(params)?, |_, body| {
        let Some(shown) = body["displayString"].as_str() else {
            return Value::Null;
        };
        let mut said = Vec::new();
        if !shown.is_empty() {
            said.push(format!("```typescript\n{shown}\n```"));
        }
        let documentation = convert::documentation(body);
        let documentation = documentation
            .as_ref()
            .and_then(|it| it["value"].as_str().map(str::to_owned));
        said.extend(documentation);
        json!({
            "contents": {"kind": "markdown", "value": said.join("\n\n")},
            "range": convert::range(body),
        })
    }))
}

fn signatures(params: &Value) -> Option<Step> {
    let mut asked = place(params)?;
    let context = &params["context"];
    let typed = context["triggerCharacter"].as_str();
    let is_shown = context["isRetrigger"].as_bool() == Some(true);
    asked["triggerReason"] = match typed {
        Some(typed @ ("(" | "," | "<")) if !is_shown => {
            json!({"kind": "characterTyped", "triggerCharacter": typed})
        }
        Some(typed @ ("(" | "," | "<" | ")")) => {
            json!({"kind": "retrigger", "triggerCharacter": typed})
        }
        _ if is_shown => json!({"kind": "retrigger"}),
        _ => json!({"kind": "invoked"}),
    };
    Some(Step::ask("signatureHelp", asked, |_, body| {
        let argument = body["argumentIndex"].as_u64().unwrap_or(0);
        let signatures = each(&body["items"], |item| Some(signature(item, argument)));
        match signatures.is_empty() {
            true => Value::Null,
            false => json!({
                "signatures": signatures,
                "activeSignature": body["selectedItemIndex"],
                "activeParameter": argument,
            }),
        }
    }))
}

/// A signature with the places of its parameters in its text.
fn signature(item: &Value, argument: u64) -> Value {
    let part = |name: &str| convert::text(&item[name]);
    let (separator, mut label) = (part("separatorDisplayParts"), part("prefixDisplayParts"));
    let mut parameters = Vec::new();
    for parameter in item["parameters"].as_array().into_iter().flatten() {
        if !parameters.is_empty() {
            label.push_str(&separator);
        }
        let start = utf16_len(&label);
        label.push_str(&convert::text(&parameter["displayParts"]));
        let mut known = json!({"label": [start, utf16_len(&label)]});
        if let Some(documentation) = convert::documentation(parameter) {
            known["documentation"] = documentation;
        }
        parameters.push(known);
    }
    label.push_str(&part("suffixDisplayParts"));
    // All the arguments after the last parameter are of it, when it takes the rest.
    let last = (parameters.len() as u64).saturating_sub(1);
    let active = match item["isVariadic"].as_bool() {
        Some(true) => argument.min(last),
        _ => argument,
    };
    let mut signature =
        json!({"label": label, "parameters": parameters, "activeParameter": active});
    // Its tags are the ones of the parameters, which say them themselves.
    let own = json!({"documentation": item["documentation"]});
    if let Some(documentation) = convert::documentation(&own) {
        signature["documentation"] = documentation;
    }
    signature
}

fn definition(params: &Value) -> Option<Step> {
    let asked = place(params)?;
    Some(Step::ask("definitionAndBoundSpan", asked, |_, body| {
        each(&body["definitions"], convert::link).into()
    }))
}

fn links(command: &'static str, params: &Value) -> Option<Step> {
    let asked = place(params)?;
    Some(Step::ask(command, asked, |_, body| {
        each(body, convert::link).into()
    }))
}

fn references(params: &Value) -> Option<Step> {
    let with_declaration = params["context"]["includeDeclaration"].as_bool() != Some(false);
    let asked = place(params)?;
    Some(Step::ask("references", asked, move |_, body| {
        let is_asked =
            |place: &Value| with_declaration || place["isDefinition"].as_bool() != Some(true);
        each(&body["refs"], |place| {
            convert::location(place).filter(|_| is_asked(place))
        })
        .into()
    }))
}

fn highlights(params: &Value) -> Option<Step> {
    let mut asked = place(params)?;
    let file = asked["file"].clone();
    asked["filesToSearch"] = json!([file]);
    Some(Step::ask("documentHighlights", asked, move |_, body| {
        let files = body.as_array().into_iter().flatten();
        let spans = files
            .filter(|found| found["file"] == file)
            .flat_map(|found| found["highlightSpans"].as_array().into_iter().flatten());
        let spans = spans.filter_map(|span| {
            let kind = match span["kind"].as_str() {
                Some("writtenReference") => 3,
                _ => 2,
            };
            Some(json!({"range": convert::range(span)?, "kind": kind}))
        });
        spans.collect::<Vec<_>>().into()
    }))
}

/// Why a name cannot be renamed; `None`: it can.
fn forbidden(info: &Value) -> Option<Refusal> {
    let is_possible = info["canRename"].as_bool() == Some(true);
    let why = info["localizedErrorMessage"].as_str();
    (!is_possible).then(|| Refusal::new(why.unwrap_or("You cannot rename this element.")))
}

/// Asks for a name and where it is, and answers with what `make` makes of it.
fn renamed(params: &Value, make: impl FnOnce(&Value) -> Value + Send + 'static) -> Option<Step> {
    let mut asked = place(params)?;
    asked["findInStrings"] = false.into();
    asked["findInComments"] = false.into();
    let then = move |_: &Bridge, heard: Heard| {
        Step::Done(heard.and_then(|body| match forbidden(&body["info"]) {
            Some(refusal) => Err(refusal),
            None => Ok(make(&body)),
        }))
    };
    Some(Step::Ask("rename", asked, Box::new(then)))
}

fn prepare_rename(params: &Value) -> Option<Step> {
    // The client reads the name in its text.
    renamed(
        params,
        |body| json!({"range": convert::range(&body["info"]["triggerSpan"])}),
    )
}

fn rename(params: &Value) -> Option<Step> {
    let name = params["newName"].as_str()?.to_owned();
    renamed(params, move |body| {
        let files = body["locs"].as_array().into_iter().flatten();
        let files = files.filter_map(|group| {
            let edits = each(&group["locs"], |place| {
                let around = |part: &str| place[part].as_str().unwrap_or_default();
                let text = format!("{}{name}{}", around("prefixText"), around("suffixText"));
                Some(json!({"range": convert::range(place)?, "newText": text}))
            });
            let uri = uri::from_path(group["file"].as_str()?);
            Some((uri, Value::from(edits)))
        });
        json!({"changes": files.collect::<serde_json::Map<_, _>>()})
    })
}

fn symbols(params: &Value) -> Option<Step> {
    let file = file(params)?;
    let asked = json!({"file": file});
    Some(Step::ask("navtree", asked, move |bridge, body| {
        let text = bridge.text(&file).map(|text| (text, Lines::new(text)));
        let text = text.as_ref().map(|(text, lines)| (*text, lines));
        let mut found = Vec::new();
        for item in body["childItems"].as_array().into_iter().flatten() {
            symbol(item, text, &mut found);
        }
        found.into()
    }))
}

/// A declaration with the ones in it: of one in several places, as an interface is, a symbol for each. What has no name,
/// such as a function that is an argument, is there only for what is in it. Whether anything was added.
fn symbol(item: &Value, text: Option<(&str, &Lines)>, into: &mut Vec<Value>) -> bool {
    let kind = item["kind"].as_str().unwrap_or_default();
    // An import is no declaration of the file.
    if kind == "alias" {
        return false;
    }
    let name = item["text"].as_str().unwrap_or_default();
    let has_name = !name.is_empty() && !["<function>", "<class>"].contains(&name);
    let mut inside: Vec<&Value> = item["childItems"]
        .as_array()
        .into_iter()
        .flatten()
        .collect();
    let mut is_any = false;
    let named = convert::range(&item["nameSpan"]);
    for span in item["spans"].as_array().into_iter().flatten() {
        let Some(range) = convert::range(span) else {
            continue;
        };
        let mut children = Vec::new();
        let mut is_worth = has_name;
        inside.retain(|child| {
            let mut spans = child["spans"].as_array().into_iter().flatten();
            let is_here = spans.any(|of| convert::range(of).is_some_and(|of| is_in(&of, &range)));
            if is_here {
                is_worth |= symbol(child, text, &mut children);
            }
            !is_here
        });
        if !is_worth {
            continue;
        }
        let selection = named.clone().filter(|named| is_in(named, &range));
        let selection = selection
            .or_else(|| text.and_then(|text| name_in(name, &range, text)))
            .unwrap_or_else(|| range.clone());
        into.push(json!({
            "name": name, "kind": convert::symbol_kind(kind),
            "range": range, "selectionRange": selection, "children": children,
        }));
        is_any = true;
    }
    is_any
}

/// Whether a range is inside of another one.
fn is_in(inner: &Value, outer: &Value) -> bool {
    let ranges = conversation::range(inner).zip(conversation::range(outer));
    ranges.is_some_and(|(inner, outer)| outer.start <= inner.start && inner.end <= outer.end)
}

/// The first place of a name in a declaration: `tsserver` says it only for the first of several.
fn name_in(name: &str, range: &Value, (text, lines): (&str, &Lines)) -> Option<Value> {
    let offsets = lines.offsets(text, conversation::range(range)?);
    let start = offsets.start + text[offsets].find(name)?;
    let found = lines.range(text, start..start + name.len());
    Some(crate::sync::range(found))
}

fn search(params: &Value) -> Option<Step> {
    let asked = json!({
        "searchValue": params["query"].as_str().unwrap_or_default(),
        "maxResultCount": MOST_SYMBOLS,
    });
    Some(Step::ask("navto", asked, |_, body| {
        each(body, |item| {
            if item["kind"] == "alias" {
                return None;
            }
            Some(json!({
                "name": item["name"].as_str()?,
                "kind": convert::symbol_kind(item["kind"].as_str().unwrap_or_default()),
                "containerName": item["containerName"].as_str().unwrap_or_default(),
                "location": convert::location(item)?,
            }))
        })
        .into()
    }))
}

fn hint(hint: &Value) -> Option<Value> {
    let text = match hint["text"].as_str() {
        Some(text) if !text.is_empty() => text.to_owned(),
        _ => convert::text(&hint["displayParts"]),
    };
    let mut made = json!({
        "position": convert::position(&hint["position"])?,
        "label": text,
        "paddingLeft": hint["whitespaceBefore"],
        "paddingRight": hint["whitespaceAfter"],
    });
    match hint["kind"].as_str() {
        Some("Type") => made["kind"] = 1.into(),
        Some("Parameter") => made["kind"] = 2.into(),
        _ => {}
    }
    Some(made)
}

/// `CallHierarchyItem`.
fn called(item: &Value) -> Option<Value> {
    Some(json!({
        "name": item["name"].as_str()?,
        "kind": convert::symbol_kind(item["kind"].as_str().unwrap_or_default()),
        "detail": item["containerName"].as_str().unwrap_or_default(),
        "uri": uri::from_path(item["file"].as_str()?),
        "range": convert::range(&item["span"])?,
        "selectionRange": convert::range(&item["selectionSpan"])?,
    }))
}

fn prepare_calls(params: &Value) -> Option<Step> {
    let asked = place(params)?;
    Some(Step::ask("prepareCallHierarchy", asked, |_, body| {
        // One item or a list of them.
        match body {
            Value::Object(_) => called(body).into_iter().collect(),
            _ => each(body, called).into(),
        }
    }))
}

fn calls(command: &'static str, end: &'static str, params: &Value) -> Option<Step> {
    let item = &params["item"];
    let file = uri::to_path(item["uri"].as_str()?)?;
    let asked = convert::at(&file, &item["selectionRange"]["start"])?;
    Some(Step::ask(command, asked, move |_, body| {
        each(body, |call| {
            let places = each(&call["fromSpans"], convert::range);
            Some(json!({end: called(&call[end])?, "fromRanges": places}))
        })
        .into()
    }))
}

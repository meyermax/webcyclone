//! What nobody in the project uses (N43, NV-116, LG-014, docs/decisions/0184): the exports and the members of the classes
//! of a file. The server marks only what is not used in its own file, so the plugin asks for the usages of each name, one
//! after another, about the document that is looked at and once nothing changed for a while. A name without a usage
//! becomes a hint, which the editor draws pale.
//!
//! A name is left alone where the server cannot know all its usages: what a decorator stands before is used by a
//! framework, a default export by the name of its file, the exports of a library by other projects.

use std::{
    collections::{HashMap, HashSet},
    future::poll_fn,
    sync::Arc,
    task::{Poll, Waker},
};

use serde_json::{Value, json};
use webcyclone_plugin_api::{
    diagnostics::{Diagnostic, DiagnosticTag, Severity},
    documents::Document,
    errors::ApiError,
    text::{Position, Range},
    values::Value as SettingValue,
};

use crate::{
    Kind, Lsp,
    diagnostics::first,
    marks::{Asked, INTERFACE, Symbols, Text},
    sync,
};

/// Whether the names that nobody uses are looked for.
pub const SETTING: &str = "lsp.unused-exports";
pub(crate) const TASK: &str = "lsp.unused";

/// How long nothing changes before the server is asked, in milliseconds.
const PAUSE: u32 = 2_000;
/// The most names of a file: each is a question about the whole project.
const MOST_NAMES: usize = 100;

#[derive(Default)]
pub(crate) struct Unused {
    /// The document that is looked at, with the generation of what is known about the project (`marks::Memory`).
    wanted: Option<(String, u64)>,
    /// The wishes, counted: a search is for the count it started with.
    wishes: u64,
    waker: Option<Waker>,
    running: bool,
    /// What was found, by the paths.
    found: HashMap<String, Found>,
}

struct Found {
    version: u32,
    names: Vec<Name>,
}

/// A name that nobody uses.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Name {
    name: String,
    range: Range,
    /// Its whole line: after a change of the text the name is where the line is.
    line: String,
}

impl Lsp {
    /// Somebody looks at a document, or changed it: what nobody uses in it is looked for after a pause.
    pub(crate) fn look_for_unused(&self, path: &str) {
        if !matches!(self.kind, Kind::TypeScript) {
            return;
        }
        let start = {
            let mut state = self.state();
            let wanted = Some((path.to_owned(), state.marks.generation()));
            let unused = &mut state.unused;
            if unused.wanted == wanted {
                return;
            }
            unused.wanted = wanted;
            unused.wishes += 1;
            if let Some(waker) = unused.waker.take() {
                waker.wake();
            }
            !std::mem::replace(&mut unused.running, true)
        };
        if start && self.host.background.start(TASK.into()).is_err() {
            self.state().unused.running = false;
        }
    }

    /// The task: waits for a wish and a pause, then asks about the document.
    pub(crate) async fn find_unused(&self) -> Result<(), ApiError> {
        let mut seen = 0;
        loop {
            seen = self.wish_after(seen).await;
            // Something goes on: the pause starts again.
            loop {
                self.host.background.sleep(PAUSE).await;
                let now = self.state().unused.wishes;
                if now == seen {
                    break;
                }
                seen = now;
            }
            let wanted = self.state().unused.wanted.clone();
            let open = self.host.documents.open_documents().into_iter();
            let mut open = open.filter(|document| self.serves(&document.language));
            let document = wanted.and_then(|(path, _)| open.find(|it| it.path == path));
            let Some(document) = document.filter(|_| self.looks_for_unused()) else {
                continue;
            };
            let next = async {
                self.wish_after(seen).await;
            };
            // An error: the server has another text, or none is running. The next change asks again.
            if let Some(Ok(names)) = first(self.unused_in(&document), next).await {
                self.publish_unused(&document, names);
            }
        }
    }

    async fn wish_after(&self, seen: u64) -> u64 {
        poll_fn(|cx| {
            let mut state = self.state();
            if state.unused.wishes != seen {
                return Poll::Ready(state.unused.wishes);
            }
            state.unused.waker = Some(cx.waker().clone());
            Poll::Pending
        })
        .await
    }

    fn looks_for_unused(&self) -> bool {
        let setting = self.host.settings.get(SETTING.into());
        matches!(setting, Ok(SettingValue::Boolean(true)))
    }

    async fn unused_in(&self, document: &Document) -> Result<Vec<Name>, ApiError> {
        let path = &document.path;
        // The declarations of others.
        if path.ends_with(".d.ts") {
            return Ok(Vec::new());
        }
        self.server(false).await?;
        if !self.knows_every_project().await {
            return Ok(Vec::new());
        }
        let generation = self.state().marks.generation();
        let text = self.host.documents.text(path.clone());
        let text = text.filter(|text| text.version == document.version);
        let text = Arc::new(Text::new(text.ok_or_else(|| self.stale(path))?.text));
        let asked = Asked {
            document,
            text: text.clone(),
            generation,
        };
        let symbols = self.symbols_in(&asked, path).await?;
        let names = names(&symbols, &text, self.is_of_a_library(path).await);
        let mut unused = Vec::new();
        for name in names.into_iter().take(MOST_NAMES) {
            let answer = self
                .ask(Some(document), "textDocument/references", |state| {
                    json!({
                        "textDocument": {"uri": state.uri(path)},
                        "position": sync::position(name.range.start),
                        // The declaration in a base or in an interface makes a member used.
                        "context": {"includeDeclaration": true},
                    })
                })
                .await?;
            // The name itself only. None at all: the server does not know the name.
            let places = self.places(&answer);
            if matches!(&places[..], [(of, at)] if of == path && *at == name.range.start) {
                unused.push(name);
            }
        }
        Ok(unused)
    }

    /// Whether the package of a file is there for other projects: it says what they import and is not private.
    async fn is_of_a_library(&self, path: &str) -> bool {
        let mut directory = path;
        while !directory.is_empty() {
            directory = directory.rsplit_once('/').map_or("", |(above, _)| above);
            let package = match directory {
                "" => "package.json".to_owned(),
                _ => format!("{directory}/package.json"),
            };
            if let Ok(package) = self.host.documents.read(package).await {
                return is_library(&package);
            }
        }
        false
    }

    /// The hints for the version of a document that the diagnostics are about.
    pub(crate) fn unused_of(&self, path: &str, version: u32) -> Vec<Diagnostic> {
        if !self.looks_for_unused() {
            return Vec::new();
        }
        let text = || {
            let text = self.host.documents.text(path.to_owned())?;
            (text.version == version).then_some(text.text)
        };
        let state = self.state();
        let Some(found) = state.unused.found.get(path) else {
            return Vec::new();
        };
        let (names, is_of_the_text) = (found.names.clone(), found.version == version);
        drop(state);
        let names = match is_of_the_text {
            true => names,
            false => text().map_or_else(Vec::new, |text| moved(names, &text)),
        };
        names.into_iter().map(hint).collect()
    }

    pub(crate) fn forget_unused(&self, path: &str) {
        let unused = &mut self.state().unused;
        unused.found.remove(path);
        unused.wanted.take_if(|(of, _)| of == path);
    }

    /// Keeps what was found and says it with what the server said about the same text.
    fn publish_unused(&self, document: &Document, names: Vec<Name>) {
        let Document { path, version, .. } = document;
        let said = {
            let mut state = self.state();
            let version = *version;
            let found = Found { version, names };
            let before = state.unused.found.insert(path.clone(), found);
            let had = before.is_some_and(|before| !before.names.is_empty());
            let has = !state.unused.found[path].names.is_empty();
            // The next answer of the server is published with them.
            let said = state.diagnostics.get(path).filter(|(of, _)| *of == version);
            said.filter(|_| had || has)
                .map(|(_, items)| self.converted(&state, items))
        };
        if let Some(mut said) = said {
            said.extend(self.unused_of(path, *version));
            let provider = self.ids.provider.clone();
            let publish = &self.host.diagnostics;
            let _ = publish.publish(provider, path.clone(), Some(*version), said);
        }
    }
}

fn hint(unused: Name) -> Diagnostic {
    Diagnostic {
        range: unused.range,
        severity: Severity::Hint,
        message: format!("Nothing in the project uses '{}'.", unused.name),
        code: None,
        source: None,
        tags: vec![DiagnosticTag::Unnecessary],
        related: Vec::new(),
    }
}

/// The names after a change of the text: where their lines are now. A line that changed, or that is there twice, says
/// nothing until the server is asked again.
fn moved(names: Vec<Name>, text: &str) -> Vec<Name> {
    let lines: Vec<&str> = text.lines().collect();
    let place = |name: &Name| {
        let before = name.range.start.line as usize;
        if lines.get(before) == Some(&name.line.as_str()) {
            return Some(before);
        }
        let same = lines
            .iter()
            .enumerate()
            .filter(|(_, line)| **line == name.line);
        let mut same = same.map(|(at, _)| at);
        same.next().filter(|_| same.next().is_none())
    };
    let moved = names.into_iter().filter_map(|mut name| {
        let line = place(&name)? as u32;
        (name.range.start.line, name.range.end.line) = (line, line);
        Some(name)
    });
    moved.collect()
}

/// The names of a file whose usages are asked for.
fn names(symbols: &Symbols, text: &Text, is_library: bool) -> Vec<Name> {
    let all = symbols.all();
    let below: HashSet<usize> = all.iter().flat_map(|it| it.children()).copied().collect();
    let lines: Vec<&str> = text.text().lines().collect();
    let line = |at: Position| lines.get(at.line as usize).copied().unwrap_or_default();
    let is_decorated = |range: Range| {
        let line = line(range.start);
        let start = webcyclone_plugin_api::positions::Lines::new(line);
        let at = Position::new(0, range.start.character);
        line[start.offset(line, at)..].starts_with('@')
    };
    let mut names = Vec::new();
    let mut add = |index: usize| {
        let symbol = &all[index];
        names.push(Name {
            name: symbol.name().to_owned(),
            range: symbol.selection(),
            line: line(symbol.selection().start).to_owned(),
        });
    };
    for (index, symbol) in all.iter().enumerate() {
        if below.contains(&index) {
            continue;
        }
        let words = line(symbol.selection().start).trim_start();
        let is_export = words.starts_with("export ");
        let is_default = words.starts_with("export default ");
        if is_library && is_export {
            continue;
        }
        if is_export && !is_default && !is_decorated(symbol.range()) {
            add(index);
        }
        if !symbols.is_type(index, text) || symbol.kind() == INTERFACE {
            continue;
        }
        for member in symbols.members(index) {
            let of = &all[member];
            let modifiers = text.modifiers(of);
            // The server says itself that something private is not used.
            let is_known = modifiers.is_private || of.name().starts_with('#');
            // `[Symbol.iterator]` is used by the language, an override by the base.
            let is_of_others = of.name().starts_with('[') || modifiers.is_override;
            if !is_known && !is_of_others && !is_decorated(of.range()) {
                add(member);
            }
        }
    }
    names
}

fn is_library(package: &str) -> bool {
    let Ok(package) = serde_json::from_str::<Value>(package) else {
        return false;
    };
    let says = |key: &str| package.get(key).is_some();
    let is_private = package["private"].as_bool() == Some(true);
    !is_private
        && ["main", "module", "exports", "types", "typings"]
            .iter()
            .any(|key| says(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "\
export const used = 1, other = 2;
const own = 3;
export default function page() {}
@Injectable()
export class Service {
  private alpha = 1;
  #beta = 2;
  gamma = 3;
  @Input() delta = 4;
  override epsilon() {}
  [Symbol.iterator]() {}
  phi() {}
}
export interface Shape {
  size: number;
}
class Local {
  eta = 1;
}
";

    fn place(line: u32, start: usize, end: usize) -> Value {
        json!({"start": {"line": line, "character": start}, "end": {"line": line, "character": end}})
    }

    /// The symbol of a word of a line, with its members.
    fn symbol(line: u32, from: &str, name: &str, kind: u64, children: Vec<Value>) -> Value {
        let of = TEXT.lines().nth(line as usize).expect("the line");
        let (start, at) = (
            of.find(from).expect("the start"),
            of.find(name).expect("the name"),
        );
        json!({
            "name": name, "kind": kind, "children": children,
            "range": place(line, start, of.len()),
            "selectionRange": place(line, at, at + name.len()),
        })
    }

    fn symbols() -> Symbols {
        let service = vec![
            symbol(5, "private", "alpha", 7, Vec::new()),
            symbol(6, "#beta", "#beta", 7, Vec::new()),
            symbol(7, "gamma", "gamma", 7, Vec::new()),
            symbol(8, "@", "delta", 7, Vec::new()),
            symbol(9, "override", "epsilon", 6, Vec::new()),
            symbol(10, "[", "[Symbol.iterator]", 6, Vec::new()),
            symbol(11, "phi", "phi", 6, Vec::new()),
        ];
        let mut of_service = symbol(4, "export", "Service", 5, service);
        of_service["range"]["start"] = json!({"line": 3, "character": 0});
        let answer = json!([
            symbol(0, "used", "used", 14, Vec::new()),
            symbol(1, "own", "own", 14, Vec::new()),
            symbol(2, "export", "page", 12, Vec::new()),
            of_service,
            symbol(
                13,
                "export",
                "Shape",
                11,
                vec![symbol(14, "size", "size", 7, Vec::new())]
            ),
            symbol(
                16,
                "class",
                "Local",
                5,
                vec![symbol(17, "eta", "eta", 7, Vec::new())]
            ),
        ]);
        Symbols::of(&answer)
    }

    fn found(is_library: bool) -> Vec<String> {
        let text = Text::new(TEXT.to_owned());
        let names = names(&symbols(), &text, is_library).into_iter();
        names.map(|name| name.name).collect()
    }

    /// N43: the exports and the members of the classes are asked about, without the ones that a decorator, a base or the
    /// name of a file uses; of a library only what it does not export.
    #[test]
    fn n43_the_names_whose_usages_are_asked_for() {
        assert_eq!(found(false), ["used", "gamma", "phi", "Shape", "eta"]);
        assert_eq!(found(true), ["eta"]);
    }

    #[test]
    fn n43_a_library_says_what_others_import() {
        assert!(is_library("{\"exports\": {\".\": \"./a.js\"}}"));
        assert!(is_library("{\"main\": \"a.js\", \"private\": false}"));
        assert!(!is_library("{\"main\": \"a.js\", \"private\": true}"));
        assert!(!is_library("{\"name\": \"app\"}"));
        assert!(!is_library("no JSON"));
    }

    /// N43: after a change of the text a name is where its line went, and nowhere when the line changed or is there twice.
    #[test]
    fn n43_the_names_go_with_their_lines() {
        let name = |line: u32, of: &str| Name {
            name: "x".into(),
            range: Range::new(Position::new(line, 13), Position::new(line, 14)),
            line: of.into(),
        };
        let names = vec![
            name(0, "export const x = 1;"),
            name(1, "export const y = 1;"),
            name(2, "export const z = 1;"),
        ];
        let text = "\nexport const x = 1;\nexport const y = 2;\nexport const z = 1;\nexport const z = 1;\n";
        assert_eq!(moved(names.clone(), text), [name(1, "export const x = 1;")]);
        let same = "export const x = 1;\nexport const y = 1;\nexport const z = 1;\n";
        assert_eq!(moved(names.clone(), same), names);
    }
}

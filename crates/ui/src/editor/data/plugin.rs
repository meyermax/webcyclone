//! The plugin `data-files` (L3, docs/decisions/0207): what is wrong in a file of JSON, its keys for Structure, and what its
//! schema says: the completion, the words under the pointer, the values that cannot be. The rules are in
//! `webcyclone_core::data_files`.

use std::{cell::RefCell, collections::HashMap, path::PathBuf, sync::Arc};

use regex::Regex;
use webcyclone_core::{
    SettingsStore,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        diagnostics::{Diagnostic, DiagnosticTag, Severity},
        document_handler::DocumentHandler,
        documents::{Document, DocumentEvent},
        errors::ApiError,
        languages::{
            CompletionEdit, CompletionItem, DocumentSymbol, Feature, HoverText, LanguageProvider,
            SymbolKind,
        },
        listeners::{DocumentListener, ProjectListener},
        manifest::{Contribution, Manifest, StringResource},
        positions::Lines,
        project::ProjectEvent,
        project_handler::ProjectHandler,
        settings::{Setting, SettingChoice},
        settings_handler::SettingsHandler,
        values::{Value as Of, ValueKind},
    },
    data_files::{
        Id, LONGEST, Parsed, Tree, Value, complete, json,
        schema::Described,
        store::{ALWAYS, ASK, NETWORK, NEVER, Schemas},
    },
};

use super::words;
use crate::{
    bell::Bell,
    editor::language::simple::{Rules, Simple},
    projects,
};

pub const PLUGIN: &str = "data-files";
const PROVIDER: &str = "data-files.documents";
const LANGUAGES: [&str; 2] = ["json", "jsonc"];
const TRIGGERS: [&str; 3] = ["\"", ":", " "];
/// More of them nobody reads.
const MOST_SYMBOLS: usize = 5_000;
const MOST_PROBLEMS: usize = 1_000;

/// What the plugin and the window of its project share.
#[derive(Clone)]
pub struct Parts {
    pub schemas: Schemas,
    bell: Arc<std::sync::Mutex<Bell>>,
}

impl Parts {
    /// The window hears from now on when a schema came.
    pub fn connect(&self, bell: &Bell) {
        let mut own = self
            .bell
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *own = bell.clone();
    }
}

/// `data`: where the files of the program are.
pub fn plugin(
    host: Host,
    settings: SettingsStore,
    root: PathBuf,
    data: Option<PathBuf>,
) -> (Plugin, Parts) {
    let bell: Arc<std::sync::Mutex<Bell>> = Arc::default();
    let (rings, of_the_news) = (bell.clone(), host.clone());
    let news = move |schemas: &Schemas| {
        publish_all(&of_the_news, schemas);
        let bell = rings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        bell.ring();
    };
    let aside: fn(Box<dyn FnOnce() + Send>) = |work| projects::aside(work);
    let schemas = Schemas::new(host.clone(), settings, root, data, aside, news);
    let parts = Parts {
        schemas: schemas.clone(),
        bell,
    };
    let handler = Arc::new(Handler {
        host: host.clone(),
        schemas: schemas.clone(),
    });
    let plugin = Plugin {
        manifest: Manifest {
            id: PLUGIN.into(),
            name_key: "editor.data.title".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            api_version: VERSION.into(),
            contributions: contributions(),
            strings: vec![StringResource {
                locale: "en".into(),
                toml: include_str!("../../../locales/editor/data.en.toml").into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            document_handler: Some(handler.clone()),
            project_handler: Some(handler.clone()),
            settings_handler: Some(handler),
            language_handler: Some(Arc::new(Simple(DataRules { host, schemas }))),
            ..Handlers::default()
        },
    };
    (plugin, parts)
}

fn contributions() -> Vec<Contribution> {
    let choice = |value: &str, title: &str| SettingChoice {
        value: value.into(),
        title_key: title.into(),
    };
    vec![
        LanguageProvider {
            id: PROVIDER.into(),
            languages: LANGUAGES.map(str::to_owned).into(),
            features: vec![
                Feature::Completion,
                Feature::Hover,
                Feature::DocumentSymbols,
            ],
            completion_triggers: TRIGGERS.map(str::to_owned).into(),
            signature_triggers: Vec::new(),
        }
        .into(),
        DocumentListener {
            languages: LANGUAGES.map(str::to_owned).into(),
            selections: false,
        }
        .into(),
        ProjectListener { file_changes: true }.into(),
        Setting {
            key: NETWORK.into(),
            kind: ValueKind::Text,
            default: Of::Text(ASK.into()),
            description_key: "editor.data.settings.network".into(),
            choices: vec![
                choice(ASK, "editor.data.settings.ask"),
                choice(ALWAYS, "editor.data.settings.always"),
                choice(NEVER, "editor.data.settings.never"),
            ],
            program: false,
        }
        .into(),
    ]
}

/// The text of a document as a tree; `None`: it is of another language.
fn parsed(language: &str, text: &str) -> Option<Parsed> {
    match language {
        "json" | "jsonc" => Some(json::parse(text, language == "jsonc")),
        _ => None,
    }
}

/// Whether a text is of a regular expression of a schema; the ones that Rust does not read say nothing. The same few are
/// asked for every key.
fn matches(pattern: &str, text: &str) -> Option<bool> {
    const MOST: usize = 500;
    thread_local! {
        static READ: RefCell<HashMap<String, Option<Regex>>> = RefCell::default();
    }
    READ.with_borrow_mut(|read| {
        if read.len() > MOST {
            read.clear();
        }
        let known = read
            .entry(pattern.to_owned())
            .or_insert_with(|| Regex::new(pattern).ok());
        known.as_ref().map(|known| known.is_match(text))
    })
}

fn publish_all(host: &Host, schemas: &Schemas) {
    for document in host.documents.open_documents() {
        if LANGUAGES.contains(&document.language.as_str()) {
            publish(host, schemas, &document);
        }
    }
}

/// Looks at a document and says what is wrong in it.
fn publish(host: &Host, schemas: &Schemas, document: &Document) {
    let text = host.documents.text(document.path.clone());
    let Some(text) = text.filter(|text| text.text.len() <= LONGEST) else {
        return;
    };
    let Some(parsed) = parsed(&document.language, &text.text) else {
        return;
    };
    let lines = Lines::new(&text.text);
    let of_the_text = parsed.problems.iter().map(|problem| Diagnostic {
        range: lines.range(&text.text, problem.range.clone()),
        severity: words::severity_of(&problem.wrong),
        message: words::of(&problem.wrong),
        code: None,
        source: Some("JSON".into()),
        tags: Vec::new(),
        related: Vec::new(),
    });
    let mut found: Vec<Diagnostic> = of_the_text.take(MOST_PROBLEMS).collect();
    if let Some((address, library)) = schemas.for_file(&document.path, &parsed.tree)
        && let Some(schema) = Described::new(&library, &address, &parsed.tree, matches)
    {
        let flaws = schema.flaws().into_iter();
        found.extend(flaws.map(|flaw| Diagnostic {
            range: lines.range(&text.text, flaw.range(&parsed.tree)),
            severity: Severity::Warning,
            message: words::of_a_flaw(&flaw.what),
            code: None,
            source: Some("JSON Schema".into()),
            tags: match flaw.is_a_warning() {
                true => vec![DiagnosticTag::Deprecated],
                false => Vec::new(),
            },
            related: Vec::new(),
        }));
    }
    let _ = host.diagnostics.publish(
        PROVIDER.into(),
        document.path.clone(),
        Some(text.version),
        found,
    );
}

struct Handler {
    host: Host,
    schemas: Schemas,
}

impl DocumentHandler for Handler {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        match event {
            DocumentEvent::Opened(document) => publish(&self.host, &self.schemas, &document),
            DocumentEvent::Changed(change) => {
                let mut open = self.host.documents.open_documents().into_iter();
                if let Some(document) = open.find(|document| document.path == change.path) {
                    publish(&self.host, &self.schemas, &document);
                }
            }
            DocumentEvent::Closed(path) => {
                self.schemas.closed(&path);
                let nothing = Vec::new();
                let _ = self
                    .host
                    .diagnostics
                    .publish(PROVIDER.into(), path, None, nothing);
            }
            _ => {}
        }
        Box::pin(std::future::ready(Ok(())))
    }
}

impl ProjectHandler for Handler {
    /// A schema of the project is another one, or the project is trusted now.
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        match event {
            ProjectEvent::FilesChanged(files) => {
                let schemas = files.iter().map(|file| file.path.as_str());
                self.schemas
                    .changed(schemas.filter(|path| path.ends_with(".json")));
            }
            ProjectEvent::TrustChanged(true) => self.schemas.follow_the_setting(),
            _ => {}
        }
        Box::pin(std::future::ready(Ok(())))
    }
}

impl SettingsHandler for Handler {
    fn changed(&self, key: String, _: Of) -> BoxFuture<'_, Result<(), ApiError>> {
        if key == NETWORK {
            self.schemas.follow_the_setting();
        }
        Box::pin(std::future::ready(Ok(())))
    }
}

struct DataRules {
    host: Host,
    schemas: Schemas,
}

impl DataRules {
    /// What a question about a place of a file needs: its tree and its schema.
    fn with_the_schema<T>(
        &self,
        path: &str,
        text: &str,
        answer: impl FnOnce(&Tree, &Described<'_>) -> Option<T>,
    ) -> Option<T> {
        let mut open = self.host.documents.open_documents().into_iter();
        let document = open.find(|document| document.path == path)?;
        let tree = parsed(&document.language, text)?.tree;
        let (address, library) = self.schemas.for_file(path, &tree)?;
        answer(&tree, &Described::new(&library, &address, &tree, matches)?)
    }
}

impl Rules for DataRules {
    fn text_of(&self, path: &str) -> Option<String> {
        let text = self.host.documents.text(path.to_owned())?.text;
        (text.len() <= LONGEST).then_some(text)
    }

    fn items<'a>(
        &'a self,
        path: &'a str,
        text: &'a str,
        at: usize,
    ) -> BoxFuture<'a, Vec<CompletionItem>> {
        let found = self.with_the_schema(path, text, |tree, schema| {
            complete::in_json(text, tree, at, schema)
        });
        let items = found
            .map(|found| items(text, at, found))
            .unwrap_or_default();
        Box::pin(std::future::ready(items))
    }

    fn symbols(&self, text: &str) -> Vec<DocumentSymbol> {
        // With comments: Structure shows a file with a mistake too.
        symbols(text, &json::parse(text, true).tree)
    }

    fn hover(&self, path: &str, text: &str, at: usize) -> Option<HoverText> {
        let said = self.with_the_schema(path, text, |tree, schema| {
            complete::said_at(tree, at, schema)
        });
        let (contents, range) = said?;
        let range = Some(Lines::new(text).range(text, range));
        Some(HoverText { contents, range })
    }
}

fn items(text: &str, at: usize, found: complete::Choices) -> Vec<CompletionItem> {
    let lines = Lines::new(text);
    let whole = lines.range(text, found.range.clone());
    // The quote before the word is not a letter of it.
    let typed = text[found.range.start..at.max(found.range.start)].starts_with(['"', '\'']);
    let choices = found.choices.into_iter().enumerate();
    let items = choices.map(|(number, choice)| CompletionItem {
        filter_text: Some(match (typed, choice.is_a_key) {
            (true, _) => format!("\"{}", choice.label),
            (false, _) => choice.label.clone(),
        }),
        label: choice.label,
        kind: match choice.is_a_key {
            true => SymbolKind::Property,
            false => SymbolKind::EnumMember,
        },
        detail: choice.detail,
        origin: None,
        sort_text: Some(format!("{number:04}")),
        edit: Some(CompletionEdit {
            new_text: choice.text,
            insert: whole,
            replace: whole,
        }),
        preselected: false,
        deprecated: choice.is_deprecated,
        data: choice.words.unwrap_or_default(),
    });
    items.collect()
}

/// The keys with what is in them; an item of a list is a symbol when it has keys of its own.
fn symbols(text: &str, tree: &Tree) -> Vec<DocumentSymbol> {
    let lines = Lines::new(text);
    let mut symbols = Vec::new();
    if let Some(root) = tree.root() {
        add_symbols(text, &lines, tree, (root, 0), &mut symbols);
    }
    symbols
}

fn add_symbols(
    text: &str,
    lines: &Lines,
    tree: &Tree,
    (id, depth): (Id, u32),
    symbols: &mut Vec<DocumentSymbol>,
) {
    let mut add = |name: String, own: Id, selection: std::ops::Range<usize>| {
        let range = &tree.nodes[own].range;
        let whole = selection.start.min(range.start)..range.end.max(selection.end);
        symbols.push(DocumentSymbol {
            name,
            detail: detail_of(text, tree, own),
            kind: match &tree.nodes[own].value {
                Value::Object(_) => SymbolKind::Module,
                Value::Array(_) => SymbolKind::Enum,
                _ => SymbolKind::Property,
            },
            depth,
            range: lines.range(text, whole),
            selection: lines.range(text, selection),
        });
        if symbols.len() < MOST_SYMBOLS {
            add_symbols(text, lines, tree, (own, depth + 1), symbols);
        }
    };
    match &tree.nodes[id].value {
        Value::Object(properties) => {
            for property in properties
                .iter()
                .filter(|property| !property.key.is_empty())
            {
                add(
                    property.key.clone(),
                    property.value,
                    property.key_range.clone(),
                );
            }
        }
        Value::Array(items) => {
            for (number, item) in items.iter().enumerate() {
                let node = &tree.nodes[*item];
                if matches!(node.value, Value::Object(_) | Value::Array(_)) {
                    let start = node.range.start;
                    let name = name_of(tree, *item).unwrap_or_else(|| format!("[{number}]"));
                    add(name, *item, start..start + 1);
                }
            }
        }
        _ => {}
    }
}

/// An item of a list by the key that most lists have for it.
fn name_of(tree: &Tree, item: Id) -> Option<String> {
    let own = ["name", "id", "title"].into_iter();
    let mut own = own.filter_map(|key| tree.text(tree.get(item, key)?));
    own.find(|name| !name.is_empty()).map(str::to_owned)
}

/// The value itself when it is short, or how much is in it.
fn detail_of(text: &str, tree: &Tree, id: Id) -> Option<String> {
    const LONGEST: usize = 60;
    let node = &tree.nodes[id];
    match &node.value {
        Value::Object(_) | Value::Nothing => None,
        Value::Array(items) => Some(format!("[{}]", items.len())),
        _ => {
            let own = text[node.range.clone()].lines().next().unwrap_or_default();
            Some(match own.char_indices().nth(LONGEST) {
                Some((end, _)) => format!("{}…", &own[..end]),
                None => own.to_owned(),
            })
        }
    }
}

#[cfg(test)]
mod unit {
    use super::*;

    /// LG-061, NV-78: the keys of a file with what is in them; of a list only the items with keys, by their names.
    #[test]
    fn l3_l23_lg061_the_symbols_of_json() {
        let text = "{\"name\": \"a\", \"on\": {\"push\": [1, {\"name\": \"b\", \"x\": null}, [2]]}, \"\": 1,";
        let found = symbols(text, &json::parse(text, true).tree);
        let found: Vec<_> = found
            .iter()
            .map(|symbol| (symbol.name.as_str(), symbol.detail.as_deref(), symbol.depth))
            .collect();
        assert_eq!(
            found,
            [
                ("name", Some("\"a\""), 0),
                ("on", None, 0),
                ("push", Some("[3]"), 1),
                ("b", None, 2),
                ("name", Some("\"b\""), 3),
                ("x", Some("null"), 3),
                ("[2]", Some("[1]"), 2),
            ]
        );
    }

    #[test]
    fn l3_the_patterns_of_a_schema_are_read_once() {
        assert_eq!(matches("^a+$", "aa"), Some(true));
        assert_eq!(matches("^a+$", "ab"), Some(false));
        assert_eq!(matches("(?!a)", "b"), None, "Rust has no such thing");
    }
}

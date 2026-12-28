//! The plugin `data-files` (L3, L4, docs/decisions/0207): what is wrong in a file of JSON or of YAML, its keys for Structure,
//! and what its schema says: the completion, the words under the pointer, the values that cannot be, the keys that are
//! missing. An alias of YAML leads to its anchor, a name of a pipeline to its job, its step, its variable or its file (G53).
//! The rules are in `webcyclone_core::data_files`.

use std::{cell::RefCell, collections::HashMap, path::PathBuf, sync::Arc};

use regex::Regex;
use rust_i18n::t;
use webcyclone_core::{
    Runtime, SettingsStore,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        diagnostics::{Diagnostic, DiagnosticTag, Severity},
        document_handler::DocumentHandler,
        documents::{Document, DocumentEvent},
        errors::ApiError,
        languages::{
            CompletionEdit, CompletionItem, DocumentSymbol, Feature, HoverText, LanguageProvider,
            Location, SymbolKind, Target,
        },
        listeners::{DocumentListener, ProjectListener},
        manifest::{Contribution, Manifest, StringResource},
        positions::Lines,
        project::ProjectEvent,
        project_handler::ProjectHandler,
        settings::{Setting, SettingChoice},
        settings_handler::SettingsHandler,
        text::{Position, Range},
        values::{Value as Of, ValueKind},
    },
    data_files::{
        Id, LONGEST, Problem, Tree, Value, complete, dotenv,
        fixes::{self, Form},
        json, names,
        pipelines::{self, Kind as Pipeline},
        schema::Described,
        store::{ALWAYS, ASK, NETWORK, NEVER, SCHEMAS, Schemas},
        yaml::{self, Yaml},
    },
};

use super::{envs::Envs, outline, words};
use crate::{
    bell::Bell,
    editor::language::simple::{self, Fix, Rules, Simple},
    projects,
};

pub const PLUGIN: &str = "data-files";
const PROVIDER: &str = "data-files.documents";
/// Whether `a.b.c` that is pasted into a file of YAML becomes keys in each other.
pub const EXPAND_KEYS: &str = "data-files.expand-pasted-keys";
/// Whether the commas, the quotes and the blanks of JSON come by themselves, and the deeper line of YAML.
pub const SMART_TYPING: &str = "data-files.smart-typing";
const LANGUAGES: [&str; 4] = ["json", "jsonc", YAML, DOTENV];
const YAML: &str = "yaml";
const DOTENV: &str = "dotenv";
/// Structure of the languages without a server (L23).
const OUTLINE: &str = "data-files.outline";
/// The variables of the environment that a code asks for (L24).
const VARIABLES: &str = "data-files.variables";
const CODES: [&str; 7] = [
    "typescript",
    "typescriptreact",
    "javascript",
    "javascriptreact",
    "vue",
    "svelte",
    "astro",
];
const TRIGGERS: [&str; 4] = ["\"", ":", " ", "$"];
/// So many files that a pipeline takes in are read.
const MOST_INCLUDED: usize = 20;
/// More of them nobody reads.
const MOST_SYMBOLS: usize = 5_000;
const MOST_PROBLEMS: usize = 1_000;

/// What the plugin and the window of its project share.
#[derive(Clone)]
pub struct Parts {
    pub schemas: Schemas,
    pub envs: Envs,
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
    runtime: &Arc<dyn Runtime>,
    root: PathBuf,
    data: Option<PathBuf>,
) -> (Plugin, Parts) {
    let envs = Envs::new(host.clone(), runtime.clone());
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
        envs: envs.clone(),
        bell,
    };
    let handler = Arc::new(Handler {
        host: host.clone(),
        schemas: schemas.clone(),
        envs: envs.clone(),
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
            author: None,
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            document_handler: Some(handler.clone()),
            project_handler: Some(handler.clone()),
            settings_handler: Some(handler),
            language_handler: Some(Arc::new(Simple(DataRules {
                host,
                schemas,
                envs,
            }))),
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
    let switch = |key: &str, description_key: &str| -> Contribution {
        Setting {
            key: key.into(),
            kind: ValueKind::Boolean,
            default: Of::Boolean(true),
            description_key: description_key.into(),
            choices: Vec::new(),
            program: false,
        }
        .into()
    };
    vec![
        LanguageProvider {
            id: PROVIDER.into(),
            languages: LANGUAGES.map(str::to_owned).into(),
            features: vec![
                Feature::Completion,
                Feature::Hover,
                Feature::Declaration,
                Feature::Usages,
                Feature::Rename,
                Feature::CodeActions,
                Feature::DocumentSymbols,
            ],
            completion_triggers: TRIGGERS.map(str::to_owned).into(),
            signature_triggers: Vec::new(),
        }
        .into(),
        LanguageProvider {
            id: OUTLINE.into(),
            languages: outline::LANGUAGES.map(str::to_owned).into(),
            features: vec![Feature::DocumentSymbols],
            completion_triggers: Vec::new(),
            signature_triggers: Vec::new(),
        }
        .into(),
        LanguageProvider {
            id: VARIABLES.into(),
            languages: CODES.map(str::to_owned).into(),
            features: vec![Feature::Declaration],
            completion_triggers: Vec::new(),
            signature_triggers: Vec::new(),
        }
        .into(),
        DocumentListener {
            languages: LANGUAGES
                .iter()
                .chain(&CODES)
                .map(|it| (*it).to_owned())
                .collect(),
            selections: false,
        }
        .into(),
        ProjectListener { file_changes: true }.into(),
        switch(EXPAND_KEYS, "editor.data.settings.expand_keys"),
        switch(SMART_TYPING, "editor.data.settings.smart_typing"),
        Setting {
            key: SCHEMAS.into(),
            kind: ValueKind::Texts,
            default: Of::Texts(Vec::new()),
            description_key: "editor.data.settings.schemas".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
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

/// A file that was read.
enum File {
    Json(Tree),
    Yaml(Yaml),
}

impl File {
    /// With what is wrong in the text; `None`: it is of another language.
    fn read(language: &str, text: &str) -> Option<(Self, Vec<Problem>)> {
        match language {
            "json" | "jsonc" => {
                let parsed = json::parse(text, language == "jsonc");
                Some((Self::Json(parsed.tree), parsed.problems))
            }
            YAML => {
                let mut file = yaml::parse(text);
                let problems = std::mem::take(&mut file.problems);
                Some((Self::Yaml(file), problems))
            }
            _ => None,
        }
    }

    fn trees(&self) -> Vec<&Tree> {
        match self {
            Self::Json(tree) => vec![tree],
            Self::Yaml(file) => file
                .documents
                .iter()
                .map(|document| &document.tree)
                .collect(),
        }
    }

    /// The address of a schema that a comment has.
    fn named<'a>(&self, text: &'a str) -> Option<&'a str> {
        match self {
            Self::Json(_) => None,
            Self::Yaml(_) => yaml::schema_in_a_comment(text),
        }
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
    let look = schemas.begin_to_look();
    let text = host.documents.text(document.path.clone());
    let Some(text) = text.filter(|text| text.text.len() <= LONGEST) else {
        return;
    };
    let Some(found) = what_is_wrong(schemas, document, &text.text) else {
        return;
    };
    schemas.say(&document.path, look, || {
        let (path, version) = (document.path.clone(), Some(text.version));
        let _ = host
            .diagnostics
            .publish(PROVIDER.into(), path, version, found);
    });
}

/// `None`: the file is of a language that is not looked at.
fn what_is_wrong(schemas: &Schemas, document: &Document, text: &str) -> Option<Vec<Diagnostic>> {
    if document.language == DOTENV {
        let lines = Lines::new(text);
        let problems = dotenv::parse(text).1.into_iter();
        let found = problems.map(|problem| Diagnostic {
            range: lines.range(text, problem.range),
            severity: Severity::Warning,
            message: words::of(&problem.wrong, DOTENV),
            code: None,
            source: Some(".env".into()),
            tags: Vec::new(),
            related: Vec::new(),
        });
        return Some(found.take(MOST_PROBLEMS).collect());
    }
    let (file, problems) = File::read(&document.language, text)?;
    let source = if document.language == YAML {
        "YAML"
    } else {
        "JSON"
    };
    let lines = Lines::new(text);
    let of_the_text = problems.iter().map(|problem| Diagnostic {
        range: lines.range(text, problem.range.clone()),
        severity: words::severity_of(&problem.wrong),
        message: words::of(&problem.wrong, &document.language),
        code: None,
        source: Some(source.into()),
        tags: Vec::new(),
        related: Vec::new(),
    });
    let mut found: Vec<Diagnostic> = of_the_text.take(MOST_PROBLEMS).collect();
    let trees = file.trees();
    if let Some(kind) = Pipeline::of(&document.path).filter(|_| document.language == YAML) {
        let source = match kind {
            Pipeline::GitLab => "GitLab CI",
            Pipeline::Workflow | Pipeline::Action => "GitHub Actions",
        };
        let flaws = trees
            .iter()
            .flat_map(|tree| pipelines::flaws(kind, text, tree));
        found.extend(flaws.map(|flaw| Diagnostic {
            range: lines.range(text, flaw.range),
            severity: Severity::Warning,
            message: words::of_a_fault(&flaw.fault),
            code: None,
            source: Some(source.into()),
            tags: Vec::new(),
            related: Vec::new(),
        }));
    }
    let named = file.named(text);
    let of_the_documents = schemas.for_file(&document.path, trees.iter().copied(), named);
    for (tree, schema) in trees.into_iter().zip(of_the_documents) {
        let Some((address, library)) = schema else {
            continue;
        };
        let Some(schema) = Described::new(&library, &address, tree, matches) else {
            continue;
        };
        let flaws = schema.flaws().into_iter();
        found.extend(flaws.map(|flaw| Diagnostic {
            range: lines.range(text, flaw.range(tree)),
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
    Some(found)
}

struct Handler {
    host: Host,
    schemas: Schemas,
    envs: Envs,
}

impl Handler {
    /// A document is open or has another text.
    fn look_at(&self, document: &Document, is_new: bool) {
        let is_a_code = CODES.contains(&document.language.as_str());
        if is_a_code {
            if is_new {
                self.envs.look_for(&document.path);
            }
            return;
        }
        if document.language == DOTENV && !is_new {
            self.envs.changed(std::iter::once(document.path.as_str()));
        }
        publish(&self.host, &self.schemas, document);
    }
}

impl DocumentHandler for Handler {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        match event {
            DocumentEvent::Opened(document) => self.look_at(&document, true),
            DocumentEvent::Changed(change) => {
                let mut open = self.host.documents.open_documents().into_iter();
                if let Some(document) = open.find(|document| document.path == change.path) {
                    self.look_at(&document, false);
                }
            }
            DocumentEvent::Closed(path) => {
                let look = self.schemas.begin_to_look();
                self.schemas.closed(&path);
                self.schemas.say(&path, look, || {
                    let (path, nothing) = (path.clone(), Vec::new());
                    let diagnostics = &self.host.diagnostics;
                    let _ = diagnostics.publish(PROVIDER.into(), path, None, nothing);
                });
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
                let paths = || files.iter().map(|file| file.path.as_str());
                self.envs.changed(paths());
                self.schemas
                    .changed(paths().filter(|path| path.ends_with(".json")));
            }
            ProjectEvent::TrustChanged(true) => self.schemas.follow_the_setting(),
            _ => {}
        }
        Box::pin(std::future::ready(Ok(())))
    }
}

impl SettingsHandler for Handler {
    fn changed(&self, key: String, _: Of) -> BoxFuture<'_, Result<(), ApiError>> {
        match key.as_str() {
            NETWORK => self.schemas.follow_the_setting(),
            SCHEMAS => publish_all(&self.host, &self.schemas),
            _ => {}
        }
        Box::pin(std::future::ready(Ok(())))
    }
}

struct DataRules {
    host: Host,
    schemas: Schemas,
    envs: Envs,
}

impl DataRules {
    /// The items for the parts of a file of YAML that may be named at a byte, also the ones of the files it takes in.
    async fn names(&self, path: &str, text: &str, at: usize) -> Vec<CompletionItem> {
        if self.language_of(path).as_deref() != Some(YAML) {
            return Vec::new();
        }
        let file = yaml::parse(text);
        let Some(document) = file.at(at) else {
            return Vec::new();
        };
        let mut others = Vec::new();
        if let Some(asked) = complete::asked_in_yaml(path, text, document, at) {
            for (_, _, tree) in self.included(path, &document.tree).await {
                others.extend(names::of_another(&tree, asked));
            }
        }
        let found = complete::names_in_yaml(path, text, document, at, others);
        found
            .map(|found| items(text, at, found))
            .unwrap_or_default()
    }

    /// The files of the project that a file of GitLab takes in, and the ones that they do, with their texts.
    async fn included(&self, path: &str, tree: &Tree) -> Vec<(String, String, Tree)> {
        let mut waiting = pipelines::included(tree).0;
        let mut found: Vec<(String, String, Tree)> = Vec::new();
        let mut next = 0;
        while next < waiting.len() && next < MOST_INCLUDED {
            let own = waiting[next].clone();
            next += 1;
            // One that is not there says nothing of the names.
            let Ok(text) = self.host.documents.read(own.clone()).await else {
                continue;
            };
            for document in yaml::parse(&text).documents {
                for one in pipelines::included(&document.tree).0 {
                    if one != path && !waiting.contains(&one) {
                        waiting.push(one);
                    }
                }
                found.push((own.clone(), text.clone(), document.tree));
            }
        }
        found
    }

    /// The names of the expressions and of the variables of a pipeline at a byte; `None`: it is another place.
    fn of_a_pipeline(&self, path: &str, text: &str, at: usize) -> Option<Vec<CompletionItem>> {
        let kind = Pipeline::of(path)?;
        let file = yaml::parse(text);
        let (range, names) = pipelines::offers(kind, text, &file.at(at)?.tree, at)?;
        let choices = names.into_iter().map(|name| complete::Choice {
            text: match name.is_a_function {
                true => format!("{}(", name.name),
                false => name.name.clone(),
            },
            label: name.name,
            is_a_key: true,
            detail: None,
            words: name.words.map(str::to_owned),
            is_deprecated: false,
        });
        let choices = choices.collect();
        Some(items(text, at, complete::Choices { range, choices }))
    }

    /// The first of the files that a value may lead to.
    async fn file_at(&self, path: &str, tree: &Tree, at: usize) -> Option<Location> {
        for own in pipelines::files_at(path, tree, at) {
            if self.host.documents.read(own.clone()).await.is_ok() {
                let start = Position::new(0, 0);
                return Some(Location {
                    path: own,
                    range: Range::at(start),
                });
            }
        }
        None
    }

    /// The place of a job or of a stage in the files that this one takes in.
    async fn in_the_included(&self, path: &str, tree: &Tree, at: usize) -> Option<Location> {
        let id = tree.at(at)?;
        let (name, asked) = (tree.text(id)?, names::asked(path, tree, id)?);
        for (own, text, other) in self.included(path, tree).await {
            let mut parts = names::of_another(&other, asked).into_iter();
            if let Some(part) = parts.find(|part| part.name == name) {
                let range = Lines::new(&text).range(&text, part.range);
                return Some(Location { path: own, range });
            }
        }
        None
    }

    fn language_of(&self, path: &str) -> Option<String> {
        let mut open = self.host.documents.open_documents().into_iter();
        let document = open.find(|document| document.path == path)?;
        Some(document.language)
    }

    /// Asks the schema of the document of a file that a byte is in.
    fn with_the_schema<T>(
        &self,
        path: &str,
        text: &str,
        at: usize,
        answer: impl FnOnce(&File, usize, &Described<'_>) -> Option<T>,
    ) -> Option<T> {
        let (file, _) = File::read(&self.language_of(path)?, text)?;
        let number = match &file {
            File::Json(_) => 0,
            File::Yaml(file) => {
                let mut documents = file.documents.iter().rev();
                let after = documents.position(|document| document.range.start <= at)?;
                file.documents.len() - 1 - after
            }
        };
        let trees = file.trees();
        let named = file.named(text);
        let found = self.schemas.for_file(path, trees.iter().copied(), named);
        let (address, library) = found.into_iter().nth(number)??;
        let schema = Described::new(&library, &address, trees[number], matches)?;
        answer(&file, number, &schema)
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
        if self.language_of(path).as_deref() == Some(DOTENV) {
            let items = variables_of_the_file(text, at);
            return Box::pin(std::future::ready(items));
        }
        if let Some(items) = self.of_a_pipeline(path, text, at) {
            return Box::pin(std::future::ready(items));
        }
        let found = self.with_the_schema(path, text, at, |file, number, schema| match file {
            File::Json(tree) => complete::in_json(text, tree, at, schema),
            File::Yaml(file) => complete::in_yaml(text, &file.documents[number], at, schema),
        });
        let mut items = found
            .map(|found| items(text, at, found))
            .unwrap_or_default();
        Box::pin(async move {
            // The parts of the file itself come before the words of the schema.
            items.splice(..0, self.names(path, text, at).await);
            for (number, item) in items.iter_mut().enumerate() {
                item.sort_text = Some(format!("{number:04}"));
            }
            items
        })
    }

    fn symbols(&self, path: &str, text: &str) -> Vec<DocumentSymbol> {
        let language = self.language_of(path).unwrap_or_default();
        if outline::LANGUAGES.contains(&language.as_str()) {
            return outline::symbols(&language, text);
        }
        let lines = Lines::new(text);
        if language == DOTENV {
            let variables = dotenv::parse(text).0.into_iter();
            let symbols = variables.take(MOST_SYMBOLS).map(|one| DocumentSymbol {
                range: lines.range(text, one.range.start..one.value.end.max(one.range.end)),
                selection: lines.range(text, one.range),
                name: one.name,
                detail: None,
                kind: SymbolKind::Constant,
                depth: 0,
            });
            return symbols.collect();
        }
        let Some((file, _)) = File::read(&language, text) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        for tree in file.trees() {
            if let Some(root) = tree.root() {
                add_symbols(text, &lines, tree, (root, 0), &mut found);
            }
        }
        found
    }

    fn hover(&self, path: &str, text: &str, at: usize) -> Option<HoverText> {
        if let Some(kind) = Pipeline::of(path) {
            let file = yaml::parse(text);
            let known = pipelines::name_at(kind, text, &file.at(at)?.tree, at);
            if let Some((range, name)) = known {
                let said = match name.words {
                    Some(words) => format!("**{}**\n\n{words}", name.name),
                    // The line that the file has it on.
                    None => {
                        let line = text[name.range.start..].lines().next()?;
                        format!("```yaml\n{}\n```", line.trim_end())
                    }
                };
                return Some(HoverText {
                    contents: said,
                    range: Some(Lines::new(text).range(text, range)),
                });
            }
        }
        let said = self.with_the_schema(path, text, at, |file, number, schema| {
            complete::said_at(file.trees()[number], at, schema)
        });
        let (contents, range) = said?;
        let range = Some(Lines::new(text).range(text, range));
        Some(HoverText { contents, range })
    }

    /// An alias leads to its anchor, an anchor to its aliases, the name of a job or of a service to itself.
    fn places(
        &self,
        path: &str,
        text: &str,
        at: usize,
        target: Target,
    ) -> Vec<std::ops::Range<usize>> {
        if self.language_of(path).as_deref() == Some(DOTENV) {
            let name = dotenv::name_in_a_value(text, at).filter(|_| target == Target::Declaration);
            let name = name.map(|range| &text[range]);
            let variables = dotenv::parse(text).0.into_iter();
            let found = variables.filter(|one| Some(one.name.as_str()) == name);
            return found.map(|one| one.range).collect();
        }
        let file = yaml::parse(text);
        let Some(named) = file.named_at(at) else {
            let Some(document) = file.at(at) else {
                return Vec::new();
            };
            let tree = &document.tree;
            if target == Target::Usages {
                return names::places_of(path, text, tree, at);
            }
            if target != Target::Declaration {
                return Vec::new();
            }
            let named = Pipeline::of(path);
            let named = named.and_then(|kind| pipelines::name_at(kind, text, tree, at));
            let named = named.map(|(_, name)| name.range);
            let named = named.filter(|range| !range.is_empty());
            let part = named.or_else(|| names::part_at(path, tree, at));
            return part.into_iter().collect();
        };
        let anchor = file.anchor_of(named).unwrap_or(named);
        let aliases = file.aliases_of(anchor).map(|alias| alias.range.clone());
        match target {
            Target::Usages => std::iter::once(anchor.range.clone())
                .chain(aliases)
                .collect(),
            _ => vec![anchor.range.clone()],
        }
    }

    /// The name of a variable in a code leads to the files that have it.
    fn locations<'a>(
        &'a self,
        path: &'a str,
        text: &'a str,
        at: usize,
        target: Target,
    ) -> BoxFuture<'a, Vec<Location>> {
        Box::pin(async move {
            let is_a_code = self
                .language_of(path)
                .is_some_and(|language| CODES.contains(&language.as_str()));
            if is_a_code {
                return match dotenv::name_in_code(text, at) {
                    Some(name) => self.envs.places_of(path, &text[name]).await,
                    None => Vec::new(),
                };
            }
            let found = simple::in_the_file(path, text, self.places(path, text, at, target));
            if !found.is_empty() || target != Target::Declaration {
                return found;
            }
            let is_yaml = self.language_of(path).as_deref() == Some(YAML);
            let file = yaml::parse(if is_yaml { text } else { "" });
            let Some(document) = file.at(at) else {
                return found;
            };
            let file = self.file_at(path, &document.tree, at).await;
            let there = match file {
                Some(file) => Some(file),
                None => self.in_the_included(path, &document.tree, at).await,
            };
            there.into_iter().collect()
        })
    }

    fn name_at(&self, path: &str, text: &str, at: usize) -> Option<Vec<std::ops::Range<usize>>> {
        let file = yaml::parse(text);
        let Some(named) = file.named_at(at) else {
            // A job, a stage, a service: with every value that names it.
            let mut places = names::places_of(path, text, &file.at(at)?.tree, at);
            let is_here = |place: &std::ops::Range<usize>| place.start <= at && at <= place.end;
            let own = places.iter().position(is_here)?;
            places.swap(0, own);
            return Some(places);
        };
        let anchor = file.anchor_of(named).unwrap_or(named);
        let mut places = vec![anchor.range.clone()];
        places.extend(file.aliases_of(anchor).map(|alias| alias.range.clone()));
        let own = places.iter().position(|place| *place == named.range)?;
        places.swap(0, own);
        Some(places)
    }

    fn fixes(&self, path: &str, text: &str, part: std::ops::Range<usize>) -> Vec<Fix> {
        let at = part.start;
        let added = self.with_the_schema(path, text, at, |file, number, schema| {
            let form = match file {
                File::Json(_) => Form::Json,
                File::Yaml(_) => Form::Yaml,
            };
            fixes::missing(form, text, file.trees()[number], at, schema)
        });
        let fix = added.map(|added| Fix {
            title: t!("editor.data.add_missing", keys = added.keys.join(", ")).into_owned(),
            edits: vec![(added.range, added.text)],
        });
        fix.into_iter().collect()
    }
}

/// The names that a value of a file `.env` may have in it: `${NAME}`.
fn variables_of_the_file(text: &str, at: usize) -> Vec<CompletionItem> {
    let Some(name) = dotenv::name_in_a_value(text, at) else {
        return Vec::new();
    };
    let variables = dotenv::parse(text).0.into_iter();
    let choices = variables.map(|one| complete::Choice {
        text: one.name.clone(),
        label: one.name,
        is_a_key: true,
        detail: None,
        words: None,
        is_deprecated: false,
    });
    let found = complete::Choices {
        range: name,
        choices: choices.collect(),
    };
    items(text, at, found)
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
            let node = &tree.nodes[id].range;
            // The ones that `<<` brings are symbols where they are written.
            let own = properties.iter().filter(|property| {
                !property.key.is_empty() && node.contains(&property.key_range.start)
            });
            for property in own {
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
        let tree = json::parse(text, true).tree;
        let mut found = Vec::new();
        add_symbols(text, &Lines::new(text), &tree, (0, 0), &mut found);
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

//! What the texts in the languages of plugins declare, for the window Structure and File Structure (PL-11, docs/decisions/
//! 0215). A grammar looks at a text once it rests, and the windows ask when they like: a question about a version that the
//! grammar has not looked at yet waits for it a little.

use std::{
    collections::HashMap,
    ops::Range,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use webcyclone_core::{
    Registry, Runtime, TrustLevel,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        documents::Document,
        errors::ApiError,
        languages::{DocumentSymbol, Feature, LanguageProvider, SymbolKind},
        manifest::{Manifest, StringResource},
        positions::Lines,
    },
};

use super::Symbol;
use crate::editor::language::simple::{Rules, Simple};

/// The plugin of the program that answers for the languages of the plugins.
pub const PLUGIN: &str = "grammars";
const PROVIDER: &str = "grammars.structure";
/// A question waits so long for a grammar that has not looked at the text: it looks a moment after the last key.
const LONGEST: Duration = Duration::from_secs(3);

type Symbols = Arc<Vec<DocumentSymbol>>;

/// The declarations of the open texts by the names of their documents. A clone is the same.
#[derive(Clone, Default)]
pub struct Declared(Arc<Mutex<HashMap<String, OfAText>>>);

#[derive(Default)]
struct OfAText {
    /// The version the grammar looked at last.
    known: Option<(u32, Symbols)>,
    waiting: Vec<(u32, async_channel::Sender<Symbols>)>,
}

impl Declared {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, OfAText>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The grammar has looked at a version of a text.
    pub fn say(&self, path: &str, version: u32, symbols: Vec<DocumentSymbol>) {
        let symbols = Arc::new(symbols);
        let mut texts = self.lock();
        let text = texts.entry(path.to_owned()).or_default();
        text.known = Some((version, symbols.clone()));
        text.waiting.retain(|(wanted, answer)| {
            let is_answered = *wanted <= version;
            if is_answered {
                // Who asked may be gone.
                let _ = answer.try_send(symbols.clone());
            }
            !is_answered
        });
    }

    /// The texts that are open; who waits for another one hears of nothing.
    pub fn keep(&self, is_open: impl Fn(&str) -> bool) {
        self.lock().retain(|path, _| is_open(path));
    }

    /// What a version of a text declares, or an answer to wait for.
    fn of(&self, path: &str, version: u32) -> Result<Symbols, async_channel::Receiver<Symbols>> {
        let mut texts = self.lock();
        let text = texts.entry(path.to_owned()).or_default();
        if let Some((known, symbols)) = &text.known
            && *known >= version
        {
            return Ok(symbols.clone());
        }
        let (answer, waiting) = async_channel::bounded(1);
        text.waiting.retain(|(_, answer)| !answer.is_closed());
        text.waiting.push((version, answer));
        Err(waiting)
    }
}

/// The declarations as the contract has them: each inside of the ones around it.
pub fn symbols_of(text: &str, symbols: &[Symbol]) -> Vec<DocumentSymbol> {
    let lines = Lines::new(text);
    let mut around: Vec<usize> = Vec::new();
    let is_whole = |range: &Range<usize>| text.get(range.clone()).is_some();
    let symbols = symbols
        .iter()
        .filter(|symbol| is_whole(&symbol.range) && is_whole(&symbol.name));
    let symbols = symbols.map(|symbol| {
        around.retain(|end| *end >= symbol.range.end && *end > symbol.range.start);
        let depth = around.len() as u32;
        around.push(symbol.range.end);
        DocumentSymbol {
            name: one_line(&text[symbol.name.clone()]),
            detail: None,
            kind: kind_of(&symbol.kind),
            depth,
            range: lines.range(text, symbol.range.clone()),
            selection: lines.range(text, symbol.name.clone()),
        }
    });
    symbols.collect()
}

/// A name of several lines is shown by its words.
fn one_line(name: &str) -> String {
    const MOST: usize = 200;
    let words: Vec<&str> = name.split_whitespace().collect();
    words.join(" ").chars().take(MOST).collect()
}

/// The kind of a declaration by its capture, as the files `tags.scm` name them: `definition.function`.
fn kind_of(capture: &str) -> SymbolKind {
    let own = capture.strip_prefix("definition.").unwrap_or_default();
    match own.split('.').next().unwrap_or_default() {
        "function" | "macro" => SymbolKind::Function,
        "method" => SymbolKind::Method,
        "constructor" => SymbolKind::Constructor,
        "class" | "struct" | "union" | "object" => SymbolKind::Class,
        "interface" | "trait" => SymbolKind::Interface,
        "module" | "namespace" | "package" => SymbolKind::Module,
        "enum" => SymbolKind::Enum,
        "type" => SymbolKind::TypeAlias,
        "field" | "property" => SymbolKind::Property,
        "constant" => SymbolKind::Constant,
        "var" | "variable" => SymbolKind::Variable,
        _ => SymbolKind::Text,
    }
}

/// How the windows ask.
struct OfGrammars {
    host: Host,
    declared: Declared,
    runtime: Arc<dyn Runtime>,
}

impl Rules for OfGrammars {
    fn text_of(&self, path: &str) -> Option<String> {
        Some(self.host.documents.text(path.to_owned())?.text)
    }

    fn symbols(&self, _: &str, _: &str) -> Vec<DocumentSymbol> {
        Vec::new()
    }

    fn symbols_of_a_version<'a>(
        &'a self,
        document: &'a Document,
        _: &'a str,
    ) -> BoxFuture<'a, Vec<DocumentSymbol>> {
        Box::pin(async move {
            let waiting = match self.declared.of(&document.path, document.version) {
                Ok(symbols) => return symbols.to_vec(),
                Err(waiting) => waiting,
            };
            let answer = async { waiting.recv().await.ok() };
            let too_long = async {
                self.runtime.timer(LONGEST).await;
                None
            };
            let symbols = futures_lite::future::or(answer, too_long).await;
            symbols.map(|symbols| symbols.to_vec()).unwrap_or_default()
        })
    }
}

/// The languages whose grammars say what a text declares are these from now on: the windows ask about their files.
pub fn answers_for(
    registry: &Registry,
    host: &Host,
    runtime: &Arc<dyn Runtime>,
    declared: &Declared,
    languages: Vec<String>,
) -> Result<(), ApiError> {
    // There is none before the first such language.
    let _ = registry.unregister(PLUGIN);
    if languages.is_empty() {
        return Ok(());
    }
    let provider = LanguageProvider {
        id: PROVIDER.into(),
        languages,
        features: vec![Feature::DocumentSymbols],
        completion_triggers: Vec::new(),
        signature_triggers: Vec::new(),
    };
    let plugin = Plugin {
        manifest: Manifest {
            id: PLUGIN.into(),
            name_key: "name".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            api_version: VERSION.into(),
            contributions: vec![provider.into()],
            strings: vec![StringResource {
                locale: "en".into(),
                toml: "name = \"Grammars\"".into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
            author: None,
        },
        handlers: Handlers {
            language_handler: Some(Arc::new(Simple(OfGrammars {
                host: host.clone(),
                declared: declared.clone(),
                runtime: runtime.clone(),
            }))),
            ..Handlers::default()
        },
    };
    registry.register(plugin, TrustLevel::BuiltIn).map(|_| ())
}

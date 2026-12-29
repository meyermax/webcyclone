//! A provider of TypeScript that answers what it was given ([`Answers`]), for the scenes, the benchmark and the tests of
//! the editor: no server, no process. It remembers what it was asked, and it can keep its answers back, so a test sees
//! what the window does while a provider thinks (AR-4).

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use async_channel::{Receiver, Sender};
use webcyclone_core::{
    Registry, TrustLevel,
    api::{
        BoxFuture, Handlers, Plugin, VERSION,
        code_insight::{
            CallDirection, Hierarchy, HierarchyCall, HierarchyItem, Highlight, InlayHint, Member,
            TabStop, TypeDirection, TypeMethod,
        },
        code_insight_handler::CodeInsightHandler,
        documents::{Document, DocumentEdits},
        errors::ApiError,
        language_handler::LanguageHandler,
        languages::{
            CodeAction, CodeActionKind, CompletionDetails, CompletionItem, CompletionList,
            DocumentSymbol, Feature, HoverText, LanguageProvider, LineMark, Location, Place,
            RenameAnswer, RenameCheck, SignatureHelp, SignatureReason, SymbolKind, Target,
        },
        manifest::{Manifest, StringResource},
        positions,
        text::{Position, Range, TextEdit},
    },
};

use crate::editor::source::prettier;

/// The plugin and its provider.
pub const PLUGIN: &str = "sample-language";
pub const PROVIDER: &str = "sample-language.typescript";

/// What the provider says, whatever the place is.
#[derive(Clone, Debug, Default)]
pub struct Answers {
    pub completion: Vec<CompletionItem>,
    pub incomplete: bool,
    /// By the `data` of the item.
    pub details: BTreeMap<String, CompletionDetails>,
    pub hover: Option<HoverText>,
    /// By the position of the name, before [`Self::hover`].
    pub hover_at: BTreeMap<String, HoverText>,
    pub signatures: Option<SignatureHelp>,
    pub places: Vec<(Target, Vec<Location>)>,
    pub rename_check: Option<RenameCheck>,
    pub renamed: Vec<DocumentEdits>,
    /// `{range}` in the `data` is the range they were asked for: `fix 0:4-0:4`.
    pub actions: Vec<CodeAction>,
    pub action_edits: Vec<DocumentEdits>,
    /// The quick fixes of a place, by its range: `3:0-3:5`. With any of them the ones of other places are none.
    pub fixes: BTreeMap<String, Vec<CodeAction>>,
    /// The edits of an action by its `data`, before [`Self::action_edits`].
    pub edits_of: BTreeMap<String, Vec<DocumentEdits>>,
    pub formatted: Option<Vec<TextEdit>>,
    /// The formatter fails with this message.
    pub format_fails: Option<String>,
    /// By the path of the document.
    pub symbols: BTreeMap<String, Vec<DocumentSymbol>>,
    pub marks: Vec<LineMark>,
    pub highlights: Vec<Highlight>,
    /// The places to fill in, by the `data` of the item.
    pub stops: BTreeMap<String, Vec<TabStop>>,
    /// Of every document; an answer has the ones of the lines that are asked for.
    pub hints: Vec<InlayHint>,
    /// What a tree of calls and one of types start with.
    pub roots: Vec<(Hierarchy, HierarchyItem)>,
    /// The levels of the trees, by the `data` of the item.
    pub calls: BTreeMap<(String, CallDirection), Vec<HierarchyCall>>,
    pub types: BTreeMap<(String, TypeDirection), Vec<HierarchyItem>>,
    /// What the actions would change, by their `data`.
    pub previews: BTreeMap<String, Vec<DocumentEdits>>,
    /// What the types of a tree do with a method, by the `data` of the type and the name of the method.
    pub methods: BTreeMap<(String, String), TypeMethod>,
    /// Of every document, and of every type from above.
    pub members: Vec<Member>,
    pub inherited: Vec<Member>,
    /// The code behind any name.
    pub sources: Vec<Location>,
}

/// The questions that nobody asks by a word: the editor asks them while it shows a text.
const UNASKED: [&str; 5] = [
    "line-marks ",
    "highlights ",
    "stops of ",
    "hints ",
    "preview of ",
];

/// The provider: the test or the scene keeps it, and changes what it says.
#[derive(Default)]
pub struct SampleLanguage {
    answers: Mutex<Answers>,
    asked: Mutex<Vec<String>>,
    versions: Mutex<Vec<u32>>,
    held: Mutex<Option<(Sender<()>, Receiver<()>)>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl SampleLanguage {
    pub fn new(answers: Answers) -> Arc<Self> {
        Arc::new(Self {
            answers: Mutex::new(answers),
            ..Self::default()
        })
    }

    /// Gives the project the provider, as a plugin built into the program.
    pub fn register(self: &Arc<Self>, registry: &Registry) -> Result<(), ApiError> {
        let provider = LanguageProvider {
            id: PROVIDER.into(),
            languages: vec!["typescript".into()],
            features: vec![
                Feature::Completion,
                Feature::Hover,
                Feature::Signatures,
                Feature::Declaration,
                Feature::Implementation,
                Feature::TypeDefinition,
                Feature::Usages,
                Feature::Rename,
                Feature::CodeActions,
                Feature::Formatting,
                Feature::DocumentSymbols,
                Feature::LineMarks,
                Feature::DocumentHighlights,
                Feature::CompletionStops,
                Feature::InlayHints,
                Feature::CallHierarchy,
                Feature::TypeHierarchy,
                Feature::CodeActionPreviews,
                Feature::Members,
                Feature::SourceDefinitions,
            ],
            completion_triggers: vec![".".into()],
            signature_triggers: vec!["(".into(), ",".into()],
        };
        self.put(registry, PLUGIN, provider)
    }

    /// Only the completions of another language, behind the providers it has already.
    #[cfg(test)]
    pub fn register_for(
        self: &Arc<Self>,
        registry: &Registry,
        language: &str,
    ) -> Result<(), ApiError> {
        let provider = LanguageProvider {
            id: PROVIDER.into(),
            languages: vec![language.into()],
            features: vec![Feature::Completion],
            completion_triggers: Vec::new(),
            signature_triggers: Vec::new(),
        };
        self.put(registry, PLUGIN, provider)
    }

    /// The same as Prettier that a person asks for by its name (L8): its questions are `prettier a.ts`.
    #[cfg(test)]
    pub fn register_prettier(self: &Arc<Self>, registry: &Registry) -> Result<(), ApiError> {
        let provider = LanguageProvider {
            id: prettier::PROVIDER.into(),
            languages: Vec::new(),
            features: Vec::new(),
            completion_triggers: Vec::new(),
            signature_triggers: Vec::new(),
        };
        self.put(registry, "lsp", provider)
    }

    fn put(
        self: &Arc<Self>,
        registry: &Registry,
        plugin: &str,
        provider: LanguageProvider,
    ) -> Result<(), ApiError> {
        let plugin = Plugin {
            manifest: Manifest {
                id: plugin.into(),
                name_key: "name".into(),
                version: "1.0.0".into(),
                api_version: VERSION.into(),
                contributions: vec![provider.into()],
                strings: vec![StringResource {
                    locale: "en".into(),
                    toml: "name = \"Sample Language\"\nrefused = \"%{name} cannot be renamed\"\n\
                           mark = \"%{text}\"\n"
                        .into(),
                }],
                author: None,
                implementation: None,
                main: None,
                activation: Vec::new(),
                permissions: None,
            },
            handlers: Handlers {
                language_handler: Some(self.clone()),
                code_insight_handler: Some(self.clone()),
                ..Handlers::default()
            },
        };
        registry.register(plugin, TrustLevel::BuiltIn).map(drop)
    }

    /// Changes what the provider says from now on.
    pub fn says(&self, change: impl FnOnce(&mut Answers)) {
        change(&mut lock(&self.answers));
    }

    /// The questions so far, in order: `complete a.ts 0:3`, `complete a.ts 0:3 .`, `resolve greet`, `symbols a.ts@2` with
    /// the version of the document. One that was
    /// cancelled before its answer is followed by `cancelled` and its text.
    pub fn asked(&self) -> Vec<String> {
        self.asked_that(|question| {
            !UNASKED.iter().any(|unasked| question.contains(unasked))
                && !is_for_all_actions(question)
        })
    }

    /// The same about the marks of inheritance, `line-marks a.ts 0:0-49:0`: nobody asks for them by a word, so they are not
    /// among the others.
    pub fn asked_for_marks(&self) -> Vec<String> {
        self.asked_that(|question| question.contains(UNASKED[0]))
    }

    /// The same about the uses of the name at the caret, `highlights a.ts 0:3`.
    pub fn asked_for_highlights(&self) -> Vec<String> {
        self.asked_that(|question| question.contains(UNASKED[1]))
    }

    /// The same about the hints between the words, `hints a.ts 0:0-49:0`.
    pub fn asked_for_hints(&self) -> Vec<String> {
        self.asked_that(|question| question.contains(UNASKED[3]))
    }

    /// The same about the actions of any kind, `code-actions a.ts 0:0-0:0 None`: the bulb asks for them once the caret
    /// rests (N14), so they are not among the others.
    pub fn asked_for_actions(&self) -> Vec<String> {
        self.asked_that(is_for_all_actions)
    }

    fn asked_that(&self, is_wanted: impl Fn(&str) -> bool) -> Vec<String> {
        let mut asked = lock(&self.asked).clone();
        asked.retain(|question| is_wanted(question));
        asked
    }

    /// The versions of the documents of the questions `locate`, in order; zero: the file is not open.
    pub fn versions(&self) -> Vec<u32> {
        lock(&self.versions).clone()
    }

    pub fn forget_the_questions(&self) {
        lock(&self.versions).clear();
        lock(&self.asked).clear();
    }

    /// The answers wait until [`release`](Self::release).
    pub fn hold(&self) {
        *lock(&self.held) = Some(async_channel::bounded(1));
    }

    pub fn release(&self) {
        *lock(&self.held) = None;
    }

    fn answer<T: Send + 'static>(
        &self,
        question: String,
        answer: impl FnOnce(&Answers) -> T,
    ) -> BoxFuture<'_, Result<T, ApiError>> {
        lock(&self.asked).push(question.clone());
        let answer = answer(&lock(&self.answers));
        let held = lock(&self.held).as_ref().map(|(_, wait)| wait.clone());
        let watch = Watch {
            of: self,
            question: Some(question),
        };
        Box::pin(async move {
            if let Some(held) = held {
                // The end of the channel is the release.
                let _ = held.recv().await;
            }
            watch.ended();
            Ok(answer)
        })
    }
}

/// Writes down a question that was dropped before its answer.
struct Watch<'a> {
    of: &'a SampleLanguage,
    question: Option<String>,
}

impl Watch<'_> {
    /// The answer came: nothing to write down.
    fn ended(mut self) {
        self.question = None;
    }
}

impl Drop for Watch<'_> {
    fn drop(&mut self) {
        if let Some(question) = self.question.take() {
            lock(&self.of.asked).push(format!("cancelled {question}"));
        }
    }
}

/// `a.ts 0:4`: the path and the position.
fn at(place: &Place) -> String {
    format!("{} {}", place.document.path, place.position)
}

impl LanguageHandler for SampleLanguage {
    fn complete(
        &self,
        _provider: String,
        place: Place,
        trigger: Option<String>,
    ) -> BoxFuture<'_, Result<CompletionList, ApiError>> {
        let trigger = trigger.map_or(String::new(), |trigger| format!(" {trigger}"));
        let question = format!("complete {}{trigger}", at(&place));
        self.answer(question, |answers| CompletionList {
            items: answers.completion.clone(),
            incomplete: answers.incomplete,
        })
    }

    fn resolve_completion(
        &self,
        _provider: String,
        _document: Document,
        data: String,
    ) -> BoxFuture<'_, Result<CompletionDetails, ApiError>> {
        self.answer(format!("resolve {data}"), |answers| {
            let known = answers.details.get(&data).cloned();
            known.unwrap_or(CompletionDetails {
                detail: None,
                documentation: None,
                additional_edits: Vec::new(),
            })
        })
    }

    fn hover(
        &self,
        _provider: String,
        place: Place,
    ) -> BoxFuture<'_, Result<Option<HoverText>, ApiError>> {
        self.answer(format!("hover {}", at(&place)), |answers| {
            let here = answers.hover_at.get(&place.position.to_string());
            here.cloned().or_else(|| answers.hover.clone())
        })
    }

    fn signatures(
        &self,
        _provider: String,
        place: Place,
        reason: SignatureReason,
    ) -> BoxFuture<'_, Result<Option<SignatureHelp>, ApiError>> {
        let reason = match reason {
            SignatureReason::Asked => "asked".to_owned(),
            SignatureReason::Typed(typed) => format!("typed {typed}"),
            SignatureReason::Moved => "moved".to_owned(),
        };
        self.answer(format!("signatures {} {reason}", at(&place)), |answers| {
            answers.signatures.clone()
        })
    }

    fn locate(
        &self,
        _provider: String,
        place: Place,
        target: Target,
    ) -> BoxFuture<'_, Result<Vec<Location>, ApiError>> {
        lock(&self.versions).push(place.document.version);
        self.answer(format!("locate {} {target:?}", at(&place)), |answers| {
            let places = answers.places.iter().find(|(of, _)| *of == target);
            places.map_or_else(Vec::new, |(_, places)| places.clone())
        })
    }

    fn prepare_rename(
        &self,
        _provider: String,
        place: Place,
    ) -> BoxFuture<'_, Result<Option<RenameCheck>, ApiError>> {
        self.answer(format!("prepare-rename {}", at(&place)), |answers| {
            answers.rename_check.clone()
        })
    }

    fn rename(
        &self,
        _provider: String,
        place: Place,
        new_name: String,
    ) -> BoxFuture<'_, Result<RenameAnswer, ApiError>> {
        self.answer(format!("rename {} {new_name}", at(&place)), |answers| {
            RenameAnswer::Edits(answers.renamed.clone())
        })
    }

    fn code_actions(
        &self,
        _provider: String,
        document: Document,
        range: Range,
        kind: Option<CodeActionKind>,
    ) -> BoxFuture<'_, Result<Vec<CodeAction>, ApiError>> {
        let question = format!("code-actions {} {range} {kind:?}", document.path);
        self.answer(question, |answers| {
            match kind == Some(CodeActionKind::QuickFix) && !answers.fixes.is_empty() {
                true => answers.fixes.get(&range.to_string()).cloned(),
                false => Some(answers.actions.clone()),
            }
            .unwrap_or_default()
            .into_iter()
            .map(|action| CodeAction {
                data: action.data.replace("{range}", &range.to_string()),
                ..action
            })
            .collect()
        })
    }

    fn resolve_code_action(
        &self,
        _provider: String,
        _document: Document,
        data: String,
    ) -> BoxFuture<'_, Result<Vec<DocumentEdits>, ApiError>> {
        self.answer(format!("resolve-action {data}"), |answers| {
            let edits = answers.edits_of.get(&data);
            edits.unwrap_or(&answers.action_edits).clone()
        })
    }

    fn format(
        &self,
        provider: String,
        document: Document,
        range: Option<Range>,
    ) -> BoxFuture<'_, Result<Option<Vec<TextEdit>>, ApiError>> {
        let range = range.map_or(String::new(), |range| format!(" {range}"));
        let what = match provider == prettier::PROVIDER {
            true => "prettier",
            false => "format",
        };
        let question = format!("{what} {}{range}", document.path);
        // A file that Prettier does not know, for all the sample knows.
        let is_unknown = what == "prettier" && document.path.ends_with(".sh");
        let answer = self.answer(question, |answers| {
            (answers.formatted.clone(), answers.format_fails.clone())
        });
        Box::pin(async move {
            match answer.await? {
                _ if is_unknown => Err(ApiError::new(
                    prettier::SKIPPED,
                    "the sample",
                    "it does not know files of this kind",
                    "",
                    "",
                )),
                (_, Some(why)) => Err(ApiError::new(
                    "lsp.prettier-failed",
                    "the sample",
                    why,
                    "",
                    "",
                )),
                (formatted, None) => Ok(formatted),
            }
        })
    }

    fn document_symbols(
        &self,
        _provider: String,
        document: Document,
    ) -> BoxFuture<'_, Result<Vec<DocumentSymbol>, ApiError>> {
        let question = format!("symbols {}@{}", document.path, document.version);
        self.answer(question, |answers| {
            let symbols = answers.symbols.get(&document.path);
            symbols.cloned().unwrap_or_default()
        })
    }

    fn line_marks(
        &self,
        _provider: String,
        document: Document,
        lines: Range,
    ) -> BoxFuture<'_, Result<Vec<LineMark>, ApiError>> {
        self.answer(format!("line-marks {} {lines}", document.path), |answers| {
            answers.marks.clone()
        })
    }
}

impl CodeInsightHandler for SampleLanguage {
    fn highlights(
        &self,
        _provider: String,
        place: Place,
    ) -> BoxFuture<'_, Result<Vec<Highlight>, ApiError>> {
        self.answer(format!("highlights {}", at(&place)), |answers| {
            answers.highlights.clone()
        })
    }

    fn tab_stops(
        &self,
        _provider: String,
        _document: Document,
        data: String,
    ) -> BoxFuture<'_, Result<Vec<TabStop>, ApiError>> {
        self.answer(format!("stops of {data}"), |answers| {
            answers.stops.get(&data).cloned().unwrap_or_default()
        })
    }

    fn inlay_hints(
        &self,
        _provider: String,
        document: Document,
        lines: Range,
    ) -> BoxFuture<'_, Result<Vec<InlayHint>, ApiError>> {
        let is_in = move |hint: &&InlayHint| (lines.start..lines.end).contains(&hint.position);
        self.answer(format!("hints {} {lines}", document.path), |answers| {
            answers.hints.iter().filter(is_in).cloned().collect()
        })
    }

    fn prepare_hierarchy(
        &self,
        _provider: String,
        place: Place,
        hierarchy: Hierarchy,
    ) -> BoxFuture<'_, Result<Vec<HierarchyItem>, ApiError>> {
        self.answer(format!("tree of {hierarchy:?} {}", at(&place)), |answers| {
            let roots = answers.roots.iter().filter(|(of, _)| *of == hierarchy);
            roots.map(|(_, root)| root.clone()).collect()
        })
    }

    fn calls(
        &self,
        _provider: String,
        data: String,
        direction: CallDirection,
    ) -> BoxFuture<'_, Result<Vec<HierarchyCall>, ApiError>> {
        self.answer(format!("{direction:?} calls of {data}"), |answers| {
            let level = answers.calls.get(&(data, direction));
            level.cloned().unwrap_or_default()
        })
    }

    fn types(
        &self,
        _provider: String,
        data: String,
        direction: TypeDirection,
    ) -> BoxFuture<'_, Result<Vec<HierarchyItem>, ApiError>> {
        self.answer(format!("{direction:?} of {data}"), |answers| {
            let level = answers.types.get(&(data, direction));
            level.cloned().unwrap_or_default()
        })
    }

    fn preview_code_action(
        &self,
        _provider: String,
        _document: Document,
        data: String,
    ) -> BoxFuture<'_, Result<Option<Vec<DocumentEdits>>, ApiError>> {
        self.answer(format!("preview of {data}"), |answers| {
            answers.previews.get(&data).cloned()
        })
    }

    fn method(
        &self,
        _provider: String,
        data: String,
        name: String,
    ) -> BoxFuture<'_, Result<TypeMethod, ApiError>> {
        self.answer(format!("method {name} of {data}"), |answers| {
            let method = answers.methods.get(&(data, name));
            method.cloned().unwrap_or(TypeMethod {
                location: None,
                has_body: false,
                is_concrete: false,
            })
        })
    }

    fn members(
        &self,
        _provider: String,
        document: Document,
    ) -> BoxFuture<'_, Result<Vec<Member>, ApiError>> {
        let question = format!("members {}@{}", document.path, document.version);
        self.answer(question, |answers| answers.members.clone())
    }

    fn inherited_members(
        &self,
        _provider: String,
        place: Place,
    ) -> BoxFuture<'_, Result<Vec<Member>, ApiError>> {
        self.answer(format!("inherited {}", at(&place)), |answers| {
            answers.inherited.clone()
        })
    }

    fn sources(
        &self,
        _provider: String,
        place: Place,
    ) -> BoxFuture<'_, Result<Vec<Location>, ApiError>> {
        self.answer(format!("sources {}", at(&place)), |answers| {
            answers.sources.clone()
        })
    }
}

fn is_for_all_actions(question: &str) -> bool {
    question.contains("code-actions ") && question.ends_with(" None")
}

/// An item of a list with nothing but its name: its `data` is the name too.
pub fn item(label: &str) -> CompletionItem {
    CompletionItem {
        label: label.into(),
        kind: SymbolKind::Variable,
        detail: None,
        origin: None,
        filter_text: None,
        sort_text: None,
        edit: None,
        preselected: false,
        deprecated: false,
        data: label.into(),
    }
}

/// The symbols of a text of TypeScript as it is written in the scenes and the tests, by the start of a line: `class`,
/// `interface`, `function`, `const`, a method, with `export` or without; two spaces are a level.
pub fn outline(text: &str) -> Vec<DocumentSymbol> {
    let lines: Vec<&str> = text.lines().collect();
    let is_name = |character: &char| character.is_alphanumeric() || *character == '_';
    let mut symbols = Vec::new();
    for (number, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        let declared = trimmed.strip_prefix("export ").unwrap_or(trimmed);
        let (kind, rest) = match declared.split_once(' ') {
            Some(("class", rest)) => (SymbolKind::Class, rest),
            Some(("interface", rest)) => (SymbolKind::Interface, rest),
            Some(("function", rest)) => (SymbolKind::Function, rest),
            Some(("const", rest)) => (SymbolKind::Constant, rest),
            _ => (SymbolKind::Method, trimmed),
        };
        let name: String = rest.chars().take_while(is_name).collect();
        let is_method = indent > 0 && !name.is_empty() && rest[name.len()..].starts_with('(');
        if kind == SymbolKind::Method && !(is_method && line.ends_with(['{', '}'])) {
            continue;
        }
        let is_end = |later: &&str| {
            let trimmed = later.trim_start();
            later.len() - trimmed.len() == indent && trimmed.starts_with('}')
        };
        let end = lines[number + 1..].iter().position(is_end);
        let end = end.map_or(number, |found| number + 1 + found);
        let place = |line: usize, character: u32| Position::new(line as u32, character);
        let start = positions::utf16_len(&line[..line.len() - rest.len()]);
        let after = start + positions::utf16_len(&name);
        let signature = rest[name.len()..].trim_end_matches(['{', '}', ' ']);
        let signature = match signature.contains("): ") {
            true => signature.to_owned(),
            false => format!("{signature}: void"),
        };
        symbols.push(DocumentSymbol {
            detail: (kind == SymbolKind::Method).then_some(signature),
            depth: (indent / 2) as u32,
            range: Range::new(
                place(number, indent as u32),
                place(end, positions::utf16_len(lines[end])),
            ),
            selection: Range::new(place(number, start), place(number, after)),
            name,
            kind,
        });
    }
    symbols
}

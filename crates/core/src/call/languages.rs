//! Questions to language providers (`languages.wit`).

use std::{pin::Pin, sync::Arc, task::Poll, time::Duration};

use super::{Calls, Request, Started, running::Handle};
use crate::{
    api::{
        BoxFuture, Handlers,
        code_insight::{
            CallDirection, Hierarchy, HierarchyCall, HierarchyItem, Highlight, InlayHint, Member,
            TabStop, TypeDirection, TypeMethod,
        },
        code_insight_handler::CodeInsightHandler,
        documents::{Document, DocumentEdits},
        errors::ApiError,
        language_handler::LanguageHandler,
        languages::{
            CodeAction, CodeActionKind, CompletionDetails, CompletionList, DocumentSymbol, Feature,
            HoverText, LanguageProvider, LineMark, LineMarkKind, Location, Place, RenameAnswer,
            RenameCheck, SignatureHelp, SignatureReason, Target,
        },
        text::{Position, Range, TextEdit},
        texts::Message,
    },
    error::ErrorCode,
    registry::Found,
    runtime::Runtime,
};

/// What a provider said. Details are asked of the same one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer<T> {
    pub provider: String,
    pub value: T,
}

/// An answer that may say nothing: then the next provider is asked.
trait Reply: Send + 'static {
    type Said: Send + 'static;

    fn said(self) -> Option<Self::Said>;
}

impl<T: Send + 'static> Reply for Option<T> {
    type Said = T;

    fn said(self) -> Option<T> {
        self
    }
}

impl<T: Send + 'static> Reply for Vec<T> {
    type Said = Self;

    fn said(self) -> Option<Self> {
        (!self.is_empty()).then_some(self)
    }
}

impl Reply for CompletionList {
    type Said = Self;

    fn said(self) -> Option<Self> {
        (!self.items.is_empty() || self.incomplete).then_some(self)
    }
}

/// A handler that the questions about a language go to.
trait Answers: Send + Sync + 'static {
    fn of(handlers: &Handlers) -> Option<&Self>;
}

impl Answers for dyn LanguageHandler {
    fn of(handlers: &Handlers) -> Option<&Self> {
        handlers.language_handler.as_deref()
    }
}

impl Answers for dyn CodeInsightHandler {
    fn of(handlers: &Handlers) -> Option<&Self> {
        handlers.code_insight_handler.as_deref()
    }
}

/// Asks a handler, possibly several times: one provider after another.
type Ask<T, H = dyn LanguageHandler> =
    Arc<dyn for<'a> Fn(&'a H, String) -> BoxFuture<'a, Result<T, ApiError>> + Send + Sync>;

/// Makes a closure one that answers for any lifetime of the handler.
fn ask<T, F>(ask: F) -> Ask<T>
where
    F: for<'a> Fn(&'a dyn LanguageHandler, String) -> BoxFuture<'a, Result<T, ApiError>>
        + Send
        + Sync
        + 'static,
{
    Arc::new(ask)
}

/// The same for what only built-in plugins answer.
fn ask_insight<T, F>(ask: F) -> Ask<T, dyn CodeInsightHandler>
where
    F: for<'a> Fn(&'a dyn CodeInsightHandler, String) -> BoxFuture<'a, Result<T, ApiError>>
        + Send
        + Sync
        + 'static,
{
    Arc::new(ask)
}

/// What an error of a provider is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AfterError {
    AskTheNext,
    /// The answer.
    Stop,
}

/// The requests start when the plugins have handled the events of documents before them, and they are
/// cancelled when they are dropped. `None` means that no provider has anything to say; the error of a
/// method means that there is no provider at all.
///
/// The positions of an answer belong to the version of the document that was passed: whoever asked
/// compares it with the current one.
impl Calls {
    /// Whether a provider of the language has the feature.
    pub fn has_feature(&self, language: &str, feature: Feature) -> bool {
        !self.providers(language, feature).is_empty()
    }

    /// The characters that, when they are typed in this language, ask for completions, and the ones that
    /// ask for signatures.
    pub fn triggers(&self, language: &str, feature: Feature) -> Vec<String> {
        let mut triggers = Vec::new();
        for found in self.providers(language, feature) {
            let provider = &found.entry.value;
            let of_provider = match feature {
                Feature::Completion => &provider.completion_triggers,
                Feature::Signatures => &provider.signature_triggers,
                _ => continue,
            };
            for trigger in of_provider {
                if !triggers.contains(trigger) {
                    triggers.push(trigger.clone());
                }
            }
        }
        triggers
    }

    pub fn complete(
        &self,
        document: &Document,
        position: Position,
        trigger: Option<String>,
    ) -> Result<Request<Option<Answer<CompletionList>>>, ApiError> {
        let place = place(document, position);
        self.ask_in_turn(
            document,
            Feature::Completion,
            self.limits.suggestion,
            ask(move |handler, provider| {
                handler.complete(provider, place.clone(), trigger.clone())
            }),
        )
    }

    /// The details of an item of the last answer of the provider.
    pub fn resolve_completion(
        &self,
        provider: &str,
        document: &Document,
        data: &str,
    ) -> Result<Request<CompletionDetails>, ApiError> {
        let (document, data) = (document.clone(), data.to_owned());
        self.ask_one(
            provider,
            self.limits.suggestion,
            ask(move |handler, provider| {
                handler.resolve_completion(provider, document.clone(), data.clone())
            }),
        )
    }

    /// The places to fill in of an item of the last answer of the provider.
    pub fn tab_stops(
        &self,
        provider: &str,
        document: &Document,
        data: &str,
    ) -> Result<Request<Vec<TabStop>>, ApiError> {
        let (document, data) = (document.clone(), data.to_owned());
        self.ask_one(
            provider,
            self.limits.suggestion,
            ask_insight(move |handler, provider| {
                handler.tab_stops(provider, document.clone(), data.clone())
            }),
        )
    }

    pub fn hover(
        &self,
        document: &Document,
        position: Position,
    ) -> Result<Request<Option<Answer<HoverText>>>, ApiError> {
        let place = place(document, position);
        self.ask_in_turn(
            document,
            Feature::Hover,
            self.limits.suggestion,
            ask(move |handler, provider| handler.hover(provider, place.clone())),
        )
    }

    pub fn signatures(
        &self,
        document: &Document,
        position: Position,
        reason: SignatureReason,
    ) -> Result<Request<Option<Answer<SignatureHelp>>>, ApiError> {
        let place = place(document, position);
        self.ask_in_turn(
            document,
            Feature::Signatures,
            self.limits.suggestion,
            ask(move |handler, provider| {
                handler.signatures(provider, place.clone(), reason.clone())
            }),
        )
    }

    pub fn locate(
        &self,
        document: &Document,
        position: Position,
        target: Target,
    ) -> Result<Request<Option<Answer<Vec<Location>>>>, ApiError> {
        let place = place(document, position);
        self.ask_in_turn(
            document,
            target.feature(),
            self.limits.answer,
            ask(move |handler, provider| handler.locate(provider, place.clone(), target)),
        )
    }

    /// What would be renamed, or why it cannot be: [`Calls::refusal`] is the text of that. The provider that
    /// says so is the one to ask for the edits.
    pub fn prepare_rename(
        &self,
        document: &Document,
        position: Position,
    ) -> Result<Request<Option<Answer<RenameCheck>>>, ApiError> {
        let place = place(document, position);
        let request = self.ask_in_turn(
            document,
            Feature::Rename,
            self.limits.answer,
            ask(move |handler, provider| handler.prepare_rename(provider, place.clone())),
        )?;
        let calls = self.clone();
        Ok(Request(Box::pin(async move {
            let answer = request.await?;
            if let Some(Answer { provider, value }) = &answer
                && let RenameCheck::Refused(message) = value
            {
                calls.check_refusal(provider, message)?;
            }
            Ok(answer)
        })))
    }

    /// The edits that rename, for `documents.apply`, or why the name is not possible.
    pub fn rename(
        &self,
        provider: &str,
        document: &Document,
        position: Position,
        new_name: &str,
    ) -> Result<Request<RenameAnswer>, ApiError> {
        let (place, new_name) = (place(document, position), new_name.to_owned());
        let request = self.ask_one(
            provider,
            self.limits.answer,
            ask(move |handler, provider| handler.rename(provider, place.clone(), new_name.clone())),
        )?;
        let (calls, provider) = (self.clone(), provider.to_owned());
        Ok(Request(Box::pin(async move {
            let answer = request.await?;
            if let RenameAnswer::Refused(message) = &answer {
                calls.check_refusal(&provider, message)?;
            }
            Ok(answer)
        })))
    }

    /// QA-4: the user reads a text of the plugin.
    fn check_refusal(&self, provider: &str, message: &Message) -> Result<(), ApiError> {
        let found = self.registry.find::<LanguageProvider>(provider);
        let plugin = found.ok_or_else(|| unknown_provider(provider))?;
        let plugin = plugin.plugin.as_str();
        let place = format!("plugin {plugin}, language provider {provider}");
        self.registry.check_message(plugin, message, &place)
    }

    /// What can be done about the range, of all the providers of the language with the feature (PL-8): the
    /// third-party plugin that publishes diagnostics of any file gives their fixes next to the ones of the
    /// language server. The questions go out at once; the answer is the actions of all of them in the order
    /// of `docs/decisions/0033` — the preferred ones, then the quick fixes, the refactorings, the imports
    /// and the rest — and, where that is the same, in the order the providers were registered, each with
    /// the provider to ask for its edits ([`Calls::resolve_code_action`]).
    ///
    /// A provider that is slow or stuck does not keep the others from the user (AR-4): once one has given
    /// actions, the rest have [`ACTIONS_PATIENCE`]; what comes later goes nowhere. One that fails does not
    /// hide the others (REL-1); its error is the answer only when nobody gave an answer. Dropping the
    /// request cancels all the questions.
    pub fn code_actions(
        &self,
        document: &Document,
        range: Range,
        kind: Option<CodeActionKind>,
    ) -> Result<Request<Vec<Answer<CodeAction>>>, ApiError> {
        let providers = self.providers_of(document, Feature::CodeActions);
        if providers.is_empty() {
            return Err(self.no_provider(document, Feature::CodeActions));
        }
        let asked = document.clone();
        let ask = ask(move |handler, provider| {
            handler.code_actions(provider, asked.clone(), range, kind)
        });
        // Now, not when the request is polled: each has its place among the events of its plugin.
        let questions: Vec<_> = providers
            .into_iter()
            .map(|provider| self.question(provider, self.limits.answer, &ask))
            .collect();
        let runtime = self.runtime.clone();
        Ok(Request(Box::pin(joined_actions(questions, runtime))))
    }

    /// The edits of an action of the last answer of the provider, for `documents.apply`.
    pub fn resolve_code_action(
        &self,
        provider: &str,
        document: &Document,
        data: &str,
    ) -> Result<Request<Vec<DocumentEdits>>, ApiError> {
        let (document, data) = (document.clone(), data.to_owned());
        self.ask_one(
            provider,
            self.limits.answer,
            ask(move |handler, provider| {
                handler.resolve_code_action(provider, document.clone(), data.clone())
            }),
        )
    }

    /// What an action of the last answer of the provider would change: nothing is done. `None`: the provider cannot say it
    /// of this action, or of any.
    pub fn preview_code_action(
        &self,
        provider: &str,
        document: &Document,
        data: &str,
    ) -> Result<Request<Option<Vec<DocumentEdits>>>, ApiError> {
        let found = self.registry.find::<LanguageProvider>(provider);
        let features = found.map(|entry| entry.value.features.clone());
        if features.is_some_and(|it| !it.contains(&Feature::CodeActionPreviews)) {
            return Ok(Request(Box::pin(std::future::ready(Ok(None)))));
        }
        let (document, data) = (document.clone(), data.to_owned());
        self.ask_one(
            provider,
            self.limits.answer,
            ask_insight(move |handler, provider| {
                handler.preview_code_action(provider, document.clone(), data.clone())
            }),
        )
    }

    /// What the user reads when a provider refuses to rename something, in a language.
    pub fn refusal(&self, provider: &str, message: &Message, locale: &str) -> String {
        match self.registry.find::<LanguageProvider>(provider) {
            Some(entry) => self
                .registry
                .message(entry.plugin.as_str(), message, locale),
            None => message.key.clone(),
        }
    }

    /// The edits that format the document or a range of it, for `documents.apply`. No edits are an answer
    /// too: there is nothing to change. So is an error: the next provider would format it in another style.
    pub fn format(
        &self,
        document: &Document,
        range: Option<Range>,
    ) -> Result<Request<Option<Answer<Vec<TextEdit>>>>, ApiError> {
        let asked = document.clone();
        self.ask_until(
            document,
            Feature::Formatting,
            self.limits.answer,
            ask(move |handler, provider| handler.format(provider, asked.clone(), range)),
            AfterError::Stop,
        )
    }

    /// The same of one provider, which somebody asks for by its name; its languages do not matter.
    pub fn format_by(
        &self,
        provider: &str,
        document: &Document,
        range: Option<Range>,
    ) -> Result<Request<Option<Vec<TextEdit>>>, ApiError> {
        if self.is_alone(&document.path) {
            return Err(self.no_provider(document, Feature::Formatting));
        }
        let asked = document.clone();
        self.ask_one(
            provider,
            self.limits.answer,
            ask(move |handler, provider| handler.format(provider, asked.clone(), range)),
        )
    }

    pub fn document_symbols(
        &self,
        document: &Document,
    ) -> Result<Request<Option<Answer<Vec<DocumentSymbol>>>>, ApiError> {
        let asked = document.clone();
        self.ask_in_turn(
            document,
            Feature::DocumentSymbols,
            self.limits.suggestion,
            ask(move |handler, provider| handler.document_symbols(provider, asked.clone())),
        )
    }

    /// The marks of the declarations whose names start in `lines` (NAV-8). A mark above without a target
    /// leads nowhere and is left out; a tooltip that is not a text of the provider's plugin is an error
    /// (QA-4).
    pub fn line_marks(
        &self,
        document: &Document,
        lines: Range,
    ) -> Result<Request<Option<Answer<Vec<LineMark>>>>, ApiError> {
        let asked = document.clone();
        let request = self.ask_in_turn(
            document,
            Feature::LineMarks,
            self.limits.answer,
            ask(move |handler, provider| handler.line_marks(provider, asked.clone(), lines)),
        )?;
        let calls = self.clone();
        Ok(Request(Box::pin(async move {
            let Some(Answer { provider, value }) = request.await? else {
                return Ok(None);
            };
            let mut marks = value;
            marks.retain(|mark| {
                let is_above = matches!(
                    mark.kind,
                    LineMarkKind::Implements | LineMarkKind::Overrides
                );
                !is_above || !mark.targets.is_empty()
            });
            for mark in &marks {
                calls.check_refusal(&provider, &mark.tooltip)?;
            }
            Ok(Some(Answer {
                provider,
                value: marks,
            }))
        })))
    }

    /// The uses of the name at a position in its document.
    pub fn highlights(
        &self,
        document: &Document,
        position: Position,
    ) -> Result<Request<Option<Answer<Vec<Highlight>>>>, ApiError> {
        let place = place(document, position);
        self.ask_in_turn(
            document,
            Feature::DocumentHighlights,
            self.limits.suggestion,
            ask_insight(move |handler, provider| handler.highlights(provider, place.clone())),
        )
    }

    /// The names of parameters and the types that may be shown between the words of `lines`.
    pub fn inlay_hints(
        &self,
        document: &Document,
        lines: Range,
    ) -> Result<Request<Option<Answer<Vec<InlayHint>>>>, ApiError> {
        let asked = document.clone();
        self.ask_in_turn(
            document,
            Feature::InlayHints,
            self.limits.answer,
            ask_insight(move |handler, provider| {
                handler.inlay_hints(provider, asked.clone(), lines)
            }),
        )
    }

    /// What a tree of calls or of types starts with: the function or the type whose name is at a position. The provider that
    /// answers is the one to ask for the levels.
    pub fn prepare_hierarchy(
        &self,
        document: &Document,
        position: Position,
        hierarchy: Hierarchy,
    ) -> Result<Request<Option<Answer<Vec<HierarchyItem>>>>, ApiError> {
        let place = place(document, position);
        self.ask_in_turn(
            document,
            hierarchy.feature(),
            self.limits.answer,
            ask_insight(move |handler, provider| {
                handler.prepare_hierarchy(provider, place.clone(), hierarchy)
            }),
        )
    }

    /// The next level of a tree of calls; `data` is the one of an item of the tree.
    pub fn hierarchy_calls(
        &self,
        provider: &str,
        data: &str,
        direction: CallDirection,
    ) -> Result<Request<Vec<HierarchyCall>>, ApiError> {
        let data = data.to_owned();
        self.ask_one(
            provider,
            self.limits.answer,
            ask_insight(move |handler, provider| handler.calls(provider, data.clone(), direction)),
        )
    }

    /// The next level of a tree of types; `data` is the one of an item of the tree.
    pub fn hierarchy_types(
        &self,
        provider: &str,
        data: &str,
        direction: TypeDirection,
    ) -> Result<Request<Vec<HierarchyItem>>, ApiError> {
        let data = data.to_owned();
        self.ask_one(
            provider,
            self.limits.answer,
            ask_insight(move |handler, provider| handler.types(provider, data.clone(), direction)),
        )
    }

    /// What a type of a tree of types does with a method; `data` is the one of an item of the tree.
    pub fn hierarchy_method(
        &self,
        provider: &str,
        data: &str,
        name: &str,
    ) -> Result<Request<TypeMethod>, ApiError> {
        let (data, name) = (data.to_owned(), name.to_owned());
        self.ask_one(
            provider,
            self.limits.answer,
            ask_insight(move |handler, provider| {
                handler.method(provider, data.clone(), name.clone())
            }),
        )
    }

    /// The members of the types of a document, with who may use them.
    pub fn members(
        &self,
        document: &Document,
    ) -> Result<Request<Option<Answer<Vec<Member>>>>, ApiError> {
        let asked = document.clone();
        self.ask_in_turn(
            document,
            Feature::Members,
            self.limits.answer,
            ask_insight(move |handler, provider| handler.members(provider, asked.clone())),
        )
    }

    /// The members that the type whose name is at a position has from the types above it.
    pub fn inherited_members(
        &self,
        document: &Document,
        position: Position,
    ) -> Result<Request<Option<Answer<Vec<Member>>>>, ApiError> {
        let place = place(document, position);
        self.ask_in_turn(
            document,
            Feature::Members,
            self.limits.answer,
            ask_insight(move |handler, provider| {
                handler.inherited_members(provider, place.clone())
            }),
        )
    }

    /// Where the code of the name at a position is, when its declaration has none. No answer, and no provider with the
    /// feature: [`Calls::locate`] with the declaration is what there is.
    pub fn sources(
        &self,
        document: &Document,
        position: Position,
    ) -> Result<Request<Option<Answer<Vec<Location>>>>, ApiError> {
        let place = place(document, position);
        self.ask_in_turn(
            document,
            Feature::SourceDefinitions,
            self.limits.answer,
            ask_insight(move |handler, provider| handler.sources(provider, place.clone())),
        )
    }

    /// What the user reads of a provider: the text of its plugin in a language.
    pub fn provider_text(&self, provider: &str, message: &Message, locale: &str) -> String {
        self.refusal(provider, message, locale)
    }

    /// The providers that may be asked, in the order they were registered.
    fn providers(&self, language: &str, feature: Feature) -> Vec<Found<LanguageProvider>> {
        let mut providers = self.registry.look_up_all::<LanguageProvider>();
        providers.retain(|found| {
            let provider = &found.entry.value;
            let languages = &provider.languages;
            // Empty: all of them, such as the quick fixes of a third-party plugin (PL-8).
            (languages.is_empty() || languages.iter().any(|own| own == language))
                && provider.features.contains(&feature)
        });
        providers
    }

    /// The same for a document: nobody is asked about one that is opened on its own ([`Calls::keep_alone`]).
    fn providers_of(&self, document: &Document, feature: Feature) -> Vec<Found<LanguageProvider>> {
        match self.is_alone(&document.path) {
            true => Vec::new(),
            false => self.providers(&document.language, feature),
        }
    }

    fn no_provider(&self, document: &Document, feature: Feature) -> ApiError {
        if self.is_alone(&document.path) {
            return ErrorCode::LanguagesNoProvider.error(
                format!("document {}", document.path),
                "the file is opened on its own, without its project: no plugin works on it",
                "a file of an open project",
                "open the directory of its project",
            );
        }
        no_provider(document, feature)
    }

    /// Asks the providers until one has something to say. An error of one does not hide the next one.
    fn ask_in_turn<T: Reply, H: Answers + ?Sized>(
        &self,
        document: &Document,
        feature: Feature,
        limit: Duration,
        ask: Ask<T, H>,
    ) -> Result<Request<Option<Answer<T::Said>>>, ApiError> {
        self.ask_until(document, feature, limit, ask, AfterError::AskTheNext)
    }

    fn ask_until<T: Reply, H: Answers + ?Sized>(
        &self,
        document: &Document,
        feature: Feature,
        limit: Duration,
        ask: Ask<T, H>,
        after_error: AfterError,
    ) -> Result<Request<Option<Answer<T::Said>>>, ApiError> {
        let mut providers = self.providers_of(document, feature).into_iter();
        let Some(first) = providers.next() else {
            return Err(self.no_provider(document, feature));
        };
        // Now, not when the request is polled: it has its place among the events.
        let mut started = self.question(first, limit, &ask);
        let calls = self.clone();
        Ok(Request(Box::pin(async move {
            let mut failure = None;
            loop {
                let (provider, question) = started;
                match question.await {
                    Ok(reply) => {
                        if let Some(value) = reply.said() {
                            return Ok(Some(Answer { provider, value }));
                        }
                    }
                    Err(error) if after_error == AfterError::Stop => return Err(error),
                    Err(error) => failure = failure.or(Some(error)),
                }
                let Some(next) = providers.next() else {
                    return failure.map_or(Ok(None), Err);
                };
                started = calls.question(next, limit, &ask);
            }
        })))
    }

    fn ask_one<T: Send + 'static, H: Answers + ?Sized>(
        &self,
        provider: &str,
        limit: Duration,
        ask: Ask<T, H>,
    ) -> Result<Request<T>, ApiError> {
        let found = self.registry.look_up::<LanguageProvider>(provider);
        let found = found.ok_or_else(|| unknown_provider(provider))?;
        let (_, question) = self.question(found, limit, &ask);
        Ok(question.request())
    }

    fn question<T: Send + 'static, H: Answers + ?Sized>(
        &self,
        provider: Found<LanguageProvider>,
        limit: Duration,
        ask: &Ask<T, H>,
    ) -> (String, Started<T>) {
        let Found { entry, record } = provider;
        let id = entry.value.id.clone();
        let place = format!("plugin {}, language provider {id}", entry.plugin);
        let (ask, provider) = (ask.clone(), id.clone());
        let handle: Handle<T> = Box::new(move |handlers: &Handlers| {
            let handler = H::of(handlers)?;
            Some(ask(handler, provider))
        });
        (id, self.started_after_events(record, place, limit, handle))
    }
}

/// How long the actions of the other providers are waited for once one has given some: what a language
/// server or a plugin says after that goes nowhere (AR-4). A provider that has given nothing yet keeps its
/// own limit.
pub const ACTIONS_PATIENCE: Duration = Duration::from_millis(500);

/// The answers of the providers, in the order of `docs/decisions/0033`: see [`Calls::code_actions`].
async fn joined_actions(
    mut questions: Vec<(String, Started<Vec<CodeAction>>)>,
    runtime: Arc<dyn Runtime>,
) -> Result<Vec<Answer<CodeAction>>, ApiError> {
    let mut results: Vec<Option<Result<Vec<CodeAction>, ApiError>>> =
        questions.iter().map(|_| None).collect();
    let mut patience: Option<BoxFuture<'static, ()>> = None;
    std::future::poll_fn(|cx| {
        for ((_, question), result) in questions.iter_mut().zip(&mut results) {
            if result.is_none()
                && let Poll::Ready(answer) = Pin::new(question).poll(cx)
            {
                *result = Some(answer);
            }
        }
        if results.iter().all(Option::is_some) {
            return Poll::Ready(());
        }
        let has_actions = results
            .iter()
            .any(|result| matches!(result, Some(Ok(actions)) if !actions.is_empty()));
        if has_actions {
            let waiting = patience.get_or_insert_with(|| runtime.timer(ACTIONS_PATIENCE));
            if waiting.as_mut().poll(cx).is_ready() {
                return Poll::Ready(());
            }
        }
        Poll::Pending
    })
    .await;
    // The ones that did not answer in time are cancelled here.
    let providers: Vec<String> = questions.drain(..).map(|(provider, _)| provider).collect();
    let mut failure = None;
    let mut answered = false;
    let mut actions = Vec::new();
    for (provider, result) in providers.into_iter().zip(results) {
        match result {
            Some(Ok(given)) => {
                answered = true;
                let given = given.into_iter().map(|value| Answer {
                    provider: provider.clone(),
                    value,
                });
                actions.extend(given);
            }
            Some(Err(error)) => failure = failure.or(Some(error)),
            None => {}
        }
    }
    if let (false, Some(error)) = (answered, failure) {
        return Err(error);
    }
    // Stable: the order of the providers and of their lists stays where the rest is the same.
    actions.sort_by_key(|action| (!action.value.preferred, kind_order(action.value.kind)));
    Ok(actions)
}

/// Quick fixes, refactorings, imports, the rest (`docs/decisions/0033`).
fn kind_order(kind: CodeActionKind) -> u8 {
    match kind {
        CodeActionKind::QuickFix => 0,
        CodeActionKind::Refactoring => 1,
        CodeActionKind::OrganizeImports => 2,
        CodeActionKind::Source => 3,
    }
}

fn no_provider(document: &Document, feature: Feature) -> ApiError {
    ErrorCode::LanguagesNoProvider.error(
        format!("document {}", document.path),
        format!(
            "no plugin does this for files of the language `{}`",
            document.language
        ),
        format!("a language provider with the feature {feature:?}"),
        "enable the plugin for the language",
    )
}

fn place(document: &Document, position: Position) -> Place {
    Place {
        document: document.clone(),
        position,
    }
}

pub(crate) fn unknown_provider(provider: &str) -> ApiError {
    ErrorCode::LanguagesUnknownProvider.error(
        format!("language provider {provider}"),
        "there is no such language provider",
        "the id of a registered language provider",
        "correct the id or enable the plugin that has the provider",
    )
}

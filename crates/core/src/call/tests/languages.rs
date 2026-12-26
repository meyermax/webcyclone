//! Which provider is asked, and what.

use super::*;
use crate::{
    ACTIONS_PATIENCE,
    api::{
        Handlers,
        code_insight::{CallDirection, Hierarchy, HighlightKind, TypeDirection},
        documents::{Document, DocumentEdits, Indentation},
        language_handler::LanguageHandler,
        languages::{
            CodeAction, CodeActionKind, CompletionDetails, CompletionList, DocumentSymbol, Feature,
            HoverText, LanguageProvider, LineMark, LineMarkKind, Location, Place, RenameAnswer,
            RenameCheck, SignatureHelp, SignatureReason, Target,
        },
        manifest::StringResource,
        text::{Position, Range, TextEdit},
    },
    testing::language_provider,
};

const DOCUMENT_LANGUAGE: &str = "typescript";

fn document() -> Document {
    Document {
        path: "a.ts".into(),
        language: DOCUMENT_LANGUAGE.into(),
        version: 7,
        indentation: Indentation {
            size: 2,
            tabs: false,
        },
    }
}

const AT: Position = Position::new(1, 2);

/// Plugins with these providers; what they are asked is written down and then handled.
fn providers<R>(
    providers: Vec<LanguageProvider>,
    handle: impl Fn(&str) -> R + Clone + Send + Sync + 'static,
) -> (Calls, Log)
where
    R: Future<Output = Result<(), ApiError>> + Send + 'static,
{
    let log = Log::default();
    let registry = Registry::new();
    for provider in providers {
        let (plugin_id, _) = provider.id.split_once('.').unwrap();
        let plugin_id = plugin_id.to_owned();
        let (log, handle) = (log.clone(), handle.clone());
        let plugin = Plugin {
            handlers: handlers(move |call| {
                log.lock().unwrap().push(call.clone());
                handle(&call)
            }),
            ..plugin(&plugin_id, vec![provider.into()])
        };
        registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    }
    let calls = Calls::with_limits(registry, Arc::new(ThreadRuntime), LONG);
    (calls, log)
}

fn take(log: &Log) -> Vec<String> {
    std::mem::take(&mut log.lock().unwrap())
}

/// With these features only.
fn provider(id: &str, features: &[Feature]) -> LanguageProvider {
    LanguageProvider {
        features: features.to_vec(),
        ..language_provider(id)
    }
}

#[test]
fn nav2_every_feature_asks_its_function() {
    let (calls, log) = providers(vec![language_provider("a.ts")], |_| ready(Ok(())));
    let document = document();
    let trigger = Some(".".to_owned());
    let completions = calls.complete(&document, AT, trigger).unwrap();
    assert_eq!(wait(completions).unwrap().unwrap().provider, "a.ts");
    let details = calls.resolve_completion("a.ts", &document, "item").unwrap();
    assert_eq!(wait(details).unwrap().detail.as_deref(), Some("a.ts"));
    let hover = calls.hover(&document, AT).unwrap();
    assert_eq!(wait(hover).unwrap().unwrap().value.contents, "a.ts");
    for reason in [
        SignatureReason::Asked,
        SignatureReason::Typed("(".into()),
        SignatureReason::Moved,
    ] {
        let signatures = calls.signatures(&document, AT, reason).unwrap();
        assert_eq!(wait(signatures).unwrap(), None);
    }
    for target in [
        Target::Declaration,
        Target::Implementation,
        Target::TypeDefinition,
        Target::Usages,
    ] {
        let places = calls.locate(&document, AT, target).unwrap();
        assert_eq!(wait(places).unwrap().unwrap().value.len(), 1);
    }
    let target = calls.prepare_rename(&document, AT).unwrap();
    let target = wait(target).unwrap().unwrap();
    let RenameCheck::Possible(name) = &target.value else {
        panic!("{target:?}");
    };
    assert_eq!(name.placeholder, "a.ts");
    let edits = calls.rename(&target.provider, &document, AT, "b").unwrap();
    assert_eq!(wait(edits).unwrap(), RenameAnswer::Edits(Vec::new()));
    let range = Range::at(AT);
    let actions = calls.code_actions(&document, range, None).unwrap();
    assert_eq!(wait(actions).unwrap().len(), 1);
    let edits = calls
        .resolve_code_action("a.ts", &document, "action")
        .unwrap();
    assert_eq!(wait(edits).unwrap(), []);
    for range in [None, Some(range)] {
        let formatted = calls.format(&document, range).unwrap();
        assert_eq!(wait(formatted).unwrap().unwrap().value, []);
    }
    let symbols = calls.document_symbols(&document).unwrap();
    assert_eq!(wait(symbols).unwrap().unwrap().value.len(), 1);
    let lines = Range::new(Position::new(2, 0), Position::new(5, 0));
    let marks = calls.line_marks(&document, lines).unwrap();
    assert_eq!(wait(marks).unwrap().unwrap().value.len(), 2);
    let highlights = calls.highlights(&document, AT).unwrap();
    let highlights = wait(highlights).unwrap().unwrap();
    assert_eq!(highlights.provider, "a.ts");
    assert_eq!(highlights.value[0].kind, HighlightKind::Write);
    let stops = calls.tab_stops("a.ts", &document, "item").unwrap();
    assert_eq!(wait(stops).unwrap()[0].number, 1);
    let hints = calls.inlay_hints(&document, lines).unwrap();
    assert_eq!(wait(hints).unwrap().unwrap().value[0].label, "name:");
    for hierarchy in [Hierarchy::Calls, Hierarchy::Types] {
        let start = calls.prepare_hierarchy(&document, AT, hierarchy).unwrap();
        assert_eq!(wait(start).unwrap().unwrap().value[0].name, "a.ts");
    }
    for direction in [CallDirection::Incoming, CallDirection::Outgoing] {
        let level = calls.hierarchy_calls("a.ts", "item", direction).unwrap();
        assert_eq!(wait(level).unwrap()[0].item.name, "caller");
    }
    for direction in [TypeDirection::Supertypes, TypeDirection::Subtypes] {
        let level = calls.hierarchy_types("a.ts", "item", direction).unwrap();
        assert_eq!(wait(level).unwrap()[0].name, "base");
    }
    let preview = calls.preview_code_action("a.ts", &document, "item");
    assert_eq!(wait(preview.unwrap()), Ok(Some(Vec::new())));
    let method = calls.hierarchy_method("a.ts", "item", "run").unwrap();
    assert_eq!(wait(method).unwrap().location.unwrap().path, "run");
    let members = calls.members(&document).unwrap();
    assert_eq!(wait(members).unwrap().unwrap().value[0].name, "own");
    let inherited = calls.inherited_members(&document, AT).unwrap();
    assert_eq!(wait(inherited).unwrap().unwrap().value[0].name, "inherited");
    let sources = calls.sources(&document, AT).unwrap();
    assert_eq!(wait(sources).unwrap().unwrap().value[0].path, "a.js");

    assert_eq!(
        take(&log),
        [
            "complete a.ts a.ts 7 1:2 .",
            "resolve-completion a.ts item",
            "hover a.ts a.ts 7 1:2",
            "signatures a.ts a.ts 7 1:2 Asked",
            "signatures a.ts a.ts 7 1:2 Typed(\"(\")",
            "signatures a.ts a.ts 7 1:2 Moved",
            "locate a.ts a.ts 7 1:2 Declaration",
            "locate a.ts a.ts 7 1:2 Implementation",
            "locate a.ts a.ts 7 1:2 TypeDefinition",
            "locate a.ts a.ts 7 1:2 Usages",
            "prepare-rename a.ts a.ts 7 1:2",
            "rename a.ts a.ts 7 1:2 b",
            "code-actions a.ts a.ts 1:2-1:2 None",
            "resolve-code-action a.ts action",
            "format a.ts a.ts by 2",
            "format a.ts a.ts by 2 1:2-1:2",
            "document-symbols a.ts a.ts",
            "line-marks a.ts a.ts 2:0-5:0",
            "highlights a.ts a.ts 7 1:2",
            "tab-stops a.ts item",
            "inlay-hints a.ts a.ts 2:0-5:0",
            "prepare-hierarchy a.ts a.ts 7 1:2 Calls",
            "prepare-hierarchy a.ts a.ts 7 1:2 Types",
            "calls a.ts item Incoming",
            "calls a.ts item Outgoing",
            "types a.ts item Supertypes",
            "types a.ts item Subtypes",
            "preview-code-action a.ts a.ts item",
            "method a.ts item run",
            "members a.ts a.ts",
            "inherited-members a.ts a.ts 7 1:2",
            "sources a.ts a.ts 7 1:2",
        ]
    );
}

#[test]
fn nav2_the_provider_has_the_language_and_the_feature() {
    let css = LanguageProvider {
        languages: vec!["css".into(), "scss".into()],
        ..language_provider("a.css")
    };
    let hover_only = provider("b.ts", &[Feature::Hover]);
    let (calls, log) = providers(vec![css, hover_only], |_| ready(Ok(())));
    let hover = calls.hover(&document(), AT).unwrap();
    assert_eq!(wait(hover).unwrap().unwrap().provider, "b.ts");
    assert!(calls.has_feature("typescript", Feature::Hover));
    assert!(!calls.has_feature("typescript", Feature::Rename));
    assert!(calls.has_feature("scss", Feature::Rename));

    let error = calls.prepare_rename(&document(), AT).err().unwrap();
    assert_eq!(error.code, "languages.no-provider");
    assert_eq!(error.place, "document a.ts");
    // A person reads the message: the feature of the contract is in what a plugin has to have.
    assert!(error.message.contains("`typescript`"), "{error}");
    assert!(!error.message.contains("Rename"), "{error}");
    assert!(error.expected.contains("Rename"), "{error}");
    for error in [
        calls.rename("c.ts", &document(), AT, "x").err().unwrap(),
        calls
            .resolve_completion("c.ts", &document(), "x")
            .err()
            .unwrap(),
        calls
            .resolve_code_action("c.ts", &document(), "x")
            .err()
            .unwrap(),
    ] {
        assert_eq!(error.code, "languages.unknown-provider");
    }
    assert_eq!(take(&log), ["hover b.ts a.ts 7 1:2"]);
}

/// U23: nobody is asked about a file that is opened on its own, whatever its language, and the answer says why; the
/// other files are as before.
#[test]
fn u23_no_provider_is_asked_about_a_file_opened_on_its_own() {
    let (calls, log) = providers(vec![language_provider("a.ts")], |_| ready(Ok(())));
    let alone = Document {
        path: "/elsewhere/a.ts".into(),
        ..document()
    };
    calls.keep_alone(&alone.path);
    let refused = [
        calls.hover(&alone, AT).map(drop).unwrap_err(),
        calls
            .code_actions(&alone, Range::at(AT), None)
            .map(drop)
            .unwrap_err(),
    ];
    for error in refused {
        assert_eq!(error.code, "languages.no-provider");
        assert!(error.message.contains("opened on its own"), "{error:?}");
    }
    assert!(take(&log).is_empty());
    let hover = calls.hover(&document(), AT).unwrap();
    futures_lite::future::block_on(hover).unwrap();
    assert_eq!(take(&log).len(), 1, "a file of the project");
}

#[test]
fn nav2_the_triggers_are_the_ones_of_the_providers_of_the_language() {
    let first = LanguageProvider {
        completion_triggers: vec![".".into(), "\"".into()],
        ..language_provider("a.ts")
    };
    let second = LanguageProvider {
        completion_triggers: vec!["/".into(), ".".into()],
        ..provider("b.ts", &[Feature::Completion])
    };
    let (calls, _) = providers(vec![first, second], |_| ready(Ok(())));
    let completion = calls.triggers("typescript", Feature::Completion);
    assert_eq!(completion, [".", "\"", "/"]);
    assert_eq!(calls.triggers("typescript", Feature::Signatures), ["("]);
    assert!(calls.triggers("css", Feature::Completion).is_empty());
}

/// Prettier formats what it is set up for, the language server the rest.
#[test]
fn ed6_the_next_provider_is_asked_when_one_has_nothing_to_say() {
    let first = provider("a.ts", &[Feature::Signatures, Feature::Hover]);
    let second = language_provider("b.ts");
    let (calls, log) = providers(vec![first, second], |call| {
        ready(match call.starts_with("hover a.ts") {
            true => Err(failure()),
            false => Ok(()),
        })
    });
    // Nobody has a signature.
    let signatures = calls
        .signatures(&document(), AT, SignatureReason::Asked)
        .unwrap();
    assert_eq!(wait(signatures).unwrap(), None);
    assert_eq!(
        take(&log),
        [
            "signatures a.ts a.ts 7 1:2 Asked",
            "signatures b.ts a.ts 7 1:2 Asked"
        ]
    );
    // An empty list is nothing either.
    let silent = providers(
        vec![language_provider("a.silent"), language_provider("b.ts")],
        |_| ready(Ok(())),
    );
    let place = silent.0.locate(&document(), AT, Target::Usages).unwrap();
    assert_eq!(wait(place).unwrap().unwrap().provider, "b.ts");
    // An error of one does not hide the other.
    let hover = calls.hover(&document(), AT).unwrap();
    assert_eq!(wait(hover).unwrap().unwrap().provider, "b.ts");
    assert_eq!(
        take(&log),
        ["hover a.ts a.ts 7 1:2", "hover b.ts a.ts 7 1:2"]
    );
    assert_eq!(calls.registry().stats("a").unwrap().errors, 1);
}

#[test]
fn ed6_the_first_answer_ends_the_questions() {
    let both = vec![language_provider("a.ts"), language_provider("b.ts")];
    let (calls, log) = providers(both, |_| ready(Ok(())));
    // No edits are an answer too: the document is formatted already.
    let formatted = calls.format(&document(), None).unwrap();
    assert_eq!(wait(formatted).unwrap().unwrap().provider, "a.ts");
    assert_eq!(take(&log), ["format a.ts a.ts by 2"]);
}

/// A syntax error in a file that Prettier formats: the server would format it in another style.
#[test]
fn ed6_an_error_of_a_formatter_is_the_answer() {
    let both = vec![language_provider("a.prettier"), language_provider("b.ts")];
    let (calls, log) = providers(both, |call| {
        ready(match call.starts_with("format a.prettier") {
            true => Err(failure()),
            false => Ok(()),
        })
    });
    let formatted = calls.format(&document(), None).unwrap();
    assert_eq!(wait(formatted), Err(failure()));
    assert_eq!(take(&log), ["format a.prettier a.ts by 2"]);
}

/// NAV-8: a mark above leads somewhere, or it is not shown; its tooltip is a text of the plugin (QA-4), in
/// the language of the user.
#[test]
fn nav8_a_mark_above_has_a_target_and_a_tooltip_of_the_plugin() {
    let lines = Range::new(Position::new(0, 0), Position::new(9, 0));
    let marks = |id: &str| {
        let (calls, _) = providers(vec![language_provider(id)], |_| ready(Ok(())));
        let asked = calls.line_marks(&document(), lines).unwrap();
        (wait(asked), calls)
    };
    let (answer, calls) = marks("a.ts");
    let answer = answer.unwrap().unwrap();
    let kinds: Vec<_> = answer.value.iter().map(|mark| mark.kind).collect();
    assert_eq!(kinds, [LineMarkKind::Implemented, LineMarkKind::Overrides]);
    let tooltip = &answer.value[1].tooltip;
    assert_eq!(
        calls.provider_text(&answer.provider, tooltip, "en"),
        "Title"
    );
    let (answer, _) = marks("a.untargeted");
    let kinds: Vec<_> = answer
        .unwrap()
        .unwrap()
        .value
        .iter()
        .map(|mark| mark.kind)
        .collect();
    assert_eq!(
        kinds,
        [LineMarkKind::Implemented],
        "the one above without a target goes"
    );
    let (answer, _) = marks("a.untold");
    let error = answer.unwrap_err();
    assert_eq!(error.code, "strings.missing-text");
    assert_eq!(error.place, "plugin a, language provider a.untold");
}

/// QA-4: what the user reads is a text of the plugin, not a diagnostic.
#[test]
fn nav4_a_name_is_refused_in_the_language_of_the_user() {
    let mut a = plugin("a", vec![language_provider("a.refuses").into()]);
    a.manifest.strings = [
        ("en", "refused = \"`%{name}` is a keyword\""),
        ("ru", "refused = \"«%{name}» — ключевое слово\""),
    ]
    .map(|(locale, toml)| StringResource {
        locale: locale.into(),
        toml: format!("title = \"Title\"\n{toml}"),
    })
    .into();
    a.handlers = handlers(|_| ready(Ok(())));
    let registry = Registry::new();
    registry.register(a, TrustLevel::BuiltIn).unwrap();
    let calls = Calls::with_limits(registry, Arc::new(ThreadRuntime), LONG);

    let check = calls.prepare_rename(&document(), AT).unwrap();
    let answer = wait(check).unwrap().unwrap();
    let RenameCheck::Refused(message) = &answer.value else {
        panic!("{answer:?}");
    };
    assert_eq!(
        calls.refusal(&answer.provider, message, "ru"),
        "«import» — ключевое слово"
    );
    let rename = |name: &str| {
        let answer = calls.rename(&answer.provider, &document(), AT, name);
        wait(answer.unwrap())
    };
    let refused = rename("refused").unwrap();
    let RenameAnswer::Refused(message) = &refused else {
        panic!("{refused:?}");
    };
    assert_eq!(
        calls.refusal(&answer.provider, message, "en"),
        "`refused` is a keyword"
    );
    // A text that the plugin does not have is nothing to show.
    let error = rename("absent").unwrap_err();
    assert_eq!(error.code, "strings.missing-text");
    assert_eq!(error.place, "plugin a, language provider a.refuses");
    let (calls, _) = providers(vec![language_provider("a.refuses")], |_| ready(Ok(())));
    let check = calls.prepare_rename(&document(), AT).unwrap();
    assert_eq!(wait(check).unwrap_err().code, "strings.missing-text");
}

#[test]
fn ag6_an_error_is_the_answer_when_nobody_has_another_one() {
    let both = vec![language_provider("a.ts"), language_provider("b.ts")];
    let (calls, log) = providers(both, |call| {
        ready(match call.starts_with("locate a.ts") {
            true => Err(failure()),
            false => Ok(()),
        })
    });
    let place = calls.locate(&document(), AT, Target::Declaration).unwrap();
    assert_eq!(wait(place).unwrap().unwrap().provider, "b.ts");
    calls.registry().unregister("b").unwrap();
    take(&log);
    let place = calls.locate(&document(), AT, Target::Declaration).unwrap();
    assert_eq!(wait(place), Err(failure()));
}

/// A plugin that is removed between two providers is not asked.
#[test]
fn rel1_the_provider_of_a_removed_plugin_is_not_asked() {
    let both = vec![language_provider("a.ts"), language_provider("b.ts")];
    let (calls, log) = providers(both, |_| ready(Ok(())));
    let signatures = calls
        .signatures(&document(), AT, SignatureReason::Asked)
        .unwrap();
    eventually(|| log.lock().unwrap().len() == 1);
    calls.registry().unregister("b").unwrap();
    let error = wait(signatures).unwrap_err();
    assert_eq!(error.code, "call.cancelled");
    assert_eq!(take(&log), ["signatures a.ts a.ts 7 1:2 Asked"]);
}

/// A provider of quick fixes for a test: gives these actions, fails, or never answers; it notes the
/// questions and whether a question it did not answer was dropped.
#[derive(Clone)]
struct Fixes {
    actions: Vec<CodeAction>,
    answer: Answering,
    asked: Log,
    dropped: Arc<AtomicBool>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Answering {
    Now,
    Fails,
    Never,
}

/// Sets the flag when the future that holds it is dropped before it ends.
struct OnDrop(Arc<AtomicBool>);

impl Drop for OnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

fn action(title: &str, kind: CodeActionKind, preferred: bool) -> CodeAction {
    CodeAction {
        title: title.into(),
        kind,
        preferred,
        data: title.into(),
    }
}

impl Fixes {
    fn new(actions: Vec<CodeAction>, answer: Answering) -> Self {
        Self {
            actions,
            answer,
            asked: Log::default(),
            dropped: Arc::default(),
        }
    }

    fn registered(&self, registry: &Registry, plugin_id: &str, trust: TrustLevel) {
        let provider = LanguageProvider {
            id: format!("{plugin_id}.fixes"),
            // A third-party plugin is asked about every language.
            languages: match trust {
                TrustLevel::BuiltIn => vec![DOCUMENT_LANGUAGE.into()],
                TrustLevel::ThirdParty => Vec::new(),
            },
            features: vec![Feature::CodeActions],
            completion_triggers: Vec::new(),
            signature_triggers: Vec::new(),
        };
        let plugin = Plugin {
            handlers: Handlers {
                language_handler: Some(Arc::new(self.clone())),
                ..Handlers::default()
            },
            ..plugin(plugin_id, vec![provider.into()])
        };
        registry.register(plugin, trust).unwrap();
    }
}

fn never<T: Send + 'static>() -> BoxFuture<'static, Result<T, ApiError>> {
    Box::pin(async { Err(failure()) })
}

impl LanguageHandler for Fixes {
    fn code_actions(
        &self,
        provider: String,
        _: Document,
        _: Range,
        kind: Option<CodeActionKind>,
    ) -> BoxFuture<'_, Result<Vec<CodeAction>, ApiError>> {
        self.asked
            .lock()
            .unwrap()
            .push(format!("{provider} {kind:?}"));
        let mut actions = self.actions.clone();
        actions.retain(|action| kind.is_none_or(|kind| kind == action.kind));
        let (answer, dropped) = (self.answer, OnDrop(self.dropped.clone()));
        Box::pin(async move {
            let result = match answer {
                Answering::Now => Ok(actions),
                Answering::Fails => Err(failure()),
                Answering::Never => pending().await,
            };
            std::mem::forget(dropped);
            result
        })
    }

    fn resolve_code_action(
        &self,
        provider: String,
        _: Document,
        data: String,
    ) -> BoxFuture<'_, Result<Vec<DocumentEdits>, ApiError>> {
        self.asked
            .lock()
            .unwrap()
            .push(format!("resolve {provider} {data}"));
        Box::pin(ready(Ok(Vec::new())))
    }

    fn complete(
        &self,
        _: String,
        _: Place,
        _: Option<String>,
    ) -> BoxFuture<'_, Result<CompletionList, ApiError>> {
        never()
    }

    fn resolve_completion(
        &self,
        _: String,
        _: Document,
        _: String,
    ) -> BoxFuture<'_, Result<CompletionDetails, ApiError>> {
        never()
    }

    fn hover(&self, _: String, _: Place) -> BoxFuture<'_, Result<Option<HoverText>, ApiError>> {
        never()
    }

    fn signatures(
        &self,
        _: String,
        _: Place,
        _: SignatureReason,
    ) -> BoxFuture<'_, Result<Option<SignatureHelp>, ApiError>> {
        never()
    }

    fn locate(
        &self,
        _: String,
        _: Place,
        _: Target,
    ) -> BoxFuture<'_, Result<Vec<Location>, ApiError>> {
        never()
    }

    fn prepare_rename(
        &self,
        _: String,
        _: Place,
    ) -> BoxFuture<'_, Result<Option<RenameCheck>, ApiError>> {
        never()
    }

    fn rename(
        &self,
        _: String,
        _: Place,
        _: String,
    ) -> BoxFuture<'_, Result<RenameAnswer, ApiError>> {
        never()
    }

    fn format(
        &self,
        _: String,
        _: Document,
        _: Option<Range>,
    ) -> BoxFuture<'_, Result<Option<Vec<TextEdit>>, ApiError>> {
        never()
    }

    fn document_symbols(
        &self,
        _: String,
        _: Document,
    ) -> BoxFuture<'_, Result<Vec<DocumentSymbol>, ApiError>> {
        never()
    }

    fn line_marks(
        &self,
        _: String,
        _: Document,
        _: Range,
    ) -> BoxFuture<'_, Result<Vec<LineMark>, ApiError>> {
        never()
    }
}

/// What the user reads in the list, and whose it is.
fn listed(actions: &[Answer<CodeAction>]) -> Vec<String> {
    let listed = actions
        .iter()
        .map(|action| format!("{} ({})", action.value.title, action.provider));
    listed.collect()
}

/// PL-8: the quick fixes of a third-party plugin come with the ones of the language server, though the
/// server, registered first, has actions of its own; one list in the order of docs/decisions/0033, each
/// action resolved by its own provider.
#[test]
fn pl8_the_actions_of_all_the_providers_are_one_list_in_the_order_of_0033() {
    let registry = Registry::new();
    let server = Fixes::new(
        vec![
            action("Extract to function", CodeActionKind::Refactoring, false),
            action("Add the type", CodeActionKind::QuickFix, false),
            action("Organize imports", CodeActionKind::OrganizeImports, false),
            action("Add the missing import", CodeActionKind::QuickFix, true),
        ],
        Answering::Now,
    );
    server.registered(&registry, "a", TrustLevel::BuiltIn);
    let checks = Fixes::new(
        vec![
            action("Fix all console.log", CodeActionKind::Source, false),
            action("Remove console.log", CodeActionKind::QuickFix, true),
        ],
        Answering::Now,
    );
    checks.registered(&registry, "acme.checks", TrustLevel::ThirdParty);
    let calls = Calls::with_limits(registry, Arc::new(ThreadRuntime), LONG);

    let actions = calls
        .code_actions(&document(), Range::at(AT), None)
        .unwrap();
    let actions = wait(actions).unwrap();
    assert_eq!(
        listed(&actions),
        [
            "Add the missing import (a.fixes)",
            "Remove console.log (acme.checks.fixes)",
            "Add the type (a.fixes)",
            "Extract to function (a.fixes)",
            "Organize imports (a.fixes)",
            "Fix all console.log (acme.checks.fixes)",
        ]
    );
    assert_eq!(take(&server.asked), ["a.fixes None"]);
    assert_eq!(take(&checks.asked), ["acme.checks.fixes None"]);

    // The edits of an action are asked of the provider that gave it.
    let fix = &actions[1];
    let edits = calls
        .resolve_code_action(&fix.provider, &document(), &fix.value.data)
        .unwrap();
    assert_eq!(wait(edits).unwrap(), []);
    assert_eq!(
        take(&checks.asked),
        ["resolve acme.checks.fixes Remove console.log"]
    );
    assert!(take(&server.asked).is_empty());

    // A kind: of all of them too (Optimize Imports).
    let imports = Some(CodeActionKind::OrganizeImports);
    let actions = calls
        .code_actions(&document(), Range::at(AT), imports)
        .unwrap();
    assert_eq!(
        listed(&wait(actions).unwrap()),
        ["Organize imports (a.fixes)"]
    );
    assert_eq!(
        take(&checks.asked),
        ["acme.checks.fixes Some(OrganizeImports)"]
    );
}

/// REL-1, AR-4: a provider that fails does not hide the others, and one that does not answer keeps the list
/// from the user for ACTIONS_PATIENCE at most once another has given actions; then it is cancelled.
#[test]
fn rel1_ar4_a_failed_or_stuck_provider_does_not_hold_the_actions_of_the_others() {
    let registry = Registry::new();
    let failing = Fixes::new(Vec::new(), Answering::Fails);
    failing.registered(&registry, "a", TrustLevel::BuiltIn);
    let stuck = Fixes::new(
        vec![action("Never shown", CodeActionKind::QuickFix, true)],
        Answering::Never,
    );
    stuck.registered(&registry, "acme.stuck", TrustLevel::ThirdParty);
    let checks = Fixes::new(
        vec![action("Remove console.log", CodeActionKind::QuickFix, true)],
        Answering::Now,
    );
    checks.registered(&registry, "acme.checks", TrustLevel::ThirdParty);
    let runtime = ManualRuntime::new();
    let calls = Calls::with_limits(registry, runtime.clone(), LONG);

    let mut actions = calls
        .code_actions(&document(), Range::at(AT), None)
        .unwrap();
    assert!(
        runtime.result(&mut actions).is_none(),
        "the stuck one has a moment"
    );
    runtime.advance(ACTIONS_PATIENCE - Duration::from_millis(1));
    assert!(runtime.result(&mut actions).is_none());
    runtime.advance(Duration::from_millis(1));
    let actions = runtime
        .result(&mut actions)
        .expect("the list without the stuck one");
    assert_eq!(
        listed(&actions.unwrap()),
        ["Remove console.log (acme.checks.fixes)"]
    );
    runtime.run();
    assert!(
        stuck.dropped.load(Ordering::SeqCst),
        "its question is cancelled"
    );
    assert_eq!(
        calls.registry().stats("a").unwrap().errors,
        1,
        "the failure is counted"
    );

    // Nobody gave anything: the error is the answer; nothing given is not an error.
    calls.registry().unregister("acme.checks").unwrap();
    calls.registry().unregister("acme.stuck").unwrap();
    let mut failed = calls
        .code_actions(&document(), Range::at(AT), None)
        .unwrap();
    assert_eq!(runtime.result(&mut failed), Some(Err(failure())));
    let silent = Fixes::new(Vec::new(), Answering::Now);
    silent.registered(calls.registry(), "acme.silent", TrustLevel::ThirdParty);
    let mut nothing = calls
        .code_actions(&document(), Range::at(AT), None)
        .unwrap();
    assert_eq!(runtime.result(&mut nothing), Some(Ok(Vec::new())));
}

/// AR-4: Alt+Enter again or Escape drops the request, and the questions to all providers go with it.
#[test]
fn ar4_a_request_for_actions_that_is_dropped_cancels_the_question_of_every_provider() {
    let registry = Registry::new();
    let server = Fixes::new(Vec::new(), Answering::Never);
    server.registered(&registry, "a", TrustLevel::BuiltIn);
    let checks = Fixes::new(Vec::new(), Answering::Never);
    checks.registered(&registry, "acme.checks", TrustLevel::ThirdParty);
    let runtime = ManualRuntime::new();
    let calls = Calls::with_limits(registry, runtime.clone(), LONG);

    let mut actions = calls
        .code_actions(&document(), Range::at(AT), None)
        .unwrap();
    assert!(runtime.result(&mut actions).is_none());
    assert_eq!(
        take(&server.asked).len() + take(&checks.asked).len(),
        2,
        "both asked at once"
    );
    drop(actions);
    runtime.run();
    assert!(server.dropped.load(Ordering::SeqCst));
    assert!(checks.dropped.load(Ordering::SeqCst));
}

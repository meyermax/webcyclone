//! Which provider is asked, and what.

use super::*;
use crate::{
    api::{
        documents::{Document, Indentation},
        languages::{
            Feature, LanguageProvider, LineMarkKind, RenameAnswer, RenameCheck, SignatureReason,
            Target,
        },
        manifest::StringResource,
        text::{Position, Range},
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
    assert_eq!(wait(actions).unwrap().unwrap().value.len(), 1);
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
    assert!(error.message.contains("Rename"), "{error}");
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

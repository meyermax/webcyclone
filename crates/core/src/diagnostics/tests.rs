use std::path::Path;

use futures_lite::future::{block_on, poll_once};

use super::*;
use crate::{
    api::{
        Plugin,
        diagnostics::Severity,
        manifest::Contribution,
        text::{Position, Range},
    },
    point::TrustLevel,
    testing::{ManualRuntime, handlers, language_provider, plugin, wait},
};

struct Published {
    runtime: Arc<ManualRuntime>,
    registry: Registry,
    store: DiagnosticsStore,
}

impl Published {
    /// With the providers `a.ts` and `b.lint`.
    fn new() -> Self {
        let runtime = ManualRuntime::new();
        let registry = Registry::new();
        for (id, provider) in [("a", "a.ts"), ("b", "b.lint")] {
            let contributions: Vec<Contribution> = vec![language_provider(provider).into()];
            let plugin = Plugin {
                handlers: handlers(|_| std::future::ready(Ok(()))),
                ..plugin(id, contributions)
            };
            registry.register(plugin, TrustLevel::BuiltIn).unwrap();
        }
        let paths = Arc::new(ProjectPaths::new(Path::new("/project")).unwrap());
        Self {
            store: DiagnosticsStore::new(registry.clone(), paths, &*runtime),
            runtime,
            registry,
        }
    }

    fn publish(&self, provider: &str, path: &str, version: Option<u32>, messages: &[&str]) {
        let diagnostics = messages.iter().map(|message| diagnostic(message));
        self.store
            .publish(provider.into(), path.into(), version, diagnostics.collect())
            .unwrap();
    }

    fn messages(&self, path: &str) -> Vec<String> {
        let published = self.store.of(path).into_iter();
        let messages = published.flat_map(|published| {
            let messages = published.diagnostics.iter();
            let messages = messages.map(|diagnostic| diagnostic.message.clone());
            messages.collect::<Vec<_>>()
        });
        messages.collect()
    }
}

fn diagnostic(message: &str) -> Diagnostic {
    Diagnostic {
        range: Range::at(Position::new(0, 0)),
        severity: Severity::Error,
        message: message.into(),
        code: None,
        source: None,
        tags: Vec::new(),
        related: Vec::new(),
    }
}

#[test]
fn nav5_a_publication_replaces_the_last_one_of_the_provider() {
    let published = Published::new();
    published.publish("b.lint", "a.ts", Some(1), &["unused"]);
    published.publish("a.ts", "a.ts", Some(1), &["wrong", "missing"]);
    published.publish("a.ts", "b.ts", None, &["other"]);
    assert_eq!(published.messages("a.ts"), ["wrong", "missing", "unused"]);
    published.publish("a.ts", "a.ts", Some(2), &["new"]);
    assert_eq!(published.messages("a.ts"), ["new", "unused"]);

    let files = published.store.files();
    assert_eq!(files.keys().collect::<Vec<_>>(), ["a.ts", "b.ts"]);
    assert_eq!(files["a.ts"][0].provider, "a.ts");
    assert_eq!(files["a.ts"][0].version, Some(2));
    assert_eq!(files["a.ts"][1].version, Some(1));
    assert_eq!(published.messages("c.ts"), Vec::<String>::new());
}

#[test]
fn nav5_an_empty_publication_takes_everything_back() {
    let published = Published::new();
    published.publish("a.ts", "a.ts", Some(1), &["wrong"]);
    published.publish("a.ts", "b.ts", None, &["wrong"]);
    published.publish("a.ts", "a.ts", Some(2), &[]);
    published.publish("a.ts", "b.ts", None, &[]);
    assert!(published.store.files().is_empty());
    let of = published.store.of("a.ts");
    assert_eq!((of.len(), of[0].version), (1, Some(2)), "it looked");
    assert!(published.store.of("b.ts").is_empty());
}

/// The answer for the old text comes after the one for the new text.
#[test]
fn nav5_diagnostics_of_an_older_version_are_ignored() {
    let published = Published::new();
    let mut updates = published.store.subscribe();
    published.publish("a.ts", "a.ts", Some(5), &["new"]);
    updates.try_next();
    published.publish("a.ts", "a.ts", Some(4), &["old"]);
    assert_eq!(published.messages("a.ts"), ["new"]);
    assert!(updates.try_next().is_empty(), "nothing changed");
    // Of the same version there may be more, and of a file that is closed there is no version.
    published.publish("a.ts", "a.ts", Some(5), &["new", "more"]);
    assert_eq!(published.messages("a.ts"), ["new", "more"]);
    published.publish("a.ts", "a.ts", None, &["closed"]);
    assert_eq!(published.messages("a.ts"), ["closed"]);
    // Another provider has versions of its own.
    published.publish("b.lint", "a.ts", Some(1), &["unused"]);
    assert_eq!(published.messages("a.ts"), ["closed", "unused"]);
}

#[test]
fn nav5_readers_learn_which_files_changed() {
    let published = Published::new();
    let mut updates = published.store.subscribe();
    assert_eq!(block_on(poll_once(updates.next())), None);
    published.publish("a.ts", "a.ts", Some(1), &["x"]);
    published.publish("a.ts", "/project/src/b.ts", None, &["x"]);
    published.publish("a.ts", "a.ts", Some(2), &["x"]);
    let changed = wait(updates.next()).unwrap();
    let paths: Vec<_> = changed.iter().map(String::as_str).collect();
    assert_eq!(paths, ["a.ts", "src/b.ts"], "a file has one name");
}

#[test]
fn rel1_the_diagnostics_of_a_removed_provider_are_gone() {
    let published = Published::new();
    let mut updates = published.store.subscribe();
    published.publish("a.ts", "a.ts", Some(1), &["wrong"]);
    published.publish("b.lint", "a.ts", Some(1), &["unused"]);
    published.publish("a.ts", "b.ts", None, &["wrong"]);
    updates.try_next();
    published.registry.unregister("a").unwrap();
    published.runtime.run();
    assert_eq!(published.messages("a.ts"), ["unused"]);
    assert!(published.store.of("b.ts").is_empty());
    let changed = updates.try_next();
    assert!(changed.contains("a.ts") && changed.contains("b.ts"));

    // Before the core hears that the provider is gone.
    let late = published
        .store
        .publish("a.ts".into(), "a.ts".into(), None, vec![]);
    assert_eq!(late.unwrap_err().code, "languages.unknown-provider");
    published.registry.withdraw_all("b").unwrap();
    published.runtime.run();
    assert!(published.store.files().is_empty());
}

#[test]
fn ag6_a_publication_names_a_provider_and_a_file() {
    let published = Published::new();
    let publish = |provider: &str, path: &str| {
        let published = published
            .store
            .publish(provider.into(), path.into(), None, Vec::new());
        published.unwrap_err()
    };
    assert_eq!(publish("c.ts", "a.ts").code, "languages.unknown-provider");
    assert_eq!(publish("a.ts", "../a.ts").code, "project.outside-root");
}

#[test]
fn rel1_there_is_a_limit_for_the_diagnostics_of_a_file() {
    let published = Published::new();
    let many = vec!["x"; MAX_OF_A_FILE + 1];
    published.publish("a.ts", "a.ts", None, &many);
    assert_eq!(published.messages("a.ts").len(), MAX_OF_A_FILE);
}

/// PL-16, AR-4, docs/decisions/0216: a popup shows a message whole, so a message is not megabytes, nor are the places
/// that explain it thousands.
#[test]
fn s7_pl16_a_message_of_a_diagnostic_is_cut() {
    use crate::api::{diagnostics::RelatedPlace, languages::Location};
    let f = Published::new();
    let long = "x".repeat(1 << 20);
    let place = RelatedPlace {
        location: Location {
            path: "a.ts".into(),
            range: Range::at(Position::new(0, 0)),
        },
        message: long.clone(),
    };
    let found = Diagnostic {
        related: vec![place; 200],
        ..diagnostic(&long)
    };
    f.store
        .publish("a.ts".into(), "a.ts".into(), None, vec![found])
        .unwrap();
    let kept = f.store.of("a.ts").remove(0).diagnostics[0].clone();
    assert_eq!(kept.message.chars().count(), MAX_MESSAGE + 1);
    assert_eq!(kept.related.len(), MAX_RELATED);
    assert_eq!(kept.related[0].message.chars().count(), MAX_MESSAGE + 1);
}

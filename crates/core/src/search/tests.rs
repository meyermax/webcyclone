use std::{
    future::{pending, ready},
    time::Duration,
};

use futures_lite::future::{block_on, poll_once};

use super::*;
use crate::{
    api::{
        BoxFuture, Handlers, Plugin, manifest::Contribution, search::SearchTarget,
        search_handler::SearchHandler,
    },
    point::TrustLevel,
    registry::Registry,
    testing::{ManualRuntime, plugin, search_source, wait},
};

type Looking = dyn Fn(&str, SearchQuery) -> BoxFuture<'static, Result<(), ApiError>> + Send + Sync;

struct Source(Box<Looking>);

impl SearchHandler for Source {
    fn search(&self, source: String, query: SearchQuery) -> BoxFuture<'_, Result<(), ApiError>> {
        (self.0)(&source, query)
    }
}

struct Found {
    runtime: Arc<ManualRuntime>,
    registry: Registry,
    results: SearchResults,
}

impl Found {
    fn new() -> Self {
        let runtime = ManualRuntime::new();
        let registry = Registry::new();
        let calls = Calls::new(registry.clone(), runtime.clone());
        Self {
            results: SearchResults::new(calls, runtime.clone()),
            runtime,
            registry,
        }
    }

    fn register(
        &self,
        id: &str,
        kinds: &[SearchKind],
        looking: impl Fn(&str, SearchQuery) -> BoxFuture<'static, Result<(), ApiError>>
        + Send
        + Sync
        + 'static,
    ) {
        let sources = kinds.iter().map(|kind| -> Contribution {
            let name = format!("{id}.{kind:?}").to_lowercase();
            search_source(&name, *kind).into()
        });
        let plugin = Plugin {
            handlers: Handlers {
                search_handler: Some(Arc::new(Source(Box::new(looking)))),
                ..Handlers::default()
            },
            ..plugin(id, sources.collect())
        };
        // PL-10: open to third-party plugins.
        self.registry
            .register(plugin, TrustLevel::ThirdParty)
            .unwrap();
    }

    fn start(&self, kind: SearchKind, text: &str, limit: u32) -> SearchRun {
        self.results.start(kind, text, limit, &options())
    }

    /// Everything there is already.
    fn updates(&self, run: &mut SearchRun) -> Vec<String> {
        self.runtime.run();
        let mut lines = Vec::new();
        while let Some(update) = run.try_next() {
            lines.push(match update {
                SearchUpdate::Results { source, results } => {
                    let labels = results.into_iter().map(|result| result.label);
                    format!("{source}: {}", labels.collect::<Vec<_>>().join(" "))
                }
                SearchUpdate::Ended { source, result } => match result {
                    Ok(()) => format!("{source} ended"),
                    Err(error) => format!("{source} {}", error.code),
                },
            });
        }
        lines
    }
}

fn options() -> SearchOptions {
    SearchOptions {
        match_case: true,
        whole_word: false,
        regular_expression: false,
        files: vec!["*.ts".into()],
    }
}

fn result(label: &str) -> SearchResult {
    SearchResult {
        label: label.into(),
        matches: Vec::new(),
        detail: None,
        icon: None,
        rank: 0,
        target: SearchTarget::File(label.into()),
    }
}

fn results(labels: &[&str]) -> Vec<SearchResult> {
    labels.iter().map(|label| result(label)).collect()
}

#[test]
fn nav6_the_results_come_in_parts_before_the_search_ends() {
    let found = Found::new();
    let (go_on, pause) = async_channel::unbounded::<()>();
    let results_service = found.results.clone();
    found.register("a", &[SearchKind::Files], move |_, query| {
        let (service, pause) = (results_service.clone(), pause.clone());
        Box::pin(async move {
            assert!(service.add(query.run, results(&["one", "two"]))?);
            let _ = pause.recv().await;
            assert!(service.add(query.run, results(&["three"]))?);
            Ok(())
        })
    });
    let mut run = found.start(SearchKind::Files, "o", 10);
    assert_eq!(found.updates(&mut run), ["a.files: one two"]);
    assert_eq!(block_on(poll_once(run.next())), None);
    go_on.try_send(()).unwrap();
    assert_eq!(found.updates(&mut run), ["a.files: three", "a.files ended"]);
    assert_eq!(wait(run.next()), None);
}

#[test]
fn nav6_every_source_of_the_kind_is_asked_with_the_query() {
    let found = Found::new();
    let asked = Arc::new(Mutex::new(Vec::new()));
    for id in ["a", "b"] {
        let asked = asked.clone();
        found.register(
            id,
            &[SearchKind::Files, SearchKind::Text],
            move |source, query| {
                asked.lock().unwrap().push((source.to_owned(), query));
                Box::pin(ready(Ok(())))
            },
        );
    }
    let mut run = found.start(SearchKind::Text, "needle ", 7);
    assert_eq!(found.updates(&mut run), ["a.text ended", "b.text ended"]);
    let asked = asked.lock().unwrap();
    let sources: Vec<_> = asked.iter().map(|(source, _)| source.as_str()).collect();
    assert_eq!(sources, ["a.text", "b.text"]);
    for (_, query) in &*asked {
        assert_eq!((query.text.as_str(), query.limit), ("needle ", 7));
        assert_eq!(query.options, options());
    }
    assert_ne!(asked[0].1.run, asked[1].1.run);
}

/// The next key press: the source learns it, and nothing of the old search comes.
#[test]
fn nav6_a_search_that_is_dropped_is_cancelled() {
    struct Knows(Arc<Mutex<u32>>);

    impl Drop for Knows {
        fn drop(&mut self) {
            *self.0.lock().unwrap() += 1;
        }
    }

    let found = Found::new();
    let runs = Arc::new(Mutex::new(Vec::new()));
    let dropped = Arc::new(Mutex::new(0));
    found.register("a", &[SearchKind::Files], {
        let (runs, dropped) = (runs.clone(), dropped.clone());
        move |_, query| {
            runs.lock().unwrap().push(query.run);
            let knows = Knows(dropped.clone());
            Box::pin(async move {
                let _knows = knows;
                pending().await
            })
        }
    });
    let first = found.start(SearchKind::Files, "a", 10);
    found.runtime.run();
    let first_run = runs.lock().unwrap()[0];
    assert!(found.results.add(first_run, results(&["x"])).unwrap());
    let mut second = found.start(SearchKind::Files, "ab", 10);
    drop(first);
    // At once, also for a source that goes on in a thread of its own.
    assert!(!found.results.add(first_run, results(&["y"])).unwrap());
    found.runtime.run();
    assert_eq!(*dropped.lock().unwrap(), 1);
    assert_eq!(found.updates(&mut second), Vec::<String>::new());
    let second_run = runs.lock().unwrap()[1];
    assert!(found.results.add(second_run, results(&["z"])).unwrap());
    assert_eq!(found.updates(&mut second), ["a.files: z"]);
    drop(second);
    found.runtime.run();
    assert!(lock(&found.results.runs).running.is_empty());
    let stats = found.registry.stats("a").unwrap();
    assert_eq!((stats.calls, stats.errors), (2, 0));
}

/// A search that is dropped before its handler began: typing is faster than the executor.
#[test]
fn nav6_a_search_that_is_dropped_at_once_is_not_started() {
    let found = Found::new();
    found.register("a", &[SearchKind::Files], |_, _| panic!("not called"));
    drop(found.start(SearchKind::Files, "a", 10));
    found.runtime.run();
    assert_eq!(found.registry.stats("a").unwrap().calls, 0);
    assert!(lock(&found.results.runs).running.is_empty());
}

#[test]
fn rel1_a_source_is_told_when_there_is_enough() {
    let found = Found::new();
    let service = found.results.clone();
    found.register("a", &[SearchKind::Files], move |_, query| {
        let service = service.clone();
        Box::pin(async move {
            assert!(service.add(query.run, results(&["1", "2"]))?);
            assert!(!service.add(query.run, results(&["3", "4", "5"]))?);
            assert!(!service.add(query.run, results(&["6"]))?);
            Ok(())
        })
    });
    let mut run = found.start(SearchKind::Files, "a", 3);
    assert_eq!(
        found.updates(&mut run),
        ["a.files: 1 2", "a.files: 3", "a.files ended"]
    );
}

#[test]
fn rel1_too_many_results_at_once_are_refused() {
    let found = Found::new();
    let service = found.results.clone();
    found.register("a", &[SearchKind::Files], move |_, query| {
        let service = service.clone();
        Box::pin(async move {
            let many = vec![result("x"); MAX_AT_ONCE + 1];
            service.add(query.run, many).map(drop)
        })
    });
    let mut run = found.start(SearchKind::Files, "a", u32::MAX);
    assert_eq!(found.updates(&mut run), ["a.files search.too-many-results"]);
}

#[test]
fn rel1_a_source_that_fails_does_not_stop_the_others() {
    let found = Found::new();
    let service = found.results.clone();
    found.register("a", &[SearchKind::Files], |_, _| {
        Box::pin(async { panic!("broken on purpose") })
    });
    found.register("b", &[SearchKind::Files], move |_, query| {
        let service = service.clone();
        Box::pin(async move { service.add(query.run, results(&["x"])).map(drop) })
    });
    found.register("c", &[SearchKind::Files], |_, _| Box::pin(pending()));
    let mut run = found.start(SearchKind::Files, "a", 10);
    assert_eq!(
        found.updates(&mut run),
        ["a.files call.panic", "b.files: x", "b.files ended"]
    );
    found.runtime.advance(Duration::from_millis(59_999));
    assert_eq!(found.updates(&mut run), Vec::<String>::new());
    found.runtime.advance(Duration::from_millis(1));
    assert_eq!(found.updates(&mut run), ["c.files call.timeout"]);
    assert_eq!(wait(run.next()), None);
}

#[test]
fn nav6_nothing_is_looked_for_without_a_text_or_a_source() {
    let found = Found::new();
    found.register("a", &[SearchKind::Files], |_, _| panic!("not called"));
    for (kind, text) in [(SearchKind::Files, " \t"), (SearchKind::Symbols, "a")] {
        let mut run = found.start(kind, text, 10);
        found.runtime.run();
        assert_eq!(wait(run.next()), None);
    }
    assert!(!found.results.add(77, results(&["x"])).unwrap());
}

use std::{
    future::{pending, ready},
    path::Path,
    time::Duration,
};

use futures_lite::future::{block_on, poll_once};

use super::*;
use crate::{
    api::{
        BoxFuture, Handlers, Plugin,
        commands::Argument,
        manifest::Contribution,
        search::{CommandTarget, SearchTarget},
        search_handler::SearchHandler,
        text::Span,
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
        let paths = ProjectPaths::new(Path::new("/project")).unwrap();
        Self {
            results: SearchResults::new(calls, runtime.clone(), Arc::new(paths)),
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
        // PL-10: open to third-party plugins too (`registry::tests`, `ar5_…`).
        self.registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    }

    fn start(&self, kind: SearchKind, text: &str, limit: u32) -> SearchRun {
        self.results.start(kind, text, limit, &options()).unwrap()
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
        directory: None,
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

/// Find in Files in a directory: the source is told, and the path has the only name it may have.
#[test]
fn nav7_a_search_may_be_limited_to_a_directory() {
    let found = Found::new();
    let asked = Arc::new(Mutex::new(Vec::new()));
    found.register("a", &[SearchKind::Text], {
        let asked = asked.clone();
        move |_, query| {
            asked.lock().unwrap().push(query.options.directory);
            Box::pin(ready(Ok(())))
        }
    });
    let start = |directory: Option<&str>| {
        let options = SearchOptions {
            directory: directory.map(str::to_owned),
            ..options()
        };
        found.results.start(SearchKind::Text, "x", 10, &options)
    };
    for directory in [
        None,
        Some("src/api"),
        Some("/project/src/api"),
        Some("/project"),
        Some(""),
        Some("/usr/lib"),
    ] {
        let run = start(directory).unwrap();
        found.runtime.run();
        drop(run);
    }
    let inside = || Some("src/api".to_owned());
    assert_eq!(
        *asked.lock().unwrap(),
        [
            None,
            inside(),
            inside(),
            None,
            None,
            Some("/usr/lib".into())
        ]
    );
    for directory in ["../other", "src//api"] {
        let error = start(Some(directory)).err().expect(directory);
        assert!(error.code.starts_with("project."), "{error}");
    }
}

/// Two spaces are something to find in a text.
#[test]
fn nav7_spaces_are_looked_for_in_texts_only() {
    let found = Found::new();
    let all = [
        SearchKind::Files,
        SearchKind::Symbols,
        SearchKind::Actions,
        SearchKind::Text,
    ];
    found.register("a", &all, |_, _| Box::pin(ready(Ok(()))));
    let ended = |kind, text| {
        let mut run = found.start(kind, text, 10);
        found.updates(&mut run).len()
    };
    for kind in all {
        assert_eq!(ended(kind, ""), 0);
        let expected = usize::from(kind == SearchKind::Text);
        for text in ["  ", "\t", " \u{a0}"] {
            assert_eq!(ended(kind, text), expected, "{kind:?} {text:?}");
        }
        assert_eq!(ended(kind, "x"), 1);
    }
}

/// A line of a minified file.
#[test]
fn ar4_a_long_line_is_cut_around_what_was_found() {
    let found = Found::new();
    let service = found.results.clone();
    found.register("a", &[SearchKind::Text], move |_, query| {
        let service = service.clone();
        Box::pin(async move {
            let at = 5_000_000;
            let label = format!("{}needle{}", "й".repeat(at as usize), "x".repeat(5_000_000));
            let long = SearchResult {
                label,
                matches: vec![Span {
                    start: at,
                    end: at + 6,
                }],
                detail: Some("d".repeat(5_000)),
                ..result("")
            };
            service.add(query.run, vec![long]).map(drop)
        })
    });
    let mut run = found.start(SearchKind::Text, "needle", 10);
    found.runtime.run();
    let Some(SearchUpdate::Results { results, .. }) = run.try_next() else {
        panic!("there is a result");
    };
    let SearchResult {
        label,
        matches,
        detail,
        ..
    } = &results[0];
    assert!(label.chars().count() <= 502, "{}", label.chars().count());
    let span = matches[0].start as usize..matches[0].end as usize;
    let matched: String = label.chars().skip(span.start).take(span.len()).collect();
    assert_eq!(matched, "needle");
    assert!(detail.as_ref().unwrap().chars().count() <= 502);
}

/// Which results of too many are kept, nobody else decides: the source adds the best first.
#[test]
fn nav6_of_too_many_results_the_first_ones_are_kept() {
    let found = Found::new();
    let service = found.results.clone();
    found.register("a", &[SearchKind::Files], move |_, query| {
        let service = service.clone();
        Box::pin(async move {
            let ranked = |label: &str, rank| SearchResult {
                rank,
                ..result(label)
            };
            let first = vec![ranked("App.tsx", 9), ranked("apple.ts", 5)];
            assert!(service.add(query.run, first)?);
            let rest = vec![ranked("a-p-p.ts", 1), ranked("late.ts", 99)];
            assert!(!service.add(query.run, rest)?);
            Ok(())
        })
    });
    let mut run = found.start(SearchKind::Files, "app", 3);
    assert_eq!(
        found.updates(&mut run),
        [
            "a.files: App.tsx apple.ts",
            "a.files: a-p-p.ts",
            "a.files ended"
        ]
    );
}

/// What is chosen says what to run it with.
#[test]
fn pl10_a_result_runs_a_command_with_arguments() {
    let found = Found::new();
    let service = found.results.clone();
    found.register("a", &[SearchKind::Actions], move |_, query| {
        let service = service.clone();
        Box::pin(async move {
            let run = SearchResult {
                target: SearchTarget::Command(CommandTarget {
                    command: "npm.run".into(),
                    arguments: vec![Argument::new("script", "build")],
                }),
                ..result("build")
            };
            service.add(query.run, vec![run]).map(drop)
        })
    });
    let mut run = found.start(SearchKind::Actions, "build", 3);
    found.runtime.run();
    let Some(SearchUpdate::Results { results, .. }) = run.try_next() else {
        panic!("there is a result");
    };
    let SearchTarget::Command(target) = &results[0].target else {
        panic!("{:?}", results[0].target);
    };
    assert_eq!(target.command, "npm.run");
    assert_eq!(target.arguments, [Argument::new("script", "build")]);
}

/// UI-10: a search that goes on is an operation under the words searched for; its button cancels the call of the
/// source, as a search that is dropped is cancelled.
#[test]
fn ui10_a_search_is_shown_under_its_words_and_its_button_cancels_it() {
    use crate::operations::{CoreText, Operations, SHOWN_AFTER, ShownText, TOLD_EVERY};
    let found = Found::new();
    let operations = Operations::new(found.runtime.clone());
    found
        .registry
        .set_operations(operations.of_project(Path::new("/project")));
    let dropped = Arc::new(Mutex::new(0));
    found.register("a", &[SearchKind::Text], {
        let dropped = dropped.clone();
        move |_, _| {
            struct Knows(Arc<Mutex<u32>>);
            impl Drop for Knows {
                fn drop(&mut self) {
                    *self.0.lock().unwrap() += 1;
                }
            }
            let knows = Knows(dropped.clone());
            Box::pin(async move {
                let _knows = knows;
                pending().await
            })
        }
    });
    let mut run = found.start(SearchKind::Text, "needle", 10);
    found.runtime.advance(SHOWN_AFTER);
    let shown = operations.shown("en", Some(Path::new("/project")));
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!(
        shown[0].title,
        ShownText::Core(CoreText::Searching {
            text: "needle".into()
        })
    );
    assert!(shown[0].can_stop, "a search may always be stopped");
    assert!(operations.stop(shown[0].id));
    found.runtime.advance(TOLD_EVERY);
    assert_eq!(
        *dropped.lock().unwrap(),
        1,
        "the call of the source is cancelled"
    );
    assert_eq!(found.updates(&mut run), ["a.text call.cancelled"]);
    assert_eq!(
        operations.shown("en", Some(Path::new("/project"))),
        Vec::new()
    );
    assert_eq!(operations.running(), 0);
}

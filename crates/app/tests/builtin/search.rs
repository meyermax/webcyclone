//! The built-in plugin `search` with the core and the services of `core::testing`: the list of files, the
//! sources of names and of text, the events of the project (NAV-6, NAV-7, PL-10, AR-4). The tests of `main`, with their
//! text, on a runtime that moves when the test says so.

use std::{
    collections::BTreeSet,
    future::poll_fn,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Poll, Waker},
};

use webcyclone_builtin_search::{FILES, TEXT};
use webcyclone_core::{
    SearchRun, SearchUpdate, TrustLevel,
    api::{
        BoxFuture, Host,
        documents::{ActiveEditor, Document, DocumentEdits, DocumentText, Documents},
        errors::ApiError,
        project::{ChangeKind, DirectoryEntry, EntryTime, FileChange, Project, ProjectEvent},
        search::{SearchKind, SearchOptions, SearchResult, SearchTarget},
        text::{Position, Range, Span, TextEdit},
    },
    testing::{ManualRuntime, TestHost},
};

/// What a search found and how it ended.
#[derive(Debug, Default)]
struct Found {
    /// The parts as they came.
    parts: Vec<Vec<SearchResult>>,
    ended: Option<Result<(), ApiError>>,
}

impl Found {
    fn results(&self) -> Vec<&SearchResult> {
        self.parts.iter().flatten().collect()
    }

    /// The paths of the files found, in the order of the results.
    fn paths(&self) -> Vec<String> {
        self.results()
            .into_iter()
            .map(|result| path(result).to_owned())
            .collect()
    }
}

fn path(result: &SearchResult) -> &str {
    match &result.target {
        SearchTarget::File(path) => path,
        SearchTarget::Location(location) => &location.path,
        SearchTarget::Command(command) => panic!("a command: {command:?}"),
    }
}

/// What it found until now.
fn take(run: &mut SearchRun, found: &mut Found) {
    while let Some(update) = run.try_next() {
        match update {
            SearchUpdate::Results { results, .. } => found.parts.push(results),
            SearchUpdate::Ended { result, .. } => found.ended = Some(result),
        }
    }
}

fn options() -> SearchOptions {
    SearchOptions {
        directory: None,
        match_case: false,
        whole_word: false,
        regular_expression: false,
        files: Vec::new(),
    }
}

/// A project in memory with the plugin.
struct Search {
    host: TestHost,
}

impl Search {
    fn new(files: &[(&str, &str)], runtime: &Arc<ManualRuntime>) -> Self {
        Self::with(files, |host| host, runtime)
    }

    /// With services of its own around the ones of the test host.
    fn with(
        files: &[(&str, &str)],
        services: impl FnOnce(Host) -> Host,
        runtime: &Arc<ManualRuntime>,
    ) -> Self {
        let host = TestHost::new(runtime.clone());
        for (path, text) in files {
            host.documents.add_file(path, text);
        }
        let plugin = webcyclone_builtin_search::plugin(services(host.host()));
        host.registry.register(plugin, TrustLevel::BuiltIn).unwrap();
        runtime.run();
        Self { host }
    }

    fn start(
        &self,
        kind: SearchKind,
        text: &str,
        limit: u32,
        options: &SearchOptions,
    ) -> SearchRun {
        let search = &self.host.services.search;
        search.start(kind, text, limit, options).unwrap()
    }

    fn find(
        &self,
        kind: SearchKind,
        text: &str,
        limit: u32,
        options: &SearchOptions,
        runtime: &Arc<ManualRuntime>,
    ) -> Found {
        let mut run = self.start(kind, text, limit, options);
        runtime.run();
        let mut found = Found::default();
        take(&mut run, &mut found);
        assert!(found.ended.is_some(), "the search of `{text}` ended");
        found
    }

    /// The paths found by name, best first.
    fn names(&self, text: &str, runtime: &Arc<ManualRuntime>) -> Vec<String> {
        let found = self.find(SearchKind::Files, text, 100, &options(), runtime);
        found.ended.clone().unwrap().unwrap();
        found.paths()
    }

    /// Every file of the list: the files of these tests have a `.` in their names.
    fn listed(&self, runtime: &Arc<ManualRuntime>) -> BTreeSet<String> {
        let found = self.find(SearchKind::Files, ".", 1_000, &options(), runtime);
        found.paths().into_iter().collect()
    }

    fn text(&self, text: &str, options: &SearchOptions, runtime: &Arc<ManualRuntime>) -> Found {
        self.find(SearchKind::Text, text, 1_000, options, runtime)
    }

    fn changed(&self, changes: &[(&str, ChangeKind)], runtime: &Arc<ManualRuntime>) {
        let changes = changes.iter().map(|&(path, kind)| FileChange {
            path: path.into(),
            kind,
        });
        let event = ProjectEvent::FilesChanged(changes.collect());
        self.host.calls.project_event(event);
        runtime.run();
    }

    fn stats(&self) -> (u64, Option<ApiError>) {
        let stats = self.host.registry.stats("search").unwrap();
        (stats.errors, stats.last_error)
    }
}

fn set(paths: &[&str]) -> BTreeSet<String> {
    paths.iter().map(|&path| path.to_owned()).collect()
}

const PROJECT: &[(&str, &str)] = &[
    (
        "src/main.ts",
        "import { User } from './user';\nconst user = new User();\n",
    ),
    ("src/user.ts", "export class User {}\n"),
    (
        "src/components/MainMenu.tsx",
        "export const MainMenu = () => null;\n",
    ),
    (
        "docs/Главная.md",
        "# Главная страница\nпользователь 👋 user\n",
    ),
    ("README.md", "The user guide.\n"),
];

/// The list is there when the plugin starts, the best match is the first one.
#[test]
fn nav6_files_are_found_by_name_the_best_first() {
    let runtime = &ManualRuntime::new();
    let search = Search::new(PROJECT, runtime);
    assert_eq!(
        search.names("main", runtime),
        ["src/main.ts", "src/components/MainMenu.tsx"]
    );
    assert_eq!(
        search.names("MM", runtime)[0],
        "src/components/MainMenu.tsx"
    );
    assert_eq!(search.names("главная", runtime), ["docs/Главная.md"]);
    assert_eq!(search.names("nothing-like-it", runtime), [""; 0]);
    let found = search.find(SearchKind::Files, "usr", 10, &options(), runtime);
    let result = found.results()[0];
    assert_eq!(result.label, "user.ts");
    assert_eq!(result.detail.as_deref(), Some("src"));
    assert_eq!(
        result.matches,
        [Span { start: 0, end: 2 }, Span { start: 3, end: 4 }]
    );
    // Of more than the limit the best ones are kept.
    let few = search.find(SearchKind::Files, "ts", 1, &options(), runtime);
    assert_eq!(few.paths(), ["src/main.ts"]);
    assert_eq!(search.stats(), (0, None));
}

/// The rules of `.gitignore`, nested ones and `.git/info/exclude`, come from `documents.read`.
#[test]
fn nav6_the_files_that_git_ignores_are_not_in_the_list() {
    let runtime = &ManualRuntime::new();
    let search = Search::new(
        &[
            (".gitignore", "node_modules/\n*.log\n/dist\n"),
            (".git/info/exclude", "secret.ts\n"),
            (".git/HEAD", "ref: refs/heads/main\n"),
            (".git/hooks/pre-commit.sample", ""),
            ("node_modules/lib/index.js", ""),
            ("dist/app.js", ""),
            ("src/dist/keep.ts", ""),
            ("debug.log", ""),
            ("secret.ts", ""),
            ("src/main.ts", ""),
            ("packages/app/.gitignore", "!*.log\ngenerated/\n"),
            ("packages/app/server.log", ""),
            ("packages/app/generated/types.ts", ""),
            ("packages/app/index.ts", ""),
        ],
        runtime,
    );
    assert_eq!(
        search.listed(runtime),
        set(&[
            ".gitignore",
            "packages/app/.gitignore",
            "packages/app/index.ts",
            "packages/app/server.log",
            "src/dist/keep.ts",
            "src/main.ts",
        ])
    );
}

/// The events of the project keep the list up to date without a walk of the whole project.
#[test]
fn nav6_the_list_follows_the_changes_of_files() {
    let runtime = &ManualRuntime::new();
    let search = Search::new(PROJECT, runtime);
    let documents = &search.host.documents;

    documents.add_file("src/new.ts", "");
    documents.add_file("src/feature/deep/zeta.ts", "");
    search.changed(
        &[
            ("src/new.ts", ChangeKind::Created),
            ("src/feature", ChangeKind::Created),
        ],
        runtime,
    );
    assert_eq!(search.names("new", runtime), ["src/new.ts"]);
    assert_eq!(search.names("zeta", runtime), ["src/feature/deep/zeta.ts"]);

    // A file and a directory go; the events of the test host say so itself.
    documents.delete_file("src/new.ts");
    runtime.run();
    assert_eq!(search.names("new", runtime), [""; 0]);
    search.changed(&[("src/feature", ChangeKind::Deleted)], runtime);
    assert_eq!(search.names("zeta", runtime), [""; 0]);

    // A new `.gitignore` reads its directory again with everything in it.
    documents.add_file("src/.gitignore", "components/\n");
    search.changed(&[("src/.gitignore", ChangeKind::Created)], runtime);
    assert_eq!(search.names("MainMenu", runtime), [""; 0]);
    documents.add_file("src/.gitignore", "user.ts\n");
    search.changed(&[("src/.gitignore", ChangeKind::Changed)], runtime);
    assert_eq!(
        search.names("MainMenu", runtime),
        ["src/components/MainMenu.tsx"]
    );
    assert_eq!(search.names("user", runtime), [""; 0]);
    documents.delete_file("src/.gitignore");
    runtime.run();
    assert_eq!(search.names("user", runtime), ["src/user.ts"]);

    // A file that is created in a directory that is left out is not in the list.
    documents.add_file(".gitignore", "build/\n");
    search.changed(&[(".gitignore", ChangeKind::Created)], runtime);
    documents.add_file("build/out.ts", "");
    search.changed(&[("build/out.ts", ChangeKind::Created)], runtime);
    assert_eq!(search.names("out", runtime), [""; 0]);
    assert_eq!(search.stats(), (0, None));
}

/// `rescan` reads the directories it names again, an empty one the whole project.
#[test]
fn nav6_a_rescan_reads_again_what_it_names() {
    let runtime = &ManualRuntime::new();
    let search = Search::new(PROJECT, runtime);
    let documents = &search.host.documents;
    // Changes that nobody was told about.
    documents.add_file("src/quiet.ts", "");
    documents.add_file("docs/quiet.md", "");
    documents.add_file("lib/quiet.ts", "");
    documents.delete_file("README.md");
    search
        .host
        .calls
        .project_event(ProjectEvent::Rescan(vec!["src".into()]));
    runtime.run();
    assert_eq!(search.names("quiet", runtime), ["src/quiet.ts"]);
    // A file in the list of a rescan is looked at with what is next to it.
    search.host.calls.project_event(ProjectEvent::Rescan(vec![
        "docs/quiet.md".into(),
        "lib".into(),
    ]));
    runtime.run();
    // As good, the shorter path first.
    assert_eq!(
        search.names("quiet", runtime),
        ["lib/quiet.ts", "src/quiet.ts", "docs/quiet.md"]
    );
    search
        .host
        .calls
        .project_event(ProjectEvent::Rescan(Vec::new()));
    runtime.run();
    let listed = search.listed(runtime);
    assert!(listed.contains("lib/quiet.ts") && !listed.contains("README.md"));
    assert_eq!(listed.len(), PROJECT.len() + 2);
    assert_eq!(search.stats(), (0, None));
}

/// Find in Files: case, whole words, regular expressions, masks, a directory; what is not saved is found
/// too.
#[test]
fn nav7_text_is_found_in_the_files_as_the_options_say() {
    let runtime = &ManualRuntime::new();
    let search = Search::new(PROJECT, runtime);
    let lines = |found: &Found| -> Vec<(String, u32)> {
        let results = found.results().into_iter();
        let lines = results.map(|result| match &result.target {
            SearchTarget::Location(location) => (location.path.clone(), location.range.start.line),
            other => panic!("{other:?}"),
        });
        lines.collect()
    };
    let user = search.text("user", &options(), runtime);
    assert_eq!(user.ended, Some(Ok(())));
    // One result per line, the files in the order of their paths.
    assert_eq!(
        lines(&user),
        [
            ("README.md".into(), 0),
            ("docs/Главная.md".into(), 1),
            ("src/main.ts".into(), 0),
            ("src/main.ts".into(), 1),
            ("src/user.ts".into(), 0)
        ]
    );
    let main = &user.results()[2];
    assert_eq!(main.label, "import { User } from './user';");
    assert_eq!(
        main.matches,
        [Span { start: 9, end: 13 }, Span { start: 24, end: 28 }]
    );
    assert_eq!(main.detail.as_deref(), Some("main.ts:1"));
    let cyrillic = &user.results()[1];
    assert_eq!(
        cyrillic.target,
        SearchTarget::Location(webcyclone_core::api::languages::Location {
            path: "docs/Главная.md".into(),
            range: Range::new(Position::new(1, 16), Position::new(1, 20)),
        })
    );

    let case = SearchOptions {
        match_case: true,
        ..options()
    };
    assert_eq!(
        search.text("User", &case, runtime).paths(),
        ["src/main.ts", "src/main.ts", "src/user.ts"]
    );
    let words = SearchOptions {
        whole_word: true,
        ..options()
    };
    assert_eq!(search.text("Main", &words, runtime).paths(), [""; 0]);
    assert_eq!(
        search.text("MainMenu", &words, runtime).paths(),
        ["src/components/MainMenu.tsx"]
    );
    let expression = SearchOptions {
        regular_expression: true,
        ..options()
    };
    assert_eq!(
        search.text(r"new \w+\(", &expression, runtime).paths(),
        ["src/main.ts"]
    );
    let wrong = search.text("(", &expression, runtime);
    assert_eq!(
        wrong.ended.unwrap().unwrap_err().code,
        "search.invalid-expression"
    );
    let scripts = SearchOptions {
        files: vec!["*.ts".into(), "!user.ts".into()],
        ..options()
    };
    assert_eq!(
        search.text("user", &scripts, runtime).paths(),
        ["src/main.ts", "src/main.ts"]
    );
    let in_docs = SearchOptions {
        directory: Some("docs".into()),
        ..options()
    };
    assert_eq!(
        search.text("user", &in_docs, runtime).paths(),
        ["docs/Главная.md"]
    );

    // Typed and not saved.
    let documents = &search.host.documents;
    documents.open("README.md");
    let start = Position::new(0, 0);
    let edit = TextEdit {
        range: Range::new(start, start),
        new_text: "UNSAVED ".into(),
    };
    documents.edit("README.md", &[edit]);
    assert_eq!(
        search.text("unsaved", &options(), runtime).paths(),
        ["README.md"]
    );
    // The expression that is not one is the only error.
    let (errors, error) = search.stats();
    assert_eq!(
        (errors, error.unwrap().message),
        (1, "it is not a regular expression: unclosed group".into())
    );
}

/// What is not text is not searched, and an error that is not about one file ends the search.
#[test]
fn nav7_binary_files_are_left_out() {
    let runtime = &ManualRuntime::new();
    let search = Search::new(
        &[
            ("logo.png", "needle"),
            ("data.bin", "needle"),
            ("zeros.txt", "needle\0\0"),
            ("text.txt", "needle"),
        ],
        runtime,
    );
    assert_eq!(
        search.text("needle", &options(), runtime).paths(),
        ["text.txt"]
    );
}

/// Documents that answer what the test says.
struct HeldDocuments {
    inner: Arc<dyn Documents>,
    reads: AtomicUsize,
    held: Gate,
    refused: Option<&'static str>,
}

impl Documents for HeldDocuments {
    fn open_documents(&self) -> Vec<Document> {
        self.inner.open_documents()
    }

    fn active(&self) -> Option<ActiveEditor> {
        self.inner.active()
    }

    fn text(&self, path: String) -> Option<DocumentText> {
        self.inner.text(path)
    }

    fn language_of(&self, path: String) -> String {
        self.inner.language_of(path)
    }

    fn read(&self, path: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async move {
            self.reads.fetch_add(1, Ordering::Relaxed);
            self.held.pass(&path).await;
            if let Some(code) = self.refused {
                return Err(ApiError {
                    code: code.into(),
                    place: path,
                    message: "refused".into(),
                    expected: String::new(),
                    fix: String::new(),
                    source: None,
                });
            }
            self.inner.read(path).await
        })
    }

    fn apply(&self, edits: Vec<DocumentEdits>) -> BoxFuture<'_, Result<(), ApiError>> {
        self.inner.apply(edits)
    }

    fn save(&self, paths: Vec<String>) -> BoxFuture<'_, Result<(), ApiError>> {
        self.inner.save(paths)
    }
}

/// Paths whose reading waits until the test lets it go.
#[derive(Clone, Default)]
struct Gate(Arc<Mutex<GateState>>);

#[derive(Default)]
struct GateState {
    held: BTreeSet<String>,
    waiting: Vec<Waker>,
}

impl Gate {
    fn hold(&self, path: &str) {
        self.0.lock().unwrap().held.insert(path.to_owned());
    }

    fn release(&self, path: &str) {
        let waiting = {
            let mut state = self.0.lock().unwrap();
            state.held.remove(path);
            std::mem::take(&mut state.waiting)
        };
        waiting.into_iter().for_each(Waker::wake);
    }

    async fn pass(&self, path: &str) {
        poll_fn(|cx| {
            let mut state = self.0.lock().unwrap();
            if !state.held.contains(path) {
                return Poll::Ready(());
            }
            state.waiting.push(cx.waker().clone());
            Poll::Pending
        })
        .await;
    }
}

/// A project whose directories may hang.
struct HeldProject {
    inner: Arc<dyn Project>,
    held: Gate,
}

impl Project for HeldProject {
    fn root(&self) -> BoxFuture<'_, String> {
        self.inner.root()
    }

    fn read_directory(&self, path: String) -> BoxFuture<'_, Result<Vec<DirectoryEntry>, ApiError>> {
        Box::pin(async move {
            self.held.pass(&path).await;
            self.inner.read_directory(path).await
        })
    }

    fn read_times(&self, path: String) -> BoxFuture<'_, Result<Vec<EntryTime>, ApiError>> {
        self.inner.read_times(path)
    }

    fn absolute_path(&self, path: String) -> Result<String, ApiError> {
        self.inner.absolute_path(path)
    }

    fn is_trusted(&self) -> bool {
        self.inner.is_trusted()
    }
}

/// While the list is built, a search answers with what is there and adds what comes. The disk that hangs
/// holds nothing else back (AR-4).
#[test]
fn ar4_a_search_does_not_wait_for_the_list() {
    let runtime = &ManualRuntime::new();
    let held = Gate::default();
    held.hold("src/slow");
    let gate = held.clone();
    let files = [
        ("src/main.ts", ""),
        ("src/slow/main-slow.ts", ""),
        ("lib/main-lib.ts", ""),
    ];
    let search = Search::with(
        &files,
        move |host| Host {
            project: Arc::new(HeldProject {
                inner: host.project.clone(),
                held: gate,
            }),
            ..host
        },
        runtime,
    );
    let mut run = search.start(SearchKind::Files, "main", 10, &options());
    runtime.run();
    let mut found = Found::default();
    take(&mut run, &mut found);
    assert_eq!(found.paths(), ["src/main.ts", "lib/main-lib.ts"]);
    assert!(found.ended.is_none(), "it waits for the rest of the list");
    held.release("src/slow");
    runtime.run();
    take(&mut run, &mut found);
    assert_eq!(found.parts.len(), 2, "the part that came later");
    assert_eq!(found.paths()[2], "src/slow/main-slow.ts");
    assert_eq!(found.ended, Some(Ok(())));
    assert_eq!(search.stats(), (0, None));
}

/// Results come in parts; the next key drops the search, and the plugin stops reading files.
#[test]
fn nav7_a_search_that_is_dropped_stops_reading() {
    let runtime = &ManualRuntime::new();
    let paths: Vec<String> = (0..200)
        .map(|number| format!("src/file-{number:03}.ts"))
        .collect();
    let files: Vec<(&str, &str)> = paths
        .iter()
        .map(|path| (path.as_str(), "needle\n"))
        .collect();
    let held = Gate::default();
    let gate = held.clone();
    let documents: Arc<Mutex<Option<Arc<HeldDocuments>>>> = Arc::default();
    let kept = documents.clone();
    let search = Search::with(
        &files,
        move |host| {
            let held = Arc::new(HeldDocuments {
                inner: host.documents.clone(),
                reads: AtomicUsize::new(0),
                held: gate,
                refused: None,
            });
            *kept.lock().unwrap() = Some(held.clone());
            Host {
                documents: held,
                ..host
            }
        },
        runtime,
    );
    let documents = documents.lock().unwrap().clone().unwrap();
    held.hold("src/file-100.ts");
    let mut run = search.start(SearchKind::Text, "needle", 1_000, &options());
    runtime.run();
    let mut found = Found::default();
    take(&mut run, &mut found);
    assert_eq!(
        found.results().len(),
        100,
        "the files before the one that hangs"
    );
    assert!(found.parts.len() > 1, "in parts, as the files are read");
    let reads = documents.reads.load(Ordering::Relaxed);
    assert!(reads <= 100 + 8, "a few are read ahead: {reads}");
    // The next key.
    drop(run);
    held.release("src/file-100.ts");
    runtime.run();
    assert_eq!(
        documents.reads.load(Ordering::Relaxed),
        reads,
        "nothing more is read"
    );
    // The limit ends a search as well.
    let few = search.find(SearchKind::Text, "needle", 3, &options(), runtime);
    assert_eq!(few.results().len(), 3);
    assert_eq!(few.ended, Some(Ok(())));
    assert!(documents.reads.load(Ordering::Relaxed) < reads + 20);
    assert_eq!(search.stats(), (0, None));
}

/// A file that the service refuses is left out; a service that is not there ends the search with its error.
#[test]
fn nav7_an_error_of_the_service_ends_the_search() {
    let runtime = &ManualRuntime::new();
    for (code, ends_with_it) in [("documents.too-big", false), ("host.not-connected", true)] {
        let search = Search::with(
            &[("a.ts", "needle")],
            move |host| Host {
                documents: Arc::new(HeldDocuments {
                    inner: host.documents.clone(),
                    reads: AtomicUsize::new(0),
                    held: Gate::default(),
                    refused: Some(code),
                }),
                ..host
            },
            runtime,
        );
        let found = search.text("needle", &options(), runtime);
        assert!(found.results().is_empty());
        let error = found.ended.unwrap().err().map(|error| error.code);
        assert_eq!(error.as_deref(), ends_with_it.then_some(code), "{code}");
    }
}

/// The source of names is not asked for text, the one of text is not asked for names.
#[test]
fn pl10_the_plugin_has_a_source_of_each_kind() {
    let runtime = &ManualRuntime::new();
    let search = Search::new(PROJECT, runtime);
    let sources = search
        .host
        .registry
        .all::<webcyclone_core::api::search::SearchSource>();
    let sources: Vec<_> = sources
        .iter()
        .map(|entry| (entry.value.id.as_str(), entry.value.kind))
        .collect();
    assert_eq!(
        sources,
        [(FILES, SearchKind::Files), (TEXT, SearchKind::Text)]
    );
    let mut symbols = search.start(SearchKind::Symbols, "user", 10, &options());
    runtime.run();
    assert_eq!(symbols.try_next(), None);
}

//! The plugin `search` on a real disk with the watcher of the application (NAV-6): a test of `main` with its text, on
//! threads and a real clock.

use std::{
    fs,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use webcyclone_core::{
    LocalProject, ProjectWatcher, Runtime, SearchUpdate, TrustLevel,
    api::{
        BoxFuture, Host,
        errors::ApiError,
        search::{SearchKind, SearchOptions, SearchTarget},
    },
    documents::{DiskChange, DocumentService, DocumentStore, EditorEdits, Editors},
    testing::{Pool, TestHost, wait},
};

/// How long the system and the watcher may take to tell about a change, on a machine with other work too.
const WATCHER: Duration = Duration::from_secs(20);

/// Nothing is open: the service of documents reads the disk, as for a file that is not open.
struct NoEditors;

impl Editors for NoEditors {
    fn edit(
        &self,
        _: Vec<EditorEdits>,
        _: Vec<DiskChange>,
    ) -> BoxFuture<'static, Result<(), ApiError>> {
        unreachable!("the search edits nothing")
    }

    fn save(&self, _: Vec<String>) -> BoxFuture<'static, Result<(), ApiError>> {
        unreachable!("the search saves nothing")
    }
}

/// Whether a search by name finds the file.
fn finds(host: &TestHost, query: &str, path: &str) -> bool {
    let options = SearchOptions {
        directory: None,
        match_case: false,
        whole_word: false,
        regular_expression: false,
        files: Vec::new(),
    };
    let search = &host.services.search;
    let mut run = search
        .start(SearchKind::Files, query, 10, &options)
        .unwrap();
    let mut is_found = false;
    while let Some(update) = wait(run.next()) {
        match update {
            SearchUpdate::Results { results, .. } => {
                let mut targets = results.into_iter().map(|result| result.target);
                is_found |= targets.any(|target| target == SearchTarget::File(path.into()));
            }
            SearchUpdate::Ended { result, .. } => result.unwrap(),
        }
    }
    is_found
}

/// NAV-6: the list follows the real watcher of the disk: a new file, a new `.gitignore`, a file that is removed.
#[test]
fn nav6_the_list_follows_the_real_watcher_of_the_disk() {
    let temporary =
        crate::on_disk::directory(&["src/main.ts", "src/components/MainMenu.tsx", "README.md"]);
    // The real path: the system names the files by it.
    let root = temporary.path().canonicalize().unwrap();
    let runtime: Arc<dyn Runtime> = Pool::new(4);
    let host = TestHost::at(&root, runtime.clone());
    let project = LocalProject::new(&root, runtime.clone()).unwrap();
    let paths = project.paths().clone();
    let documents = DocumentService::new(
        DocumentStore::new(),
        paths.clone(),
        host.calls.clone(),
        runtime.clone(),
        Arc::new(NoEditors),
    );
    let (_watcher, watching) = ProjectWatcher::start(paths, host.calls.clone(), runtime);
    let started = watching.recv_blocking().expect("the watcher answers");
    started.expect("the system watches the project");
    let services = Host {
        project: Arc::new(project),
        documents: Arc::new(documents),
        ..host.host()
    };
    let plugin = webcyclone_builtin_search::plugin(services);
    host.registry.register(plugin, TrustLevel::BuiltIn).unwrap();

    let until = |what: &str, query: &str, path: &str, is_there: bool| {
        let began = Instant::now();
        while finds(&host, query, path) != is_there {
            assert!(began.elapsed() < WATCHER, "{what}");
            thread::sleep(Duration::from_millis(10));
        }
    };
    let (menu, fresh) = ("src/components/MainMenu.tsx", "src/fresh-file.ts");
    until("the list", "MainMenu", menu, true);
    fs::write(root.join(fresh), "").unwrap();
    until("a new file is found", "freshfile", fresh, true);
    fs::write(root.join(".gitignore"), "src/components/\n").unwrap();
    until("left out", "MainMenu", menu, false);
    fs::remove_file(root.join(fresh)).unwrap();
    until("a removed file is not found", "freshfile", fresh, false);
    let stats = host.registry.stats("search").unwrap();
    assert_eq!(stats.errors, 0, "{:?}", stats.last_error);
}

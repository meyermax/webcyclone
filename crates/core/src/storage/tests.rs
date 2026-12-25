use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};

use futures_lite::future::block_on;

use super::*;
use crate::testing::ThreadRuntime;

/// The data directory of a user and a project in it.
struct Fixture {
    dir: tempfile::TempDir,
    project: Arc<ProjectPaths>,
    told: Arc<Mutex<Vec<ApiError>>>,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("project");
        fs::create_dir_all(&root).unwrap();
        let project = Arc::new(ProjectPaths::new(&root).unwrap());
        Self {
            dir,
            project,
            told: Arc::default(),
        }
    }

    fn data(&self) -> PathBuf {
        self.dir.path().join("data/plugin-data")
    }

    /// The stores of a process of the application.
    fn process(&self, delay: Duration) -> DataStores {
        let told = self.told.clone();
        let tell: Tell = Arc::new(move |error| lock(&told).push(error));
        DataStores::with_delay(Some(self.data()), tell, Arc::new(ThreadRuntime), delay)
    }

    fn service(&self, stores: &DataStores) -> StorageService {
        StorageService::new(stores.clone(), self.project.clone())
    }

    /// The stores of a plugin, read.
    fn of(&self, stores: &DataStores, plugin: &str) -> PluginStorage {
        let storage = self.service(stores).of(plugin);
        block_on(storage.read());
        storage
    }

    fn global_file(&self, plugin: &str) -> PathBuf {
        self.data().join(plugin).join("global.toml")
    }
}

const LONG: Duration = Duration::from_secs(3600);

fn set(storage: &PluginStorage, which: Which, key: &str, value: &str) {
    storage.set(which, key.into(), Some(value.into())).unwrap();
}

/// PL-13: what a plugin sets is there in the next run of the application, in the store where it was set.
#[test]
fn pl13_the_data_of_a_plugin_is_there_in_the_next_run() {
    let f = Fixture::new();
    {
        let stores = f.process(LONG);
        let git = f.of(&stores, "git");
        set(&git, Which::Global, "diff.split", "false");
        set(&git, Which::Project, "last-branch", "topic");
        set(&git, Which::Global, "removed", "soon");
        git.set(Which::Global, "removed".into(), None).unwrap();
        block_on(git.flush(Which::Global)).unwrap();
        block_on(git.flush(Which::Project)).unwrap();
    }
    let stores = f.process(LONG);
    let git = f.of(&stores, "git");
    assert_eq!(
        git.get(Which::Global, "diff.split".into())
            .unwrap()
            .as_deref(),
        Some("false")
    );
    assert_eq!(
        git.get(Which::Global, "last-branch".into()).unwrap(),
        None,
        "a store of its own"
    );
    assert_eq!(
        git.get(Which::Project, "last-branch".into())
            .unwrap()
            .as_deref(),
        Some("topic")
    );
    assert_eq!(git.get(Which::Global, "removed".into()).unwrap(), None);
    let text = fs::read_to_string(f.global_file("git")).unwrap();
    assert!(
        text.starts_with("# The data of a plugin of WebCyclone"),
        "{text}"
    );
}

/// U27, PL-13: another user of the system does not get into the directories of the stores.
#[cfg(unix)]
#[test]
fn u27_pl13_the_stores_are_for_the_person_alone() {
    use std::os::unix::fs::PermissionsExt as _;

    let f = Fixture::new();
    let stores = f.process(LONG);
    let terminal = f.of(&stores, "terminal");
    for which in [Which::Global, Which::Project] {
        set(&terminal, which, "output-1", "a secret");
        block_on(terminal.flush(which)).unwrap();
    }
    let global = f.global_file("terminal");
    let directory = global.parent().unwrap();
    for directory in [directory.to_owned(), directory.join("projects")] {
        let mode = fs::metadata(&directory).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "{directory:?}");
    }
}

/// PL-13: a plugin reaches its own stores only; the global one is the same in every project, the one of a
/// project is its own.
#[test]
fn pl13_the_stores_of_a_plugin_are_its_own() {
    let f = Fixture::new();
    let stores = f.process(LONG);
    let a = f.of(&stores, "acme.a");
    let b = f.of(&stores, "acme.b");
    set(&a, Which::Global, "token-name", "a");
    set(&a, Which::Project, "query", "a");
    assert_eq!(b.get(Which::Global, "token-name".into()).unwrap(), None);
    assert_eq!(b.get(Which::Project, "query".into()).unwrap(), None);

    let other_root = f.dir.path().join("other");
    fs::create_dir_all(&other_root).unwrap();
    let other = StorageService::new(
        stores.clone(),
        Arc::new(ProjectPaths::new(&other_root).unwrap()),
    );
    let a_there = other.of("acme.a");
    block_on(a_there.read());
    assert_eq!(
        a_there
            .get(Which::Global, "token-name".into())
            .unwrap()
            .as_deref(),
        Some("a"),
        "one global store in the process"
    );
    assert_eq!(
        a_there.get(Which::Project, "query".into()).unwrap(),
        None,
        "another project"
    );

    set(&a, Which::Global, "b.2", "x");
    set(&a, Which::Global, "b.1", "x");
    set(&a, Which::Global, "c", "x");
    let keys = a.keys(Which::Global, "b.".into()).unwrap();
    assert_eq!(keys, ["b.1", "b.2"], "in the order of their bytes");
    assert_eq!(a.keys(Which::Global, String::new()).unwrap().len(), 4);
}

/// PL-13: the limits of a key, a value and a store.
#[test]
fn pl13_keys_values_and_stores_have_limits() {
    let f = Fixture::new();
    let stores = f.process(LONG);
    let a = f.of(&stores, "acme.a");
    let code = |key: &str, value: Option<String>| {
        let refused = a.set(Which::Global, key.into(), value);
        refused
            .expect_err(&format!("{} bytes of key {key:?} are refused", key.len()))
            .code
    };
    assert_eq!(code("", Some("v".into())), "storage.invalid-key");
    assert_eq!(
        code(&"k".repeat(KEY_LIMIT + 1), Some("v".into())),
        "storage.invalid-key"
    );
    assert_eq!(code("a\nb", Some("v".into())), "storage.invalid-key");
    assert_eq!(code("a\u{0}", None), "storage.invalid-key");
    a.set(Which::Global, "k".repeat(KEY_LIMIT), Some("v".into()))
        .unwrap();
    assert_eq!(
        code("big", Some("x".repeat(VALUE_LIMIT + 1))),
        "storage.too-big"
    );

    // Eight values of 1 MiB are too many with their keys; one of them replaced by a short one is not.
    for number in 0..7 {
        let key = format!("part-{number}");
        a.set(Which::Global, key, Some("x".repeat(VALUE_LIMIT)))
            .unwrap();
    }
    let error = a
        .set(
            Which::Global,
            "part-7".into(),
            Some("x".repeat(VALUE_LIMIT)),
        )
        .unwrap_err();
    assert_eq!(error.code, "storage.too-big");
    assert!(
        error.message.contains("the store would have"),
        "{}",
        error.message
    );
    a.set(Which::Global, "part-0".into(), Some("short".into()))
        .unwrap();
    a.set(
        Which::Global,
        "part-7".into(),
        Some("x".repeat(VALUE_LIMIT)),
    )
    .unwrap();
    a.set(Which::Global, "part-1".into(), None).unwrap();
    assert_eq!(a.get(Which::Global, "part-1".into()).unwrap(), None);
}

/// PL-13: a hundred changes are one write; `flush` ends when they are on the disk.
#[test]
fn pl13_changes_are_written_together() {
    let f = Fixture::new();
    let stores = f.process(LONG);
    let a = f.of(&stores, "acme.a");
    let file = f.global_file("acme.a");
    let writes_of = |file: &Path| {
        let calls = writes::Refusal::calls();
        calls.iter().filter(|written| *written == file).count()
    };
    for number in 0..100 {
        set(&a, Which::Global, "counter", &number.to_string());
    }
    assert!(!file.exists(), "nothing is written before the time");
    block_on(a.flush(Which::Global)).unwrap();
    assert_eq!(writes_of(&file), 1, "one write for a hundred changes");
    assert!(fs::read_to_string(&file).unwrap().contains("\"99\""));
    block_on(a.flush(Which::Global)).unwrap();
    assert_eq!(writes_of(&file), 1, "nothing changed: nothing written");

    // Without flush the write comes by itself after the delay.
    let f = Fixture::new();
    let stores = f.process(Duration::from_millis(30));
    let a = f.of(&stores, "acme.a");
    for number in 0..50 {
        set(&a, Which::Global, "counter", &number.to_string());
    }
    let file = f.global_file("acme.a");
    let began = Instant::now();
    while !fs::read_to_string(&file).is_ok_and(|text| text.contains("\"49\"")) {
        assert!(began.elapsed() < Duration::from_secs(20), "never written");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(writes_of(&file), 1);
}

/// PL-13, docs/decisions/0047: a write that the disk refuses leaves the file as it was, says why to `flush`
/// and, when nobody waits, to the user once; the changes stay and go with the next write. (A refusal of the process
/// is done again first: the test below.)
#[test]
fn pl13_a_failed_write_keeps_the_old_file_and_the_changes() {
    let f = Fixture::new();
    let stores = f.process(Duration::from_millis(10));
    let a = f.of(&stores, "acme.a");
    set(&a, Which::Global, "first", "1");
    block_on(a.flush(Which::Global)).unwrap();
    let before = fs::read(f.global_file("acme.a")).unwrap();

    // ENOSPC: no room on the disk.
    let refused = writes::refuse(&f.data(), 28);
    set(&a, Which::Global, "second", "2");
    let error = block_on(a.flush(Which::Global)).unwrap_err();
    assert_eq!(error.code, "storage.unwritable");
    assert!(error.fix.contains("make room on the disk"), "{}", error.fix);
    assert_eq!(
        fs::read(f.global_file("acme.a")).unwrap(),
        before,
        "the old file, whole"
    );
    assert_eq!(
        a.get(Which::Global, "second".into()).unwrap().as_deref(),
        Some("2")
    );
    set(&a, Which::Global, "third", "3");
    let began = Instant::now();
    while lock(&f.told).is_empty() {
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "the user is never told"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(lock(&f.told)[0].code, "storage.unwritable");

    drop(refused);
    // A write that began while the disk refused may still be under way, and this call would hear of it.
    let _ = block_on(a.flush(Which::Global));
    block_on(a.flush(Which::Global)).unwrap();
    let text = fs::read_to_string(f.global_file("acme.a")).unwrap();
    assert!(text.contains("second") && text.contains("third"), "{text}");
    assert!(
        !fs::read_dir(f.data().join("acme.a")).unwrap().any(|entry| {
            let name = entry.unwrap().file_name();
            name.to_string_lossy().contains(".toml.")
        }),
        "no part of a file is left"
    );
}

/// PL-13, REL-1 (docs/decisions/0114): a write the system refused this process is done again; `flush` ends when it is
/// written, nobody is told, and the process is not refused.
#[test]
fn pl13_rel1_a_write_the_system_refused_is_done_again() {
    let f = Fixture::new();
    let stores = f.process(Duration::from_millis(10));
    let a = f.of(&stores, "acme.a");
    set(&a, Which::Global, "first", "1");
    block_on(a.flush(Which::Global)).unwrap();
    let clock = crate::testing::ManualRuntime::new();
    writes::begin(clock.clone());
    let _refused = writes::refuse_times(&f.data(), 1, 1);
    set(&a, Which::Global, "second", "2");
    let flushing = std::thread::spawn(move || block_on(a.flush(Which::Global)));
    let began = Instant::now();
    while writes::waiting().is_empty() {
        assert!(began.elapsed() < Duration::from_secs(20), "never refused");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!flushing.is_finished(), "flush waits for the next try");
    clock.advance(writes::FIRST_PAUSE);
    flushing.join().unwrap().unwrap();
    let text = fs::read_to_string(f.global_file("acme.a")).unwrap();
    assert!(text.contains("second"), "{text}");
    assert_eq!(*lock(&f.told), [], "nobody is told");
    assert!(!writes::is_refused());
}

/// PL-13, REL-1 (review B, finding 2): a file that stops being readable after it was read — a person corrected it
/// by hand and made a mistake, a newer build wrote it — is not written over: the waiter of `flush` and, once, the
/// person hear `storage.unreadable`, every key stays in memory, and the changes are written once the file reads.
#[test]
fn pl13_rel1_a_file_that_stops_being_readable_is_not_written_over() {
    let f = Fixture::new();
    let stores = f.process(Duration::from_millis(10));
    let a = f.of(&stores, "acme.a");
    for key in ["a", "b", "c"] {
        set(&a, Which::Global, key, "kept");
    }
    block_on(a.flush(Which::Global)).unwrap();
    let file = f.global_file("acme.a");
    let good = fs::read_to_string(&file).unwrap();
    let broken = format!("{good}\n[values.oops\n");
    fs::write(&file, &broken).unwrap();

    set(&a, Which::Global, "d", "new");
    let error = block_on(a.flush(Which::Global))
        .expect_err("a flush over a file that does not read must fail, not write it over");
    assert_eq!(error.code, "storage.unreadable", "{error}");
    assert!(error.fix.contains("stay in memory"), "{}", error.fix);
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        broken,
        "the file of the person is not written over"
    );
    assert_eq!(
        a.keys(Which::Global, String::new()).unwrap(),
        ["a", "b", "c", "d"],
        "no key is lost from memory"
    );
    // One more change: the person is told once, not at each write.
    set(&a, Which::Global, "e", "later");
    let _ = block_on(a.flush(Which::Global));
    let began = Instant::now();
    while lock(&f.told).is_empty() {
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "the person is never told"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(100));
    let told: Vec<String> = lock(&f.told)
        .iter()
        .map(|error| error.code.clone())
        .collect();
    assert_eq!(told, ["storage.unreadable"], "told once");

    // Corrected: what waited is written over what the file has.
    fs::write(&file, &good).unwrap();
    block_on(a.flush(Which::Global)).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    for key in ["a = ", "b = ", "c = ", "d = ", "e = "] {
        assert!(text.contains(key), "{key} in {text}");
    }
}

/// PL-13: two processes of the application with the same plugin lose neither's keys.
#[test]
fn pl13_two_processes_lose_neither_keys() {
    let f = Fixture::new();
    let first = f.process(LONG);
    let second = f.process(LONG);
    let a = f.of(&first, "acme.a");
    let b = f.of(&second, "acme.a");
    set(&a, Which::Global, "from-first", "1");
    set(&b, Which::Global, "from-second", "2");
    set(&b, Which::Global, "both", "second");
    block_on(a.flush(Which::Global)).unwrap();
    block_on(b.flush(Which::Global)).unwrap();
    set(&a, Which::Global, "both", "first");
    block_on(a.flush(Which::Global)).unwrap();
    assert_eq!(
        a.get(Which::Global, "from-second".into())
            .unwrap()
            .as_deref(),
        Some("2"),
        "what another process wrote comes into memory with a write"
    );
    let third = f.process(LONG);
    let c = f.of(&third, "acme.a");
    assert_eq!(
        c.keys(Which::Global, String::new()).unwrap(),
        ["both", "from-first", "from-second"]
    );
    assert_eq!(
        c.get(Which::Global, "both".into()).unwrap().as_deref(),
        Some("first"),
        "the last write"
    );
}

/// PL-13, AR-4: before a store is read `get` says so instead of an answer that may be wrong; what is set
/// meanwhile wins over the disk, and `flush` waits for the reading.
#[test]
fn pl13_a_store_that_is_not_read_says_so() {
    let f = Fixture::new();
    // Nothing runs on this runtime: the store is read when the test says so.
    let runtime = crate::testing::ManualRuntime::new();
    let store = Arc::new(Store {
        plugin: "acme.a".into(),
        owner: None,
        project: None,
        directory: Some(f.data()),
        work: Arc::new(Work {
            runtime,
            tell: Arc::new(|_| {}),
            delay: LONG,
        }),
        state: Mutex::default(),
    });
    let storage = PluginStorage {
        global: store.clone(),
        project: store.clone(),
    };
    let error = storage.get(Which::Global, "k".into()).unwrap_err();
    assert_eq!(error.code, "storage.not-read");
    assert!(error.fix.contains("flush"), "{}", error.fix);
    assert_eq!(
        storage.keys(Which::Global, String::new()).unwrap_err().code,
        "storage.not-read"
    );
    set(&storage, Which::Global, "mine", "new");
    let disk = BTreeMap::from([
        ("mine".to_owned(), "old".to_owned()),
        ("other".to_owned(), "kept".to_owned()),
    ]);
    store.read_ended(Ok(disk));
    assert_eq!(
        storage
            .get(Which::Global, "mine".into())
            .unwrap()
            .as_deref(),
        Some("new")
    );
    assert_eq!(
        storage
            .get(Which::Global, "other".into())
            .unwrap()
            .as_deref(),
        Some("kept")
    );
}

/// PL-13: a file that is not what WebCyclone writes is not replaced by a plugin that has not seen it.
#[test]
fn pl13_a_store_that_cannot_be_read_says_why() {
    let f = Fixture::new();
    fs::create_dir_all(f.data().join("acme.a")).unwrap();
    fs::write(f.global_file("acme.a"), "values = [1").unwrap();
    let stores = f.process(LONG);
    let a = f.of(&stores, "acme.a");
    let error = a.get(Which::Global, "k".into()).unwrap_err();
    assert_eq!(error.code, "storage.unreadable");
    assert!(error.place.contains("global.toml"), "{}", error.place);
    assert_eq!(
        a.set(Which::Global, "k".into(), None).unwrap_err().code,
        "storage.unreadable"
    );
    assert_eq!(
        block_on(a.flush(Which::Global)).unwrap_err().code,
        "storage.unreadable"
    );
    assert_eq!(
        fs::read_to_string(f.global_file("acme.a")).unwrap(),
        "values = [1"
    );
    assert_eq!(
        a.get(Which::Project, "k".into()).unwrap(),
        None,
        "the other store works"
    );
}

/// PL-13: the quit of the application and the removal of a plugin write what waits.
#[test]
fn pl13_the_quit_and_the_removal_write_at_once() {
    let f = Fixture::new();
    let stores = f.process(LONG);
    let a = f.of(&stores, "acme.a");
    let b = f.of(&stores, "acme.b");
    set(&a, Which::Global, "k", "a");
    set(&b, Which::Project, "k", "b");
    block_on(stores.write_all());
    assert!(
        fs::read_to_string(f.global_file("acme.a"))
            .unwrap()
            .contains("\"a\"")
    );
    let projects = fs::read_dir(f.data().join("acme.b/projects")).unwrap();
    let files = projects.map(|entry| entry.unwrap().path());
    let toml = files.filter(|file| {
        file.extension()
            .is_some_and(|extension| extension == "toml")
    });
    let written: Vec<_> = toml.map(|file| fs::read_to_string(file).unwrap()).collect();
    assert_eq!(written.len(), 1);
    assert!(
        written[0].contains("project = "),
        "the root for people: {}",
        written[0]
    );

    set(&a, Which::Global, "k", "removed");
    stores.write_soon("acme.a");
    let began = Instant::now();
    while !fs::read_to_string(f.global_file("acme.a"))
        .unwrap()
        .contains("removed")
    {
        assert!(began.elapsed() < Duration::from_secs(20), "never written");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// PL-13, REL-1 (review B, finding 1): at the quit every store starts its write at once, before anybody polls the
/// future: GPUI gives the quit 200 ms, and what the application waits for first — the end of a program — must not
/// leave the data of the plugins unwritten.
#[test]
fn pl13_rel1_the_quit_starts_every_write_at_once() {
    let f = Fixture::new();
    let stores = f.process(LONG);
    let a = f.of(&stores, "acme.a");
    let b = f.of(&stores, "acme.b");
    set(&a, Which::Global, "k", "a");
    set(&b, Which::Global, "k", "b");
    let writing = stores.write_all();
    let began = Instant::now();
    let written = |plugin: &str| {
        fs::read_to_string(f.global_file(plugin)).is_ok_and(|text| text.contains("k = "))
    };
    while !(written("acme.a") && written("acme.b")) {
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "the writes of the quit wait until somebody polls them: acme.a {}, acme.b {}",
            written("acme.a"),
            written("acme.b")
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    block_on(writing);
}

/// PL-13: without a directory of the data the stores work in memory, for the run.
#[test]
fn pl13_without_a_directory_the_data_lasts_the_run() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    let tell: Tell = Arc::new(move |_| {
        counted.fetch_add(1, Ordering::Relaxed);
    });
    let stores = DataStores::new(None, tell, Arc::new(ThreadRuntime));
    let f = Fixture::new();
    let a = f.of(&stores, "acme.a");
    set(&a, Which::Global, "k", "v");
    block_on(a.flush(Which::Global)).unwrap();
    assert_eq!(
        a.get(Which::Global, "k".into()).unwrap().as_deref(),
        Some("v")
    );
    assert_eq!(calls.load(Ordering::Relaxed), 0);
}

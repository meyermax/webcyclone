use std::{
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use super::*;
use crate::{
    api::keymap::KeyBinding,
    id::ContributionId,
    keymap::tests::{bind, binding, codes, command, list, register, registry, unbind},
    settings::WATCH_INTERVAL,
    testing::{self, ManualRuntime},
};

/// A store whose file is in a directory of its own, removed at the end.
struct Fixture {
    store: KeymapStore,
    changes: KeymapChanges,
    registry: Registry,
    runtime: Arc<ManualRuntime>,
    directory: std::path::PathBuf,
}

impl Fixture {
    fn new(registry: Registry) -> Self {
        static NUMBER: AtomicU32 = AtomicU32::new(0);
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let name = format!("webcyclone-keymap-{}-{number}", std::process::id());
        let directory = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&directory).unwrap();
        let runtime = ManualRuntime::new();
        let file = Some(directory.join("keymap.toml"));
        let store = KeymapStore::new(registry.clone(), runtime.clone(), Platform::Macos, file);
        Self {
            changes: store.subscribe(),
            store,
            registry,
            runtime,
            directory,
        }
    }

    fn write(&self, text: &str) {
        std::fs::write(self.directory.join("keymap.toml"), text).unwrap();
    }

    fn reload(&self) -> Result<(), Vec<ApiError>> {
        let mut reload = self.store.reload();
        self.runtime.result(&mut reload).expect("the file is read")
    }

    /// The bindings of the plugins and of the user.
    fn list(&self) -> Vec<String> {
        self.runtime.run();
        list(&self.store.keymap())
    }

    /// How many changes there were since the last call.
    fn changed(&mut self) -> usize {
        self.runtime.run();
        let mut count = 0;
        while let Some(Some(())) = self.runtime.result(&mut Box::pin(self.changes.next())) {
            count += 1;
        }
        count
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

#[test]
fn ui1_the_file_of_the_user_is_read_and_read_again() {
    let mut fixture = Fixture::new(registry());
    assert_eq!(fixture.list(), [""; 0]);
    fixture.write(&bind("cmd-1", "a.one"));
    assert_eq!(fixture.list(), [""; 0], "nobody asked to read it");
    assert_eq!(fixture.reload(), Ok(()));
    assert_eq!(fixture.list(), ["cmd-1 a.one"]);
    assert_eq!(fixture.changed(), 1);

    fixture.write(&bind("cmd-2", "a.one"));
    assert_eq!(fixture.reload(), Ok(()));
    assert_eq!(fixture.list(), ["cmd-2 a.one"]);
    assert_eq!(fixture.changed(), 1);

    assert_eq!(fixture.reload(), Ok(()));
    assert_eq!(fixture.changed(), 0, "nothing changed");
}

#[test]
fn ui1_without_the_file_there_are_no_bindings_of_the_user() {
    let fixture = Fixture::new(registry());
    assert_eq!(fixture.reload(), Ok(()));
    fixture.write(&bind("cmd-1", "a.one"));
    fixture.reload().unwrap();
    std::fs::remove_dir_all(&fixture.directory).unwrap();
    assert_eq!(fixture.reload(), Ok(()));
    assert_eq!(fixture.list(), [""; 0]);
}

/// AR-4: the thread that asks does not read the file.
#[test]
fn ar4_the_file_is_read_by_a_task() {
    let fixture = Fixture::new(registry());
    fixture.write(&bind("cmd-1", "a.one"));
    fixture.runtime.run();
    fixture.store.reload().detach();
    assert_eq!(
        list(&fixture.store.keymap()),
        [""; 0],
        "only a task was started"
    );
    fixture.runtime.run();
    assert_eq!(list(&fixture.store.keymap()), ["cmd-1 a.one"]);
}

#[test]
fn rel1_a_file_with_errors_does_not_replace_the_bindings_in_force() {
    let mut fixture = Fixture::new(registry());
    let good = bind("cmd-1", "a.one") + &unbind("f1", "a.two");
    fixture.write(&good);
    fixture.reload().unwrap();
    fixture.changed();

    for (broken, line) in [
        ("[[bindings".to_owned(), "line 1"),
        (bind("cmd-2", "a.two") + &bind("cmd-X", "a.one"), "line 5"),
    ] {
        fixture.write(&broken);
        let errors = fixture.reload().unwrap_err();
        let file = fixture.directory.join("keymap.toml");
        let place = format!("file {}, {line}, ", file.display());
        assert!(errors[0].place.starts_with(&place), "{errors:?}");
        assert_eq!(fixture.list(), ["cmd-1 a.one"], "{broken}");
        assert_eq!(fixture.store.keymap().problems(), errors);
        assert_eq!(fixture.changed(), 1, "the problems changed");
    }

    fixture.write(&good);
    assert_eq!(fixture.reload(), Ok(()));
    assert_eq!(fixture.store.keymap().problems(), []);
}

/// Nothing of the file is in force at the start, so a typo does not cost the other entries.
#[test]
fn rel1_the_first_file_with_errors_gives_its_entries_without_errors() {
    let fixture = Fixture::new(registry());
    fixture.write("[[bindings");
    assert_eq!(fixture.reload().unwrap_err().len(), 1);
    assert_eq!(fixture.list(), [""; 0]);

    fixture.write(&(bind("cmd-X", "a.one") + &bind("cmd-2", "a.two")));
    assert_eq!(
        codes(&fixture.reload().unwrap_err()),
        ["keymap.invalid-keys"]
    );
    assert_eq!(fixture.list(), ["cmd-2 a.two"]);

    fixture.write(&(bind("cmd-X", "a.one") + &bind("cmd-3", "a.two")));
    fixture.reload().unwrap_err();
    assert_eq!(fixture.list(), ["cmd-2 a.two"], "now something is in force");
}

#[test]
fn rel1_a_file_that_cannot_be_read_is_an_error() {
    let fixture = Fixture::new(registry());
    fixture.write(&bind("cmd-1", "a.one"));
    fixture.reload().unwrap();
    let path = fixture.directory.join("keymap.toml");
    std::fs::write(&path, b"\xff\xfe").unwrap();
    let [error] = fixture.reload().unwrap_err().try_into().unwrap();
    assert_eq!(error.code, "keymap.unreadable-file");
    assert_eq!(error.place, format!("file {}", path.display()));
    assert_eq!(fixture.list(), ["cmd-1 a.one"]);

    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    let errors = fixture.reload().unwrap_err();
    assert_eq!(codes(&errors), ["keymap.unreadable-file"]);
    assert_eq!(fixture.list(), ["cmd-1 a.one"]);
}

#[test]
fn ui1_the_keymap_follows_the_registry() {
    let mut fixture = Fixture::new(registry());
    let id: ContributionId = fixture
        .registry
        .contribute("a", binding("cmd-1", "a.one"))
        .unwrap();
    assert_eq!(fixture.list(), ["cmd-1 a.one"]);
    assert_eq!(fixture.changed(), 1);

    fixture.registry.withdraw(id).unwrap();
    assert_eq!(fixture.list(), [""; 0]);
    assert_eq!(fixture.changed(), 1);

    // A command that a binding waits for.
    fixture.write(&bind("cmd-2", "c.later"));
    fixture.reload().unwrap();
    assert_eq!(fixture.changed(), 0);
    register(&fixture.registry, "c", vec![command("c.later", None)]);
    assert_eq!(fixture.list(), ["cmd-2 c.later"]);
    fixture.registry.unregister("c").unwrap();
    assert_eq!(fixture.list(), [""; 0]);

    // Other points do not concern the keymap.
    fixture.changed();
    fixture
        .registry
        .contribute("a", testing::theme("a.theme"))
        .unwrap();
    assert_eq!(fixture.changed(), 0);
}

#[test]
fn ui1_the_keymap_is_of_the_platform_of_the_store() {
    let registry = registry();
    for (platform, keys) in [(Platform::Macos, "cmd-1"), (Platform::Linux, "alt-1")] {
        let binding = KeyBinding {
            platforms: vec![platform],
            ..binding(keys, "a.one")
        };
        registry.contribute("a", binding).unwrap();
    }
    for (platform, expected) in [
        (Platform::Macos, &["cmd-1 a.one"][..]),
        (Platform::Linux, &["alt-1 a.one"]),
        (Platform::Windows, &[]),
    ] {
        let store = KeymapStore::new(registry.clone(), ManualRuntime::new(), platform, None);
        assert_eq!(list(&store.keymap()), expected, "{platform:?}");
    }
}

/// A change that comes while the store is made, after its first look at the registry too.
#[test]
fn ui1_a_binding_that_is_added_while_the_store_is_made_is_not_lost() {
    for delay in (0..500).map(|n| Duration::from_micros(n % 100)) {
        let registry = registry();
        let runtime = ManualRuntime::new();
        let (began, start) = mpsc::channel();
        let adding = thread::spawn({
            let registry = registry.clone();
            move || {
                start.recv().unwrap();
                let end = Instant::now() + delay;
                while Instant::now() < end {
                    std::hint::spin_loop();
                }
                registry.contribute("a", binding("f1", "a.one")).unwrap();
            }
        });
        began.send(()).unwrap();
        let store = KeymapStore::new(registry, runtime.clone(), Platform::Macos, None);
        adding.join().unwrap();
        runtime.run();
        assert_eq!(list(&store.keymap()), ["f1 a.one"], "after {delay:?}");
    }
}

/// The home directory is not known.
#[test]
fn rel1_without_a_place_for_the_file_the_user_has_no_bindings() {
    let runtime = ManualRuntime::new();
    let store = KeymapStore::new(registry(), runtime.clone(), Platform::Macos, None);
    let before = store.keymap();
    assert_eq!(runtime.result(&mut store.reload()), Some(Ok(())));
    assert_eq!(store.keymap(), before);
    assert_eq!(before.problems(), []);
}

#[test]
fn ui1_a_plugin_with_many_bindings_is_one_change() {
    let mut fixture = Fixture::new(registry());
    let contributions = ["f1", "f2", "f3"].map(|keys| binding(keys, "a.one").into());
    register(&fixture.registry, "c", contributions.into());
    assert_eq!(fixture.changed(), 1);
    assert_eq!(fixture.list().len(), 3);
}

/// Two readings at once: the one that was started later has the newer file.
#[test]
fn ui1_an_earlier_reading_does_not_replace_a_later_one() {
    let fixture = Fixture::new(registry());
    let inner = &fixture.store.0;
    let parsed = |keys| file::parse(&bind(keys, "a.one"), "x");
    assert!(inner.use_file(2, parsed("cmd-2"), None));
    assert!(!inner.use_file(1, parsed("cmd-1"), None));
    inner.update();
    assert_eq!(fixture.list(), ["cmd-2 a.one"]);
}

#[test]
fn rel1_dropped_subscriptions_are_not_collected() {
    let fixture = Fixture::new(registry());
    for _ in 0..10 {
        drop(fixture.store.subscribe());
    }
    // One of the fixture and the last one.
    assert_eq!(lock(&fixture.store.0.subscribers).len(), 2);
}

/// The task that follows the registry does not keep the store alive.
#[test]
fn ar4_a_dropped_store_is_freed() {
    let fixture = Fixture::new(registry());
    fixture.runtime.run();
    let store = Arc::downgrade(&fixture.store.0);
    drop(fixture);
    assert!(store.upgrade().is_none());
}

/// UI-1: an edit of the keymap file counts without a restart; an edit with an error keeps the bindings and
/// says what is wrong.
#[test]
fn ui1_a_change_of_the_file_on_the_disk_is_read_again() {
    let mut fixture = Fixture::new(registry());
    fixture.write(&bind("cmd-1", "a.one"));
    fixture.reload().unwrap();
    fixture.store.watch(WATCH_INTERVAL);
    fixture.changed();
    fixture.runtime.advance(WATCH_INTERVAL * 3);
    assert_eq!(fixture.changed(), 0, "nothing changed");

    fixture.write(&bind("cmd-2", "a.one"));
    fixture.runtime.advance(WATCH_INTERVAL);
    assert_eq!(fixture.list(), ["cmd-2 a.one"]);
    assert_eq!(fixture.changed(), 1);

    fixture.write("[[bindings]]\nkeys = \"cmd-\"\ncommand = \"a.one\"\n");
    fixture.runtime.advance(WATCH_INTERVAL);
    assert_eq!(
        fixture.list(),
        ["cmd-2 a.one"],
        "the bindings in force stay"
    );
    assert_eq!(
        codes(fixture.store.keymap().problems()),
        ["keymap.invalid-keys"]
    );
    assert_eq!(fixture.changed(), 1, "the problems are a change");

    std::fs::remove_file(fixture.directory.join("keymap.toml")).unwrap();
    fixture.runtime.advance(WATCH_INTERVAL);
    assert_eq!(fixture.list(), [""; 0]);
    assert_eq!(fixture.store.keymap().problems(), []);
}

#[test]
fn ui1_the_watch_waits_for_the_first_reading_and_ends_with_the_store() {
    let fixture = Fixture::new(registry());
    fixture.write(&bind("cmd-1", "a.one"));
    fixture.store.watch(WATCH_INTERVAL);
    fixture.runtime.advance(WATCH_INTERVAL * 2);
    assert_eq!(fixture.list(), [""; 0], "nobody asked to read it");

    let store = Arc::downgrade(&fixture.store.0);
    let runtime = fixture.runtime.clone();
    drop(fixture);
    runtime.advance(WATCH_INTERVAL * 2);
    assert!(store.upgrade().is_none());
}

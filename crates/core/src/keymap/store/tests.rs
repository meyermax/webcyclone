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
    keymap::tests::{bind, binding, binding_in, codes, command, list, register, registry, unbind},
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

fn keys(written: &str) -> Keys {
    Keys::parse(written).unwrap()
}

/// The commands and the keys of bindings.
fn who(bindings: &[super::super::Binding]) -> Vec<String> {
    let of = |binding: &super::super::Binding| format!("{} {}", binding.keys, binding.command);
    bindings.iter().map(of).collect()
}

/// U15, UI-130: before anything is written the person sees whom the keys are taken from, who waits for the rest of a
/// chord, what of the system takes them; a binding that never works where the command does is not in the way.
#[test]
fn u15_the_keys_are_tried_before_they_are_bound() {
    let registry = registry();
    register(
        &registry,
        "c",
        vec![
            command("c.text", Some("editor")),
            command("c.tree", Some("tree && !editor")),
        ],
    );
    for (keys, command) in [
        ("cmd-1", "a.one"),
        ("cmd-k cmd-2", "a.two"),
        ("cmd-3", "c.text"),
    ] {
        registry.contribute("b", binding(keys, command)).unwrap();
    }
    let fixture = Fixture::new(registry);
    fixture.write(&bind("cmd-1", "a.three"));
    fixture.reload().unwrap();
    let trial = |command: &str, written: &str| fixture.store.trial(command, &keys(written));

    let free = trial("a.four", "ctrl-alt-9");
    assert_eq!(free, Trial::default());
    // The binding below lost its keys already: they are taken from the one that has them.
    assert_eq!(who(&trial("a.four", "cmd-1").loses), ["cmd-1 a.three"]);
    assert_eq!(who(&trial("a.one", "cmd-1").loses), ["cmd-1 a.three"]);
    assert!(trial("a.three", "cmd-1").is_bound);
    assert_eq!(who(&trial("a.three", "cmd-1").loses), [""; 0]);
    // The start of a chord, and a chord whose start is bound.
    assert_eq!(who(&trial("a.four", "cmd-k").loses), ["cmd-k cmd-2 a.two"]);
    let chord = trial("a.four", "cmd-1 cmd-9");
    assert_eq!(who(&chord.waits), ["cmd-1 a.three"]);
    assert_eq!(who(&chord.loses), [""; 0]);
    // Only where both work.
    assert_eq!(who(&trial("a.four", "cmd-3").loses), ["cmd-3 c.text"]);
    assert_eq!(who(&trial("c.tree", "cmd-3").loses), [""; 0]);
    // The system and typing.
    let spotlight = trial("a.four", "cmd-space").reserved;
    assert!(matches!(spotlight[..], [super::super::Reserved::System(_)]));
    assert_eq!(
        trial("a.four", "x").reserved,
        [super::super::Reserved::Typing]
    );
}

/// U15: the keys go to the command with one write, the others give them up; keys that were taken away come back as they
/// were; a reset leaves nothing of the command in the file.
#[test]
fn u15_the_keys_are_assigned_and_the_command_is_reset() {
    let registry = registry();
    let in_the_tree = binding_in("tree", "cmd-1", "a.one");
    registry.contribute("b", in_the_tree).unwrap();
    registry.contribute("b", binding("cmd-2", "a.two")).unwrap();
    let mut fixture = Fixture::new(registry);
    let done = |fixture: &Fixture, call: Result<Call<String>, ApiError>| {
        let mut call = call.unwrap();
        fixture.runtime.result(&mut call).expect("it ends").unwrap()
    };
    assert!(!fixture.store.is_changed("a.one"));

    // The new keys work where the old ones do; Two loses its own.
    let taken = [("a.two".to_owned(), keys("cmd-2"))];
    let call = fixture
        .store
        .assign_written("a.one", &keys("cmd-2"), &taken);
    let text = done(&fixture, call);
    assert_eq!(
        text,
        "[[unbind]]\ncommand = \"a.two\"\nkeys = \"cmd-2\"\n\n\
         [[bindings]]\ncommand = \"a.one\"\nkeys = \"cmd-2\"\ncontext = \"tree\"\n"
    );
    assert_eq!(fixture.changed(), 1);
    assert!(fixture.store.keymap().shortcuts("a.two").is_empty());
    assert!(fixture.store.is_changed("a.one") && fixture.store.is_changed("a.two"));

    // Two gets its keys back from One, and the file says nothing of it any more.
    let taken = [("a.one".to_owned(), keys("cmd-2"))];
    let call = fixture
        .store
        .assign_written("a.two", &keys("cmd-2"), &taken);
    assert_eq!(done(&fixture, call), "");
    assert_eq!(fixture.store.keymap().shortcuts("a.two"), [keys("cmd-2")]);
    assert!(!fixture.store.is_changed("a.two"));

    // Kept by the other command too: the binding of the user is the one that wins.
    let call = fixture.store.assign_written("a.three", &keys("cmd-2"), &[]);
    done(&fixture, call);
    assert_eq!(fixture.store.keymap().shortcuts("a.three"), [keys("cmd-2")]);
    let call = fixture.store.reset_written("a.three");
    assert_eq!(done(&fixture, call), "");
}

/// U15, AG-5: a command only a person runs has the keys of a lower layer only when their command gives them up.
#[test]
fn u15_ag5_a_command_only_a_person_runs_takes_the_keys_or_none() {
    let registry = registry();
    register(&registry, "app", vec![command("app.trust-project", None)]);
    registry
        .contribute("b", binding("cmd-5 cmd-6", "a.two"))
        .unwrap();
    let fixture = Fixture::new(registry);
    for written in ["cmd-5", "cmd-5 cmd-6", "cmd-5 cmd-6 cmd-7"] {
        let trial = fixture.store.trial("app.trust-project", &keys(written));
        assert_eq!(who(&trial.loses), ["cmd-5 cmd-6 a.two"], "{written}");
        assert!(trial.must_take && trial.waits.is_empty(), "{written}");
    }
    let trial = fixture.store.trial("a.one", &keys("cmd-5"));
    assert!(!trial.must_take);
}

/// U15: the keyboard has one key for `}` and `]`: new keys are written as the bindings that have them write them.
#[test]
fn u15_the_keys_are_written_as_the_keymap_writes_them() {
    let registry = registry();
    registry
        .contribute("b", binding("ctrl-alt-~", "a.one"))
        .unwrap();
    registry
        .contribute("b", binding("ctrl-alt-shift-7", "a.two"))
        .unwrap();
    let fixture = Fixture::new(registry);
    let keymap = fixture.store.keymap();
    for (pressed, written) in [
        ("ctrl-alt-shift-`", "ctrl-alt-~"),
        ("ctrl-alt-&", "ctrl-alt-shift-7"),
        ("ctrl-alt-shift-7", "ctrl-alt-shift-7"),
        ("ctrl-alt-`", "ctrl-alt-`"),
        ("ctrl-alt-shift-` ctrl-alt-9", "ctrl-alt-~ ctrl-alt-9"),
        ("shift shift", "shift shift"),
    ] {
        assert_eq!(keymap.as_bound(&keys(pressed)), keys(written), "{pressed}");
    }
}

/// U15: a keymap that has both writings leaves the keys as they were pressed.
#[test]
fn u15_keys_that_the_keymap_has_stay_as_they_are() {
    let registry = registry();
    for (written, command) in [("ctrl-alt-~", "a.one"), ("ctrl-alt-shift-`", "a.two")] {
        registry.contribute("b", binding(written, command)).unwrap();
    }
    let keymap = Fixture::new(registry).store.keymap();
    for pressed in ["ctrl-alt-~", "ctrl-alt-shift-`"] {
        assert_eq!(keymap.as_bound(&keys(pressed)), keys(pressed), "{pressed}");
    }
}

/// UI-134: the keymap that the person chose is in force at once, under the file of the person, until another one is chosen.
#[test]
fn u59_ui134_the_person_chooses_a_ready_keymap() {
    let registry = registry();
    let ours = command("ui.find-action", None);
    register(&registry, "ui", vec![ours]);
    let mut fixture = Fixture::new(registry);
    fixture.write(&bind("cmd-shift-p", "a.one"));
    fixture.reload().unwrap();
    assert_eq!(
        fixture.list(),
        ["cmd-shift-a ui.find-action", "cmd-shift-p a.one"]
    );
    fixture.changed();
    fixture.store.choose(Scheme::VsCode);
    assert_eq!(
        fixture.list(),
        [
            "cmd-shift-a ui.find-action",
            "cmd-shift-p ui.find-action",
            "f1 ui.find-action",
            "cmd-shift-p a.one"
        ]
    );
    assert_eq!(fixture.changed(), 1);
    fixture.store.choose(Scheme::VsCode);
    assert_eq!(fixture.changed(), 0);
    fixture.store.choose(Scheme::Default);
    assert_eq!(fixture.list().len(), 2);
}

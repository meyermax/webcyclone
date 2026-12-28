use std::{
    fs,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

use super::{testing::TempDir, watch::Stamp, *};
use crate::{
    api::{BoxFuture, manifest::Contribution, settings::SettingChoice, values::ValueKind},
    point::TrustLevel,
    testing::{
        Gate, ManualRuntime, Pool, ThreadRuntime, eventually, handlers, plugin, setting, wait,
    },
};

use SettingsLayer::{Project, User};

/// A store with files in a temporary directory. Nothing runs until the test says so.
struct Fixture {
    dir: TempDir,
    runtime: Arc<ManualRuntime>,
    registry: Registry,
    store: SettingsStore,
    /// What the plugins were told: `changed a.text Text("x")`.
    events: Arc<Mutex<Vec<String>>>,
}

impl Fixture {
    fn new() -> Self {
        Self::with_files(|files| files)
    }

    fn with_files(change: impl FnOnce(SettingsFiles) -> SettingsFiles) -> Self {
        let dir = TempDir::new();
        let runtime = ManualRuntime::new();
        let registry = Registry::new();
        let calls = Calls::new(registry.clone(), runtime.clone());
        let paths = Paths::new(dir.path("config"));
        let files = SettingsFiles::new(&paths, Some(&dir.path("project")));
        let store = SettingsStore::new(calls, runtime.clone(), change(files));
        Self {
            dir,
            runtime,
            registry,
            store,
            events: Arc::default(),
        }
    }

    /// A plugin `a` with a setting of every kind.
    fn with_plugin() -> Self {
        let fixture = Self::new();
        fixture.register(
            "a",
            vec![
                setting("a.boolean", false).into(),
                setting("a.integer", 1).into(),
                setting("a.number", 1.5).into(),
                setting("a.text", "default").into(),
                setting("a.texts", texts(&["default"])).into(),
            ],
        );
        fixture.runtime.run();
        fixture
    }

    fn register(&self, id: &str, contributions: Vec<Contribution>) {
        let events = self.events.clone();
        let mut plugin = plugin(id, contributions);
        plugin.handlers = handlers(move |call| {
            events.lock().unwrap().push(call);
            std::future::ready(Ok(()))
        });
        self.registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    }

    fn file(&self, layer: SettingsLayer) -> PathBuf {
        self.dir.path(match layer {
            User => "config/settings.toml",
            Project => "project/.webcyclone/settings.toml",
        })
    }

    fn write(&self, layer: SettingsLayer, text: &str) {
        let file = self.file(layer);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn read(&self, layer: SettingsLayer) -> String {
        fs::read_to_string(self.file(layer)).unwrap()
    }

    /// Writes a file and reads the settings.
    fn load(&self, layer: SettingsLayer, text: &str) {
        self.write(layer, text);
        self.reload();
    }

    fn reload(&self) {
        let mut call = self.store.reload();
        assert_eq!(self.runtime.result(&mut call), Some(Ok(())));
    }

    fn set(
        &self,
        layer: SettingsLayer,
        key: &str,
        value: impl Into<Value>,
    ) -> Result<(), ApiError> {
        let mut call = self.store.set(layer, key, value)?;
        let result = self.runtime.result(&mut call);
        result.expect("the call ended")
    }

    fn get(&self, key: &str) -> Value {
        self.store.get(key.to_owned()).unwrap()
    }

    fn events(&self) -> Vec<String> {
        self.runtime.run();
        mem::take(&mut self.events.lock().unwrap())
    }

    /// `severity file:line key code`
    fn diagnostics(&self) -> Vec<String> {
        let diagnostics = self.store.diagnostics().into_iter();
        diagnostics
            .map(|diagnostic| {
                assert_eq!(diagnostic.file, self.file(diagnostic.layer));
                format!(
                    "{:?} {}:{} {} {}",
                    diagnostic.severity,
                    diagnostic.layer,
                    diagnostic.line.unwrap_or_default(),
                    diagnostic.key.unwrap_or_default(),
                    diagnostic.error.code
                )
            })
            .collect()
    }
}

fn texts(texts: &[&str]) -> Value {
    Value::Texts(texts.iter().map(|text| (*text).to_owned()).collect())
}

fn changes(changes: &mut SettingChanges) -> Vec<(String, Option<Value>)> {
    let changes = std::iter::from_fn(|| changes.try_next());
    changes.map(|change| (change.key, change.value)).collect()
}

fn changed(key: &str, value: impl Into<Value>) -> (String, Option<Value>) {
    (key.to_owned(), Some(value.into()))
}

#[test]
fn ui6_the_project_is_stronger_than_the_user_and_the_user_than_the_default() {
    let f = Fixture::with_plugin();
    f.write(
        User,
        "[a]\ninteger = 2\ntext = \"user\"\ntexts = [\"user\"]\n",
    );
    f.load(Project, "[a]\ntext = \"project\"\ntexts = []\n");

    assert_eq!(f.get("a.boolean"), false.into(), "no layer has it");
    assert_eq!(f.get("a.integer"), 2.into(), "the user has it");
    assert_eq!(f.get("a.text"), "project".into(), "both have it");
    assert_eq!(f.get("a.texts"), texts(&[]), "lists are not joined");
    assert_eq!(f.diagnostics(), [""; 0]);

    f.load(Project, "");
    assert_eq!(f.get("a.text"), "user".into(), "the project has it no more");
    fs::remove_file(f.file(User)).unwrap();
    f.reload();
    assert_eq!(f.get("a.text"), "default".into(), "there is no file");
}

#[test]
fn ui6_every_kind_is_read() {
    let f = Fixture::with_plugin();
    f.load(
        User,
        "[a]\nboolean = true\ninteger = -7\nnumber = 2.5\ntext = \"т\"\ntexts = [\"x\", \"y\"]\n",
    );
    assert_eq!(f.get("a.boolean"), true.into());
    assert_eq!(f.get("a.integer"), (-7).into());
    assert_eq!(f.get("a.number"), 2.5.into());
    assert_eq!(f.get("a.text"), "т".into());
    assert_eq!(f.get("a.texts"), texts(&["x", "y"]));

    f.load(User, "[a]\nnumber = 3\n");
    assert_eq!(f.get("a.number"), 3.0.into(), "an integer is a number too");
}

#[test]
fn ui6_a_plugin_id_of_several_segments_is_a_path_of_tables() {
    let f = Fixture::new();
    f.register("acme.hello", vec![setting("acme.hello.greet", "hi").into()]);
    f.register("acme.bye", vec![setting("acme.bye.name", "acme").into()]);
    f.load(
        User,
        "[acme]\nbye.name = \"n\"\n[acme.hello]\ngreet = \"g\"\n",
    );
    assert_eq!(f.get("acme.hello.greet"), "g".into());
    assert_eq!(f.get("acme.bye.name"), "n".into());
    assert_eq!(f.diagnostics(), [""; 0]);
}

#[test]
fn ag6_an_unknown_key_is_a_structured_error() {
    let f = Fixture::with_plugin();
    let error = f.store.get("a.unknown".into()).unwrap_err();
    assert_eq!(error.code, "settings.unknown");
    assert_eq!(error.place, "setting a.unknown");
    assert!(!error.expected.is_empty() && !error.fix.is_empty());
    let error = f.set(User, "b.unknown", 1).unwrap_err();
    assert_eq!(error.code, "settings.unknown");
    // AG-6 (review B of stage 5): the keys that were likely meant, not "enable the plugin".
    let error = f.store.get("a.integr".into()).unwrap_err();
    assert!(
        error
            .fix
            .starts_with("correct the key; the nearest are `a.integer`, "),
        "{error}"
    );
    assert!(!error.fix.contains("enable"), "{error}");
}

#[test]
fn ag6_a_value_of_another_kind_is_skipped_and_named_with_its_place() {
    let f = Fixture::with_plugin();
    f.write(
        User,
        "[a]\nboolean = true\ninteger = 5\nnumber = 2\ntext = \"user\"\ntexts = [\"user\"]\n",
    );
    f.load(
        Project,
        "[a]\nboolean = \"yes\"\n\ninteger = 1.5\nnumber = true\ntext = 1\n\
         texts = [\n  \"a\",\n  1,\n]\n",
    );
    assert_eq!(f.get("a.boolean"), true.into());
    assert_eq!(f.get("a.integer"), 5.into());
    assert_eq!(f.get("a.number"), 2.0.into());
    assert_eq!(f.get("a.text"), "user".into());
    assert_eq!(f.get("a.texts"), texts(&["user"]));

    assert_eq!(
        f.diagnostics(),
        [
            "Error project:2 a.boolean settings.wrong-kind",
            "Error project:4 a.integer settings.wrong-kind",
            "Error project:5 a.number settings.wrong-kind",
            "Error project:6 a.text settings.wrong-kind",
            "Error project:7 a.texts settings.wrong-kind",
        ]
    );
    let diagnostics = f.store.diagnostics();
    let error = &diagnostics[0].error;
    let file = f.file(Project);
    assert_eq!(
        error.place,
        format!("{}, line 2, setting a.boolean", file.display())
    );
    assert_eq!(error.message, "the value is a text");
    assert_eq!(
        error.expected,
        "a value of the kind boolean, for example `true`"
    );
    assert!(error.fix.contains("remove the line"), "{}", error.fix);
    assert_eq!(
        diagnostics[4].error.message,
        "the value is an array with integer in it"
    );
}

/// The example in the diagnostic is right for every kind.
#[test]
fn ag6_what_is_expected_would_be_accepted() {
    let kinds = [
        ("boolean", ValueKind::Boolean),
        ("integer", ValueKind::Integer),
        ("number", ValueKind::Number),
        ("text", ValueKind::Text),
        ("texts", ValueKind::Texts),
    ];
    for (name, kind) in kinds {
        let expected = layer::expected(kind);
        let example = expected.split('`').nth(1).unwrap();
        let contents = Contents::parse(&format!("a.{name} = {example}")).unwrap();
        let value = contents.value(&format!("a.{name}"), kind);
        assert!(value.is_some(), "{expected}");
        assert!(
            expected.starts_with(&format!("a value of the kind {name},")),
            "{expected}"
        );
    }
}

#[test]
fn ag6_a_syntax_error_keeps_the_values_and_is_named_with_its_place() {
    let f = Fixture::with_plugin();
    f.write(User, "[a]\ntext = \"user\"\nb = 1\n");
    f.load(Project, "[a]\ninteger = 2\n");
    let mut subscription = f.store.subscribe();
    f.events();

    f.load(User, "[a]\ninteger = 3\n\ntext = \"broken\n");
    assert_eq!(f.get("a.text"), "user".into());
    assert_eq!(f.get("a.integer"), 2.into(), "the other file is read");
    assert_eq!(f.events(), [""; 0]);
    assert_eq!(changes(&mut subscription), []);

    let diagnostics = f.store.diagnostics();
    assert_eq!(
        f.diagnostics(),
        ["Error user:4  settings.invalid-file"],
        "the lines of the earlier text are not named"
    );
    let error = &diagnostics[0].error;
    let place = format!("{}, line 4, column 15", f.file(User).display());
    assert_eq!(error.place, place, "where the line ends without a quote");
    assert_eq!(error.expected, "a TOML document");
    assert!(error.fix.contains("correct the syntax"), "{}", error.fix);

    f.load(User, "[a]\ntext = \"fixed\"\n");
    assert_eq!(f.get("a.text"), "fixed".into());
    assert_eq!(f.diagnostics(), [""; 0]);
}

#[test]
fn ag6_a_file_that_cannot_be_read_keeps_the_values_and_is_named() {
    let f = Fixture::with_plugin();
    f.load(User, "[a]\ntext = \"user\"\n");
    fs::remove_file(f.file(User)).unwrap();
    fs::create_dir(f.file(User)).unwrap();
    f.reload();
    assert_eq!(f.get("a.text"), "user".into());
    assert_eq!(f.diagnostics(), ["Error user:0  settings.unreadable-file"]);
    let error = &f.store.diagnostics()[0].error;
    assert_eq!(error.place, f.file(User).display().to_string());

    fs::remove_dir(f.file(User)).unwrap();
    f.reload();
    assert_eq!(f.get("a.text"), "default".into());
    assert_eq!(f.diagnostics(), [""; 0]);
}

#[test]
fn ag6_the_diagnostics_of_all_files_are_listed() {
    let f = Fixture::with_plugin();
    f.write(User, "[b]\nx = 1\n[a]\ntext = 1\n");
    f.load(Project, "[a]\ntext = 2\n");
    assert_eq!(
        f.diagnostics(),
        [
            "Note user:2 b.x settings.unknown",
            "Error user:4 a.text settings.wrong-kind",
            "Error project:2 a.text settings.wrong-kind",
        ]
    );
}

#[test]
fn ui6_a_key_without_a_setting_is_a_note_and_stays_in_the_file() {
    let f = Fixture::with_plugin();
    let text = "top = 1\n[b]\nx = 1 # of a plugin that is not here\n[b.c]\n\"d.e\" = 2\n[f]\n";
    f.load(User, text);
    assert_eq!(
        f.diagnostics(),
        [
            "Note user:1 top settings.unknown",
            "Note user:3 b.x settings.unknown",
            "Note user:5 b.c.\"d.e\" settings.unknown",
        ]
    );
    f.set(User, "a.integer", 2).unwrap();
    assert_eq!(f.read(User), format!("{text}\n[a]\ninteger = 2\n"));
    assert_eq!(f.diagnostics().len(), 3);

    // The plugin is enabled: the key is known and has an effect.
    f.register("b", vec![setting("b.x", 0).into()]);
    assert_eq!(f.get("b.x"), 1.into());
    assert_eq!(f.diagnostics().len(), 2);
    f.registry.unregister("b").unwrap();
    assert_eq!(f.diagnostics().len(), 3);
}

/// `acme.hello` may be both a setting and the table of another one.
#[test]
fn ag6_the_table_of_another_setting_is_not_a_value_of_another_kind() {
    let f = Fixture::new();
    f.register("acme", vec![setting("acme.hello", true).into()]);
    f.load(User, "[acme.hello]\ngreet = 1\n");
    assert_eq!(
        f.diagnostics(),
        [
            "Error user:1 acme.hello settings.wrong-kind",
            "Note user:2 acme.hello.greet settings.unknown",
        ]
    );
    let greet = setting("acme.hello.greet", 0);
    f.registry.contribute("acme", greet).unwrap();
    assert_eq!(f.diagnostics(), [""; 0]);
    assert_eq!(f.get("acme.hello"), true.into());
    assert_eq!(f.get("acme.hello.greet"), 1.into());

    let error = f.set(User, "acme.hello", false).unwrap_err();
    assert_eq!(error.code, "settings.conflict");
    assert_eq!(f.get("acme.hello"), true.into());
}

#[test]
fn ui6_a_value_is_written_to_its_layer_and_the_rest_of_the_file_stays() {
    let f = Fixture::with_plugin();
    let user = "# mine\n\n[b]\nunknown = 1 # kept\n\n[a]\n  text = 'old'   # why\n  integer = 2\n";
    f.load(User, user);

    f.set(User, "a.text", "new").unwrap();
    let text = user.replace("'old'", "\"new\"");
    assert_eq!(f.read(User), text);
    f.set(User, "a.boolean", true).unwrap();
    assert_eq!(f.read(User), format!("{text}  boolean = true\n"));
    assert!(!f.file(Project).exists());

    f.set(Project, "a.text", "project").unwrap();
    assert_eq!(f.read(Project), "[a]\ntext = \"project\"\n");
    assert_eq!(f.read(User), format!("{text}  boolean = true\n"));
    assert_eq!(f.get("a.text"), "project".into());
    assert_eq!(f.get("a.boolean"), true.into());

    // Whatever was changed, the files say the same.
    let values = f.store.0.values();
    f.reload();
    assert_eq!(f.store.0.values(), values);
}

#[test]
fn ui6_every_kind_is_written() {
    let f = Fixture::with_plugin();
    for (key, value) in [
        ("a.boolean", true.into()),
        ("a.integer", 9.into()),
        ("a.number", 2.0.into()),
        ("a.text", "two\n\"lines\"".into()),
        ("a.texts", texts(&["x", ""])),
    ] {
        f.set(User, key, value.clone()).unwrap();
        f.reload();
        assert_eq!(f.get(key), value);
    }
    assert_eq!(f.diagnostics(), [""; 0]);
}

/// Between two changes the file belongs to the user.
#[test]
fn ui6_a_change_made_elsewhere_is_not_lost() {
    let f = Fixture::with_plugin();
    f.load(User, "[a]\ntext = \"old\"\n");
    f.write(User, "# added in an editor\n[a]\ntext = \"edited\"\n");
    f.set(User, "a.integer", 2).unwrap();
    assert_eq!(
        f.read(User),
        "# added in an editor\n[a]\ntext = \"edited\"\ninteger = 2\n"
    );
    assert_eq!(f.get("a.text"), "edited".into());
}

#[test]
fn ui6_the_same_value_does_not_touch_the_file() {
    let f = Fixture::with_plugin();
    f.load(User, "[a]\ninteger = 0x10\ntext = \"same\"\n");
    let modified = |f: &Fixture| fs::metadata(f.file(User)).unwrap().modified().unwrap();
    let before = modified(&f);
    f.set(User, "a.text", "same").unwrap();
    assert_eq!(modified(&f), before);
}

#[test]
fn ag6_a_value_of_another_kind_is_not_set() {
    let f = Fixture::with_plugin();
    let error = f.set(User, "a.integer", "text").unwrap_err();
    assert_eq!(error.code, "settings.wrong-kind");
    assert_eq!(error.place, "setting a.integer");
    assert_eq!(f.get("a.integer"), 1.into());
    assert!(!f.file(User).exists());
}

#[test]
fn ag6_a_layer_without_a_file_cannot_be_changed() {
    let f = Fixture::with_files(|files| SettingsFiles {
        project: None,
        ..files
    });
    f.register("a", vec![setting("a.text", "default").into()]);
    f.write(Project, "[a]\ntext = \"another project\"\n");
    f.reload();
    let error = f.set(Project, "a.text", "x").unwrap_err();
    assert_eq!(error.code, "settings.no-file");
    assert!(error.message.contains("project"), "{}", error.message);
    assert_eq!(f.get("a.text"), "default".into());
    f.set(User, "a.text", "user").unwrap();
    assert_eq!(f.get("a.text"), "user".into());
}

/// The file with an error is the work of the user: it is not overwritten.
#[test]
fn ag6_a_broken_file_is_not_overwritten() {
    let f = Fixture::with_plugin();
    f.load(User, "[a]\ntext = \"good\"\n");
    let broken = "[a]\ntext = \"broken\n";
    f.write(User, broken);
    let error = f.set(User, "a.integer", 2).unwrap_err();
    assert_eq!(error.code, "settings.invalid-file");
    assert!(
        error.place.contains("settings.toml, line 2"),
        "{}",
        error.place
    );
    assert_eq!(f.read(User), broken);
    assert_eq!(f.get("a.integer"), 1.into(), "the value is taken back");
    assert_eq!(f.get("a.text"), "good".into());
    assert_eq!(f.diagnostics(), ["Error user:2  settings.invalid-file"]);
}

#[test]
fn ui6_a_value_that_cannot_be_written_is_taken_back_and_the_reason_is_named() {
    let f = Fixture::with_plugin();
    // The directory of the file cannot be created: there is a file with its name.
    fs::write(f.dir.path("project"), "").unwrap();
    f.load(User, "[a]\ntext = \"user\"\n");
    f.runtime.run();
    f.events();
    let mut subscription = f.store.subscribe();

    let mut call = f.store.set(Project, "a.text", "project").unwrap();
    assert_eq!(
        f.get("a.text"),
        "project".into(),
        "it has an effect at once"
    );
    let error = f.runtime.result(&mut call).unwrap().unwrap_err();
    assert!(error.code.ends_with("able-file"), "{error}");
    assert_eq!(f.get("a.text"), "user".into());
    assert_eq!(
        changes(&mut subscription),
        [changed("a.text", "project"), changed("a.text", "user")]
    );
    assert_eq!(
        f.events(),
        [
            "changed a.text Text(\"project\")",
            "changed a.text Text(\"user\")"
        ]
    );
    assert_eq!(f.store.diagnostics().len(), 1);
}

#[cfg(unix)]
#[test]
fn ui6_a_file_that_may_not_be_written_stays_and_the_reason_is_named() {
    use std::os::unix::fs::PermissionsExt as _;

    let f = Fixture::with_plugin();
    f.load(User, "[a]\ntext = \"user\"\n");
    let mode = |mode| fs::set_permissions(f.file(User), fs::Permissions::from_mode(mode)).unwrap();
    mode(0o400);
    let error = f.set(User, "a.text", "new").unwrap_err();
    assert_eq!(error.code, "settings.unwritable-file");
    assert_eq!(f.read(User), "[a]\ntext = \"user\"\n");
    assert_eq!(f.get("a.text"), "user".into());
    let problem = ["Error user:0 a.text settings.unwritable-file"];
    assert_eq!(f.diagnostics(), problem);

    mode(0o600);
    f.set(User, "a.integer", 2).unwrap();
    assert_eq!(f.diagnostics(), [""; 0], "the last change is written");

    mode(0o400);
    f.set(User, "a.text", "new").unwrap_err();
    assert_eq!(f.diagnostics(), problem);
    f.reload();
    assert_eq!(f.diagnostics(), [""; 0], "the user has started again");
}

/// Both the subscribers and the owner learn about a change of the current value, and only about it.
#[test]
fn ui6_a_change_is_reported_once_and_only_when_the_current_value_changes() {
    let f = Fixture::with_plugin();
    let mut subscription = f.store.subscribe();
    assert_eq!(f.events(), [""; 0]);

    f.set(User, "a.text", "user").unwrap();
    assert_eq!(changes(&mut subscription), [changed("a.text", "user")]);
    assert_eq!(f.events(), ["changed a.text Text(\"user\")"]);

    // The same value.
    f.set(User, "a.text", "user").unwrap();
    f.reload();
    // The layer below is not what is used.
    f.set(Project, "a.text", "user").unwrap();
    f.set(User, "a.text", "hidden").unwrap();
    // The default value.
    f.set(User, "a.integer", 1).unwrap();
    f.set(User, "a.number", 1.5).unwrap();
    assert_eq!(changes(&mut subscription), []);
    assert_eq!(f.events(), [""; 0]);

    // Reading: several keys at once, some of them without an effect.
    f.write(
        User,
        "[a]\nboolean = true\ninteger = 4\nnumber = 1.5\ntext = \"x\"\nb = 1\n",
    );
    f.load(Project, "[a]\ntext = \"user\"\ninteger = \"wrong\"\n");
    assert_eq!(
        changes(&mut subscription),
        [changed("a.boolean", true), changed("a.integer", 4)]
    );
    assert_eq!(
        f.events(),
        [
            "changed a.boolean Boolean(true)",
            "changed a.integer Integer(4)"
        ]
    );

    // A value that is removed from a layer.
    f.load(Project, "");
    assert_eq!(changes(&mut subscription), [changed("a.text", "x")]);
    assert_eq!(f.events(), ["changed a.text Text(\"x\")"]);
}

#[test]
fn ui6_nan_is_reported_once() {
    let f = Fixture::with_plugin();
    let mut subscription = f.store.subscribe();
    f.load(User, "[a]\nnumber = nan\n");
    assert_eq!(changes(&mut subscription).len(), 1);
    f.reload();
    f.set(User, "a.integer", 2).unwrap();
    assert_eq!(changes(&mut subscription), [changed("a.integer", 2)]);
}

#[test]
fn ui6_a_schema_that_appears_or_goes_changes_the_current_values() {
    let f = Fixture::new();
    f.load(User, "[a]\ntext = \"user\"\ninteger = 1\n");
    let mut subscription = f.store.subscribe();

    // The plugin is told only what is not its default.
    f.register(
        "a",
        vec![
            setting("a.text", "default").into(),
            setting("a.integer", 1).into(),
        ],
    );
    assert_eq!(f.get("a.text"), "user".into(), "before any task has run");
    let mut later = f.store.subscribe();
    assert_eq!(f.events(), ["changed a.text Text(\"user\")"]);
    assert_eq!(
        changes(&mut subscription),
        [changed("a.integer", 1), changed("a.text", "user")]
    );

    assert_eq!(changes(&mut later), [], "it was so before");

    let boolean = f.registry.contribute("a", setting("a.boolean", true));
    f.runtime.run();
    assert_eq!(changes(&mut subscription), [changed("a.boolean", true)]);
    f.registry.withdraw(boolean.unwrap()).unwrap();
    f.runtime.run();
    assert_eq!(changes(&mut subscription), [("a.boolean".to_owned(), None)]);
    assert_eq!(f.events(), [""; 0]);

    f.registry.unregister("a").unwrap();
    f.runtime.run();
    assert_eq!(
        changes(&mut subscription),
        [("a.integer".to_owned(), None), ("a.text".to_owned(), None)]
    );
    assert_eq!(f.events(), [""; 0], "there is nobody to tell");
    assert_eq!(
        f.store.get("a.text".into()).unwrap_err().code,
        "settings.unknown"
    );

    // The same plugin with another default: what is known about the first one does not matter.
    f.register("a", vec![setting("a.text", "user").into()]);
    assert_eq!(f.events(), [""; 0]);
    assert_eq!(changes(&mut subscription), [changed("a.text", "user")]);
}

/// Other contributions do not matter.
#[test]
fn ui6_a_plugin_that_is_replaced_at_once_is_told_about_its_own_default() {
    let f = Fixture::new();
    f.register("a", vec![setting("a.text", "one").into()]);
    f.load(User, "[a]\ntext = \"user\"\n");
    assert_eq!(f.events(), ["changed a.text Text(\"user\")"]);
    let mut subscription = f.store.subscribe();

    // The store sees only the result.
    f.registry.unregister("a").unwrap();
    f.register("a", vec![setting("a.text", "two").into()]);
    assert_eq!(f.events(), ["changed a.text Text(\"user\")"]);
    assert_eq!(
        changes(&mut subscription),
        [],
        "the current value is the same"
    );
}

#[test]
fn ui6_the_settings_registered_before_the_store_are_known_to_it() {
    let f = Fixture::with_plugin();
    let calls = Calls::new(f.registry.clone(), f.runtime.clone());
    let paths = Paths::new(f.dir.path("config"));
    let files = SettingsFiles::new(&paths, None);
    assert_eq!(files.project, None);
    let store = SettingsStore::new(calls, f.runtime.clone(), files);
    let mut subscription = store.subscribe();
    f.runtime.run();
    assert_eq!(store.get("a.text".into()), Ok("default".into()));

    f.write(User, "[a]\ntext = \"user\"\n");
    store.reload().detach();
    f.runtime.run();
    assert_eq!(changes(&mut subscription), [changed("a.text", "user")]);
}

#[test]
fn ui6_a_dropped_subscription_ends() {
    let f = Fixture::with_plugin();
    let subscription = f.store.subscribe();
    assert_eq!(lock(&f.store.0.reported).subscribers.len(), 1);
    drop(subscription);
    f.set(User, "a.text", "new").unwrap();
    assert_eq!(lock(&f.store.0.reported).subscribers.len(), 0);
}

#[test]
fn rel1_dropped_subscriptions_are_not_collected() {
    let f = Fixture::with_plugin();
    let _subscription = f.store.subscribe();
    for _ in 0..10 {
        drop(f.store.subscribe());
    }
    assert_eq!(lock(&f.store.0.reported).subscribers.len(), 2);
}

/// The caller does not wait for the disk: nothing is read or written until the task runs.
#[test]
fn ar4_the_disk_is_read_and_written_in_the_background() {
    let f = Fixture::with_plugin();
    f.write(User, "[a]\ntext = \"before\"\n");
    let mut reload = f.store.reload();
    assert_eq!(f.get("a.text"), "default".into());
    assert!(futures_lite::future::block_on(futures_lite::future::poll_once(&mut reload)).is_none());
    f.write(User, "[a]\ntext = \"after\"\n");
    assert_eq!(f.runtime.result(&mut reload), Some(Ok(())));
    assert_eq!(f.get("a.text"), "after".into(), "read by the task");

    let mut set = f.store.set(User, "a.text", "new").unwrap();
    assert_eq!(f.get("a.text"), "new".into(), "it has an effect at once");
    assert_eq!(f.read(User), "[a]\ntext = \"after\"\n");
    assert_eq!(f.runtime.result(&mut set), Some(Ok(())));
    assert_eq!(f.read(User), "[a]\ntext = \"new\"\n");
}

/// On real threads: the task is not on the thread that asks.
#[test]
fn ar4_a_task_of_the_runtime_does_the_work() {
    struct Names {
        tasks: mpsc::Sender<thread::ThreadId>,
        runtime: ThreadRuntime,
    }
    impl Runtime for Names {
        fn spawn(&self, task: BoxFuture<'static, ()>) {
            let tasks = self.tasks.clone();
            self.runtime.spawn(Box::pin(async move {
                tasks.send(thread::current().id()).unwrap();
                task.await;
            }));
        }
        fn timer(&self, duration: Duration) -> BoxFuture<'static, ()> {
            self.runtime.timer(duration)
        }
    }

    let dir = TempDir::new();
    let registry = Registry::new();
    let (tasks, started) = mpsc::channel();
    let runtime = Arc::new(Names {
        tasks,
        runtime: ThreadRuntime,
    });
    let calls = Calls::new(registry.clone(), runtime.clone());
    let files = SettingsFiles::new(&Paths::new(dir.path("config")), None);
    let store = SettingsStore::new(calls, runtime, files);
    let plugin = plugin("a", vec![setting("a.text", "default").into()]);
    registry.register(plugin, TrustLevel::BuiltIn).unwrap();

    let set = store.set(User, "a.text", "new").unwrap();
    assert_eq!(futures_lite::future::block_on(set), Ok(()));
    let tasks: Vec<_> = started.try_iter().collect();
    assert!(!tasks.is_empty());
    assert!(!tasks.contains(&thread::current().id()));
    let text = fs::read_to_string(dir.path("config/settings.toml")).unwrap();
    assert_eq!(text, "[a]\ntext = \"new\"\n");
}

#[test]
fn ar4_the_disk_has_a_limit() {
    let f = Fixture::with_plugin();
    // The disk hangs: an operation that does not end.
    let (hangs, ended) = async_channel::bounded::<()>(1);
    *lock(&f.store.0.last_operation) = Some(ended);

    let mut set = f.store.set(User, "a.text", "new").unwrap();
    assert_eq!(f.runtime.result(&mut set), None);
    f.runtime.advance(Duration::from_millis(4_999));
    assert_eq!(f.runtime.result(&mut set), None);
    f.runtime.advance(Duration::from_millis(1));
    let error = f.runtime.result(&mut set).unwrap().unwrap_err();
    assert_eq!(error.code, "call.timeout");
    assert_eq!(error.place, "setting a.text");
    assert_eq!(f.get("a.text"), "new".into(), "it is still being written");

    // The disk answers: the change is not lost.
    drop(hangs);
    f.runtime.run();
    assert_eq!(f.read(User), "[a]\ntext = \"new\"\n");
}

/// The threads are taken by handlers that block: there is no answer, but there is an error.
#[test]
fn ar4_the_limit_of_the_disk_does_not_need_a_free_thread() {
    let dir = TempDir::new();
    let registry = Registry::new();
    let pool = Pool::new(1);
    let files = SettingsFiles::new(&Paths::new(dir.path("config")), None);
    let calls = Calls::new(registry.clone(), pool.clone());
    let store =
        SettingsStore::with_disk_limit(calls, pool.clone(), files, Duration::from_millis(20));
    let plugin = plugin("a", vec![setting("a.text", "default").into()]);
    registry.register(plugin, TrustLevel::BuiltIn).unwrap();

    let gate = Gate::new();
    let blocking = gate.clone();
    pool.spawn(Box::pin(async move { blocking.block() }));
    let set = store.set(User, "a.text", "new").unwrap();
    let error = wait(set).unwrap_err();
    assert_eq!(error.code, "call.timeout");
    assert_eq!(error.message, "the disk did not answer within 20 ms");

    gate.open();
    let file = dir.path("config/settings.toml");
    eventually(|| fs::read_to_string(&file).is_ok_and(|text| text == "[a]\ntext = \"new\"\n"));
}

/// A task that was dropped does not stop the ones after it, and its value is taken back.
#[test]
fn rel1_an_operation_that_was_cancelled_does_not_stop_the_next_ones() {
    /// Drops the tasks instead of running them while the flag is set.
    struct Drops(AtomicBool, Arc<ManualRuntime>);
    impl Runtime for Drops {
        fn spawn(&self, task: BoxFuture<'static, ()>) {
            if !self.0.load(Ordering::Relaxed) {
                self.1.spawn(task);
            }
        }
        fn timer(&self, duration: Duration) -> BoxFuture<'static, ()> {
            self.1.timer(duration)
        }
        fn is_real_time(&self) -> bool {
            false
        }
    }

    let f = Fixture::with_plugin();
    let runtime = Arc::new(Drops(AtomicBool::new(false), f.runtime.clone()));
    let calls = Calls::new(f.registry.clone(), f.runtime.clone());
    let files = SettingsFiles::new(&Paths::new(f.dir.path("config")), None);
    let store = SettingsStore::new(calls, runtime.clone(), files);

    runtime.0.store(true, Ordering::Relaxed);
    let reload = store.reload();
    let set = store.set(User, "a.text", "lost").unwrap();
    for mut dropped in [reload, set] {
        let error = f.runtime.result(&mut dropped).unwrap().unwrap_err();
        assert_eq!(error.code, "call.cancelled");
    }
    assert_eq!(store.get("a.text".into()), Ok("default".into()));

    runtime.0.store(false, Ordering::Relaxed);
    f.write(User, "[a]\ntext = \"user\"\n");
    let mut next = store.reload();
    assert_eq!(f.runtime.result(&mut next), Some(Ok(())));
    assert_eq!(store.get("a.text".into()), Ok("user".into()));
}

/// The order of changes is the order they were asked for, with one value pending over another.
#[test]
fn ui6_the_last_change_wins_also_while_it_is_being_written() {
    let f = Fixture::with_plugin();
    let mut subscription = f.store.subscribe();
    for n in 2..=4 {
        f.store.set(User, "a.integer", n).unwrap().detach();
        assert_eq!(f.get("a.integer"), n.into());
    }
    f.store.reload().detach();
    f.store.set(User, "a.text", "x").unwrap().detach();
    f.store.set(Project, "a.integer", 5).unwrap().detach();
    assert_eq!(f.get("a.integer"), 5.into());
    assert!(!f.file(User).exists());
    f.runtime.run();

    assert_eq!(f.read(User), "[a]\ninteger = 4\ntext = \"x\"\n");
    assert_eq!(f.read(Project), "[a]\ninteger = 5\n");
    assert_eq!(f.get("a.integer"), 5.into());
    let expected = [
        changed("a.integer", 2),
        changed("a.integer", 3),
        changed("a.integer", 4),
        changed("a.text", "x"),
        changed("a.integer", 5),
    ];
    assert_eq!(changes(&mut subscription), expected);
    let events = f.events();
    assert_eq!(events.len(), 5, "{events:?}");
    assert_eq!(events[4], "changed a.integer Integer(5)");
}

/// The end of the first writing does not bring the value of the first change back.
#[test]
fn ui6_a_value_that_is_still_to_be_written_hides_the_one_that_was_written() {
    let f = Fixture::with_plugin();
    let mut subscription = f.store.subscribe();
    for n in 2..=3 {
        f.store.set(User, "a.integer", n).unwrap().detach();
    }
    f.runtime.run();
    assert_eq!(f.read(User), "[a]\ninteger = 3\n");
    assert_eq!(
        changes(&mut subscription),
        [changed("a.integer", 2), changed("a.integer", 3)]
    );
}

#[test]
fn ui6_a_value_that_is_being_written_has_no_effect_on_a_setting_of_another_kind() {
    let f = Fixture::with_plugin();
    f.store.set(User, "a.text", "new").unwrap().detach();
    f.registry.unregister("a").unwrap();
    f.register("a", vec![setting("a.text", 5).into()]);
    assert_eq!(f.get("a.text"), 5.into());
    f.runtime.run();
    assert_eq!(f.get("a.text"), 5.into());
    assert_eq!(f.diagnostics(), ["Error user:2 a.text settings.wrong-kind"]);
}

/// Reading and writing from many threads at once: the file, the memory and the notifications agree.
#[test]
fn ui6_many_threads_leave_the_file_and_the_memory_the_same() {
    let dir = TempDir::new();
    let registry = Registry::new();
    let runtime = Arc::new(ThreadRuntime);
    let calls = Calls::new(registry.clone(), runtime.clone());
    let files = SettingsFiles::new(&Paths::new(dir.path("config")), Some(&dir.path("project")));
    let store = SettingsStore::new(calls, runtime, files);
    let keys = ["a.x", "a.y"];
    let settings = keys.map(|key| setting(key, -1).into());
    let plugin = plugin("a", settings.to_vec());
    registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    let mut subscription = store.subscribe();

    let threads: Vec<_> = (0..4)
        .map(|thread| {
            let store = store.clone();
            thread::spawn(move || {
                for n in 0..10 {
                    let layer = if n % 3 == 0 { Project } else { User };
                    let set = store.set(layer, keys[n % 2], (thread * 100 + n) as i64);
                    if n % 4 == 0 {
                        futures_lite::future::block_on(set.unwrap()).unwrap();
                    }
                    store.reload().detach();
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    futures_lite::future::block_on(store.reload()).unwrap();

    let files = SettingsFiles::new(&Paths::new(dir.path("config")), Some(&dir.path("project")));
    let runtime = Arc::new(ThreadRuntime);
    let calls = Calls::new(registry.clone(), runtime.clone());
    let again = SettingsStore::new(calls, runtime, files);
    futures_lite::future::block_on(again.reload()).unwrap();
    let mut known = BTreeMap::new();
    while let Some(SettingChange { key, value }) = subscription.try_next() {
        assert_ne!(known.insert(key, value.clone()), Some(value), "it changed");
    }
    for key in keys {
        let value = store.get(key.into()).unwrap();
        assert_eq!(again.get(key.into()), Ok(value.clone()));
        assert_eq!(known[key], Some(value));
    }
    assert_eq!(store.diagnostics(), []);
}

/// The task that watches the registry does not keep the store.
#[test]
fn ui6_a_store_without_users_is_freed() {
    let f = Fixture::with_plugin();
    let weak = Arc::downgrade(&f.store.0);
    let runtime = f.runtime.clone();
    let mut subscription = f.store.subscribe();
    drop(f);
    runtime.run();
    assert!(weak.upgrade().is_none());
    assert_eq!(
        runtime.result(&mut Box::pin(subscription.next())),
        Some(None)
    );
}

/// A setting with the choices `server` and `prettier`.
fn with_choices() -> Fixture {
    let fixture = Fixture::new();
    let choice = |value: &str| SettingChoice {
        value: value.into(),
        title_key: "title".into(),
    };
    let formatter = Setting {
        choices: vec![choice("server"), choice("prettier")],
        ..setting("a.formatter", "server")
    };
    fixture.register("a", vec![formatter.into()]);
    fixture.runtime.run();
    fixture
}

#[test]
fn ui6_a_value_that_is_not_one_of_the_choices_is_not_used() {
    let f = with_choices();
    f.load(User, "[a]\nformatter = \"prettier\"");
    assert_eq!(f.store.get("a.formatter".into()), Ok("prettier".into()));
    assert!(f.diagnostics().is_empty());

    // The next layer is used, and the user learns why.
    f.load(Project, "[a]\n\nformatter = \"pretier\"");
    assert_eq!(f.store.get("a.formatter".into()), Ok("prettier".into()));
    assert_eq!(
        f.diagnostics(),
        ["Error project:3 a.formatter settings.not-a-choice"]
    );
    let error = f.store.diagnostics().remove(0).error;
    assert_eq!(error.message, "the value is \"pretier\"");
    assert_eq!(error.expected, "one of \"server\", \"prettier\"");

    // Another kind is another mistake.
    f.load(Project, "[a]\nformatter = 1");
    assert_eq!(
        f.diagnostics(),
        ["Error project:2 a.formatter settings.wrong-kind"]
    );
}

#[test]
fn ui6_a_setting_is_set_to_one_of_its_choices() {
    let f = with_choices();
    let error = f.store.set(User, "a.formatter", "eslint").err().unwrap();
    assert_eq!(error.code, "settings.not-a-choice");
    assert_eq!(error.place, "setting a.formatter");
    assert_eq!(error.expected, "one of \"server\", \"prettier\"");
    let mut call = f.store.set(User, "a.formatter", "prettier").unwrap();
    assert_eq!(f.runtime.result(&mut call), Some(Ok(())));
    assert_eq!(f.store.get("a.formatter".into()), Ok("prettier".into()));
}

/// A setting `a.size` whose check takes the numbers from 6 to 72.
fn with_a_range() -> Fixture {
    let fixture = Fixture::new();
    let size = Setting {
        kind: ValueKind::Number,
        default: 0.0.into(),
        ..setting("a.size", "")
    };
    fixture.register("a", vec![size.into()]);
    fixture.runtime.run();
    fixture.store.check_values(
        "a.size",
        Arc::new(|value| match value {
            Value::Number(size) if *size == 0. || (6.0..=72.0).contains(size) => Ok(()),
            _ => Err(ValueRefusal {
                message: format!("the size is {}", layer::shown(value)),
                expected: "a number from 6 to 72".to_owned(),
            }),
        }),
    );
    fixture
}

/// UI-15: a value that the check of its setting refuses is as one that is not a choice: not used, said in the
/// diagnostics, refused by `set` with the words of the check.
#[test]
fn ui15_a_value_the_check_refuses_is_not_used_and_the_user_learns_why() {
    let f = with_a_range();
    f.load(User, "[a]\nsize = 14");
    assert_eq!(f.get("a.size"), 14.0.into());
    assert!(f.diagnostics().is_empty());

    f.load(Project, "[a]\n\nsize = 200");
    assert_eq!(f.get("a.size"), 14.0.into(), "the next layer");
    assert_eq!(f.store.origin("a.size"), Ok(Some(User)));
    assert_eq!(
        f.diagnostics(),
        ["Error project:3 a.size settings.value-refused"]
    );
    let error = f.store.diagnostics().remove(0).error;
    assert_eq!(error.message, "the size is 200");
    assert_eq!(error.expected, "a number from 6 to 72");

    let error = f.store.set(User, "a.size", 5.0).err().unwrap();
    assert_eq!(error.code, "settings.value-refused");
    assert_eq!(error.place, "setting a.size");
    assert_eq!(error.message, "the size is 5");
    assert_eq!(f.store.check("a.size", 72.0.into()), Ok(72.0.into()));
}

/// UI-15: a check that comes after the files were read takes back what it refuses at once: the subscribers hear of
/// the value that counts now, the ones of the files are told to look at the diagnostics again.
#[test]
fn ui15_a_check_added_later_changes_the_value_at_once() {
    let f = Fixture::new();
    let size = Setting {
        kind: ValueKind::Number,
        default: 0.0.into(),
        ..setting("a.size", "")
    };
    f.register("a", vec![size.into()]);
    f.runtime.run();
    f.load(User, "[a]\nsize = 200");
    assert_eq!(f.get("a.size"), 200.0.into());
    let mut values = f.store.subscribe();
    let mut files = f.store.subscribe_files();
    let refuse = |_: &Value| {
        Err(ValueRefusal {
            message: "no".to_owned(),
            expected: "nothing".to_owned(),
        })
    };
    f.store.check_values("a.size", Arc::new(refuse));
    assert_eq!(f.get("a.size"), 0.0.into());
    assert_eq!(changes(&mut values), [changed("a.size", 0.0)]);
    assert!(files.try_next().is_some(), "the files are looked at again");
    assert_eq!(
        f.diagnostics(),
        ["Error user:2 a.size settings.value-refused"]
    );
}

impl Fixture {
    fn reset(&self, layer: SettingsLayer, key: &str) -> Result<(), ApiError> {
        let mut call = self.store.reset(layer, key)?;
        let result = self.runtime.result(&mut call);
        result.expect("the call ended")
    }
}

/// UI-6: a reset removes the value from its file, and the next layer counts again.
#[test]
fn ui6_a_reset_removes_the_value_and_keeps_the_rest_of_the_file() {
    let f = Fixture::with_plugin();
    let user = "# mine\n[a]\n# a comment\ntext = \"user\" # why\ninteger = 5\n";
    f.write(User, user);
    f.load(Project, "a.text = \"project\"\n");
    assert_eq!(f.get("a.text"), "project".into());
    assert_eq!(f.store.origin("a.text").unwrap(), Some(Project));
    assert_eq!(f.store.origin("a.integer").unwrap(), Some(User));
    assert_eq!(f.store.origin("a.number").unwrap(), None);
    // What a layer says itself is known under a stronger one too.
    assert_eq!(f.store.value_in(User, "a.text"), Some("user".into()));
    assert_eq!(f.store.value_in(Project, "a.integer"), None);
    assert_eq!(f.store.value_in(User, "a.number"), None);
    assert_eq!(f.store.value_in(User, "a.unknown"), None);
    f.events();

    f.reset(Project, "a.text").unwrap();
    assert_eq!(f.get("a.text"), "user".into());
    assert_eq!(f.store.origin("a.text").unwrap(), Some(User));
    assert_eq!(f.read(Project), "");

    f.reset(User, "a.text").unwrap();
    assert_eq!(f.get("a.text"), "default".into());
    assert_eq!(f.store.origin("a.text").unwrap(), None);
    assert_eq!(f.read(User), "# mine\n[a]\n# a comment\ninteger = 5\n");
    assert_eq!(
        f.events(),
        [
            "changed a.text Text(\"user\")",
            "changed a.text Text(\"default\")"
        ]
    );

    // Nothing to remove: the file stays as it is.
    f.reset(User, "a.text").unwrap();
    assert_eq!(f.read(User), "# mine\n[a]\n# a comment\ninteger = 5\n");
    assert_eq!(f.diagnostics(), [""; 0]);
}

/// The value is gone at once, before the file is written (AR-4).
#[test]
fn ui6_a_reset_has_an_effect_before_the_file_is_written() {
    let f = Fixture::with_plugin();
    f.load(User, "[a]\ninteger = 5\n");
    let mut subscription = f.store.subscribe();
    let mut call = f.store.reset(User, "a.integer").unwrap();
    assert_eq!(f.get("a.integer"), 1.into());
    assert_eq!(f.store.origin("a.integer").unwrap(), None);
    assert_eq!(changes(&mut subscription), [changed("a.integer", 1)]);
    assert_eq!(f.runtime.result(&mut call), Some(Ok(())));
    assert_eq!(f.read(User), "[a]\n");
    // A value set after the reset is the last change.
    f.set(User, "a.integer", 7).unwrap();
    assert_eq!(f.read(User), "[a]\ninteger = 7\n");
}

#[test]
fn ag6_a_reset_of_what_cannot_be_reset_says_why() {
    let f = Fixture::with_plugin();
    let error = f.store.reset(User, "a.unknown").err().unwrap();
    assert_eq!(error.code, "settings.unknown");

    let f = Fixture::with_files(|files| SettingsFiles {
        project: None,
        ..files
    });
    f.register("a", vec![setting("a.integer", 1).into()]);
    let error = f.store.reset(Project, "a.integer").err().unwrap();
    assert_eq!(error.code, "settings.no-file");
    assert!(error.fix.contains("reset"), "{error:?}");
    assert_eq!(f.store.file(Project), None);
    assert_eq!(f.store.file(User), Some(f.file(User)));

    // A table in the place of the value is not removed, and the value of the file comes back.
    f.load(User, "[a.integer]\nx = 1\n");
    let error = f.reset(User, "a.integer").unwrap_err();
    assert_eq!(error.code, "settings.conflict");
    assert_eq!(f.read(User), "[a.integer]\nx = 1\n");
    assert_eq!(f.get("a.integer"), 1.into());
}

/// UI-6: an edit of a file elsewhere counts without a restart.
#[test]
fn ui6_a_change_of_a_file_on_the_disk_is_read_again() {
    let f = Fixture::with_plugin();
    f.load(User, "[a]\ninteger = 5\n");
    f.store.watch(WATCH_INTERVAL);
    let mut files = f.store.subscribe_files();
    let mut subscription = f.store.subscribe();
    f.runtime.advance(WATCH_INTERVAL * 3);
    assert_eq!(files.try_next(), None, "nothing changed");

    f.write(User, "[a]\ninteger = 6\n");
    f.runtime.advance(WATCH_INTERVAL);
    assert_eq!(files.try_next(), Some(()));
    assert_eq!(f.get("a.integer"), 6.into());
    assert_eq!(changes(&mut subscription), [changed("a.integer", 6)]);

    // A file that appears, in a directory that appears.
    f.write(Project, "a.text = \"new\"\n");
    f.runtime.advance(WATCH_INTERVAL);
    assert_eq!(f.get("a.text"), "new".into());
    assert_eq!(files.try_next(), Some(()));

    // A file that goes.
    fs::remove_file(f.file(Project)).unwrap();
    f.runtime.advance(WATCH_INTERVAL);
    assert_eq!(f.get("a.text"), "default".into());
    assert_eq!(files.try_next(), Some(()));
    assert_eq!(files.try_next(), None);
}

/// A file with an error keeps the values; when it is correct again, it counts again.
#[test]
fn ag6_an_error_in_a_file_that_changed_keeps_the_values() {
    let f = Fixture::with_plugin();
    f.load(User, "[a]\ninteger = 5\n");
    f.store.watch(WATCH_INTERVAL);
    let mut files = f.store.subscribe_files();
    f.write(User, "[a]\ninteger = = 6\n");
    f.runtime.advance(WATCH_INTERVAL);
    assert_eq!(files.try_next(), Some(()));
    assert_eq!(f.get("a.integer"), 5.into());
    assert_eq!(f.diagnostics(), ["Error user:2  settings.invalid-file"]);

    f.write(User, "[a]\ninteger = 7\n");
    f.runtime.advance(WATCH_INTERVAL);
    assert_eq!(f.get("a.integer"), 7.into());
    assert_eq!(f.diagnostics(), [""; 0]);
}

/// What the store writes itself is not read again.
#[test]
fn ui6_a_value_set_by_the_application_is_not_a_change_on_the_disk() {
    let f = Fixture::with_plugin();
    f.reload();
    f.store.watch(WATCH_INTERVAL);
    let mut files = f.store.subscribe_files();
    f.set(User, "a.integer", 3).unwrap();
    f.reset(User, "a.integer").unwrap();
    assert_eq!(files.try_next(), None, "a change is not a reading");
    let file = f.file(User);
    let stamp = Stamp::of(&file);
    f.runtime.advance(WATCH_INTERVAL * 4);
    assert_eq!(files.try_next(), None, "nothing was read again");
    assert_eq!(Stamp::of(&file), stamp);
}

/// The watch does not keep the store alive and ends with it.
#[test]
fn ui6_the_watch_ends_with_the_store() {
    let f = Fixture::with_plugin();
    f.reload();
    f.store.watch(WATCH_INTERVAL);
    let mut files = f.store.subscribe_files();
    let weak = Arc::downgrade(&f.store.0);
    let runtime = f.runtime.clone();
    drop(f);
    runtime.advance(WATCH_INTERVAL * 2);
    assert!(weak.upgrade().is_none());
    assert_eq!(runtime.result(&mut Box::pin(files.next())), Some(None));
}

/// Before the files are read for the first time, the watch does not read them.
#[test]
fn ar4_the_watch_waits_for_the_first_reading() {
    let f = Fixture::with_plugin();
    f.write(User, "[a]\ninteger = 5\n");
    f.store.watch(WATCH_INTERVAL);
    let mut files = f.store.subscribe_files();
    f.runtime.advance(WATCH_INTERVAL * 2);
    assert_eq!(files.try_next(), None);
    assert_eq!(f.get("a.integer"), 1.into());
    f.reload();
    assert_eq!(f.get("a.integer"), 5.into());
}

/// AG-4 (docs/decisions/0094): a change says the text it wrote, byte for byte — the repository of the configuration
/// commits exactly that as the change of an agent — and `None` when the file stayed as it was. A wrong value is
/// refused as by `set`.
#[test]
fn ag4_a_change_says_the_text_it_wrote() {
    let fixture = Fixture::with_plugin();
    fixture.load(User, "# mine\na.text = \"x\"\n");
    let mut call = fixture.store.set_written(User, "a.integer", 2).unwrap();
    let written = fixture.runtime.result(&mut call).expect("the call ended");
    assert_eq!(
        written,
        Ok(Some("# mine\na.text = \"x\"\na.integer = 2\n".to_owned()))
    );
    assert_eq!(Ok(Some(fixture.read(User))), written);
    let mut call = fixture.store.set_written(User, "a.integer", 2).unwrap();
    let written = fixture.runtime.result(&mut call).expect("the call ended");
    assert_eq!(written, Ok(None), "nothing changed");
    let mut call = fixture.store.reset_written(User, "a.integer").unwrap();
    let written = fixture.runtime.result(&mut call).expect("the call ended");
    assert_eq!(written, Ok(Some("# mine\na.text = \"x\"\n".to_owned())));
    let wrong = fixture.store.set_written(User, "a.integer", "two").err();
    assert_eq!(
        wrong.map(|error| error.code),
        Some(ErrorCode::SettingsWrongKind.as_str().to_owned())
    );
}

/// AG-4 (docs/decisions/0094): a write of the file of the user by `set` or `reset` — a person in the window Settings,
/// a command — is told; a change of an agent (`set_written`), a write of the file of the project and a value that
/// leaves the file as it was are not.
#[test]
fn ag4_a_write_of_the_user_file_that_is_not_an_agents_is_told() {
    let fixture = Fixture::with_plugin();
    fixture.load(User, "a.text = \"x\"\n");
    fixture.load(Project, "");
    let heard = Arc::new(Mutex::new(Vec::new()));
    let hearing = heard.clone();
    fixture.store.hear_user_writes(Arc::new(move |path: &Path| {
        hearing.lock().unwrap().push(path.to_owned())
    }));
    fixture.set(User, "a.integer", 2).unwrap();
    fixture.set(User, "a.integer", 2).unwrap();
    fixture.set(Project, "a.integer", 3).unwrap();
    let mut call = fixture.store.set_written(User, "a.integer", 4).unwrap();
    fixture
        .runtime
        .result(&mut call)
        .expect("the call ended")
        .unwrap();
    let mut call = fixture.store.reset(User, "a.text").unwrap();
    fixture
        .runtime
        .result(&mut call)
        .expect("the call ended")
        .unwrap();
    assert_eq!(
        *heard.lock().unwrap(),
        [fixture.file(User), fixture.file(User)]
    );
}

/// SEC-1: a project does not say whom the person gives their files to; the choice of the person counts and is heard while the
/// project has one of its own.
#[test]
fn pl11_sec1_a_project_does_not_choose_for_the_person() {
    for key in ["editor.files-of-plugins", "editor.typescript-answers"] {
        let fixture = Fixture::new();
        fixture.register("editor", vec![setting(key, "").into()]);
        let own = key.strip_prefix("editor.").unwrap();
        fixture.load(Project, &format!("[editor]\n{own} = \"of the project\"\n"));
        assert_eq!(fixture.get(key), Value::Text(String::new()));
        assert_eq!(fixture.store.origin(key), Ok(None));
        let mut changes = fixture.store.subscribe();
        fixture.set(User, key, "of the person").unwrap();
        let value = Some(Value::Text("of the person".into()));
        assert_eq!(fixture.get(key), value.clone().unwrap());
        assert_eq!(fixture.store.origin(key), Ok(Some(User)));
        assert_eq!(changes.try_next().and_then(|change| change.value), value);
    }
}

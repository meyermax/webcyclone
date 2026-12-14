//! The recording of the calls of a plugin in a project (AG-9, AG-10, docs/decisions/0095): real folders of plugins in
//! temporary directories, the converter of TypeScript and the engine, the life of plugins of the host; the services
//! are the ones of the core for tests (`TestHost`), with the store, the secrets and the clipboard of a plugin in
//! memory — never the keychain or the clipboard of the system.
//!
//! No test has a threshold of time: they check what is in the file of a recording, byte by byte where something must
//! not be.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde_json::Value as Json;
use tempfile::TempDir;
use webcyclone_core::{
    ProjectPaths, ProjectWatcher, Runtime,
    api::{
        BoxFuture,
        clipboard::Clipboard,
        commands::Argument,
        errors::ApiError,
        secrets::Secrets,
        storage::{Storage, Store},
    },
    testing::{TestHost, ThreadRuntime, wait},
};
use webcyclone_plugin_host::{
    Limits, Settings,
    lifecycle::{
        GrantAsked, Origin, PluginState, PluginStatus, ProcessPlugins, ProcessSettings,
        ProjectParts, ProjectPlugins,
    },
    recording::{Kept, RecordingEnd},
};

mod entries;
mod examples;
mod fallback;
mod fixes_a;
mod kept_out;
mod port_review_a;
mod replay;
mod review_a;
mod rust_guest;

/// What the tests share: the compiled engine and converter are kept between them, each test is a process.
fn cache() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("plugin-lifecycle-cache")
}

/// The root of the repository.
fn repository() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2);
    root.expect("the crate is in crates/plugin_host").to_owned()
}

#[derive(Clone, Default)]
struct MemoryStorage(Arc<Mutex<BTreeMap<(bool, String), String>>>);

impl MemoryStorage {
    fn global(&self, key: &str) -> Option<String> {
        self.0.lock().unwrap().get(&(true, key.to_owned())).cloned()
    }
}

impl Storage for MemoryStorage {
    fn get(&self, store: Store, key: String) -> Result<Option<String>, ApiError> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .get(&(store == Store::Global, key))
            .cloned())
    }

    fn keys(&self, store: Store, prefix: String) -> Result<Vec<String>, ApiError> {
        let values = self.0.lock().unwrap();
        let global = store == Store::Global;
        let keys = values
            .keys()
            .filter(|(is_global, key)| *is_global == global && key.starts_with(&prefix));
        Ok(keys.map(|(_, key)| key.clone()).collect())
    }

    fn set(&self, store: Store, key: String, value: Option<String>) -> Result<(), ApiError> {
        let mut values = self.0.lock().unwrap();
        match value {
            Some(value) => values.insert((store == Store::Global, key), value),
            None => values.remove(&(store == Store::Global, key)),
        };
        Ok(())
    }

    fn flush(&self, _store: Store) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Ok(()) })
    }
}

/// The secrets of the plugins in memory: the names are the ones the host of the plugin gives.
#[derive(Clone, Default)]
struct MemorySecrets(Arc<Mutex<BTreeMap<String, String>>>);

impl MemorySecrets {
    /// Every secret of this name, whatever the plugin it is of.
    fn put(&self, name: &str, value: &str) {
        self.0
            .lock()
            .unwrap()
            .insert(name.to_owned(), value.to_owned());
    }
}

impl Secrets for MemorySecrets {
    fn get(&self, name: String) -> BoxFuture<'_, Result<Option<String>, ApiError>> {
        let values = self.0.lock().unwrap();
        let value = values
            .iter()
            .find(|(known, _)| **known == name || known.ends_with(&format!("/{name}")))
            .map(|(_, value)| value.clone());
        Box::pin(async move { Ok(value) })
    }

    fn set(&self, name: String, value: String) -> BoxFuture<'_, Result<(), ApiError>> {
        self.0.lock().unwrap().insert(name, value);
        Box::pin(async { Ok(()) })
    }

    fn delete(&self, name: String) -> BoxFuture<'_, Result<(), ApiError>> {
        self.0.lock().unwrap().remove(&name);
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone, Default)]
struct MemoryClipboard(Arc<Mutex<Option<String>>>);

impl Clipboard for MemoryClipboard {
    fn read_text(&self) -> BoxFuture<'_, Result<Option<String>, ApiError>> {
        let text = self.0.lock().unwrap().clone();
        Box::pin(async move { Ok(text) })
    }

    fn write_text(&self, text: String) -> BoxFuture<'_, Result<(), ApiError>> {
        *self.0.lock().unwrap() = Some(text);
        Box::pin(async { Ok(()) })
    }
}

/// A process with the folder of the global plugins of a user and a project.
struct World {
    config: TempDir,
    project: TempDir,
    _process: ProcessPlugins,
    test: TestHost,
    plugins: ProjectPlugins,
    storage: MemoryStorage,
    secrets: MemorySecrets,
    clipboard: MemoryClipboard,
    ends: async_channel::Receiver<RecordingEnd>,
    _watcher: ProjectWatcher,
}

/// What a test puts into the folders before the project starts: the global plugins, then the project.
type Before = Box<dyn FnOnce(&Path, &Path)>;

impl World {
    fn new(before: Before) -> Self {
        Self::with_limits(before, Limits::default())
    }

    fn with_limits(before: Before, limits: Limits) -> Self {
        let config = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let global = config.path().join("plugins");
        std::fs::create_dir_all(&global).unwrap();
        before(&global, project.path());
        let process = ProcessPlugins::new(ProcessSettings {
            global: Some(global),
            cache: Some(cache()),
            safe_mode: false,
            watch_the_disk: true,
            host: Settings {
                cache: None,
                threads: 2,
                limits,
            },
            data: Some(config.path().join("data")),
        });
        // Compiled once for all the tests of a run, minutes when they all compile at once in a debug build.
        futures_lite::future::block_on(process.prepare())
            .expect("the engine and the converter start");
        let runtime: Arc<dyn Runtime> = Arc::new(ThreadRuntime);
        let test = TestHost::at(project.path(), runtime.clone());
        test.trust.set(true);
        add_files(&test, project.path(), project.path());
        let storage = MemoryStorage::default();
        let secrets = MemorySecrets::default();
        let clipboard = MemoryClipboard::default();
        let mut services = test.host();
        services.storage = Arc::new(storage.clone());
        services.secrets = Arc::new(secrets.clone());
        services.clipboard = Arc::new(clipboard.clone());
        let paths = Arc::new(ProjectPaths::new(project.path()).unwrap());
        let (watcher, started) = ProjectWatcher::start(paths, test.calls.clone(), runtime.clone());
        wait(started.recv()).unwrap().unwrap();
        let parts = ProjectParts {
            calls: test.calls.clone(),
            services,
            runtime,
            root: project.path().to_owned(),
            trust: test.trust.clone(),
            changes: Some(watcher.subscribe()),
            // The plugins get what they ask for: what a person answers is the subject of other tests.
            decision: Arc::new(GrantAsked),
            tell: Arc::new(|_| {}),
            withdraw: Arc::new(|_| {}),
        };
        let plugins = ProjectPlugins::start(&process, parts);
        let ends = plugins.recording_ends();
        Self {
            config,
            project,
            _process: process,
            test,
            plugins,
            storage,
            secrets,
            clipboard,
            ends,
            _watcher: watcher,
        }
    }

    /// The plugin is registered, and its code may run.
    fn ready(&self, id: &str) {
        self.wait_until(id, "registered", |status| {
            matches!(status.state, PluginState::Registered | PluginState::Running)
        });
        self.plugins.first_frame();
    }

    fn folder(&self, id: &str) -> PathBuf {
        self.config.path().join("plugins").join(id)
    }

    fn data(&self) -> PathBuf {
        self.config.path().join("data")
    }

    fn status(&self, id: &str) -> Option<PluginStatus> {
        let mut statuses = self.plugins.statuses().into_iter();
        statuses.rfind(|status| status.id == id && status.origin == Origin::Global)
    }

    fn wait_until(
        &self,
        id: &str,
        what: &str,
        expected: impl Fn(&PluginStatus) -> bool,
    ) -> PluginStatus {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            match self.status(id) {
                Some(status) if expected(&status) => return status,
                status if Instant::now() > deadline => panic!("{id} is not {what}: {status:#?}"),
                _ => std::thread::sleep(Duration::from_millis(5)),
            }
        }
    }

    fn run(&self, command: &str) -> Result<(), ApiError> {
        self.run_with(command, Vec::new())
    }

    fn run_with(&self, command: &str, args: Vec<Argument>) -> Result<(), ApiError> {
        let call = self.test.calls.run_command(command, args)?;
        wait(call)
    }

    fn start(&self, id: &str, name: Option<&str>) -> Result<String, ApiError> {
        wait(self.plugins.start_recording(id, name.map(str::to_owned)))
    }

    fn stop(&self, id: &str) -> Result<Kept, ApiError> {
        wait(self.plugins.stop_recording(id))
    }

    /// Stops the recording and reads its file: the text, and the text as JSON.
    fn stop_and_read(&self, id: &str) -> (Kept, String, Json) {
        let kept = self.stop(id).unwrap_or_else(|error| panic!("{error}"));
        let (text, json) = read(&kept.file);
        (kept, text, json)
    }

    /// The next end of a recording the project tells.
    fn next_end(&self) -> RecordingEnd {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Ok(end) = self.ends.try_recv() {
                return end;
            }
            assert!(Instant::now() < deadline, "no recording ended in 30 s");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// The files of the project on the disk are the files of the documents of the test.
fn add_files(test: &TestHost, root: &Path, directory: &Path) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.map(Result::unwrap) {
        let path = entry.path();
        if path.is_dir() {
            add_files(test, root, &path);
        } else if let Ok(text) = std::fs::read_to_string(&path) {
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            test.documents.add_file(&relative, &text);
        }
    }
}

fn read(file: &Path) -> (String, Json) {
    let text =
        std::fs::read_to_string(file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
    let json = serde_json::from_str(&text).unwrap_or_else(|error| panic!("{error}:\n{text}"));
    (text, json)
}

/// Writes a file whole; a program of data protection may refuse the first write into a new file once.
fn write(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    for attempt in 0..3 {
        match std::fs::write(path, text) {
            Ok(()) => return,
            Err(error) if attempt < 2 => {
                eprintln!("{}: {error}, again", path.display());
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => panic!("{}: {error}", path.display()),
        }
    }
}

/// The plugin `acme.rec` of the tests: what it does is said by the notification `acme.rec.said`, a call of a
/// service in the recording. `permissions`: the table `[permissions]` of its manifest.
fn write_plugin(global: &Path, permissions: &str, main: &str) {
    let folder = global.join("acme.rec");
    let manifest = format!(
        "id = \"acme.rec\"\nname-key = \"name\"\nversion = \"1.2.3\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\n\n[permissions]\n{permissions}\n\n\
         [[notification]]\nid = \"acme.rec.said\"\nseverity = \"information\"\ntext-key = \"said\"\n\n\
         [[setting]]\nkey = \"acme.rec.word\"\nkind = \"text\"\ndefault = \"hello\"\ndescription-key = \"word\"\n\n\
         [[text-prompt]]\nid = \"acme.rec.name\"\ntitle-key = \"name\"\ncommand = \"acme.rec.named\"\n\n\
         [[command]]\nid = \"acme.rec.named\"\ntitle-key = \"named\"\n\
         parameters = [{{ name = \"text\", kind = \"text\", required = true }}]\n\n\
         [[command]]\nid = \"acme.rec.with-path\"\ntitle-key = \"named\"\n\
         parameters = [{{ name = \"path\", kind = \"text\", required = true }}]\n"
    );
    let mut manifest = manifest;
    for command in COMMANDS {
        manifest.push_str(&format!(
            "\n[[command]]\nid = \"acme.rec.{command}\"\ntitle-key = \"named\"\n"
        ));
    }
    write(&folder.join("plugin.toml"), &manifest);
    write(
        &folder.join("strings/en.toml"),
        "name = \"Recorded\"\nsaid = \"%{what}: %{value}\"\nword = \"A word\"\nnamed = \"Named\"\n",
    );
    write(&folder.join("src/main.ts"), main);
}

/// The commands of the plugin of the tests without parameters.
const COMMANDS: [&str; 17] = [
    "go",
    "read",
    "peek",
    "secret",
    "set-secret",
    "clipboard",
    "big",
    "trap",
    "leak",
    "count",
    "throw",
    "ask",
    "sleep",
    "copy",
    "write",
    "later",
    "count-later",
];

/// The code of `acme.rec`: a command for each thing a recording keeps or keeps out.
const MAIN: &str = r#"import { ApiError, background, clipboard, dialogs, documents, notifications, processes, secrets, settings, storage, type Plugin } from "webcyclone:plugin";

// A call of a service at the top level of the module: the entry `activate`.
const word = settings.get("acme.rec.word");
let count = 0;

function say(what: string, value: string): void {
  notifications.show("acme.rec.said", [{ name: "what", value: what }, { name: "value", value }]);
}

function bytes(text: string): number[] {
  return [...text].map((char) => char.charCodeAt(0) & 0xff);
}

export default {
  commandHandler: {
    async run(command, args) {
      const text = (name: string) => {
        const value = args.find((arg) => arg.name === name)?.value;
        return value?.tag === "text" ? value.val : "";
      };
      switch (command) {
        case "acme.rec.go":
          say("word", word.tag === "text" ? word.val : "");
          storage.set("global", "greetings", String((Number(storage.get("global", "greetings") ?? "0")) + 1));
          return;
        case "acme.rec.count":
          count += 1;
          say("count", String(count));
          return;
        case "acme.rec.read":
          say("length", String((await documents.read("src/a.ts")).length));
          return;
        case "acme.rec.peek": {
          const seen = documents.text("src/a.ts");
          say("peek", seen === undefined ? "nothing" : seen.text);
          return;
        }
        case "acme.rec.secret": {
          const token = (await secrets.get("token")) ?? "";
          say("authorization", `Bearer ${token}`);
          storage.set("global", "copy of the token", token);
          say("its first four characters", token.slice(0, 4));
          return;
        }
        case "acme.rec.set-secret":
          await secrets.set("token", "a-new-token-made-by-the-plugin");
          return;
        case "acme.rec.clipboard": {
          const copied = (await clipboard.readText()) ?? "";
          await clipboard.writeText(copied.toUpperCase());
          say("clipboard", `${copied.length} characters: ${copied}`);
          return;
        }
        case "acme.rec.with-path": {
          const read = await documents.read(text("path"));
          say("outside", `${read.length} characters`);
          say("its first line", read.split("\n")[0] ?? "");
          return;
        }
        case "acme.rec.named":
          say("named", `you typed ${text("text")}`);
          return;
        case "acme.rec.ask":
          dialogs.askText("acme.rec.name", "", undefined, []);
          return;
        case "acme.rec.big": {
          const big = await documents.read("big.txt");
          say("big", big.slice(0, 250000));
          return;
        }
        case "acme.rec.copy":
          say("copy", storage.get("global", "copy of the token") ?? "");
          return;
        case "acme.rec.count-later":
          // What it says depends on the calls that ran while it waited.
          await background.sleep(300);
          say("count after a wait", String(count));
          return;
        case "acme.rec.later":
          // Its answer comes first; the notification after it, by the code of the call.
          void background.sleep(5).then(() => say("later", "after the answer"));
          return;
        case "acme.rec.write": {
          const at = { line: 0, character: 0 };
          await documents.apply([{ path: "src/a.ts", edits: [{ range: { start: at, end: at }, newText: "// written\n" }] }]);
          say("written", (await documents.read("src/a.ts")).split("\n")[0] ?? "");
          return;
        }
        case "acme.rec.trap":
          // The engine converts a long array for a service without calling JavaScript: only the epoch stops it.
          processes.write(1, new Array(3000000).fill(0) as unknown as Uint8Array);
          return;
        case "acme.rec.sleep":
          await background.sleep(20);
          say("slept", "20 ms");
          return;
        case "acme.rec.throw": {
          const token = (await secrets.get("token")) ?? "";
          throw new ApiError({ code: "acme.rec.failed", message: `the token ${token} is refused`, fix: "none" });
        }
        case "acme.rec.leak": {
          // Ways out of a secret that a recording may keep, each tried.
          const token = (await secrets.get("token")) ?? "";
          storage.set("global", `key ${token}`, "a value");
          try { await documents.read(`/nowhere/${token}`); } catch (error) {}
          try { processes.write(1, new Uint8Array([...bytes(token), 0xff])); } catch (error) {}
          say("reversed", [...token].reverse().join(""));
          say("upper", token.toUpperCase());
          say("halves", `${token.slice(0, 10)} / ${token.slice(10)}`);
          return;
        }
        default:
          throw new ApiError({ code: "acme.rec.unknown", message: `no code for ${command}`, fix: "add it" });
      }
    },
  },
} satisfies Plugin;
"#;

/// The calls of services of a recording, by function, in order.
fn services(recording: &Json) -> Vec<(String, Json, Json)> {
    let calls = recording["calls"].as_array().cloned().unwrap_or_default();
    calls
        .iter()
        .flat_map(|call| call["host"].as_array().cloned().unwrap_or_default())
        .map(|host| {
            let function = host["fn"].as_str().unwrap_or_default().to_owned();
            (function, host["args"].clone(), host["answer"].clone())
        })
        .collect()
}

/// The entries of a recording: `call` of each.
fn entries(recording: &Json) -> Vec<String> {
    let calls = recording["calls"].as_array().cloned().unwrap_or_default();
    calls
        .iter()
        .map(|call| call["call"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// The values the plugin said, in order.
fn said(recording: &Json) -> Vec<(String, String)> {
    let shows = services(recording).into_iter();
    let shows = shows.filter(|(function, ..)| function == "notifications.show");
    shows
        .map(|(_, args, _)| {
            let arguments = &args["arguments"];
            let value = |index: usize| {
                arguments[index]["value"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned()
            };
            (value(0), value(1))
        })
        .collect()
}

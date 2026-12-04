//! The services of the host for the tests. The real ones come in the other steps of the stage.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use webcyclone_core::{
    Calls, NotConnected, Registry, TrustLevel,
    api::{
        BoxFuture, Handlers, Host, Plugin,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        manifest::{Manifest, StringResource},
        project::{DirectoryEntry, EntryKind, Project},
        settings::{Setting, Settings},
        tool_windows::ToolWindows,
        values::{Value, ValueKind},
    },
};

/// What plugins did with the host, in order.
pub type Log = Arc<Mutex<Vec<String>>>;

pub fn take(log: &Log) -> Vec<String> {
    std::mem::take(&mut log.lock().unwrap())
}

/// The services for plugins; everything goes to `log`.
pub fn host(calls: &Calls, project: MemoryProject, settings: &MemorySettings, log: &Log) -> Host {
    let project = MemoryProject {
        log: log.clone(),
        ..project
    };
    NotConnected::host(
        Arc::new(calls.clone()),
        Arc::new(settings.clone()),
        Arc::new(LoggedToolWindows(log.clone())),
        Arc::new(project),
    )
}

/// The default values of the registered settings and the values a test set.
#[derive(Clone)]
pub struct MemorySettings {
    pub registry: Registry,
    pub values: Arc<Mutex<BTreeMap<String, Value>>>,
}

impl Settings for MemorySettings {
    fn get(&self, key: String) -> Result<Value, ApiError> {
        if let Some(value) = self.values.lock().unwrap().get(&key) {
            return Ok(value.clone());
        }
        let entry = self.registry.find::<Setting>(&key);
        Ok(entry.expect("a registered setting").value.default.clone())
    }
}

struct LoggedToolWindows(Log);

impl ToolWindows for LoggedToolWindows {
    fn refresh(&self, window: String, parent: Option<String>) -> Result<(), ApiError> {
        let mut log = self.0.lock().unwrap();
        log.push(format!("refresh {window} {parent:?}"));
        Ok(())
    }

    fn show(&self, window: String, focus: bool) -> Result<(), ApiError> {
        let mut log = self.0.lock().unwrap();
        log.push(format!("show {window} {focus}"));
        Ok(())
    }

    fn toggle(&self, window: String) -> Result<(), ApiError> {
        self.0.lock().unwrap().push(format!("toggle {window}"));
        Ok(())
    }

    fn select(&self, window: String, node: String) -> Result<(), ApiError> {
        self.0
            .lock()
            .unwrap()
            .push(format!("select {window} {node}"));
        Ok(())
    }
}

/// Files by their paths.
#[derive(Default)]
pub struct MemoryProject {
    pub files: Vec<String>,
    pub log: Log,
}

impl Project for MemoryProject {
    fn root(&self) -> BoxFuture<'_, String> {
        Box::pin(std::future::ready("/project".into()))
    }

    fn is_trusted(&self) -> bool {
        false
    }

    fn read_directory(&self, path: String) -> BoxFuture<'_, Result<Vec<DirectoryEntry>, ApiError>> {
        self.log.lock().unwrap().push(format!("read `{path}`"));
        let prefix = match path.as_str() {
            "" => String::new(),
            path => format!("{path}/"),
        };
        let mut entries = BTreeMap::new();
        for file in &self.files {
            if let Some(rest) = file.strip_prefix(&prefix) {
                let (name, kind) = match rest.split_once('/') {
                    Some((name, _)) => (name, EntryKind::Directory),
                    None => (rest, EntryKind::File),
                };
                entries.insert(name.to_owned(), kind);
            }
        }
        let entries = entries.into_iter().map(|(name, kind)| DirectoryEntry {
            name,
            kind,
            symbolic_link: false,
        });
        Box::pin(std::future::ready(Ok(entries.collect())))
    }
}

/// How the core adds commands of its own: as a plugin with a short id.
pub fn register_editor(registry: &Registry, log: &Log) {
    struct Editor(Log);

    impl CommandHandler for Editor {
        fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
            let path = args.into_iter().map(|arg| arg.value).next();
            let call = format!(
                "{command} {:?}",
                path.expect("the core checked the arguments")
            );
            self.0.lock().unwrap().push(call);
            Box::pin(std::future::ready(Ok(())))
        }
    }

    let open_file = Command {
        id: "editor.open-file".into(),
        title_key: "commands.open_file".into(),
        condition: None,
        parameters: vec![Parameter {
            name: "path".into(),
            kind: ValueKind::Text,
            required: true,
        }],
    };
    let plugin = Plugin {
        manifest: Manifest {
            id: "editor".into(),
            name_key: "commands.open_file".into(),
            version: "0.1.0".into(),
            api_version: "0.4.0".into(),
            contributions: vec![open_file.into()],
            strings: vec![StringResource {
                locale: "en".into(),
                toml: "commands.open_file = \"Open File\"".into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            command_handler: Some(Arc::new(Editor(log.clone()))),
            ..Handlers::default()
        },
    };
    registry.register(plugin, TrustLevel::BuiltIn).unwrap();
}

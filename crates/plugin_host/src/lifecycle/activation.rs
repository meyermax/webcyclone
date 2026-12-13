//! What wakes a third-party plugin besides the calls of its own handlers (PL-3), and what its code has to have.
//!
//! - `activation = [{ language = … }]`: a document of the language opens. The host listens to the documents for
//!   these languages only, with a built-in plugin of its own in the registry of the project
//!   ([`LanguageWatch`]); documents that are open when the plugin is registered wake it after the first frame.
//! - `activation = [{ project-file = … }]`: the project has the file; looked at after the first frame and when
//!   files change (`super::project`).
//! - [`missing_handlers`]: the methods that the contributions of a plugin need and that the default export of
//!   its entry module does not have (`plugin.missing-handler`).

use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
};

use webcyclone_core::ContributionId;
use webcyclone_core::{
    ErrorCode, Registry, TrustLevel,
    api::{
        BoxFuture, Handlers, Plugin, VERSION,
        document_handler::DocumentHandler,
        documents::DocumentEvent,
        errors::ApiError,
        languages::Feature,
        listeners::DocumentListener,
        manifest::{Contribution, Manifest, StringResource},
        tool_windows::ContentKind,
    },
    contribution_place,
};

use crate::{lock, manifest::ReadManifest};

/// The handlers a contribution needs, as the engine names the methods: `commandHandler.run`.
fn needs(contribution: &Contribution) -> Vec<&'static str> {
    match contribution {
        Contribution::Command(_) => vec!["commandHandler.run"],
        Contribution::ToolWindow(window) => match window.content {
            ContentKind::Tree => vec!["toolWindowHandler.treeChildren"],
            ContentKind::List => vec!["toolWindowHandler.listItems"],
            ContentKind::Text => vec!["toolWindowHandler.text"],
            ContentKind::Table(_) => vec!["toolWindowHandler.tableRows"],
            ContentKind::Form => vec!["toolWindowHandler.form"],
            ContentKind::Native(_) => Vec::new(),
        },
        Contribution::DocumentListener(_) => vec!["documentHandler.event"],
        Contribution::ProjectListener(_) => vec!["projectHandler.event"],
        Contribution::LanguageProvider(provider) => {
            let features = provider.features.iter();
            let methods = features.filter_map(|feature| match feature {
                Feature::CodeActions => Some("languageHandler.codeActions"),
                _ => None,
            });
            methods.collect()
        }
        Contribution::SearchSource(_) => vec!["searchHandler.search"],
        Contribution::PickList(_) => vec!["pickListHandler.items"],
        _ => Vec::new(),
    }
}

/// The handlers the contributions of a plugin need, as the recordings name them (`command-handler.run`): what the
/// gate of a port asks each to be called by a recording (AG-14, docs/decisions/0131).
pub(crate) fn needed(read: &ReadManifest) -> BTreeSet<String> {
    read.manifest
        .contributions
        .iter()
        .flat_map(needs)
        .map(recorded_name)
        .collect()
}

/// `commandHandler.run` as a recording names it: `command-handler.run`.
fn recorded_name(method: &str) -> String {
    let kebab = |part: &str| {
        let mut out = String::new();
        for character in part.chars() {
            if character.is_ascii_uppercase() {
                out.push('-');
                out.push(character.to_ascii_lowercase());
            } else {
                out.push(character);
            }
        }
        out
    };
    match method.split_once('.') {
        Some((object, function)) => format!("{}.{}", kebab(object), kebab(function)),
        None => kebab(method),
    }
}

/// The methods the contributions need that the code does not have, an error at the line of each contribution.
pub(crate) fn missing_handlers(read: &ReadManifest, methods: Vec<String>) -> Vec<ApiError> {
    let methods: BTreeSet<String> = methods.into_iter().collect();
    let mut missing = Vec::new();
    for contribution in &read.manifest.contributions {
        for method in needs(contribution) {
            if methods.contains(method) {
                continue;
            }
            let (object, function) = method.split_once('.').unwrap_or((method, ""));
            let error = ErrorCode::PluginMissingHandler.error(
                contribution_place(&read.manifest.id, contribution),
                format!("the default export of the entry module has no `{method}`"),
                format!("`{object}: {{ {function}(…) {{ … }} }}` in the object the entry module exports by default"),
                format!("add `{method}` to the default export, or remove the contribution"),
            );
            missing.push(read.locate(error));
        }
    }
    missing
}

/// What a plugin contributes that hears about files — a listener of documents, a listener of the changes of the
/// files of the project, a language provider — while it asks to read no file: the core tells a plugin only about
/// the files it may read (PL-14), so these would hear nothing, and silently (AG-6, review B, finding 11). One
/// problem a contribution, at its line of `plugin.toml`.
pub(crate) fn unheard(read: &ReadManifest) -> Vec<ApiError> {
    let permissions = read.manifest.permissions.as_ref();
    if permissions.is_some_and(|permissions| !permissions.files.read.is_empty()) {
        return Vec::new();
    }
    let hears = |contribution: &Contribution| match contribution {
        Contribution::DocumentListener(_) | Contribution::LanguageProvider(_) => true,
        Contribution::ProjectListener(listener) => listener.file_changes,
        _ => false,
    };
    let contributions = read
        .manifest
        .contributions
        .iter()
        .filter(|contribution| hears(contribution));
    contributions
        .map(|contribution| {
            read.locate(ApiError::new(
                "plugin.reads-no-files",
                contribution_place(&read.manifest.id, contribution),
                "the plugin asks to read no file, so it hears about none: the core tells a plugin only about the \
                 files it may read",
                "`[permissions] files = { read = [\"project\"] }` in a plugin that listens to files",
                "ask for the files the plugin listens to in `[permissions]`, or remove the contribution",
            ))
        })
        .collect()
}

/// The languages of `activation`.
pub(crate) fn languages(manifest: &Manifest) -> BTreeSet<String> {
    let code = manifest.activation.iter();
    let languages = code.filter_map(|event| match event {
        webcyclone_core::api::manifest::ActivationEvent::Language(language) => {
            Some(language.clone())
        }
        webcyclone_core::api::manifest::ActivationEvent::ProjectFile(_) => None,
    });
    languages.collect()
}

/// The files of `activation`.
pub(crate) fn project_files(manifest: &Manifest) -> Vec<String> {
    let code = manifest.activation.iter();
    let files = code.filter_map(|event| match event {
        webcyclone_core::api::manifest::ActivationEvent::ProjectFile(file) => Some(file.clone()),
        webcyclone_core::api::manifest::ActivationEvent::Language(_) => None,
    });
    files.collect()
}

/// The id of the built-in plugin of the host that listens to the documents for the languages of `activation`.
pub const ACTIVATION_PLUGIN: &str = "plugin-activation";

/// Gets the language of a document that opened; nothing when the events were lost.
pub(crate) type Opened = Arc<dyn Fn(Option<&str>) + Send + Sync>;

/// Its texts (QA-4).
const STRINGS: &str = include_str!("../../strings/en.toml");

/// Listens to the documents of the languages that wake plugins, with a built-in plugin of the host: registered
/// when the first plugin needs it, with one listener for the languages of all of them.
pub(crate) struct LanguageWatch {
    registry: Registry,
    opened: Opened,
    state: Mutex<WatchState>,
}

#[derive(Default)]
struct WatchState {
    registered: bool,
    /// The languages and the listener for them.
    listening: Option<(BTreeSet<String>, ContributionId)>,
}

impl LanguageWatch {
    /// `opened` gets the language of each document that opens, and nothing when the events were lost: then the
    /// open documents are looked at again.
    pub(crate) fn new(registry: Registry, opened: Opened) -> Self {
        Self {
            registry,
            opened,
            state: Mutex::default(),
        }
    }

    /// Listens to these languages from now on, to none when it is empty.
    pub(crate) fn listen(self: &Arc<Self>, languages: BTreeSet<String>) -> Result<(), ApiError> {
        let mut state = lock(&self.state);
        if state.listening.as_ref().map(|(known, _)| known) == Some(&languages)
            || (state.listening.is_none() && languages.is_empty())
        {
            return Ok(());
        }
        if let Some((_, listener)) = state.listening.take() {
            let _ = self.registry.withdraw(listener);
        }
        if languages.is_empty() {
            return Ok(());
        }
        if !state.registered {
            let plugin = Plugin {
                manifest: Manifest {
                    id: ACTIVATION_PLUGIN.into(),
                    name_key: "name".into(),
                    version: VERSION.into(),
                    api_version: VERSION.into(),
                    contributions: Vec::new(),
                    strings: vec![StringResource {
                        locale: "en".into(),
                        toml: STRINGS.into(),
                    }],
                    implementation: None,
                    main: None,
                    activation: Vec::new(),
                    permissions: None,
                },
                handlers: Handlers {
                    document_handler: Some(Arc::new(Listener(self.opened.clone()))),
                    ..Handlers::default()
                },
            };
            self.registry.register(plugin, TrustLevel::BuiltIn)?;
            state.registered = true;
        }
        let listener = DocumentListener {
            languages: languages.iter().cloned().collect(),
            selections: false,
        };
        let id = self.registry.contribute(ACTIVATION_PLUGIN, listener)?;
        state.listening = Some((languages, id));
        Ok(())
    }

    /// The plugin goes with the project.
    pub(crate) fn close(&self) {
        let mut state = lock(&self.state);
        if std::mem::take(&mut state.registered) {
            let _ = self.registry.unregister(ACTIVATION_PLUGIN);
        }
        state.listening = None;
    }
}

struct Listener(Opened);

impl DocumentHandler for Listener {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        match &event {
            DocumentEvent::Opened(document) => (self.0)(Some(&document.language)),
            DocumentEvent::Lost => (self.0)(None),
            _ => {}
        }
        Box::pin(std::future::ready(Ok(())))
    }
}

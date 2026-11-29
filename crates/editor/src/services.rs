//! What the documents of a window work with.

use std::{
    cell::{Cell, RefCell},
    sync::Arc,
};

use gpui_kit::{App, Entity, EntityId, WeakEntity, WindowId};
use webcyclone_core::{
    Calls, ProjectPaths, SettingsStore,
    api::{documents::DocumentEvent, settings::Settings as _, values::Value},
    documents::{DocumentStore, editorconfig::EditorConfigs},
};
use webcyclone_ui::Messages;

use crate::{document::Document, plugin::AUTOSAVE};

pub(crate) struct Services {
    /// The window of the project: its commands are its own (UI-8).
    pub window: WindowId,
    pub store: DocumentStore,
    pub calls: Calls,
    pub paths: Arc<ProjectPaths>,
    pub settings: SettingsStore,
    pub messages: Messages,
    pub editorconfigs: Arc<EditorConfigs>,
    /// Where the user was (NAV-7).
    pub navigation: crate::history::Navigation,
    /// The services of the language of the project, if the application connected them.
    pub language: Option<Arc<crate::language::Shared>>,
    /// The document of the editor that has the focus or had it last.
    active: RefCell<Option<WeakEntity<Document>>>,
    /// Counts the changes of the documents: what a provider said about one may be other now (NAV-8).
    generation: Cell<u64>,
}

impl Services {
    pub(crate) fn new(
        window: WindowId,
        store: DocumentStore,
        calls: Calls,
        paths: Arc<ProjectPaths>,
        settings: SettingsStore,
        messages: Messages,
        editorconfigs: Arc<EditorConfigs>,
    ) -> Self {
        Self {
            window,
            store,
            calls,
            paths,
            settings,
            messages,
            editorconfigs,
            navigation: crate::history::Navigation::default(),
            language: None,
            active: RefCell::default(),
            generation: Cell::default(),
        }
    }

    /// With the services of the language of the project.
    pub(crate) fn with_language(self, language: Option<Arc<crate::language::Shared>>) -> Self {
        Self { language, ..self }
    }

    /// Tells the plugins that listen to documents of the language, after the snapshot is there.
    pub(crate) fn tell(&self, language: &str, event: DocumentEvent) {
        if !matches!(
            event,
            DocumentEvent::Saved(_) | DocumentEvent::IndentationChanged(_)
        ) {
            self.generation.set(self.generation.get() + 1);
        }
        self.navigation.heard(&event);
        self.calls.document_event(language, event);
    }

    /// How many times the documents changed, were opened or closed.
    pub(crate) fn generation(&self) -> u64 {
        self.generation.get()
    }

    pub(crate) fn set_active(&self, document: WeakEntity<Document>) {
        *self.active.borrow_mut() = Some(document);
    }

    pub(crate) fn is_active(&self, document: EntityId) -> bool {
        let active = self.active.borrow();
        active
            .as_ref()
            .is_some_and(|active| active.entity_id() == document)
    }

    pub(crate) fn active(&self) -> Option<Entity<Document>> {
        self.active.borrow().as_ref()?.upgrade()
    }

    /// Whether the documents are saved by themselves (ED-5).
    pub(crate) fn autosaves(&self, _: &App) -> bool {
        let value = self.settings.get(AUTOSAVE.into());
        !matches!(value, Ok(Value::Boolean(false)))
    }
}

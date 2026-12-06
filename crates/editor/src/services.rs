//! What the documents of a window work with.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    sync::Arc,
};

use gpui_kit::{App, Entity, EntityId, WeakEntity, WindowId};
use webcyclone_core::{
    Calls, DecorationsStore, ProjectPaths, SettingsStore, VcsStore,
    api::{
        documents::{ActiveEditor, DocumentEvent},
        errors::ApiError,
        settings::Settings as _,
        values::Value,
    },
    documents::{DocumentStore, editorconfig::EditorConfigs},
    writes::Failure,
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
    /// The statuses and the bases of version control, if the application connected them.
    pub vcs: Option<VcsStore>,
    /// What plugins mark in the text, if the application connected it (PL-8).
    pub decorations: Option<DecorationsStore>,
    /// The grammars of the languages of plugins, if the application connected them (PL-11).
    pub grammars: Option<Arc<dyn crate::plugin_grammar::Grammars>>,
    /// Who hears of the files saved, if the application connected it.
    pub saves: Option<crate::plugin::SavedFile>,
    /// The document of the editor that has the focus or had it last.
    active: RefCell<Option<WeakEntity<Document>>>,
    /// Counts the changes of the documents: what a provider said about one may be other now (NAV-8).
    generation: Cell<u64>,
    /// The documents whose last write failed, and why: the user is told once for each reason, not for each
    /// try (docs/decisions/0047).
    unwritten: RefCell<HashMap<EntityId, Failure>>,
    /// Where the plugins heard the user was last (PL-6).
    told_selection: RefCell<Option<ActiveEditor>>,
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
            vcs: None,
            decorations: None,
            grammars: None,
            saves: None,
            active: RefCell::default(),
            generation: Cell::default(),
            unwritten: RefCell::default(),
            told_selection: RefCell::default(),
        }
    }

    /// With the services of the language of the project.
    pub(crate) fn with_language(self, language: Option<Arc<crate::language::Shared>>) -> Self {
        Self { language, ..self }
    }

    /// With the store of version control of the project.
    pub(crate) fn with_vcs(self, vcs: Option<VcsStore>) -> Self {
        Self { vcs, ..self }
    }

    /// With the store of the decorations of plugins.
    pub(crate) fn with_decorations(self, decorations: Option<DecorationsStore>) -> Self {
        Self {
            decorations,
            ..self
        }
    }

    /// With the grammars of the languages of plugins.
    pub(crate) fn with_grammars(
        self,
        grammars: Option<Arc<dyn crate::plugin_grammar::Grammars>>,
    ) -> Self {
        Self { grammars, ..self }
    }

    /// With who hears of the files saved.
    pub(crate) fn with_saves(self, saves: Option<crate::plugin::SavedFile>) -> Self {
        Self { saves, ..self }
    }

    /// Tells the plugins that listen to documents of the language, after the snapshot is there.
    pub(crate) fn tell(&self, language: &str, event: DocumentEvent) {
        // Where the user is changes no text: what a provider said about one stays right.
        if !matches!(
            event,
            DocumentEvent::Saved(_)
                | DocumentEvent::IndentationChanged(_)
                | DocumentEvent::SelectionChanged(_)
        ) {
            self.generation.set(self.generation.get() + 1);
        }
        self.navigation.heard(&event);
        if let Some(decorations) = &self.decorations {
            decorations.heard(&event);
        }
        self.calls.document_event(language, event);
    }

    /// The caret or the selection of the active editor moved, or another editor is the active one: the
    /// listeners with `selections` hear it (PL-6). Not when the place is the one they heard last, whatever
    /// the version: a change of the text elsewhere moves nothing.
    pub(crate) fn tell_selection(&self, language: &str, active: ActiveEditor) {
        {
            let mut told = self.told_selection.borrow_mut();
            let is_same = told.as_ref().is_some_and(|told| {
                told.path == active.path
                    && told.selection == active.selection
                    && told.caret == active.caret
            });
            if is_same {
                return;
            }
            *told = Some(active.clone());
        }
        self.tell(language, DocumentEvent::SelectionChanged(active));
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

    /// The write of a document failed. A card says it when no other document of the window is unwritten
    /// for the same reason; the bar of the document says it until it is written. A refusal of the process
    /// has the message of the window instead (`webcyclone_ui::follow_write_refusal`): cards lie on top of
    /// each other, and a new one would hide it.
    pub(crate) fn unwritten(&self, document: EntityId, failure: Failure, error: ApiError) {
        let mut unwritten = self.unwritten.borrow_mut();
        let is_new = !unwritten.values().any(|known| *known == failure);
        unwritten.insert(document, failure);
        // While the process is refused the message of the window says it, and no card hides it.
        let refused = failure == Failure::RefusedToProcess || webcyclone_core::writes::is_refused();
        if is_new && !refused {
            self.messages.command_failed(error);
        }
    }

    /// The document is written, or has nothing to write, or is closed.
    pub(crate) fn written(&self, document: EntityId) {
        self.unwritten.borrow_mut().remove(&document);
    }

    /// Whether the documents are saved by themselves (ED-5).
    pub(crate) fn autosaves(&self, _: &App) -> bool {
        let value = self.settings.get(AUTOSAVE.into());
        !matches!(value, Ok(Value::Boolean(false)))
    }
}

//! The grammars of the languages of plugins for the editor (PL-11, AR-1, AR-5, docs/decisions/0080): the editor
//! asks for a session of the grammar of a document ([`webcyclone_editor::Grammars`]), the host of plugins runs the
//! grammar in WASM (`webcyclone_plugin_host::grammar`). The editor does not know the host: the application joins
//! them, as it joins the clients of the language servers.

use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
};

use webcyclone_core::{
    ContributionId, Registry,
    api::{errors::ApiError, languages::Language},
};
use webcyclone_editor::{Colours, ColoursFuture, GrammarSession, Grammars, TextChange};
use webcyclone_plugin_host::grammar::{self, Grammar, GrammarEdit, GrammarHost, GrammarSpec, Tell};

use crate::language_servers::FolderOf;

/// The grammars of the languages of the plugins of one project, in the host of the process.
pub struct PluginGrammars {
    host: GrammarHost,
    registry: Registry,
    folders: FolderOf,
    tell: Tell,
    /// The grammar of each language of a plugin, of its contribution now: a plugin registered again with another
    /// grammar has another contribution, and its documents get the new grammar.
    grammars: Mutex<HashMap<(String, String), (ContributionId, Grammar)>>,
}

impl PluginGrammars {
    /// `folders`: where the folder of a plugin is; `tell`: shows an error of a grammar to the user.
    pub fn new(host: GrammarHost, registry: Registry, folders: FolderOf, tell: Tell) -> Self {
        Self {
            host,
            registry,
            folders,
            tell,
            grammars: Mutex::default(),
        }
    }

    /// The grammar of a language of a plugin as it is contributed now.
    fn grammar(
        &self,
        plugin: &str,
        contribution: ContributionId,
        language: &Language,
    ) -> Option<Grammar> {
        let files = language.grammar.clone()?;
        let mut grammars = self.grammars.lock().unwrap_or_else(PoisonError::into_inner);
        // The grammars of the contributions that are gone: their compiled modules go with their last documents.
        grammars.retain(|_, (id, _)| self.registry.get::<Language>(*id).is_some());
        let key = (plugin.to_owned(), language.id.clone());
        if let Some((id, grammar)) = grammars.get(&key)
            && *id == contribution
        {
            return Some(grammar.clone());
        }
        let folder = (self.folders)(plugin)?;
        let spec = GrammarSpec {
            plugin: plugin.to_owned(),
            language: language.id.clone(),
            folder,
            files,
        };
        let grammar = self.host.grammar(spec, self.tell.clone());
        grammars.insert(key, (contribution, grammar.clone()));
        Some(grammar)
    }
}

impl Grammars for PluginGrammars {
    fn open(
        &self,
        plugin: &str,
        contribution: ContributionId,
        language: &Language,
    ) -> Option<Box<dyn GrammarSession>> {
        let grammar = self.grammar(plugin, contribution, language)?;
        Some(Box::new(Session(grammar.open())))
    }
}

/// The session of the host for the editor.
struct Session(grammar::GrammarSession);

impl GrammarSession for Session {
    fn colour(&self, edits: Vec<TextChange>, text: String) -> ColoursFuture {
        let edits = edits
            .into_iter()
            .map(|edit| GrammarEdit {
                start_byte: edit.start_byte,
                old_end_byte: edit.old_end_byte,
                new_end_byte: edit.new_end_byte,
                start: edit.start,
                old_end: edit.old_end,
                new_end: edit.new_end,
            })
            .collect();
        let answer = self.0.colour(edits, text);
        Box::pin(async move {
            let colours = answer.recv().await.map_err(|_| {
                ApiError::new(
                    "grammar.failed",
                    "grammar",
                    "the instance of the grammar has ended",
                    "a grammar that answers",
                    "open the document again",
                )
            })??;
            Ok(Colours {
                captures: colours.captures,
                regions: colours.regions,
                lists: colours.lists,
                runs: colours.runs,
                folds: colours.folds,
            })
        })
    }
}

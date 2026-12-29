//! The grammars of the languages of plugins for the window (PL-11, AR-1, AR-5, docs/decisions/0080, 0215): the editor asks
//! for a session of the grammar of a text ([`webcyclone_ui::editor::grammars`]), the host of the third-party plugins runs
//! the grammar in WASM ([`webcyclone_plugin_host::grammar`]). The window does not know the host: here they meet, as the
//! clients of the language servers do.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
};

use webcyclone_core::{
    ContributionId, Registry,
    api::{BoxFuture, errors::ApiError, languages::Language},
};
use webcyclone_plugin_host::{
    grammar::{self, Grammar, GrammarEdit, GrammarHost, GrammarSpec, Tell},
    lifecycle::ProjectPlugins,
};
use webcyclone_ui::editor::grammars::{Colors, Grammars, Look, Session, Symbol, TextChange};

use crate::language_servers::FolderOf;

/// The grammars of the plugins of a project, in the host of the process.
pub(crate) struct PluginGrammars {
    host: GrammarHost,
    registry: Registry,
    /// The folder of a frozen plugin is the one of its snapshot (docs/decisions/0079).
    folders: FolderOf,
    tell: Tell,
    /// The grammar of each contribution there is: a plugin that is read again has another one, and its texts the new
    /// grammar. The texts of one contribution share its compiled module and what the person was told of it.
    grammars: Mutex<HashMap<ContributionId, Grammar>>,
}

impl PluginGrammars {
    /// `tell`: shows the person what is wrong with a grammar.
    pub(crate) fn new(plugins: &ProjectPlugins, registry: &Registry, tell: Tell) -> Self {
        Self {
            host: plugins.grammars().clone(),
            registry: registry.clone(),
            folders: plugins.folders(),
            tell,
            grammars: Mutex::default(),
        }
    }

    fn grammar(&self, plugin: &str, of: ContributionId, language: &Language) -> Option<Grammar> {
        let files = language.grammar.clone()?;
        let mut grammars = self.grammars.lock().unwrap_or_else(PoisonError::into_inner);
        // The module of a contribution that is gone goes with its last text.
        grammars.retain(|known, _| self.registry.get::<Language>(*known).is_some());
        if let Some(grammar) = grammars.get(&of) {
            return Some(grammar.clone());
        }
        let spec = GrammarSpec {
            plugin: plugin.to_owned(),
            language: language.id.clone(),
            folder: (self.folders)(plugin)?,
            files,
        };
        let grammar = self.host.grammar(spec, self.tell.clone());
        grammars.insert(of, grammar.clone());
        Some(grammar)
    }
}

impl Grammars for PluginGrammars {
    fn open(
        &self,
        plugin: &str,
        contribution: ContributionId,
        language: &Language,
    ) -> Option<Arc<dyn Session>> {
        let grammar = self.grammar(plugin, contribution, language)?;
        Some(Arc::new(OfAText(grammar.open())))
    }
}

/// The session of the host for one text.
struct OfAText(grammar::GrammarSession);

impl Session for OfAText {
    fn color(
        &self,
        edits: Vec<TextChange>,
        text: String,
    ) -> BoxFuture<'static, Result<Colors, ApiError>> {
        let edits = edits.into_iter().map(|edit| GrammarEdit {
            start_byte: edit.start_byte,
            old_end_byte: edit.old_end_byte,
            new_end_byte: edit.new_end_byte,
            start: edit.start,
            old_end: edit.old_end,
            new_end: edit.new_end,
        });
        let answer = self.0.colour(edits.collect(), text);
        Box::pin(async move {
            let colours = answer.recv().await.map_err(ended)??;
            Ok(Colors {
                captures: colours.captures,
                regions: colours.regions,
                lists: colours.lists,
                runs: colours.runs,
                folds: colours.folds,
            })
        })
    }

    fn looks(&self) -> bool {
        self.0.looks()
    }

    fn look(&self) -> BoxFuture<'static, Result<Look, ApiError>> {
        let answer = self.0.look();
        Box::pin(async move {
            let look = answer.recv().await.map_err(ended)??;
            let symbols = look.symbols.unwrap_or_default().into_iter();
            let pieces = look.pieces.unwrap_or_default().into_iter();
            Ok(Look {
                symbols: symbols
                    .map(|one| Symbol {
                        kind: one.kind,
                        range: one.range,
                        name: one.name,
                    })
                    .collect(),
                pieces: pieces.map(|one| (one.range, one.language)).collect(),
            })
        })
    }
}

fn ended(_: async_channel::RecvError) -> ApiError {
    ApiError::new(
        "grammar.failed",
        "grammar",
        "the instance of the grammar has ended",
        "a grammar that answers",
        "open the file again",
    )
}

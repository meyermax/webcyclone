//! The language of a document: a built-in one of the contract (`documents.wit`) or one that a plugin
//! contributes (PL-11, docs/decisions/0077).
//!
//! Which language a file is in says the registry (`Registry::language_of`): the built-in languages first,
//! then the ones of plugins. A language of a plugin has a name of its own in gpui-kit, `plugin-<id>`, so that
//! its brackets and the pairs that close themselves are its own (`set_language_config` is one for the whole
//! application and goes by that name) and no grammar of gpui-kit with the same name or alias colours it: the
//! grammar of the plugin colours it, in the host of plugins (`plugin_grammar`, docs/decisions/0080). The
//! comments of Comment with Line Comment and Block Comment are the ones of the contribution.

use std::{ops::Range, rc::Rc, sync::Arc};

use gpui_kit::{
    App, Context, HighlightStyle, SharedString, Window,
    component::{
        highlighter::{GrammarConfig, LanguageRegistry},
        input::{
            AutoClosingPair, BracketPair, EditorState, FoldRange, HighlightStyleResolver,
            InputEdit, InputHighlighter, InputHighlighterFactory, LanguageProvider, Rope,
            SyntaxContext, language_config::LanguageConfig, set_language_config,
        },
    },
};
use webcyclone_core::{
    ContributionId, LANGUAGES, Registry,
    api::languages::{Delimiters, Language},
};

use crate::{
    grammars,
    lines::Comments,
    plugin_grammar::{Grammars, PluginHighlighter},
};

/// What the name of a language of a plugin starts with in gpui-kit.
pub const PLUGIN_LANGUAGE_PREFIX: &str = "plugin-";

/// What a document knows of its language.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DocumentLanguage {
    /// Of the contract: `typescript`, `plaintext`, `toml`.
    pub id: SharedString,
    /// The name in gpui-kit: the grammar of a built-in language, `plugin-<id>` for one of a plugin.
    pub editor: SharedString,
    /// The contribution of a language of a plugin, as it was when the document got it.
    plugin: Option<Language>,
    /// Who contributed it and the id the registry gave the contribution: a plugin registered again, with a new
    /// grammar, is another contribution.
    owner: Option<(String, ContributionId)>,
}

impl DocumentLanguage {
    /// The language of a file by its name, as the registry says it now.
    pub(crate) fn of(name: &str, registry: &Registry) -> Self {
        let id = registry.language_of(name);
        let plugin = match LANGUAGES.contains(&id.as_str()) {
            true => None,
            false => registry.find::<Language>(&id).map(|entry| {
                let owner = (entry.plugin.as_str().to_owned(), entry.id);
                (entry.value.clone(), owner)
            }),
        };
        match plugin {
            Some((language, owner)) => Self {
                editor: editor_name(&language.id),
                id: id.into(),
                plugin: Some(language),
                owner: Some(owner),
            },
            // A language of a plugin that went meanwhile is plain text.
            None if !LANGUAGES.contains(&id.as_str()) => Self::built_in("plaintext"),
            None => Self::built_in(&id),
        }
    }

    fn built_in(id: &str) -> Self {
        Self {
            id: SharedString::from(id.to_owned()),
            editor: grammars::grammar_of(id).into(),
            plugin: None,
            owner: None,
        }
    }

    /// How comments are written in it.
    pub(crate) fn comments(&self) -> Comments<'_> {
        match &self.plugin {
            None => crate::lines::comments_of(&self.id),
            Some(language) => Comments {
                line: language.comment.as_deref(),
                block: language
                    .block_comment
                    .as_ref()
                    .map(|Delimiters { open, close }| (open.as_str(), close.as_str())),
            },
        }
    }

    /// Whether a plugin contributes it.
    pub(crate) fn is_of_plugin(&self) -> bool {
        self.plugin.is_some()
    }

    /// Tells gpui-kit what it needs to know before an editor shows a text in a language of a plugin: the name,
    /// without a grammar, and the brackets and pairs of the contribution. Nothing for a built-in language.
    pub(crate) fn configure(&self, cx: &mut App) {
        let Some(language) = &self.plugin else {
            return;
        };
        let registry = LanguageRegistry::singleton();
        if registry.language(&self.editor).is_none() {
            // Without a parser: the highlighter of such a language never parses and colours nothing.
            registry.register(&self.editor, &GrammarConfig::plain(self.editor.clone()));
        }
        set_language_config(self.editor.clone(), config_of(language), cx);
    }
}

/// The highlighter of a document in `language`: the one of the grammar of the plugin when the language has a
/// grammar and the application connected the grammars (docs/decisions/0080), else [`Uncoloured`]. A name that is
/// not of a plugin gets none, as plain text has none: an editor gets this factory only when its document is in a
/// language of a plugin, and a document that is renamed from it to a built-in language with a grammar is
/// coloured when it is opened again (docs/decisions/0077). Every highlighter it makes is a new session of the
/// grammar: the one before goes with its highlighter.
pub(crate) fn highlighter_factory(
    grammars: Option<Arc<dyn Grammars>>,
    language: &DocumentLanguage,
) -> InputHighlighterFactory {
    let grammar = match (&language.plugin, &language.owner) {
        (Some(contribution), Some(owner)) if contribution.grammar.is_some() => {
            Some((contribution.clone(), owner.clone()))
        }
        _ => None,
    };
    let ours = language.editor.clone();
    Rc::new(move |name| {
        if !name.starts_with(PLUGIN_LANGUAGE_PREFIX) {
            return None;
        }
        let name = SharedString::from(name.to_owned());
        let session = match (&grammars, &grammar) {
            (Some(grammars), Some((language, (plugin, contribution)))) if name == ours => {
                grammars.open(plugin, *contribution, language)
            }
            _ => None,
        };
        Some(match session {
            Some(session) => {
                Box::new(PluginHighlighter::new(name, session)) as Box<dyn InputHighlighter>
            }
            None => Box::new(Uncoloured(name)),
        })
    })
}

/// The highlighter of a language of a plugin without a grammar: no colours, no folds. It is there because
/// gpui-kit draws the diagnostics of a text only over a highlighter (`gpui-base`, `input/base/element.rs`):
/// without one the problems of the server would be in Problems and not in the text.
struct Uncoloured(SharedString);

impl InputHighlighter for Uncoloured {
    fn language(&self) -> SharedString {
        self.0.clone()
    }

    fn update(
        &mut self,
        _: Option<InputEdit>,
        _: &Rope,
        _: bool,
        _: &mut Window,
        _: &mut Context<EditorState>,
    ) {
    }

    fn styles(
        &self,
        range: &Range<usize>,
        _: &dyn HighlightStyleResolver,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        vec![(range.clone(), HighlightStyle::default())]
    }

    fn fold_ranges(&self, _: &Rope) -> Vec<FoldRange> {
        Vec::new()
    }
}

/// The name of a language of a plugin in gpui-kit.
pub(crate) fn editor_name(id: &str) -> SharedString {
    format!("{PLUGIN_LANGUAGE_PREFIX}{id}").into()
}

/// The defaults of gpui-kit with the brackets and the pairs of the contribution: an empty list is none.
fn config_of(language: &Language) -> LanguageConfig {
    let brackets = language
        .brackets
        .iter()
        .map(|Delimiters { open, close }| BracketPair::new(open.clone(), close.clone()));
    let pairs = language
        .auto_closing
        .iter()
        .map(|Delimiters { open, close }| {
            AutoClosingPair::new(open.clone(), close.clone())
                .not_in([SyntaxContext::String, SyntaxContext::Comment])
        });
    default_config()
        .brackets(brackets)
        .auto_closing_pairs(pairs)
}

/// What gpui-kit takes for a language it knows nothing of.
fn default_config() -> LanguageConfig {
    struct Unknown;
    impl LanguageProvider for Unknown {}
    (*Unknown.config("")).clone()
}

#[cfg(test)]
mod tests {
    use webcyclone_core::{TrustLevel, testing};

    use super::*;

    fn toml() -> Language {
        Language {
            comment: Some("#".into()),
            block_comment: None,
            brackets: vec![Delimiters {
                open: "[".into(),
                close: "]".into(),
            }],
            auto_closing: vec![Delimiters {
                open: "\"".into(),
                close: "\"".into(),
            }],
            extensions: vec!["toml".into()],
            file_names: vec!["Cargo.lock".into()],
            ..testing::language("toml")
        }
    }

    /// PL-11: a file is in a language of a plugin by its extension or its whole name, with the comments of
    /// the contribution and a name of its own in gpui-kit; without the plugin it is plain text again.
    #[test]
    fn pl11_a_document_is_in_the_language_of_a_plugin() {
        let registry = Registry::new();
        let plugin = testing::plugin("acme.toml", vec![toml().into()]);
        let none = DocumentLanguage::of("Cargo.toml", &registry);
        assert_eq!(none.id, "plaintext");
        assert_eq!(none.editor, "text");
        assert!(none.plugin.is_none());
        registry.register(plugin, TrustLevel::ThirdParty).unwrap();

        for name in ["Cargo.toml", "crates/a/Cargo.lock", "UPPER.TOML"] {
            let language = DocumentLanguage::of(name, &registry);
            assert_eq!(language.id, "toml", "{name}");
            assert_eq!(language.editor, "plugin-toml", "{name}");
            assert!(language.plugin.is_some());
            assert_eq!(
                language.comments(),
                Comments {
                    line: Some("#"),
                    block: None
                }
            );
        }
        let typescript = DocumentLanguage::of("a.ts", &registry);
        assert_eq!(typescript.id, "typescript");
        assert_eq!(typescript.editor, "typescript");
        assert_eq!(
            typescript.comments(),
            crate::lines::comments_of("typescript")
        );

        registry.unregister("acme.toml").unwrap();
        assert_eq!(
            DocumentLanguage::of("Cargo.toml", &registry).id,
            "plaintext"
        );
    }

    /// PL-11: the brackets and the pairs of the contribution replace the ones of gpui-kit; none is none.
    #[test]
    fn pl11_the_brackets_and_the_pairs_are_the_ones_of_the_contribution() {
        let config = config_of(&toml());
        let brackets: Vec<_> = config
            .brackets
            .iter()
            .map(|pair| pair.open.clone())
            .collect();
        assert_eq!(brackets, ["["]);
        let pairs = config.auto_closing_pairs.unwrap();
        let pairs: Vec<_> = pairs
            .iter()
            .map(|pair| (pair.open.clone(), pair.close.clone()))
            .collect();
        assert_eq!(pairs, [("\"".into(), "\"".into())]);

        let without = Language {
            brackets: Vec::new(),
            auto_closing: Vec::new(),
            ..toml()
        };
        let config = config_of(&without);
        assert!(config.brackets.is_empty());
        assert_eq!(config.auto_closing_pairs, Some(Vec::new()));
    }
}

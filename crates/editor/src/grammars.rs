//! The grammars that highlight the languages of documents (ED-1, docs/decisions/0029).
//!
//! Which language a file is written in says `webcyclone_core::language_of`, the one place for it; here is
//! only which grammar of gpui-kit reads that language. Three of them are registered over the bundled ones,
//! as `prototype/stage0/src/syntax_ext.rs` and `prototype/stage2/src/scss.rs` found out:
//!
//! - `tsx` ships with the query of TypeScript that is meant to be layered over the one of JavaScript:
//!   keywords, strings, numbers, comments and JSX stay without colour. The query of `typescript` with
//!   rules for JSX replaces it.
//! - `javascript` reads JSX and has no rules for its tags.
//! - `scss` is an alias of CSS. `tree-sitter-scss-modern` 0.2.0 reads Sass with its maps (variant B1 of
//!   `docs/plans/stage-2/report-step-1-probes.md`).

use std::sync::Once;

use gpui_kit::component::highlighter::{GrammarConfig, LanguageRegistry};

/// The grammar of gpui-kit for a language of the contract (`documents.wit`).
pub(crate) fn grammar_of(language: &str) -> &'static str {
    match language {
        "typescript" => "typescript",
        "typescriptreact" => TSX,
        // The grammar of JavaScript reads JSX; the rules of its tags are added to it.
        "javascript" | "javascriptreact" => JAVASCRIPT,
        "json" | "jsonc" => "json",
        "css" => "css",
        "scss" => SCSS,
        "html" => "html",
        "markdown" => "markdown",
        _ => "text",
    }
}

const TSX: &str = "tsx";
const JAVASCRIPT: &str = "javascript";
const SCSS: &str = "scss";

/// Registers the grammars once, before the first editor reads them. The registry of gpui-kit is one for
/// the whole process.
pub(crate) fn register() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let missing = register_in(LanguageRegistry::singleton());
        // A defect of the build: a feature of gpui-kit is missing in the manifest.
        debug_assert!(missing.is_empty(), "no bundled grammar for {missing:?}");
    });
}

/// The rules of JSX for the grammars of JavaScript and TSX. They come last in the query, so they win over
/// the generic rules of identifiers.
const JSX_HIGHLIGHTS: &str = r#"
(jsx_opening_element name: (identifier) @tag)
(jsx_closing_element name: (identifier) @tag)
(jsx_self_closing_element name: (identifier) @tag)
(jsx_opening_element name: (member_expression) @tag)
(jsx_closing_element name: (member_expression) @tag)
(jsx_self_closing_element name: (member_expression) @tag)
(jsx_opening_element name: (member_expression object: (identifier) @tag))
(jsx_closing_element name: (member_expression object: (identifier) @tag))
(jsx_self_closing_element name: (member_expression object: (identifier) @tag))
(jsx_opening_element name: (member_expression property: (property_identifier) @tag))
(jsx_closing_element name: (member_expression property: (property_identifier) @tag))
(jsx_self_closing_element name: (member_expression property: (property_identifier) @tag))
(jsx_attribute (property_identifier) @attribute)
"#;

/// Rules on top of those of the grammar of SCSS: the variable that a declaration defines, the placeholder,
/// the key of a map, the braces of an interpolation.
const SCSS_HIGHLIGHTS: &str = r##"
((property_name) @variable (#match? @variable "^\\$"))
(placeholder "%" @type)
(placeholder (identifier) @type)
(map_pair key: (plain_value) @property)
(interpolation ["#{" "}"] @punctuation.special)
"##;

/// A whole argument as a parameter: a number in it would be one too. The highlighter gives a range the
/// first capture when several have exactly this range, and the one of a node comes before those of what is
/// in it, so a rule of ours cannot win over it.
const SCSS_ARGUMENT: &str = "(argument) @variable.parameter";

/// The query of SCSS: the one of the grammar has the rules of CSS too. Ours come first: of two rules for
/// one node the first one wins.
fn scss_highlights() -> String {
    let grammar = tree_sitter_scss_modern::HIGHLIGHTS_QUERY.replace(SCSS_ARGUMENT, "");
    format!("{SCSS_HIGHLIGHTS}\n{grammar}")
}

/// Registers the three grammars in `registry`. Returns the names of the bundled grammars that are missing.
fn register_in(registry: &LanguageRegistry) -> Vec<&'static str> {
    let mut missing = Vec::new();

    let scss = GrammarConfig::new(
        SCSS,
        tree_sitter_scss_modern::LANGUAGE.into(),
        Vec::new(),
        &scss_highlights(),
        "",
        "",
    );
    registry.register(SCSS, &scss);

    match (registry.language("typescript"), registry.language(TSX)) {
        (Some(typescript), Some(mut tsx)) => {
            tsx.name = TSX.into();
            tsx.highlights = format!("{}\n{JSX_HIGHLIGHTS}", typescript.highlights).into();
            tsx.injections = typescript.injections;
            tsx.injection_languages = typescript.injection_languages;
            registry.register(TSX, &tsx);
        }
        _ => missing.push(TSX),
    }

    match registry.language(JAVASCRIPT) {
        // Registered once: a second time would add the rules again.
        Some(mut javascript) if !javascript.highlights.contains(JSX_HIGHLIGHTS) => {
            javascript.highlights = format!("{}\n{JSX_HIGHLIGHTS}", javascript.highlights).into();
            registry.register(JAVASCRIPT, &javascript);
        }
        Some(_) => {}
        None => missing.push(JAVASCRIPT),
    }

    missing
}

#[cfg(test)]
mod tests {
    use webcyclone_core::{LANGUAGES, language_of};

    use super::*;

    /// ED-1: every language of the contract has its grammar, by the name of the file.
    #[test]
    fn ed1_the_grammar_follows_from_the_language_of_the_file() {
        for (path, grammar) in [
            ("src/app.ts", "typescript"),
            ("src/App.tsx", "tsx"),
            ("index.js", "javascript"),
            ("Button.jsx", "javascript"),
            ("package.json", "json"),
            ("tsconfig.json", "json"),
            ("styles/main.css", "css"),
            ("styles/theme.scss", "scss"),
            ("public/index.html", "html"),
            ("README.md", "markdown"),
            ("LEGACY.TS", "typescript"),
            ("Makefile", "text"),
            ("photo.png", "text"),
        ] {
            assert_eq!(grammar_of(language_of(path)), grammar, "{path}");
        }
        register();
        let registry = LanguageRegistry::singleton();
        for language in LANGUAGES {
            let grammar = grammar_of(language);
            let config = registry.language(grammar);
            let config = config.unwrap_or_else(|| panic!("{language}: no grammar {grammar}"));
            assert_eq!(config.has_grammar(), grammar != "text", "{language}");
        }
    }

    /// ED-1: the grammars of gpui-kit that the three registrations take are there, and a second
    /// registration does not add the rules again.
    #[test]
    fn ed1_the_grammars_are_registered_once() {
        register();
        let registry = LanguageRegistry::singleton();
        assert_eq!(register_in(registry), [""; 0]);
        let javascript = registry.language(JAVASCRIPT).unwrap();
        assert_eq!(javascript.highlights.matches(JSX_HIGHLIGHTS).count(), 1);
        let tsx = registry.language(TSX).unwrap();
        assert!(tsx.highlights.contains(JSX_HIGHLIGHTS));
        assert!(!tsx.injection_languages.is_empty());
        let scss = registry.language(SCSS).unwrap();
        assert!(!scss.highlights.contains(SCSS_ARGUMENT));
        assert!(scss.highlights.contains("map_pair"));
    }
}

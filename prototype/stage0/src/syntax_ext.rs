//! Grammar registrations on top of gpui-component 0.11.0 (ED-1).
//!
//! Step 5 of stage 0 found three gaps in the bundled highlighting. All three
//! close from outside through `LanguageRegistry`, without a fork:
//!
//! - `scss` is an alias of the CSS grammar: `$variables`, `//` comments,
//!   `@mixin` and `@each` are parse errors. tree-sitter-scss replaces it.
//! - `tsx` ships with the TypeScript-only query of tree-sitter-typescript,
//!   which is meant to be layered over a JavaScript query: keywords, strings,
//!   numbers and JSX stay unstyled. The `typescript` query replaces it.
//! - JSX inside `javascript` has no rules of its own: tags get no colour.
//!
//! The probes live in `editor_probe.rs` (tests `ed_1_*`).

use gpui_kit::component::highlighter::{GrammarConfig, LanguageRegistry};

/// JSX rules shared by the JavaScript and TSX grammars. They come last in the
/// query, so they win over the generic identifier rules.
const JSX_HIGHLIGHTS: &str = r#"
(jsx_opening_element name: (identifier) @tag)
(jsx_closing_element name: (identifier) @tag)
(jsx_self_closing_element name: (identifier) @tag)
(jsx_opening_element name: (member_expression) @tag)
(jsx_closing_element name: (member_expression) @tag)
(jsx_self_closing_element name: (member_expression) @tag)
(jsx_attribute (property_identifier) @attribute)
"#;

/// SCSS rules missing from the query shipped with tree-sitter-scss 1.0.0.
const SCSS_HIGHLIGHTS: &str = r#"
(placeholder) @type
[ "@if" "@else" "@import" ] @keyword
"#;

/// Registers the improved `scss`, `tsx` and `javascript` configurations.
///
/// Call once at startup, before the first editor is created. Returns the
/// names that could not be registered because a bundled language is missing.
pub fn register(registry: &LanguageRegistry) -> Vec<&'static str> {
    register_as(registry, "scss", "tsx", "javascript")
}

/// [`register`] under caller-chosen names, so tests can register the improved
/// configurations next to the bundled ones instead of over them.
pub(crate) fn register_as(
    registry: &LanguageRegistry,
    scss: &'static str,
    tsx: &'static str,
    javascript: &'static str,
) -> Vec<&'static str> {
    let mut missing = Vec::new();

    match registry.language("css") {
        Some(css) => {
            let highlights = format!(
                "{}\n{}\n{SCSS_HIGHLIGHTS}",
                css.highlights,
                tree_sitter_scss::HIGHLIGHTS_QUERY
            );
            let config = GrammarConfig::new(
                scss,
                tree_sitter_scss::language(),
                vec![],
                &highlights,
                "",
                "",
            );
            registry.register(scss, &config);
        }
        None => missing.push(scss),
    }

    match (registry.language("typescript"), registry.language("tsx")) {
        (Some(typescript), Some(mut config)) => {
            config.name = tsx.into();
            config.highlights = format!("{}\n{JSX_HIGHLIGHTS}", typescript.highlights).into();
            config.injections = typescript.injections;
            config.injection_languages = typescript.injection_languages;
            registry.register(tsx, &config);
        }
        _ => missing.push(tsx),
    }

    match registry.language("javascript") {
        Some(mut config) => {
            config.name = javascript.into();
            config.highlights = format!("{}\n{JSX_HIGHLIGHTS}", config.highlights).into();
            registry.register(javascript, &config);
        }
        None => missing.push(javascript),
    }

    missing
}

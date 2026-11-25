//! Probe C (ED-1): a grammar that reads the SCSS of real projects.
//!
//! `scss` of gpui-kit 0.11.0 is an alias of CSS, and tree-sitter-scss 1.0.0 does not know Sass maps. The
//! fork tree-sitter-scss-modern 0.2.0 does, it is on crates.io under MIT and loads into the tree-sitter
//! of gpui-component. What it still does not read is listed in the tests.

use gpui_kit::component::highlighter::{GrammarConfig, LanguageRegistry};

/// Rules on top of those of the grammar.
const HIGHLIGHTS: &str = r##"
(placeholder "%" @type)
(placeholder (identifier) @type)
(map_pair key: (plain_value) @property)
(interpolation ["#{" "}"] @punctuation.special)
"##;

/// A whole argument as a parameter: a number in it would be one. The highlighter of gpui-component 0.11.0
/// gives a range the first capture when several have exactly this range, and the one of a node comes
/// before those of what is in it, so a rule of ours cannot win.
const ARGUMENT: &str = "(argument) @variable.parameter";

/// The query of the grammar has the rules of CSS too.
pub fn highlights() -> String {
    let grammar = tree_sitter_scss_modern::HIGHLIGHTS_QUERY.replace(ARGUMENT, "");
    format!("{grammar}\n{HIGHLIGHTS}")
}

/// Makes `name` mean SCSS. Call it before the first editor is created.
pub fn register(registry: &LanguageRegistry, name: &'static str) {
    let language = tree_sitter_scss_modern::LANGUAGE.into();
    let config = GrammarConfig::new(name, language, Vec::new(), &highlights(), "", "");
    registry.register(name, &config);
}

#[cfg(test)]
mod tests;

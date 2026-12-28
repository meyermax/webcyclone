//! Which color a capture of a query of tree-sitter has (UI-5, UI-12, docs/decisions/0215): the names are the ones that the
//! queries of the published grammars use, and a name the list does not have is looked for without its last part, so
//! `keyword.control.import` is a keyword. The colors are the ones of the scheme of the person, as for every other language.

use rune_kit::syntax::Syntax;

use crate::editor::code::{CONSTANT, DOC_COMMENT, TAG};

/// The captures by the kind of the words they stand for.
const CAPTURES: [(Syntax, &[&str]); 16] = [
    (
        Syntax::Keyword,
        &[
            "keyword",
            "conditional",
            "repeat",
            "include",
            "import",
            "exception",
            "storageclass",
            "preproc",
            "define",
            "boolean",
            "constant.builtin",
            "variable.builtin",
            "type.builtin",
            "type.qualifier",
            // An escape in a string.
            "escape",
            "string.escape",
            "constant.character.escape",
            "character.special",
        ],
    ),
    (
        Syntax::String,
        &[
            "string",
            "character",
            "text.literal",
            "text.uri",
            "markup.raw",
            "markup.link.url",
        ],
    ),
    (Syntax::Number, &["number", "float", "constant.numeric"]),
    (CONSTANT, &["constant"]),
    (Syntax::Comment, &["comment"]),
    (
        DOC_COMMENT,
        &[
            "comment.documentation",
            "comment.doc",
            "comment.block.documentation",
        ],
    ),
    (Syntax::Function, &["function", "method", "constructor"]),
    (
        Syntax::Property,
        &["property", "field", "variable.member", "string.special.key"],
    ),
    (Syntax::Regex, &["string.regex", "string.regexp"]),
    (
        Syntax::Attribute,
        &["attribute", "tag.attribute", "decorator", "annotation"],
    ),
    (Syntax::Type, &["type"]),
    (Syntax::Punctuation, &["punctuation", "delimiter"]),
    (Syntax::Operator, &["operator"]),
    (
        Syntax::Variable,
        &["variable", "namespace", "module", "label", "embedded"],
    ),
    (Syntax::Parameter, &["variable.parameter", "parameter"]),
    (Syntax::Heading, &["text.title", "title", "markup.heading"]),
];
/// The names of tags, which have a color of their own in the languages with tags.
const TAGS: [&str; 1] = ["tag"];

/// The kind of the words of a capture, by its name without the `@`; `None`: the text has no color for it.
pub fn kind_of(capture: &str) -> Option<Syntax> {
    let mut name = capture;
    loop {
        if TAGS.contains(&name) {
            return Some(TAG);
        }
        let found = CAPTURES.iter().find(|(_, names)| names.contains(&name));
        if let Some((kind, _)) = found {
            return Some(*kind);
        }
        name = name.rsplit_once('.')?.0;
    }
}

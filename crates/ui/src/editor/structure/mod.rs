//! The structure of a code (stage E, station E5, docs/decisions/0180): what is inside of what. In `main` the trees of
//! tree-sitter said it; Rune gives the kinds of the tokens and no tree, so [`Structure::of`] reads the text itself, once
//! and without a state: brackets, strings, templates, comments, the elements of JSX and HTML ([`read`]). The statements of
//! a block, the elements of a list and the expressions in them are found when they are asked for ([`parts`], [`grow`]).
//!
//! What the commands ask:
//!
//! - [`Structure::pair_at`]: the bracket at the caret and its pair;
//! - [`Structure::block_around`]: the braces around the caret;
//! - [`Structure::grow`]: the smallest piece of the code that is larger than a selection and has it inside;
//! - [`Structure::levels`]: the statements or the elements around a place and the one it is in, the innermost first;
//! - [`Structure::context_at`], [`Structure::language_at`]: whether a place is code, a string or a comment, and of what
//!   language, a script in HTML too;
//! - [`Structure::scopes_around`]: the class, the method, the element a place is in;
//! - [`Structure::usages_at`]: where the name at the caret is read and written.
//!
//! Everything is a function of the text: a structure belongs to the text it was read from, and every question is asked
//! with that text. Places are bytes. A text that is being typed has brackets without a pair: they are no nodes, and the
//! ones around them still are.

mod grow;
mod names;
mod parts;
mod read;
pub mod rules;
mod scopes;

#[cfg(test)]
mod tests;

use std::ops::Range;

use crate::editor::data::markup::is_markup;

pub use names::{MOST, Usage, occurrences, word_at};
pub use parts::{Level, Part, Separated, Token, TokenKind};
pub(in crate::editor) use read::{Custom, custom};
pub use scopes::{Scope, ScopeKind};

/// What a node of the code is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// `{` to `}`: a block, an object, the members of a type.
    Braces,
    /// `[` to `]`.
    Brackets,
    /// `(` to `)`.
    Parentheses,
    /// Code in a template, `${` to `}`, or in an element, `{` to `}`.
    Hole,
    String,
    /// A string between backquotes; its [`Kind::Hole`]s are nodes of their own.
    Template,
    RegularExpression,
    LineComment,
    BlockComment,
    /// An element of JSX or HTML from its first `<` to its last `>`: its inside is between its tags.
    Element,
    /// The first tag of an element, or the only one: its inside is the attributes.
    Tag,
}

impl Kind {
    /// Whether the node is a pair of brackets.
    pub fn is_brackets(self) -> bool {
        matches!(
            self,
            Self::Braces | Self::Brackets | Self::Parentheses | Self::Hole
        )
    }

    pub fn is_comment(self) -> bool {
        matches!(self, Self::LineComment | Self::BlockComment)
    }
}

/// A part of the text with a beginning and an end of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Node {
    pub kind: Kind,
    start: u32,
    end: u32,
    /// How many bytes the beginning and the end take: the brackets, the quotes, the tags.
    open: u32,
    close: u32,
    /// The index of the node around it; [`NO_PARENT`] for none.
    parent: u32,
}

const NO_PARENT: u32 = u32::MAX;

impl Node {
    /// All of it.
    pub fn range(&self) -> Range<usize> {
        self.start as usize..self.end as usize
    }

    /// What is between its beginning and its end.
    pub fn inside(&self) -> Range<usize> {
        (self.start + self.open) as usize..(self.end - self.close) as usize
    }

    /// Its beginning, such as `{`.
    pub fn opening(&self) -> Range<usize> {
        self.start as usize..(self.start + self.open) as usize
    }

    /// Its end, such as `}`; empty when it has none, as a comment to the end of a line.
    pub fn closing(&self) -> Range<usize> {
        (self.end - self.close) as usize..self.end as usize
    }
}

/// How a text is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reading {
    Code(Code),
    Markup,
    /// A text without a structure of this kind: only its words, lines and paragraphs.
    Prose,
}

/// What a language with brackets has besides them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Code {
    /// Regular expressions, templates, imports, statements that end with their line.
    script: bool,
    elements: bool,
    line_comments: bool,
    /// Only values, as in JSON.
    data: bool,
}

const SCRIPT: Code = Code {
    script: true,
    elements: false,
    line_comments: true,
    data: false,
};
const SCRIPT_WITH_ELEMENTS: Code = Code {
    elements: true,
    ..SCRIPT
};
const STYLE: Code = Code {
    script: false,
    elements: false,
    line_comments: false,
    data: false,
};
const STYLE_WITH_LINE_COMMENTS: Code = Code {
    line_comments: true,
    ..STYLE
};
const DATA: Code = Code {
    data: true,
    ..STYLE_WITH_LINE_COMMENTS
};

impl Reading {
    /// Of a language of the contract, or of the files beside the code (`editor::data`).
    fn of(language: &str) -> Self {
        match language {
            "typescript" => Self::Code(SCRIPT),
            "typescriptreact" | "javascript" | "javascriptreact" => {
                Self::Code(SCRIPT_WITH_ELEMENTS)
            }
            "json" | "jsonc" => Self::Code(DATA),
            "scss" | "less" => Self::Code(STYLE_WITH_LINE_COMMENTS),
            "css" | "postcss" => Self::Code(STYLE),
            _ if is_markup(language) => Self::Markup,
            _ => Self::Prose,
        }
    }
}

/// What is written at a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    Code,
    /// In a string or in the text of a template.
    String,
    RegularExpression,
    LineComment,
    BlockComment,
    /// The text between the tags of elements, or a text without a structure.
    Text,
}

/// What is inside of what in a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Structure {
    reading: Reading,
    language: String,
    /// In the order of their beginnings, the wider first.
    nodes: Vec<Node>,
    /// The scripts and the styles in HTML.
    embedded: Vec<(Range<usize>, Code)>,
    /// The imports that stand together, more than one: from behind the first word `import` to the end of the last one.
    pub(in crate::editor) imports: Vec<Range<usize>>,
    /// The regions a person marked in comments, with the comments.
    pub(in crate::editor) customs: Vec<Range<usize>>,
    /// The strings and the comments are the ones of the grammar of the language ([`rules`]).
    pub(in crate::editor) is_by_a_grammar: bool,
}

impl Structure {
    /// Reads a text of a language of the contract. The time is that of the length of the text: some milliseconds for
    /// a file of ten thousand lines, so a command may read in its keystroke; what follows the caret asks the one the tab
    /// keeps.
    pub fn of(language: &str, text: &str) -> Self {
        read::read(language, text)
    }

    /// Reads a text of a language of a plugin whose grammar has read it: `known` are the strings and the comments.
    pub fn by_a_grammar(language: &str, text: &str, known: &[rules::Known]) -> Self {
        read::by_the_rules(
            language,
            text,
            &rules::of(language).unwrap_or_default(),
            Some(known),
        )
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// The node around a node.
    pub fn parent(&self, node: usize) -> Option<usize> {
        let parent = self.nodes[node].parent;
        (parent != NO_PARENT).then_some(parent as usize)
    }

    /// The innermost node that has all of `range` and something besides it. For a caret: the node it is inside of, not
    /// one it stands before or behind.
    pub fn around(&self, range: &Range<usize>) -> Option<usize> {
        let has = |node: &Node| {
            let whole = node.range();
            match range.is_empty() {
                true => whole.start < range.start && range.end < whole.end,
                false => whole.start <= range.start && range.end <= whole.end && whole != *range,
            }
        };
        // The last node that begins before the range, or one of the nodes around it.
        let after = self
            .nodes
            .partition_point(|node| node.start as usize <= range.start);
        let mut at = after.checked_sub(1)?;
        while !has(&self.nodes[at]) {
            at = self.parent(at)?;
        }
        Some(at)
    }

    /// The innermost node whose inside has all of `range`: a caret right behind `{` or before `}` is inside.
    pub fn holder(&self, range: &Range<usize>) -> Option<usize> {
        let mut at = self.around(range)?;
        loop {
            let inside = self.nodes[at].inside();
            if inside.start <= range.start && range.end <= inside.end {
                return Some(at);
            }
            at = self.parent(at)?;
        }
    }

    /// The nodes right inside of a node, or the outermost ones, that touch `range`, in their order.
    fn children<'a>(
        &'a self,
        node: Option<usize>,
        range: Range<usize>,
    ) -> impl Iterator<Item = usize> + 'a {
        let parent = node.map_or(NO_PARENT, |node| node as u32);
        let first = node.map_or(0, |node| node + 1);
        // Among the children the ends are in order too, but a grandchild stands between them: go back to a child.
        let mut at =
            first + self.nodes[first..].partition_point(|node| (node.start as usize) < range.start);
        if let Some(before) = at.checked_sub(1).filter(|before| *before >= first) {
            let mut of = before;
            while self.nodes[of].parent != parent && self.nodes[of].parent != NO_PARENT {
                of = self.nodes[of].parent as usize;
            }
            if self.nodes[of].parent == parent && self.nodes[of].end as usize > range.start {
                at = of;
            }
        }
        std::iter::from_fn(move || {
            let node = self.nodes.get(at)?;
            if node.start as usize >= range.end || node.parent != parent {
                return None;
            }
            let found = at;
            let rest = &self.nodes[at + 1..];
            at += 1 + rest.partition_point(|next| next.start < node.end);
            Some(found)
        })
    }

    /// The bracket at a caret and its pair, the one the caret stands before first: where each of the two is, the
    /// opening one first.
    pub fn pair_at(&self, offset: usize) -> Option<(Range<usize>, Range<usize>)> {
        let brackets = |node: &&Node| node.kind.is_brackets();
        let touching = |of: &dyn Fn(&Node) -> bool| {
            let mut at = self.around(&(offset..offset));
            // The nodes that begin at the caret, and the one around it with its pair.
            let begin = self
                .nodes
                .partition_point(|node| (node.start as usize) < offset);
            let begins = self.nodes[begin..].iter();
            let begins = begins.take_while(|node| node.start as usize == offset);
            if let Some(found) = begins.filter(brackets).find(|node| of(node)) {
                return Some(*found);
            }
            while let Some(node) = at {
                let found = &self.nodes[node];
                if brackets(&found) && of(found) {
                    return Some(*found);
                }
                at = self.parent(node);
            }
            None
        };
        let before = |node: &Node| node.opening().start == offset || node.closing().start == offset;
        let behind = |node: &Node| node.opening().end == offset;
        let ends_here = || {
            let level = self.around(&(offset..offset));
            let mut touching = self.children(level, offset.saturating_sub(1)..offset);
            touching
                .find(|at| {
                    let node = &self.nodes[*at];
                    node.kind.is_brackets() && node.end as usize == offset
                })
                .map(|at| self.nodes[at])
        };
        let found = touching(&before)
            .or_else(ends_here)
            .or_else(|| touching(&behind))?;
        Some((found.opening(), found.closing()))
    }

    /// The innermost braces around a caret: a block, an object, the members of a type.
    pub fn block_around(&self, offset: usize) -> Option<Node> {
        let mut at = self.around(&(offset..offset));
        while let Some(node) = at {
            if self.nodes[node].kind == Kind::Braces {
                return Some(self.nodes[node]);
            }
            at = self.parent(node);
        }
        None
    }

    /// How the text at a place is read: the code of a script in HTML, or the text itself.
    fn reading_at(&self, range: &Range<usize>) -> Reading {
        let mut embedded = self.embedded.iter();
        let found =
            embedded.find(|(place, _)| place.start <= range.start && range.end <= place.end);
        found.map_or(self.reading, |(_, code)| Reading::Code(*code))
    }

    /// The language of the contract at a place: of a script or a style in HTML, or of the document.
    pub fn language_at(&self, offset: usize) -> &str {
        match (self.reading, self.reading_at(&(offset..offset))) {
            (Reading::Markup, Reading::Code(code)) if code.script => "javascript",
            (Reading::Markup, Reading::Code(code)) if code.line_comments => "scss",
            (Reading::Markup, Reading::Code(_)) => "css",
            _ => &self.language,
        }
    }

    /// What is written at a caret.
    pub fn context_at(&self, offset: usize) -> Context {
        let caret = offset..offset;
        // A comment to the end of its line goes on where the line ends.
        let level = self.around(&caret);
        let mut before = self.children(level, offset.saturating_sub(1)..offset);
        let in_a_line_comment = before.any(|at| {
            let node = &self.nodes[at];
            node.kind == Kind::LineComment && node.end as usize == offset
        });
        if in_a_line_comment {
            return Context::LineComment;
        }
        let of_the_reading = || match self.reading_at(&caret) {
            Reading::Code(_) => Context::Code,
            Reading::Markup | Reading::Prose => Context::Text,
        };
        let Some(node) = self.holder(&caret).map(|at| &self.nodes[at]) else {
            return of_the_reading();
        };
        match node.kind {
            Kind::Braces | Kind::Brackets | Kind::Parentheses | Kind::Hole | Kind::Tag => {
                Context::Code
            }
            Kind::String | Kind::Template => Context::String,
            Kind::RegularExpression => Context::RegularExpression,
            Kind::LineComment => Context::LineComment,
            Kind::BlockComment => Context::BlockComment,
            Kind::Element => match self.reading {
                Reading::Markup => of_the_reading(),
                _ => Context::Text,
            },
        }
    }
}

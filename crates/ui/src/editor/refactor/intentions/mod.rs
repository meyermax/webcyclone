//! What Alt+Enter does with the code at the caret without a question (N45, NV-134, docs/decisions/0187): each of [`ALL`]
//! looks at the tree and offers its edits, or nothing where it would change what the code does.

mod braces;
mod chains;
mod conditions;
mod declarations;
mod functions;
pub mod list;
mod loops;
mod promises;
mod strings;
#[cfg(test)]
mod tests;

use std::{borrow::Cow, ops::Range};

use super::{
    code::{Code, Draft},
    expressions::text_at,
    function::rewritten,
};
use crate::editor::syntax::{Id, Kind, Role, comments};

/// The place that the person asks about.
pub struct Here<'a> {
    pub code: &'a Code,
    pub caret: usize,
    /// One more level of the indentation.
    pub unit: &'a str,
}

/// A change of the code that can be done at a place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub title: String,
    /// In the order of the text, apart.
    pub edits: Vec<(Range<usize>, String)>,
}

type Intention = fn(&Here) -> Option<Offer>;

/// In the order of the list.
static ALL: [Intention; 22] = [
    conditions::flip,
    conditions::invert,
    conditions::merge,
    conditions::split,
    braces::add,
    braces::remove,
    braces::add_to_an_arrow,
    braces::remove_from_an_arrow,
    declarations::split,
    declarations::split_off_the_value,
    declarations::join,
    declarations::annotate,
    strings::to_a_template,
    strings::to_a_string,
    functions::to_an_arrow,
    functions::to_a_function,
    functions::to_a_variable,
    functions::to_a_declaration,
    functions::add_async,
    loops::to_for_each,
    loops::to_for_of,
    promises::to_await,
];

/// Everything that can be done at a place.
pub fn offered(here: &Here) -> Vec<Offer> {
    let all = ALL.iter().chain(&[chains::to_optional as Intention]);
    all.filter_map(|intention| intention(here)).collect()
}

fn offer(title: Cow<'static, str>, draft: Draft) -> Option<Offer> {
    let edits = draft.named("").edits;
    (!edits.is_empty()).then(|| Offer {
        title: title.into_owned(),
        edits,
    })
}

impl<'a> Here<'a> {
    /// The nodes at the caret, the innermost first, up to the block that the caret is in: what is around that is about
    /// something else.
    fn touching(&self) -> Vec<Id> {
        let syntax = &self.code.syntax;
        let mut found = syntax.touching(self.caret);
        let has_the_caret = |id: &Id| {
            let own = syntax.range(*id);
            let is_a_block = matches!(
                syntax.kind(*id),
                Kind::Block | Kind::Members | Kind::Program
            );
            is_a_block && own.start < self.caret && self.caret < own.end
        };
        let end = found.iter().position(has_the_caret);
        found.truncate(end.unwrap_or(found.len()));
        found
    }

    /// The innermost of them that is wanted, if all of it was understood.
    fn find(&self, is_wanted: impl Fn(Id) -> bool) -> Option<Id> {
        let found = self.touching().into_iter().find(|id| is_wanted(*id))?;
        self.code.syntax.is_whole(found).then_some(found)
    }

    fn indentation_of(&self, id: Id) -> &'a str {
        let code = self.code;
        code.indentation_at(code.syntax.range(id).start)
    }

    fn deeper(&self, indent: &str) -> String {
        format!("{indent}{}", self.unit)
    }

    /// The end of a statement as the text writes it.
    fn end(&self) -> &'static str {
        match self.code.has_semicolons() {
            true => ";",
            false => "",
        }
    }

    /// Whether there is a comment in a part of the text. The `//` of `'http://a'` begins none.
    fn has_comments(&self, range: Range<usize>) -> bool {
        let syntax = &self.code.syntax;
        let is_a_text = |id: &Id| {
            matches!(
                syntax.kind(*id),
                Kind::String | Kind::Template | Kind::RegularExpression
            )
        };
        let texts = syntax.inside(syntax.root()).filter(is_a_text);
        let mut at = range.start;
        for text in texts.map(|id| syntax.range(id)) {
            if text.end <= at || range.end <= text.start {
                continue;
            }
            if at < text.start && !comments(&self.code.text, at..text.start).is_empty() {
                return true;
            }
            at = text.end;
        }
        at < range.end && !comments(&self.code.text, at..range.end).is_empty()
    }

    /// Lines in braces, where the line that has the `{` is indented by `indent`.
    fn in_braces(&self, lines: &str, indent: &str) -> String {
        format!("{{\n{indent}{}{lines}\n{indent}}}", self.unit)
    }

    /// A statement as a block.
    fn as_a_block(&self, statement: Id, indent: &str) -> String {
        match self.code.syntax.kind(statement) {
            Kind::Block => text_at(self.code, statement, indent),
            _ => {
                let lines = text_at(self.code, statement, &self.deeper(indent));
                self.in_braces(&lines, indent)
            }
        }
    }

    /// A part of the text with the lines of it indented by `indent`.
    fn lines(&self, range: Range<usize>, indent: &str) -> String {
        rewritten(self.code, range, indent, Vec::new())
    }

    /// Where the text in the braces of a block is; `None`: nothing is there.
    fn inside_of(&self, block: Id) -> Option<Range<usize>> {
        let own = self.code.syntax.range(block);
        let text = &self.code.text[own.start + 1..own.end - 1];
        let start = own.start + 1 + text.len() - text.trim_start().len();
        let end = own.start + 1 + text.trim_end().len();
        (start < end).then_some(start..end)
    }

    /// The only statement of a block without comments, or the statement itself.
    fn only_statement(&self, id: Id) -> Option<Id> {
        let syntax = &self.code.syntax;
        if syntax.kind(id) != Kind::Block {
            return Some(id);
        }
        let mut items = syntax.all(id, Role::Item);
        let only = items.next().filter(|_| items.next().is_none())?;
        let (own, all) = (syntax.range(only), syntax.range(id));
        let has_comments =
            self.has_comments(all.start + 1..own.start) || self.has_comments(own.end..all.end - 1);
        (!has_comments).then_some(only)
    }
}

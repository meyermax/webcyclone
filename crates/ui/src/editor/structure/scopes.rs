//! What a place of the code is in, as a person says it: the class and its method, the function in a function, the element
//! in an element, the rule of a style, the property of an object (E37, E38). Only the text near the beginning of each is
//! read, so a caret that moves in a file of any length costs the same.

use std::ops::Range;

use super::{Context, Kind, Reading, Separated, Structure, Token, TokenKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScopeKind {
    Function,
    Class,
    Interface,
    Enum,
    Namespace,
    /// An object with a name: a variable or a property has it.
    Object,
    /// A rule of a style.
    Rule,
    /// An element of HTML or JSX.
    Element,
}

/// A named part of the code around a place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub kind: ScopeKind,
    /// The node with what is in it.
    pub node: usize,
    /// Where its name is; for a function without one where its parameters begin.
    pub name: Range<usize>,
    /// Whether the name is one: a function given to a call has none.
    pub is_named: bool,
    /// Where the statement, the member or the element begins, and where its node ends.
    pub range: Range<usize>,
}

/// How much text before a node is read for its name.
const NEAR: usize = 2048;

impl Structure {
    /// The named parts of the code around a place, the outermost first.
    pub fn scopes_around(&self, text: &str, offset: usize) -> Vec<Scope> {
        let mut scopes = Vec::new();
        let mut at = self.around(&(offset..offset));
        while let Some(node) = at {
            scopes.extend(self.scope_of(text, node));
            at = self.parent(node);
        }
        scopes.reverse();
        scopes
    }

    /// The named parts of the code whose node begins in a range, in the order of the text.
    pub fn scopes_in<'a>(
        &'a self,
        text: &'a str,
        range: Range<usize>,
    ) -> impl Iterator<Item = Scope> + 'a {
        let before = |at: usize| {
            self.nodes
                .partition_point(|node| (node.start as usize) < at)
        };
        let nodes = before(range.start)..before(range.end);
        nodes.filter_map(move |node| self.scope_of(text, node))
    }

    /// The scope a node is, with the head it has; `None` for a block of a condition, a list, a call.
    pub fn scope_of(&self, text: &str, node: usize) -> Option<Scope> {
        let of = &self.nodes[node];
        match of.kind {
            Kind::Element => {
                let tag = self.nodes.get(node + 1)?;
                let name = tag.opening().start + 1..tag.opening().end;
                return Some(Scope {
                    kind: ScopeKind::Element,
                    node,
                    is_named: !name.is_empty(),
                    name,
                    range: of.range(),
                });
            }
            Kind::Braces | Kind::Brackets => {}
            _ => return None,
        }
        let code = self.code_in(Some(node))?;
        let head = self.head_of(text, node);
        let start = head
            .first()
            .map_or(of.range().start, |first| first.range.start);
        let range = start..of.range().end;
        let scope = |kind, name: Option<Range<usize>>| Scope {
            kind,
            node,
            is_named: name.is_some(),
            name: name.unwrap_or(start..start),
            range: range.clone(),
        };
        let word = |at: usize| &text[head[at].range.clone()];
        if code.data {
            // `"key": {`.
            let key = head
                .len()
                .checked_sub(2)
                .filter(|_| word(head.len() - 1) == ":")?;
            let TokenKind::Node(key) = head[key].kind else {
                return None;
            };
            return Some(scope(ScopeKind::Object, Some(self.nodes[key].inside())));
        }
        if of.kind != Kind::Braces {
            return None;
        }
        if !code.script {
            let selector = head.first()?.range.start..head.last()?.range.end;
            return Some(scope(ScopeKind::Rule, Some(selector)));
        }
        if self.is_a_function(text, node) {
            return Some(scope(
                ScopeKind::Function,
                self.name_of_a_function(text, &head),
            ));
        }
        let kinds = [
            ("class", ScopeKind::Class),
            ("interface", ScopeKind::Interface),
            ("enum", ScopeKind::Enum),
            ("namespace", ScopeKind::Namespace),
            ("module", ScopeKind::Namespace),
        ];
        let is_a_word = |at: &usize| head[*at].kind == TokenKind::Word;
        let mut words = (0..head.len()).filter(is_a_word);
        let declared = words.find_map(|at| {
            let (_, kind) = kinds.iter().find(|(of, _)| *of == word(at))?;
            Some((at, *kind))
        });
        if let Some((at, kind)) = declared {
            let next = at + 1;
            let has_a_name = next < head.len()
                && !matches!(word(next), "extends" | "implements" | "=" | ":" | "(");
            let name = match has_a_name {
                true => Some(head[next].range.clone()),
                false => assigned(text, &head),
            };
            return Some(scope(kind, name));
        }
        let is_an_object = self.separated(text, Some(node)) == Some(Separated::ByCommas);
        let ends_as_a_value = head
            .last()
            .is_some_and(|last| matches!(&text[last.range.clone()], "=" | ":"));
        if !is_an_object || !ends_as_a_value {
            return None;
        }
        assigned(text, &head).map(|name| scope(ScopeKind::Object, Some(name)))
    }

    /// The tokens of the statement, the member or the element of a list that a node is in, up to the node.
    pub(super) fn head_of(&self, text: &str, node: usize) -> Vec<Token> {
        let parent = self.parent(node);
        let start = self.nodes[node].range().start;
        let from = parent.map_or(0, |parent| self.nodes[parent].inside().start);
        let end = self.nodes[node].range().end;
        let separated = self.separated(text, parent);
        // Most heads are short: more is read only when the beginning is not in what was read.
        let mut bytes = NEAR / 8;
        loop {
            let mut near = start.saturating_sub(bytes).max(from);
            while !text.is_char_boundary(near) {
                near += 1;
            }
            let is_all = near == from || bytes >= NEAR;
            bytes *= 8;
            let tokens = self.tokens(text, parent, near..end);
            let first = match separated {
                Some(Separated::AsStatements) => {
                    let script = self.code_in(parent).is_some_and(|code| code.script);
                    let statements = self.statements(text, &tokens, script);
                    let last = statements.last().map(|last| last.start);
                    last.filter(|_| statements.len() > 1)
                        .or_else(|| is_all.then_some(last.unwrap_or(start)))
                }
                Some(Separated::ByCommas) => {
                    let mut before = tokens.iter().rev().skip(1);
                    let separator = before.find(|token| {
                        token.kind == TokenKind::Operator
                            && matches!(&text[token.range.clone()], "," | ";")
                    });
                    let first = separator.map(|token| token.range.end);
                    first.or_else(|| is_all.then_some(near))
                }
                Some(Separated::AsMarkup) | None => is_all.then_some(near),
            };
            let Some(first) = first else {
                continue;
            };
            let head = tokens.into_iter();
            return head
                .filter(|token| first <= token.range.start && token.range.end <= start)
                .collect();
        }
    }

    /// The name of a function from what stands before its block: its own, or the one of what it is given to.
    fn name_of_a_function(&self, text: &str, head: &[Token]) -> Option<Range<usize>> {
        let word = |at: usize| &text[head[at].range.clone()];
        if head
            .last()
            .is_some_and(|last| &text[last.range.clone()] == "=>")
        {
            return assigned(text, head);
        }
        let parameters = head.iter().rposition(|token| match token.kind {
            TokenKind::Node(node) => self.nodes[node].kind == Kind::Parentheses,
            _ => false,
        })?;
        let mut before = parameters.checked_sub(1)?;
        if head[before].kind == TokenKind::Angles {
            before = before.checked_sub(1)?;
        }
        let is_a_name = head[before].kind == TokenKind::Word
            && !matches!(word(before), "function" | "async" | "new" | "return");
        match is_a_name {
            true => Some(head[before].range.clone()),
            // `function () {`, `['computed']() {`.
            false if matches!(head[before].kind, TokenKind::Node(_)) => {
                Some(head[before].range.clone())
            }
            false => assigned(text, head),
        }
    }

    /// Whether a place is directly in the members of a class or of a type.
    pub(super) fn is_among_members(&self, text: &str, node: usize) -> bool {
        // The body of a function is told without its head: most names are in one.
        !self.is_a_function(text, node)
            && self.scope_of(text, node).is_some_and(|scope| {
                matches!(
                    scope.kind,
                    ScopeKind::Class | ScopeKind::Interface | ScopeKind::Enum
                )
            })
    }

    /// The parts of the text that are read by their own structure and not by the one of the document, for the callers
    /// that look through a text: whether a place is code.
    pub fn is_code(&self, offset: usize) -> bool {
        matches!(self.context_at(offset), Context::Code) && self.reading != Reading::Prose
    }
}

/// The name that what follows is given to: `const name = …`, `name: …`, `this.name = …`.
fn assigned(text: &str, head: &[Token]) -> Option<Range<usize>> {
    let word = |at: usize| &text[head[at].range.clone()];
    let is_a_name = |at: usize| {
        head[at].kind == TokenKind::Word
            && !matches!(word(at), "return" | "default" | "case" | "await" | "new")
    };
    // `const name: Type = …`: the name is behind the word, whatever its type has.
    let declared = (0..head.len()).find(|at| matches!(word(*at), "const" | "let" | "var"));
    if let Some(name) = declared.map(|at| at + 1).filter(|at| *at < head.len()) {
        return is_a_name(name).then(|| head[name].range.clone());
    }
    let sign = (0..head.len()).find(|at| matches!(word(*at), "=" | ":" | "?" | "!"))?;
    let name = sign.checked_sub(1)?;
    match head[name].kind {
        TokenKind::Node(_) => Some(head[name].range.clone()),
        _ => is_a_name(name).then(|| head[name].range.clone()),
    }
}
